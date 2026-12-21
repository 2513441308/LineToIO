//! 文件读写与导出。
//!
//! v0.1 已实现本地 JSON 保存/打开；PNG、SVG 导出尚未实现。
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
pub const FORMAT_VERSION: u32 = 3;

pub mod json;

#[cfg(windows)]
pub mod dialog;

/// 文件扩展名，保存对话框默认追加。
pub const FILE_EXTENSION: &str = "lto";

/// 读一个 `.lto` 文件。错误含 IO 与格式两类，由调用方决定如何提示。
pub fn open(path: &Path) -> Result<Document, json::Error> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| json::Error::Invalid(format!("无法读取 {}：{e}", path.display())))?;
    json::from_str(&text)
}

/// 写一个 `.lto` 文件。先写临时文件再改名，避免中途失败留下半个文件。
pub fn save(path: &Path, doc: &Document) -> Result<(), json::Error> {
    let text = json::to_string(doc)?;
    let (tmp, mut file) = create_save_file(path).map_err(|e| {
        json::Error::Invalid(format!("无法在 {} 旁创建临时文件：{e}", path.display()))
    })?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    // Windows 下先关闭临时文件的句柄，再替换目标。
    drop(file);
    let saved = written.and_then(|()| std::fs::rename(&tmp, path));
    if let Err(e) = saved {
        let _ = std::fs::remove_file(&tmp);
        return Err(json::Error::Invalid(format!(
            "无法保存到 {}：{e}",
            path.display()
        )));
    }
    Ok(())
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
