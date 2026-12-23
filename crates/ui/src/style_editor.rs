//! 外观草稿绑定目标，空白点击时提交。文字卡片直接编辑文字草稿。
use crate::toolbar::Tool;
#[path = "property_context.rs"]
mod property_context;
use lineto_doc::{ElementId, FontFamily, Style, TextStyle};
use property_context::{PropertyContext, PropertyKind};
#[path = "brush_controls.rs"]
mod brush_controls;
#[path = "brush_panel.rs"]
mod brush_panel;
#[path = "style_controls.rs"]
mod controls;
use lineto_engine::{Command, Session};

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
    brush_panel: brush_panel::BrushPanel,
    eraser_panel: brush_panel::BrushPanel,
    pub(crate) tool_panel_captures_pointer: bool,
}

pub(crate) fn font_popup_id() -> egui::Id {
    egui::Id::new("property_font_popup")
}

#[cfg(test)]
pub(crate) use brush_controls::popup_id as brush_popup_id;
pub(crate) use brush_controls::popup_open as brush_popup_open;

impl StyleEditor {
    pub fn reset_document(&mut self) {
        *self = Self {
            brush_panel: std::mem::take(&mut self.brush_panel),
            eraser_panel: std::mem::take(&mut self.eraser_panel),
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
        self.open = self.target.is_some()
            || matches!(
                context.kind(),
                Some(
                    PropertyKind::Shape
                        | PropertyKind::Arrow
                        | PropertyKind::Stroke
                        | PropertyKind::Eraser
                        | PropertyKind::Text
                )
            );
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
        bounds: egui::Rect,
        brush_space: egui::Rect,
        brush_position: lineto_io::settings::BrushPanelPosition,
        session: &mut Session,
        fonts: &crate::fonts::FontChoices,
        shortcuts: &lineto_io::settings::ShortcutPresets,
        mut editing: Option<(Option<ElementId>, &mut Style)>,
        loader: Option<&crate::fonts::FontLoader>,
        selection_style: Option<&mut TextStyle>,
        eraser_radius: &mut f32,
    ) {
        self.tool_panel_captures_pointer = false;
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
        let rect_id = egui::Id::new("object_properties_rect");
        if !self.open && !is_editing {
            self.brush_panel.cancel_drag();
            self.eraser_panel.cancel_drag();
            if self.panel_context.take().is_some() {
                egui::Popup::close_id(ctx, font_popup_id());
                brush_controls::close_popups(ctx);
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
            self.brush_panel.cancel_drag();
            self.eraser_panel.cancel_drag();
            egui::Popup::close_id(ctx, font_popup_id());
            brush_controls::close_popups(ctx);
            self.panel_context = Some(panel_context);
            self.panel_revision = self.panel_revision.wrapping_add(1);
        }
        // 切换对象或重新进入编辑时，上一张卡片的滚动位置和展开状态不再复用。
        let controls_id = (session.document_generation(), self.panel_revision);
        let style = editing.map_or(&mut self.draft, |(_, style)| style);
        let eraser = kind == PropertyKind::Eraser;
        if eraser || (kind == PropertyKind::Stroke && target.is_none()) {
            let panel = if eraser {
                &mut self.eraser_panel
            } else {
                &mut self.brush_panel
            };
            let (rect, captures_pointer) = panel.show(
                ctx,
                brush_space,
                brush_position,
                eraser,
                |ui, bottom, placement| {
                    if eraser {
                        brush_controls::eraser(ui, eraser_radius, bottom);
                    } else if bottom {
                        brush_controls::bottom_pen(ui, style, shortcuts, placement);
                    } else {
                        brush_controls::pen(ui, style, shortcuts, true, Some(placement));
                    }
                },
            );
            self.tool_panel_captures_pointer = captures_pointer;
            ctx.data_mut(|d| {
                if let Some(rect) = rect {
                    d.insert_temp(rect_id, rect);
                } else {
                    d.remove::<egui::Rect>(rect_id);
                }
            });
            return;
        }
        let title = if is_editing {
            "文字".to_owned()
        } else {
            target
                .and_then(|id| session.doc().elements().get(id))
                .map_or_else(
                    || self.context.title(),
                    |element| element.display_name().to_owned(),
                )
        };
        let rounded = match self.context {
            PropertyContext::NewShape(shape) => shape == lineto_doc::ShapeKind::RoundedRect,
            PropertyContext::Object(id, _) => session.doc().elements().get(id).is_some_and(|e| {
                matches!(
                    e.kind,
                    lineto_doc::ElementKind::Shape {
                        kind: lineto_doc::ShapeKind::RoundedRect,
                        ..
                    }
                )
            }),
            _ => false,
        };
        let position = bounds.min;
        let frame_margin = crate::ui_style::frame().total_margin();
        let content_width = (bounds.width() - frame_margin.left - frame_margin.right).max(0.0);
        let max_content_height =
            (bounds.height() - frame_margin.top - frame_margin.bottom).max(0.0);
        let scrollbar_width = crate::ui_style::scroll_bar_width(ctx);
        let viewport_width = (content_width - scrollbar_width).max(1.0);

        // 面板低于菜单浮层（菜单用 Foreground），否则展开主菜单时会被面板盖住半截。
        egui::Area::new(egui::Id::new("object_properties"))
            .order(egui::Order::Middle)
            .fixed_pos(position)
            .constrain(false)
            .movable(false)
            .show(ctx, |ui| {
                let card = crate::ui_style::Card::new()
                    .width(content_width)
                    .max_height(max_content_height);
                let geometry = card.geometry(ui);
                let card = card.show(ui, |ui| {
                    // 先由真实字形测出标题的高度，再把剩余空间留给属性。
                    // 长名称只占一行，悬停可查看全名。
                    let header =
                        ui.scope_builder(egui::UiBuilder::new().id_salt("property_header"), |ui| {
                            let theme = lineto_theme::Theme::light();
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(title)
                                        .size(theme.typography.ui_large)
                                        .strong(),
                                )
                                .truncate(),
                            );
                            ui.add_space(4.0);
                            ui.min_rect()
                        });
                    let header_actual = header.inner;
                    let header_rect = egui::Rect::from_min_max(
                        geometry.content.min,
                        egui::pos2(geometry.content.right(), ui.next_widget_position().y),
                    );
                    let scroll_rect = ui.available_rect_before_wrap();
                    let scroll = egui::ScrollArea::vertical()
                        .id_salt(("object_properties_scroll", controls_id))
                        .max_width(scroll_rect.width())
                        .max_height(scroll_rect.height().max(0.0))
                        .min_scrolled_width(0.0)
                        .min_scrolled_height(0.0)
                        .auto_shrink([true, true])
                        .animated(false)
                        .show(ui, |ui| {
                            // 预留滚动条宽度，滚动条出现或隐藏时控件无需换行或跳动。
                            ui.set_width(viewport_width);
                            ui.push_id(controls_id, |ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                                match kind {
                                    PropertyKind::Shape => controls::shape(ui, style, shortcuts),
                                    PropertyKind::Arrow => controls::arrow(ui, style, shortcuts),
                                    PropertyKind::Text => controls::text(
                                        ui,
                                        style,
                                        fonts,
                                        shortcuts,
                                        loader,
                                        &mut requested,
                                        selection_style,
                                    ),
                                    PropertyKind::Stroke => {
                                        brush_controls::pen(ui, style, shortcuts, false, None)
                                    }
                                    PropertyKind::Eraser => unreachable!("橡皮擦使用独立卡片"),
                                }
                                if rounded && !is_editing {
                                    controls::corner_radius(ui, style);
                                }
                                if !is_editing
                                    && let Some(id) = target
                                    && let Some(index) = session.doc().elements().position(id)
                                    && let Some(to) = controls::layers(
                                        ui,
                                        index,
                                        session.doc().elements().len() - 1,
                                    )
                                {
                                    session.execute(Command::MoveLayer { id, to });
                                    ui.ctx().request_repaint();
                                }
                            });
                        });
                    // egui 返回的是缩短前的视口；实际高度不会超过内容本身。
                    let viewport_actual = scroll.inner_rect.with_max_y(
                        scroll.inner_rect.top()
                            + scroll.inner_rect.height().min(scroll.content_size.y),
                    );
                    let scrollbar_rect = egui::Rect::from_min_max(
                        viewport_actual.right_top(),
                        egui::pos2(
                            (viewport_actual.right() + scrollbar_width).min(scroll_rect.right()),
                            viewport_actual.bottom(),
                        ),
                    );
                    let scrollbar_actual = if scroll.content_size.y > viewport_actual.height() + 0.5
                    {
                        scrollbar_rect
                    } else {
                        scrollbar_rect.with_max_x(scrollbar_rect.left())
                    };
                    (
                        header_rect,
                        header_actual,
                        scroll_rect,
                        viewport_actual,
                        scrollbar_rect,
                        scrollbar_actual,
                    )
                });
                let panel_rect = card.response.rect;
                let (
                    header_rect,
                    header_actual,
                    scroll_rect,
                    viewport_actual,
                    scrollbar_rect,
                    scrollbar_actual,
                ) = card.inner;
                let ctx = ui.ctx();
                use crate::ui_diagnostics::{LayoutNode, NodeKind, record};
                record(
                    ctx,
                    LayoutNode::new("property_panel", NodeKind::LayoutControl, panel_rect)
                        .allocated(geometry.outer)
                        .content(panel_rect.intersect(geometry.content))
                        .clip(panel_rect),
                );
                record(
                    ctx,
                    LayoutNode::new("property_header", NodeKind::LayoutControl, header_actual)
                        .parent("property_panel")
                        .allocated(header_rect)
                        .content(header_rect)
                        .clip(header_rect.intersect(geometry.content)),
                );
                record(
                    ctx,
                    LayoutNode::new("property_scroll", NodeKind::ScrollViewport, viewport_actual)
                        .parent("property_panel")
                        .allocated(scroll_rect)
                        .content(viewport_actual)
                        .clip(viewport_actual),
                );
                record(
                    ctx,
                    LayoutNode::new("property_scrollbar", NodeKind::Scrollbar, scrollbar_actual)
                        .parent("property_panel")
                        .allocated(scrollbar_rect)
                        .content(scrollbar_rect)
                        .clip(scrollbar_rect),
                );
                ctx.data_mut(|d| d.insert_temp(rect_id, panel_rect));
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
