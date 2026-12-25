use super::{
    CanvasView, Command, CommandOutcome, PlacementGesture, Point, Session, Tool, Toolbar,
    commit_gesture,
};
use lineto_doc::ElementKind;

impl CanvasView {
    pub(super) fn handle_primary_click(
        &mut self,
        session: &mut Session,
        toolbar: &mut Toolbar,
        point: Point,
    ) -> bool {
        let (doc_x, doc_y) = (point.x, point.y);
        let hit = self.hit_test(session, doc_x, doc_y);
        self.blank_clicked = hit.is_none();
        match toolbar.active {
            Tool::Select => {
                match hit {
                    Some(id) => session.select(vec![id]),
                    None => session.selection_mut().clear(),
                }
                return true;
            }
            Tool::Place(_) if self.blank_clicked && self.confirm_tool_style_on_blank => {}
            Tool::Place(kind) => {
                let outcome = PlacementGesture::place_centered(
                    session,
                    kind,
                    point,
                    self.shape_sizes.size(kind),
                    self.new_style.clone(),
                );
                return self.complete_placement(toolbar, outcome);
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
            Tool::Connect
            | Tool::Pen
            | Tool::SmartPen
            | Tool::Eraser
            | Tool::Frame
            | Tool::Vertices => {}
        }
        false
    }

    pub(super) fn complete_placement(
        &mut self,
        toolbar: &mut Toolbar,
        outcome: CommandOutcome,
    ) -> bool {
        if matches!(outcome, CommandOutcome::Applied { .. }) {
            toolbar.active = Tool::Select;
            self.suppress_click = true;
            return true;
        }
        false
    }

    pub(super) fn handle_double_click(&mut self, session: &mut Session, x: f64, y: f64) {
        if let Some(element) = self
            .hit_test(session, x, y)
            .and_then(|id| session.doc().elements().get(id))
            .filter(|e| {
                let store = session.doc().elements();
                !store.is_locked(e.id) && store.group_of(e.id).is_none()
            })
        {
            match element.kind {
                ElementKind::Frame { .. } => {
                    let id = element.id;
                    session.selection_mut().set(vec![id]);
                    self.rename_frame_requested = true;
                }
                ElementKind::Shape { .. } | ElementKind::Text { .. } => {
                    self.begin_text(session, x, y)
                }
                _ => {}
            }
        }
    }
}
