use super::{Action, LineToIoApp, workspace_dialogs};
use crate::{toolbar::Tool, ui_icons::Icon, ui_style};
use lineto_engine::Session;

pub(crate) fn property_actions_popup_id() -> egui::Id {
    egui::Id::new("property_selection_actions")
}

fn property_actions(
    ui: &mut egui::Ui,
    session: &Session,
    tool: Tool,
    placement: Option<ui_style::BrushPopup>,
) -> Option<Action> {
    if tool == Tool::Vertices {
        ui.label("拖动顶点，点边加点，右键删点。");
        return ui_style::menu_item(ui, Icon::Select, "结束顶点编辑", None, true, false)
            .clicked()
            .then_some(Action::Tool(Tool::Select));
    }
    if tool != Tool::Select || session.selection().ids().is_empty() {
        return None;
    }
    let Some(placement) = placement else {
        return selection_rows(ui, session);
    };
    let popup_id = property_actions_popup_id();
    let response = ui_style::button(
        ui,
        "选区操作",
        egui::Popup::is_id_open(ui.ctx(), popup_id),
        egui::vec2(ui.available_width(), ui_style::CONTROL_HEIGHT),
    );
    let (anchor, align, gap) = placement.placement(response.rect, ui.ctx().content_rect());
    egui::Popup::from_toggle_button_response(&response)
        .id(popup_id)
        .anchor(anchor)
        .align(align)
        .align_alternatives(&[])
        .gap(gap)
        .frame(ui_style::menu_frame())
        .show(|ui| {
            ui.set_width(144.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            selection_rows(ui, session)
        })
        .and_then(|popup| popup.inner)
}

fn selection_rows(ui: &mut egui::Ui, session: &Session) -> Option<Action> {
    let mut chosen = None;
    for entry in workspace_dialogs::entries().filter(|entry| {
        matches!(
            entry.action,
            Action::Group
                | Action::Ungroup
                | Action::Tool(Tool::Vertices | Tool::Fill)
                | Action::SaveBlock
                | Action::BlockLibrary
        )
    }) {
        let enabled = entry.action.enabled(session, false);
        if matches!(
            entry.action,
            Action::Group | Action::Ungroup | Action::Tool(Tool::Vertices)
        ) && !enabled
        {
            continue;
        }
        if ui_style::menu_item(ui, entry.icon, entry.label, None, enabled, false).clicked() {
            chosen = Some(entry.action);
        }
    }
    chosen
}

impl LineToIoApp {
    pub(super) fn show_property_sidebar(
        &mut self,
        ctx: &egui::Context,
        controls: &mut ui_style::WorkspaceControls,
        panel_width: f32,
        panel_space: egui::Rect,
    ) -> (bool, Tool) {
        let property_tool = self.toolbar.active;
        if property_tool == Tool::SmartPen {
            self.canvas.smart_pen_styles = self.tool_styles.shape_styles().clone();
        }
        self.canvas.new_style = self.tool_styles.get(property_tool);
        self.style_editor
            .sync_context(&self.session, &self.canvas.new_style, property_tool);
        let editing = self.canvas.text_editor.is_open();
        self.canvas.text_input_blocked = editing;
        let picker = crate::style_editor::font_popup_id();
        let was_open = egui::Popup::is_id_open(ctx, picker);
        let brush_was_open = crate::style_editor::brush_popup_open(ctx)
            || crate::style_editor::property_color_popup_open(ctx)
            || egui::Popup::is_id_open(ctx, property_actions_popup_id());
        if was_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            egui::Popup::close_id(ctx, picker);
        }
        let mut selection_style = self.canvas.text_editor.selection_style();
        let selection_before = selection_style.clone();
        let property_action = std::cell::Cell::new(None);
        let rename_title =
            property_tool == Tool::Select && Action::RenameObject.enabled(&self.session, editing);
        self.style_editor.show(
            ctx,
            panel_width,
            panel_space,
            self.preferences.canvas.brush_panel_position,
            &mut self.session,
            &self.font_choices,
            &self.preferences.shortcuts,
            self.canvas.text_editor.properties_mut(),
            self.font_loader.as_ref(),
            selection_style.as_mut(),
            &mut self.canvas.eraser_radius,
            rename_title,
            |ui, session, placement| {
                property_action.set(property_actions(ui, session, property_tool, placement))
            },
        );
        if let Some(action) = property_action.into_inner() {
            egui::Popup::close_id(ctx, property_actions_popup_id());
            self.execute_action(ctx, action);
            ctx.request_repaint();
        }
        let picker_open = egui::Popup::is_id_open(ctx, picker);
        if editing && was_open && !picker_open && !self.dialogs.is_open() {
            ctx.memory_mut(|m| m.request_focus(egui::Id::new("document_text_draft")));
        }
        if selection_style != selection_before
            && let Some(selection) = selection_style
        {
            self.canvas.text_editor.apply_style_to_selection(selection);
        }
        controls.panel = self.show_webpage_properties(ctx, panel_space);
        if !self.document_modal_open() {
            controls.blocks = self.dialogs.show_blocks(
                ctx,
                panel_space,
                controls.panel,
                self.style_editor.panel_dock,
                self.session.document_generation(),
            );
        }
        self.canvas.controls = *controls;
        self.canvas.overlay_input_blocked = picker_open
            || self.style_editor.panel_captures_pointer
            || brush_was_open
            || crate::style_editor::brush_popup_open(ctx)
            || crate::style_editor::property_color_popup_open(ctx)
            || egui::Popup::is_id_open(ctx, property_actions_popup_id())
            || self.document_modal_open()
            || self.dialogs.is_open();
        self.canvas.confirm_tool_style_on_blank = self.style_editor.tool_draft().is_some();
        if !editing
            && self.canvas.confirm_tool_style_on_blank
            && matches!(property_tool, Tool::Pen | Tool::Text | Tool::Fill)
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
        (editing, property_tool)
    }

    pub(super) fn execute_selection_action(&mut self, action: Action) {
        match action {
            Action::Delete => {
                self.session.execute(lineto_engine::Command::Delete {
                    ids: self.session.selection().ids().to_vec(),
                });
            }
            Action::Group | Action::Ungroup => {
                let ids = self.session.selection().ids().to_vec();
                self.session.execute(if action == Action::Group {
                    lineto_engine::Command::Group { ids }
                } else {
                    lineto_engine::Command::Ungroup { ids }
                });
            }
            Action::ToggleLock => {
                self.session.execute(lineto_engine::Command::SetLocked {
                    ids: self.session.selection().ids().to_vec(),
                    locked: !self.selection_is_locked(),
                });
            }
            _ => {}
        }
    }

    pub(super) fn handle_selection_shortcuts(&mut self, ctx: &egui::Context) {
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
            self.execute_action(ctx, action);
        }
        if let Some(action) = [Action::Ungroup, Action::Group]
            .into_iter()
            .find(|action| ctx.input(|i| action.shortcut_pressed(i)))
        {
            self.execute_action(ctx, action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{
        app_key, app_key_release, workspace_click, workspace_frame, workspace_label,
    };
    use super::*;
    use lineto_doc::ShapeKind;
    use lineto_engine::{Command, CommandOutcome};

    #[test]
    fn inherited_and_object_locks_discard_style_drafts_and_block_edits() {
        for lock_source in ["对象", "图层", "容器"] {
            let ctx = egui::Context::default();
            let mut app = LineToIoApp::new();
            let add_shape = |app: &mut LineToIoApp, x| {
                assert!(matches!(
                    app.session.execute(Command::AddShape {
                        kind: ShapeKind::Rect,
                        bounds: lineto_geom::Rect::new(x, 250.0, x + 70.0, 330.0),
                        style: Default::default(),
                    }),
                    CommandOutcome::Applied { .. }
                ));
                app.session.selection().ids()[0]
            };
            let parent = add_shape(&mut app, 420.0);
            let id = add_shape(&mut app, 540.0);
            if lock_source == "容器" {
                assert!(matches!(
                    app.session.execute(Command::SetContainer {
                        child: id,
                        parent: Some(parent),
                    }),
                    CommandOutcome::Applied { .. }
                ));
            }
            let object_lock = lock_source == "对象";
            let set_lock = |app: &mut LineToIoApp, locked| {
                let command = if lock_source == "图层" {
                    let mut layer = app.session.doc().elements().layers()[0].clone();
                    layer.locked = locked;
                    Command::UpdateDocumentLayer(layer)
                } else {
                    Command::SetLocked {
                        ids: vec![if object_lock { id } else { parent }],
                        locked,
                    }
                };
                assert!(matches!(
                    app.session.execute(command),
                    CommandOutcome::Applied { .. }
                ));
                app.session.selection_mut().set(vec![id]);
            };
            let ready = |app: &mut LineToIoApp| {
                for _ in 0..3 {
                    workspace_frame(&ctx, app, vec![]).drop_without_applying_deltas();
                }
            };
            ready(&mut app);
            let coarse = workspace_label(&ctx, &mut app, "粗");
            workspace_click(&ctx, &mut app, coarse);
            assert_eq!(
                app.style_editor.preview().map(|(_, s)| s.stroke_width),
                Some(3.0)
            );

            set_lock(&mut app, true);
            ready(&mut app);
            assert!(app.session.doc().elements().is_locked(id), "{lock_source}");
            assert!(!app.canvas.controls.panel.is_positive(), "{lock_source}");
            assert!(app.style_editor.preview().is_none(), "{lock_source}");
            assert_eq!(Action::ToggleLock.enabled(&app.session, false), object_lock);
            let before = app.session.doc_version();
            workspace_click(&ctx, &mut app, coarse);
            assert_eq!(app.session.doc_version(), before);
            app.session.selection_mut().set(vec![id]);
            app.execute_action(&ctx, Action::ToggleLock);
            if !object_lock {
                assert_eq!(app.session.doc_version(), before);
                set_lock(&mut app, false);
            }
            ready(&mut app);
            assert!(!app.session.doc().elements().is_locked(id));
            assert!(app.style_editor.preview().is_none());
            let coarse = workspace_label(&ctx, &mut app, "粗");
            workspace_click(&ctx, &mut app, coarse);
            workspace_click(&ctx, &mut app, egui::pos2(900.0, 600.0));
            assert_eq!(
                app.session
                    .doc()
                    .elements()
                    .get(id)
                    .map(|e| e.style.stroke_width),
                Some(3.0)
            );
        }
    }

    #[test]
    fn property_panel_exposes_new_selection_and_drawing_actions() {
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.ensure_fonts(&ctx);
        let mut ids = Vec::new();
        for x in [430.0, 560.0] {
            app.session.execute(lineto_engine::Command::AddShape {
                kind: ShapeKind::Rect,
                bounds: lineto_geom::Rect::new(x, 250.0, x + 80.0, 330.0),
                style: lineto_doc::Style::default(),
            });
            ids.push(app.session.selection().ids()[0]);
        }
        let click = |app: &mut LineToIoApp, label| {
            for _ in 0..3 {
                workspace_frame(&ctx, app, vec![]).drop_without_applying_deltas();
            }
            let pos = workspace_label(&ctx, app, label);
            workspace_click(&ctx, app, pos);
        };
        let close = |app: &mut LineToIoApp| {
            for events in [
                app_key(egui::Modifiers::NONE, egui::Key::Escape),
                vec![app_key_release(egui::Modifiers::NONE, egui::Key::Escape)],
            ] {
                workspace_frame(&ctx, app, events).drop_without_applying_deltas();
            }
            assert!(!app.canvas.controls.blocks.is_positive());
        };
        click(&mut app, "选区操作");
        click(&mut app, "编辑顶点");
        assert_eq!(app.toolbar.active, Tool::Vertices);
        click(&mut app, "结束顶点编辑");
        assert_eq!(app.toolbar.active, Tool::Select);
        app.session.selection_mut().set(ids.clone());
        click(&mut app, "编组");
        assert!(app.session.doc().elements().can_ungroup(&ids));
        click(&mut app, "解组");
        assert!(!app.session.doc().elements().can_ungroup(&ids));
        click(&mut app, "保存为块");
        assert!(app.canvas.controls.blocks.is_positive());
        assert!(!app.dialogs.is_open());
        close(&mut app);
        click(&mut app, "块库");
        assert!(app.canvas.controls.blocks.is_positive());
        assert!(!app.dialogs.is_open());
        close(&mut app);
        click(&mut app, "区域填色");
        assert_eq!(app.toolbar.active, Tool::Fill);
    }
}

impl LineToIoApp {
    pub(super) fn rename_selection(&self, ctx: &egui::Context) {
        if self.toolbar.active == Tool::Select
            && let Some(element) = workspace_dialogs::rename_target(&self.session)
        {
            crate::style_editor::begin_title_rename(
                ctx,
                (self.session.document_generation(), element.id),
                element.display_name(),
            );
        }
    }
}
