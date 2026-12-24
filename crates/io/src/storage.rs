//! Guarded publication of document snapshots. No disk policy is imposed on raw codecs.
use std::{
    collections::hash_map::DefaultHasher,
    fmt,
    fs::{self, File},
    hash::Hasher,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Instant, SystemTime},
};

use crate::{
    Document, MAX_DOCUMENT_BYTES, create_save_file, json, log_write_result, write_atomic_with,
    write_document,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileVersion(Option<Snapshot>);

#[derive(Clone, Debug, Eq, PartialEq)]
struct Snapshot {
    len: u64,
    modified: SystemTime,
    fingerprint: u64,
}

impl FileVersion {
    pub fn exists(&self) -> bool {
        self.0.is_some()
    }
    pub fn len(&self) -> Option<u64> {
        self.0.as_ref().map(|snapshot| snapshot.len)
    }
}

#[derive(Debug)]
pub enum Error {
    Changed,
    Io(io::Error),
    Format(json::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Changed => out.write_str("磁盘上的文件已改动，请重新打开或另存为"),
            Self::Io(error) => error.fmt(out),
            Self::Format(error) => error.fmt(out),
        }
    }
}
impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
impl From<json::Error> for Error {
    fn from(error: json::Error) -> Self {
        Self::Format(error)
    }
}

fn invalid(message: &str) -> Error {
    io::Error::new(io::ErrorKind::InvalidInput, message).into()
}

/// Canonicalize an existing parent, not the destination (which may not exist).
pub fn target_path(path: &Path) -> Result<PathBuf, Error> {
    let name = path.file_name().ok_or_else(|| invalid("保存文件名无效"))?;
    #[cfg(windows)]
    if name.to_string_lossy().contains(':') {
        return Err(invalid("保存文件名无效"));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    Ok(fs::canonicalize(parent)?.join(name))
}

pub fn observe(path: &Path) -> Result<FileVersion, Error> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {
            fingerprint(&mut File::open(path)?, io::sink()).map(|stamp| FileVersion(Some(stamp)))
        }
        Ok(_) => Err(invalid("目标不是普通文件")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(FileVersion(None)),
        Err(error) => Err(error.into()),
    }
}

pub fn load(path: &Path) -> Result<(Document, FileVersion), Error> {
    let before = observe(path)?;
    let doc = crate::open(path)?;
    check_version(path, &before)?;
    Ok((doc, before))
}

fn check_version(path: &Path, expected: &FileVersion) -> Result<(), Error> {
    if observe(path)? == *expected {
        Ok(())
    } else {
        Err(Error::Changed)
    }
}

fn fingerprint(file: &mut File, mut copy: impl Write) -> Result<Snapshot, Error> {
    let meta = file.metadata()?;
    let len = meta.len();
    if !meta.is_file() || len > MAX_DOCUMENT_BYTES as u64 {
        return Err(invalid("文档文件无效或超过大小上限"));
    }
    let modified = meta.modified()?;
    let mut hasher = DefaultHasher::new();
    let mut remaining = len as usize;
    let mut buffer = [0; 32 * 1024];
    while remaining != 0 {
        let n = remaining.min(buffer.len());
        file.read_exact(&mut buffer[..n])?;
        copy.write_all(&buffer[..n])?;
        hasher.write(&buffer[..n]);
        remaining -= n;
    }
    let after = file.metadata()?;
    if after.len() != len || after.modified()? != modified {
        return Err(Error::Changed);
    }
    Ok(Snapshot {
        len,
        modified,
        fingerprint: hasher.finish(),
    })
}

/// Check the version observed on open/last successful save (or at explicit Save As).
/// Serialize requests outside this function. External processes are not locked.
/// A successful replacement requires a durable copy of the prior file first.
pub fn save_guarded(
    path: &Path,
    doc: &Document,
    expected: &FileVersion,
    backup: &Path,
) -> Result<FileVersion, Error> {
    let start = Instant::now();
    let result = save_inner(path, doc, expected, backup);
    log_write_result(result.is_ok(), start.elapsed());
    result
}

fn save_inner(
    path: &Path,
    doc: &Document,
    expected: &FileVersion,
    backup: &Path,
) -> Result<FileVersion, Error> {
    let path = target_path(path)?;
    check_version(&path, expected)?;
    let (staged, mut file) = create_save_file(&path)?;
    let result = write_document(&mut file, doc)
        .map_err(Error::from)
        .and_then(|()| file.sync_all().map_err(Error::from));
    drop(file);
    let result = result.and_then(|()| {
        let next = observe(&staged)?;
        if let Some(old_version) = expected.0.as_ref() {
            let backup_path = target_path(backup)?;
            if path == backup_path {
                return Err(invalid("备份不能覆盖正式文档"));
            }
            check_version(&path, expected)?;
            let mut old = File::open(&path)?;
            write_atomic_with(&backup_path, |output| {
                if fingerprint(&mut old, output)? != *old_version {
                    return Err(Error::Changed);
                }
                Ok(())
            })?;
            drop(old);
            check_version(&path, expected)?;
            fs::rename(&staged, &path)?;
        } else {
            fs::hard_link(&staged, &path).map_err(|e| {
                if e.kind() == io::ErrorKind::AlreadyExists {
                    Error::Changed
                } else {
                    e.into()
                }
            })?;
        }
        Ok(next)
    });
    let _ = fs::remove_file(staged);
    result
}
