//! LineToIO 桌面程序入口。

use lineto_ui::LineToIoApp;

/// 窗口图标：与嵌进 exe 的图标同源，直接从 PNG 解码。
fn icon() -> Option<egui::IconData> {
    const PNG: &[u8] = include_bytes!("../../../assets/icon.png");
    eframe::icon_data::from_png_bytes(PNG).ok()
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([640.0, 400.0])
        .with_title("LineToIO")
        .with_taskbar(true);
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "LineToIO",
        options,
        Box::new(|cc| {
            #[cfg(windows)]
            if let Some(window) = cc.winit_window() {
                use winit::platform::windows::{IconExtWindows, WindowExtWindows};
                // Viewport 的 with_icon 只设置标题栏小图标；任务栏用 exe 的 ICO 资源。
                match winit::window::Icon::from_resource(1, None) {
                    Ok(icon) => window.set_taskbar_icon(Some(icon)),
                    Err(error) => eprintln!("加载 LineToIO 任务栏图标失败：{error}"),
                }
            }
            let _ = cc;
            Ok(Box::new(LineToIoApp::with_user_settings()))
        }),
    )
}
