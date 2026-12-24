use crate::{Error, Result};
use lineto_doc::Document;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    time::Instant,
};

const MAX_DOC: u64 = 64 * 1024 * 1024;

pub struct Files {
    read_roots: Vec<PathBuf>,
    write_roots: Vec<PathBuf>,
}

pub struct Loaded {
    pub doc: Document,
    pub version: String,
}

impl Files {
    pub fn new(read_roots: &[PathBuf], write_roots: &[PathBuf]) -> Result<Self> {
        let roots = |paths: &[PathBuf]| -> Result<Vec<PathBuf>> {
            paths
                .iter()
                .map(|p| {
                    fs::canonicalize(p)
                        .ok()
                        .filter(|v| v.is_dir())
                        .ok_or(Error::input("invalid_root"))
                })
                .collect()
        };
        Ok(Self {
            read_roots: roots(read_roots)?,
            write_roots: roots(write_roots)?,
        })
    }

    pub fn input(&self, path: &Path) -> Result<PathBuf> {
        let resolved = fs::canonicalize(path).map_err(|err| io_error(err, "read"))?;
        check_access(resolved, &self.read_roots, "read")
    }

    pub fn output(&self, path: &Path) -> Result<PathBuf> {
        let name = path.file_name().ok_or(Error::input("invalid_output"))?;
        #[cfg(windows)]
        if name.to_string_lossy().contains([':', '/', '\\']) {
            return Err(Error::input("invalid_output"));
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let parent = fs::canonicalize(parent).map_err(|err| io_error(err, "publish"))?;
        let parent = check_access(parent, &self.write_roots, "write")?;
        Ok(parent.join(name))
    }

    pub fn load(&self, path: &Path) -> Result<Loaded> {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lto"))
        {
            return Err(Error::input("expected_lto_extension"));
        }
        let path = self.input(path)?;
        let bytes = read_bytes(&path, MAX_DOC)?;
        let version = fingerprint(&bytes);
        let start = Instant::now();
        let decoded = std::str::from_utf8(&bytes)
            .ok()
            .and_then(|text| lineto_io::json::from_str(text).ok());
        tracing::info!(target: "automation", event = "document.decode_result",
            result = if decoded.is_some() {"ok"} else {"failed"}, duration_us = micros(start));
        let doc = decoded.ok_or(Error::new("invalid_document", "decode", 5))?;
        tracing::info!(target: "automation", event = "document.open_result", result = "ok", count = doc.elements().len() as u64);
        Ok(Loaded { doc, version })
    }
}

fn check_access(path: PathBuf, roots: &[PathBuf], kind: &'static str) -> Result<PathBuf> {
    let allowed = roots.iter().any(|root| path.starts_with(root));
    tracing::info!(target: "automation", event = "access.checked", kind, result = if allowed {"ok"} else {"denied"});
    if allowed {
        Ok(path)
    } else {
        Err(Error::new("outside_allowed_root", "access", 3))
    }
}

pub fn read_bytes(path: &Path, max: u64) -> Result<Vec<u8>> {
    let start = Instant::now();
    let mut bytes = Vec::new();
    let read = fs::File::open(path).and_then(|f| {
        if !f.metadata()?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "not a regular file",
            ));
        }
        f.take(max + 1).read_to_end(&mut bytes)
    });
    let ok = read.is_ok() && bytes.len() as u64 <= max;
    tracing::info!(target: "automation", event = "document.read_result",
        result = if ok {"ok"} else {"failed"}, bytes = bytes.len() as u64, duration_us = micros(start));
    read.map_err(|err| io_error(err, "read"))?;
    if !ok {
        return Err(Error::new("input_too_large", "read", 5));
    }
    Ok(bytes)
}

pub fn fingerprint(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

pub fn publish(path: &Path, bytes: &[u8]) -> Result<String> {
    let id = lineto_log::TraceId::allocate().to_string();
    publish_as(path, bytes, &id)?;
    Ok(id)
}

pub fn publish_as(path: &Path, bytes: &[u8], id: &str) -> Result<()> {
    let start = Instant::now();
    let result = lineto_io::write_new(path, bytes);
    tracing::info!(target: "automation", event = "publish.finished", artifact_id = id,
        result = if result.is_ok() {"ok"} else {"failed"}, bytes = bytes.len() as u64, duration_us = micros(start));
    result.map_err(|err| io_error(err, "publish"))?;
    let verified = fs::File::open(path)
        .and_then(|f| {
            let mut read = Vec::new();
            f.take(bytes.len() as u64 + 1).read_to_end(&mut read)?;
            Ok(read == bytes)
        })
        .unwrap_or(false);
    tracing::info!(target: "automation", event = "verify.finished", artifact_id = id,
        result = if verified {"ok"} else {"failed"});
    if !verified {
        return Err(Error::new("published_unverified", "verify", 5));
    }
    Ok(())
}

pub fn micros(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX)
}

fn io_error(err: io::Error, stage: &'static str) -> Error {
    match err.kind() {
        io::ErrorKind::PermissionDenied => Error::new("permission_denied", stage, 3),
        io::ErrorKind::NotFound => Error::new("file_not_found", stage, 5),
        io::ErrorKind::AlreadyExists => Error::new("output_exists", stage, 4),
        _ => Error::new("io_failed", stage, 5),
    }
}
