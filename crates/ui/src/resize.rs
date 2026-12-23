//! 固定屏幕尺寸的八点手柄与只读文档上的尺寸草稿。
use egui::{CursorIcon, Pos2};
use lineto_doc::{ElementId, ShapeKind};
use lineto_geom::Rect;

pub(super) const HANDLES: [(i8, i8); 8] = [
    (-1, -1),
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
];
pub(super) const HANDLE_SIZE: f32 = 8.0;

pub(super) fn handle_position(r: egui::Rect, h: (i8, i8)) -> Pos2 {
    egui::pos2(
        match h.0 {
            -1 => r.min.x,
            1 => r.max.x,
            _ => r.center().x,
        },
        match h.1 {
            -1 => r.min.y,
            1 => r.max.y,
            _ => r.center().y,
        },
    )
}
pub(super) fn hit(r: egui::Rect, p: Pos2) -> Option<(i8, i8)> {
    HANDLES.into_iter().find(|&h| {
        egui::Rect::from_center_size(handle_position(r, h), egui::Vec2::splat(12.0)).contains(p)
    })
}
pub(super) fn cursor(h: (i8, i8)) -> CursorIcon {
    match h {
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (-1, -1) | (1, 1) => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}
#[derive(Debug)]
pub(super) struct ResizeDraft {
    pub id: ElementId,
    pub preserve_ratio: bool,
    pub original: Rect,
    pub bounds: Rect,
    pub handle: (i8, i8),
    pub start: (f64, f64),
}
impl ResizeDraft {
    pub fn update(&mut self, x: f64, y: f64) {
        let (dx, dy) = (x - self.start.0, y - self.start.1);
        let original = self.original;
        if !self.preserve_ratio {
            self.bounds = original.resized(self.handle, dx, dy, ShapeKind::MIN_INTERACTIVE_SIZE);
            return;
        }
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let (h, v) = self.handle;
        let horizontal = dx * f64::from(h);
        let vertical = dy * f64::from(v);
        if horizontal == 0.0 && vertical == 0.0 {
            self.bounds = original;
            return;
        }
        // 角点以位移较大的轴为准，固定对角；边点固定对边中点。
        let width = original.width();
        let height = original.height();
        let scale = if v == 0 || (h != 0 && horizontal.abs() >= vertical.abs()) {
            1.0 + horizontal / width
        } else {
            1.0 + vertical / height
        }
        .max(
            (ShapeKind::MIN_INTERACTIVE_SIZE / width)
                .max(ShapeKind::MIN_INTERACTIVE_SIZE / height)
                .min(1.0),
        );
        let axis = |min, max, side, handle| match handle {
            -1 => (max - side, max),
            1 => (min, min + side),
            _ => {
                let center = min * 0.5 + max * 0.5;
                (center - side * 0.5, center + side * 0.5)
            }
        };
        let (left, right) = axis(original.min_x, original.max_x, width * scale, h);
        let (top, bottom) = axis(original.min_y, original.max_y, height * scale, v);
        if [left, right, top, bottom].into_iter().all(f64::is_finite) {
            self.bounds = Rect::new(left, top, right, bottom);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportional_resize_keeps_short_side_at_minimum() {
        let mut draft = ResizeDraft {
            id: ElementId(1),
            preserve_ratio: true,
            original: Rect::new(0.0, 0.0, 300.0, 100.0),
            bounds: Rect::new(0.0, 0.0, 300.0, 100.0),
            handle: (1, 0),
            start: (300.0, 50.0),
        };
        draft.update(-700.0, 50.0);
        assert!((draft.bounds.height() - ShapeKind::MIN_INTERACTIVE_SIZE).abs() < 1e-9);
        assert!(draft.bounds.width() >= ShapeKind::MIN_INTERACTIVE_SIZE);
        let ratio = draft.bounds.width() / draft.bounds.height();
        assert!((ratio - 3.0).abs() < 1e-9);
    }
}
