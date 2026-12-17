//! LineToIO 桌面程序入口。

use lineto_ui::LineToIoApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([640.0, 400.0])
            .with_title("LineToIO"),
        ..Default::default()
    };
    eframe::run_native(
        "LineToIO",
        options,
        Box::new(|_cc| Ok(Box::new(LineToIoApp::new()))),
    )
}
