//! 样式草稿绑定目标；显式应用后才写一次历史。
use crate::canvas::text_editor::TextAction;
use crate::toolbar::Tool;
#[path = "property_context.rs"]
mod property_context;
use lineto_doc::{ElementId, FontFamily, FontWeight, Style, TextStyle};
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
/// `ui_style::frame()` 的上下内边距（16×2）加描边宽度（1×2）。
/// 底部固定区（分隔线、说明、按钮行、可选的快捷键提示）高度的上一帧实测值。
///
/// 编辑态多一行快捷键提示，两种状态分别记实测值，首帧用偏大的估计兜底。
fn footer_height_id(editing: bool) -> egui::Id {
    egui::Id::new(if editing {
        "object_properties_footer_height_editing"
    } else {
        "object_properties_footer_height"
    })
}
/// 标题区高度的上一帧实测值：标题换行或字体提示变长时由实测值撑开。
fn header_height_id() -> egui::Id {
    egui::Id::new("object_properties_header_height")
}
fn applied_at_id() -> egui::Id {
    egui::Id::new("object_properties_applied_at")
}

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
        self.open = context != PropertyContext::None;
    }
    pub fn draft_font(&self) -> Option<(&FontFamily, FontWeight)> {
        self.context
            .kind()
            .filter(|kind| *kind != PropertyKind::Arrow)
            .map(|_| (&self.draft.font_family, self.draft.font_weight))
    }
    pub fn preview(&self) -> Option<(ElementId, Style)> {
        (self.open && self.draft != self.original)
            .then_some(self.target)
            .flatten()
            .map(|id| (id, self.draft.clone()))
    }

    fn apply(&mut self, session: &mut Session, new_style: &mut Style) {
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
        session: &mut Session,
        new_style: &mut Style,
        fonts: &crate::fonts::FontChoices,
        mut editing: Option<(Option<ElementId>, &mut Style)>,
        font_warning: Option<&str>,
        selection_style: Option<&mut TextStyle>,
    ) -> TextAction {
        let mut requested = self.requested_font.take();
        // 同一目标尚未应用的属性移交给文字草稿，完成时原子提交，避免两份草稿互相覆盖。
        if let Some((target, style)) = &mut editing
            && *target == self.target
            && self.draft != self.original
        {
            **style = self.draft.clone();
            self.draft = self.original.clone();
        }
        if editing.is_some() {
            self.open = true;
        }
        if !self.open {
            self.draft = self.original.clone();
            return TextAction::None;
        }
        let is_editing = editing.is_some();
        let target = editing.as_ref().map_or(self.target, |(id, _)| *id);
        let mut apply = false;
        let mut cancel = false;
        let now = ctx.input(|i| i.time);
        let applied_at = ctx
            .data(|d| d.get_temp::<f64>(applied_at_id()))
            .filter(|at| now - *at < 1.5);
        let style = editing.map_or(&mut self.draft, |(_, style)| style);
        // 面板外框、标题、滚动视口和页脚使用同一份几何。
        // 标题与页脚固定，中间内容区独立滚动，滚动条占用独立宽度。
        let frame_margin = crate::ui_style::frame().total_margin();
        let content_width = crate::ui_style::PANEL_WIDTH;
        let content_height = (ctx.content_rect().bottom()
            - BOTTOM_BAR_RESERVE
            - PANEL_TOP
            - frame_margin.top
            - frame_margin.bottom)
            .max(MIN_SCROLL_HEIGHT + 132.0);
        let footer_height = ctx
            .data(|d| d.get_temp::<f32>(footer_height_id(is_editing)))
            .unwrap_or(if is_editing { 132.0 } else { 104.0 });
        let header_height = ctx
            .data(|d| d.get_temp::<f32>(header_height_id()))
            .unwrap_or(56.0);
        let scrollbar_width = crate::ui_style::scroll_bar_width(ctx);
        let viewport_width = (content_width - scrollbar_width).max(1.0);

        // 面板低于菜单浮层（菜单用 Foreground），否则展开主菜单时会被面板盖住半截。
        egui::Area::new(egui::Id::new("object_properties"))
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
                        let footer_rect = egui::Rect::from_min_max(
                            egui::pos2(content_rect.min.x, content_rect.max.y - footer_height),
                            content_rect.max,
                        );
                        let scroll_rect = egui::Rect::from_min_max(
                            // 标题、视口和页脚严格分区；滚动区不得侵入页脚。
                            egui::pos2(content_rect.min.x, header_rect.max.y + 4.0),
                            egui::pos2(content_rect.max.x, footer_rect.min.y - 4.0),
                        );
                        let header_actual = ui
                            .scope_builder(
                                egui::UiBuilder::new()
                                    .max_rect(header_rect)
                                    .layout(egui::Layout::top_down(egui::Align::Min)),
                                |ui| {
                                    ui.set_clip_rect(header_rect);
                                    ui.strong(if is_editing {
                                        "编辑文字"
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
                                                    .unwrap_or_else(|| {
                                                        format!("编辑对象 #{}", id.0)
                                                    })
                                            },
                                        )
                                    } else {
                                        target
                                            .and_then(|id| session.doc().elements().get(id))
                                            .map(|e| e.display_name().to_owned())
                                            .unwrap_or_else(|| self.context.title())
                                    });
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
                                                if is_editing {
                                                    PropertyKind::Text
                                                } else {
                                                    self.context
                                                        .kind()
                                                        .unwrap_or(PropertyKind::Shape)
                                                },
                                                fonts,
                                                &mut requested,
                                                selection_style,
                                            );
                                        })
                                },
                            )
                            .inner;
                        let viewport_actual = scroll_output.inner_rect;
                        let bar_visible =
                            scroll_output.content_size.y > viewport_actual.height() + 0.5;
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

                        let footer_actual = ui
                            .scope_builder(
                                egui::UiBuilder::new()
                                    .max_rect(footer_rect)
                                    .layout(egui::Layout::top_down(egui::Align::Min)),
                                |footer_ui| {
                                    footer_ui.set_clip_rect(footer_rect);
                                    footer_ui.separator();
                                    let status = match font_warning {
                                        Some(warning) => egui::RichText::new(warning)
                                            .size(lineto_theme::Theme::light().typography.ui_small)
                                            .color(footer_ui.visuals().warn_fg_color),
                                        None if applied_at.is_some() => {
                                            egui::RichText::new("已应用")
                                                .size(
                                                    lineto_theme::Theme::light()
                                                        .typography
                                                        .ui_small,
                                                )
                                                .color(footer_ui.visuals().selection.stroke.color)
                                        }
                                        None => egui::RichText::new(if is_editing {
                                            "图内直接输入 · Enter 换行"
                                        } else {
                                            "调整先预览，应用后生效"
                                        })
                                        .size(lineto_theme::Theme::light().typography.ui_small),
                                    };
                                    footer_ui.add(egui::Label::new(status).truncate());
                                    footer_ui.horizontal(|ui| {
                                        let width = (viewport_width - 8.0) / 2.0;
                                        apply = crate::ui_style::button(
                                            ui,
                                            if is_editing { "完成" } else { "应用" },
                                            true,
                                            egui::vec2(width, 32.0),
                                        )
                                        .clicked();
                                        cancel = crate::ui_style::button(
                                            ui,
                                            "取消",
                                            false,
                                            egui::vec2(width, 32.0),
                                        )
                                        .clicked();
                                    });
                                    if is_editing {
                                        footer_ui.small("Ctrl+Enter 完成 · Escape 取消");
                                    }
                                    footer_ui.min_rect()
                                },
                            )
                            .inner;

                        (
                            header_actual,
                            scroll_rect,
                            viewport_actual,
                            scrollbar_allocated,
                            scrollbar_actual,
                            footer_actual,
                            footer_height,
                        )
                    });
                let panel_rect = card.response.rect;
                let (
                    header_actual,
                    scroll_rect,
                    viewport_actual,
                    scrollbar_allocated,
                    scrollbar_actual,
                    footer_actual,
                    footer_height,
                ) = card.inner;
                let header_allocated = egui::Rect::from_min_size(
                    geometry.content.min,
                    egui::vec2(geometry.content.width(), header_height),
                );
                let footer_allocated = egui::Rect::from_min_max(
                    egui::pos2(
                        geometry.content.min.x,
                        geometry.content.max.y - footer_height,
                    ),
                    geometry.content.max,
                );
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
                crate::ui_diagnostics::record(
                    ctx,
                    crate::ui_diagnostics::LayoutNode::new(
                        "property_footer",
                        crate::ui_diagnostics::NodeKind::LayoutControl,
                        footer_actual,
                    )
                    .parent("property_panel")
                    .allocated(footer_allocated)
                    .content(footer_allocated)
                    .actual(footer_actual)
                    .clip(footer_allocated),
                );
                ui.ctx().data_mut(|d| {
                    d.insert_temp(footer_height_id(is_editing), footer_actual.height());
                    d.insert_temp(header_height_id(), header_actual.height());
                    d.insert_temp(egui::Id::new("object_properties_rect"), panel_rect);
                });
            });
        self.requested_font = requested;
        if is_editing {
            if apply {
                TextAction::Accept
            } else if cancel {
                TextAction::Cancel
            } else {
                TextAction::None
            }
        } else {
            if apply {
                self.apply(session, new_style);
                ctx.data_mut(|d| d.insert_temp(applied_at_id(), now));
                ctx.request_repaint_after(std::time::Duration::from_millis(150));
            }
            if cancel {
                self.draft = self.original.clone();
            }
            TextAction::None
        }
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
