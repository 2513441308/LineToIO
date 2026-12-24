//! Snapshot-bound shape translation. The UI supplies document coordinates and
//! the snap radius converted at press time; only a successful release edits.

use lineto_doc::{ElementId, ElementKind};
use lineto_geom::{Point, Rect};
use lineto_log::DocVersion;

use crate::{Command, CommandOutcome, Session, SessionId};

#[derive(Debug)]
pub struct ShapeDragGesture {
    session: SessionId,
    version: DocVersion,
    shape_id: ElementId,
    original_bounds: Rect,
    press: Point,
    current: Point,
    snap_threshold: f64,
}

impl ShapeDragGesture {
    pub fn begin(
        session: &Session,
        shape_id: ElementId,
        press: Point,
        snap_threshold: f64,
    ) -> Option<Self> {
        if !press.x.is_finite()
            || !press.y.is_finite()
            || !snap_threshold.is_finite()
            || snap_threshold < 0.0
        {
            return None;
        }
        let shape = session.doc().elements().get(shape_id)?;
        let ElementKind::Shape { bounds, .. } = shape.kind else {
            return None;
        };
        (session.doc().elements().is_visible(shape)
            && !session.doc().elements().is_locked(shape_id))
        .then_some(Self {
            session: session.id(),
            version: session.doc_version(),
            shape_id,
            original_bounds: bounds,
            press,
            current: press,
            snap_threshold,
        })
    }

    pub fn shape_id(&self) -> ElementId {
        self.shape_id
    }

    pub fn original_bounds(&self) -> Rect {
        self.original_bounds
    }

    pub fn press(&self) -> Point {
        self.press
    }

    pub fn current(&self) -> Point {
        self.current
    }

    pub fn snap_threshold(&self) -> f64 {
        self.snap_threshold
    }

    pub fn is_current(&self, session: &Session) -> bool {
        self.session == session.id() && self.version == session.doc_version()
    }

    /// Invalid pointer samples leave the last valid preview intact.
    pub fn update(&mut self, pointer: Point) {
        if self.displacement(pointer).is_some() {
            self.current = pointer;
        }
    }

    pub fn preview_bounds(&self) -> Rect {
        self.bounds_at(self.current.x - self.press.x, self.current.y - self.press.y)
    }

    /// Consume the draft at the actual release point, not the last preview
    /// sample. Dropping the draft instead cancels without changing the session.
    pub fn finish(self, session: &mut Session, release: Point) -> CommandOutcome {
        if !self.is_current(session) {
            return CommandOutcome::Rejected {
                reason: "stale_gesture",
            };
        }
        let Some((dx, dy)) = self.displacement(release) else {
            return CommandOutcome::Rejected {
                reason: "invalid_parameters",
            };
        };
        if dx == 0.0 && dy == 0.0 {
            return CommandOutcome::Unchanged;
        }
        let command = if self.snap_threshold > 0.0 {
            Command::TranslateShapeAndSnap {
                shape_id: self.shape_id,
                dx,
                dy,
                snap_threshold: self.snap_threshold,
            }
        } else {
            Command::Translate {
                ids: vec![self.shape_id],
                dx,
                dy,
            }
        };
        session.execute(command)
    }

    fn bounds_at(&self, dx: f64, dy: f64) -> Rect {
        let b = self.original_bounds;
        Rect::new(b.min_x + dx, b.min_y + dy, b.max_x + dx, b.max_y + dy)
    }

    fn displacement(&self, pointer: Point) -> Option<(f64, f64)> {
        let (dx, dy) = (pointer.x - self.press.x, pointer.y - self.press.y);
        let b = self.bounds_at(dx, dy);
        [dx, dy, b.min_x, b.min_y, b.max_x, b.max_y]
            .into_iter()
            .all(f64::is_finite)
            .then_some((dx, dy))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::{ArrowEndpoint, ShapeKind, Style};

    fn add_shape(session: &mut Session, x: f64) -> Result<ElementId, &'static str> {
        session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(x, 100.0, x + 140.0, 164.0),
            style: Style::default(),
        });
        session
            .selection()
            .ids()
            .first()
            .copied()
            .ok_or("missing shape")
    }

    #[test]
    fn release_coordinates_drive_snap_and_one_undo_restores_both_records()
    -> Result<(), &'static str> {
        let mut session = Session::new();
        let target = add_shape(&mut session, 100.0)?;
        let source = add_shape(&mut session, 600.0)?;
        let free = Point::new(395.0, 132.0);
        session.execute(Command::AddArrow {
            start: ArrowEndpoint::Bound(source),
            end: ArrowEndpoint::Free(free),
            style: Style::default(),
        });
        let arrow = *session.selection().ids().first().ok_or("missing arrow")?;
        let mut drag = ShapeDragGesture::begin(&session, target, Point::new(170.0, 132.0), 14.0)
            .ok_or("missing draft")?;
        let version = session.doc_version();
        drag.update(Point::new(300.0, 132.0));
        drag.update(Point::new(f64::NAN, 132.0));
        assert_eq!(drag.preview_bounds(), Rect::new(230.0, 100.0, 370.0, 164.0));
        assert_eq!(session.doc_version(), version);
        let bounds = |s: &Session| s.doc().elements().get(target).map(|e| e.bounds());
        let endpoints = |s: &Session| {
            s.doc().elements().get(arrow).and_then(|e| match e.kind {
                ElementKind::Arrow { start, end, .. } => Some((start, end)),
                _ => None,
            })
        };
        let original = Some(Rect::new(100.0, 100.0, 240.0, 164.0));
        assert_eq!(bounds(&session), original);
        assert_eq!(
            endpoints(&session),
            Some((ArrowEndpoint::Bound(source), ArrowEndpoint::Free(free)))
        );
        assert_eq!(
            drag.finish(&mut session, Point::new(320.0, 132.0)),
            CommandOutcome::Applied {
                changed: vec![target, arrow]
            }
        );
        assert_eq!(
            bounds(&session),
            Some(Rect::new(250.0, 100.0, 390.0, 164.0))
        );
        assert_eq!(
            endpoints(&session),
            Some((ArrowEndpoint::Bound(source), ArrowEndpoint::Bound(target)))
        );
        session.undo();
        assert_eq!(session.doc_version(), version);
        assert_eq!(bounds(&session), original);
        assert_eq!(
            endpoints(&session),
            Some((ArrowEndpoint::Bound(source), ArrowEndpoint::Free(free)))
        );
        Ok(())
    }

    #[test]
    fn drag_rejects_stale_snapshots_and_invalid_release_without_mutation()
    -> Result<(), &'static str> {
        let mut session = Session::new();
        let id = add_shape(&mut session, 100.0)?;
        let mut other = Session::new();
        assert_eq!(add_shape(&mut other, 100.0)?, id);
        let origin = Point::new(170.0, 132.0);
        let end = Point::new(320.0, 132.0);
        let begin =
            |s: &Session| ShapeDragGesture::begin(s, id, origin, 0.0).ok_or("missing draft");
        let stale = CommandOutcome::Rejected {
            reason: "stale_gesture",
        };
        let version = session.doc_version();
        assert_eq!(version, other.doc_version());
        assert_eq!(begin(&session)?.finish(&mut other, end), stale);
        assert_eq!(other.doc_version(), version);
        assert_eq!(
            begin(&session)?.finish(&mut session, origin),
            CommandOutcome::Unchanged
        );
        assert_eq!(
            begin(&session)?.finish(&mut session, Point::new(f64::INFINITY, 0.0)),
            CommandOutcome::Rejected {
                reason: "invalid_parameters"
            }
        );
        assert_eq!(session.doc_version(), version);
        let before_edit = begin(&session)?;
        session.execute(Command::SetText {
            id,
            text: "edited in parallel".into(),
        });
        let before_load = begin(&session)?;
        let version = session.doc_version();
        assert_eq!(before_edit.finish(&mut session, end), stale);
        assert_eq!(session.doc_version(), version);
        session.load(session.doc().clone());
        assert_eq!(before_load.finish(&mut session, end), stale);
        assert!(!session.history().can_undo());
        Ok(())
    }
}
