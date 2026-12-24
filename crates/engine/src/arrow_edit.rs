//! Document-coordinate endpoint queries and snapshot-bound arrow editing.

use lineto_doc::{ArrowEndpoint, Document, ElementId, ElementKind};
use lineto_geom::Point;
use lineto_log::DocVersion;

use crate::{Command, CommandOutcome, HitTolerance, Session, SessionId};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowEndpointMode {
    /// New connections use automatic (non-fixed) shape bindings.
    Connect,
    /// An explicitly moved endpoint fixes the anchor and ignores its own arrow.
    Edit(ElementId),
}

/// Query an endpoint at a document coordinate. A zero snap radius disables snap,
/// while other objects still block free placement according to their normal hit area.
pub fn arrow_endpoint_at(
    doc: &Document,
    point: Point,
    tolerance: &HitTolerance,
    snap_radius: f64,
    mode: ArrowEndpointMode,
) -> Option<ArrowEndpoint> {
    if !point.x.is_finite() || !point.y.is_finite() || !snap_radius.is_finite() || snap_radius < 0.0
    {
        return None;
    }
    let elements = doc.elements();
    if snap_radius > 0.0
        && let Some(id) = crate::snap_shape_at(doc, point, snap_radius)
    {
        return match mode {
            ArrowEndpointMode::Connect => Some(ArrowEndpoint::Bound(id)),
            ArrowEndpointMode::Edit(_) => elements.fixed_endpoint_at(id, point),
        };
    }
    crate::hit_test(doc, point, tolerance)
        .and_then(|id| elements.get(id))
        .is_none_or(|e| mode == ArrowEndpointMode::Edit(e.id) || e.is_shape())
        .then_some(ArrowEndpoint::Free(point))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowEditTarget {
    Body,
    Start,
    End,
}

type Endpoints = (ArrowEndpoint, ArrowEndpoint);

/// An arrow edit never changes the session until the release is accepted.
#[derive(Debug)]
pub struct ArrowEditGesture {
    session: SessionId,
    version: DocVersion,
    id: ElementId,
    target: ArrowEditTarget,
    press: Point,
    original: Endpoints,
    visible: (Point, Point),
    preview: Option<Endpoints>,
}

impl ArrowEditGesture {
    pub fn begin(
        session: &Session,
        id: ElementId,
        target: ArrowEditTarget,
        press: Point,
    ) -> Option<Self> {
        if !press.x.is_finite() || !press.y.is_finite() {
            return None;
        }
        let elements = session.doc().elements();
        let element = elements
            .get(id)
            .filter(|e| elements.is_visible(e) && !elements.is_locked(id))?;
        let ElementKind::Arrow { start, end, .. } = element.kind else {
            return None;
        };
        let route = elements.arrow_route_for(id, start, end)?;
        Some(Self {
            session: session.id(),
            version: session.doc_version(),
            id,
            target,
            press,
            original: (start, end),
            visible: (*route.first()?, *route.last()?),
            preview: (target != ArrowEditTarget::Body).then_some((start, end)),
        })
    }

    pub fn id(&self) -> ElementId {
        self.id
    }
    pub fn target(&self) -> ArrowEditTarget {
        self.target
    }
    pub fn is_current(&self, session: &Session) -> bool {
        self.session == session.id() && self.version == session.doc_version()
    }

    pub fn preview_endpoints(&self) -> Option<Endpoints> {
        self.preview
    }

    pub fn update(
        &mut self,
        session: &Session,
        pointer: Point,
        tolerance: &HitTolerance,
        snap_radius: f64,
    ) {
        self.preview = self
            .propose(session, pointer, tolerance, snap_radius)
            .ok()
            .flatten();
    }

    /// Re-evaluate at the actual release coordinate, not the last preview sample.
    pub fn finish(
        self,
        session: &mut Session,
        pointer: Point,
        tolerance: &HitTolerance,
        snap_radius: f64,
    ) -> CommandOutcome {
        match self.propose(session, pointer, tolerance, snap_radius) {
            Ok(Some((start, end))) => session.execute(Command::SetArrowEndpoints {
                id: self.id,
                start,
                end,
            }),
            Ok(None) => CommandOutcome::Unchanged,
            Err(reason) => CommandOutcome::Rejected { reason },
        }
    }

    fn propose(
        &self,
        session: &Session,
        pointer: Point,
        tolerance: &HitTolerance,
        snap_radius: f64,
    ) -> Result<Option<Endpoints>, &'static str> {
        if !self.is_current(session) {
            return Err("stale_gesture");
        }
        if !pointer.x.is_finite() || !pointer.y.is_finite() {
            return Err("invalid_parameters");
        }
        match self.target {
            ArrowEditTarget::Body => {
                let (dx, dy) = (pointer.x - self.press.x, pointer.y - self.press.y);
                let offset = |p: Point| Point::new(p.x + dx, p.y + dy);
                let (start, end) = (offset(self.visible.0), offset(self.visible.1));
                if (start, end) == self.visible {
                    return Ok(None);
                }
                let (start, end) = (ArrowEndpoint::Free(start), ArrowEndpoint::Free(end));
                session
                    .doc()
                    .elements()
                    .arrow_route_for(self.id, start, end)
                    .map(|_| Some((start, end)))
                    .ok_or("invalid_arrow")
            }
            ArrowEditTarget::Start | ArrowEditTarget::End => {
                let endpoint = arrow_endpoint_at(
                    session.doc(),
                    pointer,
                    tolerance,
                    snap_radius,
                    ArrowEndpointMode::Edit(self.id),
                )
                .ok_or("invalid_arrow")?;
                Ok(Some(match self.target {
                    ArrowEditTarget::Start => (endpoint, self.original.1),
                    _ => (self.original.0, endpoint),
                }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::{ShapeKind, Style};
    use lineto_geom::Rect;

    #[test]
    fn endpoint_query_and_arrow_drag_share_release_and_history_rules() -> Result<(), &'static str> {
        let mut session = Session::new();
        session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(100.0, 100.0, 240.0, 164.0),
            style: Style::default(),
        });
        let shape = *session.selection().ids().first().ok_or("missing shape")?;
        let original = (
            ArrowEndpoint::Free(Point::new(420.0, 132.0)),
            ArrowEndpoint::Free(Point::new(320.0, 132.0)),
        );
        session.execute(Command::AddArrow {
            start: original.0,
            end: original.1,
            style: Style::default(),
        });
        let id = *session.selection().ids().first().ok_or("missing arrow")?;
        let tol = HitTolerance::default();
        let close = Point::new(250.0, 132.0);
        assert_eq!(
            arrow_endpoint_at(session.doc(), close, &tol, 14.0, ArrowEndpointMode::Connect),
            Some(ArrowEndpoint::Bound(shape))
        );
        assert_eq!(
            arrow_endpoint_at(session.doc(), close, &tol, 0.0, ArrowEndpointMode::Connect),
            Some(ArrowEndpoint::Free(close))
        );
        let version = session.doc_version();
        let mut end =
            ArrowEditGesture::begin(&session, id, ArrowEditTarget::End, Point::new(320.0, 132.0))
                .ok_or("missing end draft")?;
        end.update(&session, Point::new(290.0, 132.0), &tol, 14.0);
        assert_eq!(
            end.preview_endpoints(),
            Some((original.0, ArrowEndpoint::Free(Point::new(290.0, 132.0))))
        );
        assert_eq!(session.doc_version(), version);
        assert_eq!(
            end.finish(&mut session, close, &tol, 14.0),
            CommandOutcome::Applied { changed: vec![id] }
        );
        let endpoints = |s: &Session| -> Option<Endpoints> {
            match s.doc().elements().get(id)?.kind {
                ElementKind::Arrow { start, end, .. } => Some((start, end)),
                _ => None,
            }
        };
        let bound = (
            original.0,
            ArrowEndpoint::Fixed {
                target: shape,
                direction: Point::new(1.0, 0.0),
            },
        );
        assert_eq!(endpoints(&session), Some(bound));
        let press = Point::new(350.0, 132.0);
        let body = ArrowEditGesture::begin(&session, id, ArrowEditTarget::Body, press)
            .ok_or("missing body draft")?;
        let stale = ArrowEditGesture::begin(&session, id, ArrowEditTarget::Body, press)
            .ok_or("missing body draft")?;
        let release = Point::new(370.0, 182.0);
        assert_eq!(
            body.finish(&mut session, release, &tol, 14.0),
            CommandOutcome::Applied { changed: vec![id] }
        );
        assert_eq!(
            endpoints(&session),
            Some((
                ArrowEndpoint::Free(Point::new(440.0, 182.0)),
                ArrowEndpoint::Free(Point::new(260.0, 182.0))
            ))
        );
        assert_eq!(
            stale.finish(&mut session, release, &tol, 14.0),
            CommandOutcome::Rejected {
                reason: "stale_gesture"
            }
        );
        session.undo();
        assert_eq!(endpoints(&session), Some(bound));
        session.undo();
        assert_eq!(endpoints(&session), Some(original));
        assert_eq!(session.doc_version(), version);
        Ok(())
    }
}
