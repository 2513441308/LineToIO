//! 应用外壳。参照 Excalidraw 的布局：
//!
//! - 画布铺满窗口，无边框
//! - 顶部居中悬浮圆角工具栏
//! - 左上角菜单按钮
//! - 左下角缩放胶囊
//! - 空画布时居中显示品牌与操作提示

use std::sync::Arc;

use egui::{Color32, CornerRadius, Margin, Rect, Stroke, Vec2};

use lineto_doc::ShapeKind;
use lineto_engine::Session;
use lineto_theme::Theme;

use crate::canvas::CanvasView;
use crate::toolbar::{Tool, Toolbar};

/// 主应用状态。
pub struct LineToIoApp {
    session: Session,
    canvas: CanvasView,
    toolbar: Toolbar,
    theme: Theme,
    fonts_installed: bool,
}

impl Default for LineToIoApp {
    fn default() -> Self {
        LineToIoApp::new()
    }
}

impl LineToIoApp {
    pub fn new() -> Self {
        let theme = Theme::light();
        let mut canvas = CanvasView::new();
        canvas.set_theme(theme);
        LineToIoApp {
            session: Session::new(),
            canvas,
            toolbar: Toolbar::new(),
            theme,
            fonts_installed: false,
        }
    }

    fn color(&self, rgba: [u8; 4]) -> Color32 {
        Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
    }

    /// egui 默认字体不含中文，加载 Windows 系统字体作为补充。
    ///
    /// 内存注意：`msyh.ttc` 是字体集合，含多个字重，整包加载会让 epaint 解析出
    /// 数倍的字形数据（实测约 37 MB 私有内存）。这里只取 index 0（常规体），
    /// 并且只挂到 `Proportional`，不重复挂到 `Monospace`——重复挂载会让两边
    /// 各维护一份字形缓存。
    fn ensure_fonts(&mut self, ctx: &egui::Context) {
        if self.fonts_installed {
            return;
        }
        let mut fonts = egui::FontDefinitions::default();
        // (路径, TTC 内的字体序号)。单字体文件序号恒为 0。
        // 优先单字体 TTF：`msyh.ttc` 是集合，整包解析的内存开销明显更大
        // （实测 TTC 约 37 MB，simhei 约 20 MB），界面字体用黑体足够。
        for (path, index) in [
            ("C:/Windows/Fonts/simhei.ttf", 0),
            ("C:/Windows/Fonts/msyh.ttc", 0),
        ] {
            if let Ok(bytes) = std::fs::read(path) {
                let mut data = egui::FontData::from_owned(bytes);
                data.index = index;
                fonts
                    .font_data
                    .insert("system_cjk".to_owned(), Arc::new(data));
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("system_cjk".to_owned());
                break;
            }
        }
        ctx.set_fonts(fonts);
        self.fonts_installed = true;
    }

    /// 悬浮面板样式：圆角、白底、柔和阴影。
    fn island_frame(&self) -> egui::Frame {
        egui::Frame::NONE
            .fill(self.color(self.theme.palette.island))
            .stroke(Stroke::new(1.0, Color32::from_black_alpha(12)))
            .corner_radius(CornerRadius::same(self.theme.radius.md as u8))
            .inner_margin(Margin::symmetric(6, 6))
    }

    /// 顶部居中工具栏。
    fn top_toolbar(&mut self, ctx: &egui::Context, screen: Rect) {
        let theme = self.theme;
        egui::Area::new(egui::Id::new("top_tools"))
            .fixed_pos(screen.center_top() + Vec2::new(0.0, 12.0))
            .pivot(egui::Align2::CENTER_TOP)
            .show(ctx, |ui| {
                self.island_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;

                        if tool_button(
                            ui,
                            &theme,
                            "V",
                            "选择",
                            matches!(self.toolbar.active, Tool::Select),
                        )
                        .clicked()
                        {
                            self.toolbar.active = Tool::Select;
                        }
                        ui.separator();
                        for (kind, glyph, label) in [
                            (ShapeKind::Rect, "□", "矩形"),
                            (ShapeKind::Diamond, "◇", "菱形"),
                            (ShapeKind::Ellipse, "○", "椭圆"),
                        ] {
                            let active = matches!(self.toolbar.active, Tool::Place(k) if k == kind);
                            if tool_button(ui, &theme, glyph, label, active).clicked() {
                                self.toolbar.active = Tool::Place(kind);
                            }
                        }
                        let connect_active = matches!(self.toolbar.active, Tool::Connect);
                        if tool_button(ui, &theme, "→", "箭头", connect_active).clicked() {
                            self.toolbar.active = Tool::Connect;
                        }
                        ui.separator();
                        if tool_button(ui, &theme, "T", "文字", false).clicked() {
                            // 文本工具留待下一轮。
                        }
                    });
                });
            });
    }

    /// 左上角菜单按钮。
    fn menu_button(&mut self, ctx: &egui::Context, screen: Rect) {
        let theme = self.theme;
        egui::Area::new(egui::Id::new("menu"))
            .fixed_pos(screen.left_top() + Vec2::new(16.0, 12.0))
            .show(ctx, |ui| {
                self.island_frame().show(ui, |ui| {
                    let _ = tool_button(ui, &theme, "☰", "菜单", false);
                });
            });
    }

    /// 左下角缩放胶囊。
    fn zoom_pill(&mut self, ctx: &egui::Context, screen: Rect) {
        let theme = self.theme;
        egui::Area::new(egui::Id::new("zoom"))
            .fixed_pos(screen.left_bottom() + Vec2::new(16.0, -16.0))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .show(ctx, |ui| {
                self.island_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let label = format!("{:.0}%", self.canvas.zoom * 100.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(label)
                                        .size(theme.typography.ui_small)
                                        .color(self.color(theme.palette.on_surface)),
                                )
                                .frame(false),
                            )
                            .on_hover_text("重置为 100%")
                            .clicked()
                        {
                            self.canvas.zoom = 1.0;
                        }
                        ui.separator();
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("适应")
                                        .size(theme.typography.ui_small)
                                        .color(self.color(theme.palette.on_surface)),
                                )
                                .frame(false),
                            )
                            .on_hover_text("回到原点并重置缩放")
                            .clicked()
                        {
                            self.canvas.zoom = 1.0;
                            self.canvas.offset_x = 0.0;
                            self.canvas.offset_y = 0.0;
                        }
                    });
                });
            });
    }

    /// 空画布的居中提示。
    fn empty_hint(&self, painter: &egui::Painter, screen: Rect) {
        if !self.session.doc().is_empty() {
            return;
        }
        let center = screen.center();
        painter.text(
            center - Vec2::new(0.0, 44.0),
            egui::Align2::CENTER_CENTER,
            "LINE TO IO",
            egui::FontId::proportional(28.0),
            self.color(self.theme.palette.brand),
        );
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            "从上方工具栏选一个形状，点击画布开始绘制",
            egui::FontId::proportional(13.0),
            self.color(self.theme.palette.text_muted),
        );
        painter.text(
            center + Vec2::new(0.0, 24.0),
            egui::Align2::CENTER_CENTER,
            "滚轮缩放 · 空格拖拽平移 · 选择工具拖动移动",
            egui::FontId::proportional(12.0),
            self.color([0xB8, 0xB8, 0xB8, 255]),
        );
    }
}

/// 工具栏按钮：符号 + 悬停提示 + 选中态。
fn tool_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    glyph: &str,
    tip: &str,
    active: bool,
) -> egui::Response {
    let fill = if active {
        Color32::from_rgba_unmultiplied(
            theme.palette.brand_light[0],
            theme.palette.brand_light[1],
            theme.palette.brand_light[2],
            theme.palette.brand_light[3],
        )
    } else {
        Color32::TRANSPARENT
    };
    let color = if active {
        Color32::from_rgba_unmultiplied(
            theme.palette.brand[0],
            theme.palette.brand[1],
            theme.palette.brand[2],
            theme.palette.brand[3],
        )
    } else {
        Color32::from_rgba_unmultiplied(
            theme.palette.on_surface[0],
            theme.palette.on_surface[1],
            theme.palette.on_surface[2],
            theme.palette.on_surface[3],
        )
    };
    ui.add(
        egui::Button::new(egui::RichText::new(glyph).size(14.0).color(color))
            .frame(false)
            .fill(fill)
            .min_size(Vec2::splat(32.0))
            .corner_radius(CornerRadius::same(theme.radius.sm as u8)),
    )
    .on_hover_text(tip)
}

impl eframe::App for LineToIoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.ensure_fonts(&ctx);
        ctx.set_visuals(egui::Visuals::light());

        let screen = ui.max_rect();
        let background = self.color(self.theme.palette.background);

        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(background))
            .show(ui, |ui| {
                self.canvas.show(ui, &mut self.session, &self.toolbar);
            });

        self.empty_hint(ui.painter(), screen);
        self.top_toolbar(&ctx, screen);
        self.menu_button(&ctx, screen);
        self.zoom_pill(&ctx, screen);
    }
}
