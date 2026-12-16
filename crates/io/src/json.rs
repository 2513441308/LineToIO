//! 本地 JSON 文件格式。
//!
//! 手写序列化，避免在骨架阶段引入依赖。字段名即格式契约，改变需要提升
//! [`crate::FORMAT_VERSION`] 并提供迁移。

use lineto_doc::Document;

use crate::FORMAT_VERSION;

/// 序列化错误。
#[derive(Debug)]
pub enum Error {
    /// 输入不是合法 JSON 或字段缺失。
    Invalid(String),
    /// 文件版本高于当前程序。
    UnsupportedVersion(u32),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Invalid(msg) => write!(f, "文件格式错误：{msg}"),
            Error::UnsupportedVersion(v) => {
                write!(
                    f,
                    "文件版本 {v} 高于当前程序支持的 {FORMAT_VERSION}，请升级程序"
                )
            }
        }
    }
}

impl std::error::Error for Error {}

/// 把文档写成 JSON 文本。实现留待接入序列化库或手写输出。
pub fn to_string(_doc: &Document) -> Result<String, Error> {
    Err(Error::Invalid("尚未实现".into()))
}

/// 从 JSON 文本读入文档。
pub fn from_str(_text: &str) -> Result<Document, Error> {
    Err(Error::Invalid("尚未实现".into()))
}
