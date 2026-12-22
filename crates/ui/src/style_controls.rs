//! 常用属性保持紧凑一致；字体以所见即所得的一行渲染在选择器里。
use super::property_context::PropertyKind;
use crate::ui_style;
use lineto_doc::{ArrowHead, FontFamily, FontWeight, StrokeStyle, Style, TextAlign, TextStyle};

/// 面板常驻字体行与预览列表的横向内边距。
const ROW_PAD: f32 = 8.0;
pub(super) fn show(
    ui: &mut egui::Ui,
    style: &mut Style,
    kind: PropertyKind,
    fonts: &crate::fonts::FontChoices,
    requested: &mut Option<FontFamily>,
    mut selection_style: Option<&mut TextStyle>,
) {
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
        ui.add_space(8.0);
        arrow_head_buttons(ui, style);
        ui.add_space(8.0);
        stroke_style_buttons(ui, style);
        return;
    }
    if kind == PropertyKind::Shape {
        return;
    }
    ui.add_space(8.0);
    font_picker(ui, style, fonts, requested, selection_style.as_deref_mut());
    ui.add_space(8.0);
    ui_style::section(ui, "字重");
    ui.horizontal(|ui| {
        ui.add_space(ROW_PAD);
        font_weight_buttons(ui, style, selection_style.as_deref_mut());
    });
    ui.add_space(8.0);
    ui_style::section(ui, "文字大小");
    ui.horizontal(|ui| {
        let mut size = selection_style
            .as_deref()
            .and_then(|s| s.font_size)
            .unwrap_or(style.font_size);
        let response = ui.add_sized(
            [ui.spacing().interact_size.x * 2.0, ui_style::CONTROL_HEIGHT],
            egui::DragValue::new(&mut size)
                .range(8.0..=96.0)
                .speed(1.0)
                .suffix(" px"),
        );
        if response.changed() {
            if let Some(selection) = selection_style.as_deref_mut() {
                selection.font_size = Some(size);
            } else {
                style.font_size = size;
            }
        }
        // 三个快捷字号按钮平分剩余宽度，避免固定 40 宽把面板横向撑出滚动视口。
        let options = [14.0, 24.0, 36.0];
        let width = ui_style::column_width(ui, options.len());
        for size in options {
            if ui_style::button(
                ui,
                &format!("{size:.0}"),
                selection_style
                    .as_deref()
                    .and_then(|s| s.font_size)
                    .unwrap_or(style.font_size)
                    == size,
                egui::vec2(width, ui_style::CONTROL_HEIGHT),
            )
            .clicked()
            {
                if let Some(selection) = selection_style.as_deref_mut() {
                    selection.font_size = Some(size);
                } else {
                    style.font_size = size;
                }
            }
        }
    });
    ui.add_space(4.0);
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
    ui.add_space(8.0);
    color_row(ui, "文字色", &mut style.text_color, false);
}

pub(super) fn layers(ui: &mut egui::Ui, index: usize, top: usize) -> Option<usize> {
    ui.add_space(8.0);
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

pub(super) fn stroke_width(ui: &mut egui::Ui, style: &mut Style) {
    ui_style::section(ui, "描边粗细");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let options = [(1.0, "细"), (1.5, "标准"), (3.0, "粗")];
        let width = ui_style::column_width(ui, options.len());
        for (value, label) in options {
            if ui_style::button(
                ui,
                label,
                style.stroke_width == value,
                egui::vec2(width, ui_style::CONTROL_HEIGHT),
            )
            .clicked()
            {
                style.stroke_width = value;
            }
        }
    });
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
    requested: &mut Option<FontFamily>,
    selection_style: Option<&mut TextStyle>,
) {
    let mut selection_style = selection_style;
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
    let current_label = crate::fonts::current_label(ui.ctx(), current);
    let (preview_family, preview_weight) = crate::fonts::name_preview(ui.ctx(), current, weight);
    let galley = truncate_to_width(
        ui.painter(),
        &current_label,
        preview_family,
        preview_weight,
        ui_size,
        ink,
        rect.width() - 24.0,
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
    // 候选列表在面板内部向下展开，不向右侧凸出到画布。
    // 它位于滚动区内，因此不会覆盖页脚的「应用/取消」。
    let popup_id = egui::Popup::default_response_id(&response);
    let mut open = ui
        .memory(|m| m.data.get_temp::<bool>(popup_id))
        .unwrap_or(false);
    let system_id = popup_id.with("system_fonts");
    let mut just_opened = false;
    if response.clicked() {
        just_opened = !open;
        open = !open;
        ui.memory_mut(|m| {
            m.data.insert_temp(popup_id, open);
            m.data.insert_temp(system_id, false);
        });
    }
    if open {
        ui.add_space(4.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut system_open = ui.data(|d| d.get_temp::<bool>(system_id)).unwrap_or(false);
        let mut group_changed = false;
        if !fonts.system.is_empty() {
            let toggle = ui_style::menu_item_with(
                ui,
                |painter, center, color| {
                    let points = if system_open {
                        [(-3.5, -2.0), (0.0, 1.5), (3.5, -2.0)]
                    } else {
                        [(-2.0, -3.5), (1.5, 0.0), (-2.0, 3.5)]
                    };
                    painter.add(egui::Shape::line(
                        points
                            .into_iter()
                            .map(|(x, y)| center + egui::vec2(x, y))
                            .collect(),
                        egui::Stroke::new(1.5, color),
                    ));
                },
                "系统字体",
                Some(&fonts.system.len().to_string()),
                true,
                false,
            );
            if toggle.clicked() {
                system_open = !system_open;
                group_changed = true;
                ui.data_mut(|d| d.insert_temp(system_id, system_open));
            }
            ui.add_space(2.0);
        }
        let system = if system_open {
            fonts.system.as_slice()
        } else {
            &[]
        };
        let bundled_len = fonts.bundled.len();
        let row_count = bundled_len + system.len();
        let row_stride = ui_style::CONTROL_HEIGHT + ui.spacing().item_spacing.y;
        // 取父滚动视口的比例，避免候选高度随滚动位置变化。
        let list_height = (ui.clip_rect().height() * 0.5)
            .max(row_stride)
            .min(row_count.max(1) as f32 * row_stride);
        // 内层候选列表必须获得自己的最大矩形，否则会被外层滚动内容的
        // max_rect 截成很矮的视口，候选行滚到屏内后仍会被裁掉。
        // 纵向滚动区只处理垂直滚动：横向不随内容扩张，且内容宽度扣除滚动条占用，
        // 这样滚动区外框始终不超过分配宽度，不会把外层滚动内容反向撑大。
        let list_content_width = (width - ui_style::scroll_bar_width(ui.ctx())).max(1.0);
        let list_rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(width, list_height));
        let list_actual = ui
            .scope_builder(
                egui::UiBuilder::new()
                    .id_salt("font_picker_inline_list_scope")
                    .max_rect(list_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
                |ui| {
                    ui.set_clip_rect(ui.clip_rect().intersect(list_rect));
                    let mut scroll = egui::ScrollArea::vertical()
                        .id_salt(("font_picker_inline_list", system_open))
                        .max_width(width)
                        .max_height(list_height)
                        .auto_shrink([true, false]);
                    // 展开直接露出系统组；仅切换时定位，之后由滚轮控制。
                    if just_opened || group_changed {
                        let max = (row_count as f32 * row_stride
                            - ui.spacing().item_spacing.y
                            - list_height)
                            .max(0.0);
                        let offset = if system_open {
                            (bundled_len as f32 * row_stride).min(max)
                        } else {
                            0.0
                        };
                        scroll = scroll.vertical_scroll_offset(offset);
                    }
                    scroll.show_rows(ui, ui_style::CONTROL_HEIGHT, row_count, |ui, rows| {
                        ui.set_width(list_content_width);
                        for index in rows {
                            let family = if index < bundled_len {
                                &fonts.bundled[index]
                            } else {
                                &system[index - bundled_len]
                            };
                            let current = selection_style
                                .as_deref()
                                .and_then(|s| s.font_family.as_ref())
                                .unwrap_or(&style.font_family);
                            let selected = crate::fonts::is_current(ui.ctx(), current, family);
                            let row = font_row(ui, family, selected, list_content_width);
                            if row.clicked() {
                                if let Some(selection) = selection_style.as_deref_mut() {
                                    selection.font_family = Some(family.clone());
                                } else {
                                    style.font_family = family.clone();
                                }
                                *requested = Some(family.clone());
                                ui.memory_mut(|m| m.data.insert_temp(popup_id, false));
                            }
                        }
                    });
                    ui.min_rect()
                },
            )
            .inner;
        crate::ui_diagnostics::record(
            ui.ctx(),
            crate::ui_diagnostics::LayoutNode::new(
                "font_list",
                crate::ui_diagnostics::NodeKind::LayoutControl,
                list_actual,
            )
            .parent("property_scroll")
            .allocated(list_rect)
            .content(list_rect)
            .actual(list_actual)
            .clip(list_rect),
        );
        // 仅展开当帧定位选择器；后续帧由滚轮和滚动条控制，不能把面板拉回原处。
        if just_opened {
            response.scroll_to_me_animation(
                Some(egui::Align::Min),
                egui::style::ScrollAnimation::none(),
            );
        }
    }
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
fn font_row(ui: &mut egui::Ui, family: &FontFamily, selected: bool, width: f32) -> egui::Response {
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
        (width - ROW_PAD * 2.0).max(1.0),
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

fn color_row(ui: &mut egui::Ui, name: &str, rgba: &mut [u8; 4], allow_none: bool) {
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
            let colors = [
                ("黑", [40, 40, 40, 255]),
                ("红", [210, 55, 55, 255]),
                ("蓝", [40, 100, 210, 255]),
                ("绿", [30, 135, 80, 255]),
                ("白", [255, 255, 255, 255]),
            ];
            let swatch = ui_style::column_width(ui, colors.len() + 1).min(ui_style::CONTROL_HEIGHT);
            for (label, value) in colors {
                let (r, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(swatch), egui::Sense::hover());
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
            crate::color_picker::swatch(ui, name, rgba, swatch);
        });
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
                    show(
                        ui,
                        style,
                        PropertyKind::Text,
                        &crate::fonts::FontChoices {
                            bundled: vec![FontFamily::Sans, FontFamily::Song],
                            system: Vec::new(),
                        },
                        requested,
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
        let p = find(&out, "24");
        out.drop_without_applying_deltas();
        click(&mut style, &mut requested, p);
        assert_eq!(style.font_size, 24.0);
        let mut out = run(&mut style, &mut requested, vec![]);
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
            out.shapes
                .iter()
                .any(|c| matches!(&c.shape,egui::Shape::Text(t) if t.galley.text()=="字体")),
            "字体必须在常驻属性面板里直接可选"
        );
        out.drop_without_applying_deltas();
        click(&mut style, &mut requested, red);
        assert_eq!(style.text_color, [210, 55, 55, 255]);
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
