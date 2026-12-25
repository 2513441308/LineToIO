//! A named local library of editable canvas fragments.
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::{Document, json};

#[derive(Clone, Debug)]
pub struct BlockLibrary(PathBuf);

impl BlockLibrary {
    pub fn new(directory: PathBuf) -> Self {
        Self(directory)
    }

    pub fn user() -> Option<Self> {
        let settings = crate::settings::user_path()?;
        Some(Self::new(settings.parent()?.join("blocks")))
    }

    pub fn valid_name(name: &str) -> bool {
        let name = name.trim();
        !name.is_empty() && name.len() <= 100 && !name.chars().any(char::is_control)
    }

    pub fn names(&self) -> Result<Vec<String>, String> {
        let entries = match std::fs::read_dir(&self.0) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(format!("无法读取块库：{error}")),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|e| format!("无法读取块库条目：{e}"))?;
            if entry.file_type().is_ok_and(|kind| kind.is_file())
                && let Some(name) = decode_name(&entry.path())
            {
                names.push(name);
            }
        }
        names.sort_unstable();
        Ok(names)
    }

    pub fn save(&self, name: &str, document: &Document) -> Result<(), String> {
        let path = self.path(name)?;
        if document.is_empty() {
            return Err("请先选择要保存的对象".into());
        }
        let text = json::encode(document, true).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.0).map_err(|e| format!("无法创建块库：{e}"))?;
        crate::write_new(&path, text.as_bytes()).map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => "已有同名块，请换一个名称".into(),
            _ => format!("无法保存块：{error}"),
        })
    }

    pub fn open(&self, name: &str) -> Result<Document, String> {
        let path = self.path(name)?;
        let text = std::fs::read_to_string(path).map_err(|e| format!("无法读取块：{e}"))?;
        let document = json::decode(&text, true).map_err(|failure| failure.error.to_string())?;
        if document.is_empty() {
            return Err("这个块没有可插入的对象".into());
        }
        Ok(document)
    }

    fn path(&self, name: &str) -> Result<PathBuf, String> {
        let name = name.trim();
        if !Self::valid_name(name) {
            return Err("请填写块名称，最多 100 个 UTF-8 字节".into());
        }
        let mut file = String::from("block-");
        for byte in name.bytes() {
            let _ = write!(file, "{byte:02x}");
        }
        file.push_str(".lto");
        Ok(self.0.join(file))
    }
}

fn decode_name(path: &Path) -> Option<String> {
    if path.extension()?.to_str()? != "lto" {
        return None;
    }
    let hex = path.file_stem()?.to_str()?.strip_prefix("block-")?;
    if hex.len() > 200
        || hex.len() % 2 != 0
        || !hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16))
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    let name = String::from_utf8(bytes).ok()?;
    (BlockLibrary::valid_name(&name) && name == name.trim()).then_some(name)
}
