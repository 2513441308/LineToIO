//! 元素模型：形状、文本、箭头。
//!
//! 纯数据，不含渲染字段。坐标单位为文档坐标，`Rect` 为轴对齐包围盒。

use lineto_geom::{Point, Rect};

use crate::ElementId;

pub const MAX_STROKE_POINTS: usize = 8192;

pub fn valid_stroke_points(points: &[Point]) -> bool {
    !points.is_empty()
        && points.len() <= MAX_STROKE_POINTS
        && points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
}

/// 内置形状的名称、稳定标识及新建尺寸。枚举序号不写入文件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeSpec {
    pub label: &'static str,
    pub file_key: &'static str,
    pub default_size: (u16, u16),
}

macro_rules! shapes {
    ($($kind:ident => ($label:literal, $key:literal, $w:literal, $h:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum ShapeKind { $($kind),+ }

        impl ShapeKind {
            pub const ALL: &'static [Self] = &[$(Self::$kind),+];

            pub const fn spec(self) -> ShapeSpec {
                match self {
                    $(Self::$kind => ShapeSpec { label: $label, file_key: $key, default_size: ($w,$h) }),+
                }
            }
        }
    };
}

shapes! {
    Rect => ("矩形", "rect", 160, 100),
    RoundedRect => ("圆角矩形", "rounded_rect", 160, 100),
    Diamond => ("菱形", "diamond", 140, 120),
    Ellipse => ("椭圆", "ellipse", 144, 104),
    Terminator => ("起止框", "terminator", 160, 80),
    Circle => ("圆形", "circle", 120, 120),
}

impl ShapeKind {
    pub const MIN_INTERACTIVE_SIZE: f64 = 32.0;

    pub fn default_size(self) -> (f64, f64) {
        let (width, height) = self.spec().default_size;
        (f64::from(width), f64::from(height))
    }

    pub fn supports_corner_radius(self) -> bool {
        matches!(self.outline(), crate::ShapeOutline::RoundedRect)
    }
}

/// 箭头两端的头型。单头箭头只装饰终点，双头箭头装饰两端。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArrowHead {
    None,
    #[default]
    End,
    Both,
}

/// 线条样式；当前覆盖流程图最常用的实线、虚线和点线。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StrokeStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

/// 文本对齐方式（形状内文字）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// 文字块在对象内容区的垂直位置。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticalAlign {
    Top,
    Center,
    Bottom,
}

/// 一段文字相对于元素基础文字样式的局部覆盖。
///
/// 区间按 Unicode 字符索引计数，不按 UTF-8 字节计数；这样中文、Emoji 和输入法
/// 选区不会错位。`None` 表示沿用元素的 `Style` 中对应属性。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextStyle {
    pub font_family: Option<FontFamily>,
    pub font_size: Option<f32>,
    pub font_weight: Option<FontWeight>,
}

impl TextStyle {
    pub fn is_empty(&self) -> bool {
        self.font_family.is_none() && self.font_size.is_none() && self.font_weight.is_none()
    }
}

/// 文字中的一段局部样式。区间为 `[start, end)` 字符索引。
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub start: usize,
    pub end: usize,
    pub style: TextStyle,
}

/// 文档字体标识：旧字族使用短标识，系统和随包字体可用真实家族名。
///
/// 旧版本的枚举标识保留，不能改名或删除。按名称选中的字体只保存家族名，不保存本机路径或字面索引。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FontFamily {
    /// 默认无衬线，旧版本即微软雅黑。
    Sans,
    /// 黑体。
    Hei,
    /// 宋体。
    Song,
    /// 楷体。
    Kai,
    /// 仿宋。
    FangSong,
    /// 隶书。
    LiShu,
    /// 幼圆。
    YouYuan,
    /// 华文楷体。
    StKaiti,
    /// 华文中宋。
    StSong,
    /// 华文细黑。
    StXihei,
    /// 等线。
    DengXian,
    /// 已选系统或随包字体的 OpenType 家族名。
    Installed(String),
}

impl FontFamily {
    /// 全部内置标识，包括旧文档用的别名。
    pub const ALL: [FontFamily; 11] = [
        FontFamily::Sans,
        FontFamily::Hei,
        FontFamily::Song,
        FontFamily::Kai,
        FontFamily::FangSong,
        FontFamily::LiShu,
        FontFamily::YouYuan,
        FontFamily::StKaiti,
        FontFamily::StSong,
        FontFamily::StXihei,
        FontFamily::DengXian,
    ];
}

/// 字重。实际字面及没有独立粗体字库时的绘制由 UI 层决定。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontWeight {
    Normal,
    Bold,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrushKind {
    #[default]
    Ballpoint,
    Fountain,
    Highlighter,
    Crayon,
    Laser,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BrushFill {
    #[default]
    None,
    Solid,
    Hatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrushStyle {
    pub kind: BrushKind,
    pub fill: BrushFill,
    pub smoothing: u8,
    pub pressure: u8,
}

impl BrushStyle {
    /// 激光只用于临时演示，不能作为文档样式保存。
    pub fn is_persistent(self) -> bool {
        self.kind != BrushKind::Laser && self.smoothing <= 100 && self.pressure <= 100
    }
}

impl Default for BrushStyle {
    fn default() -> Self {
        Self {
            kind: BrushKind::Ballpoint,
            fill: BrushFill::None,
            smoothing: 50,
            pressure: 50,
        }
    }
}

/// 元素样式。颜色使用 RGBA8，线宽单位为文档单位。
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub fill: [u8; 4],
    pub stroke: [u8; 4],
    pub text_color: [u8; 4],
    pub stroke_width: f32,
    pub corner_radius: f32,
    pub font_size: f32,
    pub font_family: FontFamily,
    pub font_weight: FontWeight,
    pub text_align: TextAlign,
    pub vertical_align: VerticalAlign,
    pub stroke_style: StrokeStyle,
    pub arrow_head: ArrowHead,
    pub brush: BrushStyle,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            fill: [255, 255, 255, 0],
            stroke: [60, 60, 60, 255],
            text_color: [30, 30, 30, 255],
            stroke_width: 1.5,
            corner_radius: 8.0,
            font_size: 14.0,
            font_family: FontFamily::Sans,
            font_weight: FontWeight::Normal,
            text_align: TextAlign::Center,
            vertical_align: VerticalAlign::Center,
            stroke_style: StrokeStyle::Solid,
            arrow_head: ArrowHead::End,
            brush: BrushStyle::default(),
        }
    }
}

/// 箭头端点：自由坐标、自动绑定或形状局部方向上的固定绑定。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArrowEndpoint {
    Free(Point),
    Bound(ElementId),
    /// `direction` 是形状局部坐标中从中心指向轮廓的方向，不是屏幕坐标。
    Fixed {
        target: ElementId,
        direction: Point,
    },
}
impl ArrowEndpoint {
    pub fn binding(self) -> Option<ElementId> {
        match self {
            Self::Bound(id) | Self::Fixed { target: id, .. } => Some(id),
            Self::Free(_) => None,
        }
    }
    pub fn translated(self, dx: f64, dy: f64) -> Self {
        match self {
            Self::Free(p) => Self::Free(Point::new(p.x + dx, p.y + dy)),
            bound => bound,
        }
    }
}

/// 一套端点模型同时覆盖自由、单端绑定与双端绑定箭头。
#[derive(Clone, Debug, PartialEq)]
pub enum ElementKind {
    Webpage {
        bounds: Rect,
        source: crate::WebpageSource,
    },
    Frame {
        bounds: Rect,
        members: Vec<ElementId>,
    },
    Image {
        bounds: Rect,
        data: std::sync::Arc<crate::RasterImage>,
    },
    Stroke {
        points: Vec<Point>,
    },
    Shape {
        kind: ShapeKind,
        bounds: Rect,
        text: String,
        text_runs: Vec<TextRun>,
    },
    Text {
        bounds: Rect,
        text: String,
        text_runs: Vec<TextRun>,
    },
    Arrow {
        start: ArrowEndpoint,
        end: ArrowEndpoint,
        label: String,
    },
}

impl ElementKind {
    pub fn text_runs(&self) -> &[TextRun] {
        match self {
            Self::Shape { text_runs, .. } | Self::Text { text_runs, .. } => text_runs,
            _ => &[],
        }
    }

    pub fn text_runs_mut(&mut self) -> Option<&mut Vec<TextRun>> {
        match self {
            Self::Shape { text_runs, .. } | Self::Text { text_runs, .. } => Some(text_runs),
            _ => None,
        }
    }
}

/// 一个可绘制、可选择的元素。
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub id: ElementId,
    /// 稳定的用户可见名称；创建时按类型递增生成，复制和保存保持不变。
    pub name: String,
    pub kind: ElementKind,
    pub style: Style,
    pub locked: bool,
    /// 绘制顺序，越大越靠前。
    pub z: u32,
}

impl Element {
    pub fn type_name(&self) -> &'static str {
        match &self.kind {
            ElementKind::Shape { kind, .. } => kind.spec().label,
            ElementKind::Text { .. } => "文字",
            ElementKind::Arrow { .. } => "箭头",
            ElementKind::Stroke { .. } => "笔迹",
            ElementKind::Image { .. } => "图像",
            ElementKind::Frame { .. } => "画框",
            ElementKind::Webpage { .. } => "网页",
        }
    }

    pub fn display_name(&self) -> &str {
        if self.name.is_empty() {
            self.type_name()
        } else {
            &self.name
        }
    }

    /// 局部包围盒；绑定箭头须由 ElementStore 解析实际轮廓后再汇总。
    pub fn bounds(&self) -> Rect {
        match &self.kind {
            ElementKind::Shape { bounds, .. }
            | ElementKind::Text { bounds, .. }
            | ElementKind::Image { bounds, .. }
            | ElementKind::Frame { bounds, .. }
            | ElementKind::Webpage { bounds, .. } => *bounds,
            ElementKind::Stroke { points } => points
                .iter()
                .map(|&p| Rect::from_points(p, p))
                .reduce(Rect::union)
                .unwrap_or_default(),
            ElementKind::Arrow { start, end, .. } => {
                let point = |e: &ArrowEndpoint| match e {
                    ArrowEndpoint::Free(p) => *p,
                    ArrowEndpoint::Bound(_) | ArrowEndpoint::Fixed { .. } => Point::ORIGIN,
                };
                Rect::from_points(point(start), point(end))
            }
        }
    }

    pub fn is_shape(&self) -> bool {
        matches!(self.kind, ElementKind::Shape { .. })
    }

    pub fn is_arrow(&self) -> bool {
        matches!(self.kind, ElementKind::Arrow { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_shapes_have_no_fill() {
        assert_eq!(Style::default().fill[3], 0);
    }
}
