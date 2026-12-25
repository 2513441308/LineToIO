use std::sync::Arc;

use lineto_geom::{Point, Rect, Segment, SegmentIntersection, polygon_edges, valid_polygon};

use crate::{ElementId, ElementKind, ElementStore, ShapeKind, ShapeOutline, stroke_closed};

impl ElementStore {
    /// Stored coordinates are relative to the shape bounds, so translation and resize share them.
    pub fn outline_vertices(&self, id: ElementId) -> Option<&[Point]> {
        self.structure.outlines.get(&id).map(AsRef::as_ref)
    }

    pub fn outlines(&self) -> impl Iterator<Item = (ElementId, &[Point])> {
        self.structure
            .outlines
            .iter()
            .map(|(&id, points)| (id, points.as_ref()))
    }

    pub fn restore_outline(
        &mut self,
        id: ElementId,
        points: Vec<Point>,
    ) -> Result<(), &'static str> {
        if !self.get(id).is_some_and(|element| {
            let bounds = element.bounds();
            element.is_shape()
                && [bounds.width(), bounds.height()]
                    .into_iter()
                    .all(|size| size.is_finite() && size > 0.0)
        }) || points
            .iter()
            .any(|p| !(0.0..=1.0).contains(&p.x) || !(0.0..=1.0).contains(&p.y))
            || !valid_polygon(&points)
        {
            return Err("invalid_outline");
        }
        Arc::make_mut(&mut self.structure)
            .outlines
            .insert(id, points.into());
        Ok(())
    }

    pub fn custom_outline(&self, id: ElementId) -> Option<Vec<Point>> {
        let bounds = self.get(id)?.bounds();
        Some(
            self.outline_vertices(id)?
                .iter()
                .map(|p| {
                    Point::new(
                        bounds.min_x + p.x * bounds.width(),
                        bounds.min_y + p.y * bounds.height(),
                    )
                })
                .collect(),
        )
    }

    pub fn polygon_outline(&self, id: ElementId) -> Option<Vec<Point>> {
        if let Some(points) = self.custom_outline(id) {
            return Some(points);
        }
        let ElementKind::Shape { kind, bounds, .. } = self.get(id)?.kind else {
            return None;
        };
        native_polygon(kind, bounds)
    }

    pub fn editable_outline(&self, id: ElementId) -> Option<Vec<Point>> {
        if self.is_locked(id) || self.group_of(id).is_some() {
            return None;
        }
        let element = self.get(id).filter(|element| self.is_visible(element))?;
        match &element.kind {
            ElementKind::Stroke { points }
                if stroke_closed(points, &element.style)
                    || (points.len() >= 4 && points.first() == points.last()) =>
            {
                let mut points = points.clone();
                if points.first() == points.last() {
                    points.pop();
                }
                valid_polygon(&points).then_some(points)
            }
            _ => self.polygon_outline(id),
        }
    }

    pub(crate) fn custom_boundary_point(&self, id: ElementId, towards: Point) -> Option<Point> {
        let points = self.custom_outline(id)?;
        let bounds = self.get(id)?.bounds();
        let center = bounds.center();
        let (dx, dy) = (towards.x - center.x, towards.y - center.y);
        let direction = dx.hypot(dy);
        let extent = bounds.width().hypot(bounds.height());
        let ray = if direction > 0.0 && direction.is_finite() {
            Segment::new(
                center,
                Point::new(
                    center.x + dx / direction * extent,
                    center.y + dy / direction * extent,
                ),
            )
        } else {
            Segment::new(center, Point::new(center.x + extent, center.y))
        };
        polygon_edges(&points)
            .filter_map(|edge| match ray.relation(edge) {
                Some(SegmentIntersection::Point(p)) => Some(p),
                Some(SegmentIntersection::Overlap(s)) => Some(s.end),
                _ => None,
            })
            .filter(|&p| p != center)
            .max_by(|a, b| a.distance(center).total_cmp(&b.distance(center)))
            .or_else(|| {
                points
                    .into_iter()
                    .min_by(|a, b| a.distance(towards).total_cmp(&b.distance(towards)))
            })
    }
}

fn native_polygon(kind: ShapeKind, bounds: Rect) -> Option<Vec<Point>> {
    match kind.outline() {
        ShapeOutline::Rect => Some(vec![
            Point::new(bounds.min_x, bounds.min_y),
            Point::new(bounds.max_x, bounds.min_y),
            Point::new(bounds.max_x, bounds.max_y),
            Point::new(bounds.min_x, bounds.max_y),
        ]),
        ShapeOutline::Polygon(poly) => {
            let center = bounds.center();
            Some(
                poly.vertices
                    .iter()
                    .map(|p| {
                        Point::new(
                            center.x + p.x * bounds.width() * 0.5,
                            center.y + p.y * bounds.height() * 0.5,
                        )
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}
