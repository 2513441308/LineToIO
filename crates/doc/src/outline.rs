//! 形状真实轮廓几何：径向交点和最近轮廓距离，纯文档坐标。
use crate::ShapeKind;
use lineto_geom::{Point, Rect};

const ELLIPSE_MAX_ITERATIONS: usize = 200;
const ELLIPSE_INTERVAL_TOLERANCE: f64 = 1e-14;
const ELLIPSE_RESIDUAL_TOLERANCE: f64 = 1e-9;
/// 轴向舍入误差界系数：第三轮复核证明 `e = ε(|c| + 2h + 2|d|)` 满足
/// `e >= |h_hat - h| + |d_hat - d|`、`e >= 4u·h`、`e >= 4u·|d_hat|`、`e >= 2u·|c_hat|`。
const TOLERANCE_SECOND_TERM: f64 = 2.0;

/// 点到形状真实轮廓的最近距离。内部和边界上 `inside = true` 且 `distance = 0`；
/// 外部 `distance` 为到轮廓的最短欧氏距离。无效几何或非有限输入返回 `None`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlineProximity {
    pub distance: f64,
    pub inside: bool,
}

/// 计算文档坐标点到指定形状真实轮廓的距离和内部/边界状态。
///
/// `bounds` 四边必须有限且 `max > min`，半宽/半高必须有限且严格大于 0
/// （零尺寸、负尺寸/反向 bounds、half 下溢返回 `None`）；
/// 圆角矩形半径按 `[0, min(half_width, half_height)]` 约束，负值按 0、超限按上限；
/// 起止框沿用现有轮廓语义总是按两端全圆处理；非有限半径、非有限点坐标或任何
/// 非有限几何/中间结果返回 `None`，不产生 NaN/Inf 作为有效距离；椭圆在极端比例下
/// 若归一化短轴/短轴平方下溢导致无法可靠求解，也返回 `None`，不静默替换形状。
/// 半宽/半高小于 `MIN_POSITIVE / EPSILON` 时中间量会落入次正规区而失去相对误差保证，
/// 一律返回 `None`；坐标量级大到无法把半尺寸与舍入误差分离时（`s >= h`）同样返回 `None`。
pub fn outline_proximity(
    kind: ShapeKind,
    bounds: Rect,
    corner_radius: f64,
    point: Point,
) -> Option<OutlineProximity> {
    if !point.x.is_finite() || !point.y.is_finite() || !corner_radius.is_finite() {
        return None;
    }
    let (center, hx, hy) = bounds_geometry(bounds)?;
    let min_half_extent = f64::MIN_POSITIVE / f64::EPSILON;
    if hx < min_half_extent || hy < min_half_extent {
        return None;
    }
    let dx = point.x - center.x;
    let dy = point.y - center.y;
    if !dx.is_finite() || !dy.is_finite() {
        return None;
    }
    // 每轴独立误差界：s 覆盖 width/half/center 传播到 dx 的误差，e 再加 dx 自身减法舍入。
    let s_x = f64::EPSILON * (center.x.abs() + TOLERANCE_SECOND_TERM * hx);
    let s_y = f64::EPSILON * (center.y.abs() + TOLERANCE_SECOND_TERM * hy);
    if !s_x.is_finite() || !s_y.is_finite() || s_x >= hx || s_y >= hy {
        return None;
    }
    let e_x = s_x + TOLERANCE_SECOND_TERM * f64::EPSILON * dx.abs();
    let e_y = s_y + TOLERANCE_SECOND_TERM * f64::EPSILON * dy.abs();
    if !e_x.is_finite() || !e_y.is_finite() {
        return None;
    }
    let boundary_tolerance = AxisBoundaryTolerance { x: e_x, y: e_y };
    let proximity = match kind.outline() {
        ShapeOutline::Rect => box_proximity(dx, dy, hx, hy, boundary_tolerance),
        ShapeOutline::RoundedRect => {
            let radius = corner_radius.max(0.0).min(hx.min(hy));
            rounded_box_proximity(dx, dy, hx, hy, radius, boundary_tolerance)
        }
        ShapeOutline::Terminator => {
            // 与 boundary_point/shape_paint 一致：起止框半径固定为短半轴。
            rounded_box_proximity(dx, dy, hx, hy, hx.min(hy), boundary_tolerance)
        }
        ShapeOutline::Ellipse => ellipse_proximity(dx, dy, hx, hy, boundary_tolerance),
        ShapeOutline::Polygon(polygon) => {
            polygon_proximity(polygon, dx, dy, hx, hy, boundary_tolerance)
        }
    }?;
    if !proximity.distance.is_finite() || proximity.distance < 0.0 {
        return None;
    }
    let valid_inside_state = if proximity.inside {
        proximity.distance == 0.0
    } else {
        proximity.distance > 0.0
    };
    if !valid_inside_state {
        return None;
    }
    Some(proximity)
}

#[derive(Clone, Copy)]
struct AxisBoundaryTolerance {
    x: f64,
    y: f64,
}

/// 缩放版 hypot：先按最大分量归一化再求平方和开方，避免中间平方上溢/下溢，
/// 规避标准 `f64::hypot` 未承诺 ulp 精度的问题。
/// 前提：IEEE-754 基本运算（含 `sqrt` 正确舍入）与渐进下溢；误差上界 `5.1u·hypot + η`。
fn scaled_hypot(x: f64, y: f64) -> Option<f64> {
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    let ax = x.abs();
    let ay = y.abs();
    let scale = ax.max(ay);
    if scale == 0.0 {
        return Some(0.0);
    }
    if !scale.is_finite() {
        return None;
    }
    let rx = x / scale;
    let ry = y / scale;
    let squares = rx * rx + ry * ry;
    if !squares.is_finite() || squares <= 0.0 {
        return None;
    }
    let root = squares.sqrt();
    if !root.is_finite() {
        return None;
    }
    let result = scale * root;
    result.is_finite().then_some(result)
}

fn bounds_geometry(bounds: Rect) -> Option<(Point, f64, f64)> {
    let values = [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y];
    if !values.iter().all(|value| value.is_finite()) {
        return None;
    }
    let width = bounds.max_x - bounds.min_x;
    let height = bounds.max_y - bounds.min_y;
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let hx = width * 0.5;
    let hy = height * 0.5;
    if !hx.is_finite() || !hy.is_finite() || hx <= 0.0 || hy <= 0.0 {
        return None;
    }
    let center = Point::new(bounds.min_x + hx, bounds.min_y + hy);
    if !center.x.is_finite() || !center.y.is_finite() {
        return None;
    }
    Some((center, hx, hy))
}

fn box_proximity(
    dx: f64,
    dy: f64,
    hx: f64,
    hy: f64,
    boundary_tolerance: AxisBoundaryTolerance,
) -> Option<OutlineProximity> {
    let ax = dx.abs();
    let ay = dy.abs();
    if !ax.is_finite() || !ay.is_finite() {
        return None;
    }
    if ax <= hx + boundary_tolerance.x && ay <= hy + boundary_tolerance.y {
        return Some(OutlineProximity {
            distance: 0.0,
            inside: true,
        });
    }
    let outside_x = (ax - hx).max(0.0);
    let outside_y = (ay - hy).max(0.0);
    let distance = scaled_hypot(outside_x, outside_y)?;
    distance.is_finite().then_some(OutlineProximity {
        distance,
        inside: false,
    })
}

fn rounded_box_proximity(
    dx: f64,
    dy: f64,
    hx: f64,
    hy: f64,
    radius: f64,
    boundary_tolerance: AxisBoundaryTolerance,
) -> Option<OutlineProximity> {
    if !radius.is_finite() || radius < 0.0 || radius > hx.min(hy) {
        return None;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    if !ax.is_finite() || !ay.is_finite() {
        return None;
    }
    // 先减半宽再加半径，避免 hx - radius 在巨幅长宽比下吞掉小半径。
    let qx = (ax - hx) + radius;
    let qy = (ay - hy) + radius;
    if !qx.is_finite() || !qy.is_finite() {
        return None;
    }
    let outside_x = qx.max(0.0);
    let outside_y = qy.max(0.0);
    let outside = scaled_hypot(outside_x, outside_y)?;
    let signed = outside + qx.max(qy).min(0.0) - radius;
    if !signed.is_finite() || !outside.is_finite() {
        return None;
    }
    // 保守数值分类策略：第三轮复核撤回了方向加权容差的证明，这里不再按方向加权，
    // 而是按每轴 q 的误差上限（约 2·e，含减法/加法/分支舍入）与分支状态给统一界：
    // - 计算 q <= -q_allow：真 q 必为负，该轴不贡献误差；
    // - |q| < q_allow：真 q 落在不确定邻域，贡献 2·q_allow；
    // - q >= q_allow：真 q 为正，贡献 q_allow。
    // 另加 hypot 自身（缩放版 5.1u）与最终减 radius 的舍入余量。
    // 该界用于避免把接近边界的点误报为确定内外；不宣称比这更强的数学保证。
    let q_allow_x = 2.001 * boundary_tolerance.x;
    let q_allow_y = 2.001 * boundary_tolerance.y;
    if !q_allow_x.is_finite() || !q_allow_y.is_finite() {
        return None;
    }
    let axis_contribution = |q: f64, allow: f64| -> f64 {
        if q <= -allow {
            0.0
        } else if q >= allow {
            allow
        } else {
            2.0 * allow
        }
    };
    let hypot_allow = 8.0 * f64::EPSILON * (outside + radius);
    let signed_tolerance =
        axis_contribution(qx, q_allow_x) + axis_contribution(qy, q_allow_y) + hypot_allow;
    if !signed_tolerance.is_finite() {
        return None;
    }
    if signed <= signed_tolerance {
        Some(OutlineProximity {
            distance: 0.0,
            inside: true,
        })
    } else {
        Some(OutlineProximity {
            distance: signed,
            inside: false,
        })
    }
}

fn ellipse_proximity(
    dx: f64,
    dy: f64,
    hx: f64,
    hy: f64,
    boundary_tolerance: AxisBoundaryTolerance,
) -> Option<OutlineProximity> {
    if !hx.is_finite() || !hy.is_finite() || hx <= 0.0 || hy <= 0.0 {
        return None;
    }
    let nx = dx / hx;
    let ny = dy / hy;
    if !nx.is_finite() || !ny.is_finite() {
        return None;
    }
    let tolerance_x = boundary_tolerance.x / hx;
    let tolerance_y = boundary_tolerance.y / hy;
    if !tolerance_x.is_finite() || !tolerance_y.is_finite() {
        return None;
    }
    let normalized_radius = scaled_hypot(nx, ny)?;
    let radial_tolerance = if normalized_radius > 0.0 {
        (nx.abs() / normalized_radius) * tolerance_x + (ny.abs() / normalized_radius) * tolerance_y
    } else {
        tolerance_x.max(tolerance_y)
    };
    // 径向容差：归一化误差上界约 2.002·w·T，加阈值舍入 0.25·T，取 2.5×；
    // 另加缩放版 hypot 的绝对舍入余量 16ε(1+r)，避免把极远点误判为内。
    // （第三轮报告的 8× 会在大坐标小尺寸下把确定外点吞入边界带，故改用严格推导后的紧常数。）
    let radial_tolerance = 2.5 * radial_tolerance + 16.0 * f64::EPSILON * (1.0 + normalized_radius);
    if !radial_tolerance.is_finite() {
        return None;
    }
    if normalized_radius <= 1.0 + radial_tolerance {
        return Some(OutlineProximity {
            distance: 0.0,
            inside: true,
        });
    }
    // 统一到长半轴为 major、短半轴为 minor 的第一象限坐标，避免 a²/b² 平方溢出。
    let (major, minor, u, v) = if hx >= hy {
        (hx, hy, dx.abs(), dy.abs())
    } else {
        (hy, hx, dy.abs(), dx.abs())
    };
    let x = u / major;
    let y = v / major;
    let b = minor / major;
    if ![x, y, b].iter().all(|value| value.is_finite()) || b < 0.0 {
        return None;
    }
    if v == 0.0 {
        let distance = u - major;
        if !distance.is_finite() || distance < 0.0 {
            return None;
        }
        return Some(OutlineProximity {
            distance,
            inside: false,
        });
    }
    if u == 0.0 {
        let distance = v - minor;
        if !distance.is_finite() || distance < 0.0 {
            return None;
        }
        return Some(OutlineProximity {
            distance,
            inside: false,
        });
    }
    if (u > 0.0 && x == 0.0) || (v > 0.0 && y == 0.0) {
        return None;
    }
    let b2 = b * b;
    if b == 0.0 || b2 == 0.0 {
        // 归一化短轴平方下溢并不代表原始椭圆退化。无法可靠求解时返回 None，
        // 不能用长轴线段等其他形状静默替代有限且可表示的椭圆。
        return None;
    }
    let residual_at = |t: f64| -> Option<f64> {
        let term_major = x / (1.0 + t);
        let term_minor = b * y / (t + b2);
        let value = scaled_hypot(term_major, term_minor)? - 1.0;
        value.is_finite().then_some(value)
    };
    let base = 1.0_f64.max(x).max(b * y);
    if !base.is_finite() {
        return None;
    }
    let mut hi = base;
    let mut bracket = false;
    for _ in 0..16 {
        let candidate = if hi <= f64::MAX / 2.0 {
            hi * 2.0
        } else {
            f64::MAX / 2.0
        };
        let value = residual_at(candidate)?;
        if value <= 0.0 {
            hi = candidate;
            bracket = true;
            break;
        }
        if candidate == hi {
            break;
        }
        hi = candidate;
    }
    if !bracket {
        return None;
    }
    let mut lo = 0.0_f64;
    for _ in 0..ELLIPSE_MAX_ITERATIONS {
        let mid = lo + (hi - lo) * 0.5;
        if mid <= lo || mid >= hi {
            break;
        }
        let value = residual_at(mid)?;
        if value > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
        if hi - lo <= ELLIPSE_INTERVAL_TOLERANCE * hi {
            break;
        }
    }
    let t = lo + (hi - lo) * 0.5;
    let denom_major = 1.0 + t;
    let denom_minor = t + b2;
    if !denom_major.is_finite()
        || !denom_minor.is_finite()
        || denom_major <= 0.0
        || denom_minor <= 0.0
    {
        return None;
    }
    let closest_major = x / denom_major;
    let closest_minor = b2 * y / denom_minor;
    if !closest_major.is_finite() || !closest_minor.is_finite() {
        return None;
    }
    let residual = scaled_hypot(closest_major, closest_minor / b)? - 1.0;
    if !residual.is_finite() || residual.abs() > ELLIPSE_RESIDUAL_TOLERANCE {
        return None;
    }
    let distance = scaled_hypot(x - closest_major, y - closest_minor)? * major;
    if !distance.is_finite() || distance < 0.0 {
        return None;
    }
    Some(OutlineProximity {
        distance,
        inside: false,
    })
}

/// 关于两轴对称的凸多边形，顶点使用半宽、半高归一化坐标。
/// level 在边界为 1，径向交点、吸附与连线避让共用。
pub struct PolygonOutline {
    pub vertices: &'static [Point],
    pub(crate) level: fn(f64, f64) -> f64,
}

/// 图形对应的几何能力。新增同类多边形只需提供轮廓。
#[derive(Clone, Copy)]
pub enum ShapeOutline {
    Rect,
    RoundedRect,
    Terminator,
    Ellipse,
    Polygon(&'static PolygonOutline),
}

impl ShapeKind {
    pub fn outline(self) -> ShapeOutline {
        match self {
            Self::Rect => ShapeOutline::Rect,
            Self::RoundedRect => ShapeOutline::RoundedRect,
            Self::Terminator => ShapeOutline::Terminator,
            Self::Circle | Self::Ellipse => ShapeOutline::Ellipse,
            Self::Diamond => ShapeOutline::Polygon(&DIAMOND),
        }
    }
}

const DIAMOND: PolygonOutline = PolygonOutline {
    vertices: &[
        Point::new(0.0, -1.0),
        Point::new(1.0, 0.0),
        Point::new(0.0, 1.0),
        Point::new(-1.0, 0.0),
    ],
    level: |x, y| x + y,
};

fn polygon_proximity(
    polygon: &PolygonOutline,
    dx: f64,
    dy: f64,
    hx: f64,
    hy: f64,
    boundary_tolerance: AxisBoundaryTolerance,
) -> Option<OutlineProximity> {
    let ax = dx.abs();
    let ay = dy.abs();
    if ![ax, ay, hx, hy].iter().all(|value| value.is_finite()) {
        return None;
    }
    let normalized = (polygon.level)(ax / hx, ay / hy);
    // 2× 归一化容差：覆盖两次除法、加法、分母放大与阈值的舍入（严格下界 1.752）。
    let normalized_tolerance = 2.0 * (boundary_tolerance.x / hx + boundary_tolerance.y / hy);
    if !normalized_tolerance.is_finite() || !normalized.is_finite() {
        return None;
    }
    if normalized <= 1.0 + normalized_tolerance {
        return Some(OutlineProximity {
            distance: 0.0,
            inside: true,
        });
    }
    let p = Point::new(dx, dy);
    let vertices = polygon.vertices;
    let scale = |v: Point| Point::new(v.x * hx, v.y * hy);
    let mut best: Option<f64> = None;
    for index in 0..vertices.len() {
        let a = scale(vertices[index]);
        let b = scale(vertices[(index + 1) % vertices.len()]);
        let distance = distance_to_segment(p, a, b)?;
        best = Some(match best {
            Some(old) => old.min(distance),
            None => distance,
        });
    }
    let distance = best?;
    distance.is_finite().then_some(OutlineProximity {
        distance,
        inside: false,
    })
}

fn distance_to_segment(p: Point, a: Point, b: Point) -> Option<f64> {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let apx = p.x - a.x;
    let apy = p.y - a.y;
    if ![abx, aby, apx, apy].iter().all(|value| value.is_finite()) {
        return None;
    }
    let length = scaled_hypot(abx, aby)?;
    if !length.is_finite() {
        return None;
    }
    if length == 0.0 {
        let distance = scaled_hypot(apx, apy)?;
        return distance.is_finite().then_some(distance);
    }
    let unit_x = abx / length;
    let unit_y = aby / length;
    let projection = apx * unit_x + apy * unit_y;
    if !projection.is_finite() {
        return None;
    }
    let t = (projection / length).clamp(0.0, 1.0);
    let nearest_x = a.x + abx * t;
    let nearest_y = a.y + aby * t;
    if !nearest_x.is_finite() || !nearest_y.is_finite() {
        return None;
    }
    let distance = scaled_hypot(p.x - nearest_x, p.y - nearest_y)?;
    distance.is_finite().then_some(distance)
}

pub fn boundary_point(kind: ShapeKind, bounds: Rect, corner_radius: f64, towards: Point) -> Point {
    let c = bounds.center();
    if ![c.x, c.y, bounds.width(), bounds.height()]
        .iter()
        .all(|v| v.is_finite())
    {
        return Point::ORIGIN;
    }
    let (hx, hy) = (bounds.width() / 2.0, bounds.height() / 2.0);
    if hx <= 0.0 || hy <= 0.0 {
        return c;
    }
    let (mut dx, mut dy) = (towards.x - c.x, towards.y - c.y);
    if !dx.is_finite() || !dy.is_finite() || dx.hypot(dy) < 1e-9 {
        (dx, dy) = (1.0, 0.0);
    }
    let scale = dx.abs().max(dy.abs());
    dx /= scale;
    dy /= scale;
    let (x, y) = (dx.abs(), dy.abs());
    let t = match kind.outline() {
        ShapeOutline::Ellipse => 1.0 / ((x / hx).powi(2) + (y / hy).powi(2)).sqrt(),
        ShapeOutline::Polygon(polygon) => 1.0 / (polygon.level)(x / hx, y / hy),
        _ => {
            let t = (hx / x).min(hy / y);
            let radius = match kind.outline() {
                ShapeOutline::RoundedRect => corner_radius.max(0.0).min(hx).min(hy),
                ShapeOutline::Terminator => hx.min(hy),
                _ => 0.0,
            };
            if radius == 0.0 || x * t <= hx - radius || y * t <= hy - radius {
                t
            } else {
                let (cx, cy) = (hx - radius, hy - radius);
                let dot = x * cx + y * cy;
                let length = x * x + y * y;
                (dot + (dot * dot - length * (cx * cx + cy * cy - radius * radius))
                    .max(0.0)
                    .sqrt())
                    / length
            }
        }
    };
    Point::new(c.x + dx * t, c.y + dy * t)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_shape_intersects_its_actual_outline_in_all_directions() {
        let b = Rect::new(100.0, 200.0, 260.0, 300.0);
        let c = b.center();
        for kind in [
            ShapeKind::Rect,
            ShapeKind::RoundedRect,
            ShapeKind::Diamond,
            ShapeKind::Circle,
            ShapeKind::Ellipse,
            ShapeKind::Terminator,
        ] {
            for (dx, dy) in [
                (1.0, 0.0),
                (-1.0, 0.0),
                (0.0, 1.0),
                (0.0, -1.0),
                (1.0, 1.0),
                (-1.0, -1.0),
                (1.6, 1.0),
                (-1.6, 1.0),
            ] {
                let p = boundary_point(
                    kind,
                    b,
                    12.0,
                    Point::new(c.x + dx * 200.0, c.y + dy * 200.0),
                );
                let (x, y) = ((p.x - c.x).abs(), (p.y - c.y).abs());
                let v = match kind {
                    ShapeKind::Circle | ShapeKind::Ellipse => {
                        (x / 80.0).powi(2) + (y / 50.0).powi(2) - 1.0
                    }
                    ShapeKind::Diamond => x / 80.0 + y / 50.0 - 1.0,
                    ShapeKind::Rect => (x - 80.0).max(y - 50.0),
                    _ => {
                        let r = if kind == ShapeKind::Terminator {
                            50.0
                        } else {
                            12.0
                        };
                        let (qx, qy) = (x - (80.0 - r), y - (50.0 - r));
                        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
                    }
                };
                assert!(v.abs() < 1e-7, "{kind:?}: {p:?} residual {v}");
                assert!(((p.x - c.x) * dy - (p.y - c.y) * dx).abs() < 1e-7);
            }
            assert_eq!(boundary_point(kind, b, 12.0, c), Point::new(260.0, 250.0));
        }
    }

    fn assert_close(actual: f64, expected: f64, tolerance: f64, label: &str) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{label}: actual={actual} expected={expected} tolerance={tolerance}"
        );
    }

    macro_rules! assert_prox {
        ($kind:expr, $bounds:expr, $corner_radius:expr, $point:expr, $expected_inside:expr, $expected_distance:expr, $tolerance:expr, $label:expr $(,)?) => {{
            let label: &str = $label;
            let actual = outline_proximity($kind, $bounds, $corner_radius, $point);
            assert!(actual.is_some(), "{label}: expected Some, got None");
            let Some(actual) = actual else {
                return;
            };
            assert_eq!(actual.inside, $expected_inside, "{label}: inside 状态不符");
            assert!(
                actual.distance.is_finite() && actual.distance >= 0.0,
                "{label}: 距离必须有限且非负，实际 {}",
                actual.distance
            );
            if $expected_inside {
                assert_eq!(actual.distance, 0.0, "{label}: 内部/边界距离应为 0");
            } else {
                assert!(
                    actual.distance > 0.0,
                    "{label}: 外部点距离必须严格大于 0，实际 {}",
                    actual.distance
                );
            }
            assert_close(actual.distance, $expected_distance, $tolerance, label);
        }};
    }

    fn assert_invalid(
        kind: ShapeKind,
        bounds: Rect,
        corner_radius: f64,
        point: Point,
        label: &str,
    ) {
        assert!(
            outline_proximity(kind, bounds, corner_radius, point).is_none(),
            "{label}: 无效输入应返回 None"
        );
    }

    /// 独立参考：在椭圆参数角上用粗采样寻找候选，再用黄金分割局部细化。
    /// 不依赖生产实现的拉格朗日乘子/二分求解。
    fn reference_ellipse_distance(hx: f64, hy: f64, dx: f64, dy: f64) -> f64 {
        const SAMPLES: usize = 8192;
        let step = std::f64::consts::TAU / SAMPLES as f64;
        let mut best = f64::INFINITY;
        let mut best_angle = 0.0_f64;
        for index in 0..SAMPLES {
            let angle = step * index as f64;
            let distance = (hx * angle.cos() - dx).hypot(hy * angle.sin() - dy);
            if distance < best {
                best = distance;
                best_angle = angle;
            }
        }
        let offset = 2.0 * step;
        let mut a = best_angle - offset;
        let mut b = best_angle + offset;
        let ratio = (5.0_f64.sqrt() - 1.0) * 0.5;
        let distance = |angle: f64| (hx * angle.cos() - dx).hypot(hy * angle.sin() - dy);
        let mut c = b - ratio * (b - a);
        let mut d = a + ratio * (b - a);
        let mut fc = distance(c);
        let mut fd = distance(d);
        for _ in 0..100 {
            if fc < fd {
                b = d;
                d = c;
                fd = fc;
                c = b - ratio * (b - a);
                fc = distance(c);
            } else {
                a = c;
                c = d;
                fc = fd;
                d = a + ratio * (b - a);
                fd = distance(d);
            }
        }
        best.min(fc).min(fd)
    }

    fn translated(bounds: Rect, dx: f64, dy: f64) -> Rect {
        Rect::new(
            bounds.min_x + dx,
            bounds.min_y + dy,
            bounds.max_x + dx,
            bounds.max_y + dy,
        )
    }

    #[test]
    fn rect_proximity_covers_interior_boundaries_corners_and_outside() {
        let bounds = Rect::new(100.0, 200.0, 260.0, 300.0);
        let kind = ShapeKind::Rect;
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(180.0, 250.0),
            true,
            0.0,
            0.0,
            "中心",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(130.0, 220.0),
            true,
            0.0,
            0.0,
            "内部点",
        );
        for point in [
            Point::new(100.0, 250.0),
            Point::new(260.0, 250.0),
            Point::new(180.0, 200.0),
            Point::new(180.0, 300.0),
            Point::new(100.0, 200.0),
            Point::new(260.0, 200.0),
            Point::new(100.0, 300.0),
            Point::new(260.0, 300.0),
        ] {
            assert_prox!(kind, bounds, 12.0, point, true, 0.0, 0.0, "边界点");
        }
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(90.0, 250.0),
            false,
            10.0,
            1e-12,
            "左侧",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(270.0, 250.0),
            false,
            10.0,
            1e-12,
            "右侧",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(180.0, 190.0),
            false,
            10.0,
            1e-12,
            "上方",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(180.0, 310.0),
            false,
            10.0,
            1e-12,
            "下方",
        );
        let corner = 10.0_f64.hypot(10.0);
        for point in [
            Point::new(90.0, 190.0),
            Point::new(270.0, 190.0),
            Point::new(90.0, 310.0),
            Point::new(270.0, 310.0),
        ] {
            assert_prox!(
                kind,
                bounds,
                12.0,
                point,
                false,
                corner,
                1e-12,
                "角落对角线",
            );
        }
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(95.0, 220.0),
            false,
            5.0,
            1e-12,
            "角落近边",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(95.0, 195.0),
            false,
            5.0_f64.hypot(5.0),
            1e-12,
            "角落斜向",
        );
        let a = outline_proximity(kind, bounds, 12.0, Point::new(90.0, 190.0));
        let b = outline_proximity(kind, bounds, 12.0, Point::new(90.0, 190.0));
        assert_eq!(a, b, "重复调用结果必须确定");
    }

    #[test]
    fn rounded_rect_proximity_distinguishes_arcs_straight_edges_and_cut_corners() {
        let bounds = Rect::new(0.0, 0.0, 160.0, 100.0);
        let kind = ShapeKind::RoundedRect;
        let radius = 20.0;
        for point in [
            Point::new(80.0, 50.0),
            Point::new(30.0, 50.0),
            Point::new(10.0, 10.0),
        ] {
            assert_prox!(kind, bounds, radius, point, true, 0.0, 0.0, "圆角矩形内部");
        }
        for point in [
            Point::new(80.0, 0.0),
            Point::new(80.0, 100.0),
            Point::new(0.0, 50.0),
            Point::new(160.0, 50.0),
            Point::new(20.0, 0.0),
            Point::new(140.0, 0.0),
            Point::new(20.0, 100.0),
            Point::new(140.0, 100.0),
            Point::new(0.0, 20.0),
            Point::new(0.0, 80.0),
            Point::new(160.0, 20.0),
            Point::new(160.0, 80.0),
        ] {
            assert_prox!(kind, bounds, radius, point, true, 0.0, 0.0, "圆角矩形边界");
        }
        assert_prox!(
            kind,
            bounds,
            radius,
            Point::new(80.0, -7.0),
            false,
            7.0,
            1e-12,
            "上直边外",
        );
        assert_prox!(
            kind,
            bounds,
            radius,
            Point::new(80.0, 107.0),
            false,
            7.0,
            1e-12,
            "下直边外",
        );
        assert_prox!(
            kind,
            bounds,
            radius,
            Point::new(-6.0, 50.0),
            false,
            6.0,
            1e-12,
            "左直边外",
        );
        assert_prox!(
            kind,
            bounds,
            radius,
            Point::new(166.0, 50.0),
            false,
            6.0,
            1e-12,
            "右直边外",
        );
        let outer_45 = Point::new(140.0 + 25.0 / 2.0_f64.sqrt(), 20.0 - 25.0 / 2.0_f64.sqrt());
        assert_prox!(
            kind,
            bounds,
            radius,
            outer_45,
            false,
            5.0,
            1e-10,
            "圆角外侧 45 度",
        );
        let arc_mid = Point::new(140.0 + 20.0 / 2.0_f64.sqrt(), 20.0 - 20.0 / 2.0_f64.sqrt());
        assert_prox!(
            kind,
            bounds,
            radius,
            arc_mid,
            true,
            0.0,
            0.0,
            "圆角圆弧边界 45 度",
        );
        let inner_45 = Point::new(140.0 + 15.0 / 2.0_f64.sqrt(), 20.0 - 15.0 / 2.0_f64.sqrt());
        assert_prox!(
            kind,
            bounds,
            radius,
            inner_45,
            true,
            0.0,
            0.0,
            "圆角内侧 45 度",
        );
        assert_prox!(
            kind,
            bounds,
            radius,
            Point::new(155.0, 5.0),
            false,
            450.0_f64.sqrt() - 20.0,
            1e-10,
            "圆角切掉区域内侧的外部点",
        );
        let mirror = Point::new(5.0, 5.0);
        assert_prox!(
            kind,
            bounds,
            radius,
            mirror,
            false,
            450.0_f64.sqrt() - 20.0,
            1e-10,
            "对称圆角外部点",
        );
        let first = outline_proximity(kind, bounds, radius, outer_45);
        let second = outline_proximity(kind, bounds, radius, outer_45);
        assert_eq!(first, second, "重复调用结果必须确定");
    }

    #[test]
    fn terminator_proximity_matches_two_full_caps_and_straight_segments() {
        let bounds = Rect::new(0.0, 0.0, 160.0, 100.0);
        let kind = ShapeKind::Terminator;
        for point in [
            Point::new(80.0, 50.0),
            Point::new(50.0, 50.0),
            Point::new(110.0, 50.0),
        ] {
            assert_prox!(kind, bounds, 12.0, point, true, 0.0, 0.0, "起止框内部");
        }
        for point in [
            Point::new(0.0, 50.0),
            Point::new(160.0, 50.0),
            Point::new(50.0, 0.0),
            Point::new(110.0, 0.0),
            Point::new(50.0, 100.0),
            Point::new(110.0, 100.0),
            Point::new(80.0, 0.0),
            Point::new(80.0, 100.0),
        ] {
            assert_prox!(kind, bounds, 12.0, point, true, 0.0, 0.0, "起止框边界");
        }
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(-5.0, 50.0),
            false,
            5.0,
            1e-12,
            "左端外",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(165.0, 50.0),
            false,
            5.0,
            1e-12,
            "右端外",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(80.0, -7.0),
            false,
            7.0,
            1e-12,
            "上直段外",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(80.0, 107.0),
            false,
            7.0,
            1e-12,
            "下直段外",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(0.0, 0.0),
            false,
            50.0_f64.hypot(50.0) - 50.0,
            1e-10,
            "起止框左端圆角外",
        );
        let cap_45 = Point::new(50.0 - 54.0 / 2.0_f64.sqrt(), 50.0 - 54.0 / 2.0_f64.sqrt());
        assert_prox!(
            kind,
            bounds,
            12.0,
            cap_45,
            false,
            4.0,
            1e-10,
            "起止框圆弧外侧",
        );
        assert_prox!(
            kind,
            bounds,
            12.0,
            Point::new(50.0 - 30.0 / 2.0_f64.sqrt(), 50.0 - 30.0 / 2.0_f64.sqrt()),
            true,
            0.0,
            0.0,
            "起止框圆弧内侧",
        );
    }

    #[test]
    fn circle_proximity_covers_center_circumference_and_radial_outside() {
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        let kind = ShapeKind::Circle;
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(50.0, 50.0),
            true,
            0.0,
            0.0,
            "圆心",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(60.0, 50.0),
            true,
            0.0,
            0.0,
            "圆内",
        );
        for point in [
            Point::new(100.0, 50.0),
            Point::new(0.0, 50.0),
            Point::new(50.0, 100.0),
            Point::new(50.0, 0.0),
        ] {
            assert_prox!(kind, bounds, 0.0, point, true, 0.0, 0.0, "圆周");
        }
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(110.0, 50.0),
            false,
            10.0,
            1e-10,
            "右径向",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(-10.0, 50.0),
            false,
            10.0,
            1e-10,
            "左径向",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(50.0, 110.0),
            false,
            10.0,
            1e-10,
            "下径向",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(50.0, -10.0),
            false,
            10.0,
            1e-10,
            "上径向",
        );
        let diagonal = 60.0 / 2.0_f64.sqrt();
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(50.0 + diagonal, 50.0 + diagonal),
            false,
            10.0,
            1e-8,
            "斜向径向",
        );
        let non_square = Rect::new(0.0, 0.0, 100.0, 60.0);
        let point = Point::new(130.0, 80.0);
        let circle = outline_proximity(ShapeKind::Circle, non_square, 0.0, point);
        let ellipse = outline_proximity(ShapeKind::Ellipse, non_square, 0.0, point);
        assert_eq!(circle, ellipse, "Circle 应按既有渲染规则复用椭圆轮廓");
    }

    #[test]
    fn diamond_proximity_covers_center_vertices_edges_and_those_outside() {
        let bounds = Rect::new(0.0, 0.0, 200.0, 100.0);
        let kind = ShapeKind::Diamond;
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(100.0, 50.0),
            true,
            0.0,
            0.0,
            "菱形中心",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(100.0, 30.0),
            true,
            0.0,
            0.0,
            "菱形内部",
        );
        for point in [
            Point::new(100.0, 0.0),
            Point::new(200.0, 50.0),
            Point::new(100.0, 100.0),
            Point::new(0.0, 50.0),
            Point::new(150.0, 25.0),
            Point::new(150.0, 75.0),
            Point::new(50.0, 25.0),
            Point::new(50.0, 75.0),
        ] {
            assert_prox!(
                kind,
                bounds,
                0.0,
                point,
                true,
                0.0,
                0.0,
                "菱形边界/顶点/边中点",
            );
        }
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(100.0, -10.0),
            false,
            10.0,
            1e-12,
            "上顶点外",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(100.0, 110.0),
            false,
            10.0,
            1e-12,
            "下顶点外",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(-10.0, 50.0),
            false,
            10.0,
            1e-12,
            "左顶点外",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(210.0, 50.0),
            false,
            10.0,
            1e-12,
            "右顶点外",
        );
        let side_distance = 10.0 / 0.5_f64.hypot(1.0);
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(150.0, 15.0),
            false,
            side_distance,
            1e-10,
            "斜边中点外侧",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(130.0, 5.0),
            false,
            side_distance,
            1e-10,
            "斜边任意位置外侧",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(90.0, -10.0),
            false,
            180.0_f64.sqrt(),
            1e-10,
            "靠近顶点的外侧",
        );
    }

    #[test]
    fn rounded_parameter_rules_are_clamped_or_rejected() {
        let bounds = Rect::new(0.0, 0.0, 160.0, 100.0);
        let sample_points = [
            Point::new(80.0, -5.0),
            Point::new(155.0, 5.0),
            Point::new(170.0, 120.0),
            Point::new(10.0, 10.0),
        ];
        for point in sample_points {
            let zero = outline_proximity(ShapeKind::RoundedRect, bounds, 0.0, point);
            let negative = outline_proximity(ShapeKind::RoundedRect, bounds, -12.0, point);
            let rect = outline_proximity(ShapeKind::Rect, bounds, 0.0, point);
            assert_eq!(negative, zero, "负圆角按零处理");
            assert_eq!(zero, rect, "圆角为零应与矩形一致");
        }
        let max_radius = 50.0;
        for point in sample_points {
            let at_max = outline_proximity(ShapeKind::RoundedRect, bounds, max_radius, point);
            let over = outline_proximity(ShapeKind::RoundedRect, bounds, 500.0, point);
            assert_eq!(over, at_max, "圆角超过上限按短半轴处理");
        }
        for invalid_radius in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for kind in [
                ShapeKind::Rect,
                ShapeKind::RoundedRect,
                ShapeKind::Terminator,
                ShapeKind::Circle,
                ShapeKind::Ellipse,
                ShapeKind::Diamond,
            ] {
                assert_invalid(
                    kind,
                    bounds,
                    invalid_radius,
                    Point::new(80.0, 50.0),
                    "非有限圆角半径",
                );
            }
        }
        let terminator_points = [
            Point::new(0.0, 0.0),
            Point::new(50.0, 70.0),
            Point::new(165.0, 50.0),
        ];
        for point in terminator_points {
            let baseline = outline_proximity(ShapeKind::Terminator, bounds, 12.0, point);
            for radius in [-20.0, 0.0, max_radius, 400.0] {
                assert_eq!(
                    outline_proximity(ShapeKind::Terminator, bounds, radius, point),
                    baseline,
                    "起止框有限圆角参数不应改变全圆端轮廓"
                );
            }
        }
    }

    #[test]
    fn outline_proximity_rejects_degenerate_bounds_and_non_finite_inputs() {
        let invalid_bounds = [
            Rect::new(100.0, 100.0, 100.0, 200.0),
            Rect::new(100.0, 100.0, 200.0, 100.0),
            Rect::new(100.0, 100.0, 100.0, 100.0),
            Rect::new(200.0, 200.0, 100.0, 100.0),
            Rect::new(200.0, 100.0, 100.0, 200.0),
            Rect::new(100.0, 200.0, 200.0, 100.0),
            Rect::new(f64::NAN, 0.0, 100.0, 100.0),
            Rect::new(0.0, 0.0, f64::NAN, 100.0),
            Rect::new(0.0, f64::INFINITY, 100.0, 100.0),
            Rect::new(0.0, 0.0, f64::INFINITY, 100.0),
            Rect::new(0.0, 0.0, 100.0, f64::NEG_INFINITY),
            Rect::new(f64::NEG_INFINITY, 0.0, 100.0, 100.0),
            Rect::new(-f64::MAX, 0.0, f64::MAX, 10.0),
        ];
        for kind in [
            ShapeKind::Rect,
            ShapeKind::RoundedRect,
            ShapeKind::Terminator,
            ShapeKind::Circle,
            ShapeKind::Ellipse,
            ShapeKind::Diamond,
        ] {
            for bounds in invalid_bounds {
                assert_invalid(
                    kind,
                    bounds,
                    8.0,
                    Point::new(150.0, 150.0),
                    "零/负/反向/非有限/溢出 bounds",
                );
            }
            let valid_bounds = Rect::new(0.0, 0.0, 100.0, 80.0);
            for point in [
                Point::new(f64::NAN, 10.0),
                Point::new(10.0, f64::NAN),
                Point::new(f64::INFINITY, 10.0),
                Point::new(10.0, f64::NEG_INFINITY),
            ] {
                assert_invalid(kind, valid_bounds, 8.0, point, "非有限点坐标");
            }
        }
    }

    #[test]
    fn ellipse_proximity_matches_circle_and_independent_reference() {
        let circle_bounds = Rect::new(0.0, 0.0, 200.0, 200.0);
        let points = [
            Point::new(100.0, 100.0),
            Point::new(150.0, 100.0),
            Point::new(230.0, 100.0),
            Point::new(100.0, 250.0),
            Point::new(250.0, 220.0),
            Point::new(20.0, 40.0),
        ];
        for point in points {
            let dx = point.x - 100.0;
            let dy = point.y - 100.0;
            let radial = dx.hypot(dy);
            let expected = (radial - 100.0).abs();
            let expected_inside = radial <= 100.0;
            for kind in [ShapeKind::Circle, ShapeKind::Ellipse] {
                assert_prox!(
                    kind,
                    circle_bounds,
                    0.0,
                    point,
                    expected_inside,
                    if expected_inside { 0.0 } else { expected },
                    1e-8,
                    "圆与等长短轴椭圆一致",
                );
            }
        }
        let aspect_cases = [
            (100.0_f64, 60.0_f64),
            (101.0, 100.0),
            (120.0, 30.0),
            (30.0, 120.0),
            (80.0, 8.0),
            (8.0, 80.0),
        ];
        for (hx, hy) in aspect_cases {
            let bounds = Rect::new(0.0, 0.0, 2.0 * hx, 2.0 * hy);
            let offsets = [
                (hx * 1.25, hy * 0.8),
                (hx * 0.7, hy * 1.4),
                (-hx * 1.3, -hy * 0.6),
                (hx * 2.0, hy * 0.2),
                (-hx * 0.2, hy * 2.5),
                (hx * 3.0, -hy * 2.0),
            ];
            for (dx, dy) in offsets {
                let expected = reference_ellipse_distance(hx, hy, dx, dy);
                let label = "椭圆非轴线最近距离";
                assert_prox!(
                    ShapeKind::Ellipse,
                    bounds,
                    0.0,
                    Point::new(hx + dx, hy + dy),
                    false,
                    expected,
                    1e-6,
                    label,
                );
            }
            let angle = 0.7_f64;
            let boundary_x = hx * angle.cos();
            let boundary_y = hy * angle.sin();
            assert_prox!(
                ShapeKind::Ellipse,
                bounds,
                0.0,
                Point::new(hx + boundary_x, hy + boundary_y),
                true,
                0.0,
                0.0,
                "椭圆非轴线边界点",
            );
            assert_prox!(
                ShapeKind::Ellipse,
                bounds,
                0.0,
                Point::new(hx + boundary_x * 0.997, hy + boundary_y * 0.997),
                true,
                0.0,
                0.0,
                "接近轮廓的内侧点",
            );
            let outside_dx = boundary_x * 1.003;
            let outside_dy = boundary_y * 1.003;
            let expected = reference_ellipse_distance(hx, hy, outside_dx, outside_dy);
            assert_prox!(
                ShapeKind::Ellipse,
                bounds,
                0.0,
                Point::new(hx + outside_dx, hy + outside_dy),
                false,
                expected,
                1e-6,
                "接近轮廓的外侧点",
            );
        }
    }

    #[test]
    fn ellipse_numeric_stability_handles_extreme_ratios_and_scales() {
        let bounds = Rect::new(0.0, 0.0, 200.0, 120.0);
        let kind = ShapeKind::Ellipse;
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(100.0, 60.0),
            true,
            0.0,
            0.0,
            "中心",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(200.0, 60.0),
            true,
            0.0,
            0.0,
            "长轴端点",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(100.0, 120.0),
            true,
            0.0,
            0.0,
            "短轴端点",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(205.0, 60.0),
            false,
            5.0,
            1e-10,
            "长轴外部",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(100.0, 126.0),
            false,
            6.0,
            1e-10,
            "短轴外部",
        );
        assert_prox!(
            kind,
            bounds,
            0.0,
            Point::new(100.0 + 160.0, 60.0 + 140.0),
            false,
            reference_ellipse_distance(100.0, 60.0, 160.0, 140.0),
            1e-6,
            "远距离外部",
        );
        for (width, height) in [(2000.0, 2.0), (2.0, 2000.0), (2_000_000.0, 2.0)] {
            let extreme = Rect::new(0.0, 0.0, width, height);
            let cx = width * 0.5;
            let cy = height * 0.5;
            assert_prox!(
                kind,
                extreme,
                0.0,
                Point::new(cx, cy),
                true,
                0.0,
                0.0,
                "极端比例中心",
            );
            assert_prox!(
                kind,
                extreme,
                0.0,
                Point::new(width + 5.0, cy),
                false,
                5.0,
                1e-8,
                "极端比例长轴外",
            );
            assert_prox!(
                kind,
                extreme,
                0.0,
                Point::new(cx, height + 5.0),
                false,
                5.0,
                1e-8,
                "极端比例短轴外",
            );
            let actual =
                outline_proximity(kind, extreme, 0.0, Point::new(width * 1.2, height * 0.3));
            assert!(actual.is_some(), "极端比例非轴线外部点不应返回 None");
            let Some(actual) = actual else {
                continue;
            };
            assert!(!actual.inside, "极端比例非轴线点应为外部");
            assert!(
                actual.distance.is_finite() && actual.distance >= 0.0,
                "极端比例结果必须有限非负: {}",
                actual.distance
            );
        }
        let large = Rect::new(-1.0e150, -5.0e149, 1.0e150, 5.0e149);
        assert_prox!(
            kind,
            large,
            0.0,
            Point::new(0.0, 0.0),
            true,
            0.0,
            0.0,
            "大尺度中心",
        );
        let large_expected = 1.0e149;
        assert_prox!(
            kind,
            large,
            0.0,
            Point::new(1.1e150, 0.0),
            false,
            large_expected,
            large_expected * 1e-9,
            "大尺度长轴外部",
        );
        let large_off_axis = outline_proximity(kind, large, 0.0, Point::new(1.2e150, 4.0e149));
        assert!(large_off_axis.is_some(), "大尺度非轴线点不应返回 None");
        let Some(large_off_axis) = large_off_axis else {
            return;
        };
        assert!(!large_off_axis.inside);
        assert!(
            large_off_axis.distance.is_finite() && large_off_axis.distance > 0.0,
            "大尺度结果必须有限正数: {}",
            large_off_axis.distance
        );
        for bounds in [
            Rect::new(-f64::MAX, -f64::MAX, f64::MAX, f64::MAX),
            Rect::new(0.0, 0.0, f64::INFINITY, 10.0),
        ] {
            assert_invalid(kind, bounds, 0.0, Point::new(0.0, 0.0), "尺寸溢出/非法");
        }
        assert_invalid(
            kind,
            Rect::new(0.0, 0.0, 100.0, 100.0),
            0.0,
            Point::new(f64::MAX, f64::MAX),
            "极大坐标导致归一化溢出",
        );
    }

    #[test]
    fn outline_proximity_is_translation_scale_symmetric_and_repeatable() {
        let kinds = [
            ShapeKind::Rect,
            ShapeKind::RoundedRect,
            ShapeKind::Terminator,
            ShapeKind::Circle,
            ShapeKind::Ellipse,
            ShapeKind::Diamond,
        ];
        let base_bounds = Rect::new(0.0, 0.0, 200.0, 100.0);
        let base_point = Point::new(230.0, 130.0);
        for kind in kinds {
            let base = outline_proximity(kind, base_bounds, 20.0, base_point);
            assert!(base.is_some(), "{kind:?}: 基准点应有效");
            let Some(base) = base else { continue };
            let shifted_bounds = translated(base_bounds, 12345.5, -6789.25);
            let shifted_point = Point::new(base_point.x + 12345.5, base_point.y - 6789.25);
            let shifted = outline_proximity(kind, shifted_bounds, 20.0, shifted_point);
            assert!(shifted.is_some(), "{kind:?}: 平移后应有效");
            let Some(shifted) = shifted else {
                continue;
            };
            assert_eq!(shifted.inside, base.inside, "{kind:?}: 平移后 inside");
            assert_close(shifted.distance, base.distance, 1e-8, "平移不变性");
            let scale = 2.5;
            let scaled_bounds = Rect::new(
                base_bounds.min_x * scale,
                base_bounds.min_y * scale,
                base_bounds.max_x * scale,
                base_bounds.max_y * scale,
            );
            let scaled_point = Point::new(base_point.x * scale, base_point.y * scale);
            let scaled = outline_proximity(kind, scaled_bounds, 20.0 * scale, scaled_point);
            assert!(scaled.is_some(), "{kind:?}: 缩放后应有效");
            let Some(scaled) = scaled else {
                continue;
            };
            assert_eq!(scaled.inside, base.inside, "{kind:?}: 缩放后 inside");
            assert_close(scaled.distance, base.distance * scale, 1e-7, "尺度一致性");
            let first = outline_proximity(kind, base_bounds, 20.0, base_point);
            let second = outline_proximity(kind, base_bounds, 20.0, base_point);
            assert_eq!(first, second, "{kind:?}: 重复计算必须一致");
            let mirror_points = [
                Point::new(100.0 + 130.0, 50.0 + 80.0),
                Point::new(100.0 - 130.0, 50.0 + 80.0),
                Point::new(100.0 + 130.0, 50.0 - 80.0),
                Point::new(100.0 - 130.0, 50.0 - 80.0),
            ];
            let mut expected_distance: Option<f64> = None;
            for point in mirror_points {
                let proximity = outline_proximity(kind, base_bounds, 20.0, point);
                assert!(proximity.is_some(), "{kind:?}: 对称点应有效");
                let Some(proximity) = proximity else {
                    continue;
                };
                assert!(!proximity.inside, "{kind:?}: 对称外部点");
                assert!(
                    proximity.distance.is_finite() && proximity.distance > 0.0,
                    "{kind:?}: 对称外部距离必须有限正数"
                );
                match expected_distance {
                    Some(expected) => {
                        assert_close(proximity.distance, expected, 1e-8, "对称一致性")
                    }
                    None => expected_distance = Some(proximity.distance),
                }
            }
        }
    }

    #[test]
    fn boundary_point_stays_consistent_with_new_outline_distance() {
        let bounds = Rect::new(100.0, 200.0, 260.0, 300.0);
        let center = bounds.center();
        for kind in [
            ShapeKind::Rect,
            ShapeKind::RoundedRect,
            ShapeKind::Diamond,
            ShapeKind::Circle,
            ShapeKind::Ellipse,
            ShapeKind::Terminator,
        ] {
            for (dx, dy) in [
                (1.0, 0.0),
                (-1.0, 0.0),
                (0.0, 1.0),
                (0.0, -1.0),
                (1.0, 1.0),
                (-1.0, -1.0),
                (1.6, 1.0),
            ] {
                let point = boundary_point(
                    kind,
                    bounds,
                    12.0,
                    Point::new(center.x + dx * 200.0, center.y + dy * 200.0),
                );
                let proximity = outline_proximity(kind, bounds, 12.0, point);
                assert!(proximity.is_some(), "{kind:?}: boundary_point 结果应有效");
                let Some(proximity) = proximity else {
                    continue;
                };
                assert!(
                    proximity.distance <= 1e-7,
                    "{kind:?}: boundary_point 应在轮廓上，实际距离 {}",
                    proximity.distance
                );
            }
        }
    }

    fn all_shape_kinds() -> [ShapeKind; 6] {
        [
            ShapeKind::Rect,
            ShapeKind::RoundedRect,
            ShapeKind::Terminator,
            ShapeKind::Circle,
            ShapeKind::Ellipse,
            ShapeKind::Diamond,
        ]
    }

    #[test]
    fn cross_axis_tolerance_does_not_hide_extreme_aspect_y_outside_point() {
        let bounds = Rect::new(0.0, 0.0, 2.0e16, 2.0);
        let point = Point::new(1.0e16, 7.0);
        for kind in all_shape_kinds() {
            for radius in [0.0, 12.0] {
                assert_prox!(
                    kind,
                    bounds,
                    radius,
                    point,
                    false,
                    5.0,
                    1e-9,
                    "巨大 X 轴容差不得污染 Y 轴外部判定"
                );
                let Some(actual) = outline_proximity(kind, bounds, radius, point) else {
                    continue;
                };
                assert!(!actual.inside, "{kind:?}: 必须识别为外部点");
                assert!(
                    actual.distance.is_finite() && actual.distance > 0.0,
                    "{kind:?}: 外部距离必须有限且严格大于 0"
                );
            }
        }
    }

    #[test]
    fn cross_axis_tolerance_combines_translation_aspect_ratio_and_coordinate_scales() {
        let base = Rect::new(0.0, 0.0, 2.0e16, 2.0);
        let cases = [
            (base, Point::new(1.0e16, 7.0), 1e-9),
            (
                translated(base, 1.0e20, 1.0e9),
                Point::new(1.0e16 + 1.0e20, 7.0 + 1.0e9),
                1e-5,
            ),
            (
                translated(base, 0.0, 1.0e6),
                Point::new(1.0e16, 7.0 + 1.0e6),
                1e-7,
            ),
            (
                Rect::new(0.0, 0.0, 2.0e8, 2.0),
                Point::new(1.0e8, 7.0),
                1e-9,
            ),
            (
                Rect::new(-1.0e16, 0.0, 1.0e16, 2.0),
                Point::new(0.0, 7.0),
                1e-9,
            ),
        ];
        for (bounds, point, tolerance) in cases {
            for kind in all_shape_kinds() {
                let actual = outline_proximity(kind, bounds, 12.0, point);
                assert!(actual.is_some(), "{kind:?}: 组合尺度有效输入不应返回 None");
                let Some(actual) = actual else {
                    continue;
                };
                assert!(!actual.inside, "{kind:?}: 组合尺度输入应为外部");
                assert!(
                    actual.distance.is_finite() && actual.distance > 0.0,
                    "{kind:?}: 组合尺度距离必须有限正数，实际 {}",
                    actual.distance
                );
                assert_close(actual.distance, 5.0, tolerance, "平移/长宽比/坐标尺度组合");
            }
        }
    }

    #[test]
    fn ellipse_b_squared_underflow_does_not_substitute_long_axis_segment() {
        let underflow_bounds = Rect::new(0.0, 0.0, 2.0e200, 2.0);
        let off_axis = Point::new(1.5e200, 3.0);
        assert!(
            outline_proximity(ShapeKind::Ellipse, underflow_bounds, 0.0, off_axis).is_none(),
            "归一化 b² 下溢时不得把椭圆静默近似为长轴线段"
        );
        assert!(
            outline_proximity(ShapeKind::Circle, underflow_bounds, 0.0, off_axis).is_none(),
            "Circle 与 Ellipse 共用轮廓语义时也不得静默近似"
        );
        assert_prox!(
            ShapeKind::Ellipse,
            underflow_bounds,
            0.0,
            Point::new(1.0e200, 7.0),
            false,
            5.0,
            1e-9,
            "b² 下溢比例下短轴方向仍有解析距离 5"
        );
        let tiny = f64::from_bits(1);
        let zero_b_bounds = Rect::new(0.0, 0.0, 1.0e308, tiny * 2.0);
        assert!(
            zero_b_bounds.height() > 0.0,
            "测试 bounds 必须具有正的有限高度"
        );
        let zero_b_point = Point::new(1.5e308, tiny * 7.0);
        assert!(
            outline_proximity(ShapeKind::Ellipse, zero_b_bounds, 0.0, zero_b_point).is_none(),
            "归一化短轴本身下溢时不得伪造有限距离"
        );
        let extreme = Rect::new(0.0, 0.0, 2.0e16, 2.0);
        let extreme_off_axis = Point::new(1.0e16 + 1.0e8, 7.0);
        let result = outline_proximity(ShapeKind::Ellipse, extreme, 0.0, extreme_off_axis);
        assert!(result.is_some(), "可表示的极端比例椭圆非轴线点不应无法求解");
        let Some(result) = result else {
            return;
        };
        assert!(!result.inside, "极端比例非轴线点应为外部");
        assert!(
            result.distance.is_finite() && result.distance > 0.0,
            "极端比例结果必须有限正数，实际 {}",
            result.distance
        );
        assert_close(
            result.distance,
            5.0,
            1e-6,
            "极端长宽比椭圆仍求真实最近距离而非线段近似",
        );
    }

    #[test]
    fn subnormal_dimensions_and_half_size_underflow_are_rejected() {
        let tiny = f64::from_bits(1);
        assert!(tiny > 0.0 && tiny * 0.5 == 0.0, "测试应覆盖半尺寸下溢");
        let underflow_bounds = [
            Rect::new(0.0, 0.0, tiny, 10.0),
            Rect::new(0.0, 0.0, 10.0, tiny),
            Rect::new(0.0, 0.0, tiny, tiny),
        ];
        for kind in all_shape_kinds() {
            for bounds in underflow_bounds {
                assert!(
                    outline_proximity(kind, bounds, 8.0, Point::new(1.0, 1.0)).is_none(),
                    "{kind:?}: 半宽/半高下溢为零必须视为无效几何"
                );
            }
        }
    }

    #[test]
    fn outside_proximity_never_reports_zero_distance_and_invariants_hold() {
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        let axis_cases = [
            (Point::new(50.0, 50.0), true, 0.0),
            (Point::new(0.0, 50.0), true, 0.0),
            (Point::new(100.0, 50.0), true, 0.0),
            (Point::new(50.0, 0.0), true, 0.0),
            (Point::new(50.0, 100.0), true, 0.0),
            (Point::new(-1e-6, 50.0), false, 1e-6),
            (Point::new(100.0 + 1e-6, 50.0), false, 1e-6),
            (Point::new(50.0, -1e-6), false, 1e-6),
            (Point::new(50.0, 100.0 + 1e-6), false, 1e-6),
        ];
        for kind in all_shape_kinds() {
            for radius in [0.0, 12.0] {
                for &(point, expected_inside, expected_distance) in &axis_cases {
                    let result = require_proximity(kind, bounds, radius, point, "轴向内外点");
                    assert_eq!(
                        result.inside, expected_inside,
                        "{kind:?}: 轴向点 inside 状态不符"
                    );
                    assert_close(result.distance, expected_distance, 1e-12, "轴向点距离");
                }
                for point in [Point::new(-5.0, 105.0), Point::new(1.0e6 + 50.0, 7.0)] {
                    let result = require_proximity(kind, bounds, radius, point, "斜角/远距离外点");
                    assert!(!result.inside, "{kind:?}: 斜角/远距离点应判外");
                    assert!(
                        result.distance.is_finite() && result.distance > 0.0,
                        "{kind:?}: 斜角/远距离外点距离必须有限且为正"
                    );
                }
            }
        }
        let extreme_bounds = Rect::new(0.0, 0.0, 2.0e16, 2.0);
        let extreme_cases = [
            (Point::new(1.0e16, 7.0), 5.0),
            (Point::new(1.0e16, -5.0), 5.0),
            (Point::new(1.0e16 + 1.0e8, 7.0), 5.0),
        ];
        for kind in all_shape_kinds() {
            for &(point, expected_distance) in &extreme_cases {
                let result = require_proximity(kind, extreme_bounds, 12.0, point, "极端比例外点");
                assert!(!result.inside, "{kind:?}: 极端比例外部点应判外");
                assert_close(result.distance, expected_distance, 1e-6, "极端比例外点距离");
            }
        }
    }

    fn require_proximity(
        kind: ShapeKind,
        bounds: Rect,
        corner_radius: f64,
        point: Point,
        label: &str,
    ) -> OutlineProximity {
        let result = outline_proximity(kind, bounds, corner_radius, point);
        assert!(result.is_some(), "{label}: 期望有效结果，实际 None");
        match result {
            Some(value) => {
                assert_proximity_invariants(value, label);
                value
            }
            None => OutlineProximity {
                distance: -1.0,
                inside: false,
            },
        }
    }

    fn assert_proximity_invariants(result: OutlineProximity, label: &str) {
        assert!(result.distance.is_finite(), "{label}: 距离必须有限");
        assert!(result.distance >= 0.0, "{label}: 距离必须非负");
        if result.inside {
            assert_eq!(result.distance, 0.0, "{label}: inside 时距离必须为 0");
        } else {
            assert!(result.distance > 0.0, "{label}: outside 时距离必须严格为正");
        }
    }

    #[test]
    fn large_coordinate_small_shape_counterexample_is_outside() {
        let bounds = Rect::new(1.0e20, 0.0, 1.0e20 + 65536.0, 100.0);
        let point = Point::new(1.0e20 + 131072.0, 50.0);
        for kind in all_shape_kinds() {
            let result = require_proximity(kind, bounds, 12.0, point, "1e20 反例");
            assert!(!result.inside, "{kind:?}: 1e20 反例必须是外部点");
            assert_close(result.distance, 65536.0, 1e-6, "1e20 反例距离");
        }
    }

    #[test]
    fn translated_small_shape_split_inside_outside_and_cross_zero() {
        let bounds = Rect::new(1.0e15, 0.0, 1.0e15 + 1024.0, 100.0);
        let inside = Point::new(1.0e15 + 1023.0, 50.0);
        let outside = Point::new(1.0e15 + 1028.0, 50.0);
        for kind in all_shape_kinds() {
            let left = require_proximity(kind, bounds, 12.0, inside, "1e15 内侧点");
            assert!(left.inside, "{kind:?}: 1e15 内侧点应判内");
            let right = require_proximity(kind, bounds, 12.0, outside, "1e15 外侧点");
            assert!(!right.inside, "{kind:?}: 1e15 外侧点应判外");
            assert_close(right.distance, 4.0, 1e-6, "1e15 外侧距离");
        }
        for kind in all_shape_kinds() {
            let negative = Rect::new(-300.0, -200.0, -100.0, -100.0);
            let inside_point = Point::new(-190.0, -150.0);
            let outside_point = Point::new(-90.0, -150.0);
            let left = require_proximity(kind, negative, 12.0, inside_point, "全负坐标内点");
            assert!(left.inside, "{kind:?}: 全负坐标内点应判内");
            let right = require_proximity(kind, negative, 12.0, outside_point, "全负坐标外点");
            assert!(!right.inside, "{kind:?}: 全负坐标外点应判外");
            assert_close(right.distance, 10.0, 1e-6, "全负坐标外侧距离");

            let crossing = Rect::new(-100.0, -50.0, 100.0, 50.0);
            let center = require_proximity(kind, crossing, 12.0, Point::new(0.0, 0.0), "跨零中心");
            assert!(center.inside, "{kind:?}: 跨零 bounds 中心应判内");
            let beyond =
                require_proximity(kind, crossing, 12.0, Point::new(110.0, 0.0), "跨零右侧外点");
            assert!(!beyond.inside, "{kind:?}: 跨零右侧外点应判外");
            assert_close(beyond.distance, 10.0, 1e-6, "跨零右侧距离");
        }
    }

    #[test]
    fn indeterminate_and_subnormal_geometry_is_rejected() {
        let x_precision = Rect::new(1.0e21, 0.0, 1.0e21 + 262144.0, 100.0);
        for kind in all_shape_kinds() {
            assert!(
                outline_proximity(kind, x_precision, 12.0, Point::new(1.0e21 + 131072.0, 50.0))
                    .is_none(),
                "{kind:?}: x 轴 1e21 不可分辨应返回 None"
            );
            let y_precision = Rect::new(0.0, 1.0e21, 100.0, 1.0e21 + 262144.0);
            assert!(
                outline_proximity(kind, y_precision, 12.0, Point::new(50.0, 1.0e21 + 131072.0))
                    .is_none(),
                "{kind:?}: y 轴 1e21 不可分辨应返回 None"
            );
            let subnormal = Rect::new(0.0, 0.0, 3.0 * 2.0_f64.powi(-1074), 10.0);
            assert!(
                outline_proximity(kind, subnormal, 12.0, Point::new(10.0, 5.0)).is_none(),
                "{kind:?}: 次正规半尺寸应返回 None"
            );
            let one_ulp = f64::from_bits(1.0_f64.to_bits() + 1);
            let single = Rect::new(1.0, 0.0, one_ulp, 100.0);
            assert!(
                outline_proximity(kind, single, 12.0, Point::new(1.0, 50.0)).is_none(),
                "{kind:?}: 单个 ULP 宽度的形状不可分辨应返回 None"
            );
        }
    }

    #[test]
    fn few_ulp_scale_extremes_and_tiny_normal_sizes_remain_well_behaved() {
        let ulp = 2.0_f64.powi(-52);
        let few = Rect::new(1.0, 0.0, 1.0 + 3.0 * ulp, 100.0);
        let inside = Point::new(1.0 + 2.0 * ulp, 50.0);
        let outside = Point::new(1.0 + 100.0 * ulp, 50.0);
        for kind in all_shape_kinds() {
            let left = require_proximity(kind, few, 12.0, inside, "几个 ULP 内点");
            assert!(left.inside, "{kind:?}: 几个 ULP 内点应判内");
            let right = require_proximity(kind, few, 12.0, outside, "几个 ULP 外点");
            assert!(!right.inside, "{kind:?}: 几个 ULP 外点应判外");
            assert_close(right.distance, 96.5 * ulp, 1e-18, "几个 ULP 外侧距离");
        }
        let large = Rect::new(1.0e300, 0.0, 1.0e300 + 1.0e293, 10.0);
        let large_point = Point::new(1.0e300 + 2.0e293, 5.0);
        // 几何 oracle：点在中心高度、位于矩形右边界外约 1e293；
        // 存储坐标量级 1e300 的 ulp 相对距离约 1e-9，故用相对 1e-6 的尺度误差界。
        let expected_large_distance = large_point.x - large.max_x;
        assert!(expected_large_distance > 0.0);
        for kind in all_shape_kinds() {
            let result = require_proximity(kind, large, 12.0, large_point, "极大坐标小尺寸");
            assert!(!result.inside, "{kind:?}: 极大坐标小尺寸外点应判外");
            assert_close(
                result.distance,
                expected_large_distance,
                expected_large_distance * 1e-6,
                "极大坐标小尺寸外点距离",
            );
        }
        let tiny = Rect::new(0.0, 0.0, 2.0_f64.powi(-959), 100.0);
        let tiny_center = Point::new(2.0_f64.powi(-960), 50.0);
        for kind in all_shape_kinds() {
            let result = require_proximity(kind, tiny, 12.0, tiny_center, "极小正规尺寸中心");
            assert!(result.inside, "{kind:?}: 极小正规尺寸中心应判内");
        }
    }

    #[test]
    fn normalized_branches_and_boundary_adjacent_points() {
        let bounds = Rect::new(0.0, 0.0, 200.0, 100.0);
        let center = Point::new(100.0, 50.0);
        let right_boundary = Point::new(200.0, 50.0);
        let top_boundary = Point::new(100.0, 100.0);
        let right_outside = Point::new(200.0 + 1.0e-9, 50.0);
        let top_outside = Point::new(100.0, 100.0 + 1.0e-9);
        let far = Point::new(1000.0, 2000.0);
        for kind in all_shape_kinds() {
            let inner = require_proximity(kind, bounds, 20.0, center, "中心");
            assert!(inner.inside, "{kind:?}: 归一化接近 0 的中心应判内");
            let edge = require_proximity(kind, bounds, 20.0, right_boundary, "右边界");
            assert!(edge.inside, "{kind:?}: 右边界点应判内");
            let top = require_proximity(kind, bounds, 20.0, top_boundary, "上边界");
            assert!(top.inside, "{kind:?}: 上边界点应判内");
            let out_x = require_proximity(kind, bounds, 20.0, right_outside, "右边界外相邻量");
            assert!(!out_x.inside, "{kind:?}: 右边界外点应判外");
            assert_close(out_x.distance, 1.0e-9, 5.0e-10, "右边界外距离");
            let out_y = require_proximity(kind, bounds, 20.0, top_outside, "上边界外相邻量");
            assert!(!out_y.inside, "{kind:?}: 上边界外点应判外");
            assert_close(out_y.distance, 1.0e-9, 5.0e-10, "上边界外距离");
            let far_result = require_proximity(kind, bounds, 20.0, far, "归一化远大于 1");
            assert!(!far_result.inside, "{kind:?}: 远点应判外");
            // 几何 oracle：far 相对中心 (100, 50) 的偏移为 (900, 1950)。
            let expected_far = match kind {
                ShapeKind::Rect => 800.0_f64.hypot(1900.0),
                ShapeKind::RoundedRect => 820.0_f64.hypot(1920.0) - 20.0,
                ShapeKind::Terminator => 850.0_f64.hypot(1950.0) - 50.0,
                ShapeKind::Diamond => 900.0_f64.hypot(1900.0),
                ShapeKind::Circle | ShapeKind::Ellipse => {
                    reference_ellipse_distance(100.0, 50.0, 900.0, 1950.0)
                }
            };
            assert_close(far_result.distance, expected_far, 1e-6, "归一化远点距离");
        }
    }

    #[test]
    fn rounded_branch_stability_and_radius_clamp() {
        let bounds = Rect::new(0.0, 0.0, 100.0, 100.0);
        let samples = [
            Point::new(50.0, 50.0),
            Point::new(51.0, 51.0),
            Point::new(110.0, 50.0),
            Point::new(50.0, 110.0),
            Point::new(94.14213562373095, 94.14213562373095),
        ];
        for point in samples {
            let clamped = require_proximity(
                ShapeKind::RoundedRect,
                bounds,
                80.0,
                point,
                "圆角半径超限钳位",
            );
            let at_limit = require_proximity(
                ShapeKind::RoundedRect,
                bounds,
                50.0,
                point,
                "圆角半径等于上限",
            );
            assert_eq!(clamped, at_limit, "半径超限应钳位到 min(hx, hy)");
            let negative = require_proximity(
                ShapeKind::RoundedRect,
                bounds,
                -5.0,
                point,
                "圆角负半径钳位",
            );
            let zero = require_proximity(ShapeKind::RoundedRect, bounds, 0.0, point, "圆角零半径");
            assert_eq!(negative, zero, "负半径应按 0 处理");
            let terminator =
                require_proximity(ShapeKind::Terminator, bounds, 0.0, point, "Terminator");
            let rounded = require_proximity(
                ShapeKind::RoundedRect,
                bounds,
                50.0,
                point,
                "Terminator 等价圆角",
            );
            assert_eq!(
                terminator, rounded,
                "Terminator 应与半径取 min(hx, hy) 的圆角矩形一致"
            );
        }
        for point in [
            Point::new(50.0, 50.0),
            Point::new(51.0, 51.0),
            Point::new(60.0, 40.0),
        ] {
            for radius in [0.0, 20.0] {
                let result = require_proximity(
                    ShapeKind::RoundedRect,
                    bounds,
                    radius,
                    point,
                    "outside == 0 分支",
                );
                assert!(result.inside, "内部点 outside==0 分支必须判内");
                assert_eq!(result.distance, 0.0);
            }
            let terminator = require_proximity(
                ShapeKind::Terminator,
                bounds,
                0.0,
                point,
                "Terminator 内部点",
            );
            assert!(terminator.inside, "Terminator 内部点必须判内");
        }
        let arc = require_proximity(
            ShapeKind::RoundedRect,
            bounds,
            20.0,
            Point::new(80.0 + 20.0 / 2.0_f64.sqrt(), 80.0 + 20.0 / 2.0_f64.sqrt()),
            "圆角弧与直边交界",
        );
        assert!(arc.inside, "圆角弧上的点应判内");
    }
}
