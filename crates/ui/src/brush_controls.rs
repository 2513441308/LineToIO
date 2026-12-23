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
pub(super) const BOTTOM_PEN_WIDTH: f32 = 620.0;
pub(super) const BOTTOM_ERASER_WIDTH: f32 = 322.0;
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

fn advanced_id() -> egui::Id {
    egui::Id::new("brush_advanced_popup")
}

fn popup_ids() -> [egui::Id; 3] {
    [
        popup_id(),
        crate::color_picker::brush_swatch_id(STROKE_COLOR),
        crate::color_picker::brush_swatch_id(FILL_COLOR),
    ]
}

pub(crate) fn popup_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(advanced_id()).unwrap_or(false))
        || popup_ids()
            .into_iter()
            .any(|id| egui::Popup::is_id_open(ctx, id))
}

pub(super) fn close_popups(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<bool>(advanced_id()));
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
    controls::color_row_with_placement(
        ui,
        STROKE_COLOR,
        &mut style.stroke,
        false,
        &shortcuts.colors,
        placement,
    );
    opacity(ui, style);
    advanced_controls(ui, style, shortcuts, placement, allow_laser);
    paint_preview(ui, preview, style);
}

pub(super) fn bottom_pen(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    placement: ui_style::BrushPopup,
    allow_laser: bool,
) {
    let mut preview = egui::Rect::NOTHING;
    bottom_group(ui, 110.0, "笔型", |ui| {
        kind_picker(ui, style, allow_laser, Some(placement));
        preview = ui
            .allocate_exact_size(egui::vec2(ui.available_width(), 32.0), Sense::hover())
            .0;
    });
    bottom_group(ui, 146.0, "笔宽", |ui| {
        ui.spacing_mut().slider_width = 64.0;
        ui.add_sized(
            [ui.available_width(), ui_style::CONTROL_HEIGHT],
            egui::Slider::new(&mut style.stroke_width, PEN_WIDTH)
                .suffix(" 点")
                .max_decimals(1),
        );
        if style.brush.kind != BrushKind::Laser {
            controls::stroke_presets(ui, &mut style.stroke_width, &shortcuts.stroke_widths);
        }
    });
    controls::property_group(ui, 176.0, |ui| {
        controls::color_row_with_placement(
            ui,
            STROKE_COLOR,
            &mut style.stroke,
            false,
            &shortcuts.colors,
            Some(placement),
        );
    });
    bottom_group(ui, 100.0, "不透明度", |ui| {
        ui.spacing_mut().slider_width = 48.0;
        edit_opacity(&mut style.stroke[3], |alpha| {
            ui.add_sized(
                [ui.available_width(), ui_style::CONTROL_HEIGHT],
                egui::Slider::new(alpha, 0..=100).suffix("%"),
            )
            .changed()
        });
        if style.brush.kind != BrushKind::Laser {
            bottom_advanced(ui, style, shortcuts, placement);
        }
    });
    paint_preview(ui, preview, style);
}

fn bottom_group(ui: &mut egui::Ui, width: f32, label: &str, contents: impl FnOnce(&mut egui::Ui)) {
    controls::property_group(ui, width, |ui| {
        let theme = Theme::light();
        let (heading, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 18.0), Sense::hover());
        ui.painter().text(
            heading.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            ui_style::font(ui.ctx(), theme.typography.ui_small),
            ui_style::color(theme.palette.text_muted),
        );
        contents(ui);
    });
}

fn bottom_advanced(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    placement: ui_style::BrushPopup,
) {
    let ctx = ui.ctx().clone();
    let id = advanced_id();
    let fill_id = crate::color_picker::brush_swatch_id(FILL_COLOR);
    let was_open = ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    let button = ui_style::button(
        ui,
        "运笔与填充",
        was_open,
        egui::vec2(100.0, ui_style::CONTROL_HEIGHT),
    );
    if !ui.is_visible() {
        return;
    }
    let mut open = was_open;
    if !ui.is_rect_visible(button.rect) {
        open = false;
    } else if button.clicked() {
        open = !open;
        if open {
            close_popups(&ctx);
        }
    }
    let click_in_fill = egui::Popup::is_id_open(&ctx, fill_id)
        && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| {
            ctx.memory(|m| m.area_rect(fill_id))
                .is_some_and(|rect| rect.contains(pos))
        });
    let screen = ctx.content_rect();
    let (anchor, mut align, _) = placement.placement(button.rect, screen);
    let frame = ui_style::menu_frame();
    let gap = Theme::light().spacing.sm;
    let width = (screen.width() - frame.total_margin().sum().x - gap * 2.0).clamp(1.0, 226.0);
    if anchor.left() + width + frame.total_margin().sum().x > screen.right() - gap {
        align = egui::RectAlign::TOP_END;
    }
    let popup = egui::Popup::from_response(&button)
        .id(id)
        .open_bool(&mut open)
        .anchor(anchor)
        .align(align)
        .align_alternatives(&[])
        .gap(gap)
        .width(width)
        .frame(frame)
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
        .show(|ui| {
            ui.set_width(width);
            let panel = egui::Rect::from_min_size(ui.min_rect().min, egui::vec2(width, 0.0));
            let position = if panel.center().x > screen.center().x {
                BrushPanelPosition::Right
            } else {
                BrushPanelPosition::Left
            };
            egui::ScrollArea::vertical()
                .max_width(width)
                .min_scrolled_height(0.0)
                .max_height(
                    (anchor.top() - screen.top() - gap - frame.total_margin().sum().y).max(1.0),
                )
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                    ui.spacing_mut().interact_size.y = 24.0;
                    ui.set_width(width - ui_style::scroll_bar_width(ui.ctx()));
                    advanced_contents(
                        ui,
                        style,
                        shortcuts,
                        Some(ui_style::BrushPopup {
                            position,
                            panel,
                            above: Some(anchor.top()),
                        }),
                    );
                });
        });
    if was_open
        && ctx.input(|i| i.pointer.any_click())
        && popup.is_some_and(|popup| popup.response.clicked_elsewhere())
        && !click_in_fill
        && !egui::Popup::is_id_open(&ctx, fill_id)
    {
        open = false;
    }
    if !open {
        egui::Popup::close_id(&ctx, fill_id);
    }
    ctx.data_mut(|d| d.insert_temp(id, open));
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
    edit_opacity(&mut style.stroke[3], |alpha| {
        percent_slider(ui, "不透明度", alpha).changed()
    });
}

// 未操作时不将显示百分比写回，避免整数截断改变原始透明度。
fn edit_opacity(byte: &mut u8, edit: impl FnOnce(&mut u16) -> bool) {
    let mut percent = u16::from(*byte) * 100 / 255;
    if edit(&mut percent) {
        *byte = (percent.min(100) * 255 / 100) as u8;
    }
}

#[test]
fn opacity_preserves_bytes_until_edited() {
    for original in 0..=255u8 {
        let mut byte = original;
        edit_opacity(&mut byte, |_| false);
        assert_eq!(byte, original);
    }
    for (percent, expected) in [(0, 0), (1, 2), (50, 127), (99, 252), (100, 255)] {
        let mut byte = 127;
        edit_opacity(&mut byte, |shown| {
            assert_eq!(*shown, 49);
            *shown = percent;
            true
        });
        assert_eq!(byte, expected);
    }
}

fn advanced_controls(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    placement: Option<ui_style::BrushPopup>,
    collapsible: bool,
) {
    if style.brush.kind == BrushKind::Laser {
        return;
    }
    let mut contents = |ui: &mut egui::Ui| {
        ui_style::section(ui, "运笔");
        advanced_contents(ui, style, shortcuts, placement);
    };
    if collapsible {
        egui::CollapsingHeader::new("运笔与填充").show(ui, contents);
    } else {
        ui.add_space(8.0);
        contents(ui);
    }
}

fn advanced_contents(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    placement: Option<ui_style::BrushPopup>,
) {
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
    if !ui.is_visible() {
        return;
    }
    if !ui.is_rect_visible(response.rect) {
        egui::Popup::close_id(ui.ctx(), popup_id());
        return;
    }
    let screen = ui.ctx().content_rect();
    let frame = ui_style::menu_frame();
    let gap = theme.spacing.sm;
    let candidates = PEN_KINDS
        .iter()
        .filter(|(kind, _)| allow_laser || *kind != BrushKind::Laser);
    let side_align = if screen.bottom() - response.rect.top()
        >= ui_style::CONTROL_HEIGHT * candidates.clone().count() as f32
            + frame.total_margin().sum().y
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

pub(super) fn eraser(ui: &mut egui::Ui, radius: &mut f32, bottom: bool) {
    if bottom {
        bottom_group(ui, 112.0, "擦除范围", |ui| eraser_presets(ui, radius));
        bottom_group(ui, 100.0, "半径", |ui| {
            ui.spacing_mut().slider_width = 48.0;
            ui.add(
                egui::Slider::new(radius, brush::MIN_ERASER_RADIUS..=brush::MAX_ERASER_RADIUS)
                    .suffix(" 点")
                    .max_decimals(1),
            );
        });
        bottom_group(ui, 50.0, "预览", |ui| {
            eraser_preview(ui, *radius, 50.0, ui_style::CONTROL_HEIGHT);
        });
        return;
    }
    eraser_presets(ui, radius);
    slider(
        ui,
        "半径",
        radius,
        brush::MIN_ERASER_RADIUS..=brush::MAX_ERASER_RADIUS,
        " 点",
    );
    eraser_preview(ui, *radius, ui.available_width(), 42.0);
}

fn eraser_presets(ui: &mut egui::Ui, radius: &mut f32) {
    options(
        ui,
        radius,
        &[
            (5.0, "小"),
            (brush::DEFAULT_ERASER_RADIUS, "标准"),
            (24.0, "大"),
        ],
    );
}

fn eraser_preview(ui: &mut egui::Ui, radius: f32, width: f32, height: f32) {
    let (preview, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let palette = Theme::light().palette;
    let painter = ui
        .painter()
        .with_clip_rect(preview.intersect(ui.clip_rect()));
    painter.rect_filled(preview, 8.0, ui_style::color(palette.background));
    let scale = (preview.size().min_elem() / 2.0 - 5.0) / brush::MAX_ERASER_RADIUS;
    painter.circle_stroke(
        preview.center(),
        radius * scale,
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
        return ui
            .scope(|ui| {
                ui.spacing_mut().interact_size.y = 24.0;
                ui.spacing_mut().slider_width =
                    (ui.available_width() - value_width - ui.spacing().item_spacing.x).max(1.0);
                ui.add(slider)
            })
            .inner;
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
