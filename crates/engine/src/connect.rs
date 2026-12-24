//! New connection drafts, including the existing shared-anchor policy.
use lineto_doc::{ArrowEndpoint, Document, ElementId, ElementKind, Style};
use lineto_geom::Point;

use crate::gesture::{GestureStamp, finite_point, stale};
use crate::{ArrowEndpointMode, Command, CommandOutcome, HitTolerance, Session, arrow_endpoint_at};

type SharedStart = (ArrowEndpoint, Point, Option<ElementId>);

/// Resolve eligible shared starts using explicit document-unit tolerances.
pub fn shared_arrow_start(
    doc: &Document,
    point: Point,
    radius: f64,
    snap_radius: f64,
) -> Option<SharedStart> {
    if !finite_point(point)
        || !radius.is_finite()
        || radius < 0.0
        || !snap_radius.is_finite()
        || snap_radius < 0.0
    {
        return None;
    }
    let elements = doc.elements();
    let source = (snap_radius > 0.0)
        .then(|| crate::snap_shape_at(doc, point, snap_radius))
        .flatten();
    let mut best = None::<(f64, ArrowEndpoint, Point, Option<ElementId>)>;
    for element in elements.visible_in_draw_order().rev() {
        if elements.is_locked(element.id) {
            continue;
        }
        let ElementKind::Arrow { start, end, .. } = element.kind else {
            continue;
        };
        // 命中图形时，只复用属于该图形的起点，避免被邻近的自由点或其他图形抢走。
        if source.is_some_and(|id| start.binding() != Some(id)) {
            continue;
        }
        // 先以文档端点粗筛；只有可能命中时才计算绕行路线。
        let Some((actual, _)) = elements.arrow_points_for(element.id, start, end) else {
            continue;
        };
        if actual.distance(point) > radius && start.binding().is_none() {
            continue;
        }
        let Some(visible) = elements
            .arrow_route_for(element.id, start, end)
            .and_then(|route| route.first().copied())
        else {
            continue;
        };
        let distance = visible.distance(point);
        if distance > radius || best.as_ref().is_some_and(|(old, ..)| distance >= *old) {
            continue;
        }
        let shared = match start {
            ArrowEndpoint::Bound(id) => elements.fixed_endpoint_at(id, visible),
            ArrowEndpoint::Fixed { target, .. } if actual != visible => {
                elements.fixed_endpoint_at(target, visible)
            }
            other => Some(other),
        };
        if let Some(shared) = shared {
            // 只有已登记的共享成员或自动绑定箭头转为固定锚点时，才把复用结果登记为共享；
            // 普通 Fixed 箭头仍按原样复用，不能被自动并入共享组。
            let update = match (start, shared) {
                (ArrowEndpoint::Fixed { .. }, _) if elements.arrow_start_is_shared(element.id) => {
                    Some(element.id)
                }
                (ArrowEndpoint::Bound(_), ArrowEndpoint::Fixed { .. }) => Some(element.id),
                _ => None,
            };
            best = Some((distance, shared, visible, update));
        }
    }
    if let Some((_, endpoint, visible, update)) = best {
        return Some((endpoint, visible, update));
    }
    // 从同一源形状内继续拖出箭头时，只复用已共享的固定锚点或自动绑定箭头；
    // 普通未共享 Fixed 箭头不能作为共享依据，也不能被顺带并入共享组。
    let source_id = source?;
    let mut nearest_shared = None::<(f64, ElementId, ArrowEndpoint, Point)>;
    let mut nearest_bound = None::<(f64, ElementId, ArrowEndpoint, Point)>;
    for element in elements.visible_in_draw_order().rev() {
        if elements.is_locked(element.id) {
            continue;
        }
        let ElementKind::Arrow { start, end, .. } = element.kind else {
            continue;
        };
        if start.binding() != Some(source_id) {
            continue;
        }
        let is_shared = elements.arrow_start_is_shared(element.id);
        if !is_shared && !matches!(start, ArrowEndpoint::Bound(_)) {
            continue;
        }
        let Some(visible) = elements
            .arrow_route_for(element.id, start, end)
            .and_then(|route| route.first().copied())
        else {
            continue;
        };
        let distance = visible.distance(point);
        if is_shared {
            let ArrowEndpoint::Fixed { .. } = start else {
                continue;
            };
            if nearest_shared.as_ref().is_none_or(|(d, ..)| distance < *d) {
                nearest_shared = Some((distance, element.id, start, visible));
            }
        } else if let ArrowEndpoint::Bound(id) = start
            && let Some(shared) = elements.fixed_endpoint_at(id, visible)
            && nearest_bound.as_ref().is_none_or(|(d, ..)| distance < *d)
        {
            nearest_bound = Some((distance, element.id, shared, visible));
        }
    }
    let (_, existing_id, shared, visible) = nearest_shared.or(nearest_bound)?;
    Some((shared, visible, Some(existing_id)))
}

#[derive(Debug)]
pub struct ConnectionGesture {
    stamp: GestureStamp,
    start: ArrowEndpoint,
    shared: Option<ElementId>,
}

#[derive(Debug)]
pub struct ConnectionPreview {
    pub end: ArrowEndpoint,
    pub route: Vec<Point>,
    /// Shared-anchor changes can update existing arrows in the preview too.
    pub shared_doc: Option<Document>,
}

impl ConnectionGesture {
    pub fn begin(
        session: &Session,
        point: Point,
        tolerance: &HitTolerance,
        snap_radius: f64,
        shared_radius: f64,
    ) -> Option<Self> {
        let (start, shared) =
            match shared_arrow_start(session.doc(), point, shared_radius, snap_radius) {
                Some((start, _, shared)) => (start, shared),
                None => (
                    arrow_endpoint_at(
                        session.doc(),
                        point,
                        tolerance,
                        snap_radius,
                        ArrowEndpointMode::Connect,
                    )?,
                    None,
                ),
            };
        Some(Self {
            stamp: GestureStamp::new(session),
            start,
            shared,
        })
    }

    pub fn is_current(&self, session: &Session) -> bool {
        self.stamp.is_current(session)
    }

    pub fn preview(
        &self,
        session: &Session,
        pointer: Point,
        tolerance: &HitTolerance,
        snap_radius: f64,
        style: &Style,
    ) -> Option<ConnectionPreview> {
        if !self.is_current(session) {
            return None;
        }
        let end = arrow_endpoint_at(
            session.doc(),
            pointer,
            tolerance,
            snap_radius,
            ArrowEndpointMode::Connect,
        )?;
        let (route, shared_doc) = if let Some(existing_id) = self.shared {
            let command = Command::AddArrowWithSharedStart {
                existing_id,
                start: self.start,
                end,
                style: style.clone(),
            };
            let (doc, id) = session.preview_arrow_change(&command).ok()?;
            let route = doc.elements().arrow_route_for(id, self.start, end)?;
            (route, Some(doc))
        } else {
            (session.doc().elements().arrow_route(self.start, end)?, None)
        };
        Some(ConnectionPreview {
            end,
            route,
            shared_doc,
        })
    }

    pub fn finish(
        self,
        session: &mut Session,
        pointer: Point,
        tolerance: &HitTolerance,
        snap_radius: f64,
        style: Style,
    ) -> CommandOutcome {
        if !self.is_current(session) {
            return stale();
        }
        let Some(end) = arrow_endpoint_at(
            session.doc(),
            pointer,
            tolerance,
            snap_radius,
            ArrowEndpointMode::Connect,
        ) else {
            return CommandOutcome::Rejected {
                reason: "no_target",
            };
        };
        let start = self.start;
        let command = if let Some(existing_id) = self.shared {
            Command::AddArrowWithSharedStart {
                existing_id,
                start,
                end,
                style,
            }
        } else {
            if session.doc().elements().arrow_route(start, end).is_none() {
                return CommandOutcome::Rejected {
                    reason: "invalid_arrow",
                };
            }
            Command::AddArrow { start, end, style }
        };
        session.execute(command)
    }
}
