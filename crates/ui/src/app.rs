//! 应用外壳：顶部工具栏、左侧形状面板、主画布。

use std::sync::Arc;

use egui::Color32;

use lineto_doc::ShapeKind;
use lineto_engine::Session;

use crate::canvas::CanvasView;
use crate::toolbar::{Tool, Toolbar};

/// 主应用状态。
pub struct LineToIoApp {
    session: Session,
    canvas: CanvasView,
    toolbar: Toolbar,
    fonts_installed: bool,
}

impl Default for LineToIoApp {
    fn default() -> Self {
        LineToIoApp::new()
    }
}

impl LineToIoApp {
    pub fn new() -> Self {
        LineToIoApp {
            session: Session::new(),
            canvas: CanvasView::new(),
            toolbar: Toolbar::new(),
            fonts_installed: false,
        }
    }

    /// egui 默认字体不含中文，加载 Windows 系统字体作为补充。
    fn ensure_fonts(&mut self, ctx: &egui::Context) {
        if self.fonts_installed {
            return;
        }
        let mut fonts = egui::FontDefinitions::default();
        for path in [
            "C:/Windows/Fonts/msyh.ttc",
            "C:/Windows/Fonts/msyh.ttf",
            "C:/Windows/Fonts/simhei.ttf",
            "C:/Windows/Fonts/simsun.ttc",
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                fonts.font_data.insert(
                    "system_cjk".to_owned(),
                    Arc::new(egui::FontData::from_owned(bytes)),
                );
                for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    fonts
                        .families
                        .entry(family)
                        .or_default()
                        .push("system_cjk".to_owned());
                }
                break;
            }
        }
        ctx.set_fonts(fonts);
        self.fonts_installed = true;
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top_bar").exact_size(40.0).show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.add_space(8.0);
                if ui
                    .selectable_label(self.toolbar.is_select(), "选择")
                    .clicked()
                {
                    self.toolbar.active = Tool::Select;
                }
                let connecting = matches!(self.toolbar.active, Tool::Connect);
                if ui.selectable_label(connecting, "连线").clicked() {
                    self.toolbar.active = Tool::Connect;
                }
                ui.separator();
                ui.label("滚轮缩放 · 空格拖拽平移 · 拖动形状移动");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(format!("元素 {}", self.session.doc().elements().len()));
                });
            });
        });
    }

    fn side_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::left("shape_panel")
            .exact_size(120.0)
            .show(ui, |ui| {
                ui.add_space(8.0);
                ui.label("形状");
                ui.separator();
                for (kind, name) in [
                    (ShapeKind::Rect, "矩形"),
                    (ShapeKind::RoundedRect, "圆角矩形"),
                    (ShapeKind::Diamond, "菱形"),
                    (ShapeKind::Ellipse, "椭圆"),
                    (ShapeKind::Terminator, "起止框"),
                ] {
                    let selected = matches!(self.toolbar.active, Tool::Place(k) if k == kind);
                    if ui.selectable_label(selected, name).clicked() {
                        self.toolbar.active = Tool::Place(kind);
                    }
                }
            });
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        egui::Panel::bottom("bottom_bar")
            .exact_size(28.0)
            .show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if ui.button("－").clicked() {
                        self.canvas.zoom = (self.canvas.zoom / 1.2).max(0.1);
                    }
                    ui.label(format!("{:.0}%", self.canvas.zoom * 100.0));
                    if ui.button("＋").clicked() {
                        self.canvas.zoom = (self.canvas.zoom * 1.2).min(10.0);
                    }
                    if ui.button("适应").clicked() {
                        self.canvas.zoom = 1.0;
                        self.canvas.offset_x = 0.0;
                        self.canvas.offset_y = 0.0;
                    }
                });
            });
    }
}

impl eframe::App for LineToIoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.ensure_fonts(&ctx);
        ctx.set_visuals(egui::Visuals::light());

        self.top_bar(ui);
        self.side_bar(ui);
        self.bottom_bar(ui);

        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(Color32::from_rgb(0xF7, 0xF7, 0xF5)))
            .show(ui, |ui| {
                self.canvas.show(ui, &mut self.session, &self.toolbar);
            });
    }
}
