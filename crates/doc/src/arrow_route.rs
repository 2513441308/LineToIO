//! 只避让连线自己的绑定图形；路径为展示派生值，不写入文件或历史。
use crate::{ArrowEndpoint, ElementId, ElementStore, ShapeKind, ShapeOutline};
use lineto_geom::{Point, Rect, Segment, SegmentIntersection, polygon_contains, polygon_edges};

/// 绕行候选按文档单位留出余量，狭窄时再试较小的值。
const DETOUR_CLEARANCES: [f64; 2] = [8.0, 0.25];

#[derive(Clone, Copy)]
struct Obstacle<'a> {
    id: ElementId,
    outline: Option<&'a [Point]>,
    kind: ShapeKind,
    bounds: Rect,
    radius: f64,
}

impl Obstacle<'_> {
    fn local(self, point: Point) -> Point {
        Point::new(
            (point.x - self.bounds.min_x) / self.bounds.width(),
            (point.y - self.bounds.min_y) / self.bounds.height(),
        )
    }

    fn crosses_polygon(self, a: Point, b: Point, points: &[Point]) -> bool {
        if self.signed(a) < 0.0 || self.signed(b) < 0.0 {
            return true;
        }
        let line = Segment::new(self.local(a), self.local(b));
        let mut cuts = vec![line.start, line.end];
        for edge in polygon_edges(points) {
            match line.relation(edge) {
                Some(SegmentIntersection::Point(p)) => cuts.push(p),
                Some(SegmentIntersection::Overlap(s)) => cuts.extend([s.start, s.end]),
                _ => {}
            }
        }
        cuts.sort_by(|a, b| a.distance(line.start).total_cmp(&b.distance(line.start)));
        cuts.windows(2).any(|pair| {
            let a = pair[0];
            let b = pair[1];
            let midpoint = Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
            polygon_contains(points, midpoint)
                && polygon_edges(points).all(|edge| edge.distance_to_point(midpoint) > 1e-9)
        })
    }

    /// 凸轮廓的有符号隐式函数：负值是内部，零是轮廓。
    fn signed(self, p: Point) -> f64 {
        if let Some(points) = self.outline {
            let point = self.local(p);
            if polygon_edges(points).any(|edge| edge.distance_to_point(point) <= 1e-9) {
                return 0.0;
            }
            return if polygon_contains(points, point) {
                -1.0
            } else {
                1.0
            };
        }
        let c = self.bounds.center();
        let (x, y) = ((p.x - c.x).abs(), (p.y - c.y).abs());
        let (hx, hy) = (self.bounds.width() * 0.5, self.bounds.height() * 0.5);
        match self.kind.outline() {
            ShapeOutline::Ellipse => (x / hx).hypot(y / hy) - 1.0,
            ShapeOutline::Polygon(polygon) => (polygon.level)(x / hx, y / hy) - 1.0,
            ShapeOutline::Rect => (x / hx).max(y / hy) - 1.0,
            ShapeOutline::RoundedRect | ShapeOutline::Terminator => {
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
        if let Some(points) = self.outline {
            return self.crosses_polygon(a, b, points);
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

    /// 对边存在共同轴线时，从矩形的对应边垂直或水平连到另一图形的正面。
    fn aligned_with_rect(self, other: Self) -> Option<(Point, Point)> {
        if self.kind != ShapeKind::Rect {
            return None;
        }
        let r = self.bounds;
        let b = other.bounds;
        let c = b.center();
        if (r.min_x..=r.max_x).contains(&c.x) {
            if r.max_y < b.min_y {
                return Some((Point::new(c.x, r.max_y), Point::new(c.x, b.min_y)));
            }
            if b.max_y < r.min_y {
                return Some((Point::new(c.x, r.min_y), Point::new(c.x, b.max_y)));
            }
        }
        if (r.min_y..=r.max_y).contains(&c.y) {
            if r.max_x < b.min_x {
                return Some((Point::new(r.max_x, c.y), Point::new(b.min_x, c.y)));
            }
            if b.max_x < r.min_x {
                return Some((Point::new(r.min_x, c.y), Point::new(b.max_x, c.y)));
            }
        }
        None
    }
}

impl ElementStore {
    /// 计算可见线路。重叠图形完全盖住端点时没有合法路径，保留文档绑定但不画穿线。
    pub fn arrow_route(&self, start: ArrowEndpoint, end: ArrowEndpoint) -> Option<Vec<Point>> {
        self.arrow_route_impl(start, end, None)
    }

    /// 按箭头 ElementId 计算可见线路；共享起点身份只由该箭头登记决定。
    pub fn arrow_route_for(
        &self,
        arrow_id: crate::ElementId,
        start: ArrowEndpoint,
        end: ArrowEndpoint,
    ) -> Option<Vec<Point>> {
        self.arrow_route_impl(start, end, Some(arrow_id))
    }

    fn arrow_route_impl(
        &self,
        start: ArrowEndpoint,
        end: ArrowEndpoint,
        arrow_id: Option<crate::ElementId>,
    ) -> Option<Vec<Point>> {
        if !self.valid_arrow_structure(start, end) {
            return None;
        }
        let (a, b) = self.arrow_points_impl(start, end, arrow_id)?;
        if !crate::arrow::visible_length(a, b) {
            return None;
        }
        let obstacle = |endpoint: ArrowEndpoint| {
            let id = endpoint.binding()?;
            let (kind, bounds, radius) = self.anchor_shape(id)?;
            Some(Obstacle {
                id,
                outline: self.outline_vertices(id),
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
        let facing = |shape: Obstacle<'_>, towards| {
            self.shape_boundary_point(shape.id, towards)
                .unwrap_or(towards)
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
        // 混合绑定先尽量保留固定点。若直连被自身图形挡住，允许本次显示
        // 改从相向轮廓出入。保存的固定方向不变，移回后仍能恢复原落点。
        // 共享起点已经按整个组动态算在同一落点，不能被相向轮廓改成分裂的起点。
        let preserve_shared_fixed = self.route_start_is_shared(start, end, arrow_id);
        if !preserve_shared_fixed
            && let (ArrowEndpoint::Bound(from), ArrowEndpoint::Fixed { target: to, .. })
            | (ArrowEndpoint::Fixed { target: from, .. }, ArrowEndpoint::Bound(to)) =
                (start, end)
        {
            if let (Some(source), Some(target)) = (source, target)
                && let Some((p, q)) = source
                    .aligned_with_rect(target)
                    .or_else(|| target.aligned_with_rect(source).map(|(q, p)| (p, q)))
                && crate::arrow::visible_length(p, q)
                && clear(p, q)
            {
                return Some(vec![p, q]);
            }
            if let Some((p, q)) =
                self.arrow_points(ArrowEndpoint::Bound(from), ArrowEndpoint::Bound(to))
                && crate::arrow::visible_length(p, q)
                && clear(p, q)
            {
                return Some(vec![p, q]);
            }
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
                for margin in DETOUR_CLEARANCES {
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
