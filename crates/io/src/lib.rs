//! 文件读写与导出。
//!
//! 本地文档保存/打开，以及独立于编辑路径的 PNG、SVG 副本导出。
//!
//! 分层：本 crate 不认识 egui，对话框由调用方传入路径。`dialog` 模块只在
//! Windows 上提供原生文件选择器，避免把 GUI 依赖带进数据层。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

use std::{
    fs::{File, OpenOptions},
    io::{self, Cursor, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub use lineto_doc::Document;

pub mod blocks;
mod container;
pub mod recovery;
pub mod storage;

/// Highest supported JSON version; the portable container also uses version 10.
pub const FORMAT_VERSION: u32 = 10;
pub mod export;
pub mod raster;

pub mod json;
pub mod settings;

#[cfg(windows)]
pub mod dialog;

/// 文件扩展名，保存对话框默认追加。
pub const FILE_EXTENSION: &str = "lto";

/// Maximum encoded size of a supported `.lto` file.
pub const MAX_DOCUMENT_BYTES: usize = 128 * 1024 * 1024;
pub(crate) const MAX_DOCUMENT_PIXELS: usize = 64 * 1024 * 1024;

fn read_utf8(source: impl Read, limit: usize) -> io::Result<String> {
    let mut text = String::new();
    source.take(limit as u64 + 1).read_to_string(&mut text)?;
    if text.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "文档超过文件大小上限",
        ));
    }
    Ok(text)
}

/// Decode a complete `.lto` buffer using the same codecs as `open`.
pub fn decode_document(bytes: &[u8]) -> Result<Document, json::Error> {
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(json::Error::Invalid("文档超过文件大小上限".into()));
    }
    if bytes.starts_with(&container::MAGIC) {
        container::read(&mut Cursor::new(bytes))
    } else {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| json::Error::Invalid("文档不是 UTF-8".into()))?;
        json::from_str(text)
    }
}

/// Encode a `.lto` copy in memory using the same format selection as `save`.
pub fn encode_document(doc: &Document) -> Result<Vec<u8>, json::Error> {
    let mut cursor = Cursor::new(Vec::new());
    write_document(&mut cursor, doc)?;
    Ok(cursor.into_inner())
}

/// 读一个 `.lto` 文件。错误含 IO 与格式两类，由调用方决定如何提示。
///
/// 日志只记录阶段和固定类别，不记录路径、文件名或原始错误串。
pub fn open(path: &Path) -> Result<Document, json::Error> {
    let started = std::time::Instant::now();
    let result = open_logged(path);
    log_open_result(&result, started.elapsed());
    result
}

fn open_logged(path: &Path) -> Result<Document, json::Error> {
    let (mut file, portable) = open_source(path).map_err(|error| read_error(path, error))?;
    if portable {
        return container::read(&mut file);
    }
    let text = read_utf8(file, MAX_DOCUMENT_BYTES).map_err(|error| read_error(path, error))?;
    match json::decode(&text, false) {
        Ok(doc) => Ok(doc),
        Err(failure) => {
            tracing::event!(
                target: "io",
                tracing::Level::WARN,
                event = "document.decode_result",
                stage = "decode",
                result = "failed",
                reason = failure.kind.label()
            );
            Err(failure.error)
        }
    }
}

fn open_source(path: &Path) -> io::Result<(File, bool)> {
    let mut file = File::open(path)?;
    let mut signature = [0; 4];
    let result = file.read_exact(&mut signature);
    let portable = match result {
        Ok(()) => signature == container::MAGIC,
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => false,
        Err(error) => return Err(error),
    };
    file.rewind()?;
    Ok((file, portable))
}

fn read_error(path: &Path, error: io::Error) -> json::Error {
    let kind = match error.kind() {
        io::ErrorKind::NotFound => "not_found",
        io::ErrorKind::PermissionDenied => "permission_denied",
        io::ErrorKind::InvalidData => "invalid_data",
        _ => "read_failed",
    };
    tracing::event!(target: "io", tracing::Level::WARN, event = "document.read_result", stage = "read", result = "failed", reason = kind);
    json::Error::Invalid(format!("无法读取 {}：{error}", path.display()))
}

fn log_open_result(result: &Result<Document, json::Error>, elapsed: std::time::Duration) {
    let duration_us = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
    match result {
        Ok(_) => tracing::event!(
            target: "io",
            tracing::Level::INFO,
            event = "document.open_result",
            stage = "decode",
            result = "ok",
            duration_us = duration_us
        ),
        Err(_) => tracing::event!(
            target: "io",
            tracing::Level::WARN,
            event = "document.open_result",
            result = "failed",
            duration_us = duration_us
        ),
    }
}

/// 写一个 `.lto` 文件。先写临时文件再改名，避免中途失败留下半个文件。
///
/// 日志只记录阶段和固定类别，不记录路径、文件名或原始错误串。
pub fn save(path: &Path, doc: &Document) -> Result<(), json::Error> {
    let started = std::time::Instant::now();
    let result = write_atomic_with(path, |file| write_document(file, doc))
        .map_err(|error| json::Error::Invalid(format!("无法保存到 {}：{error}", path.display())));
    log_write_result(result.is_ok(), started.elapsed());
    result
}

fn write_document(file: &mut (impl Write + Seek), doc: &Document) -> Result<(), json::Error> {
    match json::to_string(doc) {
        Ok(text) => Ok(file.write_all(text.as_bytes())?),
        Err(
            json::Error::UnsupportedDocumentSettings | json::Error::UnsupportedDocumentStructure,
        ) => container::write(file, doc),
        Err(error) => Err(error),
    }
}

fn log_write_result(success: bool, elapsed: std::time::Duration) {
    let duration_us = u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX);
    match success {
        true => tracing::event!(
            target: "io",
            tracing::Level::INFO,
            event = "document.write_result",
            result = "ok",
            duration_us = duration_us
        ),
        false => tracing::event!(
            target: "io",
            tracing::Level::WARN,
            event = "document.write_result",
            result = "failed",
            reason = "write_failed",
            duration_us = duration_us
        ),
    }
}

pub fn save_legacy(path: &Path, doc: &Document) -> Result<(), json::Error> {
    let text = json::encode_legacy(doc)?;
    write_atomic(path, text.as_bytes())
        .map_err(|error| json::Error::Invalid(format!("无法保存到 {}：{error}", path.display())))
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_with(path, |file| file.write_all(bytes))
}

fn write_atomic_with<E: From<io::Error>>(
    path: &Path,
    write: impl FnOnce(&mut File) -> Result<(), E>,
) -> Result<(), E> {
    let (tmp, mut file) = create_save_file(path).map_err(E::from)?;
    let written = write(&mut file).and_then(|()| file.sync_all().map_err(E::from));
    drop(file);
    let saved = written.and_then(|()| std::fs::rename(&tmp, path).map_err(E::from));
    if saved.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    saved
}

/// Publish fully written bytes without replacing a concurrent writer's destination.
pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (temporary, mut file) = create_save_file(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    let result = written.and_then(|()| std::fs::hard_link(&temporary, path));
    let _ = std::fs::remove_file(&temporary);
    result
}

fn create_save_file(path: &Path) -> io::Result<(PathBuf, File)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    loop {
        let serial = NEXT.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_file_name(format!(".lineto-{}-{serial}.tmp", std::process::id()));
        if tmp == path {
            continue;
        }
        match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Ok(file) => return Ok((tmp, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_utf8_file_must_fit_read_budget() -> Result<(), Box<dyn std::error::Error>> {
        assert_eq!(read_utf8("文".as_bytes(), 3)?, "文");
        assert_eq!(
            read_utf8(&b"abcd"[..], 3).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidData)
        );
        assert_eq!(
            read_utf8(&[0xff][..], 3).err().map(|e| e.kind()),
            Some(io::ErrorKind::InvalidData)
        );
        Ok(())
    }
}
