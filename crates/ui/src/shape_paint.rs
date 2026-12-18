//! 工具栏、创建预览和正式图形共用轮廓，避免字体字符替代真实形状。
use egui::{Color32, Painter, Rect, Shape, Stroke, StrokeKind};
use lineto_doc::ShapeKind;

pub(crate) fn paint(
    painter: &Painter,
    kind: ShapeKind,
    rect: Rect,
    radius: f32,
    fill: Color32,
    stroke: Stroke,
) {
    match kind {
        ShapeKind::Ellipse => {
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
