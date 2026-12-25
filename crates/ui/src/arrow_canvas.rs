//! 自由/绑定端点的命中与手柄，屏幕交互范围不随缩放变化。
use super::*;

impl CanvasView {
    #[cfg(test)]
    pub(super) fn arrow_endpoint_at(
        &self,
        session: &Session,
        x: f64,
        y: f64,
    ) -> Option<ArrowEndpoint> {
        lineto_engine::arrow_endpoint_at(
            session.doc(),
            Point::new(x, y),
            &HitTolerance::for_zoom(self.zoom),
            self.preferences.snap_radius / self.zoom,
            lineto_engine::ArrowEndpointMode::Connect,
        )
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
        if let Some((_, point, _)) = lineto_engine::shared_arrow_start(
            session.doc(),
            Point::new(x, y),
            8.0 / self.zoom,
            self.preferences.snap_radius / self.zoom,
        ) {
            let (x, y) = self.to_screen(point.x, point.y);
            self.paint_snap_marker(painter, origin + egui::vec2(x as f32, y as f32));
            return;
        }
        let point = Point::new(x, y);
        let elements = session.doc().elements();
        let Some(id) = self.snap_shape_at(session, point) else {
            return;
        };
        if let Some(ArrowEndpoint::Fixed { target, direction }) =
            elements.fixed_endpoint_at(id, point)
            && let Some(marker) = elements.fixed_endpoint_point(target, direction)
        {
            let (x, y) = self.to_screen(marker.x, marker.y);
            self.paint_snap_marker(painter, origin + egui::vec2(x as f32, y as f32));
        }
    }

    pub(super) fn paint_snap_marker(&self, painter: &egui::Painter, center: Pos2) {
        let color = color32(self.theme.palette.selection);
        painter.circle_stroke(center, 7.0, Stroke::new(1.5, color));
        painter.circle_filled(center, 2.0, color);
    }
    pub(super) fn arrow_endpoint_hit(
        &self,
        session: &Session,
        origin: Pos2,
        pointer: Pos2,
        press: Point,
    ) -> Option<ArrowEditGesture> {
        let id = *session.selection().ids().first()?;
        if session.doc().elements().group_of(id).is_some() {
            return None;
        }
        let e = session.doc().elements().get(id).filter(|e| {
            session.doc().elements().is_visible(e) && !session.doc().elements().is_locked(id)
        })?;
        let ElementKind::Arrow { start, end, .. } = e.kind else {
            return None;
        };
        let route = session.doc().elements().arrow_route_for(id, start, end)?;
        let clip = session.doc().elements().clip_of(id);
        for (editing_start, p) in [(true, route.first()?), (false, route.last()?)] {
            let (x, y) = self.to_screen(p.x, p.y);
            let screen = origin + egui::vec2(x as f32, y as f32);
            if clip.is_none_or(|clip| {
                clip.contains(*p) && self.screen_rect(origin, clip).contains(pointer)
            }) && screen.distance(pointer) <= 7.0
            {
                let target = if editing_start {
                    ArrowEditTarget::Start
                } else {
                    ArrowEditTarget::End
                };
                return ArrowEditGesture::begin(session, id, target, press);
            }
        }
        None
    }
    pub(super) fn draw_arrow_handles(
        &self,
        painter: &egui::Painter,
        origin: Pos2,
        session: &Session,
        preview: Option<&Document>,
    ) {
        let elements = preview.unwrap_or_else(|| session.doc()).elements();
        let Some(e) = session
            .selection()
            .ids()
            .first()
            .and_then(|id| elements.get(*id))
            .filter(|e| elements.is_visible(e) && !elements.is_locked(e.id))
        else {
            return;
        };
        let ElementKind::Arrow { start, end, .. } = e.kind else {
            return;
        };
        let Some(route) = elements.arrow_route_for(e.id, start, end) else {
            return;
        };
        let clipped;
        let painter = if let Some(clip) = elements.clip_of(e.id) {
            clipped = painter.with_clip_rect(self.screen_rect(origin, clip));
            &clipped
        } else {
            painter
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
        if preview.is_some()
            && let Some(draft) = &self.arrow_edit
            && draft.draft.id() == e.id
            && let Some(point) = match draft.draft.target() {
                ArrowEditTarget::Start => start.binding().and_then(|_| route.first()),
                ArrowEditTarget::End => end.binding().and_then(|_| route.last()),
                ArrowEditTarget::Body => None,
            }
        {
            let (x, y) = self.to_screen(point.x, point.y);
            self.paint_snap_marker(painter, origin + egui::vec2(x as f32, y as f32));
        }
    }
}
