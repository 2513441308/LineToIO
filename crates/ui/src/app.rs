//! 应用外壳。参照 Excalidraw 的布局：
//!
//! - 画布铺满窗口，无边框
//! - 顶部居中悬浮圆角工具栏
//! - 左上角菜单按钮
//! - 左下角缩放胶囊
//! - 空画布时居中显示品牌与操作提示

use crate::fonts;

use egui::{Color32, CornerRadius, Rect, Response, Sense, Vec2};

use lineto_doc::ArrowHead;
#[cfg(test)]
use lineto_doc::ShapeKind;
use lineto_engine::Session;
use lineto_theme::Theme;

use crate::canvas::CanvasView;
use crate::toolbar::{ShapeGroup, ShapeVariants, Tool, ToolStyles, Toolbar, shape_label};
use crate::ui_icons::ToolbarIcon;
#[path = "main_menu.rs"]
mod main_menu;
#[path = "workspace_dialogs.rs"]
mod workspace_dialogs;
use workspace_dialogs::{Action, Dialog, WorkspaceDialogs};
#[path = "settings_editor.rs"]
mod settings_editor;
use lineto_io::settings::Preferences;
use settings_editor::SettingsEditor;

/// 工具栏按钮边长，单位为逻辑像素。随系统缩放自动放大，触控也能按。
const TOOL_BUTTON_SIZE: f32 = 40.0;
const TOOLBAR_HUB_RADIUS: f32 = 32.0;

#[cfg(test)]
type TestSavePicker =
    Box<dyn FnMut(Option<&std::path::Path>, &CanvasView) -> Option<std::path::PathBuf>>;

enum DocumentChange {
    New,
    Open(std::path::PathBuf),
    Close,
}

impl DocumentChange {
    fn event(&self) -> &'static str {
        match self {
            Self::New => "document.new_finished",
            Self::Open(_) => OPEN_FINISHED,
            Self::Close => "document.close_finished",
        }
    }
}

const OPEN_FINISHED: &str = "document.open_finished";

#[derive(Clone, Copy)]
enum UnsavedChoice {
    Save,
    Discard,
    Cancel,
}

/// Ctrl+V 组合键状态。
///
/// egui-winit 在系统剪贴板为空时会吞掉 V 的按下事件，只留下 V 释放事件；
/// 因此需要记住 Ctrl 是否曾在普通 V 未按下时按下，并结合 V 释放识别一次 Ctrl+V。
#[derive(Clone, Copy, Debug, Default)]
struct PasteChord {
    /// Ctrl 按下后进入待匹配状态，即使 Ctrl 先于 V 释放也保留到 V 释放或清理条件出现。
    armed: bool,
    /// 进入待匹配状态的时间，用于过期清理，避免状态长期残留。
    armed_at: f64,
    /// 上一事件时刻 Ctrl 是否处于按下状态。
    command_down: bool,
    /// 当前是否观察到不带 command 的普通 V 按下。
    plain_v_down: bool,
    /// 本次 Ctrl+V 是否已由真实 Paste 事件或按键按下路径处理。
    paste_handled: bool,
}

/// 主应用状态。
pub struct LineToIoApp {
    session: Session,
    canvas: CanvasView,
    web_host: Option<Box<dyn crate::WebPreviewHost>>,
    toolbar: Toolbar,
    toolbar_expanded: bool,
    toolbar_logo: Option<egui::TextureHandle>,
    /// 三类形状槽位各自记住的变体。
    shape_variants: ShapeVariants,
    pen_variant: Tool,
    tool_styles: ToolStyles,
    preferences: Preferences,
    settings: SettingsEditor,
    main_menu: main_menu::MainMenu,
    dialogs: WorkspaceDialogs,
    theme: Theme,
    style_editor: crate::style_editor::StyleEditor,
    fonts_installed: bool,
    font_choices: fonts::FontChoices,
    font_loader: Option<fonts::FontLoader>,
    /// 窗口标题栏是否已按主题重着色。
    titlebar_tinted: bool,
    /// 当前文件路径。`None` 表示还没保存过，`Ctrl+S` 会弹出另存为。
    file_path: Option<std::path::PathBuf>,
    pending_document_change: Option<(u64, DocumentChange)>,
    close_confirmed: bool,
    /// 剪贴板里暂存的元素快照。复制时整份拷贝，粘贴时分配新标识。
    clipboard: lineto_engine::DocumentFragment,
    /// Ctrl+V 组合键的跨帧状态，见 [`PasteChord`]。
    paste_chord: PasteChord,
    /// 最近一次文件操作的提示，显示在底栏并自动消失。
    file_notice: Option<(String, f64)>,
    /// 上一次已展示的布局告警；只在告警内容变化时写入提示条，避免每帧续期重绘。
    layout_warning_shown: Option<String>,
    /// 最近一次成功保存的操作编号，供「保存后继续打开/新建」作为上游操作。
    last_save_op: Option<u64>,
    /// 测试用保存对话框注入点；生产路径始终使用系统原生对话框。
    #[cfg(test)]
    save_picker: Option<TestSavePicker>,
}

impl Default for LineToIoApp {
    fn default() -> Self {
        LineToIoApp::new()
    }
}

impl LineToIoApp {
    pub fn new() -> Self {
        Self::with_settings(SettingsEditor::default(), Preferences::default())
    }

    pub fn with_user_settings() -> Self {
        let (settings, preferences) = SettingsEditor::load(lineto_io::settings::user_path());
        Self::with_settings(settings, preferences)
    }

    fn with_settings(settings: SettingsEditor, preferences: Preferences) -> Self {
        let theme = Theme::light();
        let mut canvas = CanvasView::new();
        canvas.set_theme(theme);
        canvas.preferences = preferences.canvas;
        canvas.shape_sizes = preferences.shapes.sizes;
        canvas.text_size = preferences.text.size;
        let tool_styles = ToolStyles::from_preferences(&preferences);
        let mut toolbar = Toolbar::new();
        toolbar.arrow_head = tool_styles.get(Tool::Connect).arrow_head;
        let file_notice = settings.load_error().map(|_| {
            (
                "设置加载失败，已使用默认值。详情见主菜单的设置。".to_owned(),
                0.0,
            )
        });
        LineToIoApp {
            session: Session::new(),
            canvas,
            web_host: None,
            toolbar,
            toolbar_expanded: true,
            toolbar_logo: None,
            shape_variants: ShapeVariants::default(),
            pen_variant: Tool::Pen,
            tool_styles,
            preferences,
            settings,
            main_menu: main_menu::MainMenu,
            dialogs: WorkspaceDialogs::default(),
            theme,
            style_editor: Default::default(),
            fonts_installed: false,
            font_choices: fonts::FontChoices {
                bundled: vec![lineto_doc::FontFamily::Sans],
                system: Vec::new(),
            },
            font_loader: None,
            titlebar_tinted: false,
            file_path: None,
            pending_document_change: None,
            close_confirmed: false,
            clipboard: Default::default(),
            paste_chord: PasteChord::default(),
            file_notice,
            layout_warning_shown: None,
            last_save_op: None,
            #[cfg(test)]
            save_picker: None,
        }
    }

    fn color(&self, rgba: [u8; 4]) -> Color32 {
        Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
    }

    /// 设置底栏提示，`now` 用于计算自动消失时间。
    fn notify(&mut self, now: f64, message: impl Into<String>) {
        self.file_notice = Some((message.into(), now));
    }

    /// 保存到当前路径；没有路径时走另存为。返回是否真的写盘。
    fn save(&mut self, ctx: &egui::Context, save_as: bool) -> bool {
        #[cfg(test)]
        if let Some(mut picker) = self.save_picker.take() {
            return self.save_with_picker(ctx, save_as, |current, canvas| picker(current, canvas));
        }
        self.save_with_picker(ctx, save_as, |current, _| crate::file_dialog_save(current))
    }

    /// 统一保存入口：需要弹保存对话框时，先取消形状拖动草稿再调用选择器。
    fn save_with_picker(
        &mut self,
        ctx: &egui::Context,
        save_as: bool,
        pick_save: impl FnOnce(Option<&std::path::Path>, &CanvasView) -> Option<std::path::PathBuf>,
    ) -> bool {
        let op = lineto_log::next_op();
        let doc = self.session.doc_version();
        let needs_dialog = save_as || self.file_path.is_none();
        let target = if needs_dialog {
            self.canvas.cancel_drag_drafts();
            pick_save(self.file_path.as_deref(), &self.canvas)
        } else {
            self.file_path.clone()
        };
        let Some(path) = target else {
            tracing::event!(
                target: "ui",
                tracing::Level::INFO,
                event = "document.save_finished",
                op = op,
                result = "cancelled",
                reason = "no_path_returned",
                doc = doc.packed()
            );
            return false; // 选择器未返回路径；无法断言一定是用户点了取消
        };
        let now = ctx.input(|i| i.time);
        let saved = lineto_log::with_op(op, || lineto_io::save(&path, self.session.doc()));
        match saved {
            Ok(()) => {
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("文件")
                    .to_owned();
                self.file_path = Some(path);
                // 保存点更新属于本次保存操作，不能脱离操作上下文。
                lineto_log::with_op(op, || self.session.mark_saved());
                self.last_save_op = Some(op);
                tracing::event!(
                    target: "ui",
                    tracing::Level::INFO,
                    event = "document.save_finished",
                    op = op,
                    result = "saved",
                    doc = self.session.doc_version().packed()
                );
                self.notify(now, format!("已保存：{name}"));
                true
            }
            Err(err) => {
                tracing::event!(
                    target: "ui",
                    tracing::Level::WARN,
                    event = "document.save_finished",
                    op = op,
                    result = "failed",
                    reason = "write_failed",
                    doc = doc.packed()
                );
                self.notify(now, format!("保存失败：{err}"));
                false
            }
        }
    }

    /// 打开文件并替换当前文档。
    fn open(&mut self, ctx: &egui::Context) {
        self.open_with_picker(ctx, crate::file_dialog_open);
    }

    fn open_with_picker(
        &mut self,
        ctx: &egui::Context,
        pick_open: impl FnOnce() -> Option<std::path::PathBuf>,
    ) {
        let op = lineto_log::next_op();
        self.canvas.cancel_drag_drafts();
        let Some(path) = pick_open() else {
            self.log_document_change(OPEN_FINISHED, op, "cancelled", "no_path_returned");
            return;
        };
        self.request_document_change(ctx, op, DocumentChange::Open(path));
    }

    #[cfg(any(windows, test))]
    fn insert_image_from_path(&mut self, ctx: &egui::Context, path: &std::path::Path) {
        match lineto_io::raster::open(path) {
            Ok(mut data) => {
                if let Some(existing) =
                    self.session
                        .doc()
                        .elements()
                        .iter()
                        .find_map(|element| match &element.kind {
                            lineto_doc::ElementKind::Image { data: existing, .. }
                                if existing.source() == data.source() =>
                            {
                                Some(existing.clone())
                            }
                            _ => None,
                        })
                {
                    data = existing;
                }
                self.toolbar.active = Tool::Select;
                self.canvas.begin_image_placement(data);
            }
            Err(error) => self.notify(ctx.input(|i| i.time), &error),
        }
    }

    fn new_document(&mut self, ctx: &egui::Context) {
        self.request_document_change(ctx, lineto_log::next_op(), DocumentChange::New);
    }

    fn request_document_change(&mut self, ctx: &egui::Context, op: u64, change: DocumentChange) {
        if self.pending_document_change.is_some() {
            self.log_document_change(change.event(), op, "blocked", "pending_document_change");
            return;
        }
        if self.canvas.text_editor.is_open() {
            self.log_document_change(change.event(), op, "blocked", "text_edit_active");
            self.notify(ctx.input(|i| i.time), "请先完成或取消文字编辑");
            return;
        }
        if self.session.has_unsaved_changes() {
            self.canvas.cancel_drag_drafts();
            egui::Popup::close_all(ctx);
            self.pending_document_change = Some((op, change));
        } else {
            self.apply_document_change(ctx, op, change);
        }
    }

    fn log_document_change(&self, event: &str, op: u64, result: &str, reason: &str) {
        tracing::event!(
            target: "ui",
            tracing::Level::INFO,
            event = event,
            op = op,
            result = result,
            reason = reason,
            doc = self.session.doc_version().packed()
        );
    }

    fn apply_document_change(&mut self, ctx: &egui::Context, op: u64, change: DocumentChange) {
        let event = change.event();
        let (doc, path, notice) = match change {
            DocumentChange::Close => {
                self.close_confirmed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                self.log_document_change(event, op, "requested", "close_requested");
                return;
            }
            DocumentChange::New => (lineto_doc::Document::new(), None, "已新建画布".to_owned()),
            DocumentChange::Open(path) => {
                let doc = match lineto_log::with_op(op, || lineto_io::open(&path)) {
                    Ok(doc) => doc,
                    Err(err) => {
                        tracing::event!(
                            target: "ui",
                            tracing::Level::WARN,
                            event = event,
                            op = op,
                            result = "failed",
                            reason = "decode_or_read_failed"
                        );
                        self.notify(ctx.input(|i| i.time), format!("打开失败：{err}"));
                        return;
                    }
                };
                let name = path.file_name().and_then(|v| v.to_str()).unwrap_or("文件");
                let notice = format!("已打开：{name}");
                (doc, Some(path), notice)
            }
        };
        self.canvas.reset_document_view();
        lineto_log::with_op(op, || self.session.load(doc));
        self.style_editor.reset_document();
        self.file_path = path;
        self.notify(ctx.input(|i| i.time), notice);
        self.log_document_change(event, op, "ok", "applied");
    }

    fn resolve_document_change(&mut self, ctx: &egui::Context, choice: UnsavedChoice) {
        let Some((op, change)) = self.pending_document_change.take() else {
            return;
        };
        match choice {
            UnsavedChoice::Save if self.save(ctx, false) => {
                // 保存后继续打开/新建：打开操作带上前一次保存为上游操作。
                match self.last_save_op {
                    Some(parent) => lineto_log::with_parent(parent, || {
                        self.apply_document_change(ctx, op, change)
                    }),
                    None => self.apply_document_change(ctx, op, change),
                }
            }
            UnsavedChoice::Discard => self.apply_document_change(ctx, op, change),
            UnsavedChoice::Save | UnsavedChoice::Cancel => {
                self.log_document_change(
                    change.event(),
                    op,
                    "cancelled",
                    if matches!(choice, UnsavedChoice::Save) {
                        "save_failed"
                    } else {
                        "user_cancelled"
                    },
                );
            }
        }
    }

    fn show_unsaved_dialog(&mut self, ctx: &egui::Context) {
        if self.pending_document_change.is_none() {
            return;
        }
        let response = egui::Modal::new(egui::Id::new("unsaved_document"))
            .frame(crate::ui_style::frame())
            .show(ctx, |ui| {
                ui.heading("当前画布有未保存的修改");
                ui.label("继续前是否保存当前画布？");
                ui.horizontal(|ui| {
                    for (choice, label) in [
                        (UnsavedChoice::Save, "保存"),
                        (UnsavedChoice::Discard, "不保存"),
                        (UnsavedChoice::Cancel, "取消"),
                    ] {
                        if crate::ui_style::button(
                            ui,
                            label,
                            matches!(choice, UnsavedChoice::Save),
                            egui::vec2(80.0, 32.0),
                        )
                        .clicked()
                        {
                            return Some(choice);
                        }
                    }
                    None
                })
                .inner
            });
        if let Some(choice) = response.inner {
            self.resolve_document_change(ctx, choice);
        } else if response.should_close() {
            self.resolve_document_change(ctx, UnsavedChoice::Cancel);
        }
    }

    /// 复制当前选中的元素到内部剪贴板。
    fn copy_selection(&mut self, ctx: &egui::Context) {
        let selected = self.session.selection().ids();
        if selected.is_empty() {
            return;
        }
        if let Some(elements) = self.session.copy_fragment(selected) {
            self.clipboard = elements;
        } else {
            self.notify(ctx.input(|i| i.time), "复制失败：无法确定箭头端点的位置");
        }
    }

    /// 粘贴内部剪贴板，整体偏移一点，避免与原对象完全重叠。
    fn paste_clipboard(&mut self) {
        if self.clipboard.is_empty() {
            return;
        }
        let offset = self.preferences.canvas.paste_offset;
        self.session.execute(lineto_engine::Command::PasteFragment {
            fragment: self.clipboard.clone(),
            layer: lineto_doc::LayerId::DEFAULT,
            dx: offset,
            dy: offset,
        });
    }

    fn apply_preferences(&mut self, preferences: Preferences) {
        let previous_style = self.tool_styles.get(self.toolbar.active);
        self.tool_styles
            .apply_preferences(&self.preferences, &preferences);
        if self.tool_styles.get(self.toolbar.active) != previous_style {
            self.style_editor.refresh_tool_preset();
        }
        self.toolbar.arrow_head = self.tool_styles.get(Tool::Connect).arrow_head;
        self.canvas.preferences = preferences.canvas;
        self.canvas.shape_sizes = preferences.shapes.sizes;
        self.canvas.text_size = preferences.text.size;
        if let Some(loader) = &self.font_loader {
            self.font_choices = loader.picker_choices(preferences.system_fonts.as_deref());
        }
        self.preferences = preferences;
        tracing::event!(
            target: "ui",
            tracing::Level::INFO,
            event = "settings.apply_result",
            result = "applied"
        );
    }

    /// 先载入随包 CJK 基础字体，后台补充 Windows 字体候选。
    fn ensure_fonts(&mut self, ctx: &egui::Context) {
        if self.fonts_installed {
            return;
        }
        let loader = fonts::FontLoader::install(ctx);
        self.font_choices = loader.picker_choices(self.preferences.system_fonts.as_deref());
        self.font_loader = Some(loader);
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
        crate::ui_style::frame().inner_margin(egui::Margin::same(margin))
    }

    /// 顶部居中工具栏。
    fn top_toolbar(&mut self, ctx: &egui::Context, screen: Rect) {
        let theme = self.theme;
        let center = screen.center_top() + Vec2::new(0.0, TOOLBAR_HUB_RADIUS);
        let progress = ctx.animate_bool_with_time(
            egui::Id::new("top_tools_extension"),
            self.toolbar_expanded,
            0.42,
        );
        let tools_enabled =
            self.pending_document_change.is_none() && !self.canvas.text_editor.is_open();
        let mut bounds = Rect::NOTHING;
        if progress > 0.0 {
            bounds = toolbar_wing(ctx, screen, center, progress, true, tools_enabled, |ui| {
                self.left_toolbar_tools(ui, ctx, &theme);
            })
            .union(toolbar_wing(
                ctx,
                screen,
                center,
                progress,
                false,
                tools_enabled,
                |ui| {
                    self.right_toolbar_tools(ui, ctx, &theme);
                },
            ));
        }
        let button = self.toolbar_hub(ctx, center, progress);
        if button.clicked() {
            self.toolbar_expanded = !self.toolbar_expanded;
            egui::Popup::close_all(ctx);
            ctx.request_repaint();
        }
        ctx.data_mut(|data| {
            data.insert_temp(egui::Id::new("top_tools_rect"), bounds.union(button.rect));
        });
    }

    fn toolbar_hub(&mut self, ctx: &egui::Context, center: egui::Pos2, progress: f32) -> Response {
        let theme = self.theme;
        let diameter = 2.0 * TOOLBAR_HUB_RADIUS;
        let tip = if self.toolbar_expanded {
            "收起工具栏"
        } else {
            "展开工具栏"
        };
        egui::Area::new(egui::Id::new("top_tools_hub"))
            .fixed_pos(center)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_size(Vec2::splat(diameter))
            .fade_in(false)
            .show(ctx, |ui| {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::splat(diameter), Sense::click());
                let radius = CornerRadius::same(TOOLBAR_HUB_RADIUS as u8);
                let painter = ui.painter();
                painter.add(crate::ui_style::shadow().as_shape(rect, radius));
                painter.circle(
                    rect.center(),
                    TOOLBAR_HUB_RADIUS - 0.5,
                    color32(if response.hovered() {
                        theme.palette.surface_mid
                    } else {
                        theme.palette.island
                    }),
                    egui::Stroke::new(1.0, color32(theme.palette.border)),
                );
                if self.toolbar_logo.is_none()
                    && let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!(
                        "../../../assets/icon.png"
                    ))
                {
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [icon.width as usize, icon.height as usize],
                        &icon.rgba,
                    );
                    self.toolbar_logo =
                        Some(ctx.load_texture("LineToIO", image, egui::TextureOptions::LINEAR));
                }
                if let Some(logo) = &self.toolbar_logo {
                    painter.image(
                        logo.id(),
                        Rect::from_center_size(rect.center(), Vec2::splat(TOOL_BUTTON_SIZE)),
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                if progress > 0.0 && progress < 1.0 {
                    let stroke = egui::Stroke::new(2.0, color32(theme.palette.brand));
                    for tooth in 0..12 {
                        let angle = (tooth as f32 / 12.0 + progress * 0.75) * std::f32::consts::TAU;
                        let spoke = Vec2::angled(angle);
                        painter.line_segment(
                            [rect.center() + 25.0 * spoke, rect.center() + 29.0 * spoke],
                            stroke,
                        );
                    }
                }
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tip)
                });
                response
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tip)
            })
            .inner
    }

    fn left_toolbar_tools(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, theme: &Theme) {
        let locked = self.selection_is_locked();
        let lock = ui.add_enabled_ui(
            self.toolbar.is_select() && Action::ToggleLock.enabled(&self.session, false),
            |ui| {
                tool_button(
                    ui,
                    theme,
                    ToolbarIcon::Lock(locked),
                    if locked {
                        "解锁所选对象"
                    } else {
                        "锁定所选对象"
                    },
                    locked,
                    None,
                )
            },
        );
        if lock.inner.clicked() {
            self.execute_action(ctx, Action::ToggleLock);
        }
        ui.separator();
        if tool_button(
            ui,
            theme,
            ToolbarIcon::Select,
            "选择",
            matches!(self.toolbar.active, Tool::Select),
            Tool::Select.shortcut_text(&self.preferences.tool_keys),
        )
        .clicked()
        {
            self.toolbar.active = Tool::Select;
        }
        ui.add_space(2.0);
        ui.separator();
        ui.add_space(2.0);
        // 每类形状占一个槽位；左键只选当前变体，右键展开变体菜单。
        for group in ShapeGroup::ALL {
            let kind = self.shape_variants.get(group);
            let label = shape_label(kind);
            let active = matches!(self.toolbar.active, Tool::Place(k) if k == kind);
            let response = tool_button(
                ui,
                theme,
                ToolbarIcon::Shape(kind),
                label,
                active,
                Tool::Place(kind).shortcut_text(&self.preferences.tool_keys),
            );
            shape_variant_menu(
                &response,
                group,
                &mut self.shape_variants,
                &mut self.toolbar,
            );
        }
    }

    fn right_toolbar_tools(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, theme: &Theme) {
        // 两翼同宽；右侧较少的工具靠外排布，给中间图标留出空间。
        ui.add_space(42.0);
        let connect_active = matches!(self.toolbar.active, Tool::Connect);
        let connect = tool_button(
            ui,
            theme,
            ToolbarIcon::Arrow(self.toolbar.arrow_head),
            "箭头",
            connect_active,
            Tool::Connect.shortcut_text(&self.preferences.tool_keys),
        );
        if connect.clicked() {
            self.toolbar.active = Tool::Connect;
        }
        if let Some(head) = arrow_variant_menu(&connect, &mut self.toolbar) {
            let mut style = self.tool_styles.get(Tool::Connect);
            style.arrow_head = head;
            self.tool_styles.set(Tool::Connect, style);
        }
        if tool_button(
            ui,
            theme,
            ToolbarIcon::Text,
            "文字",
            matches!(self.toolbar.active, Tool::Text),
            Tool::Text.shortcut_text(&self.preferences.tool_keys),
        )
        .clicked()
        {
            self.toolbar.active = Tool::Text;
        }
        for (tool, icon, label) in [
            (
                self.pen_variant,
                pen_icon(self.pen_variant),
                self.pen_variant.pen_label(),
            ),
            (Tool::Eraser, ToolbarIcon::Eraser, "橡皮"),
        ] {
            let response = tool_button(
                ui,
                theme,
                icon,
                label,
                self.toolbar.active == tool,
                tool.shortcut_text(&self.preferences.tool_keys),
            );
            let variant = if matches!(tool, Tool::Pen | Tool::SmartPen) {
                pen_variant_menu(&response, self.pen_variant)
            } else {
                None
            };
            if let Some(chosen) = variant.or_else(|| response.clicked().then_some(tool)) {
                self.execute_action(ctx, Action::Tool(chosen));
            }
        }
    }

    /// 左上角菜单按钮。
    fn menu_button(&mut self, ctx: &egui::Context, screen: Rect) -> Rect {
        let theme = self.theme;
        let mut response = None;
        let menu = egui::Area::new(egui::Id::new("menu"))
            .fixed_pos(screen.left_top() + Vec2::splat(theme.spacing.md))
            .show(ctx, |ui| {
                self.island_frame_with(2).show(ui, |ui| {
                    response = Some(tool_button(
                        ui,
                        &theme,
                        ToolbarIcon::Menu,
                        "主菜单",
                        false,
                        None,
                    ));
                });
            });
        if let Some(response) = response
            && let Some(action) = self
                .main_menu
                .show(&response, self.canvas.text_editor.is_open())
        {
            self.execute_action(ctx, action);
        }
        menu.response.rect
    }

    fn selection_is_locked(&self) -> bool {
        let ids = self.session.selection().ids();
        !ids.is_empty()
            && ids.iter().all(|id| {
                self.session
                    .doc()
                    .elements()
                    .get(*id)
                    .is_some_and(|e| e.locked)
            })
    }

    fn execute_action(&mut self, ctx: &egui::Context, action: Action) {
        if self.pending_document_change.is_some()
            || (self.canvas.has_smart_pen_draft()
                && matches!(
                    action,
                    Action::Undo | Action::Redo | Action::Delete | Action::ToggleLock
                ))
            || !action.enabled(&self.session, self.canvas.text_editor.is_open())
        {
            return;
        }
        if !action_keeps_shape_drag(&action) {
            self.canvas.cancel_drag_drafts();
        }
        let return_focus = self
            .canvas
            .text_editor
            .is_open()
            .then_some(egui::Id::new("document_text_draft"));
        match action {
            Action::Tool(tool) => {
                if let Tool::Place(kind) = tool {
                    self.shape_variants
                        .set(crate::toolbar::shape_tool(kind).group, kind);
                }
                if matches!(tool, Tool::Pen | Tool::SmartPen) {
                    self.pen_variant = tool;
                }
                self.toolbar.active = tool;
            }
            Action::Undo => self.session.undo(),
            Action::Redo => self.session.redo(),
            Action::Delete => {
                self.session.execute(lineto_engine::Command::Delete {
                    ids: self.session.selection().ids().to_vec(),
                });
            }
            Action::ToggleLock => {
                self.session.execute(lineto_engine::Command::SetLocked {
                    ids: self.session.selection().ids().to_vec(),
                    locked: !self.selection_is_locked(),
                });
            }
            Action::ZoomIn => self.canvas.nudge_zoom(1.25),
            Action::ZoomOut => self.canvas.nudge_zoom(0.8),
            Action::ResetView => self.canvas.reset_view(),
            Action::Commands => self.dialogs.open(ctx, Dialog::Commands, return_focus),
            Action::Settings => {
                self.settings.begin(&self.preferences);
                self.dialogs.open(ctx, Dialog::Settings, return_focus);
            }
            Action::Help => self.dialogs.open(ctx, Dialog::Help, return_focus),
            Action::New => self.new_document(ctx),
            Action::Open => self.open(ctx),
            Action::RenameFrame => self.dialogs.open_frame_name(ctx, &self.session),
            Action::ImportMermaid => self.dialogs.open(ctx, Dialog::ImportMermaid, return_focus),
            Action::EmbedWebpage => self.dialogs.open(ctx, Dialog::EmbedWebpage, return_focus),
            Action::InsertImage =>
            {
                #[cfg(windows)]
                if let Some(path) = lineto_io::dialog::pick_image() {
                    self.insert_image_from_path(ctx, &path);
                }
            }
            Action::Save => {
                self.save(ctx, false);
            }
            Action::SaveAs => {
                self.save(ctx, true);
            }
        }
    }

    /// 左下角缩放胶囊。这里是缩放百分比唯一的显示位置。
    fn zoom_pill(&mut self, ctx: &egui::Context, screen: Rect) -> Rect {
        let theme = self.theme;
        let percent = format!("{:.0}%", self.canvas.zoom * 100.0);
        let left = screen.left_bottom() + Vec2::new(theme.spacing.md, -theme.spacing.md);
        let response = egui::Area::new(egui::Id::new("zoom"))
            .fixed_pos(left)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .show(ctx, |ui| {
                self.island_frame().show(ui, |ui| {
                    if self.canvas.text_editor.is_open() || self.dialogs.is_open() {
                        ui.disable();
                    }
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if zoom_button(ui, &theme, false, "缩小").clicked() {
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
                        if zoom_button(ui, &theme, true, "放大").clicked() {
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
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("zoom_rect"), response.response.rect);
        });
        response.response.rect
    }

    fn history_controls(&mut self, ctx: &egui::Context, screen: Rect, left: f32) -> Rect {
        let mut action = None;
        let enabled = self.pending_document_change.is_none()
            && !self.dialogs.is_open()
            && !self.canvas.has_smart_pen_draft();
        let history = egui::Area::new(egui::Id::new("history_controls"))
            .fixed_pos(egui::pos2(left, screen.bottom() - self.theme.spacing.md))
            .pivot(egui::Align2::LEFT_BOTTOM)
            .show(ctx, |ui| {
                self.island_frame().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.horizontal(|ui| {
                        for item in &workspace_dialogs::HISTORY {
                            let value = item.entry.action;
                            if crate::ui_style::icon_button(
                                ui,
                                item.id,
                                item.entry.icon,
                                &item.tooltip(),
                                enabled
                                    && value
                                        .enabled(&self.session, self.canvas.text_editor.is_open()),
                            )
                            .clicked()
                            {
                                action = Some(value);
                            }
                        }
                    });
                });
            });
        if let Some(action) = action {
            self.execute_action(ctx, action);
        }
        history.response.rect
    }

    /// 底栏文件操作提示。3 秒后自动消失，不挡住画布中央。
    fn file_notice_bar(&mut self, ctx: &egui::Context, screen: Rect) {
        /// 提示保留时间，秒。
        const HOLD: f64 = 3.0;
        let now = ctx.input(|i| i.time);
        let Some((text, shown_at)) = &self.file_notice else {
            return;
        };
        if now - shown_at > HOLD {
            self.file_notice = None;
            return;
        }
        let text = text.clone();
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        egui::Area::new(egui::Id::new("file_notice"))
            .fixed_pos(screen.center_bottom() + Vec2::new(0.0, -12.0))
            .pivot(egui::Align2::CENTER_BOTTOM)
            .interactable(false)
            .show(ctx, |ui| {
                self.island_frame().show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(text)
                            .size(self.theme.typography.ui_small)
                            .color(self.color(self.theme.palette.on_surface)),
                    );
                });
            });
    }

    /// 空画布的居中提示。
    fn empty_hint(&self, painter: &egui::Painter, screen: Rect) {
        if !self.session.doc().is_empty()
            || self.canvas.text_editor.is_open()
            || self.canvas.has_creation_preview()
        {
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
            crate::ui_style::font(painter.ctx(), self.theme.typography.ui_size),
            self.color(self.theme.palette.text_muted),
        );
        painter.text(
            center + Vec2::new(0.0, 24.0),
            egui::Align2::CENTER_CENTER,
            "滚轮缩放 · 中键或空格拖拽平移 · 选择工具拖动移动",
            crate::ui_style::font(painter.ctx(), self.theme.typography.ui_small),
            self.color(self.theme.palette.text_muted),
        );
    }
}

/// 箭头组：左键沿用当前头型，右键展开无头/有头/双头菜单。
fn arrow_variant_menu(response: &Response, toolbar: &mut Toolbar) -> Option<ArrowHead> {
    let popup_id = egui::Popup::default_response_id(response);
    let set_open = response
        .secondary_clicked()
        .then_some(egui::SetOpenCommand::Bool(true));
    let mut chosen = None;
    let _ = crate::ui_style::anchored_menu(response, set_open, |ui| {
        ui.set_width(150.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (head, label) in [
            (ArrowHead::None, "无头箭头"),
            (ArrowHead::End, "有头箭头"),
            (ArrowHead::Both, "双头箭头"),
        ] {
            let selected = toolbar.arrow_head == head;
            if crate::ui_style::menu_item_with(
                ui,
                |painter, center, color| {
                    crate::shape_paint::paint_arrow_icon(painter, head, center, color)
                },
                label,
                selected.then_some("✓"),
                true,
                selected,
            )
            .clicked()
            {
                chosen = Some(head);
            }
        }
    });
    if let Some(head) = chosen {
        toolbar.arrow_head = head;
        toolbar.active = Tool::Connect;
        egui::Popup::close_id(&response.ctx, popup_id);
        Some(head)
    } else {
        None
    }
}

fn pen_variant_menu(response: &Response, current: Tool) -> Option<Tool> {
    let open = response
        .secondary_clicked()
        .then_some(egui::SetOpenCommand::Bool(true));
    let mut chosen = None;
    let _ = crate::ui_style::anchored_menu(response, open, |ui| {
        ui.set_width(150.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        for tool in [Tool::Pen, Tool::SmartPen] {
            if crate::ui_style::menu_item_with(
                ui,
                |painter, center, color| pen_icon(tool).paint(painter, center, color),
                tool.pen_label(),
                (current == tool).then_some("✓"),
                true,
                current == tool,
            )
            .clicked()
            {
                chosen = Some(tool);
            }
        }
    });
    if chosen.is_some() {
        egui::Popup::close_id(&response.ctx, egui::Popup::default_response_id(response));
    }
    chosen
}

fn pen_icon(tool: Tool) -> ToolbarIcon {
    if tool == Tool::SmartPen {
        ToolbarIcon::SmartPen
    } else {
        ToolbarIcon::Pen
    }
}

/// 工具栏图标按钮：自绘，拥有完整的悬停/按下/选中三态。
///
/// 不用 `egui::Button` 是因为 `frame(false)` 会连背景填充一起丢掉，
/// 选中态和悬停态都没法表现。这里直接画圆角背景再画符号。
/// 尺寸以逻辑像素给出，系统缩放（125%、150%）由 egui 自动折算，
/// 因此高 DPI 屏上按钮会同步变大。
fn toolbar_wing(
    ctx: &egui::Context,
    screen: Rect,
    center: egui::Pos2,
    progress: f32,
    left: bool,
    tools_enabled: bool,
    add_tools: impl FnOnce(&mut egui::Ui),
) -> Rect {
    const WIDTH: f32 = 224.0;
    const HEIGHT: f32 = TOOL_BUTTON_SIZE + 10.0;
    let sign = if left { -1.0 } else { 1.0 };
    // 每个链节的末段减速，左右同速向中心进出。
    let step = progress * 10.0;
    let within_step = step.fract();
    let travel = (step.floor() + within_step * within_step * (3.0 - 2.0 * within_step)) / 10.0;
    let edge = center.x + sign * egui::lerp(15.0..=TOOLBAR_HUB_RADIUS + 2.0, travel);
    let outer = edge + sign * WIDTH * travel;
    let y = center.y - HEIGHT / 2.0;
    let x = if left { outer } else { outer - WIDTH };
    let clip = if left {
        screen.with_max_x(edge)
    } else {
        screen.with_min_x(edge)
    };
    let interactive = travel == 1.0;
    let label = if left {
        "top_tools_left"
    } else {
        "top_tools_right"
    };
    let area = egui::Area::new(egui::Id::new(label))
        .fixed_pos(egui::pos2(x, y))
        .default_size(Vec2::new(WIDTH, HEIGHT))
        .constrain(false)
        .fade_in(false)
        .interactable(interactive)
        .show(ctx, |ui| {
            ui.set_clip_rect(clip);
            crate::ui_style::Card::new()
                .width(WIDTH - 10.0)
                .padding(4)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.add_enabled_ui(tools_enabled && interactive, add_tools);
                    });
                });
            if !interactive {
                // 链条沿着浮层底边回收，主按钮在运动结束后恢复响应。
                let rail =
                    crate::ui_style::color(Theme::light().palette.brand).gamma_multiply(0.45);
                let rail_y = y + HEIGHT - 3.0;
                let interval = 12.0;
                let phase = (1.0 - travel) * WIDTH % interval;
                for tooth in 0..(WIDTH / interval) as usize {
                    let x = outer - sign * (interval * tooth as f32 + phase);
                    ui.painter().rect_filled(
                        Rect::from_center_size(egui::pos2(x, rail_y), Vec2::new(7.0, 3.0)),
                        CornerRadius::same(1),
                        rail,
                    );
                }
            }
        });
    area.response.rect.intersect(clip)
}

fn tool_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    icon: ToolbarIcon,
    tip: &str,
    active: bool,
    shortcut: Option<&str>,
) -> Response {
    let size = TOOL_BUTTON_SIZE;
    let (button_rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let scale = crate::ui_style::motion_scale(ui, &response, response.is_pointer_button_down_on());
    let rect = egui::Rect::from_center_size(button_rect.center(), button_rect.size() * scale);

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
    icon.paint(painter, rect.center(), color);
    if let Some(key) = shortcut {
        painter.text(
            button_rect.right_bottom() - Vec2::new(2.0, 1.0),
            egui::Align2::RIGHT_BOTTOM,
            key,
            crate::ui_style::font(ui.ctx(), theme.typography.ui_small * 0.75),
            color32(theme.palette.text_muted).gamma_multiply(0.52),
        );
    }
    let tip = shortcut.map_or_else(|| tip.to_owned(), |key| format!("{tip} ({key})"));
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &tip));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// 缩放组中的加减图标与相邻工具使用一致的线宽。
fn zoom_button(ui: &mut egui::Ui, theme: &Theme, zoom_in: bool, tip: &str) -> Response {
    let h = TOOL_BUTTON_SIZE - 8.0;
    let response = ui.add(egui::Button::new("").frame(false).min_size(Vec2::splat(h)));
    let center = response.rect.center();
    let stroke = egui::Stroke::new(1.5, color32(theme.palette.on_surface));
    let horizontal = Vec2::new(5.0, 0.0);
    ui.painter()
        .line_segment([center - horizontal, center + horizontal], stroke);
    if zoom_in {
        let vertical = Vec2::new(0.0, 5.0);
        ui.painter()
            .line_segment([center - vertical, center + vertical], stroke);
    }
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tip));
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// 形状组槽位：左键只选中当前变体，右键才展开变体菜单。
fn shape_variant_menu(
    response: &Response,
    group: ShapeGroup,
    variants: &mut ShapeVariants,
    toolbar: &mut Toolbar,
) {
    let members = group.members();
    let popup_id = egui::Popup::default_response_id(response);
    if response.clicked() {
        toolbar.active = Tool::Place(variants.get(group));
        egui::Popup::close_id(&response.ctx, popup_id);
        return;
    }
    let set_open = if response.secondary_clicked() {
        Some(egui::SetOpenCommand::Bool(true))
    } else {
        None
    };
    let mut chosen = None;
    let _ = crate::ui_style::anchored_menu(response, set_open, |ui| {
        ui.set_width(150.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        let current = variants.get(group);
        for kind in members {
            let selected = kind == current;
            if crate::ui_style::menu_item_with(
                ui,
                |painter, center, color| {
                    crate::shape_paint::paint_icon(painter, kind, center, color)
                },
                shape_label(kind),
                selected.then_some("✓"),
                true,
                selected,
            )
            .clicked()
            {
                chosen = Some(kind);
            }
        }
    });
    if let Some(kind) = chosen {
        variants.set(group, kind);
        toolbar.active = Tool::Place(kind);
        egui::Popup::close_id(&response.ctx, popup_id);
    }
}

fn color32(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn action_keeps_shape_drag(action: &Action) -> bool {
    matches!(
        action,
        Action::ZoomIn | Action::ZoomOut | Action::ResetView | Action::Save
    )
}

impl eframe::App for LineToIoApp {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if !self.close_confirmed && ctx.input(|i| i.viewport().close_requested()) {
            let op = lineto_log::next_op();
            if self.session.has_unsaved_changes() || self.canvas.text_editor.is_open() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.request_document_change(ctx, op, DocumentChange::Close);
                ctx.request_repaint();
            } else {
                self.close_confirmed = true;
                self.log_document_change(
                    DocumentChange::Close.event(),
                    op,
                    "requested",
                    "close_requested",
                );
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.ensure_fonts(ui.ctx());
        self.tint_titlebar(frame);
        self.show_contents(ui);
        self.update_web_preview(ui.ctx(), frame);
    }
}

impl LineToIoApp {
    pub fn set_web_preview_host(&mut self, host: impl crate::WebPreviewHost + 'static) {
        self.web_host = Some(Box::new(host));
    }

    fn update_web_preview(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let blocked = self.dialogs.is_open()
            || self.pending_document_change.is_some()
            || egui::Popup::is_any_open(ctx)
            || self.canvas.text_editor.is_open();
        if blocked {
            self.hide_web_preview();
            return;
        }
        use crate::webpage::CardStatus;

        self.canvas.webpage.cards.retain(|id, _| {
            self.session
                .doc()
                .elements()
                .get(*id)
                .is_some_and(|element| {
                    matches!(element.kind, lineto_doc::ElementKind::Webpage { .. })
                })
        });
        let previews = self.canvas.webpage_previews(&self.session, ctx);
        let events = match self.web_host.as_mut() {
            Some(host) => host.update(frame, &previews),
            None => previews
                .iter()
                .map(|preview| {
                    (
                        preview.id,
                        crate::WebPreviewEvent::Failed("当前平台无法在卡片内显示网页".into()),
                    )
                })
                .collect(),
        };
        for (id, event) in events {
            let status = match event {
                crate::WebPreviewEvent::Loading => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    CardStatus::Loading
                }
                crate::WebPreviewEvent::Loaded => CardStatus::Loaded,
                crate::WebPreviewEvent::Exit => {
                    self.canvas.webpage.cards.remove(&id);
                    ctx.request_repaint();
                    continue;
                }
                crate::WebPreviewEvent::Failed(error) => CardStatus::Error(error),
            };
            if self.canvas.webpage.cards.get(&id) != Some(&status) {
                self.canvas.webpage.cards.insert(id, status);
                ctx.request_repaint();
            }
        }
    }

    fn hide_web_preview(&mut self) {
        if let Some(host) = self.web_host.as_mut() {
            host.hide();
        }
    }

    /// 实际窗口与输入回归共用完整工作区入口。
    fn show_contents(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let frame_version = self.session.doc_version();
        self.canvas
            .trace_arrow_frame("workspace-in", &ctx, self.toolbar.active, &self.session);
        crate::ui_style::install(&ctx);
        crate::ui_diagnostics::begin_frame(&ctx);
        if let Some(loader) = &mut self.font_loader {
            if loader.poll(&ctx) {
                self.font_choices = loader.picker_choices(self.preferences.system_fonts.as_deref());
            }
            for e in self.session.doc().elements().iter() {
                if matches!(&e.kind, lineto_doc::ElementKind::Shape{text,..}|lineto_doc::ElementKind::Text{text,..} if !text.is_empty())
                {
                    loader.request(&e.style.font_family, &ctx);
                    if e.style.font_weight == lineto_doc::FontWeight::Bold {
                        loader.request_bold(&e.style.font_family, &ctx);
                    }
                    for run in e.kind.text_runs() {
                        let family = run
                            .style
                            .font_family
                            .as_ref()
                            .unwrap_or(&e.style.font_family);
                        loader.request(family, &ctx);
                        if run.style.font_weight.unwrap_or(e.style.font_weight)
                            == lineto_doc::FontWeight::Bold
                        {
                            loader.request_bold(family, &ctx);
                        }
                    }
                }
            }
        }
        self.dialogs
            .restore_focus(&ctx, self.canvas.text_editor.is_open());
        if self.pending_document_change.is_none()
            && !self.dialogs.is_open()
            && ctx.input_mut(|i| Action::Commands.consume_shortcut(i))
        {
            self.execute_action(&ctx, Action::Commands);
        }
        if self.pending_document_change.is_none()
            && !self.dialogs.is_open()
            && !self.canvas.text_editor.is_open()
            && !ctx.egui_wants_keyboard_input()
        {
            let tool = ctx.input(|input| {
                input.events.iter().rev().find_map(|event| match event {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } if modifiers.is_none() => self
                        .shape_variants
                        .tools(self.pen_variant)
                        .into_iter()
                        .find(|tool| tool.shortcut(&self.preferences.tool_keys) == Some(*key)),
                    _ => None,
                })
            });
            if let Some(tool) = tool
                && tool != self.toolbar.active
            {
                self.execute_action(&ctx, Action::Tool(tool));
            }
            let (history, delete) = ctx.input(|i| {
                (
                    workspace_dialogs::history_shortcut(i),
                    Action::Delete.shortcut_pressed(i).then_some(Action::Delete),
                )
            });
            for action in [history, delete].into_iter().flatten() {
                // 禁用的快捷键仍须中断拖动，避免松手误提交。
                if !self.canvas.has_smart_pen_draft() && !action.enabled(&self.session, false) {
                    self.canvas.cancel_drag_drafts();
                }
                self.execute_action(&ctx, action);
            }
            // 文件与剪贴板快捷键。对话框会阻塞当前帧，所以放在输入块之外处理。
            let mut chord = self.paste_chord;
            let (
                save,
                save_as,
                open,
                new,
                copy,
                paste_event,
                paste_pressed,
                fallback_v_release,
                pointer_release_with_command,
                select_all,
            ) = ctx.input(|i| {
                let now = i.time;
                let mut copy_event = false;
                let mut copy_key = false;
                let mut paste_event = false;
                let mut paste_key = false;
                let mut fallback_v_release = false;
                let mut pointer_release_with_command = false;

                for event in &i.events {
                    match event {
                        egui::Event::ModifiersChanged(modifiers) => {
                            if modifiers.command && !chord.command_down && !chord.plain_v_down {
                                chord.armed = true;
                                chord.armed_at = now;
                                chord.paste_handled = false;
                            }
                            chord.command_down = modifiers.command;
                        }
                        egui::Event::Copy => {
                            copy_event = true;
                            chord.armed = false;
                        }
                        egui::Event::Paste(_) => {
                            paste_event = true;
                            chord.armed = false;
                            chord.paste_handled = true;
                        }
                        egui::Event::Key {
                            key: egui::Key::C,
                            pressed: true,
                            modifiers,
                            ..
                        } if modifiers.command => {
                            copy_key = true;
                            chord.armed = false;
                        }
                        egui::Event::Key {
                            key: egui::Key::V,
                            pressed,
                            repeat,
                            modifiers,
                            ..
                        } => {
                            if *pressed {
                                if modifiers.command {
                                    paste_key = true;
                                    chord.plain_v_down = false;
                                    chord.armed = false;
                                    chord.paste_handled = true;
                                } else if !*repeat {
                                    chord.plain_v_down = true;
                                    chord.armed = false;
                                    chord.paste_handled = false;
                                }
                            } else if chord.plain_v_down {
                                chord.plain_v_down = false;
                            } else if chord.paste_handled {
                                chord.paste_handled = false;
                            } else if chord.command_down || modifiers.command || chord.armed {
                                // 空系统剪贴板下 V 按下被 egui-winit 吞掉，V 释放完成本次 Ctrl+V。
                                fallback_v_release = true;
                                chord.armed = false;
                                chord.armed_at = 0.0;
                            }
                        }
                        egui::Event::Key {
                            key, pressed: true, ..
                        } if !matches!(
                            key,
                            egui::Key::V
                                | egui::Key::C
                                | egui::Key::ControlLeft
                                | egui::Key::ControlRight
                                | egui::Key::ShiftLeft
                                | egui::Key::ShiftRight
                                | egui::Key::AltLeft
                                | egui::Key::AltRight
                                | egui::Key::SuperLeft
                                | egui::Key::SuperRight
                        ) =>
                        {
                            chord.armed = false;
                        }
                        egui::Event::PointerButton {
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers,
                            ..
                        } if modifiers.command || chord.command_down => {
                            // 空剪贴板且 Ctrl+V 未产生 Key/Paste 事件时，Ctrl 仍按着就先取消草稿，
                            // 防止鼠标先于 V 释放时提交旧拖动。
                            pointer_release_with_command = true;
                        }
                        _ => {}
                    }
                }
                if !i.focused {
                    chord = PasteChord::default();
                } else if chord.armed && now - chord.armed_at > 2.0 {
                    chord.armed = false;
                }
                // 兼容旧测试只注入 Key 事件、不带 Key.modifiers 的路径。
                let legacy_paste = i.modifiers.command && i.key_pressed(egui::Key::V);
                (
                    Action::Save.shortcut_pressed(i),
                    Action::SaveAs.shortcut_pressed(i),
                    Action::Open.shortcut_pressed(i),
                    Action::New.shortcut_pressed(i),
                    copy_event || copy_key || (i.modifiers.command && i.key_pressed(egui::Key::C)),
                    paste_event,
                    paste_key || legacy_paste,
                    fallback_v_release,
                    pointer_release_with_command,
                    i.modifiers.command && i.key_pressed(egui::Key::A),
                )
            });
            self.paste_chord = chord;
            let smart_pen_draft = self.canvas.has_smart_pen_draft();
            if pointer_release_with_command && !smart_pen_draft {
                self.canvas.cancel_drag_drafts();
            }
            for action in [
                new.then_some(Action::New),
                (save_as || save).then_some(if save_as {
                    Action::SaveAs
                } else {
                    Action::Save
                }),
                open.then_some(Action::Open),
            ]
            .into_iter()
            .flatten()
            {
                self.execute_action(&ctx, action);
            }
            if self.pending_document_change.is_none() && copy {
                self.copy_selection(&ctx);
            }
            let paste = paste_event || paste_pressed;
            if !smart_pen_draft && self.pending_document_change.is_none() && paste {
                self.canvas.cancel_drag_drafts();
                self.paste_clipboard();
                self.paste_chord.paste_handled = true;
            }
            if !smart_pen_draft
                && self.pending_document_change.is_none()
                && fallback_v_release
                && !paste
            {
                self.canvas.cancel_drag_drafts();
                self.paste_clipboard();
            }
            if !smart_pen_draft && self.pending_document_change.is_none() && select_all {
                self.canvas.cancel_drag_drafts();
                let all: Vec<_> = self
                    .session
                    .doc()
                    .elements()
                    .visible_in_draw_order()
                    .map(|e| e.id)
                    .collect();
                self.session.selection_mut().set(all);
            }
        }
        let screen = ui.max_rect();
        let background = self.color(self.theme.palette.background);

        self.top_toolbar(&ctx, screen);
        let menu = self.menu_button(&ctx, screen);
        let tools = ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new("top_tools_rect")))
            .unwrap_or(menu);
        let zoom = self.zoom_pill(&ctx, screen);
        let history = self.history_controls(&ctx, screen, zoom.right() + self.theme.spacing.sm);
        let mut controls = crate::ui_style::WorkspaceControls {
            tools,
            menu,
            zoom,
            history,
            panel: Rect::NOTHING,
        };
        let panel_bounds = controls.property_bounds(&ctx, screen, self.theme.spacing.md);
        let panel_space = controls.property_space(screen, self.theme.spacing.md);
        let property_tool = self.toolbar.active;
        if property_tool == Tool::SmartPen {
            self.canvas.smart_pen_styles = [
                lineto_doc::ShapeKind::Rect,
                lineto_doc::ShapeKind::Ellipse,
                lineto_doc::ShapeKind::Diamond,
            ]
            .map(|kind| self.tool_styles.get(Tool::Place(kind)));
        }
        self.canvas.new_style = self.tool_styles.get(property_tool);
        self.style_editor
            .sync_context(&self.session, &self.canvas.new_style, property_tool);
        let editing = self.canvas.text_editor.is_open();
        self.canvas.text_input_blocked = editing;
        let picker = crate::style_editor::font_popup_id();
        let was_open = egui::Popup::is_id_open(&ctx, picker);
        let brush_was_open = crate::style_editor::brush_popup_open(&ctx)
            || crate::style_editor::property_color_popup_open(&ctx);
        if was_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            egui::Popup::close_id(&ctx, picker);
        }
        let mut selection_style = self.canvas.text_editor.selection_style();
        let selection_before = selection_style.clone();
        self.style_editor.show(
            &ctx,
            panel_bounds.width(),
            panel_space,
            self.preferences.canvas.brush_panel_position,
            &mut self.session,
            &self.font_choices,
            &self.preferences.shortcuts,
            self.canvas.text_editor.properties_mut(),
            self.font_loader.as_ref(),
            selection_style.as_mut(),
            &mut self.canvas.eraser_radius,
        );
        let picker_open = egui::Popup::is_id_open(&ctx, picker);
        if editing && was_open && !picker_open && !self.dialogs.is_open() {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("document_text_draft")));
        }
        if selection_style != selection_before
            && let Some(selection) = selection_style
        {
            self.canvas.text_editor.apply_style_to_selection(selection);
        }
        let panel = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("object_properties_rect")));
        controls.panel = panel.unwrap_or(Rect::NOTHING);
        self.canvas.controls = controls;
        self.canvas.overlay_input_blocked = picker_open
            || self.style_editor.panel_captures_pointer
            || brush_was_open
            || crate::style_editor::brush_popup_open(&ctx)
            || crate::style_editor::property_color_popup_open(&ctx)
            || self.pending_document_change.is_some()
            || self.dialogs.is_open();
        self.canvas.confirm_tool_style_on_blank = self.style_editor.tool_draft().is_some();
        if !editing
            && self.canvas.confirm_tool_style_on_blank
            && matches!(property_tool, Tool::Pen | Tool::Text)
        {
            self.style_editor
                .apply(&mut self.session, &mut self.canvas.new_style);
            self.tool_styles
                .set(property_tool, self.canvas.new_style.clone());
            self.canvas.confirm_tool_style_on_blank = false;
        }
        if let Some(style) = self.style_editor.tool_draft() {
            self.canvas.new_style = style.clone();
        }
        if property_tool == Tool::Connect {
            self.toolbar.arrow_head = self.canvas.new_style.arrow_head;
        }
        self.canvas.style_preview = self.style_editor.preview();
        use crate::ui_diagnostics::{Region, audit_frame, check_layout};
        let expected_panel_width = panel_space.width();
        let layout_warning = audit_frame(&ctx, expected_panel_width).or_else(|| {
            check_layout(
                &ctx,
                &[
                    (Region::Toolbar, tools),
                    (Region::Toolbar, menu),
                    (Region::BottomControls, zoom),
                    (Region::BottomControls, history),
                    (Region::PropertyPanel, controls.panel),
                ],
                expected_panel_width,
            )
        });
        match layout_warning {
            // 同一告警持续存在时不能每帧刷新时间戳，否则提示条的定时重绘会形成无限循环。
            Some(warning) => {
                if self.layout_warning_shown.as_deref() != Some(warning.as_str()) {
                    self.layout_warning_shown = Some(warning.clone());
                    self.file_notice = Some((warning, ctx.input(|i| i.time)));
                }
            }
            None => self.layout_warning_shown = None,
        }
        let before_canvas = self.session.doc_version();
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::NONE.fill(background))
            .show(ui, |ui| {
                self.canvas.trace_arrow_frame(
                    "canvas-in",
                    &ctx,
                    self.toolbar.active,
                    &self.session,
                );
                self.canvas.show(ui, &mut self.session, &mut self.toolbar);
                self.canvas.trace_arrow_frame(
                    "canvas-out",
                    &ctx,
                    self.toolbar.active,
                    &self.session,
                );
            });

        if std::mem::take(&mut self.canvas.rename_frame_requested) {
            self.execute_action(&ctx, Action::RenameFrame);
        }
        if editing != self.canvas.text_editor.is_open() {
            ctx.request_repaint();
        }
        if !editing
            && (self.canvas.blank_clicked
                || (self.canvas.confirm_tool_style_on_blank
                    && matches!(property_tool, Tool::Place(_) | Tool::Connect | Tool::Pen)
                    && self.session.doc_version() != before_canvas))
        {
            self.style_editor
                .apply(&mut self.session, &mut self.canvas.new_style);
            if !matches!(property_tool, Tool::Select) {
                self.tool_styles
                    .set(property_tool, self.canvas.new_style.clone());
            }
            ctx.request_repaint();
        }

        self.empty_hint(ui.painter(), screen);
        self.file_notice_bar(&ctx, screen);
        if let Some(action) = self.dialogs.show(
            &ctx,
            &self.session,
            self.canvas.text_editor.is_open(),
            &mut self.settings,
            &self.preferences.tool_keys,
            &self.shape_variants.tools(self.pen_variant),
        ) {
            self.execute_action(&ctx, action);
        }
        if let Some((id, name)) = self.dialogs.take_frame_rename() {
            self.session
                .execute(lineto_engine::Command::RenameFrame { id, name });
            ctx.request_repaint();
        }
        if let Some(doc) = self.dialogs.take_mermaid_import()
            && let Some(bounds) = doc.elements().bounds()
        {
            let center = self.canvas.viewport_center();
            let outcome = self.session.execute(lineto_engine::Command::Paste {
                elements: doc.elements().iter().cloned().collect(),
                dx: center.x - bounds.center().x,
                dy: center.y - bounds.center().y,
            });
            if let lineto_engine::CommandOutcome::Rejected { reason } = outcome {
                self.notify(ctx.input(|i| i.time), format!("无法导入流程图：{reason}"));
            }
            self.toolbar.active = Tool::Select;
            ctx.request_repaint();
        }
        if let Some(id) = self.canvas.webpage.edit.take()
            && let Some(element) = self.session.doc().elements().get(id)
            && let lineto_doc::ElementKind::Webpage { source, .. } = &element.kind
        {
            self.dialogs.edit_webpage(&ctx, id, source);
            ctx.request_repaint();
        }
        if let Some((target, source)) = self.dialogs.take_webpage() {
            if let Some(id) = target {
                if matches!(
                    self.session
                        .execute(lineto_engine::Command::SetWebpageSource { id, source }),
                    lineto_engine::CommandOutcome::Applied { .. }
                ) {
                    if self.canvas.webpage.cards.remove(&id).is_some_and(|status| {
                        !matches!(status, crate::webpage::CardStatus::Error(_))
                    }) {
                        self.canvas.webpage.toggle(id);
                    }
                }
            } else {
                self.toolbar.active = Tool::Select;
                self.canvas.begin_webpage_placement(source);
            }
            ctx.request_repaint();
        }
        if let Some(url) = self.canvas.webpage.open_external.take()
            && let Some(url) = lineto_doc::webpage_url(&url)
        {
            ctx.open_url(egui::OpenUrl::new_tab(url.as_str()));
        }
        if let Some(preferences) = self.settings.take_update() {
            self.apply_preferences(preferences);
            ctx.request_repaint();
        }
        self.show_unsaved_dialog(&ctx);
        // 工具栏、属性、画布或弹窗都可能在其他区域已绘制后改变文档。
        if self.session.doc_version() != frame_version {
            ctx.request_repaint();
        }
        if let Some(loader) = &mut self.font_loader {
            if let Some(family) = self.style_editor.take_font_request() {
                loader.request(&family, &ctx);
            }
            for (family, weight) in self.canvas.text_editor.font_styles() {
                loader.request(family, &ctx);
                if weight == lineto_doc::FontWeight::Bold {
                    loader.request_bold(family, &ctx);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "app_tests.rs"]
mod tests;
