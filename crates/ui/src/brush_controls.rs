use super::controls;
use crate::{brush, ui_style};
use egui::{Sense, Vec2};
use lineto_doc::{BrushFill, BrushKind, Style};
use lineto_geom::Point;
use lineto_io::settings::{BrushPanelPosition, ShortcutPresets};
use lineto_theme::Theme;

const PEN_WIDTH: std::ops::RangeInclusive<f32> = 0.5..=32.0;
const STROKE_COLOR: &str = "笔迹颜色";
const FILL_COLOR: &str = "填充色";
const PEN_KINDS: [(BrushKind, &str); 5] = [
    (BrushKind::Ballpoint, "圆珠笔"),
    (BrushKind::Fountain, "钢笔"),
    (BrushKind::Highlighter, "荧光笔"),
    (BrushKind::Crayon, "蜡笔"),
    (BrushKind::Laser, "激光笔"),
];

pub(crate) fn popup_id() -> egui::Id {
    egui::Id::new("brush_kind_popup")
}

fn popup_ids() -> [egui::Id; 3] {
    [
        popup_id(),
        crate::color_picker::brush_swatch_id(STROKE_COLOR),
        crate::color_picker::brush_swatch_id(FILL_COLOR),
    ]
}

pub(crate) fn popup_open(ctx: &egui::Context) -> bool {
    popup_ids()
        .into_iter()
        .any(|id| egui::Popup::is_id_open(ctx, id))
}

pub(super) fn close_popups(ctx: &egui::Context) {
    for id in popup_ids() {
        egui::Popup::close_id(ctx, id);
    }
}

pub(super) fn pen(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    allow_laser: bool,
    placement: Option<ui_style::BrushPopup>,
) {
    let preview = kind_and_preview(ui, style, allow_laser, placement);
    width_controls(ui, style, shortcuts);
    ui.add_space(8.0);
    controls::color_row_with_placement(
        ui,
        STROKE_COLOR,
        &mut style.stroke,
        false,
        &shortcuts.colors,
        placement,
    );
    opacity(ui, style);
    advanced_controls(ui, style, shortcuts, placement);
    paint_preview(ui, preview, style);
}

pub(super) fn bottom_pen(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    placement: ui_style::BrushPopup,
) {
    let placement = Some(placement);
    let mut preview = egui::Rect::NOTHING;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = Theme::light().spacing.md;
        ui.vertical(|ui| {
            ui.set_width(128.0);
            preview = kind_and_preview(ui, style, true, placement);
        });
        ui.vertical(|ui| {
            ui.set_width(132.0);
            width_controls(ui, style, shortcuts);
        });
        ui.vertical(|ui| {
            ui.set_width(194.0);
            controls::color_row_with_placement(
                ui,
                STROKE_COLOR,
                &mut style.stroke,
                false,
                &shortcuts.colors,
                placement,
            );
            opacity(ui, style);
        });
        ui.vertical(|ui| {
            ui.set_width(240.0);
            advanced_controls(ui, style, shortcuts, placement);
        });
    });
    paint_preview(ui, preview, style);
}

fn kind_and_preview(
    ui: &mut egui::Ui,
    style: &mut Style,
    allow_laser: bool,
    placement: Option<ui_style::BrushPopup>,
) -> egui::Rect {
    kind_picker(ui, style, allow_laser, placement);
    ui.add_space(4.0);
    ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover())
        .0
}

fn paint_preview(ui: &egui::Ui, preview: egui::Rect, style: &Style) {
    ui.painter().rect_filled(
        preview,
        6.0,
        ui_style::color(Theme::light().palette.background),
    );
    draw_preview(ui.painter(), preview, style);
}

fn width_controls(ui: &mut egui::Ui, style: &mut Style, shortcuts: &ShortcutPresets) {
    slider(ui, "笔宽", &mut style.stroke_width, PEN_WIDTH, " 点");
    if style.brush.kind != BrushKind::Laser {
        controls::stroke_presets(ui, &mut style.stroke_width, &shortcuts.stroke_widths);
    }
}

fn opacity(ui: &mut egui::Ui, style: &mut Style) {
    let mut alpha = u16::from(style.stroke[3]) * 100 / 255;
    if percent_slider(ui, "不透明度", &mut alpha).changed() {
        style.stroke[3] = (alpha * 255 / 100) as u8;
    }
}

fn advanced_controls(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    placement: Option<ui_style::BrushPopup>,
) {
    if style.brush.kind == BrushKind::Laser {
        return;
    }
    let mut contents = |ui: &mut egui::Ui| {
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
            controls::color_row_with_placement(
                ui,
                FILL_COLOR,
                &mut style.fill,
                false,
                &shortcuts.colors,
                placement,
            );
        }
    };
    if placement.is_some() {
        egui::CollapsingHeader::new("运笔与填充").show(ui, contents);
    } else {
        ui.add_space(8.0);
        contents(ui);
    }
}

fn kind_picker(
    ui: &mut egui::Ui,
    style: &mut Style,
    allow_laser: bool,
    placement: Option<ui_style::BrushPopup>,
) {
    let current = style.brush.kind;
    let label = PEN_KINDS
        .iter()
        .find(|(kind, _)| *kind == current)
        .map_or("圆珠笔", |entry| entry.1);
    let theme = Theme::light();
    let response = ui_style::menu_item_with(
        ui,
        |painter, center, color| crate::ui_icons::ToolbarIcon::Pen.paint(painter, center, color),
        label,
        Some(match placement.map(|p| p.position) {
            Some(BrushPanelPosition::Right) => "‹",
            Some(BrushPanelPosition::Bottom) => "⌃",
            _ if ui.available_width() < 132.0 => "",
            _ => "›",
        }),
        true,
        egui::Popup::is_id_open(ui.ctx(), popup_id()),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::ComboBox,
            ui.is_enabled(),
            format!("笔型：{label}"),
        )
    });
    if !ui.is_rect_visible(response.rect) {
        egui::Popup::close_id(ui.ctx(), popup_id());
        return;
    }
    let screen = ui.ctx().content_rect();
    let frame = ui_style::menu_frame();
    let gap = theme.spacing.sm;
    let candidates = &PEN_KINDS[..if allow_laser { 5 } else { 4 }];
    let side_align = if screen.bottom() - response.rect.top()
        >= ui_style::CONTROL_HEIGHT * candidates.len() as f32 + frame.total_margin().sum().y
    {
        egui::RectAlign::RIGHT_START
    } else {
        egui::RectAlign::RIGHT_END
    };
    let (anchor, align, available) = placement.map_or_else(
        || {
            let padding =
                ui_style::frame().total_margin().right + ui_style::scroll_bar_width(ui.ctx());
            let anchor = response.rect.translate(egui::vec2(padding, 0.0));
            (anchor, side_align, screen.right() - anchor.right())
        },
        |placement| placement.placement(response.rect, screen),
    );
    let width = (available - gap - frame.total_margin().sum().x).clamp(1.0, 152.0);
    let selection = egui::Popup::from_toggle_button_response(&response)
        .id(popup_id())
        .anchor(anchor)
        .align(align)
        .align_alternatives(&[])
        .gap(gap)
        .frame(frame)
        .width(width)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(width);
            let mut selected = None;
            for &(kind, label) in candidates {
                let mut sample = Style::default();
                select_kind(&mut sample, kind);
                let row = ui_style::menu_item_with(
                    ui,
                    |painter, center, _| {
                        let rect = egui::Rect::from_center_size(center, egui::vec2(20.0, 20.0));
                        draw_preview(painter, rect, &sample);
                    },
                    label,
                    (current == kind).then_some("✓"),
                    true,
                    current == kind,
                );
                if row.clicked() {
                    selected = Some(kind);
                }
            }
            selected
        })
        .and_then(|popup| popup.inner);
    if let Some(kind) = selection {
        if kind != current {
            select_kind(style, kind);
        }
        egui::Popup::close_id(ui.ctx(), popup_id());
    }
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

fn draw_preview(painter: &egui::Painter, rect: egui::Rect, style: &Style) {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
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
    let scale = (rect.width() / 126.0).min(1.35);
    let height_scale = (rect.height() / 60.0).min(1.0);
    let to_screen = |p: &Point| {
        egui::pos2(
            rect.center().x + (p.x as f32 - 65.0) * scale,
            rect.center().y + (p.y as f32 - 30.0) * height_scale,
        )
    };
    brush::paint(&painter, &points, to_screen, style, scale.min(1.0), 1.0);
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
    let font_size = Theme::light().typography.ui_size;
    let value_width = font_size * 4.0;
    if ui.available_width() < 164.0 {
        ui.label(egui::RichText::new(label).size(font_size));
        ui.spacing_mut().slider_width =
            (ui.available_width() - value_width - ui.spacing().item_spacing.x).max(1.0);
        return ui.add(slider);
    }
    ui.horizontal(|ui| {
        ui.add_sized(
            [font_size * 4.0, ui_style::CONTROL_HEIGHT],
            egui::Label::new(egui::RichText::new(label).size(font_size)).truncate(),
        );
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
