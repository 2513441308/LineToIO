//! 工作区的原生网页视图生命周期及输入遮挡。
use super::*;

impl LineToIoApp {
    pub fn set_web_preview_host(&mut self, host: impl crate::WebPreviewHost + 'static) {
        self.web_host = Some(Box::new(host));
    }

    pub(super) fn update_web_preview(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let blocked = self.dialogs.is_open()
            || self.canvas.webpage.placement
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
                    matches!(&element.kind, lineto_doc::ElementKind::Webpage { source, .. }
                        if !crate::webpage::is_empty(source))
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

    pub(super) fn show_webpage_properties(&mut self, ctx: &egui::Context, space: Rect) -> Rect {
        use crate::style_editor::webpage_properties::Change;
        let rect_id = egui::Id::new("object_properties_rect");
        let selected = match self.session.selection().ids() {
            [id] if self.toolbar.active == Tool::Select
                && !self.canvas.webpage.placement
                && !self.canvas.text_editor.is_open() =>
            {
                self.session.doc().elements().get(*id)
            }
            _ => None,
        };
        let Some(element) = selected
            .filter(|element| matches!(element.kind, lineto_doc::ElementKind::Webpage { .. }))
        else {
            self.webpage_properties.clear();
            return ctx
                .data(|d| d.get_temp::<Rect>(rect_id))
                .unwrap_or(Rect::NOTHING);
        };
        let id = element.id;
        let lineto_doc::ElementKind::Webpage { source, .. } = &element.kind else {
            return Rect::NOTHING;
        };
        let (rect, captured, change) = self.webpage_properties.show(
            ctx,
            space,
            self.preferences.canvas.brush_panel_position,
            (self.session.document_generation(), id),
            source,
            self.canvas.webpage.cards.get(&id),
            self.session.doc().elements().is_locked(id),
        );
        self.style_editor.panel_captures_pointer = captured;
        self.style_editor.panel_dock = rect.and_then(|_| self.webpage_properties.docked_position());
        if let Some(rect) = rect {
            ctx.data_mut(|d| d.insert_temp(rect_id, rect));
        }
        if let Some(change) = change {
            match change {
                Change::Apply(source) => {
                    if matches!(
                        self.session
                            .execute(lineto_engine::Command::SetWebpageSource { id, source }),
                        lineto_engine::CommandOutcome::Applied { .. }
                    ) {
                        // The host reloads when the source changes. Keep the power state.
                        if self.canvas.webpage.is_open(id) {
                            self.canvas
                                .webpage
                                .cards
                                .insert(id, crate::webpage::CardStatus::Loading);
                        } else {
                            self.canvas.webpage.cards.remove(&id);
                        }
                    }
                }
                Change::Toggle => self.canvas.webpage.toggle(id),
                Change::OpenExternal(url) => self.canvas.webpage.open_external = Some(url),
            }
            ctx.request_repaint();
        }
        rect.unwrap_or(Rect::NOTHING)
    }

    pub(super) fn open_webpage_external(&mut self, ctx: &egui::Context) {
        if let Some(url) = self.canvas.webpage.open_external.take()
            && let Some(url) = lineto_doc::webpage_url(&url)
        {
            ctx.open_url(egui::OpenUrl::new_tab(url.as_str()));
        }
    }
}
