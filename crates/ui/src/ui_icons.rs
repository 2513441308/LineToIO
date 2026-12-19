//! 小尺寸操作图标统一为 16 点视域、1.5 点描边，不依赖系统字符字形。
use egui::{Color32, Pos2, Stroke, Vec2};
#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Search,
    View,
    Help,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    Reset,
    Font,
    Close,
    Select,
    Text,
    Rect,
    RoundedRect,
    Terminator,
    Ellipse,
    Diamond,
    Arrow,
    Delete,
    File,
    Open,
    Save,
}
impl Icon {
    pub fn paint(self, p: &egui::Painter, c: Pos2, color: Color32) {
        let s = Stroke::new(1.5, color);
        let line = |a: (f32, f32), b: (f32, f32)| {
            p.line_segment([c + Vec2::new(a.0, a.1), c + Vec2::new(b.0, b.1)], s);
        };
        let path = |v: &[(f32, f32)]| {
            p.add(egui::Shape::line(
                v.iter().map(|&(x, y)| c + Vec2::new(x, y)).collect(),
                s,
            ));
        };
        match self {
            Self::Search => {
                p.circle_stroke(c - Vec2::splat(1.5), 4.5, s);
                line((2.0, 2.0), (6.0, 6.0));
            }
            Self::View => {
                p.rect_stroke(
                    egui::Rect::from_center_size(c, Vec2::new(14.0, 10.0)),
                    2.0,
                    s,
                    egui::StrokeKind::Inside,
                );
                line((0.0, 5.0), (0.0, 7.0));
                line((-3.0, 7.0), (3.0, 7.0));
            }
            Self::Help => {
                p.circle_stroke(c, 6.5, s);
                path(&[
                    (-2.0, -2.0),
                    (-1.0, -3.5),
                    (1.0, -3.5),
                    (2.0, -2.0),
                    (1.0, 0.0),
                    (0.0, 1.0),
                ]);
                p.circle_filled(c + Vec2::new(0.0, 3.8), 0.8, color);
            }
            Self::Undo | Self::Redo => {
                let dir = if matches!(self, Self::Undo) {
                    1.0
                } else {
                    -1.0
                };
                let mut pts = vec![
                    (-6.0, -1.0),
                    (1.0, -1.0),
                    (4.0, 0.0),
                    (5.0, 2.0),
                    (4.0, 5.0),
                    (1.0, 6.0),
                ];
                for point in &mut pts {
                    point.0 *= dir;
                }
                path(&pts);
                path(&[(-2.0 * dir, -5.0), (-6.0 * dir, -1.0), (-2.0 * dir, 3.0)]);
            }
            Self::ZoomIn | Self::ZoomOut => {
                p.circle_stroke(c - Vec2::splat(1.0), 5.0, s);
                line((3.0, 3.0), (6.5, 6.5));
                line((-3.5, -1.0), (1.5, -1.0));
                if matches!(self, Self::ZoomIn) {
                    line((-1.0, -3.5), (-1.0, 1.5));
                }
            }
            Self::Reset => {
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    path(&[(x * 2.0, y * 6.0), (x * 6.0, y * 6.0), (x * 6.0, y * 2.0)]);
                }
            }
            Self::Font | Self::Text => {
                line((-6.0, -6.0), (6.0, -6.0));
                line((0.0, -6.0), (0.0, 6.0));
                line((-3.0, 6.0), (3.0, 6.0));
            }
            Self::Close => {
                line((-4.0, -4.0), (4.0, 4.0));
                line((-4.0, 4.0), (4.0, -4.0));
            }
            Self::Select => path(&[
                (-4.0, -6.0),
                (-3.0, 6.0),
                (0.0, 2.0),
                (4.0, 6.0),
                (6.0, 4.0),
                (2.0, 0.0),
                (6.0, -2.0),
                (-4.0, -6.0),
            ]),
            Self::Rect | Self::RoundedRect | Self::Terminator => {
                p.rect_stroke(
                    egui::Rect::from_center_size(c, Vec2::new(14.0, 11.0)),
                    match self {
                        Self::Rect => 0.0,
                        Self::RoundedRect => 3.0,
                        _ => 6.0,
                    },
                    s,
                    egui::StrokeKind::Inside,
                );
            }
            Self::Ellipse => {
                p.add(egui::Shape::ellipse_stroke(c, Vec2::new(7.0, 5.0), s));
            }
            Self::Diamond => path(&[
                (0.0, -7.0),
                (7.0, 0.0),
                (0.0, 7.0),
                (-7.0, 0.0),
                (0.0, -7.0),
            ]),
            Self::Arrow => {
                line((-6.0, 0.0), (6.0, 0.0));
                path(&[(1.0, -5.0), (6.0, 0.0), (1.0, 5.0)]);
            }
            Self::File => {
                path(&[
                    (-4.0, -6.5),
                    (2.0, -6.5),
                    (4.0, -4.5),
                    (4.0, 6.5),
                    (-4.0, 6.5),
                    (-4.0, -6.5),
                ]);
                path(&[(2.0, -6.5), (2.0, -4.5), (4.0, -4.5)]);
            }
            Self::Open => {
                path(&[
                    (-5.0, 6.5),
                    (-5.0, -4.5),
                    (-1.0, -4.5),
                    (0.5, -2.5),
                    (4.0, -2.5),
                ]);
                path(&[
                    (-5.0, 6.5),
                    (6.0, 6.5),
                    (6.5, -0.5),
                    (-1.0, -0.5),
                    (-2.5, 6.5),
                ]);
            }
            Self::Save => {
                path(&[
                    (-5.0, -6.5),
                    (5.0, -6.5),
                    (5.0, 6.5),
                    (-5.0, 6.5),
                    (-5.0, -6.5),
                ]);
                line((-2.5, -6.5), (-2.5, -2.5));
                line((-2.5, -2.5), (2.5, -2.5));
                line((2.5, -2.5), (2.5, -6.5));
                path(&[(-1.5, 6.5), (-1.5, 2.5), (1.5, 2.5), (1.5, 6.5)]);
            }
            Self::Delete => {
                path(&[(-5.0, -3.0), (-4.0, 6.0), (4.0, 6.0), (5.0, -3.0)]);
                line((-6.0, -4.0), (6.0, -4.0));
                path(&[(-2.0, -4.0), (-2.0, -6.0), (2.0, -6.0), (2.0, -4.0)]);
            }
        }
    }
}
