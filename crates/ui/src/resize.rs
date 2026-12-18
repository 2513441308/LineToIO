//! 固定屏幕尺寸的八点手柄与只读文档上的尺寸草稿。
use egui::{CursorIcon, Pos2};
use lineto_doc::ElementId;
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
    pub original: Rect,
    pub bounds: Rect,
    pub handle: (i8, i8),
    pub start: (f64, f64),
}
impl ResizeDraft {
    pub fn update(&mut self, x: f64, y: f64) {
        self.bounds = self
            .original
            .resized(self.handle, x - self.start.0, y - self.start.1, 32.0);
    }
}
