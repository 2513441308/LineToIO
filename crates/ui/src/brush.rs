//! 手绘预览与已落笔的笔迹共用同一条中心线和宽度曲线。
use egui::{Color32, Mesh, Painter, Pos2, Vec2};
use lineto_geom::Point;

// 使用文档坐标估算运笔速度，缩放、移动或重新打开不会改变粗细变化。
fn weight(step: f64) -> f32 {
    0.72 + 0.63 / (1.0 + step as f32 / 6.0)
}

fn blend(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

// 短距离抖动取邻点均值，长线转角只在局部圆滑，首尾始终跟随指针。
pub(super) fn samples(points: &[Point], mut emit: impl FnMut(Point, f32)) {
    let Some(&first) = points.first() else { return };
    let mut pressure = points.get(1).map_or(1.0, |p| weight(first.distance(*p)));
    emit(first, pressure);
    for (i, pair) in points.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]];
        let length = a.distance(b);
        if length == 0.0 {
            continue;
        }
        pressure += (weight(length) - pressure) * 0.38;
        let Some(&next) = points.get(i + 2) else {
            emit(b, pressure);
            break;
        };
        let reach = (length.min(b.distance(next)) * 0.45).min(3.0);
        if reach == 0.0 {
            emit(b, pressure);
            continue;
        }
        let start = blend(b, a, reach / length);
        let end = blend(b, next, reach / b.distance(next));
        if reach > 1.0 {
            emit(start, pressure);
        }
        emit(blend(blend(start, end, 0.5), b, 0.5), pressure);
        if reach > 1.0 {
            emit(end, pressure);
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

pub(super) fn paint(
    painter: &Painter,
    points: &[Point],
    screen: impl Fn(&Point) -> Pos2,
    width: f32,
    color: Color32,
) {
    let pixel = painter.pixels_per_point().recip();
    let mut path = Vec::with_capacity(points.len());
    let mut distance = 0.0;
    let mut previous: Option<Pos2> = None;
    samples(points, |point, pressure| {
        let pos = screen(&point);
        if let Some(last) = previous {
            let step = last.distance(pos);
            if step < pixel * 0.1 {
                return;
            }
            distance += step;
        }
        path.push((pos, pressure, distance));
        previous = Some(pos);
    });
    if path.len() < 2 {
        if let Some(pos) = previous {
            painter.circle_filled(pos, width * 0.5, color);
        }
        return;
    }
    let mut mesh = Mesh::default();
    let taper = (width * 4.0).min(distance * 0.35);
    let radius = |at: f32, pressure: f32| {
        let start = 0.63 + 0.37 * (at / taper).min(1.0);
        let end = 0.38 + 0.62 * ((distance - at) / taper).min(1.0);
        width * 0.5 * pressure * start * end
    };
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
            section(&mut mesh, pos - direction * r, normal, 0.0, pixel, color);
        }
        section(&mut mesh, pos, normal, r, pixel, color);
        if let Some(&(end, end_pressure, end_at)) = next {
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
                        color,
                    );
                }
            }
        } else {
            section(&mut mesh, pos + direction * r, normal, 0.0, pixel, color);
        }
        direction = outgoing;
    }
    painter.add(egui::Shape::mesh(mesh));
}
