//! egui 前端。
//!
//! 本 crate 是唯一认识 egui 的 crate。其余 crate 只暴露数据和命令；
//! 换掉前端（例如将来做 Web 端）时，只需要替换这里。
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![forbid(unsafe_code)]

mod app;
mod brush;
mod canvas;
mod color_picker;
mod fonts;
mod shape_paint;
mod style_editor;
#[cfg(all(test, target_os = "windows"))]
mod text_ink;
#[cfg(target_os = "windows")]
mod titlebar;
mod toolbar;
mod ui_diagnostics;
mod ui_icons;
mod ui_style;
mod webpage;

pub use app::{CanvasDrop, DropContent, LineToIoApp};
pub use canvas::CanvasView;
pub use toolbar::{Tool, Toolbar};
pub use webpage::{WebPreview, WebPreviewEvent, WebPreviewHost};

/// 弹出打开对话框。非 Windows 平台暂无原生对话框，返回 `None`。
pub fn file_dialog_open() -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        lineto_io::dialog::pick_open()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// 弹出保存对话框。
pub fn file_dialog_save(current: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    #[cfg(windows)]
    {
        lineto_io::dialog::pick_save(current)
    }
    #[cfg(not(windows))]
    {
        let _ = current;
        None
    }
}
