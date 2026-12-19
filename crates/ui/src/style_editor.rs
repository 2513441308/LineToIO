//! 样式草稿绑定目标；显式应用后才写一次历史。
use crate::canvas::text_editor::TextAction;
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
/// `ui_style::frame()` 的上下内边距（16×2）加描边宽度（1×2）。
const FRAME_VERTICAL_MARGINS: f32 = 34.0;
/// 底部固定区（分隔线、说明、按钮行、可选的快捷键提示）高度的上一帧实测值。
///
/// 首帧还没有实测值时用一个偏大的估计，宁可滚动区略小，也不让面板压到底部工具条。
fn footer_height_id() -> egui::Id {
    egui::Id::new("object_properties_footer_height")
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
        self.sync_context(session, new_style, Tool::Select);
    }
    pub fn sync_context(&mut self, session: &Session, new_style: Style, tool: Tool) {
        let context = PropertyContext::resolve(tool, session);
        // 上下文切换绝不提交旧草稿，且不能被旧草稿阻止显示新工具。
        if !self.initialized || context != self.context {
            self.context = context;
            self.target = context.target();
            self.draft = self
                .target
                .and_then(|id| session.doc().elements().get(id))
                .map_or(new_style, |e| e.style);
            self.original = self.draft;
            self.initialized = true;
        } else if self.draft == self.original {
            self.draft = self
                .target
                .and_then(|id| session.doc().elements().get(id))
                .map_or(new_style, |e| e.style);
            self.original = self.draft;
        }
        self.open = context != PropertyContext::None;
    }
    pub fn draft_font(&self) -> Option<FontFamily> {
        self.context
            .kind()
            .filter(|kind| *kind != PropertyKind::Arrow)
            .map(|_| self.draft.font_family)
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

    pub fn take_font_request(&mut self) -> Option<FontFamily> {
        self.requested_font.take()
    }
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        new_style: &mut Style,
        fonts: &[FontFamily],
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
            **style = self.draft;
            self.draft = self.original;
        }
        if editing.is_some() {
            self.open = true;
        }
        if !self.open {
            self.draft = self.original;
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
        // 本帧面板可用的纵向空间：从窗口底减去底部工具条预留带。
        // 面板顶部已由 fixed_pos 固定，滚动区只能吃掉其余部分。
        let available =
            (ctx.content_rect().bottom() - BOTTOM_BAR_RESERVE - PANEL_TOP - FRAME_VERTICAL_MARGINS)
                .max(MIN_SCROLL_HEIGHT + 64.0);
        // 底部固定区高度取上一帧实测值；首帧按两行说明加按钮行估计。
        let footer_height = ctx
            .data(|d| d.get_temp::<f32>(footer_height_id()))
            .unwrap_or(if is_editing { 96.0 } else { 78.0 });
        let header_height = ctx
            .data(|d| d.get_temp::<f32>(egui::Id::new("object_properties_header_height")))
            .unwrap_or(44.0);
        let scroll_height = (available - header_height - footer_height).max(MIN_SCROLL_HEIGHT);

        // 面板低于菜单浮层（菜单用 Foreground），否则展开主菜单时会被面板盖住半截。
        egui::Area::new(egui::Id::new("object_properties"))
            .order(egui::Order::Middle)
            .fixed_pos(egui::pos2(12.0, PANEL_TOP))
            .movable(false)
            .show(ctx, |ui| {
                crate::ui_style::Card::new()
                    .width(crate::ui_style::PANEL_WIDTH)
                    .show(ui, |ui| {
                        let header_top = ui.min_rect().top();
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
                                        .unwrap_or_else(|| format!("编辑对象 #{}", id.0))
                                },
                            )
                        } else {
                            target
                                .and_then(|id| session.doc().elements().get(id))
                                .map(|e| e.display_name().to_owned())
                                .unwrap_or_else(|| self.context.title())
                        });
                        let header_height = ui.min_rect().bottom() - header_top;
                        egui::ScrollArea::vertical()
                            .max_height(scroll_height)
                            .show(ui, |ui| {
                                controls::show(
                                    ui,
                                    style,
                                    if is_editing {
                                        PropertyKind::Text
                                    } else {
                                        self.context.kind().unwrap_or(PropertyKind::Shape)
                                    },
                                    fonts,
                                    &mut requested,
                                    selection_style,
                                );
                            });
                        let footer_top = ui.min_rect().bottom();
                        ui.separator();
                        // 字体状态放在固定页脚：放进滚动区会随加载完成消失，
                        // 让下方的应用/取消整体上移，用户按下的位置就落空了。
                        // 固定单行高度：换行会让页脚变高、按钮位移。
                        let status = match font_warning {
                            Some(warning) => egui::RichText::new(warning)
                                .size(lineto_theme::Theme::light().typography.ui_small)
                                .color(ui.visuals().warn_fg_color),
                            None if applied_at.is_some() => egui::RichText::new("已应用")
                                .size(lineto_theme::Theme::light().typography.ui_small)
                                .color(ui.visuals().selection.stroke.color),
                            None => egui::RichText::new(if is_editing {
                                "图内直接输入 · Enter 换行"
                            } else {
                                "调整先预览，应用后生效"
                            })
                            .size(lineto_theme::Theme::light().typography.ui_small),
                        };
                        ui.add(egui::Label::new(status).truncate());
                        ui.horizontal(|ui| {
                            let width = (crate::ui_style::PANEL_WIDTH - 8.0) / 2.0;
                            apply = crate::ui_style::button(
                                ui,
                                if is_editing { "完成" } else { "应用" },
                                true,
                                egui::vec2(width, 32.0),
                            )
                            .clicked();
                            cancel =
                                crate::ui_style::button(ui, "取消", false, egui::vec2(width, 32.0))
                                    .clicked();
                        });
                        if is_editing {
                            ui.small("Ctrl+Enter 完成 · Escape 取消");
                        }
                        let footer_height = ui.min_rect().bottom() - footer_top;
                        let panel_rect = ui.min_rect();
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(footer_height_id(), footer_height);
                            d.insert_temp(
                                egui::Id::new("object_properties_header_height"),
                                header_height,
                            );
                            d.insert_temp(egui::Id::new("object_properties_rect"), panel_rect);
                        });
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
                self.draft = self.original;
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
        editor.sync(&s, new_style);
        editor.draft.fill = [200, 20, 30, 255];
        editor.sync_context(&s, new_style, Tool::Connect);
        assert_eq!(editor.target, None);
        assert_eq!(editor.draft, Style::default());
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style),
            Some(Style::default())
        );
        editor.draft.stroke = [0, 80, 200, 255];
        editor.apply(&mut s, &mut new_style);
        assert_eq!(new_style.stroke, [0, 80, 200, 255]);
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style),
            Some(Style::default())
        );
        editor.sync(&s, new_style);
        editor.draft.fill = [200, 20, 30, 255];
        editor.apply(&mut s, &mut new_style);
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style.fill),
            Some([200, 20, 30, 255])
        );
        s.undo();
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.style),
            Some(Style::default())
        );
        s.selection_mut().clear();
        editor.sync(&s, new_style);
        assert!(!editor.open);
        assert!(s.history().can_redo());
    }
}
