use egui::{Pos2, Rect, Vec2};
use lineto_doc::ElementId;

/// Geometry in egui points relative to the desktop window's content.
pub struct WebPreview<'a> {
    pub id: ElementId,
    pub url: &'a str,
    pub bounds: Rect,
    pub clip: Rect,
    pub pixels_per_point: f32,
}

pub enum WebPreviewEvent {
    Loading,
    Loaded,
    Exit,
    Failed(String),
}

pub trait WebPreviewHost {
    fn update(&mut self, frame: &eframe::Frame, preview: Option<WebPreview<'_>>)
    -> WebPreviewEvent;
}

#[derive(Debug, Default)]
pub(crate) struct WebpageState {
    pub placement: Option<String>,
    pub active: Option<ElementId>,
    pub loading: bool,
    pub error: Option<(ElementId, String)>,
    pub open_external: Option<String>,
    pub viewport: Option<Rect>,
}

pub(crate) fn buttons(rect: Rect, active: bool) -> (Rect, Option<Rect>) {
    let height = 28.0;
    let y = rect.top() + 32.0;
    let left = rect.left() + 10.0;
    let width = (rect.width() - 20.0).max(1.0);
    let primary = Rect::from_min_size(Pos2::new(left, y), Vec2::new(width.min(92.0), height));
    let browser = (!active && width >= 218.0).then(|| {
        Rect::from_min_size(
            Pos2::new(primary.right() + 8.0, y),
            Vec2::new(118.0, height),
        )
    });
    (primary, browser)
}

pub(crate) fn body(rect: Rect) -> Rect {
    Rect::from_min_max(
        Pos2::new(rect.left() + 1.0, rect.top() + 68.0),
        rect.max - Vec2::splat(1.0),
    )
}
