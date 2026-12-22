//! 工具栏、创建预览和正式图形共用轮廓，避免字体字符替代真实形状。
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};
use lineto_doc::{ArrowHead, ShapeKind};

pub(crate) fn paint(
    painter: &Painter,
    kind: ShapeKind,
    rect: Rect,
    radius: f32,
    fill: Color32,
    stroke: Stroke,
) {
    match kind {
        ShapeKind::Circle | ShapeKind::Ellipse => {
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
        ShapeKind::Diamond => {
            painter.add(Shape::convex_polygon(
                vec![
                    rect.center_top(),
                    rect.right_center(),
                    rect.center_bottom(),
                    rect.left_center(),
                ],
                fill,
                stroke,
            ));
        }
        ShapeKind::Rect | ShapeKind::RoundedRect | ShapeKind::Terminator => {
            let radius = match kind {
                ShapeKind::Rect => 0.0,
                ShapeKind::Terminator => rect.width().min(rect.height()) / 2.0,
                _ => radius.min(rect.width() / 2.0).min(rect.height() / 2.0),
            };
            painter.rect_filled(rect, radius, fill);
            painter.rect_stroke(rect, radius, stroke, StrokeKind::Inside);
        }
    }
}

/// 工具栏、菜单与命令查找共用的形状图标光学校正尺寸。
pub(crate) fn icon_size(kind: ShapeKind) -> Vec2 {
    match kind {
        // 折线轮廓比矩形边短；圆角与胶囊加宽补偿被切掉的角。
        ShapeKind::Rect => Vec2::new(21.0, 19.0),
        ShapeKind::RoundedRect => Vec2::new(22.0, 20.0),
        ShapeKind::Terminator => Vec2::new(25.0, 18.0),
        ShapeKind::Diamond => Vec2::new(23.0, 22.0),
        ShapeKind::Circle => Vec2::new(20.0, 20.0),
        ShapeKind::Ellipse => Vec2::new(21.0, 19.0),
    }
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
