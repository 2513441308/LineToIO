//! 自由/绑定端点的命中与手柄，屏幕交互范围不随缩放变化。
use super::*;

/// 吸附阈值：屏幕距离，不随缩放变化；只对最近候选生效。
const ARROW_SNAP_RADIUS: f32 = 14.0;

impl CanvasView {
    pub(super) fn arrow_endpoint_at(
        &self,
        session: &Session,
        x: f64,
        y: f64,
        ignore: Option<ElementId>,
    ) -> Option<ArrowEndpoint> {
        if let Some(id) = self.snap_shape_at(session, x, y) {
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
    /// 在屏幕阈值内找最近形状；形状内部直接吸附，外部只吸附中心或边界点。
    pub(super) fn snap_shape_at(&self, session: &Session, x: f64, y: f64) -> Option<ElementId> {
        let (px, py) = self.to_screen(x, y);
        let pointer = egui::pos2(px as f32, py as f32);
        let mut best: Option<(f32, ElementId, Pos2)> = None;
        for element in session.doc().elements().iter_rev() {
            let ElementKind::Shape { bounds, .. } = &element.kind else {
                continue;
            };
            let rect = self.screen_rect(egui::Pos2::ZERO, *bounds);
            if rect.contains(pointer) {
                return Some(element.id);
            }
            let candidates = [
                rect.center(),
                rect.left_center(),
                rect.right_center(),
                rect.center_top(),
                rect.center_bottom(),
            ];
            for candidate in candidates {
                let distance = candidate.distance(pointer);
                if distance <= ARROW_SNAP_RADIUS && best.is_none_or(|(old, _, _)| distance < old) {
                    best = Some((distance, element.id, candidate));
                }
            }
        }
        best.map(|(_, id, _)| id)
    }
    fn snap_marker_point(&self, session: &Session, x: f64, y: f64) -> Option<(ElementId, Pos2)> {
        let (px, py) = self.to_screen(x, y);
        let pointer = egui::pos2(px as f32, py as f32);
        let id = self.snap_shape_at(session, x, y)?;
        let element = session.doc().elements().get(id)?;
        let rect = self.screen_rect(egui::Pos2::ZERO, element.bounds());
        if rect.contains(pointer) {
            return Some((id, pointer));
        }
        let candidates = [
            rect.center(),
            rect.left_center(),
            rect.right_center(),
            rect.center_top(),
            rect.center_bottom(),
        ];
        candidates
            .into_iter()
            .min_by(|a, b| a.distance(pointer).total_cmp(&b.distance(pointer)))
            .map(|p| (id, p))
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
        let Some((_, marker)) = self.snap_marker_point(session, x, y) else {
            return;
        };
        let center = origin + marker.to_vec2();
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
