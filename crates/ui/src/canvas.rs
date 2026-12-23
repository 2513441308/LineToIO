//! 画布视图：视口变换、缩放平移、输入到命令的翻译、绘制。

use egui::{Color32, Pos2, Rect as ERect, Sense, Stroke, StrokeKind, Vec2};

use lineto_doc::{
    ArrowEndpoint, ArrowHead, BrushKind, Document, ElementId, ElementKind, ShapeKind, StrokeStyle,
    Style,
};
use lineto_engine::{Command, Session};
use lineto_geom::{Point, Rect, Segment};
use lineto_log::{DocVersion, current_op, next_op};
use lineto_render::DisplayItem;
use lineto_theme::Theme;
use std::collections::{HashSet, VecDeque};

use crate::brush;
use crate::toolbar::{Tool, Toolbar};
#[path = "arrow_canvas.rs"]
mod arrow_canvas;
#[path = "arrow_edit.rs"]
mod arrow_edit;
#[path = "placement.rs"]
mod placement;
#[path = "resize.rs"]
mod resize;
#[path = "shape_drag.rs"]
mod shape_drag;
#[path = "smart_pen.rs"]
mod smart_pen;
#[path = "text_editor.rs"]
pub(crate) mod text_editor;

/// 缩放下限与上限。
const MIN_ZOOM: f64 = 0.1;
const MAX_ZOOM: f64 = 10.0;
/// 每滚动 1 点的缩放指数。一格滚轮 40 点，对应约 14% 缩放；
/// 连续滚动 5 格即可放大一倍，比旧参数少一半以上次数。
const WHEEL_ZOOM_RATE: f64 = 0.0032;
/// 缩放动画的时间常数（秒）。指数平滑，越小越跟手。
const ZOOM_TAU: f64 = 0.06;

struct ConnectionPreview {
    end: ArrowEndpoint,
    route: Vec<Point>,
    shared_doc: Option<Document>,
}

#[derive(Default)]
struct ImageTextures(
    std::collections::HashMap<
        usize,
        (
            std::sync::Weak<lineto_doc::RasterImage>,
            egui::TextureHandle,
        ),
    >,
);

impl std::fmt::Debug for ImageTextures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImageTextures")
            .field("count", &self.0.len())
            .finish()
    }
}

/// 画布的可视状态与交互入口。
#[derive(Debug)]
pub struct CanvasView {
    /// 视口左上角对应的文档坐标。
    pub offset_x: f64,
    pub offset_y: f64,
    /// 当前显示的缩放倍数，1.0 为 100%。每帧向 `zoom_target` 平滑逼近。
    pub zoom: f64,
    /// 滚轮设定的目标缩放。动画在每帧向它收敛。
    zoom_target: f64,
    /// 缩放动画的锚点：该文档点始终停在该屏幕点下。
    zoom_anchor_doc: (f64, f64),
    zoom_anchor_screen: (f64, f64),
    /// 上一帧视口尺寸（相对画布原点），供缩放胶囊做居中归位。
    viewport_size: (f64, f64),
    /// 当前主题，供网格与状态绘制取色。
    theme: Theme,
    pub(crate) new_style: Style,
    pub(crate) preferences: lineto_io::settings::CanvasPreferences,
    pub(crate) shape_sizes: lineto_io::settings::ShapeSizes,
    pub(crate) text_size: [f64; 2],
    pub(crate) style_preview: Option<(ElementId, Style)>,
    /// 正在拖拽连线的起点形状。
    connecting_from: Option<ArrowEndpoint>,
    /// 复用既有箭头起点时，需要在提交新箭头时一并固定的旧箭头起点。
    connect_shared_update: Option<(ElementId, ArrowEndpoint)>,
    /// 当前连线手势的操作编号，随草稿跨帧保留。
    connect_op: Option<u64>,
    arrow_edit: Option<arrow_edit::EndpointDraft>,
    arrow_body: Option<arrow_edit::BodyDraft>,
    resizing: Option<resize::ResizeDraft>,
    document_generation: u64,
    placement: Option<placement::Placement>,
    frame_creation: Option<Marquee>,
    pub(crate) rename_frame_requested: bool,
    image_placement: Option<std::sync::Arc<lineto_doc::RasterImage>>,
    pub(crate) webpage: crate::webpage::WebpageState,
    image_textures: ImageTextures,
    ink: Option<InkGesture>,
    smart_pen: Option<smart_pen::Draft>,
    pub(crate) smart_pen_styles: [Style; 3],
    laser: VecDeque<LaserTrail>,
    pub(crate) eraser_radius: f32,
    cancel_placement_until_release: bool,
    pub(crate) text_editor: text_editor::TextEditor,
    pub(crate) text_input_blocked: bool,
    pub(crate) controls: crate::ui_style::WorkspaceControls,
    pub(crate) overlay_input_blocked: bool,
    pub(crate) blank_clicked: bool,
    pub(crate) confirm_tool_style_on_blank: bool,
    /// 普通形状拖动草稿：只改本地状态，释放时一次提交。
    shape_drag: Option<shape_drag::ShapeDragDraft>,
    /// 正在拖动文字元素时，鼠标上一帧的文档坐标。
    dragging: Option<(ElementId, f64, f64)>,
    /// 框选：选择工具在空白处拖动时拉出的文档坐标矩形。
    marquee: Option<Marquee>,
    /// 中键或空格+左键按下中，整块画布平移。
    panning: bool,
    /// 本帧的点击来自平移手势的收尾，应忽略。
    suppress_click: bool,
    /// 最近一次有效画布指针位置，松手帧没有 PointerMoved 时也能收尾。
    last_pointer: Option<Pos2>,
    /// 当前放置草稿是否发生过拖动；用于区分单击默认尺寸和拖动尺寸。
    placement_moved: bool,
    /// 最近一次记录到日志的绘制版本：换代、修订号、预览状态和触发操作。
    logged_render: Option<LoggedRender>,
    /// 实时平移（逐帧写入文档）的手势：操作号与开始前版本，用于取消时区分是否已改文档。
    live_drag: Option<(u64, DocVersion)>,
    /// 上一帧观察到的文档版本，供取消路径判断实时平移是否已经写入修改。
    observed_version: DocVersion,
}

/// 用于判断绘制入队是否需要记录：同版本普通重绘不重复记。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LoggedRender {
    doc: DocVersion,
    preview: bool,
    op: Option<u64>,
}

/// 一次框选。`start` 是按下时的文档坐标，`current` 跟随指针。
#[derive(Clone, Copy, Debug)]
struct Marquee {
    start: (f64, f64),
    current: (f64, f64),
}

impl Marquee {
    fn rect(&self) -> Rect {
        let (x0, y0) = self.start;
        let (x1, y1) = self.current;
        Rect::new(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
    }
}

#[derive(Debug)]
enum InkGesture {
    Pen {
        points: Vec<Point>,
        style: Style,
    },
    Eraser {
        last: Point,
        hits: HashSet<ElementId>,
        radius: f32,
    },
}

#[derive(Debug)]
struct LaserTrail {
    points: Vec<Point>,
    style: Style,
    released_at: f64,
}

impl InkGesture {
    fn tool(&self) -> Tool {
        match self {
            Self::Pen { .. } => Tool::Pen,
            Self::Eraser { .. } => Tool::Eraser,
        }
    }

    fn update(&mut self, point: Point, session: &Session, zoom: f64) {
        match self {
            Self::Pen { points, .. } => {
                if points.last() != Some(&point) {
                    if points.len() >= lineto_doc::MAX_STROKE_POINTS {
                        let mut index = 0;
                        points.retain(|_| {
                            index += 1;
                            index % 2 == 1
                        });
                    }
                    points.push(point);
                }
            }
            Self::Eraser { last, hits, radius } => {
                let sweep = Segment::new(*last, point);
                *last = point;
                for element in session.doc().elements().iter().filter(|e| !e.locked) {
                    if let ElementKind::Stroke { points } = &element.kind
                        && !hits.contains(&element.id)
                        && stroke_hit(points, sweep, f64::from(*radius) / zoom, &element.style)
                    {
                        hits.insert(element.id);
                    }
                }
            }
        }
    }

    fn finish(self, session: &mut Session) {
        match self {
            Self::Pen { points, style } => {
                commit_gesture(session, Command::AddStroke { points, style });
            }
            Self::Eraser { hits, .. } if !hits.is_empty() => {
                let ids = session
                    .doc()
                    .elements()
                    .iter()
                    .filter(|e| hits.contains(&e.id))
                    .map(|e| e.id)
                    .collect();
                commit_gesture(session, Command::Delete { ids });
            }
            Self::Eraser { .. } => {}
        }
    }
}

// 每个完成的草稿只提交一条命令。实时平移由 Session 单独合并。
fn commit_gesture(session: &mut Session, command: Command) -> bool {
    let before = session.doc_version();
    session.execute(command);
    session.doc_version() != before
}

fn stroke_hit(points: &[Point], sweep: Segment, tolerance: f64, style: &Style) -> bool {
    if brush::closed(points, style)
        && style.fill[3] > 0
        && (brush::contains(points, sweep.start) || brush::contains(points, sweep.end))
    {
        return true;
    }
    let mut previous = None;
    let mut hit = false;
    brush::samples(points, style.brush, |point, pressure| {
        let (last, last_pressure) = previous.unwrap_or((point, pressure));
        let radius = f64::from(style.stroke_width * pressure.max(last_pressure)) * 0.5;
        hit = hit || sweep.distance_to_segment(Segment::new(last, point)) <= tolerance + radius;
        previous = Some((point, pressure));
    });
    hit
}

impl Default for CanvasView {
    fn default() -> Self {
        CanvasView::new()
    }
}

impl CanvasView {
    pub fn new() -> Self {
        CanvasView {
            offset_x: 0.0,
            offset_y: 0.0,
            zoom: 1.0,
            zoom_target: 1.0,
            zoom_anchor_doc: (0.0, 0.0),
            zoom_anchor_screen: (0.0, 0.0),
            viewport_size: (0.0, 0.0),
            theme: Theme::light(),
            new_style: Style::default(),
            preferences: Default::default(),
            shape_sizes: Default::default(),
            text_size: lineto_io::settings::TextPreset::default().size,
            style_preview: None,
            connecting_from: None,
            connect_shared_update: None,
            connect_op: None,
            arrow_edit: None,
            arrow_body: None,
            resizing: None,
            document_generation: 0,
            placement: None,
            frame_creation: None,
            rename_frame_requested: false,
            image_placement: None,
            webpage: Default::default(),
            image_textures: Default::default(),
            ink: None,
            smart_pen: None,
            smart_pen_styles: std::array::from_fn(|_| Style::default()),
            laser: VecDeque::new(),
            eraser_radius: brush::DEFAULT_ERASER_RADIUS,
            cancel_placement_until_release: false,
            text_editor: Default::default(),
            text_input_blocked: false,
            controls: crate::ui_style::WorkspaceControls::EMPTY,
            overlay_input_blocked: false,
            blank_clicked: false,
            confirm_tool_style_on_blank: false,
            shape_drag: None,
            dragging: None,
            marquee: None,
            panning: false,
            suppress_click: false,
            last_pointer: None,
            placement_moved: false,
            logged_render: None,
            live_drag: None,
            observed_version: DocVersion::new(0, 0),
        }
    }

    /// 切换主题。
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
    }

    /// 文档坐标 → 屏幕坐标（相对画布原点）。
    pub fn to_screen(&self, x: f64, y: f64) -> (f64, f64) {
        (
            (x - self.offset_x) * self.zoom,
            (y - self.offset_y) * self.zoom,
        )
    }

    /// 屏幕坐标 → 文档坐标。
    pub fn to_doc(&self, x: f64, y: f64) -> (f64, f64) {
        (x / self.zoom + self.offset_x, y / self.zoom + self.offset_y)
    }

    pub(crate) fn viewport_center(&self) -> Point {
        let (x, y) = self.to_doc(self.viewport_size.0 * 0.5, self.viewport_size.1 * 0.5);
        Point::new(x, y)
    }

    pub(crate) fn paint_document_thumbnail(
        painter: &egui::Painter,
        rect: ERect,
        display: &lineto_render::Display,
    ) {
        let Some(bounds) = display.bounds else { return };
        let space = rect.shrink(14.0);
        let zoom = (f64::from(space.width()) / bounds.width())
            .min(f64::from(space.height()) / bounds.height())
            .min(1.0);
        let mut view = Self::new();
        view.zoom = zoom;
        view.offset_x = bounds.center().x - f64::from(rect.width()) / (2.0 * zoom);
        view.offset_y = bounds.center().y - f64::from(rect.height()) / (2.0 * zoom);
        view.paint_display(&painter.with_clip_rect(rect), rect.min, display);
    }

    /// 平滑归位到 100%，保持当前可见视口中心的文档点不动。
    pub fn reset_zoom(&mut self) {
        if self.shape_drag.is_some() {
            return;
        }
        let (cx, cy) = (self.viewport_size.0 * 0.5, self.viewport_size.1 * 0.5);
        self.set_zoom_target_at(cx, cy, 1.0 / self.zoom_target);
    }

    /// 以当前可见视口中心为锚点，累加目标缩放，供胶囊 +/− 按钮使用。
    pub fn nudge_zoom(&mut self, factor: f64) {
        if self.shape_drag.is_some() {
            return;
        }
        let (cx, cy) = (self.viewport_size.0 * 0.5, self.viewport_size.1 * 0.5);
        self.set_zoom_target_at(cx, cy, factor);
    }

    /// 立即回到原点并重置为 100%。
    pub fn reset_view(&mut self) {
        if self.shape_drag.is_some() {
            return;
        }
        self.smart_pen = None;
        self.zoom = 1.0;
        self.zoom_target = 1.0;
        self.offset_x = 0.0;
        self.offset_y = 0.0;
    }

    /// 丢弃画布手势的预览，保留已经写入的正式文档。
    ///
    /// 进行中的箭头手势在这里只记一次终态：`cancelled`；若实时平移已经改过
    /// 文档，则记 `aborted_kept_changes`，避免把已落盘到文档的修改误报为取消。
    pub(crate) fn cancel_drag_drafts(&mut self) {
        self.image_placement = None;
        self.webpage.placement = None;
        self.cancel_drag_drafts_with("user_action");
    }

    pub(crate) fn begin_webpage_placement(&mut self, url: String) {
        self.webpage.placement = Some(url);
        self.cancel_placement_until_release = true;
    }

    fn webpage_placement_bounds(&self, center: Point) -> Rect {
        let half_width = (self.viewport_size.0 * 0.36).min(330.0) / self.zoom;
        let half_height = (self.viewport_size.1 * 0.34).min(222.0) / self.zoom;
        Rect::new(
            center.x - half_width,
            center.y - half_height,
            center.x + half_width,
            center.y + half_height,
        )
    }

    pub(crate) fn webpage_preview<'a>(
        &self,
        session: &'a Session,
        ctx: &egui::Context,
    ) -> Option<crate::WebPreview<'a>> {
        let id = self.webpage.active?;
        let viewport = self.webpage.viewport?;
        let ElementKind::Webpage { bounds, url } = &session.doc().elements().get(id)?.kind else {
            return None;
        };
        let bounds = self.edited_shape_bounds(id, *bounds);
        let card = self.screen_rect(viewport.min, bounds);
        let body = crate::webpage::body(card);
        let mut clip = body.intersect(viewport);
        if let Some((_, frame)) = session.doc().elements().frame_of(id) {
            clip = clip.intersect(self.screen_rect(viewport.min, frame));
        }
        for control in [
            self.controls.tools,
            self.controls.menu,
            self.controls.history,
            self.controls.zoom,
            self.controls.panel,
        ] {
            if clip.intersects(control) {
                let candidates = [
                    ERect::from_min_max(clip.min, Pos2::new(clip.max.x, control.min.y)),
                    ERect::from_min_max(Pos2::new(clip.min.x, control.max.y), clip.max),
                    ERect::from_min_max(clip.min, Pos2::new(control.min.x, clip.max.y)),
                    ERect::from_min_max(Pos2::new(control.max.x, clip.min.y), clip.max),
                ];
                if let Some(best) = candidates.into_iter().max_by(|a, b| {
                    let area = |r: &ERect| r.width().max(0.0) * r.height().max(0.0);
                    area(a).total_cmp(&area(b))
                }) {
                    clip = best;
                }
            }
        }
        Some(crate::WebPreview {
            id,
            url,
            bounds: body,
            clip,
            pixels_per_point: ctx.pixels_per_point(),
        })
    }

    pub(crate) fn begin_image_placement(&mut self, data: std::sync::Arc<lineto_doc::RasterImage>) {
        self.image_placement = Some(data);
        self.cancel_placement_until_release = true;
    }

    fn image_placement_bounds(&self, center: Point, data: &lineto_doc::RasterImage) -> Rect {
        let [width, height] = data.size().map(f64::from);
        let scale = (self.viewport_size.0 * 0.55 / width)
            .min(self.viewport_size.1 * 0.55 / height)
            .min(self.zoom);
        let half_width = width * scale / (2.0 * self.zoom);
        let half_height = height * scale / (2.0 * self.zoom);
        Rect::new(
            center.x - half_width,
            center.y - half_height,
            center.x + half_width,
            center.y + half_height,
        )
    }

    fn cancel_drag_drafts_with(&mut self, reason: &'static str) {
        if let Some(draft) = self.arrow_body.take() {
            log_arrow_end(draft.op, "body_drag", "cancelled", Some(reason));
        }
        if let Some(draft) = self.arrow_edit.take() {
            log_arrow_end(draft.op, "endpoint_drag", "cancelled", Some(reason));
        }
        if let Some(op) = self.connect_op.take() {
            log_arrow_end(op, "connect", "cancelled", Some(reason));
        }
        if let Some((op, before)) = self.live_drag.take() {
            let result = if self.observed_version != before {
                "aborted_kept_changes"
            } else {
                "cancelled"
            };
            tracing::event!(
                target: "ui",
                tracing::Level::INFO,
                event = "translate.drag.finished",
                op = op,
                kind = "live_translate",
                result = result,
                reason = reason,
                doc = self.observed_version.packed()
            );
        }
        self.connecting_from = None;
        self.connect_shared_update = None;
        self.shape_drag = None;
        self.resizing = None;
        self.placement = None;
        self.frame_creation = None;
        self.ink = None;
        self.smart_pen = None;
        self.placement_moved = false;
        self.dragging = None;
        self.marquee = None;
    }

    fn interrupt_gesture(&mut self, session: &mut Session, held: bool) {
        self.cancel_drag_drafts_with("user_action");
        self.cancel_placement_until_release = held;
        session.end_translation();
    }

    pub(crate) fn reset_document_view(&mut self) {
        self.cancel_drag_drafts();
        self.panning = false;
        self.suppress_click = true;
        self.last_pointer = None;
        self.style_preview = None;
        self.webpage = Default::default();
        self.reset_view();
    }

    #[cfg(test)]
    pub(crate) fn is_shape_dragging(&self) -> bool {
        self.shape_drag.is_some()
    }

    /// 把滚轮输入换算成目标缩放，锚定在光标处。
    fn set_zoom_target_at(&mut self, screen_x: f64, screen_y: f64, factor: f64) {
        let (doc_x, doc_y) = self.to_doc(screen_x, screen_y);
        self.zoom_anchor_doc = (doc_x, doc_y);
        self.zoom_anchor_screen = (screen_x, screen_y);
        self.zoom_target = (self.zoom_target * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    }

    /// 每帧推进缩放动画。返回是否仍在动画中（需要继续重绘）。
    fn tick_zoom(&mut self, dt: f64) -> bool {
        let diff = self.zoom_target - self.zoom;
        if diff.abs() <= 1e-4 {
            let moved = self.zoom != self.zoom_target;
            self.zoom = self.zoom_target;
            return moved;
        }
        // 指数平滑：单位时间收敛比例固定，帧率变化不影响手感。
        let k = 1.0 - (-dt / ZOOM_TAU).exp();
        self.zoom += diff * k;
        if (self.zoom_target - self.zoom).abs() < 1e-3 {
            self.zoom = self.zoom_target;
        }
        self.zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset_x = self.zoom_anchor_doc.0 - self.zoom_anchor_screen.0 / self.zoom;
        self.offset_y = self.zoom_anchor_doc.1 - self.zoom_anchor_screen.1 / self.zoom;
        true
    }

    /// 平移画布。若缩放动画未结束，锚点同步平移，避免下一帧被动画拉回。
    fn pan(&mut self, delta: Vec2) {
        let dx = delta.x as f64 / self.zoom;
        let dy = delta.y as f64 / self.zoom;
        self.offset_x -= dx;
        self.offset_y -= dy;
        self.zoom_anchor_doc.0 -= dx;
        self.zoom_anchor_doc.1 -= dy;
    }

    /// 把文档坐标的矩形换算成屏幕坐标的 egui 矩形。
    fn screen_rect(&self, origin: Pos2, bounds: Rect) -> ERect {
        let (x0, y0) = self.to_screen(bounds.min_x, bounds.min_y);
        let (x1, y1) = self.to_screen(bounds.max_x, bounds.max_y);
        ERect::from_min_max(
            origin + egui::vec2(x0 as f32, y0 as f32),
            origin + egui::vec2(x1 as f32, y1 as f32),
        )
    }

    /// 仅在显式开启时记录箭头输入的安全状态转换；不记录坐标、端点、文本或剪贴板内容。
    /// 保留 `[arrow-trace]` 前缀和 `LINETO_ARROW_TRACE=1` 开关。
    pub(crate) fn trace_arrow_frame(
        &self,
        stage: &str,
        ctx: &egui::Context,
        tool: Tool,
        session: &Session,
    ) {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*ENABLED.get_or_init(|| {
            std::env::var_os("LINETO_ARROW_TRACE").is_some_and(|value| value == "1")
        }) {
            return;
        }
        let doc = session.doc().elements();
        let has_selection = session
            .selection()
            .ids()
            .first()
            .and_then(|id| doc.get(*id))
            .is_some_and(|e| matches!(e.kind, ElementKind::Arrow { .. }));
        let frame = ctx.cumulative_frame_nr();
        let (focused, ctrl, has_event) = ctx.input(|i| {
            let has_event = i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        ..
                    } | egui::Event::PointerGone
                )
            });
            (i.focused, i.modifiers.ctrl, has_event)
        });
        if !has_event {
            return;
        }
        tracing::event!(
            target: "ui",
            tracing::Level::INFO,
            event = "arrow.trace",
            tag = "arrow-trace",
            frame = frame,
            stage = stage,
            tool = tool.label(),
            focused = focused,
            ctrl = ctrl,
            blocked = self.overlay_input_blocked,
            text_blocked = self.text_input_blocked,
            shape_count = doc.iter().filter(|e| e.is_shape()).count() as u64,
            arrow_count = doc.iter().filter(|e| e.is_arrow()).count() as u64,
            has_selection = has_selection,
            connecting = self.connecting_from.is_some(),
            body_drag = self.arrow_body.is_some(),
            endpoint_drag = self.arrow_edit.is_some()
        );
    }

    /// 绘制一帧并处理输入。
    pub fn show(&mut self, ui: &mut egui::Ui, session: &mut Session, toolbar: &mut Toolbar) {
        self.observed_version = session.doc_version();
        if self.document_generation != session.document_generation() {
            self.document_generation = session.document_generation();
            self.cancel_drag_drafts();
            self.webpage = Default::default();
            self.laser.clear();
            self.cancel_placement_until_release = ui.input(|i| i.pointer.primary_down());
            self.suppress_click = true;
            self.last_pointer = None;
        }
        let viewport = ui.available_rect_before_wrap();
        self.webpage.viewport = Some(viewport);
        self.blank_clicked = false;
        let response = ui.allocate_rect(viewport, Sense::click_and_drag());
        let origin = viewport.min;
        self.viewport_size = (viewport.width() as f64, viewport.height() as f64);
        // 浮动控件只占自己的实际矩形。手势归属由按下点决定，不能从按钮拖出后补建形状。
        let controls = self.controls;
        let on_canvas = |p| {
            viewport.contains(p)
                && !controls.contains(p)
                && ui.ctx().layer_id_at(p) == Some(ui.layer_id())
        };
        let (pointer, press) = ui.input(|i| (i.pointer.interact_pos(), i.pointer.press_origin()));
        let top_layer_owns_pointer = pointer.is_some_and(on_canvas);
        let canvas_press = press.is_some_and(on_canvas);
        if ui.input(|i| i.pointer.primary_pressed()) && !canvas_press {
            self.cancel_placement_until_release = true;
        }

        if self.overlay_input_blocked {
            self.interrupt_gesture(session, ui.input(|i| i.pointer.primary_down()));
            self.panning = false;
            let painter = ui.painter_at(viewport);
            painter.rect_filled(viewport, 0.0, color32(self.theme.palette.background));
            self.draw_grid(&painter, viewport, origin);
            self.draw_elements(&painter, origin, session, None);
            if self.draw_laser_trails(&painter, origin, ui.input(|i| i.time)) {
                ui.ctx().request_repaint();
            }
            if let Some(bounds) = self.text_editor.bounds() {
                self.text_editor.paint_suspended(
                    &painter,
                    self.screen_rect(origin, bounds),
                    self.zoom as f32,
                );
            }
            return;
        }
        if self.text_input_blocked || self.text_editor.is_open() {
            self.interrupt_gesture(session, ui.input(|i| i.pointer.primary_down()));
            let painter = ui.painter_at(viewport);
            painter.rect_filled(viewport, 0.0, color32(self.theme.palette.background));
            self.draw_grid(&painter, viewport, origin);
            self.draw_elements(&painter, origin, session, None);
            if self.draw_laser_trails(&painter, origin, ui.input(|i| i.time)) {
                ui.ctx().request_repaint();
            }
            if top_layer_owns_pointer
                && response.clicked_by(egui::PointerButton::Primary)
                && let Some(pos) = response.interact_pointer_pos()
            {
                let p = pos - origin;
                let (x, y) = self.to_doc(p.x as f64, p.y as f64);
                if self.hit_test(session, x, y).is_none()
                    && self
                        .text_editor
                        .bounds()
                        .is_none_or(|b| !b.contains(Point::new(x, y)))
                {
                    self.text_editor.request(text_editor::TextAction::Accept);
                }
            }
            self.show_text_editor(ui.ctx(), session, origin);
            return;
        }
        let mut repaint = if self.shape_drag.is_none() {
            self.tick_zoom(ui.ctx().input(|i| f64::from(i.stable_dt)).clamp(0.001, 0.1))
        } else {
            false
        };

        // 滚轮缩放：滚轮只设定目标值，动画在每帧向目标收敛，
        // 因此连续滚动会自然叠加成顺滑的放大/缩小，而不是逐事件跳变。
        let (scroll_y, pinch, pointer_hover) = ui.ctx().input(|i| {
            (
                i.smooth_scroll_delta.y,
                i.zoom_delta(),
                i.pointer.hover_pos(),
            )
        });
        if self.shape_drag.is_none()
            && top_layer_owns_pointer
            && response.contains_pointer()
            && let Some(pos) = pointer_hover
        {
            let mut factor = 1.0_f64;
            if scroll_y.abs() > 0.01 {
                factor *=
                    (f64::from(scroll_y) * WHEEL_ZOOM_RATE * self.preferences.wheel_zoom_speed)
                        .exp();
            }
            if (pinch - 1.0).abs() > 0.001 {
                factor *= f64::from(pinch);
            }
            if (factor - 1.0).abs() > f64::EPSILON {
                let local = pos - origin;
                self.set_zoom_target_at(f64::from(local.x), f64::from(local.y), factor);
                repaint = true;
            }
        }

        // 平移：中键拖动，或按住空格后左键拖动。直接读取指针增量，
        // 不依赖 egui 的拖动判定延迟，按下即可拖动。
        let (space_down, middle_down, primary_down, pointer_delta, pointer_pos) =
            ui.ctx().input(|i| {
                (
                    i.key_down(egui::Key::Space),
                    i.pointer.middle_down(),
                    i.pointer.primary_down(),
                    i.pointer.delta(),
                    i.pointer.interact_pos(),
                )
            });
        if let Some(pos) = pointer_pos
            && viewport.contains(pos)
        {
            self.last_pointer = Some(pos);
        }
        let want_pan = middle_down || (space_down && primary_down);
        let focused = ui.input(|i| i.focused);
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if escape {
            self.image_placement = None;
            self.webpage.placement = None;
            self.webpage.active = None;
            if toolbar.active == Tool::Frame && self.frame_creation.is_none() {
                toolbar.active = Tool::Select;
            }
        }
        let interrupted = want_pan || !focused || escape;
        if interrupted {
            if escape && focused && toolbar.active == Tool::SmartPen && !self.has_smart_pen_draft()
            {
                toolbar.active = Tool::Select;
            }
            self.interrupt_gesture(session, primary_down);
            self.suppress_click = true;
        }
        if self.panning {
            if want_pan {
                self.pan(pointer_delta);
                repaint = true;
            } else {
                self.panning = false;
                self.suppress_click = true;
            }
        } else if want_pan && canvas_press && response.contains_pointer() {
            self.panning = true;
            self.pan(pointer_delta);
            repaint = true;
        }

        if self.panning {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if response.contains_pointer() && (space_down || middle_down) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        let selecting = self.shape_drag.is_some()
            || self.resizing.is_some()
            || self.arrow_body.is_some()
            || self.arrow_edit.is_some()
            || self.dragging.is_some()
            || self.marquee.is_some();
        if (selecting && toolbar.active != Tool::Select)
            || (self.connecting_from.is_some() && toolbar.active != Tool::Connect)
            || self
                .placement
                .as_ref()
                .is_some_and(|d| toolbar.active != Tool::Place(d.kind))
            || self
                .ink
                .as_ref()
                .is_some_and(|ink| ink.tool() != toolbar.active)
            || (self.has_smart_pen_draft() && toolbar.active != Tool::SmartPen)
            || (self.frame_creation.is_some() && toolbar.active != Tool::Frame)
        {
            self.interrupt_gesture(session, primary_down);
        }
        if !interrupted
            && !self.panning
            && !self.cancel_placement_until_release
            && matches!(toolbar.active, Tool::Pen | Tool::Eraser)
        {
            repaint |= self.update_ink(ui, session, toolbar.active, origin, on_canvas);
        }
        if toolbar.active == Tool::SmartPen && !interrupted && !self.panning {
            if (self.zoom_target - self.zoom).abs() > 1e-5 {
                self.smart_pen = None;
                self.cancel_placement_until_release |= primary_down;
            } else if !self.cancel_placement_until_release {
                let mut draft = self.smart_pen.take();
                repaint |=
                    smart_pen::Draft::update(&mut draft, ui, self, session, origin, on_canvas);
                self.smart_pen = draft;
            }
        }

        if self.image_placement.is_some()
            && !interrupted
            && !self.suppress_click
            && !self.cancel_placement_until_release
            && response.clicked_by(egui::PointerButton::Primary)
            && let Some(pointer) = pointer_pos.filter(|&pos| on_canvas(pos))
            && let Some(data) = self.image_placement.take()
        {
            let local = pointer - origin;
            let (x, y) = self.to_doc(f64::from(local.x), f64::from(local.y));
            let bounds = self.image_placement_bounds(Point::new(x, y), &data);
            commit_gesture(session, Command::AddImage { bounds, data });
            self.suppress_click = true;
            repaint = true;
        }
        if self.webpage.placement.is_some()
            && !interrupted
            && !self.suppress_click
            && !self.cancel_placement_until_release
            && response.clicked_by(egui::PointerButton::Primary)
            && let Some(pointer) = pointer_pos.filter(|&pos| on_canvas(pos))
            && let Some(url) = self.webpage.placement.take()
        {
            let (x, y) = self.to_doc(
                f64::from(pointer.x - origin.x),
                f64::from(pointer.y - origin.y),
            );
            let bounds = self.webpage_placement_bounds(Point::new(x, y));
            commit_gesture(session, Command::AddWebpage { bounds, url });
            self.suppress_click = true;
            repaint = true;
        }
        let release_pointer = pointer_pos
            .or(self.last_pointer)
            .filter(|_| self.image_placement.is_none() && self.webpage.placement.is_none());
        if !interrupted
            && !self.panning
            && let Some(pointer) = release_pointer
        {
            let local = pointer - origin;
            let (doc_x, doc_y) = self.to_doc(f64::from(local.x), f64::from(local.y));

            // 放置工具在按下时立即进入草稿预览；拖动只更新尺寸。
            if canvas_press
                && primary_down
                && !self.cancel_placement_until_release
                && !self.overlay_input_blocked
                && let Tool::Place(kind) = toolbar.active
                && self.placement.is_none()
            {
                let press = ui
                    .ctx()
                    .input(|i| i.pointer.press_origin())
                    .unwrap_or(pointer)
                    - origin;
                let (start_x, start_y) = self.to_doc(f64::from(press.x), f64::from(press.y));
                self.placement = Some(placement::Placement::new(kind, start_x, start_y));
                self.placement_moved = false;
                repaint = true;
            }

            if response.drag_started_by(egui::PointerButton::Primary)
                && !self.cancel_placement_until_release
                && !self.suppress_click
            {
                // egui 的拖动判定晚于按下；起点必须来自按下位置，不能命中越过阈值后的对象。
                let press = ui
                    .ctx()
                    .input(|i| i.pointer.press_origin())
                    .unwrap_or(pointer)
                    - origin;
                let (start_x, start_y) = self.to_doc(f64::from(press.x), f64::from(press.y));
                match toolbar.active {
                    Tool::Select => {
                        if let Some((id, preserve_ratio, bounds, handle)) =
                            self.resize_hit(session, origin, origin + press)
                        {
                            self.resizing = Some(resize::ResizeDraft {
                                id,
                                preserve_ratio,
                                original: bounds,
                                bounds,
                                handle,
                                start: (start_x, start_y),
                            });
                        } else if let Some(mut draft) =
                            self.arrow_endpoint_hit(session, origin, origin + press)
                        {
                            draft.op = next_op();
                            log_arrow_begin(draft.op, "endpoint_drag", toolbar.active);
                            self.arrow_edit = Some(draft);
                        } else {
                            match self.hit_test(session, start_x, start_y) {
                                Some(id)
                                    if session
                                        .doc()
                                        .elements()
                                        .get(id)
                                        .is_some_and(|e| e.locked) =>
                                {
                                    session.selection_mut().set(vec![id]);
                                }
                                Some(id) => {
                                    if let Some(element) =
                                        session.doc().elements().get(id).filter(|e| e.is_shape())
                                    {
                                        self.dragging = None;
                                        self.shape_drag = Some(shape_drag::ShapeDragDraft::new(
                                            id,
                                            element.bounds(),
                                            Point::new(start_x, start_y),
                                            self.preferences.snap_radius / self.zoom,
                                        ));
                                    } else if let Some(mut draft) = arrow_edit::BodyDraft::new(
                                        session.doc().elements(),
                                        id,
                                        Point::new(start_x, start_y),
                                    ) {
                                        draft.op = next_op();
                                        log_arrow_begin(draft.op, "body_drag", toolbar.active);
                                        self.arrow_body = Some(draft);
                                    } else {
                                        self.shape_drag = None;
                                        self.dragging = Some((id, start_x, start_y));
                                        let op = next_op();
                                        self.live_drag = Some((op, session.doc_version()));
                                        tracing::event!(
                                            target: "ui",
                                            tracing::Level::INFO,
                                            event = "translate.drag.begin",
                                            op = op,
                                            kind = "live_translate",
                                            tool = toolbar.active.label(),
                                            doc = session.doc_version().packed()
                                        );
                                        session.begin_translation(id);
                                    }
                                    session.selection_mut().set(vec![id]);
                                }
                                None => {
                                    // 空白处拖动改为框选；平移仍可用中键或空格+左键。
                                    self.marquee = Some(Marquee {
                                        start: (start_x, start_y),
                                        current: (start_x, start_y),
                                    });
                                    session.selection_mut().clear();
                                }
                            }
                        }
                    }
                    Tool::Connect if focused && !self.cancel_placement_until_release => {
                        let shared = self.shared_arrow_start(session, Point::new(start_x, start_y));
                        if let Some((start, _, update)) = shared {
                            self.connecting_from = Some(start);
                            self.connect_shared_update = update;
                        } else {
                            self.connecting_from =
                                self.arrow_endpoint_at(session, start_x, start_y, None);
                            self.connect_shared_update = None;
                        }
                        if self.connecting_from.is_some() {
                            self.connect_op = Some(next_op());
                            if let Some(op) = self.connect_op {
                                log_arrow_begin(op, "connect", toolbar.active);
                            }
                        }
                    }
                    Tool::Place(kind) if !self.cancel_placement_until_release => {
                        if self.placement.is_none() {
                            self.placement =
                                Some(placement::Placement::new(kind, start_x, start_y));
                        }
                    }
                    Tool::Frame => {
                        self.frame_creation = Some(Marquee {
                            start: (start_x, start_y),
                            current: (doc_x, doc_y),
                        });
                    }
                    Tool::Place(_)
                    | Tool::Text
                    | Tool::Connect
                    | Tool::Pen
                    | Tool::SmartPen
                    | Tool::Eraser => {}
                }
            }

            if response.dragged_by(egui::PointerButton::Primary) {
                if let Some(draft) = &self.arrow_edit {
                    let endpoint =
                        self.edited_arrow_endpoint_at(session, Point::new(doc_x, doc_y), draft.id);
                    if let Some(draft) = &mut self.arrow_edit {
                        draft.update(endpoint);
                    }
                    repaint = true;
                } else if let Some(draft) = &mut self.arrow_body {
                    draft.update(session.doc().elements(), Point::new(doc_x, doc_y));
                    repaint = true;
                } else if let Some(draft) = &mut self.placement {
                    draft.update(doc_x, doc_y);
                    self.placement_moved = true;
                    repaint = true;
                } else if let Some(draft) = &mut self.resizing {
                    draft.update(doc_x, doc_y);
                    repaint = true;
                } else if let Some(marquee) = &mut self.marquee {
                    marquee.current = (doc_x, doc_y);
                    repaint = true;
                } else if let Some(frame) = &mut self.frame_creation {
                    frame.current = (doc_x, doc_y);
                    repaint = true;
                } else if matches!(toolbar.active, Tool::Select)
                    && let Some(draft) = &mut self.shape_drag
                {
                    draft.update(doc_x, doc_y);
                    repaint = true;
                } else if matches!(toolbar.active, Tool::Select)
                    && let Some((id, last_x, last_y)) = self.dragging
                {
                    let dx = doc_x - last_x;
                    let dy = doc_y - last_y;
                    if dx != 0.0 || dy != 0.0 {
                        session.execute(Command::Translate {
                            ids: vec![id],
                            dx,
                            dy,
                        });
                        self.dragging = Some((id, doc_x, doc_y));
                    }
                }
            }

            let (primary_release, pointer_gone) = ui.input(|i| {
                let release = i.events.iter().find_map(|event| match event {
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        pos,
                        ..
                    } => Some(Some(*pos)),
                    egui::Event::PointerGone => Some(None),
                    _ => None,
                });
                (
                    release.flatten(),
                    i.events
                        .iter()
                        .any(|e| matches!(e, egui::Event::PointerGone)),
                )
            });
            // 拖动手势遇到真实松手先于 PointerGone 时须提交，
            // 不能依赖某一帧的 widget 响应标志，也不能用后续 hover 位置。
            if !primary_down && let Some(pos) = primary_release {
                let (x, y) = self.to_doc(f64::from(pos.x - origin.x), f64::from(pos.y - origin.y));
                self.finish_arrow_drag(session, toolbar.active, Point::new(x, y));
                if let Some(draft) = &mut self.resizing {
                    draft.update(x, y);
                }
                self.finish_resize(session);
                let (doc_x, doc_y) = (x, y);
                if let Some(draft) = &mut self.shape_drag {
                    draft.update(doc_x, doc_y);
                }
                if let Some(draft) = self.shape_drag.take() {
                    let (dx, dy) = draft.delta();
                    if dx != 0.0 || dy != 0.0 {
                        let snap_threshold = draft.snap_threshold();
                        commit_gesture(
                            session,
                            if snap_threshold > 0.0 {
                                Command::TranslateShapeAndSnap {
                                    shape_id: draft.shape_id,
                                    dx,
                                    dy,
                                    snap_threshold,
                                }
                            } else {
                                Command::Translate {
                                    ids: vec![draft.shape_id],
                                    dx,
                                    dy,
                                }
                            },
                        );
                    }
                }
                if !self.placement_moved {
                    self.placement = None;
                }
                if let Some(mut draft) = self.placement.take() {
                    draft.update(doc_x, doc_y);
                    commit_gesture(
                        session,
                        Command::AddShape {
                            kind: draft.kind,
                            bounds: draft.bounds,
                            style: self.new_style.clone(),
                        },
                    );
                }
                self.placement_moved = false;
                if let Some(mut frame) = self.frame_creation.take() {
                    frame.current = (doc_x, doc_y);
                    if viewport.contains(pos)
                        && commit_gesture(
                            session,
                            Command::AddFrame {
                                bounds: frame.rect(),
                            },
                        )
                    {
                        toolbar.active = Tool::Select;
                    }
                }
                self.dragging = None;
                if let Some((op, before)) = self.live_drag.take() {
                    let changed = session.doc_version() != before;
                    if changed {
                        tracing::event!(
                            target: "ui",
                            tracing::Level::INFO,
                            event = "translate.drag.finished",
                            op = op,
                            kind = "live_translate",
                            result = "committed",
                            doc_before = before.packed(),
                            doc = session.doc_version().packed()
                        );
                    } else {
                        tracing::event!(
                            target: "ui",
                            tracing::Level::INFO,
                            event = "translate.drag.finished",
                            op = op,
                            kind = "live_translate",
                            result = "no_change",
                            reason = "unchanged",
                            doc = session.doc_version().packed()
                        );
                    }
                }
                if let Some(marquee) = self.marquee.take() {
                    // 框选结束：选中与框相交的全部元素。
                    let area = marquee.rect();
                    let hits: Vec<ElementId> = session
                        .doc()
                        .elements()
                        .iter()
                        .filter(|e| {
                            session
                                .doc()
                                .elements()
                                .visible_bounds(e)
                                .is_some_and(|bounds| {
                                    if matches!(e.kind, ElementKind::Frame { .. }) {
                                        area.contains_rect(bounds)
                                    } else {
                                        area.intersects(bounds)
                                    }
                                })
                        })
                        .map(|e| e.id)
                        .collect();
                    session.selection_mut().set(hits);
                }
                session.end_translation();
            } else if pointer_gone {
                self.interrupt_gesture(session, primary_down);
                self.suppress_click = true;
            }

            // 单击：选择工具选中/取消选中；放置工具生成默认大小的形状。
            // 只响应左键，避免中键平移松手时误触。
            if response.clicked_by(egui::PointerButton::Primary)
                && response.contains_pointer()
                && top_layer_owns_pointer
                && !self.overlay_input_blocked
                && !self.suppress_click
                && !self.cancel_placement_until_release
            {
                let hit = self.hit_test(session, doc_x, doc_y);
                self.blank_clicked = hit.is_none();
                match toolbar.active {
                    Tool::Select => {
                        if let Some(id) = hit
                            && let Some(element) = session.doc().elements().get(id)
                            && let ElementKind::Webpage { bounds, url } = &element.kind
                        {
                            let active = self.webpage.active == Some(id);
                            let (primary, browser) =
                                crate::webpage::buttons(self.screen_rect(origin, *bounds), active);
                            if primary.contains(pointer) {
                                self.webpage.active = if active { None } else { Some(id) };
                                self.webpage.loading = !active;
                                self.webpage.error = None;
                            } else if browser.is_some_and(|button| button.contains(pointer)) {
                                self.webpage.open_external = Some(url.clone());
                            }
                        }
                        match hit {
                            Some(id) => session.selection_mut().set(vec![id]),
                            None => session.selection_mut().clear(),
                        }
                        repaint = true;
                    }
                    Tool::Place(_) if self.blank_clicked && self.confirm_tool_style_on_blank => {}
                    Tool::Place(kind) => {
                        let [w, h] = self.shape_sizes.size(kind);
                        let bounds = Rect::new(
                            doc_x - w / 2.0,
                            doc_y - h / 2.0,
                            doc_x + w / 2.0,
                            doc_y + h / 2.0,
                        );
                        commit_gesture(
                            session,
                            Command::AddShape {
                                kind,
                                bounds,
                                style: self.new_style.clone(),
                            },
                        );
                    }
                    Tool::Text => {
                        self.begin_text(session, doc_x, doc_y);
                    }
                    Tool::Connect | Tool::Pen | Tool::SmartPen | Tool::Eraser | Tool::Frame => {}
                }
            }
        }
        if !interrupted
            && !self.suppress_click
            && top_layer_owns_pointer
            && response.double_clicked()
            && matches!(toolbar.active, Tool::Select)
            && let Some(pos) = pointer_pos
        {
            let p = pos - origin;
            let (x, y) = self.to_doc(p.x as f64, p.y as f64);
            if let Some(element) = self
                .hit_test(session, x, y)
                .and_then(|id| session.doc().elements().get(id))
                .filter(|e| !e.locked)
            {
                match element.kind {
                    ElementKind::Frame { .. } => {
                        let id = element.id;
                        session.selection_mut().set(vec![id]);
                        self.rename_frame_requested = true;
                    }
                    ElementKind::Shape { .. } | ElementKind::Text { .. } => {
                        self.begin_text(session, x, y)
                    }
                    _ => {}
                }
            }
        }
        // 指针丢失或失焦时可能没有可用坐标；收尾不能依赖 pointer_pos。
        if !primary_down || !focused {
            self.interrupt_gesture(session, primary_down);
        }
        if !primary_down {
            self.cancel_placement_until_release = false;
        }
        self.suppress_click = false;

        let painter = ui.painter_at(viewport);
        painter.rect_filled(viewport, 0.0, color32(self.theme.palette.background));
        self.draw_grid(&painter, viewport, origin);
        let connection = pointer_hover.and_then(|pointer| {
            let local = pointer - origin;
            let (x, y) = self.to_doc(local.x as f64, local.y as f64);
            self.connection_preview(session, x, y)
        });
        let edited_arrow = self.arrow_preview().and_then(|(id, (start, end))| {
            session
                .preview_arrow_change(&Command::SetArrowEndpoints { id, start, end })
                .ok()
                .map(|(doc, _)| doc)
        });
        let arrow_doc = edited_arrow.as_ref().or_else(|| {
            connection
                .as_ref()
                .and_then(|draft| draft.shared_doc.as_ref())
        });
        self.draw_elements(&painter, origin, session, arrow_doc);
        repaint |= self.draw_laser_trails(&painter, origin, ui.input(|i| i.time));
        if let Some(InkGesture::Pen { points, style }) = &self.ink {
            self.paint_stroke(&painter, origin, points, style, 1.0);
        }
        if let Some(draft) = &self.smart_pen {
            draft.paint(&painter, self, origin);
        }
        if !interrupted
            && !self.panning
            && let Some(data) = self.image_placement.clone()
            && let Some(pointer) = pointer_hover.filter(|&pos| on_canvas(pos))
        {
            let local = pointer - origin;
            let (x, y) = self.to_doc(f64::from(local.x), f64::from(local.y));
            let bounds = self.image_placement_bounds(Point::new(x, y), &data);
            self.paint_image(
                &painter,
                origin,
                bounds,
                &data,
                Color32::WHITE.gamma_multiply(0.65),
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if let Some(draft) = &self.placement {
            crate::shape_paint::paint(
                &painter,
                draft.kind,
                self.screen_rect(origin, draft.bounds),
                self.new_style.corner_radius * self.zoom as f32,
                color32(self.new_style.fill),
                Stroke::new(
                    (self.new_style.stroke_width * self.zoom as f32).max(1.0),
                    color32(self.new_style.stroke),
                ),
            );
        }
        if let Some(draft) = &self.frame_creation {
            self.paint_frame(&painter, origin, draft.rect(), "画框", true);
        }
        if !interrupted
            && let Some(url) = &self.webpage.placement
            && let Some(pointer) = pointer_hover.filter(|&pos| on_canvas(pos))
        {
            let (x, y) = self.to_doc(
                f64::from(pointer.x - origin.x),
                f64::from(pointer.y - origin.y),
            );
            self.paint_webpage(
                &painter,
                origin,
                self.webpage_placement_bounds(Point::new(x, y)),
                url,
                None,
                true,
            );
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }
        if let Some(marquee) = &self.marquee {
            let rect = self.screen_rect(origin, marquee.rect());
            let accent = color32(self.theme.palette.selection);
            painter.rect_filled(
                rect,
                0.0,
                Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 24),
            );
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, accent), StrokeKind::Inside);
        }
        if matches!(toolbar.active, Tool::Select)
            && self.image_placement.is_none()
            && self.webpage.placement.is_none()
        {
            self.draw_resize_handles(&painter, origin, session, pointer_hover);
            self.draw_arrow_handles(&painter, origin, session, edited_arrow.as_ref());
        }
        if !space_down
            && !self.panning
            && top_layer_owns_pointer
            && let Some(pos) = pointer_hover
        {
            self.draw_ink_cursor(&painter, pos, toolbar.active);
        }
        if let Some(preview) = connection.as_ref() {
            self.draw_connection_preview(&painter, origin, session, preview);
        } else if matches!(toolbar.active, Tool::Connect)
            && let Some(pointer) = pointer_hover
            && self.connecting_from.is_none()
        {
            self.draw_snap_marker(&painter, origin, session, pointer);
        }
        self.show_text_editor(ui.ctx(), session, origin);
        if repaint {
            ui.ctx().request_repaint();
        }
    }

    pub(crate) fn has_creation_preview(&self) -> bool {
        self.placement.is_some()
            || self.frame_creation.is_some()
            || self.image_placement.is_some()
            || self.webpage.placement.is_some()
    }

    pub(crate) fn has_smart_pen_draft(&self) -> bool {
        self.smart_pen.is_some()
    }

    fn draw_laser_trails(&mut self, painter: &egui::Painter, origin: Pos2, now: f64) -> bool {
        self.laser
            .retain(|trail| now - trail.released_at < brush::LASER_LIFETIME);
        let screen = |p: &Point| {
            let (x, y) = self.to_screen(p.x, p.y);
            origin + egui::vec2(x as f32, y as f32)
        };
        for trail in &self.laser {
            let progress =
                ((now - trail.released_at) / brush::LASER_LIFETIME).clamp(0.0, 1.0) as f32;
            brush::paint_laser_trail(
                painter,
                &trail.points,
                screen,
                &trail.style,
                self.zoom as f32,
                progress,
            );
        }
        !self.laser.is_empty()
    }

    fn update_ink(
        &mut self,
        ui: &egui::Ui,
        session: &mut Session,
        tool: Tool,
        origin: Pos2,
        on_canvas: impl Fn(Pos2) -> bool,
    ) -> bool {
        let mut redraw = false;
        // 判断画布命中会再次查询 egui 上下文，先释放输入锁。
        let events = ui.input(|input| input.events.clone());
        for event in events {
            let (position, pressed) = match event {
                egui::Event::PointerMoved(pos) => (pos, None),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    ..
                } => (pos, Some(pressed)),
                egui::Event::PointerGone => {
                    redraw |= self.ink.take().is_some();
                    continue;
                }
                _ => continue,
            };
            let local = position - origin;
            let (x, y) = self.to_doc(f64::from(local.x), f64::from(local.y));
            let point = Point::new(x, y);
            if pressed == Some(true) && on_canvas(position) {
                session.selection_mut().clear();
                self.ink = Some(if tool == Tool::Pen {
                    InkGesture::Pen {
                        points: vec![point],
                        style: self.new_style.clone(),
                    }
                } else {
                    InkGesture::Eraser {
                        last: point,
                        hits: HashSet::new(),
                        radius: self.eraser_radius,
                    }
                });
            }
            if let Some(ink) = &mut self.ink {
                ink.update(point, session, self.zoom);
                redraw = true;
            }
            if pressed == Some(false)
                && let Some(ink) = self.ink.take()
            {
                match ink {
                    InkGesture::Pen { points, style } if style.brush.kind == BrushKind::Laser => {
                        const MAX_LASER_TRAILS: usize = 16;
                        if self.laser.len() == MAX_LASER_TRAILS {
                            self.laser.pop_front();
                        }
                        self.laser.push_back(LaserTrail {
                            points,
                            style,
                            released_at: ui.input(|i| i.time),
                        });
                    }
                    ink => ink.finish(session),
                }
            }
        }
        redraw
    }
    fn show_text_editor(&mut self, ctx: &egui::Context, session: &mut Session, origin: Pos2) {
        if let Some(bounds) = self.text_editor.bounds() {
            self.text_editor.show_at(
                ctx,
                session,
                self.screen_rect(origin, bounds),
                self.zoom as f32,
            );
        }
    }

    fn begin_text(&mut self, session: &mut Session, x: f64, y: f64) {
        if self.text_editor.is_open() {
            return;
        }
        let hit = self.hit_test(session, x, y);
        let existing = hit
            .and_then(|id| session.doc().elements().get(id))
            .filter(|e| !e.locked)
            .and_then(|e| match &e.kind {
                ElementKind::Shape {
                    bounds,
                    text,
                    text_runs,
                    ..
                }
                | ElementKind::Text {
                    bounds,
                    text,
                    text_runs,
                } => Some((
                    e.id,
                    *bounds,
                    text.clone(),
                    text_runs.clone(),
                    e.style.clone(),
                    e.is_shape() && text.is_empty() && text_runs.is_empty(),
                )),
                _ => None,
            });
        if let Some((id, bounds, text, text_runs, style, first_label)) = existing {
            session.selection_mut().set(vec![id]);
            self.text_editor
                .begin_with_runs(Some(id), bounds, text, text_runs, style);
            if first_label {
                self.text_editor.fit_initial_font_size();
            }
        } else if hit.is_none() {
            session.selection_mut().clear();
            self.text_editor.begin(
                None,
                Rect::new(x, y, x + self.text_size[0], y + self.text_size[1]),
                String::new(),
                self.new_style.clone(),
            );
            self.text_editor.fit_initial_font_size();
        }
    }

    fn finish_arrow_drag(&mut self, session: &mut Session, tool: Tool, pointer: Point) {
        let shared_update = self.connect_shared_update.take();
        if let Some(start) = self.connecting_from.take() {
            let op = self.connect_op.take().unwrap_or_else(next_op);
            let mut result = "rejected";
            let mut reason = Some("no_target");
            if matches!(tool, Tool::Connect)
                && let Some(end) = self.arrow_endpoint_at(session, pointer.x, pointer.y, None)
            {
                if shared_update.is_some()
                    || session.doc().elements().arrow_route(start, end).is_some()
                {
                    let style = self.new_style.clone();
                    let command = if let Some((existing_id, _)) = shared_update {
                        Command::AddArrowWithSharedStart {
                            existing_id,
                            start,
                            end,
                            style,
                        }
                    } else {
                        Command::AddArrow { start, end, style }
                    };
                    if lineto_log::with_op(op, || commit_gesture(session, command)) {
                        result = "committed";
                        reason = None;
                    } else {
                        reason = Some("command_rejected");
                    }
                } else {
                    reason = Some("invalid_arrow");
                }
            } else if !matches!(tool, Tool::Connect) {
                reason = Some("tool_changed");
            }
            log_arrow_end(op, "connect", result, reason);
        }
        if let Some(mut draft) = self.arrow_body.take() {
            draft.update(session.doc().elements(), pointer);
            let op = draft.op;
            let mut result = "no_change";
            let mut reason = Some("unchanged");
            if let Some((start, end)) = draft.endpoints {
                if lineto_log::with_op(op, || {
                    commit_gesture(
                        session,
                        Command::SetArrowEndpoints {
                            id: draft.id,
                            start,
                            end,
                        },
                    )
                }) {
                    result = "committed";
                    reason = None;
                } else {
                    reason = Some("command_rejected");
                }
            }
            log_arrow_end(op, "body_drag", result, reason);
        }
        if let Some(mut draft) = self.arrow_edit.take() {
            draft.update(self.edited_arrow_endpoint_at(session, pointer, draft.id));
            let op = draft.op;
            let mut result = "no_change";
            let mut reason = Some("unchanged");
            if draft.valid
                && matches!(session.doc().elements().get(draft.id).map(|e| &e.kind),
                    Some(ElementKind::Arrow { start, end, .. }) if (*start, *end) == draft.original)
            {
                if lineto_log::with_op(op, || {
                    commit_gesture(
                        session,
                        Command::SetArrowEndpoints {
                            id: draft.id,
                            start: draft.endpoints.0,
                            end: draft.endpoints.1,
                        },
                    )
                }) {
                    result = "committed";
                    reason = None;
                } else {
                    reason = Some("command_rejected");
                }
            } else if !draft.valid {
                reason = Some("invalid_arrow");
            }
            log_arrow_end(op, "endpoint_drag", result, reason);
        }
    }

    fn finish_resize(&mut self, session: &mut Session) {
        if let Some(draft) = self.resizing.take()
            && session
                .doc()
                .elements()
                .get(draft.id)
                .is_some_and(|e| e.bounds() == draft.original)
        {
            commit_gesture(
                session,
                Command::Resize {
                    id: draft.id,
                    bounds: draft.bounds,
                },
            );
        }
    }

    fn resize_hit(
        &self,
        session: &Session,
        origin: Pos2,
        pointer: Pos2,
    ) -> Option<(ElementId, bool, Rect, (i8, i8))> {
        let id = *session.selection().ids().first()?;
        let element = session.doc().elements().get(id).filter(|e| !e.locked)?;
        if session
            .doc()
            .elements()
            .frame_of(id)
            .is_some_and(|(_, clip)| !self.screen_rect(origin, clip).contains(pointer))
        {
            return None;
        }
        let (bounds, preserve_ratio) = match element.kind {
            ElementKind::Shape { kind, bounds, .. } => (bounds, kind == ShapeKind::Circle),
            ElementKind::Image { bounds, .. } => (bounds, true),
            ElementKind::Frame { bounds, .. } => (bounds, false),
            ElementKind::Webpage { bounds, .. } => (bounds, false),
            _ => return None,
        };
        resize::hit(self.screen_rect(origin, bounds), pointer)
            .map(|h| (id, preserve_ratio, bounds, h))
    }

    /// 正在编辑的形状当前可见 bounds：形状拖动预览优先于缩放草稿与正式文档。
    fn edited_shape_bounds(&self, id: ElementId, original: Rect) -> Rect {
        if let Some(draft) = &self.shape_drag
            && draft.shape_id == id
        {
            return draft.preview_bounds();
        }
        self.resizing
            .as_ref()
            .filter(|draft| draft.id == id)
            .map_or(original, |draft| draft.bounds)
    }

    fn draw_resize_handles(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        session: &Session,
        hover: Option<Pos2>,
    ) {
        let Some(e) = session
            .selection()
            .ids()
            .first()
            .and_then(|id| session.doc().elements().get(*id))
            .filter(|e| {
                !e.locked
                    && (e.is_shape()
                        || matches!(
                            e.kind,
                            ElementKind::Image { .. }
                                | ElementKind::Frame { .. }
                                | ElementKind::Webpage { .. }
                        ))
            })
        else {
            return;
        };
        let bounds = self.edited_shape_bounds(e.id, e.bounds());
        let clipped;
        let painter = if let Some((_, clip)) = session.doc().elements().frame_of(e.id) {
            clipped = painter.with_clip_rect(self.screen_rect(origin, clip));
            &clipped
        } else {
            painter
        };
        let rect = self.screen_rect(origin, bounds);
        let color = color32(self.theme.palette.selection);
        for h in resize::HANDLES {
            let r = ERect::from_center_size(
                resize::handle_position(rect, h),
                Vec2::splat(resize::HANDLE_SIZE),
            );
            painter.rect_filled(r, 1.0, color32(self.theme.palette.background));
            painter.rect_stroke(r, 1.0, Stroke::new(1.0, color), StrokeKind::Inside);
        }
        if let Some(h) = self.resizing.as_ref().map(|d| d.handle).or_else(|| {
            hover
                .filter(|&p| painter.clip_rect().contains(p))
                .and_then(|p| resize::hit(rect, p))
        }) {
            painter.ctx().set_cursor_icon(resize::cursor(h));
        }
    }

    /// 返回命中的元素 id：后画的在上层，从后往前找。
    fn hit_test(&self, session: &Session, x: f64, y: f64) -> Option<ElementId> {
        let elements = session.doc().elements();
        let clips = elements.frame_clips();
        let p = Point::new(x, y);
        for element in elements.iter_rev() {
            if clips.get(&element.id).is_some_and(|clip| !clip.contains(p)) {
                continue;
            }
            match &element.kind {
                ElementKind::Frame { bounds, .. } => {
                    let gap = 5.0 / self.zoom;
                    let edge = bounds.contains(p)
                        && (x - bounds.min_x < gap
                            || bounds.max_x - x < gap
                            || y - bounds.min_y < gap
                            || bounds.max_y - y < gap);
                    let title = Rect::new(
                        bounds.min_x,
                        bounds.min_y - 22.0 / self.zoom,
                        bounds.max_x,
                        bounds.min_y,
                    );
                    if edge || title.contains(p) {
                        return Some(element.id);
                    }
                }
                ElementKind::Stroke { points } => {
                    let point = Point::new(x, y);
                    if stroke_hit(
                        points,
                        Segment::new(point, point),
                        4.0 / self.zoom,
                        &element.style,
                    ) {
                        return Some(element.id);
                    }
                }
                ElementKind::Shape { bounds, .. }
                | ElementKind::Text { bounds, .. }
                | ElementKind::Webpage { bounds, .. }
                | ElementKind::Image { bounds, .. } => {
                    if bounds.contains(lineto_geom::Point::new(x, y)) {
                        return Some(element.id);
                    }
                }
                ElementKind::Arrow { start, end, .. } => {
                    let Some(route) = elements.arrow_route_for(element.id, *start, *end) else {
                        continue;
                    };
                    if route.windows(2).any(|p| {
                        lineto_geom::Segment::new(p[0], p[1]).distance_to_point(Point::new(x, y))
                            < 6.0 / self.zoom
                    }) {
                        return Some(element.id);
                    }
                }
            }
        }
        None
    }

    /// 网格。参照 Excalidraw 的 `strokeGrid`：
    ///
    /// - 细线用虚线，粗线（每 5 格）用实线，两者颜色不同
    /// - 位置按设备像素对齐，避免线落在像素边界被渲染成两行半透明像素
    /// - 缩放过小时跳过细线，避免糊成一片
    fn draw_grid(&self, painter: &egui::Painter, viewport: ERect, origin: Pos2) {
        if !self.preferences.show_grid {
            return;
        }
        let spacing = self.preferences.grid_spacing;
        const GRID_STEP: i64 = 5;

        let cell = spacing * self.zoom;
        let pixels_per_point = painter.ctx().pixels_per_point() as f64;

        let thin_color = color32(self.theme.palette.grid);
        let bold_color = color32(self.theme.palette.grid_bold);
        let thin = Stroke::new(1.0, thin_color);
        let bold = Stroke::new(1.0, bold_color);
        // 虚线长度按屏幕像素给，不随缩放变化，避免缩放时网格"呼吸"。
        let dash = 3.0_f32;
        let gap = 4.0_f32;

        // 文档坐标下的第一条网格线，换算到视口内的像素位置。
        let first_x = (self.offset_x / spacing).floor() as i64;
        let first_y = (self.offset_y / spacing).floor() as i64;
        let cols = (viewport.width() as f64 / cell).ceil() as i64 + 2;
        let rows = (viewport.height() as f64 / cell).ceil() as i64 + 2;

        for i in 0..cols {
            let index = first_x + i;
            let doc_x = index as f64 * spacing;
            let (screen_x, _) = self.to_screen(doc_x, 0.0);
            let x = align_to_pixel(origin.x + screen_x as f32, pixels_per_point);
            let is_bold = index.rem_euclid(GRID_STEP) == 0;
            if !is_bold && cell < 10.0 {
                continue;
            }
            let line = [Pos2::new(x, viewport.min.y), Pos2::new(x, viewport.max.y)];
            if is_bold {
                painter.line_segment(line, bold);
            } else {
                painter.extend(egui::Shape::dashed_line(&line, thin, dash, gap));
            }
        }

        for i in 0..rows {
            let index = first_y + i;
            let doc_y = index as f64 * spacing;
            let (_, screen_y) = self.to_screen(0.0, doc_y);
            let y = align_to_pixel(origin.y + screen_y as f32, pixels_per_point);
            let is_bold = index.rem_euclid(GRID_STEP) == 0;
            if !is_bold && cell < 10.0 {
                continue;
            }
            let line = [Pos2::new(viewport.min.x, y), Pos2::new(viewport.max.x, y)];
            if is_bold {
                painter.line_segment(line, bold);
            } else {
                painter.extend(egui::Shape::dashed_line(&line, thin, dash, gap));
            }
        }
    }

    fn arrow_preview(&self) -> Option<(ElementId, (ArrowEndpoint, ArrowEndpoint))> {
        if let Some(draft) = &self.arrow_body {
            return draft.endpoints.map(|endpoints| (draft.id, endpoints));
        }
        self.arrow_edit
            .as_ref()
            .filter(|d| d.valid)
            .map(|d| (d.id, d.endpoints))
    }

    /// 记录实际提交绘制的文档版本。同一版本、同一预览状态和同一触发操作的重绘不重复记录。
    ///
    /// 正式文档的绘制归属到最近一次真正改变文档的命令或历史操作；
    /// 预览绘制归属到当前预览草稿的操作号，不借用其他操作的编号。
    fn log_render(&mut self, frame: u64, session: &Session, preview: bool) {
        let version = session.doc_version();
        let op = if preview {
            current_op()
                .or_else(|| self.arrow_edit.as_ref().map(|draft| draft.op))
                .or_else(|| self.arrow_body.as_ref().map(|draft| draft.op))
                .or(self.connect_op)
        } else {
            session.last_command_op()
        };
        let state = LoggedRender {
            doc: version,
            preview,
            op,
        };
        if self.logged_render == Some(state) {
            return;
        }
        self.logged_render = Some(state);
        if preview {
            tracing::event!(
                target: "ui",
                tracing::Level::DEBUG,
                event = "render.queued",
                op = op,
                frame = frame,
                doc = version.packed(),
                preview = true
            );
        } else {
            tracing::event!(
                target: "ui",
                tracing::Level::INFO,
                event = "render.queued",
                op = op,
                frame = frame,
                doc = version.packed(),
                preview = false
            );
        }
    }

    fn draw_elements(
        &mut self,
        painter: &egui::Painter,
        origin: Pos2,
        session: &Session,
        arrow_doc: Option<&Document>,
    ) {
        self.image_textures
            .0
            .retain(|_, (data, _)| data.strong_count() != 0);
        let (display, preview) = self.screen_display(session, arrow_doc);
        self.log_render(painter.ctx().cumulative_frame_nr(), session, preview);
        self.paint_display(painter, origin, &display);
    }

    fn screen_display(
        &self,
        session: &Session,
        arrow_doc: Option<&Document>,
    ) -> (lineto_render::Display, bool) {
        let other_preview = self.style_preview.is_some()
            || self.resizing.is_some()
            || self.shape_drag.is_some()
            || self.text_editor.is_open();
        let has_preview = other_preview
            || self.ink.is_some()
            || arrow_doc.is_some()
            || self.arrow_edit.is_some()
            || self.arrow_body.is_some();
        let base_doc = arrow_doc.unwrap_or_else(|| session.doc());
        let mut preview;
        let doc = if other_preview {
            preview = base_doc.clone();
            if let Some((id, style)) = &self.style_preview
                && let Some(e) = preview.elements_mut().get_mut(*id)
            {
                e.style = style.clone();
            }
            if let Some(draft) = &self.shape_drag
                && let Some(e) = preview.elements_mut().get_mut(draft.shape_id)
                && let ElementKind::Shape { bounds, .. } = &mut e.kind
            {
                *bounds = draft.preview_bounds();
            }
            if let Some(draft) = &self.resizing
                && let Some(e) = preview.elements_mut().get_mut(draft.id)
                && let ElementKind::Shape { bounds, .. }
                | ElementKind::Image { bounds, .. }
                | ElementKind::Webpage { bounds, .. }
                | ElementKind::Frame { bounds, .. } = &mut e.kind
            {
                *bounds = draft.bounds;
            }
            if let Some((id, style)) = self.text_editor.preview()
                && let Some(e) = preview.elements_mut().get_mut(id)
            {
                e.style = style;
                if let ElementKind::Shape { text, .. } | ElementKind::Text { text, .. } =
                    &mut e.kind
                {
                    text.clear();
                }
            }
            &preview
        } else {
            base_doc
        };
        (
            lineto_render::build(doc, session.selection().ids()),
            has_preview,
        )
    }

    fn paint_display(
        &mut self,
        painter: &egui::Painter,
        origin: Pos2,
        display: &lineto_render::Display,
    ) {
        let accent = color32(self.theme.palette.selection);

        for (item, clip) in display.items.iter().zip(&display.clips) {
            let clipped;
            let painter = if let Some(clip) = clip {
                clipped = painter.with_clip_rect(self.screen_rect(origin, *clip));
                &clipped
            } else {
                painter
            };
            match item {
                DisplayItem::Webpage {
                    id,
                    bounds,
                    url,
                    selected,
                } => {
                    self.paint_webpage(painter, origin, *bounds, url, Some(*id), *selected);
                }
                DisplayItem::Frame {
                    bounds,
                    name,
                    selected,
                } => {
                    self.paint_frame(painter, origin, *bounds, name, *selected);
                }
                DisplayItem::Image {
                    bounds,
                    data,
                    selected,
                } => {
                    self.paint_image(painter, origin, *bounds, data, Color32::WHITE);
                    if *selected {
                        painter.rect_stroke(
                            self.screen_rect(origin, *bounds),
                            0.0,
                            Stroke::new(1.0, accent),
                            StrokeKind::Outside,
                        );
                    }
                }
                DisplayItem::Stroke {
                    id,
                    points,
                    bounds,
                    style,
                    selected,
                } => {
                    if *selected {
                        painter.rect_stroke(
                            self.screen_rect(origin, *bounds).expand(4.0),
                            0.0,
                            Stroke::new(1.0, accent),
                            StrokeKind::Outside,
                        );
                    }
                    let opacity = if matches!(&self.ink, Some(InkGesture::Eraser { hits, .. }) if hits.contains(id))
                    {
                        0.25
                    } else {
                        1.0
                    };
                    self.paint_stroke(painter, origin, points, style, opacity);
                }
                DisplayItem::Shape(shape) => {
                    let rect = self.screen_rect(origin, shape.bounds);
                    let fill = color32(shape.style.fill);
                    let stroke_color = color32(shape.style.stroke);
                    let stroke = Stroke::new(
                        (shape.style.stroke_width * self.zoom as f32).max(1.0),
                        stroke_color,
                    );

                    if shape.selected {
                        painter.rect_stroke(
                            rect.expand(4.0),
                            0.0,
                            Stroke::new(1.0, accent),
                            StrokeKind::Outside,
                        );
                    }
                    crate::shape_paint::paint(
                        painter,
                        shape.kind,
                        rect,
                        shape.style.corner_radius * self.zoom as f32,
                        fill,
                        stroke,
                    );

                    text_editor::paint_runs(
                        painter,
                        rect,
                        &shape.text,
                        &shape.text_runs,
                        &shape.style,
                        self.zoom as f32,
                    );
                }

                DisplayItem::Text {
                    bounds,
                    text,
                    text_runs,
                    style,
                    selected,
                    ..
                } => {
                    let rect = self.screen_rect(origin, *bounds);
                    if *selected {
                        painter.rect_stroke(
                            rect.expand(4.0),
                            0.0,
                            Stroke::new(1.0, accent),
                            StrokeKind::Outside,
                        );
                    }
                    text_editor::paint_runs(
                        painter,
                        rect,
                        text,
                        text_runs,
                        style,
                        self.zoom as f32,
                    );
                }

                DisplayItem::Arrow(arrow) => {
                    self.paint_arrow_route(
                        painter,
                        origin,
                        &arrow.route,
                        &arrow.style,
                        arrow.selected.then_some(accent.gamma_multiply(0.25)),
                    );
                }
            }
        }
    }

    fn paint_webpage(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        bounds: Rect,
        url: &str,
        id: Option<ElementId>,
        selected: bool,
    ) {
        let rect = self.screen_rect(origin, bounds);
        let palette = self.theme.palette;
        let color = color32(palette.on_surface);
        let border = color32(if selected {
            palette.selection
        } else {
            palette.border
        });
        painter.rect(
            rect,
            6.0,
            color32(palette.island),
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let painter = painter.with_clip_rect(rect.shrink(1.0));
        let font = crate::ui_style::font(painter.ctx(), self.theme.typography.ui_size);
        painter.text(
            rect.min + Vec2::new(10.0, 8.0),
            egui::Align2::LEFT_TOP,
            url,
            font.clone(),
            color,
        );
        if let Some(id) = id {
            let active = self.webpage.active == Some(id);
            let (primary, browser) = crate::webpage::buttons(rect, active);
            for (button, label) in [
                (
                    Some(primary),
                    if active {
                        "退出网页"
                    } else {
                        "加载网页"
                    },
                ),
                (browser, "在浏览器中打开"),
            ] {
                if let Some(button) = button {
                    let hover = painter
                        .ctx()
                        .pointer_hover_pos()
                        .is_some_and(|p| button.contains(p));
                    painter.rect(
                        button,
                        4.0,
                        color32(if hover {
                            palette.surface_high
                        } else {
                            palette.surface_mid
                        }),
                        Stroke::new(1.0, color32(palette.border)),
                        StrokeKind::Inside,
                    );
                    painter.text(
                        button.center(),
                        egui::Align2::CENTER_CENTER,
                        label,
                        font.clone(),
                        color,
                    );
                }
            }
            let message = if active && self.webpage.loading {
                Some("正在加载网页…")
            } else {
                self.webpage
                    .error
                    .as_ref()
                    .filter(|(page, _)| *page == id)
                    .map(|(_, message)| message.as_str())
            };
            if let Some(message) = message {
                painter.text(
                    rect.min + Vec2::new(10.0, 76.0),
                    egui::Align2::LEFT_TOP,
                    message,
                    font,
                    color,
                );
            }
        }
    }

    fn paint_frame(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        bounds: Rect,
        name: &str,
        selected: bool,
    ) {
        let rect = self.screen_rect(origin, bounds);
        let color = color32(if selected {
            self.theme.palette.selection
        } else {
            self.theme.palette.on_surface
        });
        painter.rect_stroke(rect, 2.0, Stroke::new(1.0, color), StrokeKind::Inside);
        let title = ERect::from_min_max(
            Pos2::new(rect.min.x, rect.min.y - 22.0),
            Pos2::new(rect.max.x, rect.min.y),
        );
        painter.with_clip_rect(title).text(
            title.left_center() + Vec2::new(3.0, 0.0),
            egui::Align2::LEFT_CENTER,
            name,
            crate::ui_style::font(painter.ctx(), self.theme.typography.ui_size),
            color,
        );
    }

    fn paint_image(
        &mut self,
        painter: &egui::Painter,
        origin: Pos2,
        bounds: Rect,
        data: &std::sync::Arc<lineto_doc::RasterImage>,
        tint: Color32,
    ) {
        let rect = self.screen_rect(origin, bounds);
        if !painter.clip_rect().intersects(rect) {
            return;
        }
        let key = std::sync::Arc::as_ptr(data) as usize;
        let (_, texture) = self.image_textures.0.entry(key).or_insert_with(|| {
            let [width, height] = data.size().map(|side| side as usize);
            let limit = painter.ctx().input(|input| input.max_texture_side).max(1);
            let shrink = width.max(height).div_ceil(limit).max(1);
            let size = [width.div_ceil(shrink), height.div_ceil(shrink)];
            let image = if shrink == 1 {
                egui::ColorImage::from_rgba_unmultiplied(size, data.rgba())
            } else {
                let mut pixels = Vec::with_capacity(size[0] * size[1]);
                for y in (0..height).step_by(shrink) {
                    for x in (0..width).step_by(shrink) {
                        let i = (y * width + x) * 4;
                        let p = &data.rgba()[i..i + 4];
                        pixels.push(Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]));
                    }
                }
                egui::ColorImage::new(size, pixels)
            };
            (
                std::sync::Arc::downgrade(data),
                painter
                    .ctx()
                    .load_texture("canvas image", image, egui::TextureOptions::LINEAR),
            )
        });
        painter.image(
            texture.id(),
            rect,
            ERect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            tint,
        );
    }

    fn paint_stroke(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        points: &[Point],
        style: &Style,
        opacity: f32,
    ) {
        let screen = |p: &Point| {
            let (x, y) = self.to_screen(p.x, p.y);
            origin + egui::vec2(x as f32, y as f32)
        };
        brush::paint(painter, points, screen, style, self.zoom as f32, opacity);
    }

    fn draw_ink_cursor(&self, painter: &egui::Painter, pos: Pos2, tool: Tool) {
        let theme = self.theme.palette;
        let outline = Stroke::new(1.0, color32(theme.on_surface));
        let backdrop = Stroke::new(3.0, Color32::WHITE);
        match tool {
            Tool::Pen => {
                let style = match &self.ink {
                    Some(InkGesture::Pen { style, .. }) => style,
                    _ => &self.new_style,
                };
                let width = (style.stroke_width * self.zoom as f32).clamp(0.5, 512.0);
                if width >= 3.0 || style.brush.kind == BrushKind::Laser {
                    let ink = brush::color(style.stroke);
                    painter.circle_stroke(pos, (width * 0.5).max(2.0), backdrop);
                    painter.circle_stroke(pos, (width * 0.5).max(2.0), Stroke::new(1.0, ink));
                } else {
                    painter.circle_filled(pos, 1.8, Color32::WHITE);
                    painter.circle_filled(pos, 1.1, outline.color);
                }
                if self.ink.is_none() {
                    let center = pos + egui::vec2(11.0, -11.0);
                    painter.circle_filled(center, 10.0, Color32::WHITE);
                    crate::ui_icons::ToolbarIcon::Pen.paint(painter, center, outline.color);
                }
            }
            Tool::Eraser => {
                let radius = match self.ink {
                    Some(InkGesture::Eraser { radius, .. }) => radius,
                    _ => self.eraser_radius,
                };
                painter.circle_stroke(pos, radius, backdrop);
                painter.circle_stroke(pos, radius, outline);
                painter.circle_filled(pos, 1.0, outline.color);
            }
            _ => return,
        }
        painter.ctx().set_cursor_icon(egui::CursorIcon::None);
    }

    fn paint_arrow_route(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        route: &[Point],
        style: &Style,
        highlight: Option<Color32>,
    ) {
        let points: Vec<_> = route
            .iter()
            .map(|p| {
                let (x, y) = self.to_screen(p.x, p.y);
                origin + egui::vec2(x as f32, y as f32)
            })
            .collect();
        let color = color32(style.stroke);
        // 可见箭身线宽使用屏幕点。
        const ARROW_STROKE_WIDTH: std::ops::RangeInclusive<f32> = 0.75..=12.0;
        let width = (style.stroke_width * self.zoom as f32)
            .clamp(*ARROW_STROKE_WIDTH.start(), *ARROW_STROKE_WIDTH.end());
        if let Some(accent) = highlight {
            painter.add(egui::Shape::line(
                points.clone(),
                Stroke::new(width + 4.0, accent),
            ));
        }
        let stroke = Stroke::new(width, color);
        draw_dashed_line(
            painter,
            &points,
            stroke,
            style.stroke_style,
            self.zoom as f32,
        );
        if matches!(style.arrow_head, ArrowHead::End | ArrowHead::Both)
            && let [.., a, b] = points.as_slice()
        {
            self.draw_arrow_head(painter, *a, *b, color, width);
        }
        if style.arrow_head == ArrowHead::Both
            && let [a, b, ..] = points.as_slice()
        {
            self.draw_arrow_head(painter, *b, *a, color, width);
        }
    }

    fn draw_arrow_head(
        &self,
        painter: &egui::Painter,
        start: Pos2,
        end: Pos2,
        color: Color32,
        stroke_width: f32,
    ) {
        let dir = end - start;
        let len = dir.length();
        if len < 1.0 {
            return;
        }
        let unit = dir / len;
        // 箭头头随线宽和缩放增长，但始终留出箭身；线越粗，头越明显。
        const HEAD_LENGTH_AT_UNIT_ZOOM: f32 = 10.0;
        const HEAD_LENGTH_PER_STROKE_WIDTH: f32 = 2.5;
        const MAX_HEAD_SEGMENT_SHARE: f32 = 0.85;
        let size = (HEAD_LENGTH_AT_UNIT_ZOOM * self.zoom as f32
            + stroke_width * HEAD_LENGTH_PER_STROKE_WIDTH)
            .clamp(5.0, 34.0)
            .min(len * MAX_HEAD_SEGMENT_SHARE);
        let normal = egui::vec2(-unit.y, unit.x);
        let base = end - unit * size;
        let left = base + normal * (size * 0.5);
        let right = base - normal * (size * 0.5);
        painter.add(egui::Shape::convex_polygon(
            vec![end, left, right],
            color,
            Stroke::NONE,
        ));
    }

    fn connection_preview(&self, session: &Session, x: f64, y: f64) -> Option<ConnectionPreview> {
        let start = self.connecting_from?;
        let end = self.arrow_endpoint_at(session, x, y, None)?;
        let (route, shared_doc) = if let Some((existing_id, _)) = self.connect_shared_update {
            let (doc, id) = session
                .preview_arrow_change(&Command::AddArrowWithSharedStart {
                    existing_id,
                    start,
                    end,
                    style: self.new_style.clone(),
                })
                .ok()?;
            let route = doc.elements().arrow_route_for(id, start, end)?;
            (route, Some(doc))
        } else {
            (session.doc().elements().arrow_route(start, end)?, None)
        };
        Some(ConnectionPreview {
            end,
            route,
            shared_doc,
        })
    }

    fn draw_connection_preview(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        session: &Session,
        preview: &ConnectionPreview,
    ) {
        if let Some(e) = preview
            .end
            .binding()
            .and_then(|id| session.doc().elements().get(id))
        {
            painter.rect_stroke(
                self.screen_rect(origin, e.bounds()).expand(4.0),
                0.0,
                Stroke::new(1.5, color32(self.theme.palette.selection)),
                StrokeKind::Outside,
            );
        }
        if preview.shared_doc.is_none() {
            self.paint_arrow_route(painter, origin, &preview.route, &self.new_style, None);
        }
        if preview.end.binding().is_some()
            && let Some(point) = preview.route.last()
        {
            let (x, y) = self.to_screen(point.x, point.y);
            self.paint_snap_marker(painter, origin + egui::vec2(x as f32, y as f32));
        }
    }
}

/// 箭头手势开始：分配的操作编号随草稿跨帧保留。
fn log_arrow_begin(op: u64, kind: &'static str, tool: Tool) {
    tracing::event!(
        target: "ui",
        tracing::Level::INFO,
        event = "arrow.drag.begin",
        op = op,
        kind = kind,
        tool = tool.label()
    );
}

/// 箭头手势终态：每次手势只记一次。
fn log_arrow_end(op: u64, kind: &'static str, result: &'static str, reason: Option<&'static str>) {
    match result {
        "committed" => tracing::event!(
            target: "ui",
            tracing::Level::INFO,
            event = "arrow.drag.finished",
            op = op,
            kind = kind,
            result = result
        ),
        _ => tracing::event!(
            target: "ui",
            tracing::Level::INFO,
            event = "arrow.drag.finished",
            op = op,
            kind = kind,
            result = result,
            reason = reason
        ),
    }
}

fn color32(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn draw_dashed_line(
    painter: &egui::Painter,
    points: &[Pos2],
    stroke: Stroke,
    style: StrokeStyle,
    zoom: f32,
) {
    // 线段和空隙用屏幕点，图案只在有限的缩放区间内伸缩。
    const DASH_PATTERN: (f32, f32) = (8.0, 5.0);
    const DOT_PATTERN: (f32, f32) = (1.0, 4.0);
    let (dash, gap) = match style {
        StrokeStyle::Solid => (f32::INFINITY, 0.0),
        StrokeStyle::Dashed => DASH_PATTERN,
        StrokeStyle::Dotted => DOT_PATTERN,
    };
    if dash.is_finite() {
        let scale = zoom.clamp(0.5, 2.0);
        painter.extend(egui::Shape::dashed_line(
            points,
            stroke,
            dash * scale,
            gap * scale,
        ));
    } else if let [a, b] = points {
        painter.line_segment([*a, *b], stroke);
    } else {
        painter.add(egui::Shape::line(points.to_vec(), stroke));
    }
}

/// 把坐标对齐到设备像素中心。1px 线落在像素边界会被左右各画半个半透明像素，
/// 看起来就像消失了。对齐到像素中心可让线完整覆盖一行像素。
fn align_to_pixel(value: f32, pixels_per_point: f64) -> f32 {
    let ppp = pixels_per_point as f32;
    if ppp <= 0.0 {
        return value;
    }
    (value * ppp).round() / ppp
}

#[cfg(test)]
#[path = "canvas_tests.rs"]
mod tests;
