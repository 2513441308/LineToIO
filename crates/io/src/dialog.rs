//! Windows 原生文件对话框。
//!
//! 用 `rfd` 调系统对话框，不自己画。文件过滤器只接受 `.lto`，
//! 保存时默认追加扩展名，避免用户写出无后缀文件。

use std::path::PathBuf;

use crate::FILE_EXTENSION;

pub fn pick_image() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("插入图像")
        .add_filter("PNG / JPEG", &["png", "jpg", "jpeg"])
        .pick_file()
}

pub fn pick_html() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("导入静态 HTML")
        .add_filter("HTML", &["html", "htm"])
        .pick_file()
}

/// 弹出"打开"对话框。用户取消时返回 `None`。
pub fn pick_open() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title("打开 LineToIO 文件")
        .add_filter("LineToIO 文件", &[FILE_EXTENSION])
        .add_filter("所有文件", &["*"])
        .pick_file()
}

/// 弹出"保存"对话框。`current` 是当前文件路径，作为默认位置。
pub fn pick_save(current: Option<&std::path::Path>) -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new()
        .set_title("保存 LineToIO 文件")
        .add_filter("LineToIO 文件", &[FILE_EXTENSION]);
    if let Some(path) = current {
        if let Some(dir) = path.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            dialog = dialog.set_file_name(name);
        }
    } else {
        dialog = dialog.set_file_name(format!("未命名.{FILE_EXTENSION}"));
    }
    let picked = dialog.save_file()?;
    // 用户没打扩展名时补上，避免生成无后缀文件。
    Some(if picked.extension().is_some() {
        picked
    } else {
        picked.with_extension(FILE_EXTENSION)
    })
}
