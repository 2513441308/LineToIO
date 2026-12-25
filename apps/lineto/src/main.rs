//! LineToIO 桌面程序入口。

use lineto_log::writer as log;
#[cfg(windows)]
mod automation;
#[cfg(windows)]
mod drop_target;
#[cfg(windows)]
mod web_preview;

use lineto_ui::LineToIoApp;

const PRODUCT_NAME: &str = env!("LINETO_PRODUCT_NAME");

/// 窗口图标：与嵌进 exe 的图标同源，直接从 PNG 解码。
fn icon() -> Option<egui::IconData> {
    const PNG: &[u8] = include_bytes!("../../../assets/icon.png");
    eframe::icon_data::from_png_bytes(PNG).ok()
}

fn main() -> eframe::Result<()> {
    let format = log::Format::from_env();
    let _log = log::init(format);
    tracing::event!(
        target: "app",
        tracing::Level::INFO,
        event = "app.startup",
        format = format.as_str()
    );
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1100.0, 720.0])
        .with_min_inner_size([640.0, 400.0])
        .with_title(PRODUCT_NAME)
        .with_taskbar(true);
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    #[cfg(windows)]
    let mut drop_registration = None;
    #[cfg(windows)]
    {
        viewport = viewport.with_drag_and_drop(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let result = eframe::run_native(
        PRODUCT_NAME,
        options,
        Box::new(|cc| {
            #[cfg(windows)]
            if let Some(window) = cc.winit_window() {
                use winit::platform::windows::{IconExtWindows, WindowExtWindows};
                // Viewport 的 with_icon 只设置标题栏小图标；任务栏用 exe 的 ICO 资源。
                match winit::window::Icon::from_resource(1, None) {
                    Ok(icon) => window.set_taskbar_icon(Some(icon)),
                    Err(_) => {
                        tracing::event!(
                            target: "app",
                            tracing::Level::WARN,
                            event = "app.icon_fallback",
                            result = "fallback",
                            reason = "icon_resource_unavailable"
                        );
                        eprintln!("加载 LineToIO 任务栏图标失败，已回退默认图标");
                    }
                }
            }
            let _ = cc;
            let app = LineToIoApp::with_user_settings();
            #[cfg(windows)]
            let app = {
                let mut app = app;
                if let Some(window) = cc.winit_window() {
                    match drop_target::Registration::attach(window, &cc.egui_ctx, &mut app) {
                        Ok(registration) => drop_registration = Some(registration),
                        Err(error) => {
                            tracing::warn!(target: "app", event = "app.canvas_drop.registration_failed", %error)
                        }
                    }
                }
                app.set_web_preview_host(web_preview::NativeWebPreview::new(cc.egui_ctx.clone()));
                if let Some(instance) = std::env::args()
                    .skip(1)
                    .find_map(|arg| arg.strip_prefix("--automation=").map(str::to_owned))
                    && let Err(error) = automation::attach(&mut app, cc.egui_ctx.clone(), &instance)
                {
                    eprintln!("Cannot enable LineToIO automation: {}", error);
                }
                app
            };
            Ok(Box::new(app))
        }),
    );
    if result.is_err() {
        tracing::event!(
            target: "app",
            tracing::Level::ERROR,
            event = "app.window_failed",
            result = "failed",
            reason = "window_start_failed"
        );
    } else {
        tracing::event!(
            target: "app",
            tracing::Level::INFO,
            event = "app.shutdown",
            result = "ok"
        );
    }
    result
}
