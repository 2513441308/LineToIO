//! Raw document-point sampling for pen, laser previews and eraser sweeps.
use std::collections::HashSet;

use lineto_doc::{BrushKind, ElementId, MAX_STROKE_POINTS, Style};
use lineto_geom::{Point, Segment};

use crate::gesture::{GestureStamp, finite_point, stale};
use crate::{Command, CommandOutcome, Session};

#[derive(Debug)]
pub struct PenGesture {
    stamp: GestureStamp,
    points: Vec<Point>,
    style: Style,
}

impl PenGesture {
    pub fn begin(session: &Session, point: Point, style: Style) -> Option<Self> {
        finite_point(point).then(|| Self {
            stamp: GestureStamp::new(session),
            points: vec![point],
            style,
        })
    }
    pub fn is_current(&self, session: &Session) -> bool {
        self.stamp.is_current(session)
    }
    pub fn points(&self) -> &[Point] {
        &self.points
    }
    pub fn style(&self) -> &Style {
        &self.style
    }
    pub fn update(&mut self, point: Point) {
        if !finite_point(point) || self.points.last() == Some(&point) {
            return;
        }
        if self.points.len() >= MAX_STROKE_POINTS {
            let mut index = 0;
            self.points.retain(|_| {
                index += 1;
                index % 2 == 1
            });
        }
        self.points.push(point);
    }
    pub fn into_laser(self, session: &Session) -> Option<(Vec<Point>, Style)> {
        (self.is_current(session) && self.style.brush.kind == BrushKind::Laser)
            .then_some((self.points, self.style))
    }
    pub fn finish(self, session: &mut Session) -> CommandOutcome {
        if !self.is_current(session) {
            return stale();
        }
        if self.style.brush.kind == BrushKind::Laser {
            return CommandOutcome::Unchanged;
        }
        session.execute(Command::AddStroke {
            points: self.points,
            style: self.style,
        })
    }
}

#[derive(Debug)]
pub struct EraserGesture {
    stamp: GestureStamp,
    last: Point,
    hits: HashSet<ElementId>,
}

impl EraserGesture {
    pub fn begin(session: &Session, point: Point) -> Option<Self> {
        finite_point(point).then(|| Self {
            stamp: GestureStamp::new(session),
            last: point,
            hits: HashSet::new(),
        })
    }
    pub fn is_current(&self, session: &Session) -> bool {
        self.stamp.is_current(session)
    }
    pub fn contains(&self, id: ElementId) -> bool {
        self.hits.contains(&id)
    }
    /// Supply the current radius in document units. A stationary sweep can hit ink too.
    pub fn update(&mut self, session: &Session, point: Point, radius: f64) {
        if !self.is_current(session) || !finite_point(point) || !radius.is_finite() || radius < 0.0
        {
            return;
        }
        let sweep = Segment::new(self.last, point);
        self.last = point;
        let hits =
            crate::strokes_in_sweep(session.doc(), sweep, radius, |id| self.hits.contains(&id));
        self.hits.extend(hits);
    }
    pub fn finish(self, session: &mut Session) -> CommandOutcome {
        if !self.is_current(session) {
            return stale();
        }
        if self.hits.is_empty() {
            return CommandOutcome::Unchanged;
        }
        let ids = session
            .doc()
            .elements()
            .iter()
            .filter_map(|e| self.contains(e.id).then_some(e.id))
            .collect();
        session.execute(Command::Delete { ids })
    }
}
