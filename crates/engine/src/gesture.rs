//! Common snapshot guard for draft-only editing tools.
use lineto_geom::Point;
use lineto_log::DocVersion;

use crate::{CommandOutcome, Session, SessionId};

#[derive(Debug)]
pub(crate) struct GestureStamp(SessionId, DocVersion);

impl GestureStamp {
    pub(crate) fn new(session: &Session) -> Self {
        Self(session.id(), session.doc_version())
    }
    pub(crate) fn is_current(&self, session: &Session) -> bool {
        self.0 == session.id() && self.1 == session.doc_version()
    }
}

pub(crate) fn finite_point(point: Point) -> bool {
    point.x.is_finite() && point.y.is_finite()
}

pub(crate) fn stale() -> CommandOutcome {
    CommandOutcome::Rejected {
        reason: "stale_gesture",
    }
}
