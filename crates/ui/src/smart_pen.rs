use egui::{Event, PointerButton, Pos2, Stroke};
use lineto_doc::{ShapeKind, Style};
use lineto_engine::{Command, Session};
use lineto_geom::{MAX_STROKE_POINTS, OutlineKind, Point, Rect, recognize_outline};

use super::{CanvasView, color32, commit_gesture};

#[derive(Debug)]
struct Candidate {
    kind: ShapeKind,
    bounds: Rect,
    style: Style,
}

impl Candidate {
    fn recognize(points: &[Point], styles: &[Style; 3]) -> Option<Self> {
        let fits = recognize_outline(points);
        let best = fits.first()?;
        if best.score > 0.10
            || fits
                .get(1)
                .is_some_and(|other| other.score - best.score < 0.04)
            || best.bounds.width() < ShapeKind::MIN_INTERACTIVE_SIZE
            || best.bounds.height() < ShapeKind::MIN_INTERACTIVE_SIZE
        {
            return None;
        }
        let (kind, index) = match best.kind {
            OutlineKind::Rectangle => (ShapeKind::Rect, 0),
            OutlineKind::Ellipse => (ShapeKind::Ellipse, 1),
            OutlineKind::Diamond => (ShapeKind::Diamond, 2),
        };
        Some(Self {
            kind,
            bounds: best.bounds,
            style: styles[index].clone(),
        })
    }
}

#[derive(Debug)]
pub(super) struct Draft {
    points: Vec<Point>,
    tip: Point,
    candidate: Option<Candidate>,
}

impl Draft {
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
                *active = Some(Self {
                    points: vec![point],
                    tip: point,
                    candidate: None,
                });
            }
            let Some(draft) = active else { continue };
            redraw |= draft.tip != point;
            draft.tip = point;
            if draft.points.last().is_some_and(|last| {
                *last != point
                    && (pressed == Some(false) || last.distance(point) * canvas.zoom >= 2.0)
            }) {
                if draft.points.len() >= MAX_STROKE_POINTS {
                    *active = None;
                    redraw = true;
                    continue;
                }
                draft.points.push(point);
                points_changed = true;
            }
            if pressed == Some(false) {
                if let Some(candidate) =
                    Candidate::recognize(&draft.points, &canvas.smart_pen_styles)
                {
                    commit_gesture(
                        session,
                        Command::AddShape {
                            kind: candidate.kind,
                            bounds: candidate.bounds,
                            style: candidate.style,
                        },
                    );
                }
                *active = None;
                redraw = true;
            }
        }
        if points_changed && let Some(draft) = active {
            draft.candidate = Candidate::recognize(&draft.points, &canvas.smart_pen_styles);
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
            .points
            .iter()
            .copied()
            .chain(std::iter::once(self.tip))
            .map(|point| {
                let (x, y) = canvas.to_screen(point.x, point.y);
                origin + egui::vec2(x as f32, y as f32)
            })
            .collect();
        let color = color32(canvas.theme.palette.on_surface).gamma_multiply(0.38);
        painter.add(egui::Shape::line(points, Stroke::new(1.5, color)));
    }
}
