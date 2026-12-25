//! Smart-pen recognition and commit, independent of native pointer events.
use crate::gesture::{GestureStamp, finite_point, stale};
use crate::{Command, CommandOutcome, Session};
use lineto_doc::{ShapeKind, Style};
use lineto_geom::{MAX_STROKE_POINTS, OutlineKind, Point, Rect, recognize_outline};

#[derive(Debug)]
pub struct SmartPenCandidate {
    pub kind: ShapeKind,
    pub bounds: Rect,
    pub style: Style,
}

pub type SmartPenStyles = [Style; ShapeKind::ALL.len()];

impl SmartPenCandidate {
    fn recognize(points: &[Point], styles: &SmartPenStyles) -> Option<Self> {
        let fits = recognize_outline(points);
        let first = fits.first()?;
        // Slightly rounded corners occur in ordinary handwritten rectangles.
        // Prefer the simpler outline when it still fits nearly as well.
        let best = if first.kind == OutlineKind::RoundedRectangle {
            fits.iter()
                .find(|candidate| {
                    candidate.kind == OutlineKind::Rectangle
                        && candidate.score - first.score < 0.025
                })
                .unwrap_or(first)
        } else {
            first
        };
        let ambiguous = fits.iter().any(|other| {
            if best.kind == other.kind {
                return false;
            }
            let margin = match (best.kind, other.kind) {
                (OutlineKind::Rectangle, OutlineKind::RoundedRectangle) => return false,
                (OutlineKind::RoundedRectangle, OutlineKind::Rectangle) => 0.025,
                (
                    OutlineKind::Terminator | OutlineKind::Ellipse | OutlineKind::RoundedRectangle,
                    OutlineKind::Terminator | OutlineKind::Ellipse | OutlineKind::RoundedRectangle,
                ) => 0.018,
                _ => 0.04,
            };
            other.score - best.score < margin
        });
        if best.score > 0.10
            || ambiguous
            || best.bounds.width() < ShapeKind::MIN_INTERACTIVE_SIZE
            || best.bounds.height() < ShapeKind::MIN_INTERACTIVE_SIZE
        {
            return None;
        }
        let mut bounds = best.bounds;
        let kind = match best.kind {
            OutlineKind::Rectangle => ShapeKind::Rect,
            OutlineKind::RoundedRectangle => ShapeKind::RoundedRect,
            OutlineKind::Ellipse => {
                let width = bounds.width();
                let height = bounds.height();
                if width.min(height) / width.max(height) >= 0.90 {
                    let center = bounds.center();
                    let half = width * 0.25 + height * 0.25;
                    bounds = Rect::new(
                        center.x - half,
                        center.y - half,
                        center.x + half,
                        center.y + half,
                    );
                    ShapeKind::Circle
                } else {
                    ShapeKind::Ellipse
                }
            }
            OutlineKind::Diamond => ShapeKind::Diamond,
            OutlineKind::Terminator => ShapeKind::Terminator,
        };
        Some(Self {
            kind,
            bounds,
            style: styles[kind as usize].clone(),
        })
    }
}

#[derive(Debug)]
pub struct SmartPenGesture {
    stamp: GestureStamp,
    points: Vec<Point>,
    tip: Point,
}

impl SmartPenGesture {
    pub fn begin(session: &Session, point: Point) -> Option<Self> {
        finite_point(point).then(|| Self {
            stamp: GestureStamp::new(session),
            points: vec![point],
            tip: point,
        })
    }
    pub fn is_current(&self, session: &Session) -> bool {
        self.stamp.is_current(session)
    }
    pub fn points(&self) -> &[Point] {
        &self.points
    }
    pub fn tip(&self) -> Point {
        self.tip
    }

    /// Throttle normal samples to two display units; force the release sample.
    pub fn sample(&mut self, point: Point, zoom: f64, force: bool) -> Result<bool, &'static str> {
        if !finite_point(point) || !zoom.is_finite() || zoom <= 0.0 {
            return Err("invalid_parameters");
        }
        self.tip = point;
        let changed = self
            .points
            .last()
            .is_some_and(|last| *last != point && (force || last.distance(point) * zoom >= 2.0));
        if changed {
            if self.points.len() >= MAX_STROKE_POINTS {
                return Err("point_budget");
            }
            self.points.push(point);
        }
        Ok(changed)
    }

    pub fn preview(&self, styles: &SmartPenStyles) -> Option<SmartPenCandidate> {
        SmartPenCandidate::recognize(&self.points, styles)
    }

    pub fn finish(self, session: &mut Session, styles: &SmartPenStyles) -> CommandOutcome {
        if !self.is_current(session) {
            return stale();
        }
        let Some(candidate) = self.preview(styles) else {
            return CommandOutcome::Unchanged;
        };
        session.execute(Command::AddShape {
            kind: candidate.kind,
            bounds: candidate.bounds,
            style: candidate.style,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::boundary_point;

    #[test]
    fn smart_pen_recognizes_curved_native_shapes_and_small_gaps() -> Result<(), &'static str> {
        let mut styles: SmartPenStyles = std::array::from_fn(|_| Style::default());
        for (index, style) in styles.iter_mut().enumerate() {
            style.stroke_width = index as f32 + 1.0;
        }
        for (kind, width, height, radius) in [
            (ShapeKind::Circle, 104.0, 100.0, 0.0),
            (ShapeKind::Ellipse, 170.0, 100.0, 0.0),
            (ShapeKind::RoundedRect, 160.0, 100.0, 26.0),
            (ShapeKind::Terminator, 200.0, 84.0, 0.0),
            (ShapeKind::Terminator, 84.0, 200.0, 0.0),
        ] {
            let bounds = Rect::new(40.0, 50.0, 40.0 + width, 50.0 + height);
            let center = bounds.center();
            let mut session = Session::new();
            let points: Vec<_> = (0..=62)
                .map(|step| {
                    let angle = std::f64::consts::TAU * f64::from(step) / 64.0;
                    let toward = Point::new(
                        center.x + angle.cos() * width,
                        center.y + angle.sin() * height,
                    );
                    let on_shape = boundary_point(kind, bounds, radius, toward);
                    let noise = (f64::from(step) * 1.31).sin() * 1.5;
                    Point::new(
                        on_shape.x + noise * angle.cos(),
                        on_shape.y + noise * angle.sin(),
                    )
                })
                .collect();
            let mut gesture = SmartPenGesture::begin(&session, points[0]).ok_or("begin")?;
            for &point in &points[1..] {
                gesture.sample(point, 1.0, false)?;
            }
            let fits = recognize_outline(gesture.points());
            let candidate = gesture.preview(&styles);
            assert_eq!(
                candidate.as_ref().map(|fit| fit.kind),
                Some(kind),
                "{kind:?} {width}×{height}: {fits:?}"
            );
            let candidate = candidate.ok_or("preview")?;
            assert_eq!(candidate.style, styles[kind as usize]);
            if kind == ShapeKind::Circle {
                assert!((candidate.bounds.width() - candidate.bounds.height()).abs() < 1e-9);
            }
            assert!(session.doc().is_empty());
            assert!(matches!(
                gesture.finish(&mut session, &styles),
                CommandOutcome::Applied { .. }
            ));
            assert_eq!(session.doc().elements().iter().count(), 1);
            session.undo();
            assert!(session.doc().is_empty());
        }
        let small_gap = [
            (0.0, 0.0),
            (120.0, 0.0),
            (120.0, 80.0),
            (0.0, 80.0),
            (0.0, 21.0),
        ]
        .map(|(x, y)| Point::new(x, y));
        assert_eq!(
            SmartPenCandidate::recognize(&small_gap, &styles).map(|fit| fit.kind),
            Some(ShapeKind::Rect)
        );
        assert!(SmartPenCandidate::recognize(&small_gap[..4], &styles).is_none());
        Ok(())
    }
}
