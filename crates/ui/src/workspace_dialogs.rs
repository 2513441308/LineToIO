//! 专用模态：命令搜索与帮助共享外壳，但不把帮助做成菜单的返回页。
use super::settings_editor::SettingsEditor;
use crate::{toolbar::Tool, ui_icons::Icon, ui_style};
use lineto_doc::ShapeKind;
use lineto_engine::Session;
use lineto_io::settings::ToolKeys;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Tool(Tool),
    Undo,
    Redo,
    Delete,
    ToggleLock,
    ZoomIn,
    ZoomOut,
    ResetView,
    Commands,
    Help,
    Settings,
    New,
    Open,
    Save,
    SaveAs,
    InsertImage,
    RenameFrame,
    ImportMermaid,
    EmbedWebpage,
}
#[derive(Clone, Copy)]
struct Shortcut {
    key: egui::Key,
    modifiers: egui::Modifiers,
    text: &'static str,
}

impl Action {
    fn shortcut(self) -> Option<Shortcut> {
        use egui::{Key, Modifiers};
        let (key, modifiers, text) = match self {
            Self::New => (Key::N, Modifiers::COMMAND, "Ctrl+N"),
            Self::Open => (Key::O, Modifiers::COMMAND, "Ctrl+O"),
            Self::Save => (Key::S, Modifiers::COMMAND, "Ctrl+S"),
            Self::SaveAs => (
                Key::S,
                Modifiers::COMMAND.plus(Modifiers::SHIFT),
                "Ctrl+Shift+S",
            ),
            Self::Undo | Self::Redo => {
                return HISTORY
                    .iter()
                    .find(|item| item.entry.action == self)
                    .map(|item| item.shortcut);
            }
            Self::Delete => (Key::Delete, Modifiers::NONE, "Delete"),
            Self::Commands => (Key::K, Modifiers::COMMAND, "Ctrl+K"),
            _ => return None,
        };
        Some(Shortcut {
            key,
            modifiers,
            text,
        })
    }

    pub fn shortcut_text(self) -> Option<&'static str> {
        self.shortcut().map(|shortcut| shortcut.text)
    }

    fn display_shortcut(self, keys: &ToolKeys, tools: &[Tool]) -> Option<&'static str> {
        match self {
            Self::Tool(tool) if tools.contains(&tool) => tool.shortcut_text(keys),
            _ => self.shortcut_text(),
        }
    }

    pub fn shortcut_pressed(self, input: &egui::InputState) -> bool {
        self.shortcut().is_some_and(|shortcut| {
            if shortcut.modifiers.command
                && (!input.modifiers.command
                    || (matches!(self, Self::Save | Self::SaveAs | Self::Undo | Self::Redo)
                        && input.modifiers.shift != shortcut.modifiers.shift))
            {
                return false;
            }
            input.key_pressed(shortcut.key)
                || (self == Self::Delete && input.key_pressed(egui::Key::Backspace))
        })
    }

    pub fn consume_shortcut(self, input: &mut egui::InputState) -> bool {
        self.shortcut()
            .is_some_and(|shortcut| input.consume_key(shortcut.modifiers, shortcut.key))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Entry {
    pub action: Action,
    pub label: &'static str,
    pub icon: Icon,
    group: &'static str,
    keywords: &'static str,
}
/// 按表顺序处理同帧按键，撤销优先。别名沿用旧版对 Shift 的宽松处理。
pub(super) struct HistoryAction {
    pub id: &'static str,
    pub entry: Entry,
    shortcut: Shortcut,
    command_alias: Option<egui::Key>,
}

pub(super) const HISTORY: [HistoryAction; 2] = [
    HistoryAction {
        id: "workspace_undo",
        entry: Entry {
            action: Action::Undo,
            label: "撤销",
            icon: Icon::Undo,
            group: "编辑",
            keywords: "undo",
        },
        shortcut: Shortcut {
            key: egui::Key::Z,
            modifiers: egui::Modifiers::COMMAND,
            text: "Ctrl+Z",
        },
        command_alias: None,
    },
    HistoryAction {
        id: "workspace_redo",
        entry: Entry {
            action: Action::Redo,
            label: "重做",
            icon: Icon::Redo,
            group: "编辑",
            keywords: "redo",
        },
        shortcut: Shortcut {
            key: egui::Key::Z,
            modifiers: egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT),
            text: "Ctrl+Shift+Z",
        },
        command_alias: Some(egui::Key::Y),
    },
];

impl HistoryAction {
    fn help_row(&self) -> (Icon, &'static str, &'static str) {
        (self.entry.icon, self.entry.label, self.shortcut.text)
    }
    pub fn tooltip(&self) -> String {
        format!("{} · {}", self.entry.label, self.shortcut.text)
    }
}

pub(super) fn history_shortcut(input: &egui::InputState) -> Option<Action> {
    HISTORY
        .iter()
        .find(|item| {
            item.entry.action.shortcut_pressed(input)
                || (input.modifiers.command
                    && item.command_alias.is_some_and(|key| input.key_pressed(key)))
        })
        .map(|item| item.entry.action)
}

impl Entry {
    fn title(&self) -> std::borrow::Cow<'static, str> {
        if matches!(self.action, Action::Tool(Tool::Place(_))) {
            format!("{}工具", self.label).into()
        } else {
            self.label.into()
        }
    }
}

pub(super) fn entries() -> impl Iterator<Item = Entry> {
    let shapes = lineto_io::settings::SHAPE_KINDS
        .into_iter()
        .map(|kind| Entry {
            action: Action::Tool(Tool::Place(kind)),
            label: kind.spec().label,
            icon: Icon::Shape(kind),
            group: "绘图",
            keywords: crate::toolbar::shape_tool(kind).keywords,
        });
    std::iter::once(SELECT)
        .chain(shapes)
        .chain(OTHER_ENTRIES.iter().copied())
}

const SELECT: Entry = Entry {
    action: Action::Tool(Tool::Select),
    label: "选择工具",
    icon: Icon::Select,
    group: "绘图",
    keywords: "select move",
};
const OTHER_ENTRIES: &[Entry] = &[
    Entry {
        action: Action::Tool(Tool::Connect),
        label: "箭头工具",
        icon: Icon::Arrow,
        group: "绘图",
        keywords: "arrow connect 连线",
    },
    Entry {
        action: Action::Tool(Tool::Text),
        label: "文字工具",
        icon: Icon::Text,
        group: "绘图",
        keywords: "text",
    },
    Entry {
        action: Action::Tool(Tool::Pen),
        label: "普通画笔",
        icon: Icon::Pen,
        group: "绘图",
        keywords: "pen freehand brush 画笔工具",
    },
    Entry {
        action: Action::Tool(Tool::SmartPen),
        label: "智能画笔",
        icon: Icon::Pen,
        group: "绘图",
        keywords: "smart pen autoshape 手绘转形状",
    },
    Entry {
        action: Action::Tool(Tool::Eraser),
        label: "橡皮工具",
        icon: Icon::Eraser,
        group: "绘图",
        keywords: "eraser",
    },
    Entry {
        action: Action::ToggleLock,
        label: "锁定或解锁所选对象",
        icon: Icon::Lock(true),
        group: "编辑",
        keywords: "lock unlock",
    },
    Entry {
        action: Action::New,
        label: "新建画布",
        icon: Icon::File,
        group: "文件",
        keywords: "new clear 新建 清空",
    },
    Entry {
        action: Action::Open,
        label: "打开文件",
        icon: Icon::Open,
        group: "文件",
        keywords: "open load 打开 读取",
    },
    Entry {
        action: Action::Save,
        label: "保存",
        icon: Icon::Save,
        group: "文件",
        keywords: "save 保存 写入",
    },
    Entry {
        action: Action::SaveAs,
        label: "另存为",
        icon: Icon::Save,
        group: "文件",
        keywords: "save as 另存为 导出",
    },
    HISTORY[0].entry,
    Entry {
        action: Action::InsertImage,
        label: "插入图像",
        icon: Icon::Image,
        group: "文件",
        keywords: "图片 照片 image PNG JPEG",
    },
    HISTORY[1].entry,
    Entry {
        action: Action::Tool(Tool::Frame),
        label: "画框工具",
        icon: Icon::Frame,
        group: "工具",
        keywords: "frame 框 分组",
    },
    Entry {
        action: Action::RenameFrame,
        label: "重命名画框",
        icon: Icon::Frame,
        group: "编辑",
        keywords: "frame rename 改名",
    },
    Entry {
        action: Action::ImportMermaid,
        label: "导入 Mermaid",
        icon: Icon::Flowchart,
        group: "文件",
        keywords: "流程图 flowchart graph",
    },
    Entry {
        action: Action::EmbedWebpage,
        label: "嵌入网页",
        icon: Icon::Webpage,
        group: "文件",
        keywords: "网址 链接 url http https web html 卡片",
    },
    Entry {
        action: Action::Delete,
        label: "删除所选对象",
        icon: Icon::Delete,
        group: "编辑",
        keywords: "delete",
    },
    Entry {
        action: Action::ZoomIn,
        label: "放大画布",
        icon: Icon::ZoomIn,
        group: "视图",
        keywords: "zoom in 缩放",
    },
    Entry {
        action: Action::ZoomOut,
        label: "缩小画布",
        icon: Icon::ZoomOut,
        group: "视图",
        keywords: "zoom out 缩放",
    },
    Entry {
        action: Action::ResetView,
        label: "重置视图",
        icon: Icon::Reset,
        group: "视图",
        keywords: "reset fit 适应",
    },
    Entry {
        action: Action::Help,
        label: "操作说明",
        icon: Icon::Help,
        group: "帮助",
        keywords: "help shortcuts 快捷键",
    },
    Entry {
        action: Action::Settings,
        label: "设置",
        icon: Icon::Settings,
        group: "文件",
        keywords: "配置 偏好 预设 settings",
    },
];
impl Action {
    pub fn enabled(self, session: &Session, editing: bool) -> bool {
        match self {
            Self::Commands | Self::Help => true,
            Self::Undo => !editing && session.history().can_undo(),
            Self::Redo => !editing && session.history().can_redo(),
            Self::Delete => {
                !editing
                    && session
                        .selection()
                        .ids()
                        .iter()
                        .any(|id| session.doc().can_delete(*id))
            }
            Self::ToggleLock => !editing && !session.selection().ids().is_empty(),
            Self::InsertImage => cfg!(windows) && !editing,
            Self::RenameFrame => !editing && selected_frame(session).is_some(),
            // 文件操作可随时执行；原位编辑器打开时先完成/取消更符合预期。
            _ => !editing,
        }
    }
}
fn selected_frame(session: &Session) -> Option<&lineto_doc::Element> {
    let [id] = session.selection().ids() else {
        return None;
    };
    session
        .doc()
        .elements()
        .get(*id)
        .filter(|e| !e.locked && matches!(e.kind, lineto_doc::ElementKind::Frame { .. }))
}

#[derive(Clone, Copy)]
pub(super) enum Dialog {
    Commands,
    Help,
    Settings,
    RenameFrame(lineto_doc::ElementId),
    ImportMermaid,
    EmbedWebpage,
}
#[derive(Default)]
pub(super) struct WorkspaceDialogs {
    active: Option<Dialog>,
    query: String,
    selected: usize,
    focus: bool,
    restore: Option<egui::Id>,
    composing: bool,
    frame_rename: Option<(lineto_doc::ElementId, String)>,
    mermaid_preview: Option<Result<(lineto_doc::Document, lineto_render::Display), String>>,
    mermaid_import: Option<lineto_doc::Document>,
    webpage_result: Option<(Option<lineto_doc::ElementId>, lineto_doc::WebpageSource)>,
    webpage_target: Option<lineto_doc::ElementId>,
    webpage_html_mode: bool,
    webpage_direct: bool,
    webpage_html: String,
    webpage_import_error: Option<&'static str>,
}
impl WorkspaceDialogs {
    pub fn open_frame_name(&mut self, ctx: &egui::Context, session: &Session) {
        if let Some(frame) = selected_frame(session) {
            self.open(ctx, Dialog::RenameFrame(frame.id), None);
            self.query = frame.display_name().into();
        }
    }

    pub fn take_frame_rename(&mut self) -> Option<(lineto_doc::ElementId, String)> {
        self.frame_rename.take()
    }

    pub fn take_mermaid_import(&mut self) -> Option<lineto_doc::Document> {
        self.mermaid_import.take()
    }

    pub fn take_webpage(
        &mut self,
    ) -> Option<(Option<lineto_doc::ElementId>, lineto_doc::WebpageSource)> {
        self.webpage_result.take()
    }

    pub fn edit_webpage(
        &mut self,
        ctx: &egui::Context,
        id: lineto_doc::ElementId,
        source: &lineto_doc::WebpageSource,
    ) {
        self.open(ctx, Dialog::EmbedWebpage, None);
        self.webpage_target = Some(id);
        match source {
            lineto_doc::WebpageSource::Url { url, direct } => {
                self.query.clone_from(url);
                self.webpage_direct = *direct;
            }
            lineto_doc::WebpageSource::Html(html) => {
                self.webpage_html_mode = true;
                self.webpage_html = html.to_string();
            }
        }
    }

    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }
    pub fn open(&mut self, ctx: &egui::Context, dialog: Dialog, return_focus: Option<egui::Id>) {
        self.restore = return_focus;
        self.composing = false;
        self.active = Some(dialog);
        if matches!(dialog, Dialog::EmbedWebpage) {
            self.webpage_target = None;
            self.webpage_html_mode = false;
            self.webpage_direct = false;
            self.webpage_html.clear();
            self.webpage_import_error = None;
        }
        self.query.clear();
        self.mermaid_preview = None;
        self.selected = 0;
        self.focus = true;
        egui::Popup::close_all(ctx);
    }
    fn show_webpage(&mut self, ui: &mut egui::Ui, width: f32, composing: bool) -> bool {
        use lineto_doc::WebpageSource;

        ui.heading(if self.webpage_target.is_some() {
            "设置网页卡片"
        } else {
            "嵌入网页"
        });
        ui.horizontal(|ui| {
            for (html, label) in [(false, "网址"), (true, "静态 HTML")] {
                if ui_style::button(
                    ui,
                    label,
                    html == self.webpage_html_mode,
                    egui::vec2(92.0, 32.0),
                )
                .clicked()
                    && html != self.webpage_html_mode
                {
                    self.webpage_html_mode = html;
                    self.focus = true;
                }
            }
        });
        let input = if self.webpage_html_mode {
            #[cfg(windows)]
            if ui_style::button(ui, "导入 HTML 文件", false, egui::vec2(120.0, 32.0)).clicked()
                && let Some(path) = lineto_io::dialog::pick_html()
            {
                match read_webpage_html(&path) {
                    Ok(html) => {
                        self.webpage_html = html;
                        self.webpage_import_error = None;
                    }
                    Err(error) => self.webpage_import_error = Some(error),
                }
            }
            let response = egui::ScrollArea::vertical()
                .max_height(96.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.webpage_html)
                            .id(egui::Id::new("workspace_webpage_html"))
                            .desired_width(width - ui_style::scroll_bar_width(ui.ctx()))
                            .desired_rows(4)
                            .code_editor()
                            .hint_text("<h1>页面标题</h1>"),
                    )
                })
                .inner;
            if response.changed() {
                self.webpage_import_error = None;
            }
            response
        } else {
            let response = ui.add_sized(
                [width, ui_style::CONTROL_HEIGHT],
                egui::TextEdit::singleline(&mut self.query)
                    .id(egui::Id::new("workspace_webpage_url"))
                    .return_key(None)
                    .hint_text("https://example.com"),
            );
            ui.horizontal(|ui| {
                for (direct, label, size) in
                    [(false, "内嵌框", 88.0), (true, "独立浏览器视图", 142.0)]
                {
                    if ui_style::button(
                        ui,
                        label,
                        self.webpage_direct == direct,
                        egui::vec2(size, 32.0),
                    )
                    .clicked()
                    {
                        self.webpage_direct = direct;
                    }
                }
            });
            response
        };
        if self.focus {
            input.request_focus();
            self.focus = false;
        }

        let source = if self.webpage_html_mode {
            let html = &self.webpage_html;
            if let Some(error) = self.webpage_import_error {
                ui.label(error);
            } else if html.len() > lineto_doc::MAX_WEBPAGE_HTML_BYTES {
                ui.label("HTML 内容需在 256 KB 以内");
            } else {
                ui.label("支持 HTML、内联样式和内嵌图片");
            }
            (html.len() <= lineto_doc::MAX_WEBPAGE_HTML_BYTES && !html.trim().is_empty())
                .then(|| WebpageSource::Html(html.as_str().into()))
                .and_then(|source| source.normalized())
        } else {
            let url = lineto_doc::webpage_url(&self.query);
            if !self.query.is_empty() && url.is_none() {
                ui.label("请输入有效的 HTTP 或 HTTPS 地址");
            } else if self.webpage_direct {
                ui.label("直接在卡片里打开网站");
            } else {
                ui.label("网站限制内嵌时，可在浏览器中打开");
            }
            url.map(|url| WebpageSource::Url {
                url: url.into(),
                direct: self.webpage_direct,
            })
        };
        let action = if self.webpage_target.is_some() {
            "应用"
        } else {
            "放置网页"
        };
        ui.horizontal(|ui| {
            let apply = ui
                .add_enabled_ui(source.is_some(), |ui| {
                    ui_style::button(ui, action, true, egui::vec2(96.0, 32.0))
                })
                .inner
                .clicked();
            let enter = !self.webpage_html_mode
                && !composing
                && input.has_focus()
                && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            if (apply || enter)
                && let Some(source) = source
            {
                self.webpage_result = Some((self.webpage_target, source));
                return true;
            }
            ui_style::button(ui, "取消", false, egui::vec2(64.0, 32.0)).clicked()
        })
        .inner
    }

    fn close(&mut self, ctx: &egui::Context) {
        self.active = None;
        ctx.memory_mut(|m| {
            m.surrender_focus(egui::Id::new("workspace_command_query"));
            m.surrender_focus(egui::Id::new("workspace_frame_name"));
            m.surrender_focus(egui::Id::new("workspace_mermaid_input"));
            m.surrender_focus(egui::Id::new("workspace_webpage_url"));
            m.surrender_focus(egui::Id::new("workspace_webpage_html"));
        });
    }
    pub fn restore_focus(&mut self, ctx: &egui::Context, editing: bool) {
        if self.active.is_some() {
            return;
        }
        if !editing {
            self.restore = None;
            return;
        }
        // 只在原位编辑器已重新注册且可交互后恢复，避开模态层退出的延迟。
        if let Some(id) = self.restore
            && let Some(response) = ctx.read_response(id)
            && response.enabled()
        {
            response.request_focus();
            self.restore = None;
        }
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        editing: bool,
        settings: &mut SettingsEditor,
        tool_keys: &ToolKeys,
        tools: &[Tool; 8],
    ) -> Option<Action> {
        let dialog = self.active?;
        let mut composing_this_frame = self.composing;
        ctx.input(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        self.composing = !text.is_empty();
                        composing_this_frame |= self.composing;
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                        self.composing = false;
                        composing_this_frame = true;
                    }
                    _ => {}
                }
            }
        });
        let mut action = None;
        let mut close = false;
        let screen = ctx.content_rect();
        let width = (screen.width() - 64.0).clamp(240.0, 560.0);
        let frame = ui_style::frame();
        let id = egui::Id::new("workspace_dialog");
        let mut modal = egui::Modal::new(id).frame(frame);
        let margins = frame.total_margin().sum();
        let spacing = lineto_theme::Theme::light().spacing;
        // 内容滚动范围随窗口缩放，搜索结果变化时窗口和输入框留在原位。
        let height = match dialog {
            Dialog::Settings => (screen.height() - 64.0).clamp(220.0, 460.0),
            Dialog::Help => (screen.height() * 0.75).clamp(180.0, 408.0),
            Dialog::Commands => (screen.height() * 0.60).clamp(180.0, 448.0),
            Dialog::RenameFrame(_) => 112.0,
            Dialog::ImportMermaid => (screen.height() - 64.0).clamp(242.0, 425.0),
            Dialog::EmbedWebpage => {
                if self.webpage_html_mode {
                    272.0
                } else {
                    199.0
                }
            }
        }
        .min(screen.height() - margins.y - spacing.sm * 2.0);
        let outer = egui::vec2(width, height) + margins;
        modal = modal.area(
            egui::Area::new(id)
                .kind(egui::UiKind::Modal)
                .order(egui::Order::Foreground)
                .sense(egui::Sense::hover())
                .default_size(outer)
                .constrain(false)
                .fixed_pos(screen.center() - outer * 0.5),
        );
        let response = modal.show(ctx, |ui| {
            ui.set_width(width);
            ui.set_height(height);
            match dialog {
                Dialog::EmbedWebpage => {
                    close = self.show_webpage(ui, width, composing_this_frame);
                }
                Dialog::ImportMermaid => {
                    close = self.show_mermaid(ui, width, height);
                }
                Dialog::RenameFrame(id) => {
                    ui.heading("重命名画框");
                    let edit = ui.add_sized(
                        [width, ui_style::CONTROL_HEIGHT],
                        egui::TextEdit::singleline(&mut self.query)
                            .id(egui::Id::new("workspace_frame_name"))
                            .char_limit(120)
                            .return_key(None)
                            .hint_text("画框名称"),
                    );
                    if self.focus {
                        edit.request_focus();
                        self.focus = false;
                    }
                    ui.horizontal(|ui| {
                        let accept = ui
                            .add_enabled_ui(!self.query.trim().is_empty(), |ui| {
                                ui_style::button(ui, "保存名称", true, egui::vec2(96.0, 32.0))
                            })
                            .inner;
                        let enter = !composing_this_frame
                            && edit.has_focus()
                            && ui.input_mut(|input| {
                                input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                            });
                        if !self.query.trim().is_empty() && (accept.clicked() || enter) {
                            self.frame_rename = Some((id, self.query.trim().to_owned()));
                            close = true;
                        }
                        close |=
                            ui_style::button(ui, "取消", false, egui::vec2(64.0, 32.0)).clicked();
                    });
                }
                Dialog::Settings => {
                    close = settings.show(ui, height);
                }
                Dialog::Help => {
                    ui.horizontal(|ui| {
                        ui.heading("操作说明");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            close = ui_style::icon_button(
                                ui,
                                "workspace_dialog_close",
                                Icon::Close,
                                "关闭",
                                true,
                            )
                            .clicked();
                        });
                    });
                    ui.separator();
                    let note = ui.painter().layout(
                        "绘图尚未保存到文件，关闭绘图窗口会丢失内容。".into(),
                        egui::TextStyle::Small.resolve(ui.style()),
                        ui.visuals().text_color(),
                        ui.available_width(),
                    );
                    let footer_height = note.size().y + ui.spacing().item_spacing.y * 3.0;
                    egui::ScrollArea::vertical()
                        .max_height((ui.available_height() - footer_height).max(0.0))
                        .show(ui, |ui| {
                            for (icon, label, key) in [
                                (
                                    Icon::Select,
                                    "选择与移动",
                                    Tool::Select.shortcut_text(tool_keys).unwrap_or(""),
                                ),
                                (
                                    Icon::Shape(ShapeKind::Rect),
                                    "矩形工具",
                                    Tool::Place(ShapeKind::Rect)
                                        .shortcut_text(tool_keys)
                                        .unwrap_or(""),
                                ),
                                (
                                    Icon::Shape(ShapeKind::Ellipse),
                                    "圆形工具",
                                    Tool::Place(ShapeKind::Ellipse)
                                        .shortcut_text(tool_keys)
                                        .unwrap_or(""),
                                ),
                                (
                                    Icon::Shape(ShapeKind::Diamond),
                                    "多边形工具",
                                    Tool::Place(ShapeKind::Diamond)
                                        .shortcut_text(tool_keys)
                                        .unwrap_or(""),
                                ),
                                (
                                    Icon::Arrow,
                                    "箭头",
                                    Tool::Connect.shortcut_text(tool_keys).unwrap_or(""),
                                ),
                                (
                                    Icon::Text,
                                    "原位文字",
                                    Tool::Text.shortcut_text(tool_keys).unwrap_or(""),
                                ),
                                (
                                    Icon::Pen,
                                    "画笔",
                                    Tool::Pen.shortcut_text(tool_keys).unwrap_or(""),
                                ),
                                (
                                    Icon::Eraser,
                                    "橡皮",
                                    Tool::Eraser.shortcut_text(tool_keys).unwrap_or(""),
                                ),
                                (Icon::Font, "完成文字", "Ctrl+Enter"),
                                (Icon::Close, "取消草稿", "Escape"),
                                (Icon::View, "平移画布", "中键 / 空格拖动"),
                                (Icon::ZoomIn, "缩放画布", "滚轮"),
                                HISTORY[0].help_row(),
                                HISTORY[1].help_row(),
                                (
                                    Icon::Search,
                                    "命令查找",
                                    Action::Commands.shortcut_text().unwrap_or(""),
                                ),
                            ] {
                                ui_style::shortcut_row(ui, icon, label, key);
                            }
                        });
                    ui.separator();
                    ui.label(note);
                }
                Dialog::Commands => {
                    ui.horizontal(|ui| {
                        let input_width = ui.available_width()
                            - ui_style::CONTROL_HEIGHT
                            - ui.spacing().item_spacing.x;
                        let edit = ui.add_sized(
                            [input_width, ui_style::CONTROL_HEIGHT],
                            egui::TextEdit::singleline(&mut self.query)
                                .id(egui::Id::new("workspace_command_query"))
                                .return_key(None)
                                .font(egui::TextStyle::Body)
                                .hint_text("搜索命令，例如：矩形、撤销、放大")
                                .margin(egui::Margin::same(8)),
                        );
                        if self.focus {
                            edit.request_focus();
                            self.focus = false;
                        }
                        if edit.changed() {
                            self.selected = 0;
                        }
                        close = ui_style::icon_button(
                            ui,
                            "workspace_dialog_close",
                            Icon::Close,
                            "关闭命令查找",
                            true,
                        )
                        .clicked();
                    });
                    ui.add_space(spacing.xs);
                    let query = self.query.trim().to_lowercase();
                    let filtered: Vec<_> = entries()
                        .filter(|e| e.title().contains(&query) || e.keywords.contains(&query))
                        .collect();
                    self.selected = self.selected.min(filtered.len().saturating_sub(1));
                    let down = !composing_this_frame
                        && ui.input_mut(|i| {
                            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                        });
                    let up = !composing_this_frame
                        && ui.input_mut(|i| {
                            i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
                        });
                    if !filtered.is_empty() {
                        if down {
                            self.selected = (self.selected + 1) % filtered.len();
                        }
                        if up {
                            self.selected = (self.selected + filtered.len() - 1) % filtered.len();
                        }
                        if !composing_this_frame
                            && ui.input_mut(|i| {
                                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                            })
                            && filtered[self.selected].action.enabled(session, editing)
                        {
                            action = Some(filtered[self.selected].action);
                        }
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("command_results")
                        .max_height(ui.available_height())
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            let mut group = "";
                            if filtered.is_empty() {
                                ui.add_space(16.0);
                                ui.label("没有匹配的命令");
                                ui.small("试试“文字”“缩放”，或清空搜索。");
                                ui.add_space(16.0);
                            }
                            for (index, entry) in filtered.iter().enumerate() {
                                if group != entry.group {
                                    group = entry.group;
                                    ui.add_space(8.0);
                                    ui_style::section(ui, group);
                                    ui.add_space(4.0);
                                }
                                let r = ui_style::menu_item(
                                    ui,
                                    entry.icon,
                                    &entry.title(),
                                    entry.action.display_shortcut(tool_keys, tools),
                                    entry.action.enabled(session, editing),
                                    index == self.selected,
                                );
                                if index == self.selected && (up || down) {
                                    r.scroll_to_me(Some(egui::Align::Center));
                                }
                                if r.clicked() {
                                    action = Some(entry.action);
                                }
                            }
                        });
                }
            }
        });
        let clicked_backdrop = response.backdrop_response.clicked();
        if close
            || (clicked_backdrop && !matches!(dialog, Dialog::Settings))
            || (!clicked_backdrop && !composing_this_frame && response.should_close())
            || action.is_some()
        {
            self.close(ctx);
        }
        action
    }

    fn show_mermaid(&mut self, ui: &mut egui::Ui, width: f32, height: f32) -> bool {
        let theme = lineto_theme::Theme::light();
        ui.heading("导入 Mermaid");
        let input_height = height * 0.37;
        let input = egui::ScrollArea::vertical()
            .id_salt("workspace_mermaid_source_scroll")
            .max_height(input_height)
            .show(ui, |ui| {
                ui.add_sized(
                    [width - 8.0, input_height],
                    egui::TextEdit::multiline(&mut self.query)
                        .id(egui::Id::new("workspace_mermaid_input"))
                        .font(egui::TextStyle::Monospace)
                        // 解析器按 UTF-8 字节限制 32 KiB；单个 Unicode 标量最多 4 字节。
                        .char_limit(lineto_engine::mermaid::MAX_SOURCE_BYTES)
                        .hint_text("flowchart LR\n    A{检查通过} --> B[继续]\n    A --> C[退回]"),
                )
            })
            .inner;
        if self.focus {
            input.request_focus();
            self.focus = false;
        }
        if input.changed() {
            truncate_utf8(&mut self.query, lineto_engine::mermaid::MAX_SOURCE_BYTES);
            self.mermaid_preview = (!self.query.trim().is_empty()).then(|| {
                lineto_engine::mermaid::parse(&self.query).map(|doc| {
                    let display = lineto_render::build(&doc, &[]);
                    (doc, display)
                })
            });
        }
        let preview_height = (height - input_height - 82.0).max(78.0);
        let (rect, painter) =
            ui.allocate_painter(egui::vec2(width, preview_height), egui::Sense::hover());
        let rect = rect.rect;
        let palette = theme.palette;
        painter.rect(
            rect,
            8.0,
            egui::Color32::from_rgba_unmultiplied(
                palette.surface_mid[0],
                palette.surface_mid[1],
                palette.surface_mid[2],
                palette.surface_mid[3],
            ),
            egui::Stroke::NONE,
            egui::StrokeKind::Inside,
        );
        match &self.mermaid_preview {
            Some(Ok((_, display))) => {
                crate::canvas::CanvasView::paint_document_thumbnail(&painter, rect, display)
            }
            preview => {
                let (message, color) = match preview {
                    Some(Err(error)) => (error.as_str(), palette.danger),
                    _ => ("输入流程图后显示预览", palette.text_muted),
                };
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    message,
                    ui_style::font(ui.ctx(), theme.typography.ui_size),
                    egui::Color32::from_rgba_unmultiplied(color[0], color[1], color[2], color[3]),
                );
            }
        }
        let (insert, cancel) = ui
            .horizontal(|ui| {
                let enabled = matches!(self.mermaid_preview, Some(Ok(_)));
                let insert = ui
                    .add_enabled_ui(enabled, |ui| {
                        ui_style::button(ui, "插入流程图", true, egui::vec2(108.0, 32.0))
                    })
                    .inner
                    .clicked();
                let cancel = ui_style::button(ui, "取消", false, egui::vec2(64.0, 32.0)).clicked();
                (insert, cancel)
            })
            .inner;
        if insert && let Some(Ok((doc, _))) = self.mermaid_preview.take() {
            self.mermaid_import = Some(doc);
        }
        insert || cancel
    }
}

/// 将文本截断到不超过 `limit` 个 UTF-8 字节，且不切开多字节字符。
fn truncate_utf8(value: &mut String, limit: usize) {
    if value.len() <= limit {
        return;
    }
    let mut end = limit;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value.truncate(end);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mermaid_input_truncates_on_utf8_boundary() {
        let mut text = "中".repeat(4);
        truncate_utf8(&mut text, 7);
        assert_eq!(text, "中中");
        let mut ascii = "abcdef".to_owned();
        truncate_utf8(&mut ascii, 3);
        assert_eq!(ascii, "abc");
    }
    use crate::app::{
        LineToIoApp,
        tests::{workspace_click, workspace_frame, workspace_label},
    };
    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }
    fn ready(ctx: &egui::Context, app: &mut LineToIoApp) {
        for _ in 0..3 {
            workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
        }
    }
    fn open_commands(ctx: &egui::Context, app: &mut LineToIoApp) {
        ready(ctx, app); // 模态层在关闭后的下一帧退出命中判定。
        workspace_click(ctx, app, egui::pos2(34.0, 34.0));
        let p = workspace_label(ctx, app, "命令查找");
        workspace_click(ctx, app, p);
        ready(ctx, app);
    }
    #[test]
    fn search_empty_results_keyboard_navigation_and_escape_preserve_canvas() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        ready(&ctx, &mut app);
        open_commands(&ctx, &mut app);
        workspace_frame(
            &ctx,
            &mut app,
            vec![egui::Event::Text("not-a-command".into())],
        )
        .drop_without_applying_deltas();
        workspace_label(&ctx, &mut app, "没有匹配的命令");
        workspace_frame(&ctx, &mut app, vec![key(egui::Key::Enter)]).drop_without_applying_deltas();
        assert!(app.dialogs.is_open());
        assert!(app.session.doc().is_empty());
        workspace_frame(&ctx, &mut app, vec![egui::Event::Text("x".into())])
            .drop_without_applying_deltas();
        assert!(
            app.dialogs.query.ends_with('x'),
            "无结果按 Enter 后搜索框仍应接收输入"
        );
        workspace_frame(&ctx, &mut app, vec![key(egui::Key::Escape)])
            .drop_without_applying_deltas();
        assert!(!app.dialogs.is_open());
        open_commands(&ctx, &mut app);
        // 第一项选择工具，下一项矩形；键盘事件应留在模态而不是切换画布工具。
        workspace_frame(&ctx, &mut app, vec![key(egui::Key::ArrowDown)])
            .drop_without_applying_deltas();
        workspace_frame(&ctx, &mut app, vec![key(egui::Key::Enter)]).drop_without_applying_deltas();
        assert_eq!(app.toolbar.active, Tool::Place(ShapeKind::Rect));
        assert!(app.session.doc().is_empty());
        assert!(!app.dialogs.is_open());
    }
    #[test]
    fn escape_and_search_during_inline_edit_do_not_cancel_or_change_text_draft() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        ready(&ctx, &mut app);
        app.canvas.text_editor.begin(
            None,
            lineto_geom::Rect::new(350.0, 180.0, 600.0, 300.0),
            "保留草稿".into(),
            lineto_doc::Style::default(),
        );
        ready(&ctx, &mut app);
        open_commands(&ctx, &mut app);
        workspace_frame(&ctx, &mut app, vec![egui::Event::Text("矩形".into())])
            .drop_without_applying_deltas();
        workspace_frame(&ctx, &mut app, vec![key(egui::Key::Enter)]).drop_without_applying_deltas();
        assert!(app.dialogs.is_open(), "编辑期间工具命令必须禁用");
        workspace_frame(&ctx, &mut app, vec![key(egui::Key::Escape)])
            .drop_without_applying_deltas();
        assert!(!app.dialogs.is_open());
        assert!(app.canvas.text_editor.is_open());
        assert!(app.session.doc().is_empty());
        ready(&ctx, &mut app);
        workspace_frame(&ctx, &mut app, vec![egui::Event::Text("继续".into())])
            .drop_without_applying_deltas();
        app.canvas
            .text_editor
            .request(crate::canvas::text_editor::TextAction::Accept);
        workspace_frame(&ctx, &mut app, vec![]).drop_without_applying_deltas();
        assert!(
            app.session.doc().elements().iter().any(
                |e| matches!(&e.kind,lineto_doc::ElementKind::Text{text,..} if text.contains("保留草稿")&&text.contains("继续")&&!text.contains("矩形"))
            ),
            "搜索字符不能进入底层原位编辑器，实际 {:?}",app.session.doc().elements().iter().map(|e|format!("{:?}",e.kind)).collect::<Vec<_>>()
        );
    }
    #[test]
    fn help_is_a_separate_dialog_and_history_is_disabled_while_editing() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        ready(&ctx, &mut app);
        workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
        let p = workspace_label(&ctx, &mut app, "操作说明");
        workspace_click(&ctx, &mut app, p);
        ready(&ctx, &mut app);
        assert!(app.dialogs.is_open());
        let title = workspace_label(&ctx, &mut app, "操作说明");
        assert!(
            title.x > 250.0 && title.y > 50.0,
            "帮助不能是左上窄菜单的返回页"
        );
        let p = ctx
            .read_response(egui::Id::new("workspace_dialog_close"))
            .map(|r| r.rect.center())
            .unwrap_or(egui::pos2(-100.0, -100.0));
        workspace_click(&ctx, &mut app, p);
        assert!(!app.dialogs.is_open());
        app.session.execute(lineto_engine::Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: lineto_geom::Rect::new(350.0, 180.0, 600.0, 300.0),
            style: lineto_doc::Style::default(),
        });
        app.canvas.text_editor.begin(
            None,
            lineto_geom::Rect::new(350.0, 350.0, 600.0, 450.0),
            "draft".into(),
            lineto_doc::Style::default(),
        );
        ready(&ctx, &mut app);
        let undo = ctx.read_response(egui::Id::new("workspace_undo"));
        assert!(undo.as_ref().is_some_and(|r| !r.enabled()));
        let p = undo
            .map(|r| r.rect.center())
            .unwrap_or(egui::pos2(-100.0, -100.0));
        workspace_click(&ctx, &mut app, p);
        assert_eq!(app.session.doc().elements().iter().count(), 1);
        assert!(app.canvas.text_editor.is_open());
    }
    #[test]
    fn dialogs_fit_minimum_window_and_backdrop_click_does_not_create_a_shape() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.toolbar.active = Tool::Place(ShapeKind::Rect);
        ready(&ctx, &mut app);
        for dialog in [Dialog::Commands, Dialog::Help] {
            app.dialogs.open(&ctx, dialog, None);
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 400.0));
            for _ in 0..4 {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| app.show_contents(ui),
                )
                .drop_without_applying_deltas();
            }
            let close = ctx.read_response(egui::Id::new("workspace_dialog_close"));
            assert!(
                close.as_ref().is_some_and(|r| screen.contains_rect(r.rect)),
                "最小窗口必须能关闭弹层"
            );
            // 不以关闭后的新一轮点击冒充遮罩点击，释放当帧画布仍应被阻挡。
            for pressed in [true, false] {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events: vec![
                            egui::Event::PointerMoved(egui::pos2(620.0, 380.0)),
                            egui::Event::PointerButton {
                                pos: egui::pos2(620.0, 380.0),
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                        ..Default::default()
                    },
                    |ui| app.show_contents(ui),
                )
                .drop_without_applying_deltas();
            }
            assert!(!app.dialogs.is_open());
            assert!(app.session.doc().is_empty());
        }
    }
    #[test]
    fn search_composition_enter_does_not_execute_a_command() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.toolbar.active = Tool::Place(ShapeKind::Rect);
        ready(&ctx, &mut app);
        open_commands(&ctx, &mut app);
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::Ime(egui::ImeEvent::Preedit {
                    text: "椭圆".into(),
                    active_range_chars: None,
                }),
                key(egui::Key::Enter),
            ],
        )
        .drop_without_applying_deltas();
        assert!(app.dialogs.is_open(), "组字确认不能顺便执行搜索命令");
        assert_eq!(app.toolbar.active, Tool::Place(ShapeKind::Rect));
    }
    #[test]
    fn command_shortcut_opens_search_and_matches_documented_chinese_alias() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        ready(&ctx, &mut app);
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::ModifiersChanged(modifiers),
                egui::Event::Key {
                    key: egui::Key::K,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                },
            ],
        )
        .drop_without_applying_deltas();
        ready(&ctx, &mut app);
        assert!(app.dialogs.is_open());
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                egui::Event::Text("缩放".into()),
            ],
        )
        .drop_without_applying_deltas();
        workspace_label(&ctx, &mut app, "放大画布");
        workspace_label(&ctx, &mut app, "缩小画布");
        assert_eq!(app.toolbar.active, Tool::Select);
        assert!(app.session.doc().is_empty());
    }
    #[test]
    fn opening_a_modal_interrupts_uncommitted_creation_preview() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.toolbar.active = Tool::Place(ShapeKind::Rect);
        ready(&ctx, &mut app);
        let a = egui::pos2(350.0, 180.0);
        let b = egui::pos2(600.0, 350.0);
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::PointerMoved(a),
                egui::Event::PointerButton {
                    pos: a,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        )
        .drop_without_applying_deltas();
        workspace_frame(&ctx, &mut app, vec![egui::Event::PointerMoved(b)])
            .drop_without_applying_deltas();
        assert!(app.canvas.has_creation_preview());
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        workspace_frame(
            &ctx,
            &mut app,
            vec![
                egui::Event::ModifiersChanged(modifiers),
                egui::Event::Key {
                    key: egui::Key::K,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                },
            ],
        )
        .drop_without_applying_deltas();
        assert!(app.dialogs.is_open());
        assert!(
            !app.canvas.has_creation_preview(),
            "打开模态不能留下画布的旧创建手势"
        );
        assert!(app.session.doc().is_empty());
    }
    #[test]
    fn command_card_stays_centered_when_filtering_and_has_no_instruction_strip() {
        for (size, origin) in [
            (egui::vec2(1100.0, 720.0), egui::pos2(0.0, 0.0)),
            (egui::vec2(640.0, 400.0), egui::pos2(7.0, 24.0)),
        ] {
            let ctx = egui::Context::default();
            let mut app = LineToIoApp::new();
            let screen = egui::Rect::from_min_size(origin, size);
            app.dialogs.open(&ctx, Dialog::Commands, None);
            let frame = |app: &mut LineToIoApp, events| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        events,
                        ..Default::default()
                    },
                    |ui| app.show_contents(ui),
                )
            };
            for _ in 0..4 {
                frame(&mut app, vec![]).drop_without_applying_deltas();
            }
            let mut previous = None;
            for events in [vec![], vec![egui::Event::Text("找不到的命令".into())]] {
                let mut out = frame(&mut app, events);
                out.textures_delta.clear();
                assert!(!out.shapes.iter().any(|c|matches!(&c.shape,egui::Shape::Text(t) if ["↑ ↓ 选择","Enter 执行","Esc 关闭"].contains(&t.galley.text()))),"删除搜索框下的快捷键提示行");
                let card = crate::app::tests::painted_shapes(&out)
                    .into_iter()
                    .find_map(|shape| match shape {
                        egui::Shape::Rect(r)
                            if r.rect.width() > 400.0
                                && r.rect.height() > 150.0
                                && r.corner_radius.nw == 12
                                && r.fill.r() > 100
                                && r.fill.r() == r.fill.g() =>
                        {
                            Some(r.rect)
                        }
                        _ => None,
                    });
                assert!(
                    card.is_some_and(
                        |r| r.center().distance(screen.center()) < 1.5 && screen.contains_rect(r)
                    ),
                    "命令卡片应该以画布为中心：{card:?} / {screen:?}"
                );
                if let Some(before) = previous {
                    assert_eq!(card, Some(before), "筛选结果不应移动卡片");
                }
                previous = card;
                out.drop_without_applying_deltas();
            }
        }
    }
}

#[cfg(windows)]
fn read_webpage_html(path: &std::path::Path) -> Result<String, &'static str> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|_| "无法打开 HTML 文件")?;
    let limit = lineto_doc::MAX_WEBPAGE_HTML_BYTES;
    let mut data = Vec::new();
    file.take((limit + 4) as u64)
        .read_to_end(&mut data)
        .map_err(|_| "无法读取 HTML 文件")?;
    let data = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&data);
    if data.len() > limit {
        return Err("HTML 文件需在 256 KB 以内");
    }
    String::from_utf8(data.to_vec()).map_err(|_| "请选择 UTF-8 编码的 HTML 文件")
}
