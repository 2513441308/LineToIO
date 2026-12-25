use super::*;

impl CanvasView {
    pub(crate) fn has_pending_asset(&self) -> bool {
        self.image_placement.is_some() || self.webpage.placement
    }

    pub(crate) fn begin_image_placement(&mut self, data: std::sync::Arc<lineto_doc::RasterImage>) {
        self.image_placement = Some(data);
        self.cancel_placement_until_release = true;
    }

    pub(crate) fn image_placement_bounds(
        &self,
        center: Point,
        data: &lineto_doc::RasterImage,
    ) -> Rect {
        let [width, height] = data.size().map(f64::from);
        let scale = (self.viewport_size.0 * 0.55 / width)
            .min(self.viewport_size.1 * 0.55 / height)
            .min(self.zoom);
        let half_width = width * scale / (2.0 * self.zoom);
        let half_height = height * scale / (2.0 * self.zoom);
        Rect::new(
            center.x - half_width,
            center.y - half_height,
            center.x + half_width,
            center.y + half_height,
        )
    }

    pub(crate) fn drop_position(&self, position: Pos2) -> Option<Point> {
        let viewport = self.webpage.viewport?;
        if self.overlay_input_blocked
            || self.text_editor.is_open()
            || !viewport.contains(position)
            || self.controls.contains(position)
        {
            return None;
        }
        let offset = position - viewport.min;
        let (x, y) = self.to_doc(f64::from(offset.x), f64::from(offset.y));
        Some(Point::new(x, y))
    }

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
