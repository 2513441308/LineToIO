//! Paths in document coordinates. Flattening approximates centerlines, not filled regions.

use crate::segment::{clip_valid, finite};
use crate::{Point, Rect, Segment, Transform};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCommand {
    MoveTo(Point),
    LineTo(Point),
    QuadTo(Point, Point),
    CubicTo(Point, Point, Point),
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    InvalidContour,
    NonFinite,
    InvalidTolerance,
    InvalidClip,
    BudgetExceeded,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    commands: Vec<PathCommand>,
}

#[derive(Clone, Copy)]
struct Curve {
    points: [Point; 4],
    degree: usize,
}

impl Path {
    pub fn new(commands: Vec<PathCommand>) -> Result<Self, PathError> {
        let path = Self { commands };
        path.for_each_curve(|_, _| Ok(()))?;
        Ok(path)
    }

    pub fn commands(&self) -> &[PathCommand] {
        &self.commands
    }

    /// Conservative bound including control points; suitable for culling.
    pub fn bounds(&self) -> Option<Rect> {
        self.commands
            .iter()
            .flat_map(|c| c.points().into_iter().flatten())
            .map(|p| Rect::from_points(p, p))
            .reduce(Rect::union)
    }

    pub fn transformed(&self, transform: Transform) -> Result<Self, PathError> {
        if !transform.is_finite() {
            return Err(PathError::NonFinite);
        }
        let map = |p| transform.apply(p);
        Self::new(
            self.commands
                .iter()
                .map(|&c| match c {
                    PathCommand::MoveTo(p) => PathCommand::MoveTo(map(p)),
                    PathCommand::LineTo(p) => PathCommand::LineTo(map(p)),
                    PathCommand::QuadTo(a, b) => PathCommand::QuadTo(map(a), map(b)),
                    PathCommand::CubicTo(a, b, c) => PathCommand::CubicTo(map(a), map(b), map(c)),
                    PathCommand::Close => PathCommand::Close,
                })
                .collect(),
        )
    }

    /// Returns one polyline per contour. Tolerance is measured in document units.
    /// Depth or segment budget exhaustion returns an error, never a partial outline.
    pub fn flatten(
        &self,
        tolerance: f64,
        max_segments: usize,
    ) -> Result<Vec<Vec<Point>>, PathError> {
        if !tolerance.is_finite() || tolerance <= 0.0 {
            return Err(PathError::InvalidTolerance);
        }
        let mut contours: Vec<Vec<Point>> = Vec::new();
        let mut remaining = max_segments;
        self.for_each_curve(|start, curve| {
            if let Some(p) = start {
                contours.push(vec![p]);
            }
            if let Some(c) = curve {
                let trace = contours.last_mut().ok_or(PathError::InvalidContour)?;
                c.flatten(tolerance, 32, &mut remaining, trace)?;
            }
            Ok(())
        })?;
        Ok(contours)
    }

    /// Clips flattened centerlines to a rectangle. Does not close contours or clip fills.
    pub fn clipped_segments(
        &self,
        rect: Rect,
        tolerance: f64,
        max_segments: usize,
    ) -> Result<Vec<Segment>, PathError> {
        if !clip_valid(rect) {
            return Err(PathError::InvalidClip);
        }
        let contours = self.flatten(tolerance, max_segments)?;
        let mut clipped = Vec::new();
        for pair in contours.iter().flat_map(|points| points.windows(2)) {
            if let Some(line) = Segment::new(pair[0], pair[1])
                .checked_clip(rect)
                .map_err(|()| PathError::NonFinite)?
            {
                clipped.push(line);
            }
        }
        Ok(clipped)
    }

    fn for_each_curve(
        &self,
        mut emit: impl FnMut(Option<Point>, Option<Curve>) -> Result<(), PathError>,
    ) -> Result<(), PathError> {
        let mut current = None;
        let mut origin = None;
        for &cmd in &self.commands {
            if !cmd.points().into_iter().flatten().all(finite) {
                return Err(PathError::NonFinite);
            }
            if let PathCommand::MoveTo(p) = cmd {
                current = Some(p);
                origin = Some(p);
                emit(Some(p), None)?;
                continue;
            }
            let start = current.ok_or(PathError::InvalidContour)?;
            let mut points = [start; 4];
            let degree = if matches!(cmd, PathCommand::Close) {
                points[1] = origin.ok_or(PathError::InvalidContour)?;
                1
            } else {
                let mut count = 0;
                for p in cmd.points().into_iter().flatten() {
                    count += 1;
                    points[count] = p;
                }
                count
            };
            emit(None, Some(Curve { points, degree }))?;
            current = (!matches!(cmd, PathCommand::Close)).then_some(points[degree]);
        }
        Ok(())
    }
}

impl PathCommand {
    fn points(self) -> [Option<Point>; 3] {
        match self {
            Self::MoveTo(p) | Self::LineTo(p) => [Some(p), None, None],
            Self::QuadTo(a, b) => [Some(a), Some(b), None],
            Self::CubicTo(a, b, c) => [Some(a), Some(b), Some(c)],
            Self::Close => [None; 3],
        }
    }
}

impl Curve {
    fn flatten(
        self,
        tolerance: f64,
        depth: u8,
        remaining: &mut usize,
        output: &mut Vec<Point>,
    ) -> Result<(), PathError> {
        let a = self.points[0];
        let b = self.points[self.degree];
        if self.points[1..self.degree]
            .iter()
            .all(|&p| chord_distance(a, b, p) <= tolerance)
        {
            *remaining = remaining.checked_sub(1).ok_or(PathError::BudgetExceeded)?;
            output.push(b);
            return Ok(());
        }
        if depth == 0 || *remaining == 0 {
            return Err(PathError::BudgetExceeded);
        }
        let (mut left, mut right, mut row) = (self, self, self.points);
        for i in 1..=self.degree {
            for j in 0..=self.degree - i {
                row[j] = Point::new(
                    row[j].x.midpoint(row[j + 1].x),
                    row[j].y.midpoint(row[j + 1].y),
                );
            }
            left.points[i] = row[0];
            right.points[self.degree - i] = row[self.degree - i];
        }
        left.flatten(tolerance, depth - 1, remaining, output)?;
        right.flatten(tolerance, depth - 1, remaining, output)
    }
}

fn chord_distance(a: Point, b: Point, p: Point) -> f64 {
    let (dx, dy, x, y) = (b.x - a.x, b.y - a.y, p.x - a.x, p.y - a.y);
    let length = dx.hypot(dy);
    if length == 0.0 {
        return x.hypot(y);
    }
    if !length.is_finite() || !x.is_finite() || !y.is_finite() {
        return f64::INFINITY;
    }
    let t = (x * (dx / length) + y * (dy / length)).clamp(0.0, length);
    (x - (dx / length) * t).hypot(y - (dy / length) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubic_and_quadratic_flatten_within_the_requested_error() -> Result<(), PathError> {
        let a = Point::new(0.0, 0.0);
        let b = Point::new(0.0, 90.0);
        let c = Point::new(90.0, 90.0);
        let d = Point::new(90.0, 0.0);
        let path = Path::new(vec![
            PathCommand::MoveTo(a),
            PathCommand::CubicTo(b, c, d),
            PathCommand::MoveTo(a),
            PathCommand::QuadTo(b, d),
            PathCommand::Close,
        ])?;
        let tolerance = 0.25;
        let lines = path.flatten(tolerance, 512)?;
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].first(), Some(&a));
        assert_eq!(lines[0].last(), Some(&d));
        assert_eq!(lines[1].last(), Some(&a));
        assert_eq!(path.bounds(), Some(Rect::new(0.0, 0.0, 90.0, 90.0)));
        for step in 0..=100 {
            let t = f64::from(step) / 100.0;
            let u = 1.0 - t;
            let cubic = Point::new(
                3.0 * u * t * t * c.x + t * t * t * d.x,
                3.0 * u * u * t * b.y + 3.0 * u * t * t * c.y,
            );
            let quad = Point::new(t * t * d.x, 2.0 * u * t * b.y);
            for (contour, p) in lines.iter().zip([cubic, quad]) {
                assert!(contour.windows(2).any(|v| Segment::new(v[0],v[1]).distance_to_point(p) <= tolerance + 1e-10));
            }
        }
        assert_eq!(path.flatten(tolerance, 1), Err(PathError::BudgetExceeded));
        Ok(())
    }

    #[test]
    fn clipping_keeps_visible_centerlines_and_does_not_join_contours() -> Result<(), PathError> {
        let path = Path::new(vec![
            PathCommand::MoveTo(Point::new(-5.0, 4.0)),
            PathCommand::LineTo(Point::new(15.0, 4.0)),
            PathCommand::MoveTo(Point::new(15.0, 16.0)),
            PathCommand::LineTo(Point::new(-5.0, 16.0)),
        ])?;
        let clip = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(
            path.clipped_segments(clip, 0.25, 8)?,
            vec![Segment::new(Point::new(0.0, 4.0), Point::new(10.0, 4.0))]
        );
        assert_eq!(
            path.transformed(Transform::translate(2.0, 3.0))?.bounds(),
            Some(Rect::new(-3.0, 7.0, 17.0, 19.0))
        );
        assert_eq!(
            path.clipped_segments(Rect::new(1.0, 1.0, 0.0, 0.0), 0.25, 8),
            Err(PathError::InvalidClip)
        );
        Ok(())
    }

    #[test]
    fn bad_commands_and_tolerances_are_rejected() {
        assert_eq!(
            Path::new(vec![PathCommand::Close]),
            Err(PathError::InvalidContour)
        );
        assert_eq!(
            Path::new(vec![PathCommand::MoveTo(Point::new(f64::NAN, 0.0))]),
            Err(PathError::NonFinite)
        );
        assert_eq!(
            Path::default().flatten(0.0, 1),
            Err(PathError::InvalidTolerance)
        );
    }
}
