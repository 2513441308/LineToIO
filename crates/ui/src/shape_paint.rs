//! 工具栏、创建预览和正式图形共用轮廓，避免字体字符替代真实形状。
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use lineto_doc::{ArrowHead, ShapeKind};
use lineto_geom::Rect as GeometryRect;
use lineto_render::{ShapeGeometry, shape_geometry};

pub(crate) fn paint(
    painter: &Painter,
    kind: ShapeKind,
    rect: Rect,
    radius: f32,
    fill: Color32,
    stroke: Stroke,
) {
    let bounds = GeometryRect::new(
        rect.min.x.into(),
        rect.min.y.into(),
        rect.max.x.into(),
        rect.max.y.into(),
    );
    paint_geometry(
        painter,
        &shape_geometry(kind, bounds, radius.into()),
        |p| Pos2::new(p.x as f32, p.y as f32),
        1.0,
        fill,
        stroke,
    );
}

pub(crate) fn paint_geometry(
    painter: &Painter,
    geometry: &ShapeGeometry,
    map: impl Fn(lineto_geom::Point) -> Pos2,
    scale: f32,
    fill: Color32,
    stroke: Stroke,
) {
    use lineto_geom::Point;
    match geometry {
        ShapeGeometry::Ellipse { center, rx, ry } => {
            let center = map(*center);
            let radius = Vec2::new(*rx as f32 * scale, *ry as f32 * scale);
            painter.add(Shape::ellipse_filled(center, radius, fill));
            painter.add(Shape::ellipse_stroke(center, radius, stroke));
        }
        ShapeGeometry::Polygon(points) => {
            let outline: Vec<_> = points.iter().copied().map(map).collect();
            let mut turns = points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .zip(points.iter().cycle().skip(2))
                .map(|((a, b), c)| (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x))
                .filter(|&turn| turn != 0.0);
            let first = turns.next().unwrap_or_default().signum();
            if turns.all(|turn| turn.signum() == first) {
                painter.add(Shape::convex_polygon(outline, fill, stroke));
            } else {
                crate::brush::paint_fill(
                    painter,
                    outline.iter().copied(),
                    lineto_doc::BrushFill::Solid,
                    fill,
                );
                painter.add(Shape::closed_line(outline, stroke));
            }
        }
        ShapeGeometry::Rectangle { bounds, radius } => {
            let rect = Rect::from_min_max(
                map(Point::new(bounds.min_x, bounds.min_y)),
                map(Point::new(bounds.max_x, bounds.max_y)),
            );
            let radius = *radius as f32 * scale;
            painter.rect_filled(rect, radius, fill);
            painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
        }
    }
}

/// 工具栏、菜单与命令查找共用的形状图标光学校正尺寸。
pub(crate) fn icon_size(kind: ShapeKind) -> Vec2 {
    crate::toolbar::shape_tool(kind).icon_size.into()
}

/// 用正式形状轮廓绘制图标，确保工具栏、菜单和命令查找不会各自画出不同外观。
pub(crate) fn paint_icon(painter: &Painter, kind: ShapeKind, center: Pos2, color: Color32) {
    let rect = Rect::from_center_size(center, icon_size(kind));
    paint(
        painter,
        kind,
        rect,
        // 小图标采用可辨识的光学半径，不把 8 文档单位缩成约 1 像素。
        if kind == ShapeKind::RoundedRect {
            4.0
        } else {
            8.0
        },
        Color32::TRANSPARENT,
        Stroke::new(1.5, color),
    );
}

/// 箭头组图标与右键菜单共用；三态头型在同一 24 点视域内保持可辨识。
pub(crate) fn paint_arrow_icon(painter: &Painter, head: ArrowHead, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5, color);
    let left = center - Vec2::new(10.5, 0.0);
    let right = center + Vec2::new(10.5, 0.0);
    painter.line_segment([left, right], stroke);
    if matches!(head, ArrowHead::End | ArrowHead::Both) {
        painter.add(Shape::line(
            vec![
                center + Vec2::new(4.0, -6.5),
                right,
                center + Vec2::new(4.0, 6.5),
            ],
            stroke,
        ));
    }
    if head == ArrowHead::Both {
        painter.add(Shape::line(
            vec![
                center + Vec2::new(-4.0, -6.5),
                left,
                center + Vec2::new(-4.0, 6.5),
            ],
            stroke,
        ));
    }
}
