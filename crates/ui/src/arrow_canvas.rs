//! 自由/绑定端点的命中与手柄，屏幕交互范围不随缩放变化。
use super::*;
impl CanvasView {
    pub(super) fn arrow_endpoint_at(
        &self,
        session: &Session,
        x: f64,
        y: f64,
        ignore: Option<ElementId>,
    ) -> Option<ArrowEndpoint> {
        if let Some(id) = self.hit_shape(session, x, y) {
            Some(ArrowEndpoint::Bound(id))
        } else if self
            .hit_test(session, x, y)
            .is_none_or(|id| Some(id) == ignore)
        {
            Some(ArrowEndpoint::Free(lineto_geom::Point::new(x, y)))
        } else {
            None
        }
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
        let (a, b) = session.doc().elements().arrow_points(start, end)?;
        for (editing_start, p) in [(true, a), (false, b)] {
            let (x, y) = self.to_screen(p.x, p.y);
            let screen = origin + egui::vec2(x as f32, y as f32);
            if screen.distance(pointer) <= 7.0 {
                return Some(arrow_edit::EndpointDraft {
                    id,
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
            .arrow_edit
            .as_ref()
            .filter(|d| d.id == e.id && d.valid)
            .map_or((start, end), |d| d.endpoints);
        let Some((a, b)) = session.doc().elements().arrow_points(start, end) else {
            return;
        };
        for p in [a, b] {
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
