//! 小尺寸操作图标统一为 16 点视域、1.5 点描边，不依赖系统字符字形。
use egui::{Color32, Painter, Pos2, Stroke, Vec2};

/// 顶栏使用固定线宽，按轮廓校正每个图标的尺寸。
#[derive(Clone, Copy)]
pub(crate) enum ToolbarIcon {
    Menu,
    Select,
    Shape(lineto_doc::ShapeKind),
    Arrow(lineto_doc::ArrowHead),
    Text,
    Pen,
    SmartPen,
    Eraser,
    Lock(bool),
    Command(Icon),
}

impl ToolbarIcon {
    pub(crate) fn paint(self, painter: &Painter, center: Pos2, color: Color32) {
        let stroke = Stroke::new(1.5, color);
        match self {
            Self::Menu => {
                for y in [-5.5, 0.0, 5.5] {
                    painter.line_segment(
                        [center + Vec2::new(-8.0, y), center + Vec2::new(8.0, y)],
                        stroke,
                    );
                }
            }
            Self::Select => paint_cursor(painter, center, stroke, 1.0),
            Self::Shape(kind) => crate::shape_paint::paint_icon(painter, kind, center, color),
            Self::Arrow(head) => crate::shape_paint::paint_arrow_icon(painter, head, center, color),
            Self::Text => paint_text(painter, center, stroke, 1.0),
            Self::Pen => Icon::Pen.paint(painter, center, color),
            Self::SmartPen => {
                Icon::Pen.paint(painter, center + Vec2::new(-1.5, 1.5), color);
                let spark = center + Vec2::new(6.0, -6.0);
                painter.line_segment([spark - Vec2::X * 3.0, spark + Vec2::X * 3.0], stroke);
                painter.line_segment([spark - Vec2::Y * 3.0, spark + Vec2::Y * 3.0], stroke);
            }
            Self::Eraser => Icon::Eraser.paint(painter, center, color),
            Self::Lock(locked) => Icon::Lock(locked).paint(painter, center, color),
            Self::Command(icon) => icon.paint(painter, center, color),
        }
    }
}

fn paint_cursor(painter: &Painter, center: Pos2, stroke: Stroke, scale: f32) {
    let points = [
        (-6.5, -9.0),
        (-6.5, 7.0),
        (-2.0, 3.5),
        (2.0, 9.0),
        (5.5, 6.5),
        (1.5, 1.0),
        (7.5, 0.5),
    ]
    .into_iter()
    .map(|(x, y)| center + Vec2::new(x, y) * scale)
    .collect();
    painter.add(egui::Shape::closed_line(points, stroke));
}

fn paint_text(painter: &Painter, center: Pos2, stroke: Stroke, scale: f32) {
    for (a, b) in [
        (Vec2::new(-8.0, -7.5), Vec2::new(8.0, -7.5)),
        (Vec2::new(0.0, -7.5), Vec2::new(0.0, 7.5)),
        (Vec2::new(-3.5, 7.5), Vec2::new(3.5, 7.5)),
    ] {
        painter.line_segment([center + a * scale, center + b * scale], stroke);
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    AlignText(egui::Align),
    AlignVertical(egui::Align),
    Layer { up: bool, edge: bool },
    Search,
    Settings,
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
    Shape(lineto_doc::ShapeKind),
    Arrow,
    Pen,
    Eraser,
    Lock(bool),
    Group(bool),
    Fill,
    Vertices,
    Delete,
    File,
    Open,
    Image,
    Frame,
    Flowchart,
    Webpage,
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
            Self::Fill => paint_fill(p, c, s),
            Self::Vertices => paint_vertices_icon(p, c, s),
            Self::Group(joined) => paint_group(p, c, s, joined),
            Self::Pen => {
                path(&[
                    (-8., 8.),
                    (-6., 2.),
                    (4.5, -8.5),
                    (8.5, -4.5),
                    (-2., 6.),
                    (-8., 8.),
                ]);
                line((2., -6.), (6., -2.));
                line((-6., 2.), (-2., 6.));
            }
            Self::Eraser => {
                path(&[
                    (-8., 2.),
                    (2., -8.),
                    (8.5, -1.5),
                    (-0.5, 7.5),
                    (-3., 7.5),
                    (-8., 2.),
                ]);
                line((-4.5, -1.5), (2., 5.));
                line((-0.5, 7.5), (8.5, 7.5));
            }
            Self::Lock(locked) => {
                p.rect_stroke(
                    egui::Rect::from_min_max(c + Vec2::new(-6.5, -1.5), c + Vec2::new(6.5, 8.)),
                    2.,
                    s,
                    egui::StrokeKind::Middle,
                );
                path(&[
                    (-4., -1.5),
                    (-4., -5.5),
                    (-2., -7.5),
                    (2., -7.5),
                    (4., -5.5),
                    (4., if locked { -1.5 } else { -4. }),
                ]);
                line((0., 2.), (0., 4.5));
            }
            Self::AlignText(align) => {
                for (y, width) in [(-6., 14.), (-2., 9.), (2., 14.), (6., 9.)] {
                    let range = align.align_size_within_range(width, egui::Rangef::new(-7., 7.));
                    line((range.min, y), (range.max, y));
                }
            }
            Self::AlignVertical(align) => {
                let y = match align {
                    egui::Align::Min => -6.,
                    egui::Align::Center => 0.,
                    egui::Align::Max => 6.,
                };
                line((-7., y), (7., y));
                for (x, h) in [(-3., 8.), (3., 5.)] {
                    let start = if y < 0. {
                        y + 2.
                    } else if y > 0. {
                        y - h - 2.
                    } else {
                        -h / 2.
                    };
                    p.rect_filled(
                        egui::Rect::from_min_size(c + Vec2::new(x - 1.5, start), Vec2::new(3., h)),
                        1.,
                        color,
                    );
                }
            }
            Self::Layer { up, edge } => {
                let direction = if up { -1. } else { 1. };
                let tip = if edge { 3. } else { 6. };
                line((0., -6. * direction), (0., tip * direction));
                path(&[
                    (-4., (tip - 4.) * direction),
                    (0., tip * direction),
                    (4., (tip - 4.) * direction),
                ]);
                if edge {
                    line((-6., 7. * direction), (6., 7. * direction));
                }
            }
            Self::Settings => {
                for (y, x) in [(-5.0, -2.0), (0.0, 3.0), (5.0, -1.0)] {
                    line((-7.0, y), (x - 2.0, y));
                    line((x + 2.0, y), (7.0, y));
                    p.circle_stroke(c + Vec2::new(x, y), 2.0, s);
                }
            }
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
            Self::Undo | Self::Redo => paint_history(p, c, s, matches!(self, Self::Undo)),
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
            Self::Font | Self::Text => paint_text(p, c, s, 0.75),
            Self::Close => paint_close(p, c, s),
            Self::Select => paint_cursor(p, c, s, 0.75),
            Self::Shape(kind) => crate::shape_paint::paint_icon(p, kind, c, color),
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
            Self::Image => {
                path(&[(-7., -5.5), (7., -5.5), (7., 5.5), (-7., 5.5), (-7., -5.5)]);
                path(&[(-7., 4.), (-2.5, -0.5), (1., 3.), (4., 0.), (7., 3.)]);
                p.circle_filled(c + Vec2::new(3.5, -2.8), 1.0, color);
            }
            Self::Frame => {
                path(&[
                    (-7., -1.),
                    (-7., -6.),
                    (7., -6.),
                    (7., 7.),
                    (-7., 7.),
                    (-7., 2.),
                ]);
                line((-4., -3.), (1., -3.));
            }
            Self::Flowchart => {
                path(&[(0., -8.), (4., -4.), (0., 0.), (-4., -4.), (0., -8.)]);
                path(&[(0., 0.), (0., 2.5), (-5., 2.5), (-5., 4.5)]);
                path(&[(0., 2.5), (5., 2.5), (5., 4.5)]);
                line((-7., 6.5), (-3., 6.5));
                line((3., 6.5), (7., 6.5));
            }
            Self::Webpage => {
                path(&[(-7., -6.), (7., -6.), (7., 6.), (-7., 6.), (-7., -6.)]);
                line((-7., -2.5), (7., -2.5));
                line((-5., -4.25), (-4., -4.25));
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

fn paint_group(p: &egui::Painter, c: Pos2, s: Stroke, joined: bool) {
    let draw = |offset: Vec2, size: f32| {
        p.rect_stroke(
            egui::Rect::from_center_size(c + offset, Vec2::splat(size)),
            1.0,
            s,
            egui::StrokeKind::Inside,
        );
    };
    if joined {
        draw(Vec2::ZERO, 19.0);
        draw(Vec2::splat(-3.0), 5.0);
        draw(Vec2::splat(3.0), 5.0);
    } else {
        draw(Vec2::splat(-5.0), 7.0);
        draw(Vec2::splat(5.0), 7.0);
    }
}

fn paint_fill(p: &egui::Painter, c: Pos2, s: Stroke) {
    let point = |x, y| c + Vec2::new(x, y);
    p.add(egui::Shape::closed_line(
        vec![
            point(-8., 0.),
            point(-1., -7.),
            point(6., 0.),
            point(-1., 7.),
        ],
        s,
    ));
    p.line_segment([point(-7., 0.), point(6., 0.)], s);
    p.circle_filled(point(7., 6.), 1.8, s.color);
}

fn paint_history(p: &egui::Painter, c: Pos2, s: Stroke, undo: bool) {
    let dir = if undo { 1.0 } else { -1.0 };
    let point = |x: f32, y: f32| c + Vec2::new(x * dir, y);
    p.line_segment([point(-6.5, -1.5), point(1.5, -1.5)], s);
    p.add(egui::epaint::CubicBezierShape::from_points_stroke(
        [
            point(1.5, -1.5),
            point(8., -1.5),
            point(8., 6.),
            point(1.5, 6.),
        ],
        false,
        Color32::TRANSPARENT,
        s,
    ));
    p.add(egui::Shape::line(
        vec![point(-2.5, -5.5), point(-6.5, -1.5), point(-2.5, 2.5)],
        s,
    ));
}

fn paint_vertices_icon(p: &egui::Painter, c: Pos2, s: Stroke) {
    let points = [
        c + Vec2::new(-7., 6.),
        c + Vec2::new(-4., -6.),
        c + Vec2::new(7., 1.),
    ];
    p.add(egui::Shape::closed_line(points.to_vec(), s));
    for point in points {
        p.circle_filled(point, 2.25, s.color);
    }
}

fn paint_close(p: &egui::Painter, c: Pos2, s: Stroke) {
    p.line_segment([c + Vec2::new(-4., -4.), c + Vec2::new(4., 4.)], s);
    p.line_segment([c + Vec2::new(-4., 4.), c + Vec2::new(4., -4.)], s);
}
