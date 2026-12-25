use crate::{ui_icons::Icon, ui_style};
use egui::{Context, Rect, pos2, vec2};
use lineto_doc::Document;
use lineto_engine::{Command, CommandOutcome, DocumentFragment, Session};
use lineto_io::blocks::BlockLibrary;
use lineto_io::settings::BrushPanelPosition::{self, Bottom, Right};

#[derive(Clone, Copy)]
enum BlockMode {
    Save(u64),
    Library,
}

pub(in crate::app) enum BlockEvent {
    Saved,
    Insert(Document),
}

pub(super) struct Blocks {
    pub(super) library: Option<BlockLibrary>,
    mode: Option<BlockMode>,
    name: String,
    focus: bool,
    composing: bool,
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
            mode: None,
            name: String::new(),
            focus: false,
            composing: false,
            document: None,
            names: Vec::new(),
            load_error: None,
            action_error: None,
            event: None,
        }
    }
}

impl Blocks {
    fn begin(&mut self, ctx: &Context, mode: BlockMode, session: &Session) {
        self.close(ctx);
        self.mode = Some(mode);
        self.focus = matches!(mode, BlockMode::Save(_));
        self.load_error = None;
        self.action_error = None;
        let Some(library) = &self.library else {
            self.load_error = Some("无法找到本机的块库目录".into());
            return;
        };
        match mode {
            BlockMode::Save(_) => match session.copy_block() {
                Ok(doc) => self.document = Some(doc),
                Err(_) => self.load_error = Some("无法完整复制当前选区".into()),
            },
            BlockMode::Library => match library.names() {
                Ok(names) => self.names = names,
                Err(error) => self.load_error = Some(error),
            },
        }
    }

    fn close(&mut self, ctx: &egui::Context) {
        self.mode = None;
        self.name.clear();
        self.focus = false;
        self.composing = false;
        self.document = None;
        self.names.clear();
        ctx.memory_mut(|memory| memory.surrender_focus(name_id()));
    }

    pub(super) fn take_event(&mut self) -> Option<BlockEvent> {
        self.event.take()
    }

    fn contents(&mut self, ui: &mut egui::Ui, mode: BlockMode, composing: bool) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.heading(match mode {
                BlockMode::Save(_) => "保存为块",
                BlockMode::Library => "块库",
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close =
                    ui_style::icon_button(ui, "block_close", Icon::Close, "关闭", true).clicked();
            });
        });
        ui.separator();
        if let Some(error) = &self.load_error {
            ui.label(error);
            return close;
        }
        match mode {
            BlockMode::Save(_) => {
                close |= egui::ScrollArea::vertical()
                    .show(ui, |ui| self.show_save(ui, composing))
                    .inner;
            }
            BlockMode::Library => close |= self.show_library(ui),
        }
        close
    }

    fn show_save(&mut self, ui: &mut egui::Ui, composing: bool) -> bool {
        let edit = ui.add_sized(
            [ui.available_width(), ui_style::CONTROL_HEIGHT],
            egui::TextEdit::singleline(&mut self.name)
                .id(name_id())
                .return_key(None)
                .hint_text("块名称"),
        );
        if std::mem::take(&mut self.focus) {
            edit.request_focus();
        }
        if edit.changed() {
            self.action_error = None;
        }
        let valid = BlockLibrary::valid_name(&self.name);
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
            match library.save(&self.name, doc) {
                Ok(()) => {
                    self.event = Some(BlockEvent::Saved);
                    return true;
                }
                Err(error) => self.action_error = Some(error),
            }
        }
        if let Some(error) = &self.action_error {
            ui.label(error);
        } else if !valid && !self.name.trim().is_empty() {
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

impl super::WorkspaceDialogs {
    pub(in crate::app) fn open_blocks(&mut self, ctx: &Context, session: &Session, save: bool) {
        let mode = if save {
            BlockMode::Save(session.document_generation())
        } else {
            BlockMode::Library
        };
        egui::Popup::close_all(ctx);
        self.blocks.begin(ctx, mode, session);
        ctx.request_repaint();
    }

    pub(in crate::app) fn show_blocks(
        &mut self,
        ctx: &Context,
        space: Rect,
        property: Rect,
        dock: Option<BrushPanelPosition>,
        document_generation: u64,
    ) -> Rect {
        let Some(mode) = self.blocks.mode.filter(|_| !self.is_open()) else {
            return Rect::NOTHING;
        };
        if matches!(mode, BlockMode::Save(generation) if generation != document_generation) {
            self.blocks.close(ctx);
            return Rect::NOTHING;
        }
        let gap = lineto_theme::Theme::light().spacing.md;
        let mut slot = space;
        let left = dock == Some(Right)
            || (dock.is_none() && property.is_positive() && property.center().x > space.center().x);
        if property.is_positive() {
            if dock == Some(Bottom) {
                slot.max.y = property.top() - gap;
            } else if left {
                slot.max.x = property.left() - gap;
            } else {
                slot.min.x = property.right() + gap;
            }
        }
        let frame = ui_style::frame();
        let margins = frame.total_margin().sum();
        let width = (space.width() * 0.45).min(256.0).min(slot.width());
        let height = slot.height();
        if width < margins.x + 64.0 || height < margins.y + ui_style::CONTROL_HEIGHT {
            return Rect::NOTHING;
        }
        let composing = self.blocks.track_composition(ctx);
        if !composing
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.blocks.close(ctx);
            return Rect::NOTHING;
        }
        let x = if left {
            slot.left()
        } else {
            slot.right() - width
        };
        let area = egui::Area::new(egui::Id::new("workspace_block_sidebar"))
            .fixed_pos(pos2(x, slot.top()))
            .default_size(vec2(width, height))
            .constrain(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(slot));
                frame
                    .show(ui, |ui| {
                        ui.set_width(width - margins.x);
                        ui.set_height(height - margins.y);
                        self.blocks.contents(ui, mode, composing)
                    })
                    .inner
            });
        if area.inner {
            self.blocks.close(ctx);
            ctx.request_repaint();
        }
        area.response.rect.intersect(slot)
    }
}

impl Blocks {
    fn track_composition(&mut self, ctx: &Context) -> bool {
        let mut composing = self.composing;
        if !ctx.memory(|memory| memory.has_focus(name_id())) {
            self.composing = false;
            return false;
        }
        ctx.input(|input| {
            for event in &input.events {
                match event {
                    egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                        self.composing = !text.is_empty();
                        composing |= self.composing;
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                        self.composing = false;
                        composing = true;
                    }
                    _ => {}
                }
            }
        });
        composing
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
    fn block_sidebar_follows_property_dock_and_leaves_canvas_interactive() -> Result<(), String> {
        use crate::app::workspace_dialogs::Action;
        use crate::toolbar::Tool;
        use egui::{CursorIcon, Event, Id, Modifiers, PointerButton, Rect, vec2};
        use lineto_io::settings::BrushPanelPosition::{Bottom, Left, Right};

        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.dialogs.blocks.library = None;
        app.toolbar.active = Tool::Fill;
        ready(&ctx, &mut app);
        app.execute_action(&ctx, Action::BlockLibrary);
        ready(&ctx, &mut app);
        let left_card = app.canvas.controls.panel;
        let right_library = app.canvas.controls.blocks;
        assert!(left_card.is_positive() && right_library.left() > 550.0);
        for (position, cursor) in [
            (right_library.center(), CursorIcon::Default),
            (egui::pos2(550.0, 360.0), CursorIcon::None),
            (left_card.center(), CursorIcon::Default),
        ] {
            let output = workspace_frame(&ctx, &mut app, vec![Event::PointerMoved(position)]);
            assert_eq!(output.platform_output.cursor_icon, cursor, "{position:?}");
            output.drop_without_applying_deltas();
        }

        let header = ctx
            .read_response(Id::new("object_properties").with("move"))
            .ok_or("区域填色属性栏没有拖动区")?
            .rect
            .center();
        let edge = egui::pos2(1078.0, 330.0);
        for (pos, button) in [(header, Some(true)), (edge, None), (edge, Some(false))] {
            let mut events = vec![Event::PointerMoved(pos)];
            if let Some(pressed) = button {
                events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            workspace_frame(&ctx, &mut app, events).drop_without_applying_deltas();
        }
        assert_eq!(app.style_editor.panel_dock, Some(Right));
        assert_eq!(app.preferences.canvas.brush_panel_position, Left);
        assert!(app.canvas.controls.blocks.right() < 550.0);
        assert!(
            !app.canvas
                .controls
                .blocks
                .intersects(app.canvas.controls.panel)
        );

        app.preferences.canvas.brush_panel_position = Bottom;
        ready(&ctx, &mut app);
        assert!(app.canvas.controls.blocks.left() > 550.0);
        assert!(
            !app.canvas
                .controls
                .blocks
                .intersects(app.canvas.controls.panel)
        );

        app.toolbar.active = Tool::Place(lineto_doc::ShapeKind::Rect);
        ready(&ctx, &mut app);
        workspace_click(&ctx, &mut app, egui::pos2(550.0, 320.0));
        assert_eq!(app.session.doc().elements().len(), 1);
        assert!(app.canvas.controls.blocks.is_positive());
        assert!(app.dialogs.blocks.mode.is_some());
        workspace_frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        )
        .drop_without_applying_deltas();
        assert!(app.dialogs.blocks.mode.is_none());
        assert!(!app.canvas.controls.blocks.is_positive());

        app.toolbar.active = Tool::Fill;
        app.preferences.canvas.brush_panel_position = Right;
        app.execute_action(&ctx, Action::BlockLibrary);
        let small = Rect::from_min_size(egui::Pos2::ZERO, vec2(640.0, 400.0));
        for _ in 0..3 {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(small),
                    ..Default::default()
                },
                |ui| app.show_contents(ui),
            )
            .drop_without_applying_deltas();
        }
        let controls = app.canvas.controls;
        assert!(controls.blocks.is_positive() && small.contains_rect(controls.blocks));
        assert!(controls.blocks.right() < controls.panel.left());
        Ok(())
    }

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
                assert!(source.dialogs.blocks.mode.is_none());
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
        assert!(target.dialogs.blocks.mode.is_none());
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
