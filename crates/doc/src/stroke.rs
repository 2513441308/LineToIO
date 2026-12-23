//! 笔迹的中心线采样与闭合判断，供绘制、导出和命中查询共用。

use crate::{BrushFill, BrushKind, BrushStyle, Style};
use lineto_geom::Point;

// 使用文档坐标估算运笔速度，缩放、移动或重新打开不会改变粗细变化。
fn weight(step: f64) -> f32 {
    0.72 + 0.63 / (1.0 + step as f32 / 6.0)
}

fn blend(a: Point, b: Point, t: f64) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// 按笔刷参数输出中心线采样点与压力；`emit` 可能收到重复端点，由绘制方自行处理。
// 短距离抖动取邻点均值，长线转角只在局部圆滑，首尾始终跟随指针。
pub fn stroke_samples(points: &[Point], brush: BrushStyle, mut emit: impl FnMut(Point, f32)) {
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

/// 笔迹是否闭合成可填充的面。
pub fn stroke_closed(points: &[Point], style: &Style) -> bool {
    points.len() >= 4
        && style.brush.fill != BrushFill::None
        && style.brush.kind != BrushKind::Laser
        && points[0].distance(points[points.len() - 1]) <= 6.0
}
