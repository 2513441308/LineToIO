//! 自由/绑定端点的命中与手柄，屏幕交互范围不随缩放变化。
use super::*;

type SharedStartResolution = (ArrowEndpoint, Point, Option<(ElementId, ArrowEndpoint)>);

impl CanvasView {
    /// 优先复用靠近指针的既有起点，并让复用起点的两根箭头保持同一固定锚点。
    pub(super) fn shared_arrow_start(
        &self,
        session: &Session,
        point: Point,
    ) -> Option<SharedStartResolution> {
        let elements = session.doc().elements();
        let radius = 8.0 / self.zoom;
        let mut best = None::<(
            f64,
            ArrowEndpoint,
            Point,
            Option<(ElementId, ArrowEndpoint)>,
        )>;
        for element in elements.iter_rev() {
            let ElementKind::Arrow { start, end, .. } = element.kind else {
                continue;
            };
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
                    (ArrowEndpoint::Fixed { .. }, _)
                        if elements.arrow_start_is_shared(element.id) =>
                    {
                        Some((element.id, shared))
                    }
                    (ArrowEndpoint::Bound(_), ArrowEndpoint::Fixed { .. }) => {
                        Some((element.id, shared))
                    }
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
        let source_id = self.snap_shape_at(session, point)?;
        let mut nearest_shared = None::<(f64, ElementId, ArrowEndpoint, Point)>;
        let mut nearest_bound = None::<(f64, ElementId, ArrowEndpoint, Point)>;
        for element in elements.iter_rev() {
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
        Some((shared, visible, Some((existing_id, shared))))
    }

    pub(super) fn arrow_endpoint_at(
        &self,
        session: &Session,
        x: f64,
        y: f64,
        ignore: Option<ElementId>,
    ) -> Option<ArrowEndpoint> {
        self.endpoint_at(session, Point::new(x, y), ignore, false)
    }

    pub(super) fn edited_arrow_endpoint_at(
        &self,
        session: &Session,
        point: Point,
        arrow: ElementId,
    ) -> Option<ArrowEndpoint> {
        self.endpoint_at(session, point, Some(arrow), true)
    }

    fn endpoint_at(
        &self,
        session: &Session,
        point: Point,
        ignore: Option<ElementId>,
        fixed: bool,
    ) -> Option<ArrowEndpoint> {
        let elements = session.doc().elements();
        if let Some(id) = self.snap_shape_at(session, point) {
            return if fixed {
                elements.fixed_endpoint_at(id, point)
            } else {
                Some(ArrowEndpoint::Bound(id))
            };
        }
        self.hit_test(session, point.x, point.y)
            .and_then(|id| elements.get(id))
            .is_none_or(|element| Some(element.id) == ignore || element.is_shape())
            .then_some(ArrowEndpoint::Free(point))
    }

    /// 吸附阈值使用屏幕距离，不随缩放变化。
    fn snap_shape_at(&self, session: &Session, point: Point) -> Option<ElementId> {
        let radius = self.preferences.snap_radius;
        if radius == 0.0 {
            return None;
        }
        lineto_engine::snap_shape_at(session.doc(), point, radius / self.zoom)
    }

    pub(super) fn draw_snap_marker(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        session: &Session,
        pointer: Pos2,
    ) {
        let local = pointer - origin;
        let (x, y) = self.to_doc(local.x as f64, local.y as f64);
        if self.connecting_from.is_none()
            && let Some((_, point, _)) = self.shared_arrow_start(session, Point::new(x, y))
        {
            let (x, y) = self.to_screen(point.x, point.y);
            self.paint_snap_marker(painter, origin + egui::vec2(x as f32, y as f32));
            return;
        }
        let point = Point::new(x, y);
        let elements = session.doc().elements();
        let Some(id) = self.snap_shape_at(session, point) else {
            return;
        };
        let marker = if let Some(start) = self.connecting_from {
            elements
                .arrow_route(start, ArrowEndpoint::Bound(id))
                .and_then(|route| route.last().copied())
        } else {
            elements.fixed_endpoint_at(id, point).and_then(|endpoint| {
                let ArrowEndpoint::Fixed { target, direction } = endpoint else {
                    return None;
                };
                elements.fixed_endpoint_point(target, direction)
            })
        };
        if let Some(marker) = marker {
            let (x, y) = self.to_screen(marker.x, marker.y);
            self.paint_snap_marker(painter, origin + egui::vec2(x as f32, y as f32));
        }
    }

    pub(super) fn draw_edited_endpoint_snap_marker(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        session: &Session,
    ) {
        let Some(draft) = self.arrow_edit.as_ref().filter(|draft| draft.valid) else {
            return;
        };
        let (start, end) = draft.endpoints;
        let editing = if draft.editing_start { start } else { end };
        if editing.binding().is_none() {
            return;
        }
        if let Some(route) = session
            .doc()
            .elements()
            .arrow_route_for(draft.id, start, end)
            && let Some(p) = if draft.editing_start {
                route.first()
            } else {
                route.last()
            }
        {
            let (x, y) = self.to_screen(p.x, p.y);
            self.paint_snap_marker(painter, origin + egui::vec2(x as f32, y as f32));
        }
    }

    fn paint_snap_marker(&self, painter: &egui::Painter, center: Pos2) {
        let color = color32(self.theme.palette.selection);
        painter.circle_stroke(center, 7.0, Stroke::new(1.5, color));
        painter.circle_filled(center, 2.0, color);
    }
    pub(super) fn arrow_endpoint_hit(
        &self,
        session: &Session,
        origin: Pos2,
        pointer: Pos2,
    ) -> Option<arrow_edit::EndpointDraft> {
        let id = *session.selection().ids().first()?;
        let e = session.doc().elements().get(id)?;
        let ElementKind::Arrow { start, end, .. } = e.kind else {
            return None;
        };
        let route = session.doc().elements().arrow_route_for(id, start, end)?;
        for (editing_start, p) in [(true, route.first()?), (false, route.last()?)] {
            let (x, y) = self.to_screen(p.x, p.y);
            let screen = origin + egui::vec2(x as f32, y as f32);
            if screen.distance(pointer) <= 7.0 {
                return Some(arrow_edit::EndpointDraft {
                    id,
                    op: 0,
                    original: (start, end),
                    endpoints: (start, end),
                    editing_start,
                    valid: true,
                });
            }
        }
        None
    }
    pub(super) fn draw_arrow_handles(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        session: &Session,
    ) {
        let Some(e) = session
            .selection()
            .ids()
            .first()
            .and_then(|id| session.doc().elements().get(*id))
        else {
            return;
        };
        let ElementKind::Arrow { start, end, .. } = e.kind else {
            return;
        };
        let (start, end) = self
            .arrow_preview()
            .filter(|(id, _)| *id == e.id)
            .map_or((start, end), |(_, endpoints)| endpoints);
        let Some(route) = session.doc().elements().arrow_route_for(e.id, start, end) else {
            return;
        };
        for p in route.first().into_iter().chain(route.last()) {
            let (x, y) = self.to_screen(p.x, p.y);
            let p = origin + egui::vec2(x as f32, y as f32);
            painter.circle(
                p,
                4.0,
                color32(self.theme.palette.background),
                Stroke::new(1.5, color32(self.theme.palette.selection)),
            );
        }
    }
}
