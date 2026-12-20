//! 普通形状拖动草稿：只保存拖动起点与当前指针，不持有 Document。
use lineto_doc::ElementId;
use lineto_geom::{Point, Rect};

/// 拖动期间锁定在屏幕上的吸附阈值（逻辑点），与旧箭头吸附保持一致。
pub(super) const SNAP_RADIUS_POINTS: f64 = 14.0;

#[derive(Clone, Copy, Debug)]
pub(super) struct ShapeDragDraft {
    pub shape_id: ElementId,
    pub original_bounds: Rect,
    pub press_doc: Point,
    pub current_doc: Point,
    pub locked_zoom: f64,
}

impl ShapeDragDraft {
    pub(super) fn new(
        shape_id: ElementId,
        original_bounds: Rect,
        press_doc: Point,
        locked_zoom: f64,
    ) -> Self {
        Self {
            shape_id,
            original_bounds,
            press_doc,
            current_doc: press_doc,
            locked_zoom,
        }
    }

    pub(super) fn update(&mut self, doc_x: f64, doc_y: f64) {
        self.current_doc = Point::new(doc_x, doc_y);
    }

    pub(super) fn delta(&self) -> (f64, f64) {
        (
            self.current_doc.x - self.press_doc.x,
            self.current_doc.y - self.press_doc.y,
        )
    }

    pub(super) fn preview_bounds(&self) -> Rect {
        let (dx, dy) = self.delta();
        Rect::new(
            self.original_bounds.min_x + dx,
            self.original_bounds.min_y + dy,
            self.original_bounds.max_x + dx,
            self.original_bounds.max_y + dy,
        )
    }

    pub(super) fn snap_threshold(&self) -> f64 {
        SNAP_RADIUS_POINTS / self.locked_zoom
    }
}
