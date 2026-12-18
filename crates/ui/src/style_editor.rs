//! 样式草稿绑定目标；显式应用后才写一次历史。
use lineto_doc::{ElementId, Style};
use lineto_engine::{Command, Session};

#[derive(Default)]
pub(crate) struct StyleEditor {
    target: Option<ElementId>,
    draft: Style,
    original: Style,
    initialized: bool,
    pub open: bool,
}

impl StyleEditor {
    pub fn sync(&mut self, session: &Session, new_style: Style) {
        if self.initialized && self.draft != self.original {
            return;
        }
        self.target = session.selection().ids().first().copied();
        self.draft = self
            .target
            .and_then(|id| session.doc().elements().get(id))
            .map_or(new_style, |e| e.style);
        self.original = self.draft;
        self.initialized = true;
    }

    pub fn preview(&self) -> Option<(ElementId, Style)> {
        (self.open && self.draft != self.original)
            .then_some(self.target)
            .flatten()
            .map(|id| (id, self.draft))
    }

    fn apply(&mut self, session: &mut Session, new_style: &mut Style) {
        if let Some(id) = self.target {
            session.execute(Command::SetStyle {
                id,
                style: self.draft,
            });
        } else {
            *new_style = self.draft;
        }
        self.original = self.draft;
    }

    pub fn show(&mut self, ctx: &egui::Context, session: &mut Session, new_style: &mut Style) {
        self.sync(session, *new_style);
        if !self.open {
            self.draft = self.original;
            return;
        }
        let mut open = self.open;
        egui::Window::new("样式")
            .open(&mut open)
            .default_pos(egui::pos2(12.0, 78.0))
            .default_width(178.0)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(
                    self.target
                        .map_or_else(|| "新建样式".to_owned(), |id| format!("对象 #{}", id.0)),
                );
                ui.small("调整后应用，取消不改变对象");
                color_row(ui, "描边", &mut self.draft.stroke);
                color_row(ui, "填充", &mut self.draft.fill);
                if ui.button("无填充").clicked() {
                    self.draft.fill[3] = 0;
                }
                color_row(ui, "文字", &mut self.draft.text_color);
                ui.horizontal(|ui| {
                    if ui.button("应用").clicked() {
                        self.apply(session, new_style);
                    }
                    if ui.button("取消").clicked() {
                        self.draft = self.original;
                    }
                });
            });
        if !open {
            self.draft = self.original;
        }
        self.open = open;
    }
}

fn color_row(ui: &mut egui::Ui, name: &str, color: &mut [u8; 4]) {
    ui.horizontal(|ui| {
        ui.label(name);
        ui.color_edit_button_srgba_unmultiplied(color)
            .on_hover_text(format!("{name}自定义颜色与透明度"));
    });
    ui.horizontal(|ui| {
        for (label, value) in [
            ("黑", [40, 40, 40, 255]),
            ("红", [210, 55, 55, 255]),
            ("蓝", [40, 100, 210, 255]),
            ("绿", [30, 135, 80, 255]),
            ("白", [255, 255, 255, 255]),
        ] {
            if ui.small_button(label).clicked() {
                *color = value;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::ShapeKind;
    use lineto_geom::Rect;
    #[test]
    fn style_draft_is_target_bound_and_only_apply_changes_document() {
        let mut s = Session::new();
        s.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
            style: Style::default(),
        });
        let id = s.selection().ids()[0];
        let mut new_style = Style::default();
        let mut editor = StyleEditor {
            open: true,
            ..Default::default()
        };
        editor.sync(&s, new_style);
        editor.draft.fill = [200, 20, 30, 255];
        s.selection_mut().clear();
        editor.sync(&s, new_style);
        assert_eq!(editor.target, Some(id));
        assert_eq!(s.doc().elements().get(id).map(|e| e.style.fill[3]), Some(0));
        editor.apply(&mut s, &mut new_style);
        assert_eq!(new_style, Style::default());
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style.fill),
            Some([200, 20, 30, 255])
        );
        s.undo();
        editor.draft = editor.original;
        editor.sync(&s, new_style);
        editor.draft.stroke = [0, 80, 200, 255];
        editor.apply(&mut s, &mut new_style);
        assert_eq!(new_style.stroke, [0, 80, 200, 255]);
        assert!(s.history().can_redo());
    }
}
