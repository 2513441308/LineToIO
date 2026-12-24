use egui::{Event, PointerButton, Pos2, Stroke};
use lineto_engine::{Session, SmartPenCandidate, SmartPenGesture};
use lineto_geom::Point;

use super::{CanvasView, color32};

#[derive(Debug)]
pub(super) struct Draft {
    core: SmartPenGesture,
    candidate: Option<SmartPenCandidate>,
}

impl Draft {
    pub(super) fn is_current(&self, session: &Session) -> bool {
        self.core.is_current(session)
    }

    pub(super) fn update(
        active: &mut Option<Self>,
        ui: &egui::Ui,
        canvas: &CanvasView,
        session: &mut Session,
        origin: Pos2,
        on_canvas: impl Fn(Pos2) -> bool,
    ) -> bool {
        let mut redraw = false;
        let mut points_changed = false;
        for event in ui.input(|input| input.events.clone()) {
            let (pos, pressed) = match event {
                Event::PointerMoved(pos) => (pos, None),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    ..
                } => (pos, Some(pressed)),
                Event::PointerGone => {
                    redraw |= active.take().is_some();
                    continue;
                }
                _ => continue,
            };
            let local = pos - origin;
            let (x, y) = canvas.to_doc(f64::from(local.x), f64::from(local.y));
            if !on_canvas(pos) || !x.is_finite() || !y.is_finite() {
                redraw |= active.take().is_some();
                continue;
            }
            let point = Point::new(x, y);
            if pressed == Some(true) {
                *active = SmartPenGesture::begin(session, point).map(|core| Self {
                    core,
                    candidate: None,
                });
            }
            let Some(draft) = active else {
                continue;
            };
            redraw |= draft.core.tip() != point;
            match draft
                .core
                .sample(point, canvas.zoom, pressed == Some(false))
            {
                Ok(changed) => points_changed |= changed,
                Err(_) => {
                    *active = None;
                    redraw = true;
                    continue;
                }
            }
            if pressed == Some(false) {
                if let Some(draft) = active.take() {
                    draft.core.finish(session, &canvas.smart_pen_styles);
                }
                redraw = true;
            }
        }
        if points_changed && let Some(draft) = active {
            draft.candidate = draft.core.preview(&canvas.smart_pen_styles);
        }
        redraw
    }

    pub(super) fn paint(&self, painter: &egui::Painter, canvas: &CanvasView, origin: Pos2) {
        if let Some(candidate) = &self.candidate {
            let style = &candidate.style;
            crate::shape_paint::paint(
                painter,
                candidate.kind,
                canvas.screen_rect(origin, candidate.bounds),
                style.corner_radius * canvas.zoom as f32,
                color32(style.fill),
                Stroke::new(
                    (style.stroke_width * canvas.zoom as f32).max(1.0),
                    color32(style.stroke),
                ),
            );
        }
        let points: Vec<_> = self
            .core
            .points()
            .iter()
            .copied()
            .chain(std::iter::once(self.core.tip()))
            .map(|point| {
                let (x, y) = canvas.to_screen(point.x, point.y);
                origin + egui::vec2(x as f32, y as f32)
            })
            .collect();
        let color = color32(canvas.theme.palette.on_surface).gamma_multiply(0.38);
        painter.add(egui::Shape::line(points, Stroke::new(1.5, color)));
    }
}
