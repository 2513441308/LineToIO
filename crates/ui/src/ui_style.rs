//! 全工作区共用的控件与浮层契约，禁止局部混用默认灰底外观。
use egui::{Color32, CornerRadius, Rect, Stroke, Vec2};
use lineto_io::settings::BrushPanelPosition;
use lineto_theme::Theme;
pub(crate) const CONTROL_HEIGHT: f32 = 32.0;
/// 保留每个浮层的独立区域，两个工具组之间的空白仍属于画布。
#[derive(Clone, Copy, Debug)]
pub(crate) struct WorkspaceControls {
    pub tools: Rect,
    pub tools_hub: Rect,
    pub menu: Rect,
    pub zoom: Rect,
    pub history: Rect,
    pub panel: Rect,
    pub blocks: Rect,
}

impl WorkspaceControls {
    pub const EMPTY: Self = Self {
        tools: Rect::NOTHING,
        tools_hub: Rect::NOTHING,
        menu: Rect::NOTHING,
        zoom: Rect::NOTHING,
        history: Rect::NOTHING,
        panel: Rect::NOTHING,
        blocks: Rect::NOTHING,
    };

    pub fn contains(self, point: egui::Pos2) -> bool {
        self.rects().iter().any(|r| r.contains(point))
    }

    pub fn rects(self) -> [Rect; 7] {
        [
            self.tools,
            self.tools_hub,
            self.menu,
            self.history,
            self.zoom,
            self.panel,
            self.blocks,
        ]
    }

    /// 每帧按已布局的控件计算可用区域，单位为界面逻辑点。
    pub fn property_space(self, screen: Rect, gap: f32) -> Rect {
        let top = self.tools.union(self.tools_hub).union(self.menu);
        let bottom = self.zoom.union(self.history);
        let available = screen.shrink(gap);
        let start = egui::pos2(available.left(), top.bottom() + gap);
        Rect::from_min_max(
            start,
            egui::pos2(
                available.right().max(start.x),
                (bottom.top() - gap).max(start.y),
            ),
        )
    }

    pub fn property_bounds(self, ctx: &egui::Context, screen: Rect, gap: f32) -> Rect {
        let style = ctx.style_of(egui::Theme::Light);
        let unit = style.spacing.interact_size.x;
        let margins = frame().total_margin();
        // 数值输入框占两个按钮位，另留三枚快捷按钮及其间距。
        let minimum = unit * 5.0
            + style.spacing.item_spacing.x * 3.0
            + scroll_bar_width(ctx)
            + margins.left
            + margins.right;
        let available = self.property_space(screen, gap);
        let width = (available.width() / 4.0)
            .clamp(minimum, minimum * 1.5)
            .min(available.width().max(0.0));
        available.with_max_x(available.left() + width)
    }
}

#[derive(Clone, Copy)]
pub(super) struct BrushPopup {
    pub position: BrushPanelPosition,
    pub panel: Rect,
    pub above: Option<f32>,
}

impl BrushPopup {
    pub fn placement(self, anchor: Rect, screen: Rect) -> (Rect, egui::RectAlign, f32) {
        use BrushPanelPosition::{Bottom, Left, Right};
        let align_at_end = anchor.center().y > screen.center().y;
        match self.position {
            Left => (
                anchor.translate(egui::vec2(self.panel.right() - anchor.right(), 0.0)),
                if align_at_end {
                    egui::RectAlign::RIGHT_END
                } else {
                    egui::RectAlign::RIGHT_START
                },
                screen.right() - self.panel.right(),
            ),
            Right => (
                anchor.translate(egui::vec2(self.panel.left() - anchor.left(), 0.0)),
                if align_at_end {
                    egui::RectAlign::LEFT_END
                } else {
                    egui::RectAlign::LEFT_START
                },
                self.panel.left() - screen.left(),
            ),
            Bottom => (
                anchor.translate(egui::vec2(0.0, self.panel.top() - anchor.top())),
                egui::RectAlign::TOP_START,
                screen.width(),
            ),
        }
    }
}

pub(crate) fn column_width(ui: &egui::Ui, count: usize) -> f32 {
    let gap = ui.spacing().item_spacing.x;
    ((ui.available_width() + gap) / count.max(1) as f32 - gap).max(1.0)
}
/// 纵向滚动条实际占用的横向宽度；视口和内容宽度都必须扣除它，
/// 否则滚动区会把自己的外框撑得比分配宽度更宽，并反向撑大父容器。
pub(crate) fn scroll_bar_width(ctx: &egui::Context) -> f32 {
    ctx.style_of(egui::Theme::Light)
        .spacing
        .scroll
        .allocated_width()
        .max(0.0)
}
pub(crate) fn color(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
}
pub(crate) fn font(ctx: &egui::Context, size: f32) -> egui::FontId {
    let named = egui::FontFamily::Name(crate::fonts::WORKSPACE_FONT.into());
    let family = if ctx.fonts(|fonts| fonts.definitions().families.contains_key(&named)) {
        named
    } else {
        egui::FontFamily::Proportional
    };
    egui::FontId::new(size, family)
}
pub(crate) fn install(ctx: &egui::Context) {
    let id = egui::Id::new("workspace_style_installed");
    let named = font(ctx, 15.0).family != egui::FontFamily::Proportional;
    if ctx.data(|d| d.get_temp::<bool>(id)) == Some(named) {
        return;
    }
    ctx.set_theme(egui::Theme::Light);
    let t = Theme::light();
    let mut style = (*ctx.style_of(egui::Theme::Light)).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(10.0, 6.0);
    style.spacing.interact_size = Vec2::new(32.0, CONTROL_HEIGHT);
    style.spacing.combo_height = 180.0;
    style.spacing.menu_margin = egui::Margin::same(8);
    // 滚动条采用非覆盖式，占用独立宽度，不能压住属性面板内容。
    style.spacing.scroll = egui::style::ScrollStyle::solid();
    for (key, size) in [
        (egui::TextStyle::Body, t.typography.ui_size),
        (egui::TextStyle::Button, t.typography.ui_size),
        (egui::TextStyle::Small, t.typography.ui_small),
        (egui::TextStyle::Heading, t.typography.ui_large),
    ] {
        style.text_styles.insert(key, font(ctx, size));
    }
    let mut v = egui::Visuals::light();
    v.panel_fill = color(t.palette.island);
    v.window_fill = v.panel_fill;
    v.override_text_color = Some(color(t.palette.on_surface));
    v.selection.bg_fill = color(t.palette.brand_light);
    v.selection.stroke = Stroke::new(1.0, color(t.palette.brand));
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, color(t.palette.border));
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(6);
        w.expansion = 0.0;
        w.fg_stroke = Stroke::new(1.0, color(t.palette.on_surface));
    }
    v.widgets.inactive.weak_bg_fill = color(t.palette.surface_mid);
    v.widgets.inactive.bg_fill = color(t.palette.island);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, color(t.palette.border));
    v.widgets.hovered.weak_bg_fill = color(t.palette.surface_high);
    v.widgets.hovered.bg_fill = color(t.palette.surface_high);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, color(t.palette.brand));
    v.widgets.active.bg_fill = color(t.palette.brand_light);
    v.widgets.open.bg_fill = color(t.palette.brand_light);
    v.window_corner_radius = CornerRadius::same(12);
    v.window_stroke = Stroke::new(1.0, color(t.palette.border));
    v.window_shadow = shadow();
    v.popup_shadow = shadow();
    style.visuals = v;
    ctx.set_style_of(egui::Theme::Light, style);
    ctx.data_mut(|d| d.insert_temp(id, named));
}
pub(crate) fn shadow() -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, 3],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(18),
    }
}
pub(crate) fn frame() -> egui::Frame {
    let t = Theme::light();
    egui::Frame::NONE
        .fill(color(t.palette.island))
        .stroke(Stroke::new(1.0, color(t.palette.border)))
        .corner_radius(12)
        .inner_margin(16)
        .shadow(shadow())
}

/// 卡片布局结果：外框、内容区与实际分配都来自同一份几何。
#[derive(Clone, Copy, Debug)]
pub(crate) struct CardGeometry {
    pub outer: Rect,
    pub content: Rect,
}

/// 可复用卡片基类：统一外观，并把外框和内容区交给调用方约束。
pub(crate) struct Card {
    width: Option<f32>,
    max_height: Option<f32>,
    padding: i8,
    scrollable: bool,
}

impl Card {
    pub(crate) fn new() -> Self {
        Self {
            width: None,
            max_height: None,
            padding: 16,
            scrollable: false,
        }
    }
    pub(crate) fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
    pub(crate) fn max_height(mut self, max_height: f32) -> Self {
        self.max_height = Some(max_height);
        self
    }
    pub(crate) fn padding(mut self, padding: i8) -> Self {
        self.padding = padding;
        self
    }
    pub(crate) fn scrollable(mut self, scrollable: bool) -> Self {
        self.scrollable = scrollable;
        self
    }
    pub(crate) fn geometry(&self, ui: &egui::Ui) -> CardGeometry {
        let frame = frame().inner_margin(egui::Margin::same(self.padding));
        let margin = frame.total_margin();
        let available = ui.available_rect_before_wrap();
        let width = self.width.unwrap_or(available.width());
        let height = self.max_height.unwrap_or(available.height());
        let outer = Rect::from_min_size(
            available.min,
            Vec2::new(
                width + margin.left + margin.right,
                height + margin.top + margin.bottom,
            ),
        );
        let content = Rect::from_min_size(
            egui::pos2(outer.min.x + margin.left, outer.min.y + margin.top),
            Vec2::new(width, height),
        );
        CardGeometry { outer, content }
    }
    pub(crate) fn show<R>(
        self,
        ui: &mut egui::Ui,
        add_contents: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let geometry = self.geometry(ui);
        let frame = frame().inner_margin(egui::Margin::same(self.padding));
        let mut prepared = frame.begin(ui);
        prepared
            .content_ui
            .set_clip_rect(geometry.content.intersect(ui.clip_rect()));
        if let Some(width) = self.width {
            prepared.content_ui.set_width(width);
        }
        if let Some(max_height) = self.max_height {
            prepared.content_ui.set_max_height(max_height);
        }
        let inner = if self.scrollable {
            let mut area = egui::ScrollArea::vertical()
                .id_salt("card_scroll")
                .auto_shrink([false, false]);
            if let Some(max_height) = self.max_height {
                area = area.max_height(max_height);
            }
            area.show(&mut prepared.content_ui, add_contents).inner
        } else {
            add_contents(&mut prepared.content_ui)
        };
        let response = prepared.end(ui);
        egui::InnerResponse::new(inner, response)
    }
}

pub(crate) fn section(ui: &mut egui::Ui, label: &str) {
    ui.label(
        egui::RichText::new(label)
            .size(Theme::light().typography.ui_small)
            .color(color(Theme::light().palette.text_muted)),
    );
}
pub(crate) fn button(ui: &mut egui::Ui, label: &str, selected: bool, size: Vec2) -> egui::Response {
    property_button(ui, label, selected, size, None)
}

pub(crate) fn property_button(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    size: Vec2,
    icon: Option<crate::ui_icons::Icon>,
) -> egui::Response {
    let t = Theme::light();
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let pressed = response.is_pointer_button_down_on();
    let scale = motion_scale(ui, &response, pressed);
    let visual = egui::Rect::from_center_size(rect.center(), rect.size() * scale);
    let fill = if !enabled {
        color(t.palette.surface_mid)
    } else if pressed {
        color(t.palette.surface_low)
    } else if selected {
        color(t.palette.brand_light)
    } else if response.hovered() {
        color(t.palette.surface_high)
    } else {
        color(t.palette.surface_mid)
    };
    let ink = if !enabled {
        color(t.palette.text_muted)
    } else if selected {
        color(t.palette.brand)
    } else {
        color(t.palette.on_surface)
    };
    ui.painter().rect_filled(visual, 6.0, fill);
    if let Some(icon) = icon {
        icon.paint(ui.painter(), visual.center(), ink);
    } else {
        ui.painter().text(
            visual.center(),
            egui::Align2::CENTER_CENTER,
            label,
            font(ui.ctx(), t.typography.ui_size),
            ink,
        );
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let response = if icon.is_some() {
        response.on_hover_text(label)
    } else {
        response
    };
    let mut response = response;
    if pressed {
        response = response.on_hover_cursor(egui::CursorIcon::Grabbing);
    } else if response.hovered() {
        response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    }
    response
}
/// 统一按钮运动基类：按下缩小，松手后带回弹恢复。所有自绘按钮都从这里取缩放值。
pub(crate) fn motion_scale(ui: &egui::Ui, response: &egui::Response, pressed: bool) -> f32 {
    let id = response.id.with("motion");
    let value = ui.ctx().animate_value_with_time(
        id,
        if pressed { 1.0 } else { 0.0 },
        if pressed { 0.08 } else { 0.22 },
    );
    if pressed {
        1.0 - 0.06 * value
    } else {
        let rebound = (value * std::f32::consts::PI).sin() * 0.012;
        1.0 - 0.06 * value + rebound
    }
}

/// 菜单与属性面板同源外观，但菜单使用紧凑内边距。
pub(crate) fn menu_frame() -> egui::Frame {
    frame().inner_margin(8)
}

/// 工具栏锚定菜单的统一间距；扣除工具栏内边距与像素对齐后，外框净距离约 8 点。
pub(crate) const ANCHORED_MENU_GAP: f32 = 13.0;

/// 工具栏锚定菜单统一入口：默认向下展开，空间不足时由 egui 自动翻转避让。
/// 不要在这里禁用 `align_alternatives`；属性面板内固定向右展开的浮层是刻意例外。
pub(crate) fn anchored_menu<R>(
    response: &egui::Response,
    set_open: Option<egui::SetOpenCommand>,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<egui::InnerResponse<R>> {
    egui::Popup::menu(response)
        .open_memory(set_open)
        .align(egui::RectAlign::BOTTOM_START)
        .gap(ANCHORED_MENU_GAP)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .frame(menu_frame())
        .show(add_contents)
}
// 金黄色仅用于主菜单，不通过背景颜色推断控件的样式。
const MENU_INK: Color32 = Color32::from_rgb(128, 96, 0);
const MENU_SECONDARY: Color32 = Color32::from_rgb(118, 93, 41);
const MENU_HOVER: Color32 = Color32::from_rgb(255, 244, 214);
pub(crate) fn main_menu_style(style: &mut egui::Style) {
    let frame = menu_frame();
    style.visuals.window_fill = frame.fill;
    style.visuals.window_stroke = frame.stroke;
    style.visuals.menu_corner_radius = CornerRadius::same(12);
    // egui 以行边缘为子菜单锚点。14 点子菜单内边距加原生 2 点间隔，
    // 扣除根卡片 8 点内边距后，两个外框之间留 8 点净距离。
    style.spacing.menu_margin = egui::Margin::same(14);
}

enum RowKind {
    Menu { selected: bool },
    MainMenu,
    Shortcut,
}

pub(crate) fn main_menu_item(
    ui: &mut egui::Ui,
    icon: crate::ui_icons::Icon,
    label: &str,
    trailing: Option<&str>,
    enabled: bool,
) -> egui::Response {
    row(
        ui,
        |painter, center, color| icon.paint(painter, center, color),
        label,
        trailing,
        enabled,
        RowKind::MainMenu,
    )
}

pub(crate) fn menu_item(
    ui: &mut egui::Ui,
    icon: crate::ui_icons::Icon,
    label: &str,
    trailing: Option<&str>,
    enabled: bool,
    selected: bool,
) -> egui::Response {
    row(
        ui,
        |painter, center, color| icon.paint(painter, center, color),
        label,
        trailing,
        enabled,
        RowKind::Menu { selected },
    )
}

/// 自定义图标菜单行，供形状等需要复用专用绘制入口的菜单使用。
pub(crate) fn menu_item_with(
    ui: &mut egui::Ui,
    paint_icon: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
    label: &str,
    trailing: Option<&str>,
    enabled: bool,
    selected: bool,
) -> egui::Response {
    row(
        ui,
        paint_icon,
        label,
        trailing,
        enabled,
        RowKind::Menu { selected },
    )
}

pub(crate) fn shortcut_row(
    ui: &mut egui::Ui,
    icon: crate::ui_icons::Icon,
    label: &str,
    shortcut: &str,
) {
    row(
        ui,
        |painter, center, color| icon.paint(painter, center, color),
        label,
        Some(shortcut),
        true,
        RowKind::Shortcut,
    );
}

fn row(
    ui: &mut egui::Ui,
    paint_icon: impl FnOnce(&egui::Painter, egui::Pos2, Color32),
    label: &str,
    trailing: Option<&str>,
    enabled: bool,
    kind: RowKind,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let main_menu = matches!(kind, RowKind::MainMenu);
        let interactive = !matches!(kind, RowKind::Shortcut);
        let selected = matches!(kind, RowKind::Menu { selected: true });
        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), CONTROL_HEIGHT),
            if interactive {
                egui::Sense::click()
            } else {
                egui::Sense::hover()
            },
        );
        let t = Theme::light();
        if interactive && (response.hovered() || response.has_focus() || selected) {
            ui.painter().rect_filled(
                rect,
                6.0,
                if main_menu {
                    MENU_HOVER
                } else {
                    color(if selected {
                        t.palette.brand_light
                    } else {
                        t.palette.surface_high
                    })
                },
            );
        }
        let ink = if main_menu {
            if ui.is_enabled() {
                MENU_INK
            } else {
                MENU_SECONDARY
            }
        } else {
            color(if !ui.is_enabled() {
                t.palette.text_muted
            } else if selected {
                t.palette.brand
            } else {
                t.palette.on_surface
            })
        };
        paint_icon(
            ui.painter(),
            rect.left_center() + egui::vec2(16.0, 0.0),
            ink,
        );
        ui.painter().text(
            rect.left_center() + egui::vec2(36.0, 0.0),
            egui::Align2::LEFT_CENTER,
            label,
            font(ui.ctx(), t.typography.ui_size),
            ink,
        );
        if let Some(text) = trailing {
            ui.painter().text(
                rect.right_center() - egui::vec2(8.0, 0.0),
                egui::Align2::RIGHT_CENTER,
                text,
                font(ui.ctx(), t.typography.ui_small),
                if main_menu {
                    MENU_SECONDARY
                } else {
                    color(t.palette.text_muted)
                },
            );
        }
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                if interactive {
                    egui::WidgetType::Button
                } else {
                    egui::WidgetType::Label
                },
                ui.is_enabled(),
                label,
            )
        });
        response
    })
    .inner
}
pub(crate) fn icon_button(
    ui: &mut egui::Ui,
    id: &str,
    icon: crate::ui_icons::Icon,
    label: &str,
    enabled: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, _) =
            ui.allocate_exact_size(egui::Vec2::splat(CONTROL_HEIGHT), egui::Sense::hover());
        let response = ui.interact(rect, egui::Id::new(id), egui::Sense::click());
        let rect = egui::Rect::from_center_size(
            rect.center(),
            rect.size() * motion_scale(ui, &response, response.is_pointer_button_down_on()),
        );
        let t = Theme::light();
        if response.hovered() || response.has_focus() {
            ui.painter()
                .rect_filled(rect, 6.0, color(t.palette.surface_high));
        }
        icon.paint(
            ui.painter(),
            rect.center(),
            color(if ui.is_enabled() {
                t.palette.on_surface
            } else {
                t.palette.text_muted
            }),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        response.on_hover_text(label)
    })
    .inner
}
