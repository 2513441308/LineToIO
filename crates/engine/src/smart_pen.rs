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

impl SmartPenCandidate {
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

    pub fn preview(&self, styles: &[Style; 3]) -> Option<SmartPenCandidate> {
        SmartPenCandidate::recognize(&self.points, styles)
    }

    pub fn finish(self, session: &mut Session, styles: &[Style; 3]) -> CommandOutcome {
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
