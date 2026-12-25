//! Bounded, application-owned recovery copies, never writes a formal path.
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::{
    Document, create_save_file,
    storage::{self, Error, FileVersion},
    write_document,
};

const QUOTA: u64 = 512 * 1024 * 1024;
const EXPIRY: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const HISTORY: usize = 3;
const MAX_ENTRIES: usize = 8192;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RecoveryId(u128, u32, u64);

impl RecoveryId {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(
            timestamp(SystemTime::now()),
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        )
    }

    fn prefix(self) -> String {
        format!("r-{:032x}-{:08x}-{:016x}-", self.0, self.1, self.2)
    }
}

impl Default for RecoveryId {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, Debug)]
pub struct RecoveryPoint {
    name: String,
    bytes: u64,
    created: SystemTime,
}

impl RecoveryPoint {
    pub fn created(&self) -> SystemTime {
        self.created
    }

    pub fn byte_len(&self) -> u64 {
        self.bytes
    }
}

#[derive(Clone)]
pub struct Store {
    directory: PathBuf,
    quota: u64,
}

impl Store {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            quota: QUOTA,
        }
    }

    pub fn user_default() -> Option<Self> {
        #[cfg(windows)]
        {
            std::env::var_os("LOCALAPPDATA")
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .map(|p| Self::new(p.join("LineToIO").join("recovery")))
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    pub fn latest(&self, exclude: RecoveryId) -> Result<Vec<RecoveryPoint>, Error> {
        let (_lock, directory) = self.lock()?;
        let mut points = scan(&directory, SystemTime::now())?.points;
        let own = exclude.prefix();
        let mut groups = BTreeSet::new();
        points.retain(|p| !p.name.starts_with(&own) && groups.insert(p.name[..60].to_owned()));
        Ok(points)
    }

    /// Read a copy without changing the associated formal document.
    pub fn preview(&self, point: &RecoveryPoint) -> Result<Document, Error> {
        let (_lock, directory) = self.lock()?;
        let path = directory.join(&point.name);
        if !fs::symlink_metadata(&path)?.is_file() {
            return Err(invalid("恢复副本不是普通文件"));
        }
        Ok(crate::open(&path)?)
    }

    pub fn discard(&self, point: &RecoveryPoint) -> Result<(), Error> {
        self.clear_prefix(&point.name[..61])
    }

    pub fn clear(&self, id: RecoveryId) -> Result<(), Error> {
        self.clear_prefix(&id.prefix())
    }

    fn clear_prefix(&self, prefix: &str) -> Result<(), Error> {
        let (_lock, directory) = self.lock()?;
        for point in scan(&directory, SystemTime::now())?.points {
            if point.name.starts_with(prefix) {
                fs::remove_file(directory.join(point.name))?;
            }
        }
        Ok(())
    }

    pub fn checkpoint(&self, id: RecoveryId, doc: &Document) -> Result<(), Error> {
        self.checkpoint_at(id, doc, SystemTime::now())
    }

    fn checkpoint_at(&self, id: RecoveryId, doc: &Document, now: SystemTime) -> Result<(), Error> {
        self.checkpoint_before_publish(id, doc, now, || Ok(()))
    }

    fn checkpoint_before_publish(
        &self,
        id: RecoveryId,
        doc: &Document,
        now: SystemTime,
        before_publish: impl FnOnce() -> Result<(), Error>,
    ) -> Result<(), Error> {
        let (_lock, directory) = self.lock()?;
        let listing = scan(&directory, now)?;
        let prefix = id.prefix();
        let final_path = directory.join(format!("{prefix}{:032x}.lto", timestamp(now)));
        let (temporary, mut file) = create_save_file(&final_path)?;
        let result = (|| -> Result<(), Error> {
            write_document(&mut file, doc)?;
            if listing.bytes.saturating_add(file.metadata()?.len()) > self.quota {
                return Err(invalid("恢复目录已达到容量上限"));
            }
            file.sync_all()?;
            Ok(())
        })();
        drop(file);
        let result = result
            .and_then(|()| before_publish())
            .and_then(|()| fs::hard_link(&temporary, &final_path).map_err(Error::from));
        let _ = fs::remove_file(temporary);
        result?;
        // Do not prune any good point until its replacement has been published.
        for point in listing
            .points
            .into_iter()
            .filter(|p| p.name.starts_with(&prefix))
            .skip(HISTORY - 1)
        {
            fs::remove_file(directory.join(point.name))?;
        }
        Ok(())
    }

    /// Lock across cooperating writers sharing this recovery store. The desktop also
    /// serializes requests; uncontrolled external editors cannot be locked here.
    pub fn save(
        &self,
        path: &Path,
        doc: &Document,
        expected: &FileVersion,
    ) -> Result<FileVersion, Error> {
        let (_lock, directory) = self.lock()?;
        let path = storage::target_path(path)?;
        if path.starts_with(&directory) {
            return Err(invalid("正式文档不能写入恢复目录"));
        }
        let backup = directory.join(backup_name(&path));
        if let Some(old_size) = expected.len() {
            let listing = scan(&directory, SystemTime::now())?;
            let previous = match fs::symlink_metadata(&backup) {
                Ok(meta) if meta.is_file() => meta.len(),
                Err(error) if error.kind() == io::ErrorKind::NotFound => 0,
                _ => return Err(invalid("备份槽不可写")),
            };
            if listing
                .bytes
                .saturating_sub(previous)
                .saturating_add(old_size)
                > self.quota
            {
                return Err(invalid("恢复目录没有足够空间保留上一版"));
            }
        }
        storage::save_guarded(&path, doc, expected, &backup)
    }

    fn lock(&self) -> Result<(File, PathBuf), Error> {
        fs::create_dir_all(&self.directory)?;
        if !fs::symlink_metadata(&self.directory)?.is_dir() {
            return Err(invalid("恢复目录不可用"));
        }
        let directory = fs::canonicalize(&self.directory)?;
        let path = directory.join("storage.lock");
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => return Err(invalid("恢复目录锁不可用")),
        }
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        lock.lock()?;
        Ok((lock, directory))
    }
}

#[derive(Default)]
struct Listing {
    bytes: u64,
    points: Vec<RecoveryPoint>,
}

fn scan(directory: &Path, now: SystemTime) -> Result<Listing, Error> {
    let mut listing = Listing::default();
    for (index, entry) in fs::read_dir(directory)?.enumerate() {
        if index >= MAX_ENTRIES {
            return Err(invalid("恢复目录条目超过上限"));
        }
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_point = point_name(&name);
        if !is_point && !backup_filename(&name) {
            continue;
        }
        let meta = entry.metadata()?;
        if is_point {
            let created = meta.modified()?;
            if now.duration_since(created).is_ok_and(|age| age >= EXPIRY) {
                fs::remove_file(entry.path())?;
                continue;
            }
            listing.points.push(RecoveryPoint {
                name,
                bytes: meta.len(),
                created,
            });
        }
        listing.bytes = listing.bytes.saturating_add(meta.len());
    }
    listing
        .points
        .sort_by(|a, b| b.created.cmp(&a.created).then_with(|| b.name.cmp(&a.name)));
    Ok(listing)
}

fn point_name(name: &str) -> bool {
    let Some(body) = name.strip_prefix("r-").and_then(|s| s.strip_suffix(".lto")) else {
        return false;
    };
    let mut parts = body.split('-');
    [32, 8, 16, 32]
        .into_iter()
        .all(|size| parts.next().is_some_and(|part| hex(part, size)))
        && parts.next().is_none()
}

fn backup_filename(name: &str) -> bool {
    name.strip_prefix("b-")
        .and_then(|s| s.strip_suffix(".lto"))
        .is_some_and(|s| hex(s, 32))
}

fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn backup_name(path: &Path) -> String {
    // Stable, non-security identity for a canonical local path; never log the path.
    let encoded = path.as_os_str().as_encoded_bytes();
    let hash = encoded
        .iter()
        .fold(0x6c62272e07bb014262b821756295c58du128, |h, &b| {
            (h ^ u128::from(b)).wrapping_mul(0x0000000001000000000000000000013bu128)
        });
    format!("b-{hash:032x}.lto")
}

fn timestamp(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

fn invalid(message: &str) -> Error {
    io::Error::new(io::ErrorKind::InvalidInput, message).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interrupted_recovery_write_keeps_last_complete_checkpoint()
    -> Result<(), Box<dyn std::error::Error>> {
        const CHILD_DIR: &str = "LINETO_TEST_CHECKPOINT_CHILD";
        let fixture = || -> Result<Document, crate::json::Error> {
            match std::env::var_os("LINETO_TEST_MIXED_DOCUMENT") {
                Some(path) => crate::open(&PathBuf::from(path)),
                None => crate::json::from_str(include_str!("../tests/fixtures/v6.lto")),
            }
        };
        let id = RecoveryId(0, 0, 1);
        if let Some(root) = std::env::var_os(CHILD_DIR) {
            let root = PathBuf::from(root);
            let store = Store::new(root.join("recovery"));
            let point = store
                .latest(RecoveryId::new())?
                .pop()
                .ok_or("missing prior checkpoint")?;
            let mut group = point.name.split('-').skip(1);
            let id = RecoveryId(
                u128::from_str_radix(group.next().ok_or("checkpoint timestamp")?, 16)?,
                u32::from_str_radix(group.next().ok_or("checkpoint process")?, 16)?,
                u64::from_str_radix(group.next().ok_or("checkpoint sequence")?, 16)?,
            );
            let mut doc = fixture()?;
            let mut settings = doc.settings();
            settings.background = Some([42, 0, 0, 255]);
            doc.set_settings(settings).map_err(|_| "fixture settings")?;
            store.checkpoint_before_publish(id, &doc, SystemTime::now(), || {
                fs::write(root.join("staged"), b"staged and synced")?;
                std::thread::sleep(Duration::from_secs(30));
                Err(invalid("test parent did not stop child"))
            })?;
            return Err("interrupted child reached end".into());
        }

        let root =
            std::env::temp_dir().join(format!("lineto-recovery-crash-{}", std::process::id()));
        fs::create_dir(&root)?;
        let directory = root.join("recovery");
        let store = Store::new(directory.clone());
        let old = fixture()?;
        store.checkpoint(id, &old)?;
        let mut child = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "recovery::tests::interrupted_recovery_write_keeps_last_complete_checkpoint",
            ])
            .env(CHILD_DIR, &root)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let end = std::time::Instant::now() + Duration::from_secs(8);
        let ready = loop {
            if root.join("staged").is_file() {
                break true;
            }
            if child.try_wait()?.is_some() || std::time::Instant::now() >= end {
                break false;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let _ = child.kill();
        let status = child.wait()?;
        assert!(
            ready && !status.success(),
            "child must be stopped before publication"
        );
        let reopened = Store::new(directory);
        let points = reopened.latest(RecoveryId::new())?;
        assert_eq!(points.len(), 1);
        assert_eq!(
            crate::encode_document(&reopened.preview(&points[0])?)?,
            crate::encode_document(&old)?
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn recovery_rotation_and_quota_keep_last_successful_points()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("lineto-recovery-{}", std::process::id()));
        let store = Store::new(dir.clone());
        let group = RecoveryId::new();
        let now = SystemTime::now();
        let mut doc = Document::new();
        for i in 1..=4 {
            let mut settings = doc.settings();
            settings.background = Some([i, 2, 3, 0]);
            doc.set_settings(settings).map_err(|_| "test settings")?;
            store.checkpoint_at(group, &doc, now + Duration::from_millis(i.into()))?;
        }
        assert_eq!(scan(&dir, now)?.points.len(), HISTORY);
        let point = store
            .latest(RecoveryId::new())?
            .pop()
            .ok_or("no recovery point")?;
        assert_eq!(store.preview(&point)?.settings(), doc.settings());
        let tiny = Store {
            quota: 1,
            ..store.clone()
        };
        assert!(
            tiny.checkpoint_at(group, &doc, now + Duration::from_millis(5))
                .is_err()
        );
        assert_eq!(scan(&dir, now)?.points.len(), HISTORY);
        fs::write(dir.join("unmanaged.lto"), b"leave alone")?;
        store.discard(&point)?;
        assert!(store.latest(RecoveryId::new())?.is_empty());
        assert_eq!(fs::read(dir.join("unmanaged.lto"))?, b"leave alone");
        fs::remove_dir_all(dir)?;
        Ok(())
    }
}
