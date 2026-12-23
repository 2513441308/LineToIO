//! 常用属性保持紧凑一致；字体以所见即所得的一行渲染在选择器里。
use crate::ui_style;
use lineto_doc::{ArrowHead, FontFamily, FontWeight, StrokeStyle, Style, TextAlign, TextStyle};
use lineto_io::settings::{DEFAULT_STROKE_SHORTCUTS, FONT_RANGE, ShortcutPresets};

/// 面板常驻字体行与预览列表的横向内边距。
const ROW_PAD: f32 = 8.0;
/// 底部卡片将每组属性排成一列，侧栏依次纵向排列。
pub(super) fn property_group<R>(
    ui: &mut egui::Ui,
    width: f32,
    contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    if ui.layout().is_horizontal() {
        let width = width.min(ui.max_rect().width());
        ui.allocate_ui_with_layout(
            egui::vec2(width, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.set_width(width);
                contents(ui)
            },
        )
        .inner
    } else {
        if ui.min_rect().height() > 0.0 {
            ui.add_space(8.0);
        }
        contents(ui)
    }
}

pub(super) fn shape(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    placement: ui_style::BrushPopup,
) {
    property_group(ui, 182.0, |ui| {
        color_row_with_placement(
            ui,
            "描边",
            &mut style.stroke,
            false,
            &shortcuts.colors,
            Some(placement),
        )
    });
    property_group(ui, 156.0, |ui| {
        stroke_width(ui, style, &shortcuts.stroke_widths)
    });
    property_group(ui, 182.0, |ui| {
        color_row_with_placement(
            ui,
            "填充",
            &mut style.fill,
            true,
            &shortcuts.colors,
            Some(placement),
        )
    });
}

pub(super) fn arrow(
    ui: &mut egui::Ui,
    style: &mut Style,
    shortcuts: &ShortcutPresets,
    placement: ui_style::BrushPopup,
) {
    property_group(ui, 194.0, |ui| {
        color_row_with_placement(
            ui,
            "描边",
            &mut style.stroke,
            false,
            &shortcuts.colors,
            Some(placement),
        )
    });
    property_group(ui, 172.0, |ui| {
        stroke_width(ui, style, &shortcuts.stroke_widths)
    });
    property_group(ui, 220.0, |ui| {
        arrow_head_buttons(ui, style);
        ui.add_space(8.0);
        stroke_style_buttons(ui, style);
    });
}

pub(super) fn text(
    ui: &mut egui::Ui,
    style: &mut Style,
    fonts: &crate::fonts::FontChoices,
    shortcuts: &ShortcutPresets,
    loader: Option<&crate::fonts::FontLoader>,
    requested: &mut Option<FontFamily>,
    mut selection_style: Option<&mut TextStyle>,
    placement: Option<ui_style::BrushPopup>,
) {
    property_group(ui, 218.0, |ui| {
        font_picker(
            ui,
            style,
            fonts,
            loader,
            requested,
            selection_style.as_deref_mut(),
            placement,
        );
        ui.add_space(8.0);
        ui_style::section(ui, "字重");
        ui.horizontal(|ui| {
            font_weight_buttons(ui, style, selection_style.as_deref_mut());
        });
        ui.add_space(8.0);
        ui_style::section(ui, "文字大小");
        let mut size = selection_style
            .as_deref()
            .and_then(|s| s.font_size)
            .unwrap_or(style.font_size);
        let original_size = size;
        let field_width = ui.spacing().interact_size.x * 2.0;
        let inline = ui.available_width()
            >= field_width + 3.0 * (ui.spacing().interact_size.x + ui.spacing().item_spacing.x);
        let mut options = shortcuts.font_sizes.chunks(3);
        ui.horizontal(|ui| {
            ui.add_sized(
                [
                    field_width.min(ui.available_width()),
                    ui_style::CONTROL_HEIGHT,
                ],
                egui::DragValue::new(&mut size)
                    .range(FONT_RANGE)
                    .speed(1.0)
                    .suffix(" px"),
            );
            if inline && let Some(first) = options.next() {
                font_size_options(ui, &mut size, first);
            }
        });
        for row in options {
            ui.horizontal(|ui| font_size_options(ui, &mut size, row));
        }
        if size != original_size {
            if let Some(selection) = selection_style.as_deref_mut() {
                selection.font_size = Some(size);
            } else {
                style.font_size = size;
            }
        }
    });
    property_group(ui, 216.0, |ui| {
        use crate::ui_icons::Icon;
        use lineto_doc::VerticalAlign;
        ui_style::section(ui, "文本对齐");
        ui.horizontal(|ui| {
            let size = egui::vec2(ui_style::column_width(ui, 3), ui_style::CONTROL_HEIGHT);
            for (value, label, align) in [
                (TextAlign::Left, "左对齐", egui::Align::Min),
                (TextAlign::Center, "水平居中", egui::Align::Center),
                (TextAlign::Right, "右对齐", egui::Align::Max),
            ] {
                if ui_style::property_button(
                    ui,
                    label,
                    style.text_align == value,
                    size,
                    Some(Icon::AlignText(align)),
                )
                .clicked()
                {
                    style.text_align = value;
                }
            }
        });
        ui.horizontal(|ui| {
            let size = egui::vec2(ui_style::column_width(ui, 3), ui_style::CONTROL_HEIGHT);
            for (value, label, align) in [
                (VerticalAlign::Top, "顶部对齐", egui::Align::Min),
                (VerticalAlign::Center, "垂直居中", egui::Align::Center),
                (VerticalAlign::Bottom, "底部对齐", egui::Align::Max),
            ] {
                if ui_style::property_button(
                    ui,
                    label,
                    style.vertical_align == value,
                    size,
                    Some(Icon::AlignVertical(align)),
                )
                .clicked()
                {
                    style.vertical_align = value;
                }
            }
        });
    });
    property_group(ui, 194.0, |ui| {
        color_row_with_placement(
            ui,
            "文字色",
            &mut style.text_color,
            false,
            &shortcuts.colors,
            placement,
        )
    });
}

pub(super) fn corner_radius(ui: &mut egui::Ui, style: &mut Style) {
    ui_style::section(ui, "圆角");
    ui.horizontal(|ui| {
        let size = egui::vec2(ui_style::column_width(ui, 3), ui_style::CONTROL_HEIGHT);
        for radius in [0., 8., 16.] {
            if ui_style::button(
                ui,
                &format!("{radius} px"),
                style.corner_radius == radius,
                size,
            )
            .clicked()
            {
                style.corner_radius = radius;
            }
        }
    });
}

pub(super) fn layers(ui: &mut egui::Ui, index: usize, top: usize) -> Option<usize> {
    ui_style::section(ui, "图层");
    ui.horizontal(|ui| {
        let size = egui::vec2(ui_style::column_width(ui, 4), ui_style::CONTROL_HEIGHT);
        let mut target = None;
        for (label, to, up, edge) in [
            ("置于底层", 0, false, true),
            ("下移一层", index.saturating_sub(1), false, false),
            ("上移一层", (index + 1).min(top), true, false),
            ("置于顶层", top, true, true),
        ] {
            let icon = crate::ui_icons::Icon::Layer { up, edge };
            let clicked = ui
                .add_enabled_ui(to != index, |ui| {
                    ui_style::property_button(ui, label, false, size, Some(icon)).clicked()
                })
                .inner;
            if clicked {
                target = Some(to);
            }
        }
        target
    })
    .inner
}

fn font_size_options(ui: &mut egui::Ui, current: &mut f32, options: &[f32]) {
    let width = ui_style::column_width(ui, options.len());
    for &size in options {
        if ui_style::button(
            ui,
            &size.to_string(),
            *current == size,
            egui::vec2(width, ui_style::CONTROL_HEIGHT),
        )
        .clicked()
        {
            *current = size;
        }
    }
}

fn stroke_width(ui: &mut egui::Ui, style: &mut Style, options: &[f32]) {
    ui_style::section(ui, "描边粗细");
    if options.is_empty() {
        ui.add(
            egui::DragValue::new(&mut style.stroke_width)
                .range(lineto_io::settings::STROKE_RANGE)
                .speed(0.1),
        );
    }
    stroke_presets(ui, &mut style.stroke_width, options);
}

pub(super) fn stroke_presets(ui: &mut egui::Ui, current: &mut f32, options: &[f32]) {
    for row in options.chunks(3) {
        ui.horizontal(|ui| {
            let width = ui_style::column_width(ui, row.len());
            for &value in row {
                let label = match DEFAULT_STROKE_SHORTCUTS
                    .iter()
                    .position(|&default| default == value)
                {
                    Some(0) => "细".to_owned(),
                    Some(1) => "标准".to_owned(),
                    Some(2) => "粗".to_owned(),
                    _ => value.to_string(),
                };
                if ui_style::button(
                    ui,
                    &label,
                    *current == value,
                    egui::vec2(width, ui_style::CONTROL_HEIGHT),
                )
                .clicked()
                {
                    *current = value;
                }
            }
        });
    }
}

fn arrow_head_buttons(ui: &mut egui::Ui, style: &mut Style) {
    ui_style::section(ui, "箭头样式");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let options = [
            (ArrowHead::None, "无头"),
            (ArrowHead::End, "有头"),
            (ArrowHead::Both, "双头"),
        ];
        let width = ui_style::column_width(ui, options.len());
        for (head, label) in options {
            if ui_style::button(
                ui,
                label,
                style.arrow_head == head,
                egui::vec2(width, ui_style::CONTROL_HEIGHT),
            )
            .clicked()
            {
                style.arrow_head = head;
            }
        }
    });
}

fn stroke_style_buttons(ui: &mut egui::Ui, style: &mut Style) {
    ui_style::section(ui, "线型");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let options = [
            (StrokeStyle::Solid, "实线"),
            (StrokeStyle::Dashed, "虚线"),
            (StrokeStyle::Dotted, "点线"),
        ];
        let width = ui_style::column_width(ui, options.len());
        for (kind, label) in options {
            if ui_style::button(
                ui,
                label,
                style.stroke_style == kind,
                egui::vec2(width, ui_style::CONTROL_HEIGHT),
            )
            .clicked()
            {
                style.stroke_style = kind;
            }
        }
    });
}

/// 字体选择：常驻一行显示当前字体（用该字体本身渲染），点开是带预览的候选列表。
///
/// 已加载的候选用自身字形预览，未加载时用基础字形。点选后才请求加载。
fn font_picker(
    ui: &mut egui::Ui,
    style: &mut Style,
    fonts: &crate::fonts::FontChoices,
    loader: Option<&crate::fonts::FontLoader>,
    requested: &mut Option<FontFamily>,
    selection_style: Option<&mut TextStyle>,
    placement: Option<ui_style::BrushPopup>,
) {
    ui_style::section(ui, "字体");
    let t = lineto_theme::Theme::light();
    let width = ui.available_width().max(1.0);
    // 界面文字固定用 UI 字号：文档字号可能到 96，照搬会把字体名撑破面板。
    let ink = ui_style::color(t.palette.on_surface);
    let ui_size = t.typography.ui_size;
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, ui_style::CONTROL_HEIGHT),
        egui::Sense::click(),
    );
    ui.painter()
        .rect_filled(rect, 6., ui_style::color(t.palette.surface_mid));
    if response.hovered() || response.is_pointer_button_down_on() {
        ui.painter().rect_filled(
            rect,
            6.0,
            ui_style::color(if response.is_pointer_button_down_on() {
                t.palette.surface_high
            } else {
                t.palette.surface_mid
            }),
        );
    }
    let current = selection_style
        .as_deref()
        .and_then(|s| s.font_family.as_ref())
        .unwrap_or(&style.font_family);
    let weight = selection_style
        .as_deref()
        .and_then(|s| s.font_weight)
        .unwrap_or(style.font_weight);
    let status = loader.and_then(|loader| loader.status(current));
    let trailing = font_note(ui, rect.shrink2(egui::vec2(16., 0.)), false, status);
    let current_label = crate::fonts::current_label(ui.ctx(), current);
    let (preview_family, preview_weight) = crate::fonts::name_preview(ui.ctx(), current, weight);
    let galley = truncate_to_width(
        ui.painter(),
        &current_label,
        preview_family,
        preview_weight,
        ui_size,
        ink,
        rect.width() - 32.0 - trailing,
    );
    let pos = egui::pos2(
        rect.left() + ROW_PAD,
        rect.center().y - galley.size().y / 2.0,
    );
    crate::fonts::UiText::paint(
        ui.painter(),
        pos,
        galley,
        preview_family,
        preview_weight,
        ui_size,
        ink,
    );
    let arrow = rect.right_center() - egui::vec2(12.0, 0.0);
    ui.painter().add(egui::Shape::line(
        vec![
            arrow + egui::vec2(-3.5, -2.0),
            arrow + egui::vec2(0.0, 1.5),
            arrow + egui::vec2(3.5, -2.0),
        ],
        egui::Stroke::new(1.5, ui_style::color(t.palette.text_muted)),
    ));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::ComboBox,
            ui.is_enabled(),
            format!("字体：{current_label}"),
        )
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    let response = if let Some(warning) = loader.and_then(|loader| loader.warning.as_deref()) {
        response.on_hover_text(warning)
    } else {
        response
    };
    let popup_id = super::font_popup_id();
    let search_id = popup_id.with("search");
    let screen = ui.ctx().content_rect();
    let frame = ui_style::menu_frame();
    let margin = frame.total_margin();
    if !ui.is_visible() {
        return;
    }
    if !ui.is_rect_visible(rect) {
        egui::Popup::close_id(ui.ctx(), popup_id);
        return;
    }
    let gap = t.spacing.sm;
    let (anchor, align, space) = placement.map_or_else(
        || {
            let anchor = rect.translate(egui::vec2(
                ui_style::frame().total_margin().right + ui_style::scroll_bar_width(ui.ctx()),
                0.0,
            ));
            (
                anchor,
                egui::RectAlign::RIGHT_START,
                screen.right() - anchor.right(),
            )
        },
        |placement| placement.placement(rect, screen),
    );
    let popup_width = (space - gap * 2.0 - margin.sum().x).clamp(120.0, 240.0);
    let available = if align == egui::RectAlign::TOP_START {
        anchor.top() - screen.top()
    } else if align == egui::RectAlign::RIGHT_END || align == egui::RectAlign::LEFT_END {
        anchor.bottom() - screen.top()
    } else {
        screen.bottom() - anchor.top()
    };
    let just_opened = response.clicked() && !egui::Popup::is_id_open(ui.ctx(), popup_id);
    let mut choice = None;
    egui::Popup::from_toggle_button_response(&response)
        .id(popup_id)
        .anchor(anchor)
        .align(align)
        .align_alternatives(&[])
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .gap(gap)
        .frame(frame)
        .width(popup_width)
        .show(|ui| {
            ui.set_width(popup_width);
            ui.spacing_mut().item_spacing.y = 2.;
            let mut query = if just_opened {
                String::new()
            } else {
                ui.data(|d| d.get_temp::<String>(search_id))
                    .unwrap_or_default()
            };
            let search = egui::Frame::NONE
                .fill(ui_style::color(t.palette.surface_mid))
                .corner_radius(6)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (icon, _) =
                            ui.allocate_exact_size(egui::vec2(16., 24.), egui::Sense::hover());
                        crate::ui_icons::Icon::Search.paint(
                            ui.painter(),
                            icon.center(),
                            ui_style::color(t.palette.text_muted),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut query)
                                .id(search_id)
                                .hint_text("搜索字体")
                                .desired_width(ui.available_width())
                                .frame(egui::Frame::NONE),
                        )
                    })
                    .inner
                })
                .inner;
            if just_opened {
                search.request_focus();
            }
            let reset_scroll = just_opened || search.changed();
            let filter = query.trim().to_lowercase();
            ui.data_mut(|d| d.insert_temp(search_id, query));
            ui.add_space(4.);
            let candidates: Vec<_> = fonts
                .bundled
                .iter()
                .map(|f| (f, false))
                .chain(fonts.system.iter().map(|f| (f, true)))
                .filter(|(f, _)| {
                    filter.is_empty() || crate::fonts::label(f).to_lowercase().contains(&filter)
                })
                .collect();
            let header_height = ui.cursor().top() - ui.min_rect().top();
            let list_height =
                (available - margin.top - margin.bottom - header_height - t.spacing.sm)
                    .clamp(ui_style::CONTROL_HEIGHT, 272.0);
            let mut scroll = egui::ScrollArea::vertical()
                .id_salt("font_candidates")
                .max_height(list_height)
                .auto_shrink([false, true])
                .animated(false);
            if reset_scroll {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            let list = scroll.show_rows(
                ui,
                ui_style::CONTROL_HEIGHT,
                candidates.len(),
                |ui, rows| {
                    let width = popup_width - ui_style::scroll_bar_width(ui.ctx());
                    ui.set_width(width);
                    for index in rows {
                        let (family, system) = candidates[index];
                        let selected = crate::fonts::is_current(ui.ctx(), current, family);
                        let status = loader.and_then(|loader| loader.status(family));
                        if font_row(ui, family, selected, width, system, status).clicked() {
                            choice = Some(family.clone());
                            ui.close();
                        }
                    }
                },
            );
            if candidates.is_empty() {
                ui.label(if loader.is_some_and(|loader| loader.discovering()) {
                    "正在查找字体…"
                } else {
                    "未找到字体"
                });
            }
            crate::ui_diagnostics::record(
                ui.ctx(),
                crate::ui_diagnostics::LayoutNode::new(
                    "font_list",
                    crate::ui_diagnostics::NodeKind::Floating,
                    list.inner_rect,
                ),
            );
        });
    if let Some(family) = choice {
        if let Some(selection) = selection_style {
            selection.font_family = Some(family.clone());
        } else {
            style.font_family = family.clone();
        }
        *requested = Some(family);
    }
}

fn font_note(ui: &egui::Ui, rect: egui::Rect, system: bool, status: Option<&str>) -> f32 {
    let t = lineto_theme::Theme::light();
    let mut width = 0.;
    let muted = ui_style::color(t.palette.text_muted);
    for (note, ink) in [
        (system.then_some("系统"), muted.gamma_multiply(0.68)),
        (status, muted),
    ] {
        let Some(note) = note else { continue };
        let bounds = ui.painter().text(
            rect.right_center() - egui::vec2(ROW_PAD + width, 0.),
            egui::Align2::RIGHT_CENTER,
            note,
            ui_style::font(ui.ctx(), t.typography.ui_small),
            ink,
        );
        width += bounds.width() + ROW_PAD;
    }
    width
}

/// 单行截断到给定宽度；放不下的尾巴用省略号，不换行也不溢出。
#[allow(clippy::too_many_arguments)]
fn truncate_to_width(
    painter: &egui::Painter,
    text: &str,
    family: &FontFamily,
    weight: FontWeight,
    px_size: f32,
    color: egui::Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let layout = |text: &str| {
        crate::fonts::UiText::layout(painter, text, family, weight, px_size, color, f32::INFINITY)
    };
    let galley = layout(text);
    if galley.size().x <= max_width {
        return galley;
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + "…";
        let galley = layout(&candidate);
        if galley.size().x <= max_width {
            return galley;
        }
    }
    layout("…")
}

/// 一行候选，普通字族以自身字形预览，符号字体保留可读名称。
fn font_row(
    ui: &mut egui::Ui,
    family: &FontFamily,
    selected: bool,
    width: f32,
    system: bool,
    status: Option<&str>,
) -> egui::Response {
    let t = lineto_theme::Theme::light();
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(width, ui_style::CONTROL_HEIGHT),
        egui::Sense::click(),
    );
    let ink = ui_style::color(if selected {
        t.palette.brand
    } else {
        t.palette.on_surface
    });
    if selected || response.hovered() {
        ui.painter().rect_filled(
            rect,
            6.0,
            ui_style::color(if selected {
                t.palette.brand_light
            } else {
                t.palette.surface_high
            }),
        );
    }
    let trailing = font_note(ui, rect, system, status);
    let px_size = t.typography.ui_size;
    let (preview_family, preview_weight) =
        crate::fonts::name_preview(ui.ctx(), family, FontWeight::Normal);
    let galley = truncate_to_width(
        ui.painter(),
        crate::fonts::label(family),
        preview_family,
        preview_weight,
        px_size,
        ink,
        (width - ROW_PAD * 2.0 - trailing).max(1.0),
    );
    let pos = egui::pos2(
        rect.left() + ROW_PAD,
        rect.center().y - galley.size().y / 2.0,
    );
    crate::fonts::UiText::paint(
        ui.painter(),
        pos,
        galley,
        preview_family,
        preview_weight,
        px_size,
        ink,
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            crate::fonts::label(family),
        )
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn font_weight_buttons(
    ui: &mut egui::Ui,
    style: &mut Style,
    selection_style: Option<&mut TextStyle>,
) {
    let mut selection_style = selection_style;
    let weights = [FontWeight::Normal, FontWeight::Bold];
    let width = ui_style::column_width(ui, weights.len());
    for weight in weights {
        let label = match weight {
            FontWeight::Normal => "常规",
            FontWeight::Bold => "粗体",
        };
        let selected = selection_style
            .as_deref()
            .and_then(|s| s.font_weight)
            .unwrap_or(style.font_weight)
            == weight;
        let t = lineto_theme::Theme::light();
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(width, ui_style::CONTROL_HEIGHT),
            egui::Sense::click(),
        );
        let scale = ui_style::motion_scale(ui, &response, response.is_pointer_button_down_on());
        let visual = egui::Rect::from_center_size(rect.center(), rect.size() * scale);
        ui.painter().rect_filled(
            visual,
            6.0,
            ui_style::color(if selected {
                t.palette.brand_light
            } else if response.hovered() {
                t.palette.surface_high
            } else {
                t.palette.surface_mid
            }),
        );
        let px_size = t.typography.ui_size;
        let text_color = ui_style::color(if selected {
            t.palette.brand
        } else {
            t.palette.on_surface
        });
        let galley = crate::fonts::UiText::layout(
            ui.painter(),
            label,
            &style.font_family,
            weight,
            px_size,
            text_color,
            f32::INFINITY,
        );
        crate::fonts::UiText::paint(
            ui.painter(),
            egui::pos2(
                visual.center().x - galley.size().x / 2.0,
                visual.center().y - galley.size().y / 2.0,
            ),
            galley,
            &style.font_family,
            weight,
            px_size,
            text_color,
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        if response.clicked() {
            if let Some(selection) = selection_style.as_deref_mut() {
                selection.font_weight = Some(weight);
            } else {
                style.font_weight = weight;
            }
        }
    }
}

pub(super) fn color_row_with_placement(
    ui: &mut egui::Ui,
    name: &str,
    rgba: &mut [u8; 4],
    allow_none: bool,
    colors: &[[u8; 4]],
    placement: Option<ui_style::BrushPopup>,
) {
    ui.push_id(name, |ui| {
        let (header, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(1.0), 18.0),
            egui::Sense::hover(),
        );
        let muted = ui_style::color(lineto_theme::Theme::light().palette.text_muted);
        ui.painter().text(
            header.left_center(),
            egui::Align2::LEFT_CENTER,
            name,
            ui_style::font(ui.ctx(), lineto_theme::Theme::light().typography.ui_small),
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
        let columns = if placement.is_some() {
            ((ui.available_width() + ui.spacing().item_spacing.x)
                / (22.0 + ui.spacing().item_spacing.x))
                .floor()
                .clamp(2.0, 6.0) as usize
        } else {
            6
        };
        // 第一行留一格给自定义色盘。
        let first = colors.len().min(columns - 1);
        let rows = std::iter::once(&colors[..first]).chain(colors[first..].chunks(columns - 1));
        for (row, colors) in rows.enumerate() {
            ui.horizontal(|ui| {
                let count = if placement.is_some() {
                    columns
                } else {
                    colors.len() + usize::from(row == 0)
                };
                let max_swatch = if placement.is_some() {
                    28.0
                } else {
                    ui_style::CONTROL_HEIGHT
                };
                let swatch = ui_style::column_width(ui, count).min(max_swatch);
                for (column, &value) in colors.iter().enumerate() {
                    let [red, green, blue, alpha] = value;
                    let (r, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(swatch), egui::Sense::hover());
                    let response = ui
                        .interact(
                            r,
                            ui.make_persistent_id((row, column)),
                            egui::Sense::click(),
                        )
                        .on_hover_text(format!(
                            "{name} · #{red:02X}{green:02X}{blue:02X}{alpha:02X}"
                        ));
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
                if row == 0 {
                    crate::color_picker::swatch_with_placement(ui, name, rgba, swatch, placement);
                }
            });
        }
        if allow_none
            && ui_style::button(
                ui,
                "无填充",
                rgba[3] == 0,
                egui::vec2(ui.available_width().max(1.0), 28.0),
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
        assert!(fonts.contains(&FontFamily::Installed("Noto Serif SC".into())));
        let mut style = Style::default();
        let mut requested = None;
        let shortcuts = ShortcutPresets {
            font_sizes: vec![18.0, 24.0, 36.0, 37.0],
            colors: vec![[22, 34, 56, 255]],
            ..ShortcutPresets::default()
        };
        let run = |style: &mut Style, requested: &mut Option<FontFamily>, events| {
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
                    text(
                        ui,
                        style,
                        &crate::fonts::FontChoices {
                            bundled: vec![FontFamily::Sans, FontFamily::Song],
                            system: Vec::new(),
                        },
                        &shortcuts,
                        None,
                        requested,
                        None,
                        None,
                    );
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
        let click = |style: &mut Style, requested: &mut Option<FontFamily>, p: egui::Pos2| {
            for pressed in [true, false] {
                run(
                    style,
                    requested,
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
            run(&mut style, &mut requested, vec![]).drop_without_applying_deltas();
        }
        let mut out = run(&mut style, &mut requested, vec![]);
        out.textures_delta.clear();
        let p = find(&out, "37");
        out.drop_without_applying_deltas();
        click(&mut style, &mut requested, p);
        assert_eq!(style.font_size, 37.0);
        let mut out = run(&mut style, &mut requested, vec![]);
        out.textures_delta.clear();
        let swatch = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Rect(r) if r.fill == egui::Color32::from_rgb(22, 34, 56) => {
                    Some(r.rect.center())
                }
                _ => None,
            })
            .unwrap_or(egui::pos2(-100.0, -100.0));
        assert!(
            out.shapes
                .iter()
                .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="字体")),
            "字体必须在常驻属性面板里直接可选"
        );
        out.drop_without_applying_deltas();
        click(&mut style, &mut requested, swatch);
        assert_eq!(style.text_color, [22, 34, 56, 255]);
        assert_eq!(style.stroke, Style::default().stroke);
        assert_eq!(style.fill[3], 0);

        // 选中文字后切到粗体，并在候选列表里点选宋体，请求能被上层取走。
        let mut out = run(&mut style, &mut requested, vec![]);
        out.textures_delta.clear();
        let bold = find(&out, "粗体");
        out.drop_without_applying_deltas();
        click(&mut style, &mut requested, bold);
        assert_eq!(style.font_weight, FontWeight::Bold);
        let mut out = run(&mut style, &mut requested, vec![]);
        out.textures_delta.clear();
        assert!(
            !out.shapes
                .iter()
                .any(|c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text() == "选择字体")),
            "当前字体行就是选择器，不应再有重复按钮"
        );
        let open = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == "Noto Sans SC" => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .unwrap_or(egui::pos2(-100.0, -100.0));
        out.drop_without_applying_deltas();
        click(&mut style, &mut requested, open);
        let mut out = run(&mut style, &mut requested, vec![]);
        out.textures_delta.clear();
        let song = out
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Text(t) if t.galley.text() == "Noto Serif SC" => {
                    Some(t.pos + t.galley.rect.center().to_vec2())
                }
                _ => None,
            })
            .unwrap_or(egui::pos2(-100.0, -100.0));
        out.drop_without_applying_deltas();
        click(&mut style, &mut requested, song);
        assert_eq!(style.font_family, FontFamily::Song);
        assert_eq!(requested, Some(FontFamily::Song));
    }

    #[test]
    fn long_font_candidate_name_is_ellipsized_within_row_width() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = truncate_to_width(
                ui.painter(),
                "一个名字特别特别长的字体候选名称",
                &FontFamily::Sans,
                FontWeight::Normal,
                14.0,
                egui::Color32::BLACK,
                120.0,
            );
            assert!(
                galley.size().x <= 120.5,
                "长候选名称必须收在行宽内: {}",
                galley.size().x
            );
            assert!(
                galley.text().contains('…'),
                "超宽候选名称应以省略号收尾: {}",
                galley.text()
            );
        });
        out.textures_delta.clear();
        out.drop_without_applying_deltas();
    }
}
