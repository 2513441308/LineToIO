use super::property_panel::{PanelKind, PropertyPanel};
use crate::ui_style;
use crate::webpage::CardStatus;
use egui::{Context, Rect, Ui, vec2};
use lineto_doc::{ElementId, WebpageSource};
use lineto_io::settings::BrushPanelPosition;

#[derive(Default)]
pub(crate) struct WebpageProperties {
    panel: PropertyPanel,
    target: Option<(u64, ElementId, WebpageSource)>,
    draft: SourceDraft,
}

#[derive(Default)]
struct SourceDraft {
    html_mode: bool,
    direct: bool,
    url: String,
    html: String,
    import_error: Option<&'static str>,
    #[cfg(all(test, windows))]
    next_import: Option<std::path::PathBuf>,
}

pub(crate) enum Change {
    Apply(WebpageSource),
    Toggle,
    OpenExternal(String),
}

impl WebpageProperties {
    pub(crate) fn docked_position(&self) -> Option<BrushPanelPosition> {
        self.panel.docked_position()
    }

    #[cfg(all(test, windows))]
    pub(crate) fn set_next_import(&mut self, path: std::path::PathBuf) {
        self.draft.next_import = Some(path);
    }

    pub(crate) fn clear(&mut self) {
        if self.target.take().is_some() {
            self.panel.cancel_drag();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn show(
        &mut self,
        ctx: &Context,
        space: Rect,
        position: BrushPanelPosition,
        key: (u64, ElementId),
        source: &WebpageSource,
        status: Option<&CardStatus>,
        locked: bool,
    ) -> (Option<Rect>, bool, Option<Change>) {
        if !matches!(&self.target, Some((generation, id, saved)) if (*generation, *id) == key && saved == source)
        {
            self.panel.cancel_drag();
            self.target = Some((key.0, key.1, source.clone()));
            self.draft = SourceDraft::from_source(source);
        }
        let mut action = None;
        let (rect, captured) = self.panel.show(
            ctx,
            space,
            position,
            PanelKind::Webpage,
            "网页卡片",
            None,
            (key.0, key.1.0),
            |ui, _, _| {
                ui.vertical(|ui| {
                    let result = self.draft.show(ui, source, status, locked);
                    if result.is_some() {
                        action = result;
                    }
                });
            },
        );
        (rect, captured, action)
    }
}

impl SourceDraft {
    fn from_source(source: &WebpageSource) -> Self {
        if crate::webpage::is_empty(source) {
            return Self::default();
        }
        match source {
            WebpageSource::Url { url, direct } => Self {
                url: url.clone(),
                direct: *direct,
                ..Self::default()
            },
            WebpageSource::Html(html) => Self {
                html_mode: true,
                html: html.to_string(),
                ..Self::default()
            },
        }
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        saved: &WebpageSource,
        status: Option<&CardStatus>,
        locked: bool,
    ) -> Option<Change> {
        let width = ui.available_width();
        let gap = ui.spacing().item_spacing.x;
        let half = (width - gap) * 0.5;
        let height = ui_style::CONTROL_HEIGHT;
        let edit = ui
            .add_enabled_ui(!locked, |ui| {
                let mut mode_buttons = |ui: &mut Ui, button_width| {
                    for (html, label) in [(false, "网址"), (true, "静态 HTML")] {
                        if ui_style::button(
                            ui,
                            label,
                            self.html_mode == html,
                            vec2(button_width, height),
                        )
                        .clicked()
                        {
                            self.html_mode = html;
                        }
                    }
                };
                if width < 144.0 {
                    mode_buttons(ui, width);
                } else {
                    ui.horizontal(|ui| mode_buttons(ui, half));
                }
                let source = if self.html_mode {
                    self.show_html(ui, width)
                } else {
                    self.show_url(ui, width)
                };
                ui.horizontal(|ui| {
                    let changed = source.as_ref().is_some_and(|source| source != saved);
                    if ui
                        .add_enabled_ui(changed, |ui| {
                            ui_style::button(ui, "应用", true, vec2(half, height))
                        })
                        .inner
                        .clicked()
                    {
                        return source.map(Change::Apply);
                    }
                    if ui_style::button(ui, "取消", false, vec2(half, height)).clicked() {
                        *self = Self::from_source(saved);
                    }
                    None
                })
                .inner
            })
            .inner;
        if edit.is_some() || crate::webpage::is_empty(saved) {
            return edit;
        }
        ui.separator();
        if let Some(CardStatus::Error(message)) = status {
            ui.label(message);
        }
        let active = matches!(status, Some(CardStatus::Loading | CardStatus::Loaded));
        let label = if active {
            "关闭预览"
        } else {
            "开启预览"
        };
        if ui_style::button(ui, label, active, vec2(width, height)).clicked() {
            return Some(Change::Toggle);
        }
        if let WebpageSource::Url { url, .. } = saved
            && ui_style::button(ui, "用浏览器打开", false, vec2(width, height)).clicked()
        {
            return Some(Change::OpenExternal(url.clone()));
        }
        None
    }

    fn show_url(&mut self, ui: &mut Ui, width: f32) -> Option<WebpageSource> {
        ui.add_sized(
            [width, ui_style::CONTROL_HEIGHT],
            egui::TextEdit::singleline(&mut self.url)
                .id(ui.id().with("webpage_url"))
                .return_key(None)
                .hint_text("https://example.com"),
        );
        for (direct, label) in [(false, "内嵌框"), (true, "独立浏览器视图")] {
            if ui_style::button(
                ui,
                label,
                self.direct == direct,
                vec2(width, ui_style::CONTROL_HEIGHT),
            )
            .clicked()
            {
                self.direct = direct;
            }
        }
        let url = lineto_doc::webpage_url(&self.url);
        if url.is_none() && !self.url.is_empty() {
            ui.label("请输入有效的 HTTP 或 HTTPS 地址");
        }
        url.map(|url| WebpageSource::Url {
            url: url.into(),
            direct: self.direct,
        })
    }

    fn show_html(&mut self, ui: &mut Ui, width: f32) -> Option<WebpageSource> {
        #[cfg(windows)]
        if ui_style::button(
            ui,
            "导入 HTML 文件",
            false,
            vec2(width, ui_style::CONTROL_HEIGHT),
        )
        .clicked()
            && let Some(path) = self.pick_html()
        {
            self.import_html(&path);
        }
        if ui
            .add(
                egui::TextEdit::multiline(&mut self.html)
                    .desired_width(width)
                    .desired_rows(3)
                    .lock_focus(true)
                    .hint_text("<h1>页面标题</h1>"),
            )
            .changed()
        {
            self.import_error = None;
        }
        if let Some(error) = self.import_error {
            ui.label(error);
        } else if self.html.len() > lineto_doc::MAX_WEBPAGE_HTML_BYTES {
            ui.label("HTML 内容需在 256 KB 以内");
        }
        if self.html.trim().is_empty() || self.html.len() > lineto_doc::MAX_WEBPAGE_HTML_BYTES {
            return None;
        }
        WebpageSource::Html(self.html.as_str().into())
            .normalized()
            .filter(|source| !crate::webpage::is_empty(source))
    }

    #[cfg(windows)]
    fn pick_html(&mut self) -> Option<std::path::PathBuf> {
        #[cfg(test)]
        return self.next_import.take();
        #[cfg(not(test))]
        lineto_io::dialog::pick_html()
    }

    #[cfg(windows)]
    fn import_html(&mut self, path: &std::path::Path) {
        match read_webpage_html(path) {
            Ok(html) => {
                self.html = html;
                self.import_error = None;
            }
            Err(error) => self.import_error = Some(error),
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
