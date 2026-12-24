//! 工作区的原生网页视图生命周期及输入遮挡。
use super::*;

impl LineToIoApp {
    pub fn set_web_preview_host(&mut self, host: impl crate::WebPreviewHost + 'static) {
        self.web_host = Some(Box::new(host));
    }

    pub(super) fn update_web_preview(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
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

    pub(super) fn hide_web_preview(&mut self) {
        if let Some(host) = self.web_host.as_mut() {
            host.hide();
        }
    }

    pub(super) fn apply_webpage_dialog(&mut self, ctx: &egui::Context) {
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
    }
}
