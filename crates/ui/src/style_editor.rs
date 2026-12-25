//! 外观草稿绑定目标，空白点击时提交。文字卡片直接编辑文字草稿。
use crate::toolbar::Tool;
#[path = "property_context.rs"]
mod property_context;
use lineto_doc::{ElementId, FontFamily, Style, TextStyle};
use property_context::{PropertyContext, PropertyKind};
#[path = "brush_controls.rs"]
mod brush_controls;
#[path = "style_controls.rs"]
mod controls;
#[path = "property_panel.rs"]
mod property_panel;
#[path = "webpage_properties.rs"]
pub(crate) mod webpage_properties;
use lineto_engine::{Command, Session};
use lineto_io::settings::BrushPanelPosition;
use property_panel::{PanelKind, PropertyPanel};

pub(crate) use property_panel::begin_title_rename;
#[cfg(test)]
pub(crate) use property_panel::rename_edit_id;

#[derive(Default)]
pub(crate) struct StyleEditor {
    target: Option<ElementId>,
    context: PropertyContext,
    draft: Style,
    original: Style,
    initialized: bool,
    pub open: bool,
    requested_font: Option<FontFamily>,
    panel_context: Option<(PropertyKind, PropertyContext, Option<ElementId>, bool)>,
    panel_revision: u64,
    brush_panel: PropertyPanel,
    eraser_panel: PropertyPanel,
    standard_panel: PropertyPanel,
    pub(crate) panel_captures_pointer: bool,
    pub(crate) panel_dock: Option<BrushPanelPosition>,
}

pub(crate) fn font_popup_id() -> egui::Id {
    egui::Id::new("property_font_popup")
}

fn layer_order(session: &Session, id: ElementId) -> Option<(ElementId, usize, usize)> {
    let store = session.doc().elements();
    store.get(id)?;
    let layer = store.element_layer(id);
    let ids: Vec<_> = store
        .iter()
        .filter(|element| store.element_layer(element.id) == layer)
        .map(|element| element.id)
        .collect();
    ids.iter()
        .position(|&element| element == id)
        .map(|index| (id, index, ids.len() - 1))
}

#[cfg(test)]
pub(crate) use brush_controls::popup_id as brush_popup_id;
pub(crate) use brush_controls::popup_open as brush_popup_open;

pub(crate) fn close_property_popups(ctx: &egui::Context) {
    egui::Popup::close_id(ctx, font_popup_id());
    egui::Popup::close_id(ctx, crate::app::property_actions_popup_id());
    brush_controls::close_popups(ctx);
    for name in ["描边", "填充", "文字色"] {
        egui::Popup::close_id(ctx, crate::color_picker::brush_swatch_id(name));
    }
}

pub(crate) fn property_color_popup_open(ctx: &egui::Context) -> bool {
    ["描边", "填充", "文字色"]
        .into_iter()
        .any(|name| egui::Popup::is_id_open(ctx, crate::color_picker::brush_swatch_id(name)))
}

impl StyleEditor {
    fn cancel_panel_drags(&mut self) {
        self.brush_panel.cancel_drag();
        self.eraser_panel.cancel_drag();
        self.standard_panel.cancel_drag();
    }

    pub fn reset_document(&mut self) {
        self.cancel_panel_drags();
        *self = Self {
            brush_panel: std::mem::take(&mut self.brush_panel),
            eraser_panel: std::mem::take(&mut self.eraser_panel),
            standard_panel: std::mem::take(&mut self.standard_panel),
            ..Self::default()
        };
    }

    #[cfg(test)]
    pub fn sync(&mut self, session: &Session, new_style: Style) {
        self.sync_context(session, &new_style, Tool::Select);
    }
    pub fn sync_context(&mut self, session: &Session, new_style: &Style, tool: Tool) {
        let context = PropertyContext::resolve(tool, session);
        // 上下文切换绝不提交旧草稿，且不能被旧草稿阻止显示新工具。
        if !self.initialized || context != self.context {
            self.context = context;
            self.target = context.target();
            self.draft = self
                .target
                .and_then(|id| session.doc().elements().get(id))
                .map_or(new_style, |e| &e.style)
                .clone();
            self.original = self.draft.clone();
            self.initialized = true;
        } else if self.draft == self.original {
            self.draft = self
                .target
                .and_then(|id| session.doc().elements().get(id))
                .map_or(new_style, |e| &e.style)
                .clone();
            self.original = self.draft.clone();
        }
        self.open = context.kind().is_some();
    }
    pub fn refresh_tool_preset(&mut self) {
        if self.open && self.target.is_none() {
            self.initialized = false;
        }
    }

    pub fn tool_draft(&self) -> Option<&Style> {
        (self.open && self.target.is_none() && self.draft != self.original).then_some(&self.draft)
    }
    pub fn preview(&self) -> Option<(ElementId, Style)> {
        (self.open && self.draft != self.original)
            .then_some(self.target)
            .flatten()
            .map(|id| (id, self.draft.clone()))
    }

    pub fn apply(&mut self, session: &mut Session, new_style: &mut Style) {
        if self.draft == self.original {
            return;
        }
        if let Some(id) = self.target {
            session.execute(Command::SetStyle {
                id,
                style: self.draft.clone(),
            });
        } else {
            *new_style = self.draft.clone();
        }
        self.original = self.draft.clone();
    }

    pub fn take_font_request(&mut self) -> Option<FontFamily> {
        self.requested_font.take()
    }
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        side_width: f32,
        panel_space: egui::Rect,
        panel_position: lineto_io::settings::BrushPanelPosition,
        session: &mut Session,
        fonts: &crate::fonts::FontChoices,
        shortcuts: &lineto_io::settings::ShortcutPresets,
        mut editing: Option<(Option<ElementId>, &mut Style)>,
        loader: Option<&crate::fonts::FontLoader>,
        selection_style: Option<&mut TextStyle>,
        eraser_radius: &mut f32,
        rename: bool,
        actions: impl Fn(&mut egui::Ui, &Session, Option<crate::ui_style::BrushPopup>),
    ) {
        self.panel_captures_pointer = false;
        self.panel_dock = None;
        let mut requested = self.requested_font.take();
        // 同一目标尚未应用的属性移交给文字草稿，完成时原子提交，避免两份草稿互相覆盖。
        if let Some((target, style)) = &mut editing
            && *target == self.target
            && self.draft != self.original
        {
            let mut pending = self.draft.clone();
            if pending.font_size == self.original.font_size {
                pending.font_size = style.font_size;
            }
            **style = pending;
            self.draft = self.original.clone();
        }
        let is_editing = editing.is_some();
        let rename = rename.then(|| (session.document_generation(), session.selection().ids()[0]));
        property_panel::cancel_other_title_rename(ctx, rename);
        let rect_id = egui::Id::new("object_properties_rect");
        if !self.open && !is_editing {
            self.cancel_panel_drags();
            if self.panel_context.take().is_some() {
                close_property_popups(ctx);
            }
            ctx.data_mut(|d| d.remove::<egui::Rect>(rect_id));
            return;
        }
        let target = editing.as_ref().map_or(self.target, |(id, _)| *id);
        let kind = if is_editing {
            PropertyKind::Text
        } else {
            self.context.kind().unwrap_or(PropertyKind::Shape)
        };
        let panel_context = (kind, self.context, target, is_editing);
        if self.panel_context != Some(panel_context) {
            self.cancel_panel_drags();
            close_property_popups(ctx);
            self.panel_context = Some(panel_context);
            self.panel_revision = self.panel_revision.wrapping_add(1);
        }
        // 切换对象或重新进入编辑时，上一张卡片的滚动位置和展开状态不再复用。
        let controls_id = (session.document_generation(), self.panel_revision);
        let style = editing.map_or(&mut self.draft, |(_, style)| style);
        let title = if is_editing {
            "文字".to_owned()
        } else {
            target
                .or_else(|| rename.map(|(_, id)| id))
                .and_then(|id| session.doc().elements().get(id))
                .map_or_else(
                    || self.context.title(),
                    |element| element.display_name().to_owned(),
                )
        };
        let rounded = match self.context {
            PropertyContext::NewShape(kind) => kind.supports_corner_radius(),
            PropertyContext::Object(id, _) => session.doc().elements().get(id).is_some_and(|e| {
                matches!(e.kind, lineto_doc::ElementKind::Shape {kind, ..} if kind.supports_corner_radius())
            }),
            _ => false,
        };
        let selected_layer = (!is_editing)
            .then_some(target)
            .flatten()
            .and_then(|id| layer_order(session, id));
        let (panel, panel_kind) = match (kind, target) {
            (PropertyKind::Eraser, _) => (&mut self.eraser_panel, PanelKind::Eraser),
            (PropertyKind::Stroke, None) => (&mut self.brush_panel, PanelKind::Brush),
            _ => {
                let mut bottom_width = match kind {
                    PropertyKind::Shape => 584.0,
                    PropertyKind::Fill => 196.0,
                    PropertyKind::Arrow => 634.0,
                    PropertyKind::Text => 694.0,
                    PropertyKind::Stroke => brush_controls::BOTTOM_PEN_WIDTH,
                    PropertyKind::Actions => 180.0,
                    PropertyKind::Eraser => unreachable!(),
                };
                if rounded {
                    bottom_width += 190.0;
                }
                if selected_layer.is_some() {
                    bottom_width += 380.0;
                }
                (
                    &mut self.standard_panel,
                    PanelKind::Standard {
                        side_width,
                        bottom_width,
                    },
                )
            }
        };
        let mut selection_style = selection_style;
        let mut layer_change = None;
        let (rect, captured) = panel.show(
            ctx,
            panel_space,
            panel_position,
            panel_kind,
            &title,
            rename,
            controls_id,
            |ui, bottom, placement| match panel_kind {
                PanelKind::Eraser => brush_controls::eraser(ui, eraser_radius, bottom),
                PanelKind::Brush if bottom => {
                    brush_controls::bottom_pen(ui, style, shortcuts, placement, true)
                }
                PanelKind::Brush => {
                    brush_controls::pen(ui, style, shortcuts, true, Some(placement))
                }
                PanelKind::Webpage => unreachable!(),
                PanelKind::Standard { .. } => {
                    let mut contents = |ui: &mut egui::Ui| {
                        if !is_editing && (target.is_some() || kind == PropertyKind::Actions) {
                            let popup = target.is_some().then_some(placement);
                            controls::property_group(ui, 180.0, |ui| actions(ui, session, popup));
                        }
                        match kind {
                            PropertyKind::Shape => controls::shape(ui, style, shortcuts, placement),
                            PropertyKind::Fill => controls::color_row_with_placement(
                                ui,
                                "填充",
                                &mut style.fill,
                                true,
                                &shortcuts.colors,
                                Some(placement),
                            ),
                            PropertyKind::Arrow => controls::arrow(ui, style, shortcuts, placement),
                            PropertyKind::Text => controls::text(
                                ui,
                                style,
                                fonts,
                                shortcuts,
                                loader,
                                &mut requested,
                                selection_style.as_deref_mut(),
                                Some(placement),
                            ),
                            PropertyKind::Stroke if bottom => {
                                brush_controls::bottom_pen(ui, style, shortcuts, placement, false)
                            }
                            PropertyKind::Stroke => {
                                brush_controls::pen(ui, style, shortcuts, false, Some(placement))
                            }
                            PropertyKind::Actions => {}
                            PropertyKind::Eraser => unreachable!(),
                        }
                        if rounded && !is_editing {
                            controls::property_group(ui, 180.0, |ui| {
                                controls::corner_radius(ui, style)
                            });
                        }
                        if let Some((id, index, top)) = selected_layer
                            && let Some(to) = controls::property_group(ui, 180.0, |ui| {
                                controls::layers(ui, index, top)
                            })
                        {
                            layer_change = Some((id, to));
                        }
                    };
                    ui.push_id(controls_id, &mut contents);
                }
            },
        );
        if let Some((id, name)) = property_panel::take_title_rename(ctx) {
            session.execute(Command::RenameObject { id, name });
            ctx.request_repaint();
        }
        if let Some((id, to)) = layer_change {
            session.execute(Command::MoveLayer { id, to });
            ctx.request_repaint();
        }
        self.panel_captures_pointer = captured;
        self.panel_dock = rect.and_then(|_| panel.docked_position());
        ctx.data_mut(|d| {
            if let Some(rect) = rect {
                d.insert_temp(rect_id, rect);
            } else {
                d.remove::<egui::Rect>(rect_id);
            }
        });
        self.requested_font = requested;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::ShapeKind;
    use lineto_geom::Rect;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn layer_buttons_reorder_within_interleaved_document_layers() {
        use lineto_engine::CommandOutcome;
        for (slot, expected) in [
            (0, vec![4, 0, 2, 6, 8]),
            (1, vec![0, 4, 2, 6, 8]),
            (2, vec![0, 2, 6, 4, 8]),
            (3, vec![0, 2, 6, 8, 4]),
        ] {
            let mut session = Session::new();
            let mut ids = Vec::new();
            for x in 0..9 {
                session.execute(Command::AddShape {
                    kind: ShapeKind::Rect,
                    bounds: Rect::new(x as f64 * 100.0, 0.0, x as f64 * 100.0 + 40.0, 40.0),
                    style: Style::default(),
                });
                ids.push(session.selection().ids()[0]);
            }
            session.execute(Command::CreateDocumentLayer {
                name: "另一层".into(),
            });
            let other = session.doc().elements().layers()[1].id;
            session.execute(Command::MoveToDocumentLayer {
                ids: vec![ids[1], ids[3], ids[5], ids[7]],
                layer: other,
            });
            session.mark_saved();
            assert_eq!(layer_order(&session, ids[4]), Some((ids[4], 2, 4)));
            let ctx = egui::Context::default();
            let mut clicked = None;
            let mut run = |events| {
                ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(240.0, 120.0),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        ui.set_width(220.0);
                        let (_, index, top) = layer_order(&session, ids[4]).unwrap();
                        if let Some(to) = controls::layers(ui, index, top) {
                            clicked = Some(to);
                        }
                    },
                )
            };
            run(vec![]).drop_without_applying_deltas();
            let output = run(vec![]);
            let buttons: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect)
                        if (rect.rect.height() - crate::ui_style::CONTROL_HEIGHT).abs() < 0.1 =>
                    {
                        Some(rect.rect.center())
                    }
                    _ => None,
                })
                .collect();
            assert_eq!(buttons.len(), 4);
            let pos = buttons[slot];
            output.drop_without_applying_deltas();
            for pressed in [true, false] {
                run(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ])
                .drop_without_applying_deltas();
            }
            let to = clicked.unwrap();
            assert!(matches!(
                session.execute(Command::MoveLayer { id: ids[4], to }),
                CommandOutcome::Applied { .. }
            ));
            let in_layer = |s: &Session, layer| {
                s.doc()
                    .elements()
                    .iter()
                    .filter(|e| s.doc().elements().element_layer(e.id) == layer)
                    .map(|e| e.id)
                    .collect::<Vec<_>>()
            };
            let expected: Vec<_> = expected.iter().map(|&i| ids[i]).collect();
            assert_eq!(in_layer(&session, lineto_doc::LayerId::DEFAULT), expected);
            assert_eq!(
                in_layer(&session, other),
                vec![ids[1], ids[3], ids[5], ids[7]]
            );
            assert_eq!(
                session.doc().elements().element_layer(ids[4]),
                lineto_doc::LayerId::DEFAULT
            );
            assert!(session.has_unsaved_changes());
            session.undo();
            assert_eq!(
                in_layer(&session, lineto_doc::LayerId::DEFAULT),
                vec![ids[0], ids[2], ids[4], ids[6], ids[8]]
            );
            assert!(!session.has_unsaved_changes());
            session.redo();
            assert_eq!(in_layer(&session, lineto_doc::LayerId::DEFAULT), expected);
        }
        let mut session = Session::new();
        assert!(layer_order(&session, ElementId(999)).is_none());
        session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(0.0, 0.0, 40.0, 40.0),
            style: Style::default(),
        });
        let id = session.selection().ids()[0];
        assert_eq!(layer_order(&session, id), Some((id, 0, 0)));
    }
    #[test]
    fn context_change_discards_draft_and_apply_only_changes_current_target() {
        let mut s = Session::new();
        s.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
            style: Style::default(),
        });
        let id = s.selection().ids()[0];
        let mut new_style = Style::default();
        let mut editor = StyleEditor::default();
        editor.sync(&s, new_style.clone());
        editor.draft.fill = [200, 20, 30, 255];
        editor.sync_context(&s, &new_style, Tool::Connect);
        assert_eq!(editor.target, None);
        assert_eq!(editor.draft, Style::default());
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style.clone()),
            Some(Style::default())
        );
        editor.draft.stroke = [0, 80, 200, 255];
        editor.apply(&mut s, &mut new_style);
        assert_eq!(new_style.stroke, [0, 80, 200, 255]);
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style.clone()),
            Some(Style::default())
        );
        editor.sync(&s, new_style.clone());
        editor.draft.fill = [200, 20, 30, 255];
        editor.apply(&mut s, &mut new_style);
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style.fill),
            Some([200, 20, 30, 255])
        );
        s.undo();
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style.clone()),
            Some(Style::default())
        );
        s.selection_mut().clear();
        editor.sync(&s, new_style.clone());
        assert!(!editor.open);
        assert!(s.history().can_redo());
    }
}
