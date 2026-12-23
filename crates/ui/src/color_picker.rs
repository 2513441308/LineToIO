//! HSV 色盘、色相、RGBA 数值；显示颜色是编辑值，不依赖系统原生色盘。
use crate::ui_style;
use egui::{Color32, Rect, Response, Sense, Stroke, Vec2};

pub(super) fn swatch(ui: &mut egui::Ui, name: &str, rgba: &mut [u8; 4], size: f32) -> Response {
    swatch_with_placement(ui, name, rgba, size, None)
}

pub(super) fn swatch_with_placement(
    ui: &mut egui::Ui,
    name: &str,
    rgba: &mut [u8; 4],
    size: f32,
    placement: Option<ui_style::BrushPopup>,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(
        Vec2::splat(size),
        if placement.is_some() {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    if !ui.is_visible() {
        return response;
    }
    let response = if placement.is_some() {
        ui.interact(rect, brush_swatch_id(name).with("trigger"), Sense::click())
    } else {
        response
    };
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name));
    checker(ui.painter(), rect.shrink(2.0));
    ui.painter()
        .rect_filled(rect.shrink(2.0), 5.0, ui_style::color(*rgba));
    ui.painter().rect_stroke(
        rect,
        6.0,
        Stroke::new(
            1.0,
            ui_style::color(lineto_theme::Theme::light().palette.border),
        ),
        egui::StrokeKind::Inside,
    );
    let response = response.on_hover_text(format!("{name} · 自定义 RGB 与透明度"));
    let gap = ui.spacing().item_spacing.x;
    let screen = ui.ctx().content_rect();
    let margin = ui_style::frame().total_margin();
    if let Some(placement) = placement {
        let id = brush_swatch_id(name);
        if !ui.is_rect_visible(rect) {
            egui::Popup::close_id(ui.ctx(), id);
            return response;
        }
        use lineto_io::settings::BrushPanelPosition::{Bottom, Right};
        let (mut anchor, mut align, space) = placement.placement(rect, screen);
        if let Some(bottom) = placement.above {
            anchor = anchor.translate(egui::vec2(0.0, bottom - anchor.bottom() - gap));
            align = if placement.position == Right {
                egui::RectAlign::LEFT_END
            } else {
                egui::RectAlign::RIGHT_END
            };
        }
        let width = (space - gap - margin.sum().x).clamp(1.0, 224.0);
        let top_space = if placement.above.is_some() {
            anchor.bottom() - screen.top() - gap
        } else if placement.position == Bottom {
            placement.panel.top() - screen.top() - gap
        } else {
            screen.height()
        };
        egui::Popup::from_toggle_button_response(&response)
            .id(id)
            .anchor(anchor)
            .align(align)
            .align_alternatives(&[])
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .frame(ui_style::frame())
            .width(width)
            .gap(gap)
            .show(|ui| {
                egui::ScrollArea::vertical()
                    .max_height((top_space - margin.sum().y).max(32.0))
                    .show(ui, |ui| {
                        ui.set_width((width - ui_style::scroll_bar_width(ui.ctx())).max(1.0));
                        ui.strong(name);
                        show(ui, rgba);
                    });
            });
        return response;
    }
    let remaining = screen.right() - response.rect.right() - gap - margin.left - margin.right;
    let width = ui.max_rect().width().min(remaining).max(1.0);
    egui::Popup::from_toggle_button_response(&response)
        .align(egui::RectAlign::RIGHT_START)
        .align_alternatives(&[])
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(ui_style::frame())
        .width(width)
        .gap(gap)
        .show(|ui| {
            ui.set_width(width);
            ui.strong(name);
            show(ui, rgba);
        });
    response
}

pub(super) fn brush_swatch_id(name: &str) -> egui::Id {
    egui::Id::new(("brush_color_popup", name))
}
fn checker(p: &egui::Painter, rect: Rect) {
    p.rect_filled(rect, 4.0, Color32::WHITE);
    let size = 6.0;
    let clip = p.with_clip_rect(rect);
    for y in 0..(rect.height() / size).ceil() as i32 {
        for x in 0..(rect.width() / size).ceil() as i32 {
            if (x + y) % 2 == 0 {
                clip.rect_filled(
                    Rect::from_min_size(
                        rect.min + egui::vec2(x as f32 * size, y as f32 * size),
                        Vec2::splat(size),
                    ),
                    0.0,
                    Color32::from_gray(225),
                );
            }
        }
    }
}
fn gradient(p: &egui::Painter, r: Rect, colors: [Color32; 4]) {
    let mut mesh = egui::Mesh::default();
    for (pos, color) in [
        (r.left_top(), colors[0]),
        (r.right_top(), colors[1]),
        (r.left_bottom(), colors[2]),
        (r.right_bottom(), colors[3]),
    ] {
        mesh.colored_vertex(pos, color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    p.add(egui::Shape::mesh(mesh));
}
pub(super) fn show(ui: &mut egui::Ui, rgba: &mut [u8; 4]) {
    let width = ui.available_width();
    let plane_height = (width * 0.625).min(ui.ctx().content_rect().height() / 3.0);
    let key = ui.id().with("remembered_hue");
    // 对归一化 sRGB 数值做 HSV 运算，与 RGB 输入和常见桌面色盘一致；不做第二次 gamma 转换。
    let mut hsva = egui::ecolor::Hsva::from_rgba_unmultiplied(
        rgba[0] as f32 / 255.0,
        rgba[1] as f32 / 255.0,
        rgba[2] as f32 / 255.0,
        rgba[3] as f32 / 255.0,
    );
    if hsva.s == 0.0 {
        hsva.h = ui.ctx().data(|d| d.get_temp::<f32>(key).unwrap_or(0.0));
    }
    let mut changed = false;
    let (sv, response) =
        ui.allocate_exact_size(egui::vec2(width, plane_height), Sense::click_and_drag());
    let mut mesh = egui::Mesh::default();
    const STEPS: usize = 16;
    for y in 0..=STEPS {
        for x in 0..=STEPS {
            let s = x as f32 / STEPS as f32;
            let v = 1.0 - y as f32 / STEPS as f32;
            mesh.colored_vertex(
                egui::pos2(
                    sv.min.x + sv.width() * s,
                    sv.min.y + sv.height() * (1.0 - v),
                ),
                ui_style::color(hsv_rgba(egui::ecolor::Hsva::new(hsva.h, s, v, 1.0))),
            );
        }
    }
    for y in 0..STEPS {
        for x in 0..STEPS {
            let a = (y * (STEPS + 1) + x) as u32;
            let b = a + 1;
            let c = a + (STEPS + 1) as u32;
            let d = c + 1;
            mesh.add_triangle(a, b, c);
            mesh.add_triangle(b, d, c);
        }
    }
    ui.painter().add(egui::Shape::mesh(mesh));
    if (response.clicked() || response.dragged())
        && let Some(p) = response.interact_pointer_pos()
    {
        hsva.s = ((p.x - sv.min.x) / sv.width()).clamp(0.0, 1.0);
        hsva.v = (1.0 - (p.y - sv.min.y) / sv.height()).clamp(0.0, 1.0);
        changed = true;
    }
    let cursor = egui::pos2(
        sv.min.x + hsva.s * sv.width(),
        sv.max.y - hsva.v * sv.height(),
    );
    ui.painter()
        .circle_stroke(cursor, 5.0, Stroke::new(2.0, Color32::WHITE));
    ui.painter()
        .circle_stroke(cursor, 6.0, Stroke::new(1.0, Color32::from_gray(75)));
    let (bar, response) = ui.allocate_exact_size(
        egui::vec2(width, ui.spacing().interact_size.y * 0.5),
        Sense::click_and_drag(),
    );
    for i in 0..24 {
        let a = i as f32 / 24.0;
        let b = (i + 1) as f32 / 24.0;
        let left = ui_style::color(hsv_rgba(egui::ecolor::Hsva::new(a, 1.0, 1.0, 1.0)));
        let right = ui_style::color(hsv_rgba(egui::ecolor::Hsva::new(b, 1.0, 1.0, 1.0)));
        gradient(
            ui.painter(),
            Rect::from_min_max(
                egui::pos2(bar.min.x + bar.width() * a, bar.min.y),
                egui::pos2(bar.min.x + bar.width() * b, bar.max.y),
            ),
            [left, right, left, right],
        );
    }
    if (response.clicked() || response.dragged())
        && let Some(p) = response.interact_pointer_pos()
    {
        hsva.h = ((p.x - bar.min.x) / bar.width()).clamp(0.0, 1.0);
        changed = true;
    }
    ui.painter().circle_stroke(
        egui::pos2(bar.min.x + hsva.h * bar.width(), bar.center().y),
        6.0,
        Stroke::new(2.0, Color32::WHITE),
    );
    ui.ctx().data_mut(|d| d.insert_temp(key, hsva.h));
    if changed {
        *rgba = hsv_rgba(hsva);
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let channels = ["R", "G", "B"];
        let column = ui_style::column_width(ui, channels.len());
        for (i, label) in channels.into_iter().enumerate() {
            ui.vertical(|ui| {
                ui.set_width(column);
                ui_style::section(ui, label);
                ui.add_sized(
                    [column, ui_style::CONTROL_HEIGHT],
                    egui::DragValue::new(&mut rgba[i]).range(0..=255).speed(1.0),
                );
            });
        }
    });
    ui.horizontal(|ui| {
        ui_style::section(ui, "透明度");
        let percent = ui.painter().layout_no_wrap(
            "100%".into(),
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().text_color(),
        );
        ui.spacing_mut().slider_width =
            (ui.available_width() - percent.size().x - ui.spacing().item_spacing.x).max(1.0);
        ui.add(egui::Slider::new(&mut rgba[3], 0..=255).show_value(false));
        ui.label(format!("{}%", u32::from(rgba[3]) * 100 / 255));
    });
    let (preview, _) = ui.allocate_exact_size(
        egui::vec2(width, ui.spacing().interact_size.y * 0.75),
        Sense::hover(),
    );
    checker(ui.painter(), preview);
    ui.painter()
        .rect_filled(preview, 4.0, ui_style::color(*rgba));
}

fn hsv_rgba(hsva: egui::ecolor::Hsva) -> [u8; 4] {
    let [r, g, b] = hsva.to_rgb();
    [r, g, b, hsva.a].map(|x| (x.clamp(0.0, 1.0) * 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn color_plane_hue_alpha_and_rgb_editing_preserve_channels() {
        let ctx = egui::Context::default();
        let mut rgba = [255, 0, 0, 128];
        let run = |color: &mut [u8; 4], events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500.0, 550.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    crate::ui_style::install(&ctx);
                    show(ui, color);
                },
            )
        };
        let mut out = run(&mut rgba, vec![]);
        out.textures_delta.clear();
        let plane = out.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Mesh(m) if m.vertices.len() > 100 => Some(m.calc_bounds()),
            _ => None,
        });
        assert!(
            plane.is_some(),
            "SV 平面需要细分网格保持正确饱和度/明度，不应使用失真的两三角插值"
        );
        let plane = plane.unwrap_or(Rect::NOTHING);
        out.drop_without_applying_deltas();
        let p = plane.center();
        for pressed in [true, false] {
            run(
                &mut rgba,
                vec![
                    egui::Event::PointerMoved(p),
                    egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
        assert_eq!(rgba[3], 128);
        assert!(rgba[0] > rgba[1] && rgba[1] == rgba[2]);
        assert!(
            (i32::from(rgba[0]) - 128).abs() < 3 && (i32::from(rgba[1]) - 64).abs() < 3,
            "中心应为半明度半饱和红色: {rgba:?}"
        );
    }
    #[test]
    fn rgb_values_can_be_edited_without_changing_transparency() {
        let ctx = egui::Context::default();
        let mut rgba = [128, 64, 32, 128];
        let run = |rgba: &mut [u8; 4], events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(500.0, 550.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    crate::ui_style::install(&ctx);
                    show(ui, rgba);
                },
            )
        };
        for _ in 0..2 {
            run(&mut rgba, vec![]).drop_without_applying_deltas();
        }
        let mut out = run(&mut rgba, vec![]);
        out.textures_delta.clear();
        let red = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == "128" => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .unwrap_or(egui::Pos2::ZERO);
        out.drop_without_applying_deltas();
        for pressed in [true, false] {
            run(
                &mut rgba,
                vec![
                    egui::Event::PointerMoved(red),
                    egui::Event::PointerButton {
                        pos: red,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .drop_without_applying_deltas();
        }
        let modifiers = egui::Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        run(
            &mut rgba,
            vec![
                egui::Event::ModifiersChanged(modifiers),
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                },
            ],
        )
        .drop_without_applying_deltas();
        run(
            &mut rgba,
            vec![
                egui::Event::ModifiersChanged(egui::Modifiers::NONE),
                egui::Event::Text("17".into()),
                egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        )
        .drop_without_applying_deltas();
        assert_eq!(rgba, [17, 64, 32, 128]);
    }
}
