//! 手绘预览与已落笔的笔迹共用同一条中心线和宽度曲线。
use egui::{Color32, Mesh, Painter, Pos2, Vec2};
use lineto_doc::{BrushFill, BrushKind, BrushStyle, Style};
use lineto_geom::Point;

pub(crate) const MIN_ERASER_RADIUS: f32 = 3.0;
pub(crate) const MAX_ERASER_RADIUS: f32 = 48.0;
pub(crate) const DEFAULT_ERASER_RADIUS: f32 = 8.0;
pub(crate) const LASER_LIFETIME: f64 = 0.85;

pub(crate) fn color(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
}

pub(crate) fn closed(points: &[Point], style: &Style) -> bool {
    points.len() >= 4
        && style.brush.fill != BrushFill::None
        && style.brush.kind != BrushKind::Laser
        && points[0].distance(points[points.len() - 1]) <= 6.0
}

pub(crate) fn contains(points: &[Point], point: Point) -> bool {
    let mut inside = false;
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        if (a.y > point.y) != (b.y > point.y)
            && point.x < a.x + (point.y - a.y) * (b.x - a.x) / (b.y - a.y)
        {
            inside = !inside;
        }
    }
    inside
}

// 使用文档坐标估算运笔速度，缩放、移动或重新打开不会改变粗细变化。
fn weight(step: f64) -> f32 {
    0.72 + 0.63 / (1.0 + step as f32 / 6.0)
}

fn blend(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

// 短距离抖动取邻点均值，长线转角只在局部圆滑，首尾始终跟随指针。
pub(crate) fn samples(points: &[Point], brush: BrushStyle, mut emit: impl FnMut(Point, f32)) {
    let Some(&first) = points.first() else { return };
    let variation = f32::from(brush.pressure.min(100)) / 50.0;
    let smooth = f64::from(brush.smoothing.min(100)) / 50.0;
    let factor = |pressure| 1.0 + (pressure - 1.0) * variation;
    let mut pressure = points.get(1).map_or(1.0, |p| weight(first.distance(*p)));
    emit(first, factor(pressure));
    for (i, pair) in points.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]];
        let length = a.distance(b);
        if length == 0.0 {
            continue;
        }
        pressure += (weight(length) - pressure) * 0.38;
        let Some(&next) = points.get(i + 2) else {
            emit(b, factor(pressure));
            break;
        };
        // 折返处保留实际笔尖位置，避免后续采样把已画出的端头往回拉。
        if brush.kind == BrushKind::Highlighter
            && (b.x - a.x) * (next.x - b.x) + (b.y - a.y) * (next.y - b.y)
                < -0.8 * length * b.distance(next)
        {
            emit(b, factor(pressure));
            continue;
        }
        let reach = (length.min(b.distance(next)) * (0.45 * smooth).min(0.49)).min(3.0 * smooth);
        if reach == 0.0 {
            emit(b, factor(pressure));
            continue;
        }
        let start = blend(b, a, reach / length);
        let end = blend(b, next, reach / b.distance(next));
        if reach > 1.0 {
            emit(start, factor(pressure));
        }
        emit(blend(blend(start, end, 0.5), b, 0.5), factor(pressure));
        if reach > 1.0 {
            emit(end, factor(pressure));
        }
    }
}

// 每个横截面按透明边、实色内侧、实色内侧、透明边排列，拼成连续的抗锯齿笔带。
fn section(mesh: &mut Mesh, center: Pos2, normal: Vec2, radius: f32, pixel: f32, color: Color32) {
    let base = mesh.vertices.len() as u32;
    let outer = radius + pixel * 0.5;
    let inner = (radius - pixel * 0.5).max(0.0);
    let ink = color.gamma_multiply((2.0 * radius / pixel).min(1.0));
    mesh.colored_vertex(center - normal * outer, Color32::TRANSPARENT);
    mesh.colored_vertex(center - normal * inner, ink);
    mesh.colored_vertex(center + normal * inner, ink);
    mesh.colored_vertex(center + normal * outer, Color32::TRANSPARENT);
    if base > 0 {
        for i in base..base + 3 {
            mesh.add_triangle(i - 4, i - 3, i);
            mesh.add_triangle(i, i - 3, i + 1);
        }
    }
}

pub(crate) fn paint(
    painter: &Painter,
    points: &[Point],
    screen: impl Fn(&Point) -> Pos2,
    style: &Style,
    zoom: f32,
    opacity: f32,
) {
    paint_at(painter, points, screen, style, zoom, opacity, 0.0);
}

pub(crate) fn paint_laser_trail(
    painter: &Painter,
    points: &[Point],
    screen: impl Fn(&Point) -> Pos2,
    style: &Style,
    zoom: f32,
    progress: f32,
) {
    paint_at(painter, points, screen, style, zoom, 1.0, progress);
}

fn paint_at(
    painter: &Painter,
    points: &[Point],
    screen: impl Fn(&Point) -> Pos2,
    style: &Style,
    zoom: f32,
    opacity: f32,
    laser_progress: f32,
) {
    let width = (style.stroke_width * zoom).clamp(0.5, 512.0);
    let ink = color(style.stroke).gamma_multiply(opacity);
    let pixel = painter.pixels_per_point().recip();
    let mut path = Vec::with_capacity(points.len());
    let mut distance = 0.0;
    let mut previous: Option<Pos2> = None;
    samples(points, style.brush, |point, pressure| {
        let pos = screen(&point);
        if !pos.is_finite() {
            return;
        }
        if let Some(last) = previous {
            let step = last.distance(pos);
            if step < pixel * 0.1 {
                return;
            }
            let total = distance + step;
            if !total.is_finite() {
                return;
            }
            distance = total;
        }
        path.push((pos, pressure, distance));
        previous = Some(pos);
    });
    if path.len() < 2 {
        if let Some(pos) = previous {
            let ink = if style.brush.kind == BrushKind::Laser {
                ink.gamma_multiply((1.0 - laser_progress).powi(2))
            } else {
                ink
            };
            painter.circle_filled(pos, width * 0.5, ink);
        }
        return;
    }
    if closed(points, style) {
        paint_fill(
            painter,
            path.iter().map(|p| p.0),
            style.brush.fill,
            color(style.fill).gamma_multiply(opacity),
        );
    }
    match style.brush.kind {
        BrushKind::Laser => {
            paint_laser(painter, &path, width, ink, laser_progress);
            return;
        }
        BrushKind::Highlighter => {
            paint_highlighter(painter, &path, width, ink);
            return;
        }
        _ => {}
    }
    let mut mesh = Mesh::default();
    let taper = (width * 4.0).min(distance * 0.35);
    let radius = |at: f32, pressure: f32| {
        let start = 0.63 + 0.37 * (at / taper).min(1.0);
        let tip = if style.brush.kind == BrushKind::Fountain {
            0.16
        } else {
            0.38
        };
        let end = tip + (1.0 - tip) * ((distance - at) / taper).min(1.0);
        width * 0.5 * pressure * start * end
    };
    let grain_spacing = (1.3 * zoom).max(distance / 3072.0).max(pixel * 0.45);
    let mut next_grain = grain_spacing;
    let mut grain = 0_u32;
    let mut direction = (path[1].0 - path[0].0).normalized();
    for (i, &(pos, pressure, at)) in path.iter().enumerate() {
        let next = path.get(i + 1);
        let outgoing = next.map_or(direction, |p| (p.0 - pos).normalized());
        let normal = if direction.dot(outgoing) < -0.9 {
            direction.rot90()
        } else {
            (direction + outgoing).normalized().rot90()
        };
        let r = radius(at, pressure);
        if i == 0 {
            section(&mut mesh, pos - direction * r, normal, 0.0, pixel, ink);
        }
        section(&mut mesh, pos, normal, r, pixel, ink);
        if let Some(&(end, end_pressure, end_at)) = next {
            if style.brush.kind == BrushKind::Crayon {
                while next_grain < end_at {
                    let t = (next_grain - at) / (end_at - at);
                    let p = pressure + (end_pressure - pressure) * t;
                    let speckle = grain.wrapping_mul(0x9e3779b9).rotate_left(15) % 17;
                    let texture = speckle as f32 / 16.0;
                    section(
                        &mut mesh,
                        pos.lerp(end, t),
                        outgoing.rot90(),
                        radius(next_grain, p) * (0.75 + texture * 0.25),
                        pixel,
                        ink.gamma_multiply(0.18 + texture * 0.77),
                    );
                    grain += 1;
                    next_grain += grain_spacing;
                }
                continue;
            }
            // 即使快速划过只收到首尾两个事件，也保留完整的笔腹。
            for cut in [taper, distance - taper] {
                if at < cut && cut < end_at {
                    let t = (cut - at) / (end_at - at);
                    let p = pressure + (end_pressure - pressure) * t;
                    section(
                        &mut mesh,
                        pos.lerp(end, t),
                        outgoing.rot90(),
                        radius(cut, p),
                        pixel,
                        ink,
                    );
                }
            }
        } else {
            section(&mut mesh, pos + direction * r, normal, 0.0, pixel, ink);
        }
        direction = outgoing;
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_laser(
    painter: &Painter,
    path: &[(Pos2, f32, f32)],
    width: f32,
    ink: Color32,
    progress: f32,
) {
    let total = path[path.len() - 1].2;
    let fade_length = total * 0.65;
    let tail = (total + fade_length) * progress - fade_length;
    let head = tail + fade_length;
    let pixel = painter.pixels_per_point().recip();
    let mut glow = Mesh::default();
    let mut core = Mesh::default();
    let mut add = |pos, normal, distance: f32| {
        let strength = ((distance - tail) / fade_length).clamp(0.0, 1.0);
        let color = ink.gamma_multiply(strength);
        section(
            &mut glow,
            pos,
            normal,
            width * 0.5 + 2.5,
            pixel,
            color.gamma_multiply(0.22),
        );
        section(&mut core, pos, normal, width * 0.5, pixel, color);
    };
    let mut incoming = (path[1].0 - path[0].0).normalized();
    for (index, &(pos, _, at)) in path.iter().enumerate() {
        let next = path.get(index + 1);
        let outgoing = next.map_or(incoming, |p| (p.0 - pos).normalized());
        if at >= tail {
            if incoming.dot(outgoing) < -0.8 {
                add(pos, incoming.rot90(), at);
                add(pos, outgoing.rot90(), at);
            } else {
                add(pos, (incoming + outgoing).normalized().rot90(), at);
            }
        }
        if let Some(&(end, _, end_at)) = next {
            // 显式插入渐隐两端，即使整笔只收到首尾两个点也会从起点向前擦除。
            for cut in [tail, head] {
                if at < cut && cut < end_at {
                    add(
                        pos.lerp(end, (cut - at) / (end_at - at)),
                        outgoing.rot90(),
                        cut,
                    );
                }
            }
        }
        incoming = outgoing;
    }
    painter.add(egui::Shape::mesh(glow));
    painter.add(egui::Shape::mesh(core));
}

fn paint_highlighter(painter: &Painter, path: &[(Pos2, f32, f32)], width: f32, ink: Color32) {
    let stroke = egui::Stroke::new(width, ink);
    let radius = width * 0.5;
    let mut line = vec![path[0].0];
    for triple in path.windows(3) {
        let [a, b, c] = [triple[0].0, triple[1].0, triple[2].0];
        line.push(b);
        // 将回折拆为两条连续线，避免折返点两侧的法线抵消，裁掉笔迹端头。
        if (b - a).normalized().dot((c - b).normalized()) < -0.8 {
            painter.add(egui::Shape::line(std::mem::take(&mut line), stroke));
            painter.circle_filled(b, radius, ink);
            line.push(b);
        }
    }
    line.push(path[path.len() - 1].0);
    painter.add(egui::Shape::line(line, stroke));
}

// 在水平扫描线中成对连接交点，凹形和自交轮廓同样适用。
// 斜线模式沿旋转后的坐标扫描，每条线自然裁剪在轮廓内。
fn paint_fill(
    painter: &Painter,
    points: impl Iterator<Item = Pos2>,
    fill: BrushFill,
    ink: Color32,
) {
    if ink.a() == 0 {
        return;
    }
    let hatch = fill == BrushFill::Hatch;
    let project = |p: Pos2| {
        if hatch {
            egui::pos2(
                (p.x - p.y) * std::f32::consts::FRAC_1_SQRT_2,
                (p.x + p.y) * std::f32::consts::FRAC_1_SQRT_2,
            )
        } else {
            p
        }
    };
    let unproject = |p: Pos2| {
        if hatch {
            egui::pos2(
                (p.x + p.y) * std::f32::consts::FRAC_1_SQRT_2,
                (p.y - p.x) * std::f32::consts::FRAC_1_SQRT_2,
            )
        } else {
            p
        }
    };
    let points: Vec<_> = points.map(project).collect();
    let bounds = egui::Rect::from_points(&points);
    let clip = painter.clip_rect();
    let clip = bounds.intersect(egui::Rect::from_points(&[
        project(clip.min),
        project(clip.max),
        project(clip.left_bottom()),
        project(clip.right_top()),
    ]));
    if !clip.is_positive() {
        return;
    }
    // 同时限制扫描行数和扫描边数，避免高缩放下的长轮廓阻塞交互。
    let row_limit = (2_000_000 / points.len()).clamp(1, 1600);
    let step = if hatch {
        7.0
    } else {
        painter.pixels_per_point().recip()
    }
    .max(clip.height() / row_limit as f32);
    let mut mesh = Mesh::default();
    let mut cuts = Vec::new();
    let first_y = (clip.top() / step).floor() * step + step * 0.5;
    for row in 0..=row_limit {
        let y = first_y + row as f32 * step;
        if y >= clip.bottom() {
            break;
        }
        cuts.clear();
        for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
            if (a.y > y) != (b.y > y) {
                cuts.push(a.x + (b.x - a.x) * ((y - a.y) / (b.y - a.y)));
            }
        }
        cuts.sort_unstable_by(f32::total_cmp);
        for span in cuts.chunks_exact(2) {
            let a = span[0].max(clip.left());
            let b = span[1].min(clip.right());
            if a >= b {
                continue;
            }
            if hatch {
                painter.line_segment(
                    [unproject(egui::pos2(a, y)), unproject(egui::pos2(b, y))],
                    egui::Stroke::new(1.5, ink),
                );
            } else {
                mesh.add_colored_rect(
                    egui::Rect::from_min_max(
                        egui::pos2(a, (y - step * 0.5).max(clip.top())),
                        egui::pos2(b, (y + step * 0.5).min(clip.bottom())),
                    ),
                    ink,
                );
            }
        }
    }
    if !mesh.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}
