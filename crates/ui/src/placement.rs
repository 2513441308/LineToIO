//! 创建手势仅保存草稿，释放时才创建文档元素。
use lineto_doc::ShapeKind;
use lineto_geom::{Point, Rect};

#[derive(Debug)]
pub(super) struct Placement {
    pub kind: ShapeKind,
    start: Point,
    pub bounds: Rect,
}
impl Placement {
    pub fn new(kind: ShapeKind, x: f64, y: f64) -> Self {
        let start = Point::new(x, y);
        Self {
            kind,
            start,
            bounds: Rect::new(
                x,
                y,
                x + ShapeKind::MIN_INTERACTIVE_SIZE,
                y + ShapeKind::MIN_INTERACTIVE_SIZE,
            ),
        }
    }
    pub fn update(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        let dx = x - self.start.x;
        let dy = y - self.start.y;
        if self.kind == ShapeKind::Circle {
            let side = dx.abs().max(dy.abs()).max(ShapeKind::MIN_INTERACTIVE_SIZE);
            let end = Point::new(
                self.start.x + side.copysign(dx),
                self.start.y + side.copysign(dy),
            );
            if end.x.is_finite() && end.y.is_finite() {
                self.bounds = Rect::from_points(self.start, end);
            }
            return;
        }
        let end = Point::new(
            self.start.x
                + if dx < 0.0 {
                    dx.min(-ShapeKind::MIN_INTERACTIVE_SIZE)
                } else {
                    dx.max(ShapeKind::MIN_INTERACTIVE_SIZE)
                },
            self.start.y
                + if dy < 0.0 {
                    dy.min(-ShapeKind::MIN_INTERACTIVE_SIZE)
                } else {
                    dy.max(ShapeKind::MIN_INTERACTIVE_SIZE)
                },
        );
        self.bounds = Rect::from_points(self.start, end);
    }
}
