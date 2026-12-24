use super::{LineToIoApp, TOOL_BUTTON_SIZE, color32};
use egui::{Color32, CornerRadius, Pos2, Rect, Response, Sense, Vec2, pos2, vec2};

const HUB_DIAMETER: f32 = 80.0;
const HUB_GAP: f32 = 4.0;
const TOOL_GAP: f32 = 1.0;
pub(super) const LOCK_SEPARATOR: f32 = 1.0;
pub(super) const SHAPE_SEPARATOR: f32 = 3.0;
const LEFT_WIDTH: f32 = 5.0 * TOOL_BUTTON_SIZE + 6.0 * TOOL_GAP + LOCK_SEPARATOR + SHAPE_SEPARATOR;
const RIGHT_WIDTH: f32 = 4.0 * TOOL_BUTTON_SIZE + 3.0 * TOOL_GAP;

impl LineToIoApp {
    pub(super) fn top_toolbar(&mut self, ctx: &egui::Context, screen: Rect) -> (Rect, Rect) {
        let theme = self.theme;
        let progress = ctx.animate_bool_with_time(
            egui::Id::new("top_tools_extension"),
            self.toolbar_expanded,
            0.24,
        );
        let style = self.island_frame();
        let margin = style.total_margin();
        let radius = HUB_DIAMETER / 2.0;
        let center = screen.center_top() + vec2(0.0, theme.spacing.md + radius);
        let hub = Rect::from_center_size(center, Vec2::splat(HUB_DIAMETER));
        let left_edge = hub.left() - HUB_GAP;
        let right_edge = hub.right() + HUB_GAP;
        let rail_height = TOOL_BUTTON_SIZE + margin.sum().y;
        let rail = if progress > 0.0 {
            Rect::from_min_max(
                pos2(
                    center.x + (left_edge - LEFT_WIDTH - margin.left - center.x) * progress,
                    center.y - rail_height / 2.0,
                ),
                pos2(
                    center.x + (right_edge + RIGHT_WIDTH + margin.right - center.x) * progress,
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
                    ui.painter().add(style.paint(rail.shrink(margin.left)));
                    let mut left =
                        wing(ui, rail, center.x, LEFT_WIDTH, true, progress, margin.left);
                    let mut right = wing(
                        ui,
                        rail,
                        center.x,
                        RIGHT_WIDTH,
                        false,
                        progress,
                        margin.right,
                    );
                    if !tools_enabled || progress < 1.0 {
                        left.disable();
                        right.disable();
                    }
                    self.left_toolbar_tools(&mut left, ctx, &theme);
                    self.right_toolbar_tools(&mut right, ctx, &theme);
                }
                if self.toolbar_hub(ui, hub).clicked() {
                    self.toolbar_expanded = !self.toolbar_expanded;
                    egui::Popup::close_all(ctx);
                    ctx.request_repaint();
                }
            });
        #[cfg(test)]
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("top_tools_rect"), bounds));
        (rail, hub)
    }

    fn toolbar_hub(&mut self, ui: &mut egui::Ui, rect: Rect) -> Response {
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
            ui.painter().image(
                logo.id(),
                Rect::from_center_size(rect.center(), Vec2::splat(TOOL_BUTTON_SIZE)),
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), tip)
        });
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip)
    }
}

/// 工具跟随外沿平移，滑入中心圆球时由圆球盖住。
fn wing(
    ui: &mut egui::Ui,
    rail: Rect,
    mid: f32,
    width: f32,
    left: bool,
    progress: f32,
    margin: f32,
) -> egui::Ui {
    let x = if left {
        rail.left() + margin
    } else {
        rail.right() - margin - width
    };
    let rect = Rect::from_min_size(
        pos2(x, rail.center().y - TOOL_BUTTON_SIZE / 2.0),
        vec2(width, TOOL_BUTTON_SIZE),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(if left { "left" } else { "right" })
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let side = if left {
        rail.with_max_x(mid)
    } else {
        rail.with_min_x(mid)
    };
    child.set_clip_rect(rect.intersect(side).intersect(ui.clip_rect()));
    child.set_opacity(progress);
    child.spacing_mut().item_spacing.x = TOOL_GAP;
    child
}

#[cfg(test)]
#[path = "top_toolbar_tests.rs"]
mod tests;
