//! Creation drafts in document coordinates. Desktop click and drag policy lives in the adapter.
use lineto_doc::{ShapeKind, Style};
use lineto_geom::{Point, Rect};

use crate::gesture::{GestureStamp, finite_point, stale};
use crate::{Command, CommandOutcome, Session};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlacementKind {
    Shape(ShapeKind),
    Frame,
}

#[derive(Debug)]
pub struct PlacementGesture {
    stamp: GestureStamp,
    kind: PlacementKind,
    start: Point,
    bounds: Rect,
}

impl PlacementGesture {
    pub fn begin(session: &Session, kind: PlacementKind, start: Point) -> Option<Self> {
        if !finite_point(start) {
            return None;
        }
        let mut draft = Self {
            stamp: GestureStamp::new(session),
            kind,
            start,
            bounds: Rect::from_points(start, start),
        };
        draft.update(start);
        Some(draft)
    }

    pub fn kind(&self) -> PlacementKind {
        self.kind
    }
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    pub fn is_current(&self, session: &Session) -> bool {
        self.stamp.is_current(session)
    }

    pub fn update(&mut self, point: Point) {
        if let Some(bounds) = self.bounds_at(point) {
            self.bounds = bounds;
        }
    }

    fn bounds_at(&self, point: Point) -> Option<Rect> {
        if !finite_point(point) {
            return None;
        }
        let min = ShapeKind::MIN_INTERACTIVE_SIZE;
        let dx = point.x - self.start.x;
        let dy = point.y - self.start.y;
        let end = match self.kind {
            PlacementKind::Frame => point,
            PlacementKind::Shape(ShapeKind::Circle) => {
                let side = dx.abs().max(dy.abs()).max(min);
                Point::new(
                    self.start.x + side.copysign(dx),
                    self.start.y + side.copysign(dy),
                )
            }
            PlacementKind::Shape(_) => {
                let clamp = |d: f64| if d < 0.0 { d.min(-min) } else { d.max(min) };
                Point::new(self.start.x + clamp(dx), self.start.y + clamp(dy))
            }
        };
        let bounds = Rect::from_points(self.start, end);
        (finite_point(end) && bounds.width().is_finite() && bounds.height().is_finite())
            .then_some(bounds)
    }

    pub fn finish(self, session: &mut Session, release: Point, style: Style) -> CommandOutcome {
        if !self.is_current(session) {
            return stale();
        }
        let Some(bounds) = self.bounds_at(release) else {
            return CommandOutcome::Rejected {
                reason: "invalid_parameters",
            };
        };
        session.execute(match self.kind {
            PlacementKind::Frame => Command::AddFrame { bounds },
            PlacementKind::Shape(kind) => Command::AddShape {
                kind,
                bounds,
                style,
            },
        })
    }

    pub fn place_centered(
        session: &mut Session,
        kind: ShapeKind,
        center: Point,
        [width, height]: [f64; 2],
        style: Style,
    ) -> CommandOutcome {
        let bounds = Rect::new(
            center.x - width / 2.0,
            center.y - height / 2.0,
            center.x + width / 2.0,
            center.y + height / 2.0,
        );
        session.execute(Command::AddShape {
            kind,
            bounds,
            style,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_release_does_not_commit_the_last_valid_preview() -> Result<(), &'static str> {
        let mut session = Session::new();
        let start = Point::new(-1e308, -1e308);
        let kind = PlacementKind::Shape(ShapeKind::Rect);
        let draft = PlacementGesture::begin(&session, kind, start).ok_or("finite start")?;
        assert_eq!(
            draft.finish(&mut session, Point::new(1e308, 1e308), Style::default()),
            CommandOutcome::Rejected {
                reason: "invalid_parameters"
            }
        );
        assert!(session.doc().is_empty());
        assert!(!session.history().can_undo());
        Ok(())
    }
}
