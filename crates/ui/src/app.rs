//! 应用外壳。参照 Excalidraw 的布局：
//!
//! - 画布铺满窗口，无边框
//! - 顶部居中悬浮圆角工具栏
//! - 左上角菜单按钮
//! - 左下角缩放胶囊
//! - 空画布时居中显示品牌与操作提示

#[path = "fonts.rs"]
mod fonts;

use egui::{Color32, CornerRadius, Margin, Rect, Response, Sense, Stroke, Vec2};

use lineto_doc::ShapeKind;
use lineto_engine::Session;
use lineto_theme::Theme;

use crate::canvas::CanvasView;
use crate::toolbar::{Tool, Toolbar};

/// 工具栏按钮边长，单位为逻辑像素。随系统缩放自动放大，触控也能按。
const TOOL_BUTTON_SIZE: f32 = 40.0;
/// 按钮符号字号相对边长比例。
const TOOL_GLYPH_RATIO: f32 = 0.45;

/// 主应用状态。
pub struct LineToIoApp {
    session: Session,
    canvas: CanvasView,
    toolbar: Toolbar,
    theme: Theme,
    style_editor: crate::style_editor::StyleEditor,
    fonts_installed: bool,
    /// 窗口标题栏是否已按主题重着色。
    titlebar_tinted: bool,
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
            style_editor: Default::default(),
            fonts_installed: false,
            titlebar_tinted: false,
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
        if let Err(error) = fonts::install(ctx) {
            eprintln!("{error}");
        }
        self.fonts_installed = true;
    }

    /// 让系统标题栏与浅色界面协调：浅灰底 + 深色文字。
    /// 只设置一次，失败（非 Win11）时静默跳过，不影响启动。
    #[cfg(target_os = "windows")]
    fn tint_titlebar(&mut self, frame: &eframe::Frame) {
        if self.titlebar_tinted {
            return;
        }
        if let Some(window) = frame.winit_window() {
            crate::titlebar::tint(
                window,
                self.theme.palette.island,
                self.theme.palette.on_surface,
            );
            self.titlebar_tinted = true;
        }
    }

    #[cfg(not(target_os = "windows"))]
    fn tint_titlebar(&mut self, _frame: &eframe::Frame) {}

    /// 悬浮面板样式：圆角、白底、细边框、柔和阴影。
    fn island_frame(&self) -> egui::Frame {
        self.island_frame_with(4)
    }

    /// 同上，可指定内边距。菜单只有一个按钮，用更小的边距收窄白框。
    fn island_frame_with(&self, margin: i8) -> egui::Frame {
        egui::Frame::NONE
            .fill(self.color(self.theme.palette.island))
            .stroke(Stroke::new(
                1.0,
                Color32::from_rgba_unmultiplied(
                    self.theme.palette.border[0],
                    self.theme.palette.border[1],
                    self.theme.palette.border[2],
                    140,
                ),
            ))
            .corner_radius(CornerRadius::same(self.theme.radius.lg as u8))
            .inner_margin(Margin::symmetric(margin, margin))
            .shadow(egui::epaint::Shadow {
                offset: [0, 2],
                blur: 8,
                spread: 0,
                color: Color32::from_black_alpha(16),
            })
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
                            "选择 (V)",
                            matches!(self.toolbar.active, Tool::Select),
                        )
                        .clicked()
                        {
                            self.toolbar.active = Tool::Select;
                        }
                        ui.add_space(2.0);
                        ui.separator();
                        ui.add_space(2.0);
                        for (kind, glyph, label) in [
                            (ShapeKind::Rect, "□", "矩形"),
                            (ShapeKind::RoundedRect, "▢", "圆角矩形"),
                            (ShapeKind::Terminator, "▱", "起止框"),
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
                        ui.add_space(2.0);
                        ui.separator();
                        ui.add_space(2.0);
                        if tool_button(
                            ui,
                            &theme,
                            "T",
                            "文字 (T)",
                            matches!(self.toolbar.active, Tool::Text),
                        )
                        .clicked()
                        {
                            self.toolbar.active = Tool::Text;
                        }
                    });
                });
            });
    }

    /// 左上角菜单按钮。
    fn menu_button(&mut self, ctx: &egui::Context, screen: Rect) {
        let theme = self.theme;
        egui::Area::new(egui::Id::new("menu"))
            .fixed_pos(screen.left_top() + Vec2::new(12.0, 12.0))
            .show(ctx, |ui| {
                self.island_frame_with(2).show(ui, |ui| {
                    if tool_button(ui, &theme, "☰", "样式设置", self.style_editor.open).clicked()
                    {
                        self.style_editor.open = !self.style_editor.open;
                    }
                });
            });
    }

    /// 左下角缩放胶囊。这里是缩放百分比唯一的显示位置。
    fn zoom_pill(&mut self, ctx: &egui::Context, screen: Rect) {
        let theme = self.theme;
        let percent = format!("{:.0}%", self.canvas.zoom * 100.0);
        egui::Area::new(egui::Id::new("zoom"))
            .fixed_pos(screen.left_bottom() + Vec2::new(12.0, -12.0))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .show(ctx, |ui| {
                self.island_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if flat_button(ui, &theme, "−", "缩小").clicked() {
                            self.canvas.nudge_zoom(0.8);
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new(percent)
                                        .size(theme.typography.ui_small)
                                        .color(self.color(theme.palette.on_surface)),
                                )
                                .frame(false)
                                .min_size(Vec2::new(48.0, TOOL_BUTTON_SIZE - 8.0)),
                            )
                            .on_hover_text("重置为 100%")
                            .clicked()
                        {
                            self.canvas.reset_zoom();
                        }
                        if flat_button(ui, &theme, "+", "放大").clicked() {
                            self.canvas.nudge_zoom(1.25);
                        }
                        ui.separator();
                        if ui
                            .add(
                                egui::Button::new(
                                    egui::RichText::new("适应")
                                        .size(theme.typography.ui_small)
                                        .color(self.color(theme.palette.on_surface)),
                                )
                                .frame(false)
                                .min_size(Vec2::new(36.0, TOOL_BUTTON_SIZE - 8.0)),
                            )
                            .on_hover_text("回到原点并重置缩放")
                            .clicked()
                        {
                            self.canvas.reset_view();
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
            "滚轮缩放 · 中键或空格拖拽平移 · 选择工具拖动移动",
            egui::FontId::proportional(12.0),
            self.color([0xB8, 0xB8, 0xB8, 255]),
        );
    }
}

/// 工具栏图标按钮：自绘，拥有完整的悬停/按下/选中三态。
///
/// 不用 `egui::Button` 是因为 `frame(false)` 会连背景填充一起丢掉，
/// 选中态和悬停态都没法表现。这里直接画圆角背景再画符号。
/// 尺寸以逻辑像素给出，系统缩放（125%、150%）由 egui 自动折算，
/// 因此高 DPI 屏上按钮会同步变大。
fn tool_button(ui: &mut egui::Ui, theme: &Theme, glyph: &str, tip: &str, active: bool) -> Response {
    let size = TOOL_BUTTON_SIZE;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());

    let fill = if active {
        color32(theme.palette.brand_light)
    } else if response.is_pointer_button_down_on() {
        color32(theme.palette.surface_low)
    } else if response.hovered() {
        color32(theme.palette.surface_mid)
    } else {
        Color32::TRANSPARENT
    };
    let color = if active {
        color32(theme.palette.brand)
    } else {
        color32(theme.palette.on_surface)
    };

    let painter = ui.painter();
    if fill != Color32::TRANSPARENT {
        painter.rect_filled(rect, CornerRadius::same(theme.radius.md as u8), fill);
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(size * TOOL_GLYPH_RATIO),
        color,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// 缩放胶囊里的文字按钮。
fn flat_button(ui: &mut egui::Ui, theme: &Theme, label: &str, tip: &str) -> Response {
    let h = TOOL_BUTTON_SIZE - 8.0;
    let mut resp = ui.add(
        egui::Button::new(
            egui::RichText::new(label)
                .size(theme.typography.ui_large)
                .color(color32(theme.palette.on_surface)),
        )
        .frame(false)
        .min_size(Vec2::new(h, h)),
    );
    if resp.hovered() {
        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tip)
}

fn color32(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
}

impl eframe::App for LineToIoApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.ensure_fonts(&ctx);
        self.tint_titlebar(frame);
        ctx.set_visuals(egui::Visuals::light());

        if !self.canvas.text_editor.is_open() && !ctx.egui_wants_keyboard_input() {
            ctx.input(|i| {
                if i.key_pressed(egui::Key::T) {
                    self.toolbar.active = Tool::Text;
                }
                if i.key_pressed(egui::Key::V) {
                    self.toolbar.active = Tool::Select;
                }
                if i.modifiers.command && i.key_pressed(egui::Key::Z) {
                    if i.modifiers.shift {
                        self.session.redo();
                    } else {
                        self.session.undo();
                    }
                } else if i.modifiers.command && i.key_pressed(egui::Key::Y) {
                    self.session.redo();
                }
                if i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace) {
                    self.session.execute(lineto_engine::Command::Delete {
                        ids: self.session.selection().ids().to_vec(),
                    });
                }
            });
        }
        let screen = ui.max_rect();
        let background = self.color(self.theme.palette.background);

        let editing = self.canvas.text_editor.is_open();
        self.canvas.text_editor.show(&ctx, &mut self.session);
        self.canvas.text_input_blocked = editing;
        self.style_editor
            .show(&ctx, &mut self.session, &mut self.canvas.new_style);
        self.canvas.style_preview = self.style_editor.preview();
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(background))
            .show(ui, |ui| {
                self.canvas.show(ui, &mut self.session, &self.toolbar);
            });

        self.empty_hint(ui.painter(), screen);
        if !editing {
            self.top_toolbar(&ctx, screen);
        }
        self.menu_button(&ctx, screen);
        self.zoom_pill(&ctx, screen);
    }
}
