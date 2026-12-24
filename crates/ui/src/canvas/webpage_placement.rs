use super::*;

impl CanvasView {
    pub(crate) fn begin_webpage_placement(&mut self) {
        self.webpage.placement = true;
        self.cancel_placement_until_release = true;
    }

    pub(super) fn update_webpage_placement(
        &mut self,
        ui: &egui::Ui,
        session: &mut Session,
        origin: Pos2,
        canvas_press: Option<Pos2>,
    ) -> bool {
        let (pressed, released, pointer) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
            )
        });
        if self
            .webpage
            .placement_drag
            .as_ref()
            .is_some_and(|drag| !drag.is_current(session))
        {
            self.webpage.placement_drag = None;
        }
        let document_point = |p: Pos2| {
            let offset = p - origin;
            let (x, y) = self.to_doc(f64::from(offset.x), f64::from(offset.y));
            Point::new(x, y)
        };
        let point = pointer.map(document_point);
        if pressed && let Some(start) = canvas_press {
            self.webpage.placement_drag =
                PlacementGesture::begin(session, PlacementKind::Frame, document_point(start));
        }
        let Some(drag) = &mut self.webpage.placement_drag else {
            return false;
        };
        let Some(point) = point else {
            self.webpage.placement_drag = None;
            return true;
        };
        drag.update(point);
        if released {
            let bounds = drag.bounds();
            self.webpage.placement_drag = None;
            if commit_gesture(
                session,
                Command::AddWebpage {
                    bounds,
                    source: crate::webpage::empty_source(),
                },
            ) {
                self.webpage.placement = false;
                self.suppress_click = true;
            }
        }
        true
    }
}
