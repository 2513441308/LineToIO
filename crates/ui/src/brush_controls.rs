use super::controls;
use crate::{brush, ui_style};
use egui::{Sense, Vec2};
use lineto_doc::{BrushFill, BrushKind, Style};
use lineto_geom::Point;
use lineto_io::settings::ShortcutPresets;
use lineto_theme::Theme;

const PEN_WIDTH: std::ops::RangeInclusive<f32> = 0.5..=32.0;

pub(super) fn pen(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    allow_laser: bool,
) {
    let (preview, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.0), Sense::hover());
    ui.add_space(8.0);
    ui_style::section(ui, "笔型");
    let first = [
        (BrushKind::Ballpoint, "圆珠笔"),
        (BrushKind::Fountain, "钢笔"),
        (BrushKind::Highlighter, "荧光笔"),
    ];
    let last = [(BrushKind::Crayon, "蜡笔"), (BrushKind::Laser, "激光笔")];
    for row in [&first[..], &last[..if allow_laser { 2 } else { 1 }]] {
        let mut kind = style.brush.kind;
        options(ui, &mut kind, row);
        if kind != style.brush.kind {
            select_kind(style, kind);
        }
    }
    let laser = style.brush.kind == BrushKind::Laser;
    ui.add_space(8.0);
    ui_style::section(ui, "笔宽");
    if !laser {
        controls::stroke_presets(ui, &mut style.stroke_width, &shortcuts.stroke_widths);
    }
    slider(ui, "精细调节", &mut style.stroke_width, PEN_WIDTH, " 点");
    ui.add_space(8.0);
    controls::color_row(ui, "笔迹颜色", &mut style.stroke, false, &shortcuts.colors);
    let mut alpha = u16::from(style.stroke[3]) * 100 / 255;
    if percent_slider(ui, "不透明度", &mut alpha).changed() {
        style.stroke[3] = (alpha * 255 / 100) as u8;
    }
    if !laser {
        ui.add_space(8.0);
        ui_style::section(ui, "运笔");
        percent_slider(ui, "平滑度", &mut style.brush.smoothing);
        if style.brush.kind != BrushKind::Highlighter {
            percent_slider(ui, "模拟压感", &mut style.brush.pressure);
        }
        ui.add_space(8.0);
        ui_style::section(ui, "闭合填充");
        let fill_was_disabled = style.brush.fill == BrushFill::None;
        options(
            ui,
            &mut style.brush.fill,
            &[
                (BrushFill::None, "无填充"),
                (BrushFill::Solid, "纯色"),
                (BrushFill::Hatch, "斜线"),
            ],
        );
        if style.brush.fill != BrushFill::None {
            if fill_was_disabled && style.fill == Style::default().fill {
                style.fill = [style.stroke[0], style.stroke[1], style.stroke[2], 120];
            }
            controls::color_row(ui, "填充色", &mut style.fill, false, &shortcuts.colors);
        }
    }
    draw_preview(ui, preview, style);
}

fn select_kind(style: &mut Style, kind: BrushKind) {
    let old_kind = style.brush.kind;
    style.brush.kind = kind;
    let (width, opacity, smooth, pressure) = match kind {
        BrushKind::Ballpoint => (2.0, 255, 48, 25),
        BrushKind::Fountain => (3.5, 255, 62, 95),
        BrushKind::Highlighter => (15.0, 92, 65, 0),
        BrushKind::Crayon => (7.0, 222, 32, 55),
        BrushKind::Laser => (3.0, 255, 58, 0),
    };
    style.stroke_width = width;
    style.brush.smoothing = smooth;
    style.brush.pressure = pressure;
    match kind {
        BrushKind::Laser => style.stroke[..3].copy_from_slice(&[240, 53, 71]),
        BrushKind::Highlighter => style.stroke[..3].copy_from_slice(&[237, 162, 13]),
        _ if matches!(old_kind, BrushKind::Laser | BrushKind::Highlighter) => {
            style.stroke[..3].copy_from_slice(&Style::default().stroke[..3]);
        }
        _ => {}
    }
    style.stroke[3] = opacity;
}

fn draw_preview(ui: &egui::Ui, rect: egui::Rect, style: &Style) {
    let theme = Theme::light();
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, 8.0, ui_style::color(theme.palette.background));
    let closed = style.brush.fill != BrushFill::None && style.brush.kind != BrushKind::Laser;
    let points: &[(f64, f64)] = if closed {
        &[
            (18., 32.),
            (37., 16.),
            (63., 13.),
            (96., 23.),
            (111., 39.),
            (86., 46.),
            (43., 47.),
            (18., 32.),
        ]
    } else {
        &[
            (13., 37.),
            (24., 38.),
            (35., 33.),
            (46., 22.),
            (51., 19.),
            (55., 19.),
            (59., 21.),
            (63., 24.),
            (68., 28.),
            (75., 35.),
            (83., 38.),
            (97., 28.),
            (116., 21.),
        ]
    };
    let points: Vec<_> = points.iter().map(|&(x, y)| Point::new(x, y)).collect();
    let scale = (rect.width() / 138.0).min(1.5);
    let to_screen = |p: &Point| {
        egui::pos2(
            rect.center().x + (p.x as f32 - 65.0) * scale,
            rect.top() + p.y as f32,
        )
    };
    brush::paint(&painter, &points, to_screen, style, 1.0, 1.0);
}

pub(super) fn eraser(ui: &mut egui::Ui, radius: &mut f32) {
    ui_style::section(ui, "擦除范围");
    options(
        ui,
        radius,
        &[
            (5.0, "小"),
            (brush::DEFAULT_ERASER_RADIUS, "标准"),
            (24.0, "大"),
        ],
    );
    slider(
        ui,
        "半径",
        radius,
        brush::MIN_ERASER_RADIUS..=brush::MAX_ERASER_RADIUS,
        " 点",
    );
    ui.add_space(8.0);
    let (preview, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 108.0), Sense::hover());
    let palette = Theme::light().palette;
    let painter = ui
        .painter()
        .with_clip_rect(preview.intersect(ui.clip_rect()));
    painter.rect_filled(preview, 8.0, ui_style::color(palette.background));
    painter.circle_stroke(
        preview.center(),
        *radius,
        egui::Stroke::new(1.0, ui_style::color(palette.on_surface)),
    );
    painter.circle_filled(preview.center(), 1.0, ui_style::color(palette.on_surface));
}

fn slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) {
    slider_row(
        ui,
        label,
        egui::Slider::new(value, range)
            .suffix(suffix)
            .max_decimals(1),
    );
}

fn percent_slider<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut T,
) -> egui::Response {
    slider_row(
        ui,
        label,
        egui::Slider::new(value, T::from_f64(0.0)..=T::from_f64(100.0)).suffix("%"),
    )
}

fn slider_row(ui: &mut egui::Ui, label: &str, slider: egui::Slider<'_>) -> egui::Response {
    ui.horizontal(|ui| {
        let font_size = Theme::light().typography.ui_size;
        ui.add_sized(
            [font_size * 4.0, ui_style::CONTROL_HEIGHT],
            egui::Label::new(egui::RichText::new(label).size(font_size)).truncate(),
        );
        let value_width = font_size * 4.0;
        ui.spacing_mut().slider_width =
            (ui.available_width() - value_width - ui.spacing().item_spacing.x).max(1.0);
        ui.add(slider)
    })
    .inner
}

fn options<T: Copy + PartialEq>(ui: &mut egui::Ui, current: &mut T, options: &[(T, &str)]) {
    ui.horizontal(|ui| {
        let size = Vec2::new(
            ui_style::column_width(ui, options.len()),
            ui_style::CONTROL_HEIGHT,
        );
        for &(value, label) in options {
            if ui_style::button(ui, label, *current == value, size).clicked() {
                *current = value;
            }
        }
    });
}
