//! 外观草稿绑定目标，空白点击时提交。文字卡片直接编辑文字草稿。
use crate::toolbar::Tool;
#[path = "property_context.rs"]
mod property_context;
use lineto_doc::{ElementId, FontFamily, Style, TextStyle};
use property_context::{PropertyContext, PropertyKind};
#[path = "style_controls.rs"]
mod controls;
use lineto_engine::{Command, Session};

/// 属性面板顶部的固定纵向偏移，与 `Area::fixed_pos` 保持一致。
const PANEL_TOP: f32 = 78.0;
/// 底部悬浮条（缩放胶囊、撤销/重做）占用的高度：48 点按钮区、距窗口底 12 点，
/// 再与面板之间留 12 点空隙。面板高度以此为界，避免盖住底部控件。
pub(crate) const BOTTOM_BAR_RESERVE: f32 = 72.0;
/// 滚动区的最小高度，窗口再小也保留这么多可滚动内容。
const MIN_SCROLL_HEIGHT: f32 = 80.0;
#[derive(Default)]
pub(crate) struct StyleEditor {
    target: Option<ElementId>,
    context: PropertyContext,
    draft: Style,
    original: Style,
    initialized: bool,
    pub open: bool,
    requested_font: Option<FontFamily>,
}

impl StyleEditor {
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
        self.open = matches!(
            context.kind(),
            Some(PropertyKind::Shape | PropertyKind::Arrow)
        );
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
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        fonts: &crate::fonts::FontChoices,
        mut editing: Option<(Option<ElementId>, &mut Style)>,
        font_warning: Option<&str>,
        selection_style: Option<&mut TextStyle>,
    ) {
        let mut requested = self.requested_font.take();
        // 同一目标尚未应用的属性移交给文字草稿，完成时原子提交，避免两份草稿互相覆盖。
        if let Some((target, style)) = &mut editing
            && *target == self.target
            && self.draft != self.original
        {
            **style = self.draft.clone();
            self.draft = self.original.clone();
        }
        let is_editing = editing.is_some();
        let rect_id = egui::Id::new("object_properties_rect");
        if !self.open && !is_editing {
            ctx.data_mut(|d| d.remove::<egui::Rect>(rect_id));
            return;
        }
        let target = editing.as_ref().map_or(self.target, |(id, _)| *id);
        let kind = if is_editing {
            PropertyKind::Text
        } else {
            self.context.kind().unwrap_or(PropertyKind::Shape)
        };
        let style = editing.map_or(&mut self.draft, |(_, style)| style);
        let frame_margin = crate::ui_style::frame().total_margin();
        let content_width = crate::ui_style::PANEL_WIDTH;
        let header_height = if is_editing { 84.0 } else { 46.0 };
        let content_height = (ctx.content_rect().bottom()
            - BOTTOM_BAR_RESERVE
            - PANEL_TOP
            - frame_margin.top
            - frame_margin.bottom)
            .max(MIN_SCROLL_HEIGHT + header_height)
            .min(match kind {
                PropertyKind::Shape => 270.0,
                PropertyKind::Arrow => 330.0,
                PropertyKind::Text => f32::INFINITY,
            });
        let scrollbar_width = crate::ui_style::scroll_bar_width(ctx);
        let viewport_width = (content_width - scrollbar_width).max(1.0);

        // 面板低于菜单浮层（菜单用 Foreground），否则展开主菜单时会被面板盖住半截。
        egui::Area::new(egui::Id::new(if is_editing {
            ("text_properties", target)
        } else {
            ("object_properties", None)
        }))
        .order(egui::Order::Middle)
        .fixed_pos(egui::pos2(12.0, PANEL_TOP))
        .movable(false)
        .show(ctx, |ui| {
            let (card, geometry) = crate::ui_style::Card::new()
                .width(content_width)
                .height(content_height)
                .show_geometry(ui, |ui, geometry| {
                    let content_rect = geometry.content;
                    let header_rect = egui::Rect::from_min_size(
                        content_rect.min,
                        egui::vec2(content_rect.width(), header_height),
                    );
                    let scroll_rect = egui::Rect::from_min_max(
                        egui::pos2(content_rect.min.x, header_rect.max.y + 4.0),
                        content_rect.max,
                    );
                    let header_actual = ui
                        .scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(header_rect)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                            |ui| {
                                ui.set_clip_rect(header_rect);
                                ui.strong(if is_editing {
                                    "文字设置"
                                } else {
                                    match self.context.kind() {
                                        Some(PropertyKind::Arrow) => "箭头",
                                        Some(PropertyKind::Text) => "文字",
                                        _ => "图形",
                                    }
                                });
                                ui.label(if is_editing {
                                    target.map_or_else(
                                        || "新建文字".into(),
                                        |id| {
                                            session
                                                .doc()
                                                .elements()
                                                .get(id)
                                                .map(|e| format!("编辑 {}", e.display_name()))
                                                .unwrap_or_else(|| format!("编辑对象 #{}", id.0))
                                        },
                                    )
                                } else {
                                    target
                                        .and_then(|id| session.doc().elements().get(id))
                                        .map(|e| e.display_name().to_owned())
                                        .unwrap_or_else(|| self.context.title())
                                });
                                if is_editing {
                                    let message = font_warning.unwrap_or("点空白处完成");
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(message).small())
                                            .truncate(),
                                    );
                                }
                                ui.min_rect()
                            },
                        )
                        .inner;

                    let scroll_output = ui
                        .scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(scroll_rect)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                            |ui| {
                                ui.set_clip_rect(scroll_rect);
                                // 纵向滚动区不能沿横向随内容扩张：横向只收缩到约束宽度，
                                // 滚动条占用独立宽度，内容宽度已按视口扣除；避免撑大面板。
                                egui::ScrollArea::vertical()
                                    .id_salt("object_properties_scroll")
                                    .max_width(scroll_rect.width())
                                    .max_height(scroll_rect.height())
                                    .min_scrolled_width(0.0)
                                    .min_scrolled_height(0.0)
                                    .auto_shrink([true, false])
                                    .animated(false)
                                    .show(ui, |ui| {
                                        ui.set_width(viewport_width);
                                        controls::show(
                                            ui,
                                            style,
                                            kind,
                                            fonts,
                                            &mut requested,
                                            selection_style,
                                        );
                                    })
                            },
                        )
                        .inner;
                    let viewport_actual = scroll_output.inner_rect;
                    let bar_visible = scroll_output.content_size.y > viewport_actual.height() + 0.5;
                    let scrollbar_allocated = egui::Rect::from_min_max(
                        egui::pos2(viewport_actual.max.x, scroll_rect.min.y),
                        scroll_rect.max,
                    );
                    let scrollbar_actual = if bar_visible {
                        scrollbar_allocated
                    } else {
                        egui::Rect::from_min_max(
                            egui::pos2(scroll_rect.max.x, scroll_rect.min.y),
                            scroll_rect.max,
                        )
                    };

                    (
                        header_rect,
                        header_actual,
                        scroll_rect,
                        viewport_actual,
                        scrollbar_allocated,
                        scrollbar_actual,
                    )
                });
            let panel_rect = card.response.rect;
            let (
                header_allocated,
                header_actual,
                scroll_rect,
                viewport_actual,
                scrollbar_allocated,
                scrollbar_actual,
            ) = card.inner;
            let ctx = ui.ctx();
            crate::ui_diagnostics::record(
                ctx,
                crate::ui_diagnostics::LayoutNode::new(
                    "property_panel",
                    crate::ui_diagnostics::NodeKind::LayoutControl,
                    panel_rect,
                )
                .allocated(geometry.outer)
                .content(geometry.content)
                .actual(panel_rect)
                .clip(geometry.outer),
            );
            crate::ui_diagnostics::record(
                ctx,
                crate::ui_diagnostics::LayoutNode::new(
                    "property_header",
                    crate::ui_diagnostics::NodeKind::LayoutControl,
                    header_actual,
                )
                .parent("property_panel")
                .allocated(header_allocated)
                .content(header_allocated)
                .actual(header_actual)
                .clip(header_allocated),
            );
            crate::ui_diagnostics::record(
                ctx,
                crate::ui_diagnostics::LayoutNode::new(
                    "property_scroll",
                    crate::ui_diagnostics::NodeKind::ScrollViewport,
                    scroll_rect,
                )
                .parent("property_panel")
                .allocated(scroll_rect)
                .content(scroll_rect)
                .actual(viewport_actual)
                .clip(viewport_actual),
            );
            crate::ui_diagnostics::record(
                ctx,
                crate::ui_diagnostics::LayoutNode::new(
                    "property_scrollbar",
                    crate::ui_diagnostics::NodeKind::Scrollbar,
                    scrollbar_actual,
                )
                .parent("property_panel")
                .allocated(scrollbar_allocated)
                .content(scrollbar_allocated)
                .actual(scrollbar_actual)
                .clip(scrollbar_allocated),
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
