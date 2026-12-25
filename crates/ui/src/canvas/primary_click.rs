use super::{CanvasView, Command, PlacementGesture, Point, Session, Tool, commit_gesture};

impl CanvasView {
    pub(super) fn handle_primary_click(
        &mut self,
        session: &mut Session,
        tool: Tool,
        point: Point,
    ) -> bool {
        let (doc_x, doc_y) = (point.x, point.y);
        let hit = self.hit_test(session, doc_x, doc_y);
        self.blank_clicked = hit.is_none();
        match tool {
            Tool::Select => {
                match hit {
                    Some(id) => session.select(vec![id]),
                    None => session.selection_mut().clear(),
                }
                return true;
            }
            Tool::Place(_) if self.blank_clicked && self.confirm_tool_style_on_blank => {}
            Tool::Place(kind) => {
                PlacementGesture::place_centered(
                    session,
                    kind,
                    point,
                    self.shape_sizes.size(kind),
                    self.new_style.clone(),
                );
            }
            Tool::Text => {
                self.begin_text(session, doc_x, doc_y);
            }
            Tool::Fill => {
                return commit_gesture(
                    session,
                    Command::FillRegion {
                        point,
                        color: self.new_style.fill,
                    },
                );
            }
            Tool::Connect | Tool::Pen | Tool::SmartPen | Tool::Eraser | Tool::Frame => {}
        }
        false
    }
}
