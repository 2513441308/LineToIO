use super::{
    Action, LineToIoApp, ShapeGroup, TOOL_BUTTON_SIZE, Tool, ToolbarIcon, arrow_variant_menu,
    color32, pen_icon, pen_variant_menu, shape_label, shape_variant_menu, tool_button,
};
use crate::ui_icons::Icon;
use egui::{Color32, CornerRadius, Pos2, Rect, Response, Sense, Vec2, pos2, vec2};
use lineto_io::settings::ToolbarItem;

const HUB_DIAMETER: f32 = 80.0;
const HUB_GAP: f32 = 4.0;
const TOOL_GAP: f32 = 1.0;
const SCROLL_SPEED: f32 = 28.0;
const EXTENSION_TIME: f32 = 0.42;

#[derive(Clone, Copy)]
enum ToolSlot {
    Lock,
    Button(Tool, ToolbarIcon, &'static str),
    Shape(ShapeGroup),
    Arrow,
    Pen,
    Command(Action, Icon, &'static str),
    Separator(f32),
}

pub(super) fn item_label(item: ToolbarItem) -> &'static str {
    use ToolbarItem::*;
    match item {
        Lock => "锁定／解锁",
        Select => "选择",
        Rectangle => "矩形",
        Circle => "圆形",
        Polygon => "多边形",
        Arrow => "箭头",
        Text => "文字",
        Pen => "画笔",
        Eraser => "橡皮",
        Frame => "画框工具",
        Fill => "区域填色",
        Vertices => "编辑顶点",
        Group => "编组",
        Ungroup => "解组",
        Webpage => "放置网页",
    }
}

impl ToolSlot {
    fn from_item(item: ToolbarItem) -> Self {
        use ToolbarItem::*;
        let label = item_label(item);
        match item {
            Lock => Self::Lock,
            Select => Self::Button(Tool::Select, ToolbarIcon::Select, label),
            Rectangle => Self::Shape(ShapeGroup::Rect),
            Circle => Self::Shape(ShapeGroup::Circle),
            Polygon => Self::Shape(ShapeGroup::Polygon),
            Arrow => Self::Arrow,
            Text => Self::Button(Tool::Text, ToolbarIcon::Text, label),
            Pen => Self::Pen,
            Eraser => Self::Button(Tool::Eraser, ToolbarIcon::Eraser, label),
            Frame => Self::Command(Action::Tool(Tool::Frame), Icon::Frame, label),
            Fill => Self::Command(Action::Tool(Tool::Fill), Icon::Fill, label),
            Vertices => Self::Command(Action::Tool(Tool::Vertices), Icon::Vertices, label),
            Group => Self::Command(Action::Group, Icon::Group(true), label),
            Ungroup => Self::Command(Action::Ungroup, Icon::Group(false), label),
            Webpage => Self::Command(Action::EmbedWebpage, Icon::Webpage, label),
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Separator(width) => width,
            _ => TOOL_BUTTON_SIZE,
        }
    }
}

fn wing_slots(items: &[ToolbarItem]) -> Vec<ToolSlot> {
    let mut slots = Vec::with_capacity(items.len() + 2);
    let mut previous = None;
    for &item in items {
        use ToolbarItem::*;
        match (previous, item) {
            (Some(Lock), Select) => slots.push(ToolSlot::Separator(1.0)),
            (Some(Select), Rectangle | Circle | Polygon) => slots.push(ToolSlot::Separator(3.0)),
            _ => {}
        }
        slots.push(ToolSlot::from_item(item));
        previous = Some(item);
    }
    slots
}

impl LineToIoApp {
    pub(super) fn top_toolbar(&mut self, ctx: &egui::Context, screen: Rect) -> (Rect, Rect, Rect) {
        let menu = self.menu_button(ctx, screen);
        let left = wing_slots(&self.preferences.toolbar.left);
        let right = wing_slots(&self.preferences.toolbar.right);
        let (rail, hub) = self.top_toolbar_with_tools(ctx, screen, menu, [&left, &right]);
        (rail, hub, menu)
    }

    fn top_toolbar_with_tools(
        &mut self,
        ctx: &egui::Context,
        screen: Rect,
        menu: Rect,
        [left, right]: [&[ToolSlot]; 2],
    ) -> (Rect, Rect) {
        let theme = self.theme;
        let progress = ctx.animate_bool_with_time(
            egui::Id::new("top_tools_extension"),
            self.toolbar_expanded,
            EXTENSION_TIME,
        );
        let style = self.island_frame();
        let margin = style.total_margin();
        let radius = HUB_DIAMETER / 2.0;
        let center = screen.center_top() + vec2(0.0, theme.spacing.md + radius);
        let hub = Rect::from_center_size(center, Vec2::splat(HUB_DIAMETER));
        let left_edge = hub.left() - HUB_GAP;
        let right_edge = hub.right() + HUB_GAP;
        let left_limit = (screen.left() + theme.spacing.md).max(menu.right() + HUB_GAP);
        let right_limit = screen.right() - theme.spacing.md;
        let left = ToolWing::new(left, left_edge - left_limit - margin.left);
        let right = ToolWing::new(right, right_limit - right_edge - margin.right);
        let rail_height = TOOL_BUTTON_SIZE + margin.sum().y;
        let rail = if progress > 0.0 && (left.visible_width > 0.0 || right.visible_width > 0.0) {
            Rect::from_min_max(
                pos2(
                    center.x + (left_edge - left.visible_width - margin.left - center.x) * progress,
                    center.y - rail_height / 2.0,
                ),
                pos2(
                    center.x
                        + (right_edge + right.visible_width + margin.right - center.x) * progress,
                    center.y + rail_height / 2.0,
                ),
            )
        } else {
            Rect::NOTHING
        };
        let bounds = rail.union(hub);
        let tools_enabled =
            self.pending_document_change.is_none() && !self.canvas.text_editor.is_open();
        egui::Area::new(egui::Id::new("top_tools"))
            .fixed_pos(bounds.min)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.allocate_exact_size(bounds.size(), Sense::hover());
                if rail.width() > margin.sum().x {
                    let track = rail.shrink(margin.left);
                    ui.painter().add(style.paint(track));
                    left.show(
                        self,
                        ui,
                        track.with_max_x(center.x),
                        true,
                        progress,
                        tools_enabled,
                    );
                    right.show(
                        self,
                        ui,
                        track.with_min_x(center.x),
                        false,
                        progress,
                        tools_enabled,
                    );
                }
                if self.toolbar_hub(ui, hub, progress).clicked() {
                    self.toolbar_expanded = !self.toolbar_expanded;
                    egui::Popup::close_all(ctx);
                    ctx.request_repaint();
                }
            });
        #[cfg(test)]
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("top_tools_rect"), bounds));
        (rail, hub)
    }

    fn show_toolbar_slot(&mut self, ui: &mut egui::Ui, slot: ToolSlot) {
        let theme = self.theme;
        let ctx = ui.ctx().clone();
        let (tool, icon, label) = match slot {
            ToolSlot::Separator(width) => {
                ui.add(egui::Separator::default().spacing(width));
                return;
            }
            ToolSlot::Command(action, icon, label) => {
                if !action.enabled(&self.session, self.canvas.text_editor.is_open()) {
                    ui.disable();
                }
                let active = action == Action::Tool(self.toolbar.active)
                    || (action == Action::EmbedWebpage && self.canvas.webpage.placement);
                if tool_button(ui, &theme, ToolbarIcon::Command(icon), label, active, None)
                    .clicked()
                {
                    self.execute_action(&ctx, action);
                }
                return;
            }
            ToolSlot::Lock => {
                let locked = self.selection_is_locked();
                if !self.toolbar.is_select() || !Action::ToggleLock.enabled(&self.session, false) {
                    ui.disable();
                }
                let label = if locked {
                    "解锁所选对象"
                } else {
                    "锁定所选对象"
                };
                if tool_button(ui, &theme, ToolbarIcon::Lock(locked), label, locked, None).clicked()
                {
                    self.execute_action(&ctx, Action::ToggleLock);
                }
                return;
            }
            ToolSlot::Button(tool, icon, label) => (tool, icon, label),
            ToolSlot::Shape(group) => {
                let kind = self.shape_variants.get(group);
                (
                    Tool::Place(kind),
                    ToolbarIcon::Shape(kind),
                    shape_label(kind),
                )
            }
            ToolSlot::Arrow => (
                Tool::Connect,
                ToolbarIcon::Arrow(self.toolbar.arrow_head),
                "箭头",
            ),
            ToolSlot::Pen => (
                self.pen_variant,
                pen_icon(self.pen_variant),
                self.pen_variant.pen_label(),
            ),
        };
        let response = tool_button(
            ui,
            &theme,
            icon,
            label,
            self.toolbar.active == tool,
            tool.shortcut_text(&self.preferences.tool_keys),
        );
        if self.canvas.webpage.placement && response.clicked() {
            self.canvas.cancel_drag_drafts();
        }
        match slot {
            ToolSlot::Shape(group) => {
                shape_variant_menu(
                    &response,
                    group,
                    &mut self.shape_variants,
                    &mut self.toolbar,
                );
            }
            ToolSlot::Arrow => {
                if response.clicked() {
                    self.toolbar.active = tool;
                }
                if let Some(head) = arrow_variant_menu(&response, &mut self.toolbar) {
                    let mut style = self.tool_styles.get(tool);
                    style.arrow_head = head;
                    self.tool_styles.set(tool, style);
                }
            }
            ToolSlot::Pen => {
                let chosen = pen_variant_menu(&response, self.pen_variant)
                    .or_else(|| response.clicked().then_some(tool));
                if let Some(chosen) = chosen {
                    self.execute_action(&ctx, Action::Tool(chosen));
                }
            }
            ToolSlot::Button(Tool::Select | Tool::Text, _, _) if response.clicked() => {
                self.toolbar.active = tool;
            }
            ToolSlot::Button(..) if response.clicked() => {
                self.execute_action(&ctx, Action::Tool(tool));
            }
            _ => {}
        }
    }

    fn toolbar_hub(&mut self, ui: &mut egui::Ui, rect: Rect, progress: f32) -> Response {
        let response = ui.interact(rect, ui.id().with("hub"), Sense::click());
        let tip = if self.toolbar_expanded {
            "收起工具栏"
        } else {
            "展开工具栏"
        };
        let mut style = self.island_frame();
        if response.hovered() || response.is_pointer_button_down_on() {
            style.fill = color32(self.theme.palette.surface_high);
        }
        style.corner_radius = CornerRadius::same((HUB_DIAMETER / 2.0) as u8);
        ui.painter()
            .add(style.paint(rect.shrink(style.total_margin().left)));
        let center = rect.center();
        let angle = std::f32::consts::TAU * progress;
        let strength = chain_opacity(progress);
        if strength > 0.0 {
            let stroke = egui::Stroke::new(
                1.5,
                color32(self.theme.palette.brand).gamma_multiply(strength * 0.55),
            );
            ui.painter().circle_stroke(center, 31.0, stroke);
            for tooth in 0..12 {
                let direction =
                    egui::Vec2::angled(angle + tooth as f32 * std::f32::consts::TAU / 12.0);
                ui.painter().line_segment(
                    [center + 31.0 * direction, center + 35.0 * direction],
                    stroke,
                );
            }
        }
        if self.toolbar_logo.is_none()
            && let Ok(icon) =
                eframe::icon_data::from_png_bytes(include_bytes!("../../../../assets/icon.png"))
        {
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [icon.width as usize, icon.height as usize],
                &icon.rgba,
            );
            self.toolbar_logo = Some(ui.ctx().load_texture(
                "LineToIO",
                image,
                egui::TextureOptions::LINEAR,
            ));
        }
        if let Some(logo) = &self.toolbar_logo {
            let mut mesh = egui::Mesh::with_texture(logo.id());
            mesh.add_rect_with_uv(
                Rect::from_center_size(center, Vec2::splat(TOOL_BUTTON_SIZE)),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
            if strength > 0.0 {
                mesh.rotate(egui::emath::Rot2::from_angle(angle), center);
            }
            ui.painter().add(mesh);
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tip)
        });
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip)
    }
}

struct ToolWing<'a> {
    slots: &'a [ToolSlot],
    width: f32,
    visible_width: f32,
}

impl<'a> ToolWing<'a> {
    fn new(slots: &'a [ToolSlot], available: f32) -> Self {
        let width = slots.iter().map(|slot| slot.width()).sum::<f32>()
            + slots.len().saturating_sub(1) as f32 * TOOL_GAP;
        Self {
            slots,
            width,
            visible_width: width.min(available.max(0.0)),
        }
    }

    fn show(
        self,
        app: &mut LineToIoApp,
        ui: &mut egui::Ui,
        track: Rect,
        left: bool,
        progress: f32,
        enabled: bool,
    ) {
        // 整段可视区域随栏身滑入圆球，内部图标在展开后独立滚动。
        let x = if left {
            track.left()
        } else {
            track.right() - self.visible_width
        };
        let viewport = Rect::from_min_size(
            pos2(x, track.top()),
            vec2(self.visible_width, TOOL_BUTTON_SIZE),
        );
        let clip = viewport.intersect(track).intersect(ui.clip_rect());
        if clip.width() <= 0.0 {
            return;
        }
        let id = ui.id().with(if left { "left" } else { "right" });
        let overflow = self.width > self.visible_width;
        let cycle = self.width + TOOL_GAP;
        let offset = scroll_offset(
            ui.ctx(),
            id,
            cycle,
            overflow,
            progress == 1.0,
            clip.expand(TOOL_GAP),
        );
        let origins = [x + offset, x + offset - cycle];
        let copies = if overflow {
            &origins[..]
        } else {
            &origins[..1]
        };
        let strength = chain_opacity(progress);
        let chain_stroke = egui::Stroke::new(
            1.5,
            color32(app.theme.palette.brand).gamma_multiply(strength * 0.55),
        );
        let chain = ui.painter().with_clip_rect(clip);
        for (copy, &origin) in copies.iter().enumerate() {
            let mut x = origin;
            for (index, &slot) in self.slots.iter().enumerate() {
                let rect = Rect::from_min_size(
                    pos2(x, viewport.top()),
                    vec2(slot.width(), TOOL_BUTTON_SIZE),
                );
                x += slot.width() + TOOL_GAP;
                if !rect.intersect(clip).is_positive() {
                    continue;
                }
                if strength > 0.0 && !matches!(slot, ToolSlot::Separator(_)) {
                    chain.rect_stroke(
                        rect.shrink2(vec2(2.5, 4.0)),
                        CornerRadius::same(12),
                        chain_stroke,
                        egui::StrokeKind::Inside,
                    );
                    chain.line_segment(
                        [
                            rect.right_center() - vec2(3.0, 0.0),
                            rect.right_center() + vec2(3.0, 0.0),
                        ],
                        chain_stroke,
                    );
                }
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt((id, copy, index))
                        .max_rect(rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                child.set_clip_rect(clip);
                child.set_opacity(progress.sqrt());
                if !enabled || progress < 1.0 {
                    child.disable();
                }
                app.show_toolbar_slot(&mut child, slot);
            }
        }
    }
}

fn chain_opacity(progress: f32) -> f32 {
    (4.0 * progress * (1.0 - progress)).sqrt()
}

#[derive(Clone, Copy, Default)]
struct WingScroll {
    offset: f32,
    last_frame_time: Option<f64>,
}

fn scroll_offset(
    ctx: &egui::Context,
    id: egui::Id,
    cycle: f32,
    overflow: bool,
    expanded: bool,
    hover_rect: Rect,
) -> f32 {
    if !overflow {
        ctx.data_mut(|data| data.remove::<WingScroll>(id));
        return 0.0;
    }
    let (time, hover) = ctx.input(|input| {
        (
            input.time,
            input
                .pointer
                .latest_pos()
                .is_some_and(|pos| hover_rect.contains(pos)),
        )
    });
    let moving = expanded && !hover && !egui::Popup::is_any_open(ctx);
    let offset = ctx.data_mut(|data| {
        let state = data.get_temp_mut_or_default::<WingScroll>(id);
        let delta = state
            .last_frame_time
            .map_or(0.0, |last| (time - last).clamp(0.0, 0.05));
        state.last_frame_time = Some(time);
        let advance = if moving {
            delta as f32 * SCROLL_SPEED
        } else {
            0.0
        };
        state.offset = (state.offset + advance).rem_euclid(cycle);
        state.offset
    });
    if moving {
        ctx.request_repaint();
    }
    offset
}

#[cfg(test)]
#[path = "top_toolbar_tests.rs"]
mod tests;
