//! Windows 标题栏着色。
//!
//! 系统默认标题栏是纯白（浅色模式），与浅色画布之间缺乏过渡，
//! 但深色标题栏更突兀。这里改用 DWM 在 Windows 11 上提供的标题栏自绘接口
//! （Windows 11 build 22000+），把标题栏染成工具栏同色，文字染成正文色。
//! 老旧系统上这些调用返回失败，静默忽略即可，窗口仍能正常显示。

use winit::platform::windows::{Color, WindowExtWindows};
use winit::window::Window;

/// 按主题把系统标题栏染成与悬浮面板一致的颜色。
pub(crate) fn tint(window: &Window, surface: [u8; 4], text: [u8; 4]) {
    window.set_title_background_color(Some(rgb(surface)));
    window.set_title_text_color(rgb(text));
    window.set_border_color(Some(rgb(surface)));
    window.set_theme(Some(winit::window::Theme::Light));
}

fn rgb(rgba: [u8; 4]) -> Color {
    Color::from_rgb(rgba[0], rgba[1], rgba[2])
}
