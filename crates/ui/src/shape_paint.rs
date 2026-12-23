//! 工具栏、创建预览和正式图形共用轮廓，避免字体字符替代真实形状。
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use lineto_doc::{ArrowHead, ShapeKind, ShapeOutline};

pub(crate) fn paint(
    painter: &Painter,
    kind: ShapeKind,
    rect: Rect,
    radius: f32,
    fill: Color32,
    stroke: Stroke,
) {
    match kind.outline() {
        ShapeOutline::Ellipse => {
            painter.add(Shape::ellipse_filled(
                rect.center(),
                rect.size() / 2.0,
                fill,
            ));
            painter.add(Shape::ellipse_stroke(
                rect.center(),
                rect.size() / 2.0,
                stroke,
            ));
        }
        ShapeOutline::Polygon(polygon) => paint_polygon(painter, polygon, rect, fill, stroke),
        ShapeOutline::Rect | ShapeOutline::RoundedRect | ShapeOutline::Terminator => {
            let radius = match kind.outline() {
                ShapeOutline::Rect => 0.0,
                ShapeOutline::Terminator => rect.width().min(rect.height()) / 2.0,
                _ => radius.min(rect.width() / 2.0).min(rect.height() / 2.0),
            };
            painter.rect_filled(rect, radius, fill);
            painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
        }
    }
}

fn paint_polygon(
    painter: &Painter,
    polygon: &lineto_doc::PolygonOutline,
    rect: Rect,
    fill: Color32,
    stroke: Stroke,
) {
    let vertices = polygon
        .vertices
        .iter()
        .map(|p| {
            let coord = |v: f64, lo: f32, hi: f32| egui::lerp(lo..=hi, (v as f32 + 1.0) * 0.5);
            Pos2::new(
                coord(p.x, rect.left(), rect.right()),
                coord(p.y, rect.top(), rect.bottom()),
            )
        })
        .collect();
    painter.add(Shape::convex_polygon(vertices, fill, stroke));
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
