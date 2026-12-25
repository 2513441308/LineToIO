use super::{
    ArrowEditGesture, ArrowEditTarget, CanvasView, MarqueeGesture, Point, Session,
    ShapeDragGesture, arrow_edit, log_arrow_begin, next_op,
};

impl CanvasView {
    pub(super) fn begin_select_drag(&mut self, session: &mut Session, start_x: f64, start_y: f64) {
        match self.hit_test(session, start_x, start_y) {
            Some(id) if session.doc().elements().is_locked(id) => {
                session.select(vec![id]);
            }
            Some(id) => {
                let store = session.doc().elements();
                let single = store.group_of(id).is_none();
                if single && store.get(id).is_some_and(|e| e.is_shape()) {
                    self.dragging = None;
                    self.shape_drag = ShapeDragGesture::begin(
                        session,
                        id,
                        Point::new(start_x, start_y),
                        self.preferences.snap_radius / self.zoom,
                    );
                } else if single
                    && let Some(draft) = ArrowEditGesture::begin(
                        session,
                        id,
                        ArrowEditTarget::Body,
                        Point::new(start_x, start_y),
                    )
                {
                    let edit = arrow_edit::ArrowEdit {
                        draft,
                        op: next_op(),
                    };
                    log_arrow_begin(edit.op, edit.label(), crate::toolbar::Tool::Select);
                    self.arrow_edit = Some(edit);
                } else {
                    self.shape_drag = None;
                    self.dragging = Some((id, start_x, start_y));
                    let op = next_op();
                    self.live_drag = Some((op, session.doc_version()));
                    tracing::event!(
                        target: "ui",
                        tracing::Level::INFO,
                        event = "translate.drag.begin",
                        op = op,
                        kind = "live_translate",
                        tool = crate::toolbar::Tool::Select.label(),
                        doc = session.doc_version().packed()
                    );
                    session.begin_translation(id);
                }
                session.select(vec![id]);
            }
            None => {
                // 空白处拖动改为框选；平移仍可用中键或空格+左键。
                self.marquee = MarqueeGesture::begin(session, Point::new(start_x, start_y));
                session.selection_mut().clear();
            }
        }
    }
}
