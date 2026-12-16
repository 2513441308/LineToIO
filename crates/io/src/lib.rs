//! 文件读写与导出。
//!
//! v0.1 计划：
//! - 本地 JSON 保存/打开，文件头带格式版本号。
//! - PNG 导出（2x 分辨率）。
//! - SVG 导出（文字可选中）。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

/// 当前文件格式版本。读入时拒绝更高版本并提示升级程序。
pub const FORMAT_VERSION: u32 = 1;

pub mod json;
