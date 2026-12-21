//! 只避让连线自己的绑定图形；路径为展示派生值，不写入文件或历史。
use crate::{ArrowEndpoint, ElementStore, ShapeKind, boundary_point};
use lineto_geom::{Point, Rect};

#[derive(Clone, Copy)]
struct Obstacle {
    kind: ShapeKind,
    bounds: Rect,
    radius: f64,
}

impl Obstacle {
    /// 凸轮廓的有符号隐式函数：负值是内部，零是轮廓。
    fn signed(self, p: Point) -> f64 {
        let c = self.bounds.center();
        let (x, y) = ((p.x - c.x).abs(), (p.y - c.y).abs());
        let (hx, hy) = (self.bounds.width() * 0.5, self.bounds.height() * 0.5);
        match self.kind {
            ShapeKind::Circle | ShapeKind::Ellipse => (x / hx).hypot(y / hy) - 1.0,
            ShapeKind::Diamond => x / hx + y / hy - 1.0,
            ShapeKind::Rect => (x / hx).max(y / hy) - 1.0,
            ShapeKind::RoundedRect | ShapeKind::Terminator => {
                let r = if self.kind == ShapeKind::Terminator {
                    hx.min(hy)
                } else {
                    self.radius.clamp(0.0, hx.min(hy))
                };
                let (qx, qy) = (x - (hx - r), y - (hy - r));
                (qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r) / hx.min(hy)
            }
        }
    }

    fn crosses(self, a: Point, b: Point) -> bool {
        if !self.bounds.intersects(Rect::from_points(a, b)) {
            return false;
        }
        // 凸函数沿线段只有一个最小值区间；求内部最深点，不靠固定间隔采样。
        let at = |t: f64| {
            self.signed(Point::new(
                a.x * (1.0 - t) + b.x * t,
                a.y * (1.0 - t) + b.y * t,
            ))
        };
        if self.signed(a) < -1e-9 || self.signed(b) < -1e-9 {
            return true;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..52 {
            let l = (lo * 2.0 + hi) / 3.0;
            let r = (lo + hi * 2.0) / 3.0;
            let (fl, fr) = (at(l), at(r));
            if fl < -1e-9 || fr < -1e-9 {
                return true;
            }
            if fl <= fr {
                hi = r;
            } else {
                lo = l;
            }
        }
        at((lo + hi) * 0.5) < -1e-9
    }
}

impl ElementStore {
    /// 计算可见线路。重叠图形完全盖住端点时没有合法路径，保留文档绑定但不画穿线。
    pub fn arrow_route(&self, start: ArrowEndpoint, end: ArrowEndpoint) -> Option<Vec<Point>> {
        if !self.valid_arrow_structure(start, end) {
            return None;
        }
        let (a, b) = self.arrow_points(start, end)?;
        if !crate::arrow::visible_length(a, b) {
            return None;
        }
        let obstacle = |endpoint: ArrowEndpoint| {
            let (kind, bounds, radius) = self.anchor_shape(endpoint.binding()?)?;
            Some(Obstacle {
                kind,
                bounds,
                radius,
            })
        };
        let (source, target) = (obstacle(start), obstacle(end));
        let obstacles = [source, target];
        let clear = |p, q| obstacles.iter().flatten().all(|shape| !shape.crosses(p, q));
        if clear(a, b) {
            return Some(vec![a, b]);
        }
        let facing = |shape: Obstacle, towards| {
            boundary_point(shape.kind, shape.bounds, shape.radius, towards)
        };
        let (mut p, mut q) = (a, b);
        // 只有需要避让时才重算自动端点，优先让它朝向对方实际落点。
        if let (ArrowEndpoint::Bound(_), Some(shape)) = (start, source) {
            p = facing(shape, b);
        }
        if let (ArrowEndpoint::Bound(_), Some(shape)) = (end, target) {
            q = facing(shape, a);
        }
        if p != q && clear(p, q) {
            return Some(vec![p, q]);
        }
        for (p, q) in [(p, q), (a, b)] {
            if p == q
                || obstacles
                    .iter()
                    .flatten()
                    .any(|s| s.signed(p) < -1e-9 || s.signed(q) < -1e-9)
            {
                continue;
            }
            let mut nodes = vec![p, q];
            for shape in obstacles.iter().flatten() {
                let r = shape.bounds;
                // 四个留边角点用于绕行；窄间距下再提供靠近边界的候选。
                for margin in [8.0, 0.25] {
                    for x in [r.min_x - margin, r.max_x + margin] {
                        for y in [r.min_y - margin, r.max_y + margin] {
                            if x.is_finite() && y.is_finite() {
                                nodes.push(Point::new(x, y));
                            }
                        }
                    }
                }
            }
            if let Some(route) = shortest_route(&nodes, clear) {
                return Some(route);
            }
        }
        None
    }
}

fn shortest_route(points: &[Point], clear: impl Fn(Point, Point) -> bool) -> Option<Vec<Point>> {
    let mut cost = vec![f64::INFINITY; points.len()];
    let mut prev = vec![None; points.len()];
    let mut seen = vec![false; points.len()];
    cost[0] = 0.0;
    loop {
        let i = (0..points.len())
            .filter(|&i| !seen[i] && cost[i].is_finite())
            .min_by(|&a, &b| cost[a].total_cmp(&cost[b]))?;
        if i == 1 {
            break;
        }
        seen[i] = true;
        for j in 0..points.len() {
            if seen[j] || points[i] == points[j] {
                continue;
            }
            let d = cost[i] + (points[i].x - points[j].x).hypot(points[i].y - points[j].y);
            if d < cost[j] && clear(points[i], points[j]) {
                cost[j] = d;
                prev[j] = Some(i);
            }
        }
    }
    let mut i = 1;
    let mut path = vec![points[i]];
    while i != 0 {
        i = prev[i]?;
        path.push(points[i]);
    }
    path.reverse();
    Some(path)
}
