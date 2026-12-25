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
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

pub use lineto_doc::Document;

/// 当前文件格式版本。读入时拒绝更高版本并提示升级程序。
pub const FORMAT_VERSION: u32 = 10;
pub mod blocks;
pub mod export;
pub mod raster;

pub mod json;
pub mod settings;

#[cfg(windows)]
pub mod dialog;

/// 文件扩展名，保存对话框默认追加。
pub const FILE_EXTENSION: &str = "lto";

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
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            let kind = match error.kind() {
                io::ErrorKind::NotFound => "not_found",
                io::ErrorKind::PermissionDenied => "permission_denied",
                _ => "read_failed",
            };
            tracing::event!(
                target: "io",
                tracing::Level::WARN,
                event = "document.read_result",
                stage = "read",
                result = "failed",
                reason = kind
            );
            return Err(json::Error::Invalid(format!(
                "无法读取 {}：{error}",
                path.display()
            )));
        }
    };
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

impl json::FailureKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Syntax => "syntax",
            Self::Version => "unsupported_version",
            Self::Structure => "structure",
            Self::Element => "element",
            Self::Arrow => "arrow",
        }
    }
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
    let text = match json::to_string(doc) {
        Ok(text) => text,
        Err(error) => {
            tracing::event!(
                target: "io",
                tracing::Level::ERROR,
                event = "document.encode_result",
                stage = "encode",
                result = "failed",
                reason = "encode_failed"
            );
            return Err(error);
        }
    };
    let result = write_atomic(path, text.as_bytes())
        .map_err(|e| json::Error::Invalid(format!("无法保存到 {}：{e}", path.display())));
    let duration_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    match &result {
        Ok(()) => tracing::event!(
            target: "io",
            tracing::Level::INFO,
            event = "document.write_result",
            result = "ok",
            duration_us = duration_us
        ),
        Err(_) => tracing::event!(
            target: "io",
            tracing::Level::WARN,
            event = "document.write_result",
            result = "failed",
            reason = "write_failed",
            duration_us = duration_us
        ),
    }
    result
}

pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (tmp, mut file) = create_save_file(path)?;
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    // Windows 下先关闭临时文件的句柄，再替换目标。
    drop(file);
    let saved = written.and_then(|()| std::fs::rename(&tmp, path));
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
