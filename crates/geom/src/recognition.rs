use crate::{Point, Rect, Segment};

const SAMPLES: usize = 64;
const SAMPLES_PER_QUARTER: usize = SAMPLES / 4;
pub const MAX_STROKE_POINTS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineKind {
    Rectangle,
    RoundedRectangle,
    Ellipse,
    Diamond,
    Terminator,
}

#[derive(Clone, Copy, Debug)]
pub struct OutlineFit {
    pub kind: OutlineKind,
    pub bounds: Rect,
    pub score: f64,
}

/// Compare a single nearly closed stroke against each supported outline.
pub fn recognize_outline(points: &[Point]) -> Vec<OutlineFit> {
    if !(4..=MAX_STROKE_POINTS).contains(&points.len())
        || points.iter().any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        return Vec::new();
    }
    let mut points = points.to_vec();
    points.dedup();
    let start = points[0];
    let end = points[points.len() - 1];
    let bounds = points
        .iter()
        .copied()
        .fold(Rect::from_points(start, start), |r, p| {
            Rect::from_points(
                Point::new(r.min_x.min(p.x), r.min_y.min(p.y)),
                Point::new(r.max_x.max(p.x), r.max_y.max(p.y)),
            )
        });
    let width = bounds.width();
    let height = bounds.height();
    let diagonal = width.hypot(height);
    if !diagonal.is_finite()
        || width <= 0.0
        || height <= 0.0
        || start.distance(end) > diagonal * 0.17
    {
        return Vec::new();
    }
    if start != end {
        points.push(start);
    }
    if points.len() < 5 {
        return Vec::new();
    }
    let segments: Vec<_> = points
        .windows(2)
        .map(|p| Segment::new(p[0], p[1]))
        .collect();
    let lengths: Vec<_> = segments.iter().map(|s| s.start.distance(s.end)).collect();
    let length: f64 = lengths.iter().sum();
    if !(0.60..=1.30).contains(&(length / (2.0 * (width + height)))) {
        return Vec::new();
    }
    let unit_segments: Vec<_> = segments
        .iter()
        .map(|s| {
            let normalize = |p: Point| {
                Point::new(
                    (p.x - bounds.min_x) / diagonal,
                    (p.y - bounds.min_y) / diagonal,
                )
            };
            Segment::new(normalize(s.start), normalize(s.end))
        })
        .collect();
    if has_intersection(&unit_segments) {
        return Vec::new();
    }
    let normalize = |p: Point| {
        Point::new(
            (p.x - bounds.min_x) / width * 2.0 - 1.0,
            (p.y - bounds.min_y) / height * 2.0 - 1.0,
        )
    };
    let normalized: Vec<_> = segments
        .iter()
        .map(|s| Segment::new(normalize(s.start), normalize(s.end)))
        .collect();
    let mut index = 0;
    let mut prefix = 0.0;
    let sampled: [Point; SAMPLES] = std::array::from_fn(|i| {
        let at = i as f64 / SAMPLES as f64 * length;
        while index + 1 < segments.len() && prefix + lengths[index] < at {
            prefix += lengths[index];
            index += 1;
        }
        normalize(interpolate(segments[index], (at - prefix) / lengths[index]))
    });
    let mut fits: Vec<_> = [
        OutlineKind::Rectangle,
        OutlineKind::RoundedRectangle,
        OutlineKind::Ellipse,
        OutlineKind::Diamond,
        OutlineKind::Terminator,
    ]
    .into_iter()
    .filter_map(|kind| {
        let score = fit(kind, bounds, &sampled, &normalized)?;
        Some(OutlineFit {
            kind,
            bounds,
            score,
        })
    })
    .collect();
    fits.sort_by(|a, b| a.score.total_cmp(&b.score));
    fits
}

fn interpolate(line: Segment, t: f64) -> Point {
    Point::new(
        line.start.x + (line.end.x - line.start.x) * t,
        line.start.y + (line.end.y - line.start.y) * t,
    )
}

fn has_intersection(segments: &[Segment]) -> bool {
    const TOLERANCE: f64 = 1e-9;
    for (index, &first) in segments.iter().enumerate() {
        let padded_bounds = Rect::new(
            first.start.x.min(first.end.x) - TOLERANCE,
            first.start.y.min(first.end.y) - TOLERANCE,
            first.start.x.max(first.end.x) + TOLERANCE,
            first.start.y.max(first.end.y) + TOLERANCE,
        );
        let next = segments[(index + 1) % segments.len()];
        if first.distance_to_point(next.end) <= TOLERANCE
            || next.distance_to_point(first.start) <= TOLERANCE
        {
            return true;
        }
        for (other, &second) in segments.iter().enumerate().skip(index + 2) {
            if (index != 0 || other + 1 != segments.len())
                && padded_bounds.intersects(second.bounds())
                && first.distance_to_segment(second) <= TOLERANCE
            {
                return true;
            }
        }
    }
    false
}

fn fit(
    kind: OutlineKind,
    bounds: Rect,
    samples: &[Point; SAMPLES],
    stroke: &[Segment],
) -> Option<f64> {
    let short = bounds.width().min(bounds.height());
    let long = bounds.width().max(bounds.height());
    match kind {
        OutlineKind::Rectangle => fit_template(&box_template(bounds, 0.0), samples, stroke, true),
        OutlineKind::RoundedRectangle => [0.30, 0.50, 0.70]
            .into_iter()
            .filter_map(|r| fit_template(&box_template(bounds, r), samples, stroke, false))
            .min_by(f64::total_cmp),
        OutlineKind::Terminator if long / short >= 1.45 => {
            fit_template(&box_template(bounds, 1.0), samples, stroke, false)
        }
        OutlineKind::Terminator => None,
        OutlineKind::Ellipse => fit_template(
            &std::array::from_fn(|i| {
                let angle = i as f64 / SAMPLES as f64 * std::f64::consts::TAU;
                Point::new(angle.cos(), angle.sin())
            }),
            samples,
            stroke,
            false,
        ),
        OutlineKind::Diamond => {
            let vertices = [
                Point::new(0.0, -1.0),
                Point::new(1.0, 0.0),
                Point::new(0.0, 1.0),
                Point::new(-1.0, 0.0),
            ];
            let template = std::array::from_fn(|i| {
                let side = i / SAMPLES_PER_QUARTER;
                interpolate(
                    Segment::new(vertices[side], vertices[(side + 1) % 4]),
                    (i % SAMPLES_PER_QUARTER) as f64 / SAMPLES_PER_QUARTER as f64,
                )
            });
            fit_template(&template, samples, stroke, true)
        }
    }
}

fn box_template(bounds: Rect, radius_ratio: f64) -> [Point; SAMPLES] {
    let radius = bounds.width().min(bounds.height()) * radius_ratio;
    let rx = radius / bounds.width();
    let ry = radius / bounds.height();
    let centers = [
        (1.0 - rx, -1.0 + ry),
        (1.0 - rx, 1.0 - ry),
        (-1.0 + rx, 1.0 - ry),
        (-1.0 + rx, -1.0 + ry),
    ];
    let corner = |side: usize, along: f64| {
        let angle = (side as f64 - 1.0 + along) * std::f64::consts::FRAC_PI_2;
        let (x, y) = centers[side];
        Point::new(x + rx * angle.cos(), y + ry * angle.sin())
    };
    std::array::from_fn(|i| {
        let side = i / SAMPLES_PER_QUARTER;
        let along = (i % SAMPLES_PER_QUARTER) as f64 / SAMPLES_PER_QUARTER as f64;
        if radius_ratio == 0.0 {
            interpolate(
                Segment::new(corner(side, 0.0), corner((side + 1) % 4, 0.0)),
                along,
            )
        } else if along < 0.5 {
            corner(side, along * 2.0)
        } else {
            interpolate(
                Segment::new(corner(side, 1.0), corner((side + 1) % 4, 0.0)),
                along * 2.0 - 1.0,
            )
        }
    })
}

fn fit_template(
    outline: &[Point; SAMPLES],
    samples: &[Point; SAMPLES],
    stroke: &[Segment],
    sharp_corners: bool,
) -> Option<f64> {
    let closest = |point, lines: &[Segment]| {
        lines
            .iter()
            .map(|line| line.distance_to_point(point))
            .fold(f64::INFINITY, f64::min)
    };
    if sharp_corners
        && outline
            .iter()
            .step_by(SAMPLES_PER_QUARTER)
            .any(|&v| closest(v, stroke) > 0.25)
    {
        return None;
    }
    let template: [Segment; SAMPLES] =
        std::array::from_fn(|i| Segment::new(outline[i], outline[(i + 1) % SAMPLES]));
    let mut distances = [0.0; SAMPLES * 2];
    let (forward, reverse) = distances.split_at_mut(SAMPLES);
    for (distance, &sample) in forward.iter_mut().zip(samples) {
        *distance = closest(sample, &template);
    }
    for (line, distance) in template.iter().zip(reverse.iter_mut()) {
        *distance = closest(interpolate(*line, 0.5), stroke);
    }
    if reverse
        .chunks_exact(SAMPLES_PER_QUARTER)
        .any(|part| part.iter().filter(|&&d| d <= 0.20).count() < 12)
    {
        return None;
    }
    let mean = distances.iter().sum::<f64>() / distances.len() as f64;
    distances.sort_unstable_by(f64::total_cmp);
    let p95 = distances[121];
    (mean <= 0.14 && p95 <= 0.30).then_some(0.7 * mean + 0.3 * p95)
}
