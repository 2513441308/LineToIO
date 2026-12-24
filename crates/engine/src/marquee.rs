//! A selection-only gesture shared by headless callers and the desktop canvas.

use lineto_geom::{Point, Rect};
use lineto_log::DocVersion;

use crate::{Session, SessionId};

/// A document-coordinate marquee draft. Updating or dropping it never writes
/// document history. Finishing against stale content leaves selection untouched.
#[derive(Debug)]
pub struct MarqueeGesture {
    session: SessionId,
    version: DocVersion,
    start: Point,
    current: Point,
}

impl MarqueeGesture {
    pub fn begin(session: &Session, start: Point) -> Option<Self> {
        (start.x.is_finite() && start.y.is_finite()).then_some(Self {
            session: session.id(),
            version: session.doc_version(),
            start,
            current: start,
        })
    }

    /// Non-finite pointer samples are ignored.
    pub fn update(&mut self, current: Point) {
        if current.x.is_finite() && current.y.is_finite() {
            self.current = current;
        }
    }

    pub fn rect(&self) -> Rect {
        Rect::from_points(self.start, self.current)
    }

    /// Returns false when the gesture does not belong to the current snapshot.
    pub fn finish(self, session: &mut Session) -> bool {
        self.finish_with_mode(session, crate::MarqueeMode::Bounds)
    }

    pub fn finish_with_mode(self, session: &mut Session, mode: crate::MarqueeMode) -> bool {
        if self.session != session.id() || self.version != session.doc_version() {
            return false;
        }
        let hits = crate::elements_in_marquee_with_mode(session.doc(), self.rect(), mode);
        session.selection_mut().set(hits);
        true
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use crate::Command;
    use lineto_doc::{ElementId, ShapeKind, Style};

    fn add_shape(session: &mut Session, x: f64) -> ElementId {
        session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(x, 100.0, x + 140.0, 164.0),
            style: Style::default(),
        });
        session.selection().ids()[0]
    }

    #[test]
    fn marquee_draft_cannot_change_selection_on_stale_or_replaced_content() {
        let mut session = Session::new();
        let id = add_shape(&mut session, 100.0);
        let start = Point::new(245.0, 180.0);
        let end = Point::new(90.0, 90.0);
        let draft = |s: &Session| {
            let mut draft = MarqueeGesture::begin(s, start).expect("finite start");
            draft.update(end);
            draft.update(Point::new(f64::NAN, 0.0));
            assert_eq!(draft.rect(), Rect::new(90.0, 90.0, 245.0, 180.0));
            draft
        };
        let mut other = Session::new();
        let other_id = add_shape(&mut other, 500.0);
        assert_eq!(other.doc_version(), session.doc_version());
        assert!(!draft(&session).finish(&mut other));
        assert_eq!(other.selection().ids(), &[other_id]);
        {
            let _cancelled = draft(&session);
        }
        assert_eq!(session.selection().ids(), &[id]);
        let stale = draft(&session);
        session.execute(Command::SetText {
            id,
            text: "changed".into(),
        });
        session.selection_mut().clear();
        assert!(!stale.finish(&mut session));
        assert!(session.selection().ids().is_empty());
        let stale = draft(&session);
        session.load(session.doc().clone());
        assert!(!stale.finish(&mut session));
        assert!(session.selection().ids().is_empty());
        let version = session.doc_version();
        assert!(draft(&session).finish(&mut session));
        assert_eq!(session.selection().ids(), &[id]);
        assert_eq!(session.doc_version(), version);
        assert!(!session.history().can_undo());
    }
}
