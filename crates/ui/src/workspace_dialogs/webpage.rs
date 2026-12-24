//! 网页卡片对话框字段与导入校验。
use super::*;

impl WorkspaceDialogs {
    pub(super) fn show_webpage(&mut self, ui: &mut egui::Ui, width: f32, composing: bool) -> bool {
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
