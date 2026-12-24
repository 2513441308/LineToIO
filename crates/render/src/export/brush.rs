use super::*;
use lineto_doc::{BrushFill, BrushKind};

pub(super) fn lower(
    id: ElementId,
    trace: &crate::BrushTrace,
    style: &Style,
    out: &mut Vec<Mark>,
) -> Result<(), Error> {
    if style.brush.kind == BrushKind::Laser {
        return Err(Error::UnsupportedBrush(id));
    }
    if trace.samples().len() > MAX_COMMANDS / 8 {
        return Err(Error::ComplexityLimit);
    }
    let width = f64::from(style.stroke_width.clamp(0.5, 512.0));
    if !width.is_finite() {
        return Err(Error::InvalidGeometry);
    }
    let mut points: Vec<Point> = Vec::new();
    let mut pressure = Vec::new();
    for &(point, weight) in trace.samples() {
        if point.x.abs() > MAX_COORD
            || point.y.abs() > MAX_COORD
            || !point.x.is_finite()
            || !point.y.is_finite()
            || !weight.is_finite()
        {
            return Err(Error::InvalidGeometry);
        }
        if points.last().is_none_or(|p| p.distance(point) >= 0.005) {
            points.push(point);
            pressure.push(f64::from(weight));
        }
    }
    if let [center] = points.as_slice() {
        let path = ShapeGeometry::Ellipse {
            center: *center,
            rx: width / 2.0,
            ry: width / 2.0,
        }
        .path()?;
        out.push(fill(path, style.stroke));
        return Ok(());
    }
    if points.len() < 2 {
        return Err(Error::InvalidGeometry);
    }
    if trace.is_closed() && style.fill[3] != 0 {
        let boundary = poly(&points, true)?;
        match style.brush.fill {
            BrushFill::None => {}
            BrushFill::Solid => out.push(Mark::Fill {
                path: boundary,
                color: style.fill,
                even_odd: true,
            }),
            BrushFill::Hatch => {
                let b = boundary.bounds().ok_or(Error::InvalidGeometry)?;
                let step = 7.0 * std::f64::consts::SQRT_2;
                let lo = ((b.min_x + b.min_y) / step).floor();
                let hi = ((b.max_x + b.max_y) / step).ceil();
                if hi - lo > 8192.0 {
                    return Err(Error::ComplexityLimit);
                }
                let mut lines = Vec::new();
                for row in lo as i64..=hi as i64 {
                    let c = row as f64 * step;
                    lines.push(PathCommand::MoveTo(Point::new(b.min_x, c - b.min_x)));
                    lines.push(PathCommand::LineTo(Point::new(b.max_x, c - b.max_x)));
                }
                out.push(Mark::Clip {
                    path: boundary,
                    even_odd: true,
                    marks: vec![stroke(Path::new(lines)?, style.fill, 1.5, None, false)],
                });
            }
        }
    }
    if style.brush.kind == BrushKind::Highlighter {
        out.push(stroke(
            poly(&points, false)?,
            style.stroke,
            width,
            None,
            true,
        ));
        return Ok(());
    }
    let mut lengths = vec![0.0];
    for p in points.windows(2) {
        lengths.push(lengths[lengths.len() - 1] + p[0].distance(p[1]));
    }
    let distance = lengths[lengths.len() - 1];
    let taper = (4.0 * width).min(distance * 0.35);
    let tip = if style.brush.kind == BrushKind::Fountain {
        0.16
    } else {
        0.38
    };
    let radius = |at: f64, p: f64| {
        width
            * 0.5
            * p
            * (0.63 + 0.37 * (at / taper).min(1.0))
            * (tip + (1.0 - tip) * ((distance - at) / taper).min(1.0))
    };
    let mut left = Vec::new();
    let mut right = Vec::new();
    let mut grain = Vec::new();
    let mut section = |p: Point, dir: Point, r: f64| {
        left.push(Point::new(p.x - dir.y * r, p.y + dir.x * r));
        right.push(Point::new(p.x + dir.y * r, p.y - dir.x * r));
    };
    let mut incoming = unit(points[0], points[1]);
    let spacing = 1.3_f64.max(distance / 3072.0);
    let mut next_grain = spacing;
    let mut seed = 0_u32;
    for (i, &p) in points.iter().enumerate() {
        let at = lengths[i];
        let next = points.get(i + 1).copied();
        let outgoing = next.map_or(incoming, |n| unit(p, n));
        let dot = incoming.x * outgoing.x + incoming.y * outgoing.y;
        let direction = if dot < -0.9 {
            incoming
        } else {
            unit(
                Point::new(0.0, 0.0),
                Point::new(incoming.x + outgoing.x, incoming.y + outgoing.y),
            )
        };
        let r = radius(at, pressure[i]);
        if i == 0 {
            section(
                Point::new(p.x - incoming.x * r, p.y - incoming.y * r),
                incoming,
                0.0,
            );
        }
        section(p, direction, r);
        if let Some(n) = next {
            let end = lengths[i + 1];
            let interpolate = |cut: f64| {
                let t = (cut - at) / (end - at);
                (
                    Point::new(p.x + (n.x - p.x) * t, p.y + (n.y - p.y) * t),
                    radius(cut, pressure[i] + (pressure[i + 1] - pressure[i]) * t),
                )
            };
            if style.brush.kind == BrushKind::Crayon {
                while next_grain < end {
                    let (q, r) = interpolate(next_grain);
                    let texture =
                        (seed.wrapping_mul(0x9e3779b9).rotate_left(15) % 17) as f64 / 16.0;
                    section(q, outgoing, r * (0.75 + texture * 0.25));
                    let mut color = style.stroke;
                    color[3] = (f64::from(color[3]) * texture * 0.65).round() as u8;
                    let delta = (0.6 + texture * 0.32) * r;
                    let a = Point::new(q.x - outgoing.y * delta, q.y + outgoing.x * delta);
                    let b = Point::new(q.x + outgoing.y * delta, q.y - outgoing.x * delta);
                    grain.push(stroke(
                        poly(&[a, b], false)?,
                        color,
                        (0.5 * spacing).min(1.25),
                        None,
                        false,
                    ));
                    next_grain += spacing;
                    seed += 1;
                }
            } else {
                for cut in [taper, distance - taper] {
                    if at < cut && cut < end {
                        let (pos, r) = interpolate(cut);
                        section(pos, outgoing, r);
                    }
                }
            }
        } else {
            section(
                Point::new(p.x + incoming.x * r, p.y + incoming.y * r),
                incoming,
                0.0,
            );
        }
        incoming = outgoing;
    }
    left.extend(right.into_iter().rev());
    let silhouette = poly(&left, true)?;
    if style.brush.kind == BrushKind::Crayon {
        let mut base = style.stroke;
        base[3] = (f64::from(base[3]) * 0.36).round() as u8;
        out.push(fill(silhouette.clone(), base));
        out.push(Mark::Clip {
            path: silhouette,
            even_odd: false,
            marks: grain,
        });
    } else {
        out.push(fill(silhouette, style.stroke));
    }
    Ok(())
}

fn unit(a: Point, b: Point) -> Point {
    let d = a.distance(b);
    Point::new((b.x - a.x) / d, (b.y - a.y) / d)
}
