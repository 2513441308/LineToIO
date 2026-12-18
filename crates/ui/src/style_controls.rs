//! 常用属性保持紧凑一致；字体和细分选项位于顶部更多菜单。
use super::property_context::PropertyKind;
use crate::ui_style;
use lineto_doc::{Style, TextAlign};

pub(super) fn show(ui: &mut egui::Ui, style: &mut Style, kind: PropertyKind) {
    if kind != PropertyKind::Text {
        color_row(ui, "描边", &mut style.stroke, false);
        ui.add_space(8.0);
        stroke_width(ui, style);
    }
    if kind == PropertyKind::Shape {
        ui.add_space(8.0);
        color_row(ui, "填充", &mut style.fill, true);
    }
    if kind == PropertyKind::Arrow {
        return;
    }
    ui.add_space(8.0);
    ui_style::section(ui, "文字大小");
    ui.horizontal(|ui| {
        ui.add_sized(
            [72.0, 32.0],
            egui::DragValue::new(&mut style.font_size)
                .range(8.0..=96.0)
                .speed(1.0)
                .suffix(" px"),
        );
        for size in [14.0, 24.0, 36.0] {
            if ui_style::button(
                ui,
                &format!("{size:.0}"),
                style.font_size == size,
                egui::vec2(40.0, 32.0),
            )
            .clicked()
            {
                style.font_size = size;
            }
        }
    });
    ui.add_space(4.0);
    ui_style::section(ui, "对齐");
    ui.horizontal(|ui| {
        for (value, label) in [
            (TextAlign::Left, "左"),
            (TextAlign::Center, "居中"),
            (TextAlign::Right, "右"),
        ] {
            if ui_style::button(ui, label, style.text_align == value, egui::vec2(66.0, 32.0))
                .clicked()
            {
                style.text_align = value;
            }
        }
    });
    ui.add_space(8.0);
    color_row(ui, "文字色", &mut style.text_color, false);
}

pub(super) fn stroke_width(ui: &mut egui::Ui, style: &mut Style) {
    ui_style::section(ui, "描边粗细");
    ui.horizontal(|ui| {
        for (width, label) in [(1.0, "细"), (1.5, "标准"), (3.0, "粗")] {
            if ui_style::button(
                ui,
                label,
                style.stroke_width == width,
                egui::vec2(66.0, 32.0),
            )
            .clicked()
            {
                style.stroke_width = width;
            }
        }
    });
}

fn color_row(ui: &mut egui::Ui, name: &str, rgba: &mut [u8; 4], allow_none: bool) {
    ui.push_id(name, |ui| {
        let (header, _) = ui.allocate_exact_size(
            egui::vec2(ui_style::PANEL_WIDTH, 18.0),
            egui::Sense::hover(),
        );
        let muted = ui_style::color(lineto_theme::Theme::light().palette.text_muted);
        ui.painter().text(
            header.left_center(),
            egui::Align2::LEFT_CENTER,
            name,
            ui_style::font(ui.ctx(), lineto_theme::Theme::light().typography.ui_size),
            muted,
        );
        let hex = if rgba[3] == 0 {
            "透明".into()
        } else {
            format!("#{:02X}{:02X}{:02X}", rgba[0], rgba[1], rgba[2])
        };
        ui.painter().text(
            header.right_center(),
            egui::Align2::RIGHT_CENTER,
            hex,
            ui_style::font(ui.ctx(), lineto_theme::Theme::light().typography.ui_small),
            muted,
        );
        ui.horizontal(|ui| {
            for (label, value) in [
                ("黑", [40, 40, 40, 255]),
                ("红", [210, 55, 55, 255]),
                ("蓝", [40, 100, 210, 255]),
                ("绿", [30, 135, 80, 255]),
                ("白", [255, 255, 255, 255]),
            ] {
                let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(28.0), egui::Sense::hover());
                let response = ui
                    .interact(r, ui.make_persistent_id(label), egui::Sense::click())
                    .on_hover_text(format!("{name} · {label}"));
                ui.painter()
                    .rect_filled(r.shrink(3.0), 5.0, ui_style::color(value));
                let selected = *rgba == value;
                ui.painter().rect_stroke(
                    r,
                    7.0,
                    egui::Stroke::new(
                        if selected { 2.0 } else { 1.0 },
                        ui_style::color(if selected {
                            lineto_theme::Theme::light().palette.brand
                        } else {
                            lineto_theme::Theme::light().palette.border
                        }),
                    ),
                    egui::StrokeKind::Inside,
                );
                if response.clicked() {
                    *rgba = value;
                }
            }
            crate::color_picker::swatch(ui, name, rgba);
        });
        if allow_none
            && ui_style::button(
                ui,
                "无填充",
                rgba[3] == 0,
                egui::vec2(ui_style::PANEL_WIDTH, 28.0),
            )
            .clicked()
        {
            rgba[3] = 0;
        }
    });
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use lineto_doc::FontFamily;
    #[test]
    fn actual_controls_choose_size_color_and_installed_font() {
        let ctx = egui::Context::default();
        let fonts = crate::fonts::install(&ctx).unwrap_or_default();
        assert!(fonts.contains(&FontFamily::Song));
        let mut style = Style::default();
        let run = |style: &mut Style, events| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(640.0, 600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(190.0);
                    show(ui, style, PropertyKind::Text);
                },
            )
        };
        let find = |out: &egui::FullOutput, text: &str| -> egui::Pos2 {
            out.shapes
                .iter()
                .filter_map(|c| match &c.shape {
                    egui::Shape::Text(t) if t.galley.text() == text => {
                        Some(t.pos + t.galley.rect.center().to_vec2())
                    }
                    _ => None,
                })
                .min_by(|a, b| a.y.total_cmp(&b.y))
                .unwrap_or(egui::pos2(-100.0, -100.0))
        };
        let click = |style: &mut Style, p: egui::Pos2| {
            for pressed in [true, false] {
                run(
                    style,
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
        };
        for _ in 0..2 {
            run(&mut style, vec![]).drop_without_applying_deltas();
        }
        let mut out = run(&mut style, vec![]);
        out.textures_delta.clear();
        let p = find(&out, "24");
        out.drop_without_applying_deltas();
        click(&mut style, p);
        assert_eq!(style.font_size, 24.0);
        let mut out = run(&mut style, vec![]);
        out.textures_delta.clear();
        let red = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Rect(r) if r.fill == egui::Color32::from_rgb(210, 55, 55) => {
                    Some(r.rect.center())
                }
                _ => None,
            })
            .unwrap_or(egui::pos2(-100.0, -100.0));
        assert!(
            !out.shapes
                .iter()
                .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="字体")),
            "字体选择必须移入更多菜单"
        );
        out.drop_without_applying_deltas();
        click(&mut style, red);
        assert_eq!(style.text_color, [210, 55, 55, 255]);
        assert_eq!(style.stroke, Style::default().stroke);
        assert_eq!(style.fill[3], 0);
    }
}
