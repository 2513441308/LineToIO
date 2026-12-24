//! Formal shape outlines and arrow metrics. The shape outline is lowered to commands only
//! by consumers that need a general path; the desktop can keep native analytic primitives.
use crate::DashPattern;
use lineto_doc::{ShapeKind, ShapeOutline, StrokeStyle};
use lineto_geom::{Path, PathCommand, PathError, Point, Rect};

#[derive(Clone, Debug, PartialEq)]
pub enum ShapeGeometry {
    Rectangle { bounds: Rect, radius: f64 },
    Ellipse { center: Point, rx: f64, ry: f64 },
    Polygon(Vec<Point>),
}

pub fn shape_geometry(kind: ShapeKind, bounds: Rect, corner_radius: f64) -> ShapeGeometry {
    let rx = bounds.width() * 0.5;
    let ry = bounds.height() * 0.5;
    let center = bounds.center();
    match kind.outline() {
        ShapeOutline::Ellipse => ShapeGeometry::Ellipse { center, rx, ry },
        ShapeOutline::Polygon(poly) => ShapeGeometry::Polygon(
            poly.vertices
                .iter()
                .map(|p| Point::new(center.x + p.x * rx, center.y + p.y * ry))
                .collect(),
        ),
        outline => {
            let capacity = rx.min(ry).max(0.0);
            let radius = match outline {
                ShapeOutline::Terminator => capacity,
                ShapeOutline::RoundedRect => corner_radius.max(0.0).min(capacity),
                _ => 0.0,
            };
            ShapeGeometry::Rectangle { bounds, radius }
        }
    }
}

impl ShapeGeometry {
    /// Equivalent vector outline using the usual cubic approximation for quarter ellipses.
    pub fn path(&self) -> Result<Path, PathError> {
        use PathCommand::{Close, CubicTo, LineTo, MoveTo};
        const CURVE: f64 = 0.552_284_749_830_793_6;
        let p = Point::new;
        let commands = match self {
            Self::Polygon(points) => {
                let Some((&first, rest)) = points.split_first() else {
                    return Err(PathError::InvalidContour);
                };
                std::iter::once(MoveTo(first))
                    .chain(rest.iter().copied().map(LineTo))
                    .chain([Close])
                    .collect()
            }
            Self::Ellipse { center, rx, ry } => {
                let (x, y) = (center.x, center.y);
                let (a, b) = (rx * CURVE, ry * CURVE);
                vec![
                    MoveTo(p(x + rx, y)),
                    CubicTo(p(x + rx, y + b), p(x + a, y + ry), p(x, y + ry)),
                    CubicTo(p(x - a, y + ry), p(x - rx, y + b), p(x - rx, y)),
                    CubicTo(p(x - rx, y - b), p(x - a, y - ry), p(x, y - ry)),
                    CubicTo(p(x + a, y - ry), p(x + rx, y - b), p(x + rx, y)),
                    Close,
                ]
            }
            Self::Rectangle { bounds, radius: r } => {
                let Rect {
                    min_x: x,
                    min_y: y,
                    max_x: i,
                    max_y: j,
                } = *bounds;
                if *r == 0.0 {
                    vec![
                        MoveTo(p(x, y)),
                        LineTo(p(i, y)),
                        LineTo(p(i, j)),
                        LineTo(p(x, j)),
                        Close,
                    ]
                } else {
                    let d = r * (1.0 - CURVE);
                    vec![
                        MoveTo(p(x + r, y)),
                        LineTo(p(i - r, y)),
                        CubicTo(p(i - d, y), p(i, y + d), p(i, y + r)),
                        LineTo(p(i, j - r)),
                        CubicTo(p(i, j - d), p(i - d, j), p(i - r, j)),
                        LineTo(p(x + r, j)),
                        CubicTo(p(x + d, j), p(x, j - d), p(x, j - r)),
                        LineTo(p(x, y + r)),
                        CubicTo(p(x, y + d), p(x + d, y), p(x + r, y)),
                        Close,
                    ]
                }
            }
        };
        Path::new(commands)
    }
}

/// Canvas point widths include the existing visibility floor and ceiling.
pub fn arrow_stroke_width(width: f32, zoom: f32) -> f32 {
    (width * zoom).clamp(0.75, 12.0)
}

/// Dash and gap in destination points at the requested zoom; unit zoom gives document units.
pub fn arrow_dash(style: StrokeStyle, zoom: f32) -> Option<DashPattern> {
    let (dash, gap) = match style {
        StrokeStyle::Solid => return None,
        StrokeStyle::Dashed => (8.0, 5.0),
        StrokeStyle::Dotted => (1.0, 4.0),
    };
    let scale = zoom.clamp(0.5, 2.0);
    Some(DashPattern {
        dash: dash * scale,
        gap: gap * scale,
    })
}

/// Arrowhead triangle; endpoints and width are in destination points.
pub fn arrow_head(from: Point, tip: Point, width: f32, zoom: f32) -> Option<[Point; 3]> {
    let len = from.distance(tip);
    if !len.is_finite() || len < 1.0 {
        return None;
    }
    let size = f64::from((10.0 * zoom + width * 2.5).clamp(5.0, 34.0)).min(len * 0.85);
    let dx = (tip.x - from.x) * size / len;
    let dy = (tip.y - from.y) * size / len;
    Some([
        tip,
        Point::new(tip.x - dx - dy / 2.0, tip.y - dy + dx / 2.0),
        Point::new(tip.x - dx + dy / 2.0, tip.y - dy - dx / 2.0),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formal_shape_paths_reach_exact_extrema_and_close() -> Result<(), PathError> {
        let bounds = Rect::new(-100.0, 15.0, 20.0, 75.0);
        for &kind in ShapeKind::ALL {
            let geometry = shape_geometry(kind, bounds, 90.0);
            let path = geometry.path()?;
            assert_eq!(path.bounds(), Some(bounds), "{kind:?}");
            assert_eq!(path.commands().last(), Some(&PathCommand::Close));
            if let ShapeGeometry::Rectangle { radius, .. } = geometry {
                assert_eq!(radius, if kind == ShapeKind::Rect { 0.0 } else { 30.0 });
            }
        }
        Ok(())
    }

    #[test]
    fn arrow_head_tip_and_dash_metrics_keep_legacy_screen_limits() {
        let tip = Point::new(100.0, 30.0);
        assert_eq!(
            arrow_head(Point::new(0.0, 30.0), tip, 2.0, 1.0),
            Some([tip, Point::new(85.0, 37.5), Point::new(85.0, 22.5)])
        );
        assert_eq!(arrow_head(tip, tip, 2.0, 1.0), None);
        assert_eq!(arrow_stroke_width(2.0, 0.1), 0.75);
        assert_eq!(arrow_stroke_width(2.0, 10.0), 12.0);
        assert_eq!(
            arrow_dash(StrokeStyle::Dotted, 0.1),
            Some(DashPattern {
                dash: 0.5,
                gap: 2.0
            })
        );
        assert_eq!(
            arrow_dash(StrokeStyle::Dashed, 10.0),
            Some(DashPattern {
                dash: 16.0,
                gap: 10.0
            })
        );
        assert_eq!(arrow_dash(StrokeStyle::Solid, 1.0), None);
    }
}
