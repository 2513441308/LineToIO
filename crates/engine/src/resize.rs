//! One-shot resizing in document coordinates. Handle hit sizes remain a UI policy.

use lineto_doc::{ElementId, ElementKind, ShapeKind};
use lineto_geom::{Point, Rect};
use lineto_log::DocVersion;

use crate::{Command, CommandOutcome, Session, SessionId};

#[derive(Debug)]
pub struct ResizeGesture {
    session: SessionId,
    version: DocVersion,
    id: ElementId,
    original: Rect,
    bounds: Rect,
    start: Point,
    handle: (i8, i8),
    preserve_ratio: bool,
}

impl ResizeGesture {
    /// `handle` identifies a corner or edge: -1 for min, 1 for max, and 0 for neither.
    pub fn begin(session: &Session, id: ElementId, handle: (i8, i8), start: Point) -> Option<Self> {
        if handle == (0, 0)
            || !(-1..=1).contains(&handle.0)
            || !(-1..=1).contains(&handle.1)
            || !start.x.is_finite()
            || !start.y.is_finite()
        {
            return None;
        }
        let (original, preserve_ratio) = resize_target(session, id)?;
        Some(Self {
            session: session.id(),
            version: session.doc_version(),
            id,
            original,
            bounds: original,
            start,
            handle,
            preserve_ratio,
        })
    }

    pub fn target_bounds(session: &Session, id: ElementId) -> Option<Rect> {
        resize_target(session, id).map(|(bounds, _)| bounds)
    }

    pub fn id(&self) -> ElementId {
        self.id
    }

    pub fn handle(&self) -> (i8, i8) {
        self.handle
    }

    pub fn preview_bounds(&self) -> Rect {
        self.bounds
    }

    pub fn is_current(&self, session: &Session) -> bool {
        self.session == session.id() && self.version == session.doc_version()
    }

    pub fn update(&mut self, pointer: Point) {
        if let Some(bounds) = self.bounds_at(pointer) {
            self.bounds = bounds;
        }
    }

    pub fn finish(self, session: &mut Session, pointer: Point) -> CommandOutcome {
        if !self.is_current(session) {
            return CommandOutcome::Rejected {
                reason: "stale_gesture",
            };
        }
        let Some(bounds) = self.bounds_at(pointer) else {
            return CommandOutcome::Rejected {
                reason: "invalid_parameters",
            };
        };
        session.execute(Command::Resize {
            id: self.id,
            bounds,
        })
    }

    fn bounds_at(&self, pointer: Point) -> Option<Rect> {
        let (dx, dy) = (pointer.x - self.start.x, pointer.y - self.start.y);
        if !dx.is_finite() || !dy.is_finite() {
            return None;
        }
        if !self.preserve_ratio {
            return Some(self.original.resized(
                self.handle,
                dx,
                dy,
                ShapeKind::MIN_INTERACTIVE_SIZE,
            ));
        }
        proportional_bounds(self.original, self.handle, dx, dy)
    }
}

fn resize_target(session: &Session, id: ElementId) -> Option<(Rect, bool)> {
    let element = session.doc().elements().get(id).filter(|e| {
        session.doc().elements().is_visible(e) && !session.doc().elements().is_locked(id)
    })?;
    let (bounds, preserve_ratio) = match element.kind {
        ElementKind::Shape { kind, bounds, .. } => (bounds, kind == ShapeKind::Circle),
        ElementKind::Image { bounds, .. } => (bounds, true),
        ElementKind::Frame { bounds, .. } | ElementKind::Webpage { bounds, .. } => (bounds, false),
        _ => return None,
    };
    [bounds.width(), bounds.height()]
        .into_iter()
        .all(|side| side.is_finite() && side > 0.0)
        .then_some((bounds, preserve_ratio))
}

fn proportional_bounds(original: Rect, handle: (i8, i8), dx: f64, dy: f64) -> Option<Rect> {
    let (h, v) = handle;
    let horizontal = dx * f64::from(h);
    let vertical = dy * f64::from(v);
    if horizontal == 0.0 && vertical == 0.0 {
        return Some(original);
    }
    // Dominant displacement drives corners. Edge handles keep the opposite edge midpoint fixed.
    let width = original.width();
    let height = original.height();
    let scale = if v == 0 || (h != 0 && horizontal.abs() >= vertical.abs()) {
        1.0 + horizontal / width
    } else {
        1.0 + vertical / height
    }
    .max(
        (ShapeKind::MIN_INTERACTIVE_SIZE / width)
            .max(ShapeKind::MIN_INTERACTIVE_SIZE / height)
            .min(1.0),
    );
    let axis = |min: f64, max: f64, side: f64, handle| match handle {
        -1 => (max - side, max),
        1 => (min, min + side),
        _ => {
            let center = min * 0.5 + max * 0.5;
            (center - side * 0.5, center + side * 0.5)
        }
    };
    let (left, right) = axis(original.min_x, original.max_x, width * scale, h);
    let (top, bottom) = axis(original.min_y, original.max_y, height * scale, v);
    [left, right, top, bottom]
        .into_iter()
        .all(f64::is_finite)
        .then_some(Rect::new(left, top, right, bottom))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::Style;

    #[test]
    fn proportional_resize_keeps_short_side_at_minimum() -> Result<(), &'static str> {
        let rect = Rect::new(0.0, 0.0, 300.0, 100.0);
        let resized = proportional_bounds(rect, (1, 0), -1000.0, 0.0).ok_or("finite resize")?;
        assert!((resized.height() - ShapeKind::MIN_INTERACTIVE_SIZE).abs() < 1e-9);
        assert!((resized.width() / resized.height() - 3.0).abs() < 1e-9);
        assert_eq!(resized.min_x, rect.min_x);
        assert_eq!(resized.center().y, rect.center().y);
        Ok(())
    }

    #[test]
    fn circle_release_preserves_ratio_and_history_and_rejects_stale_targets()
    -> Result<(), &'static str> {
        let mut session = Session::new();
        let original = Rect::new(100.0, 100.0, 200.0, 200.0);
        session.execute(Command::AddShape {
            kind: ShapeKind::Circle,
            bounds: original,
            style: Style::default(),
        });
        let id = *session.selection().ids().first().ok_or("missing circle")?;
        let start = Point::new(200.0, 200.0);
        let end = Point::new(240.0, 260.0);
        let version = session.doc_version();
        let mut gesture =
            ResizeGesture::begin(&session, id, (1, 1), start).ok_or("draft missing")?;
        let stale = ResizeGesture::begin(&session, id, (1, 1), start).ok_or("draft missing")?;
        assert!(ResizeGesture::begin(&session, id, (2, 0), start).is_none());
        gesture.update(Point::new(230.0, 210.0));
        assert_eq!(
            gesture.preview_bounds(),
            Rect::new(100.0, 100.0, 230.0, 230.0)
        );
        assert_eq!(ResizeGesture::target_bounds(&session, id), Some(original));
        assert_eq!(session.doc_version(), version);
        assert_eq!(
            gesture.finish(&mut session, end),
            CommandOutcome::Applied { changed: vec![id] }
        );
        assert_eq!(
            ResizeGesture::target_bounds(&session, id),
            Some(Rect::new(100.0, 100.0, 260.0, 260.0))
        );
        assert_eq!(
            stale.finish(&mut session, end),
            CommandOutcome::Rejected {
                reason: "stale_gesture"
            }
        );
        session.undo();
        assert_eq!(session.doc_version(), version);
        assert_eq!(ResizeGesture::target_bounds(&session, id), Some(original));
        Ok(())
    }
}
