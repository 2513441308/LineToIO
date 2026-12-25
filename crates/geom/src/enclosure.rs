use std::collections::{BTreeMap, BTreeSet};

use crate::{Point, Segment, SegmentIntersection, polygon_contains};

pub const MAX_ENCLOSURE_SEGMENTS: usize = 2048;
const MAX_JUNCTIONS: usize = MAX_ENCLOSURE_SEGMENTS * 16;
const PRECISION: f64 = 1_000_000.0;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Vertex(i64, i64);

impl Vertex {
    fn of(p: Point) -> Self {
        Self(
            (p.x * PRECISION).round() as i64,
            (p.y * PRECISION).round() as i64,
        )
    }

    fn point(self) -> Point {
        Point::new(self.0 as f64 / PRECISION, self.1 as f64 / PRECISION)
    }
}

type Neighbors = BTreeMap<Vertex, Vec<Vertex>>;

/// Finds the bounded face containing the pointer, in document coordinates.
/// Intersections and overlapping edges are split before walking the faces.
pub fn enclosing_face(segments: &[Segment], pointer: Point) -> Option<Vec<Point>> {
    if segments.len() > MAX_ENCLOSURE_SEGMENTS
        || !valid(pointer)
        || segments.iter().any(|s| !valid(s.start) || !valid(s.end))
        || segments
            .iter()
            .any(|s| s.distance_to_point(pointer) <= 1.0 / PRECISION)
    {
        return None;
    }
    let graph = junctions(segments)?;
    let mut visited = BTreeSet::new();
    let mut faces = Vec::new();
    for (&from, neighbors) in &graph {
        for &to in neighbors {
            if visited.contains(&(from, to)) {
                continue;
            }
            if let Some(face) = walk_face(&graph, (from, to), &mut visited) {
                faces.push(face);
            }
        }
    }
    let (index, face) = faces
        .iter()
        .enumerate()
        .filter(|(_, (face, _))| polygon_contains(face, pointer))
        .min_by(|(_, (_, a)), (_, (_, b))| a.total_cmp(b))?;
    // A single contour cannot represent a separate island inside this region.
    if faces.iter().enumerate().any(|(i, (inner, area))| {
        i != index
            && *area < face.1
            && inner.iter().all(|&p| polygon_contains(&face.0, p))
            && !inner.iter().any(|p| face.0.contains(p))
    }) {
        return None;
    }
    Some(face.0.clone())
}

fn valid(p: Point) -> bool {
    p.x.abs() <= 1e8 && p.y.abs() <= 1e8
}

fn junctions(segments: &[Segment]) -> Option<Neighbors> {
    let mut splits: Vec<_> = segments.iter().map(|s| vec![s.start, s.end]).collect();
    let mut count = splits.len() * 2;
    for (i, a) in segments.iter().enumerate() {
        for (j, b) in segments.iter().enumerate().skip(i + 1) {
            let points = match a.relation(*b)? {
                SegmentIntersection::Disjoint => continue,
                SegmentIntersection::Point(point) => [point, point],
                SegmentIntersection::Overlap(segment) => [segment.start, segment.end],
            };
            for point in points {
                for index in [i, j] {
                    let segment = segments[index];
                    if point != segment.start && point != segment.end {
                        count += 1;
                        if count > MAX_JUNCTIONS {
                            return None;
                        }
                        splits[index].push(point);
                    }
                }
            }
        }
    }
    let mut edges = BTreeMap::<_, BTreeSet<_>>::new();
    for (points, segment) in splits.iter_mut().zip(segments) {
        points.sort_by(|a, b| {
            a.distance(segment.start)
                .total_cmp(&b.distance(segment.start))
        });
        for pair in points.windows(2) {
            let (a, b) = (Vertex::of(pair[0]), Vertex::of(pair[1]));
            if a != b {
                edges.entry(a).or_default().insert(b);
                edges.entry(b).or_default().insert(a);
            }
        }
    }
    Some(
        edges
            .into_iter()
            .map(|(vertex, neighbors)| {
                let mut neighbors: Vec<_> = neighbors.into_iter().collect();
                let angle = |p: Vertex| ((p.1 - vertex.1) as f64).atan2((p.0 - vertex.0) as f64);
                neighbors.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));
                (vertex, neighbors)
            })
            .collect(),
    )
}

fn walk_face(
    graph: &Neighbors,
    first: (Vertex, Vertex),
    visited: &mut BTreeSet<(Vertex, Vertex)>,
) -> Option<(Vec<Point>, f64)> {
    let mut path = Vec::new();
    let mut edge = first;
    loop {
        if !visited.insert(edge) {
            return None;
        }
        path.push(edge);
        let (a, b) = edge;
        let neighbors = graph.get(&b)?;
        let reverse = neighbors.iter().position(|&p| p == a)?;
        edge = (
            b,
            neighbors[(reverse + neighbors.len() - 1) % neighbors.len()],
        );
        if edge == first {
            break;
        }
    }
    let edges: BTreeSet<_> = path.iter().copied().collect();
    let points: Vec<_> = path
        .into_iter()
        .filter(|&(a, b)| !edges.contains(&(b, a)))
        .map(|(a, _)| a.point())
        .collect();
    let &origin = points.first()?;
    let area: f64 = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(a, b)| (a.x - origin.x) * (b.y - origin.y) - (a.y - origin.y) * (b.x - origin.x))
        .sum();
    (points.len() >= 3 && area > 1e-10).then_some((points, area))
}
