use crate::{ui_icons::Icon, ui_style};
use lineto_doc::Document;
use lineto_engine::{Command, CommandOutcome, DocumentFragment, Session};
use lineto_io::blocks::BlockLibrary;

#[derive(Clone, Copy)]
pub(in crate::app) enum BlockDialog {
    Save,
    Library,
}

impl BlockDialog {
    pub(super) fn height(self, screen_height: f32) -> f32 {
        match self {
            Self::Save => 152.0,
            Self::Library => (screen_height - 64.0).clamp(152.0, 360.0),
        }
    }
}

pub(in crate::app) enum BlockEvent {
    Saved,
    Insert(Document),
}

pub(super) struct Blocks {
    pub(super) library: Option<BlockLibrary>,
    document: Option<Document>,
    names: Vec<String>,
    load_error: Option<String>,
    action_error: Option<String>,
    event: Option<BlockEvent>,
}

impl Default for Blocks {
    fn default() -> Self {
        Self {
            library: BlockLibrary::user(),
            document: None,
            names: Vec::new(),
            load_error: None,
            action_error: None,
            event: None,
        }
    }
}

impl Blocks {
    pub(super) fn begin(&mut self, kind: BlockDialog, session: &Session) {
        self.load_error = None;
        self.action_error = None;
        let Some(library) = &self.library else {
            self.load_error = Some("无法找到本机的块库目录".into());
            return;
        };
        match kind {
            BlockDialog::Save => match session.copy_block() {
                Ok(doc) => self.document = Some(doc),
                Err(_) => self.load_error = Some("无法完整复制当前选区".into()),
            },
            BlockDialog::Library => match library.names() {
                Ok(names) => self.names = names,
                Err(error) => self.load_error = Some(error),
            },
        }
    }

    pub(super) fn close(&mut self, ctx: &egui::Context) {
        self.document = None;
        self.names.clear();
        ctx.memory_mut(|memory| memory.surrender_focus(name_id()));
    }

    pub(super) fn take_event(&mut self) -> Option<BlockEvent> {
        self.event.take()
    }

    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        kind: BlockDialog,
        query: &mut String,
        focus: &mut bool,
        composing: bool,
    ) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.heading(match kind {
                BlockDialog::Save => "保存为块",
                BlockDialog::Library => "块库",
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close =
                    ui_style::icon_button(ui, "block_close", Icon::Close, "关闭", true).clicked();
            });
        });
        if let Some(error) = &self.load_error {
            ui.label(error);
            return close;
        }
        match kind {
            BlockDialog::Save => close |= self.show_save(ui, query, focus, composing),
            BlockDialog::Library => close |= self.show_library(ui),
        }
        close
    }

    fn show_save(
        &mut self,
        ui: &mut egui::Ui,
        name: &mut String,
        focus: &mut bool,
        composing: bool,
    ) -> bool {
        let edit = ui.add_sized(
            [ui.available_width(), ui_style::CONTROL_HEIGHT],
            egui::TextEdit::singleline(name)
                .id(name_id())
                .return_key(None)
                .hint_text("块名称"),
        );
        if std::mem::take(focus) {
            edit.request_focus();
        }
        if edit.changed() {
            self.action_error = None;
        }
        let valid = BlockLibrary::valid_name(name);
        let submit = ui
            .add_enabled_ui(valid, |ui| {
                ui_style::button(ui, "保存块", true, egui::vec2(88.0, 32.0))
            })
            .inner
            .clicked();
        let enter = !composing
            && edit.has_focus()
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        if valid
            && (submit || enter)
            && let (Some(library), Some(doc)) = (&self.library, &self.document)
        {
            match library.save(name, doc) {
                Ok(()) => {
                    self.event = Some(BlockEvent::Saved);
                    return true;
                }
                Err(error) => self.action_error = Some(error),
            }
        }
        if let Some(error) = &self.action_error {
            ui.label(error);
        } else if !valid && !name.trim().is_empty() {
            ui.label("名称过长或含有控制字符，请修改后保存");
        }
        false
    }

    fn show_library(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(error) = &self.action_error {
            ui.label(error);
        }
        if self.names.is_empty() {
            ui.label("块库是空的。选中画布对象后，可以用「保存为块」添加。");
            return false;
        }
        let picked = egui::ScrollArea::vertical()
            .max_height(ui.available_height())
            .show(ui, |ui| {
                let mut picked = None;
                ui.spacing_mut().item_spacing.y = 0.0;
                for name in &self.names {
                    let row = ui_style::menu_item(ui, Icon::Open, name, Some("插入"), true, false);
                    if row.clicked() {
                        picked = Some(name);
                    }
                }
                picked
            })
            .inner;
        if let (Some(library), Some(name)) = (&self.library, picked) {
            match library.open(name) {
                Ok(doc) => {
                    self.event = Some(BlockEvent::Insert(doc));
                    return true;
                }
                Err(error) => {
                    self.action_error = Some(error);
                    ui.ctx().request_repaint();
                }
            }
        }
        false
    }
}

fn name_id() -> egui::Id {
    egui::Id::new("workspace_block_name")
}

impl crate::app::LineToIoApp {
    pub(in crate::app) fn apply_block_event(&mut self, ctx: &egui::Context, event: BlockEvent) {
        let now = ctx.input(|input| input.time);
        match event {
            BlockEvent::Saved => self.notify(now, "已保存到块库"),
            BlockEvent::Insert(doc) => {
                let Some(bounds) = doc.elements().bounds() else {
                    self.notify(now, "无法确定块的位置");
                    return;
                };
                let center = self.canvas.viewport_center();
                let outcome = self.session.execute(Command::PasteFragment {
                    fragment: DocumentFragment::from_document(&doc),
                    layer: lineto_doc::LayerId::DEFAULT,
                    dx: center.x - bounds.center().x,
                    dy: center.y - bounds.center().y,
                });
                match outcome {
                    CommandOutcome::Applied { .. } => {
                        self.toolbar.active = crate::toolbar::Tool::Select
                    }
                    CommandOutcome::Rejected { reason } => {
                        self.notify(now, format!("无法插入块：{reason}"))
                    }
                    CommandOutcome::Unchanged => {}
                }
            }
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use crate::app::workspace_dialogs::tests::ready;
    use crate::app::{
        LineToIoApp,
        tests::{workspace_click, workspace_frame, workspace_label},
    };

    #[test]
    fn canvas_block_library_saves_and_inserts_editable_objects()
    -> Result<(), Box<dyn std::error::Error>> {
        use lineto_doc::{ArrowEndpoint, Document, ElementId, ElementKind, ShapeKind, Style};
        use lineto_engine::{Command, CommandOutcome};
        use lineto_geom::{Point, Rect};
        use lineto_io::blocks::BlockLibrary;

        let root = std::env::temp_dir().join(format!(
            "lineto-block-library-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos(),
        ));
        let library = BlockLibrary::new(root.clone());
        let ctx = egui::Context::default();
        let mut source = LineToIoApp::new();
        source.dialogs.blocks.library = Some(library.clone());
        source.session.load(lineto_io::json::from_str(include_str!(
            "../../../io/tests/fixtures/v6.lto"
        ))?);
        let image = ElementId(1);
        let image_source = match &source
            .session
            .doc()
            .elements()
            .get(image)
            .ok_or("missing image")?
            .kind
        {
            ElementKind::Image { data, .. } => data.source().to_owned(),
            _ => return Err("fixture is missing the expected image".into()),
        };
        let mut add = |command| match source.session.execute(command) {
            CommandOutcome::Applied { changed } => Ok(changed[0]),
            outcome => Err(format!("{outcome:?}")),
        };
        let left = add(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(-30.0, -30.0, 72.0, 72.0),
            style: Style::default(),
        })?;
        let right = add(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(185.0, 20.0, 240.0, 75.0),
            style: Style::default(),
        })?;
        add(Command::SetContainer {
            child: image,
            parent: Some(left),
        })?;
        let arrow = add(Command::Connect {
            from: left,
            to: right,
            style: Style::default(),
        })?;
        let external_target = add(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(310.0, 20.0, 365.0, 75.0),
            style: Style::default(),
        })?;
        let outside = add(Command::Connect {
            from: right,
            to: external_target,
            style: Style::default(),
        })?;
        add(Command::SetVertices {
            id: left,
            points: vec![
                Point::new(-30.0, -30.0),
                Point::new(72.0, -30.0),
                Point::new(72.0, 72.0),
                Point::new(-18.0, 72.0),
            ],
        })?;
        add(Command::Group {
            ids: vec![left, right, arrow, outside],
        })?;
        let points = source
            .session
            .doc()
            .elements()
            .outline_vertices(left)
            .ok_or("missing outline")?
            .to_vec();
        source.session.selection_mut().set(vec![right]);
        let version = source.session.doc_version();
        let name = "流程块";
        ready(&ctx, &mut source);
        for duplicate in [false, true] {
            workspace_click(&ctx, &mut source, egui::pos2(34.0, 34.0));
            let row = workspace_label(&ctx, &mut source, "保存为块…");
            workspace_click(&ctx, &mut source, row);
            ready(&ctx, &mut source);
            workspace_frame(&ctx, &mut source, vec![egui::Event::Text(name.into())])
                .drop_without_applying_deltas();
            let save = workspace_label(&ctx, &mut source, "保存块");
            workspace_click(&ctx, &mut source, save);
            if duplicate {
                workspace_label(&ctx, &mut source, "已有同名块，请换一个名称");
            } else {
                assert!(!source.dialogs.is_open());
                ready(&ctx, &mut source);
            }
        }
        assert_eq!(source.session.doc_version(), version);
        assert_eq!(library.names()?, [name]);
        drop(source);

        let ctx = egui::Context::default();
        let mut target = LineToIoApp::new();
        target.dialogs.blocks.library = Some(BlockLibrary::new(root.clone()));
        let mut destination = Document::new();
        destination.reserve_ids_above(ElementId(100));
        target.session.load(destination);
        ready(&ctx, &mut target);
        workspace_click(&ctx, &mut target, egui::pos2(34.0, 34.0));
        let row = workspace_label(&ctx, &mut target, "块库…");
        workspace_click(&ctx, &mut target, row);
        ready(&ctx, &mut target);
        let block = workspace_label(&ctx, &mut target, name);
        workspace_click(&ctx, &mut target, block);
        assert!(!target.dialogs.is_open());
        let store = target.session.doc().elements();
        let ids: Vec<_> = store.iter().map(|element| element.id).collect();
        let [image, left, right, arrow, outside] = ids[..] else {
            return Err(format!("unexpected inserted ids: {ids:?}").into());
        };
        assert!(ids.iter().all(|id| id.0 > 100));
        assert_eq!(
            store.group_of(left),
            Some(&[left, right, arrow, outside][..])
        );
        assert_eq!(store.container_of(image), Some(left));
        assert_eq!(store.outline_vertices(left), Some(points.as_slice()));
        assert!(
            matches!(&store.get(image).ok_or("missing pasted image")?.kind,
            ElementKind::Image { data, .. } if data.source() == image_source)
        );
        assert!(
            matches!(store.get(arrow).ok_or("missing pasted arrow")?.kind,
            ElementKind::Arrow { start: ArrowEndpoint::Bound(a), end: ArrowEndpoint::Bound(b), .. }
            if (a, b) == (left, right))
        );
        assert!(
            matches!(store.get(outside).ok_or("missing outside arrow")?.kind,
            ElementKind::Arrow { start: ArrowEndpoint::Bound(a), end: ArrowEndpoint::Free(_), .. }
            if a == right)
        );
        let center = store.bounds().ok_or("missing block bounds")?.center();
        assert_eq!(center, target.canvas.viewport_center());
        assert!(matches!(
            target.session.execute(Command::SetText {
                id: left,
                text: "编辑后".into()
            }),
            CommandOutcome::Applied { .. }
        ));
        target.session.undo();
        target.session.undo();
        assert!(target.session.doc().is_empty());
        let block_file = std::fs::read_dir(&root)?
            .next()
            .ok_or("missing block file")??
            .path();
        std::fs::remove_file(block_file)?;
        std::fs::remove_dir(root)?;
        Ok(())
    }
}
