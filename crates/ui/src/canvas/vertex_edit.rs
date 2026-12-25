use egui::{Color32, Painter, PointerButton, Pos2, Response, Stroke, Ui};
use lineto_doc::ElementId;
use lineto_geom::{Point, Segment, polygon_edges};
use lineto_log::DocVersion;

use super::{CanvasView, Command, Session, color32, commit_gesture};

const HANDLE_RADIUS: f64 = 7.0;

#[derive(Debug)]
pub(super) struct VertexDrag {
    id: ElementId,
    version: DocVersion,
    index: usize,
    points: Vec<Point>,
    offset: Point,
}

fn selected_outline(session: &Session) -> Option<(ElementId, Vec<Point>)> {
    let &[id] = session.selection().ids() else {
        return None;
    };
    Some((id, session.doc().elements().editable_outline(id)?))
}

impl CanvasView {
    pub(super) fn edit_vertices(
        &mut self,
        ui: &Ui,
        response: &Response,
        session: &mut Session,
        origin: Pos2,
        owns_pointer: bool,
    ) -> bool {
        let (pressed, down, released, pointer) = ui.input(|input| {
            let p = &input.pointer;
            (
                p.primary_pressed(),
                p.primary_down(),
                p.primary_released(),
                p.interact_pos(),
            )
        });
        let Some(pointer) = pointer.filter(|_| owns_pointer) else {
            self.vertex_drag = None;
            return false;
        };
        let local = pointer - origin;
        let (x, y) = self.to_doc(f64::from(local.x), f64::from(local.y));
        let point = Point::new(x, y);
        if let Some(draft) = &mut self.vertex_drag {
            if draft.version != session.doc_version() || session.selection().ids() != [draft.id] {
                self.vertex_drag = None;
                return true;
            }
            draft.points[draft.index] =
                Point::new(point.x + draft.offset.x, point.y + draft.offset.y);
            if released && let Some(draft) = self.vertex_drag.take() {
                commit_gesture(
                    session,
                    Command::SetVertices {
                        id: draft.id,
                        points: draft.points,
                    },
                );
            }
            return true;
        }
        let Some((id, mut points)) = selected_outline(session) else {
            return false;
        };
        let tolerance = HANDLE_RADIUS / self.zoom;
        let vertex = points
            .iter()
            .enumerate()
            .filter(|(_, p)| p.distance(point) <= tolerance)
            .min_by(|(_, a), (_, b)| a.distance(point).total_cmp(&b.distance(point)))
            .map(|(i, _)| i);
        if let Some(index) = vertex {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            if pressed && down {
                let start = points[index];
                self.vertex_drag = Some(VertexDrag {
                    id,
                    version: session.doc_version(),
                    index,
                    points,
                    offset: Point::new(start.x - x, start.y - y),
                });
                return true;
            }
            if response.clicked_by(PointerButton::Secondary) && points.len() > 3 {
                points.remove(index);
                return commit_gesture(session, Command::SetVertices { id, points });
            }
            return false;
        }
        let edge = polygon_edges(&points)
            .enumerate()
            .filter(|(_, edge)| edge.distance_to_point(point) <= tolerance)
            .min_by(|(_, a), (_, b)| {
                a.distance_to_point(point)
                    .total_cmp(&b.distance_to_point(point))
            });
        if let Some((index, edge)) = edge {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            if response.clicked_by(PointerButton::Primary) {
                points.insert(index + 1, project(edge, point));
                return commit_gesture(session, Command::SetVertices { id, points });
            }
        }
        false
    }

    pub(super) fn paint_vertices(&self, painter: &Painter, origin: Pos2, session: &Session) {
        let outline = match &self.vertex_drag {
            Some(draft) => draft.points.clone(),
            None => {
                let Some((_, points)) = selected_outline(session) else {
                    return;
                };
                points
            }
        };
        let accent = color32(self.theme.palette.selection);
        let screen: Vec<_> = outline
            .into_iter()
            .map(|p| self.paint_point(origin, p))
            .collect();
        painter.add(egui::Shape::closed_line(
            screen.clone(),
            Stroke::new(1.5, accent),
        ));
        for point in screen {
            painter.circle(point, 4.5, Color32::WHITE, Stroke::new(1.5, accent));
        }
    }
}

fn project(segment: Segment, point: Point) -> Point {
    let a = segment.start;
    let (dx, dy) = (segment.end.x - a.x, segment.end.y - a.y);
    let t = (((point.x - a.x) * dx + (point.y - a.y) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    Point::new(a.x + t * dx, a.y + t * dy)
}
