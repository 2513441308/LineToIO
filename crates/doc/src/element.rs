//! 元素模型：形状、文本、箭头。
//!
//! 纯数据，不含渲染字段。坐标单位为文档坐标，`Rect` 为轴对齐包围盒。

use lineto_geom::{Point, Rect};

use crate::ElementId;

/// 形状种类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Rect,
    RoundedRect,
    Diamond,
    Ellipse,
    Terminator,
}

impl ShapeKind {
    /// 仅用于新建，不重新塑形已有对象。
    pub fn default_size(self) -> (f64, f64) {
        match self {
            Self::Rect | Self::RoundedRect => (160.0, 100.0),
            Self::Diamond => (140.0, 120.0),
            Self::Ellipse => (144.0, 104.0),
            Self::Terminator => (160.0, 80.0),
        }
    }
}

/// 文本对齐方式（形状内文字）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// 文档字体选择；系统字体文件和实际加载由 UI 层负责。
///
/// 枚举值会写进文件，只能追加不能改名或删除。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontFamily {
    /// 微软雅黑，系统默认无衬线。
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
}

impl FontFamily {
    /// 全部可选字体，顺序即界面显示顺序。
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

/// 字重。中文系统字体通常只提供常规与粗体两个字重文件。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontWeight {
    Normal,
    Bold,
}

/// 元素样式。颜色使用 RGBA8，线宽单位为文档单位。
#[derive(Clone, Copy, Debug, PartialEq)]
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
        }
    }
}

/// 箭头端点：自由坐标或绑定形状。绑定端随轮廓移动，不缓存过时像素。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArrowEndpoint {
    Free(Point),
    Bound(ElementId),
}
impl ArrowEndpoint {
    pub fn binding(self) -> Option<ElementId> {
        match self {
            Self::Bound(id) => Some(id),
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
    Shape {
        kind: ShapeKind,
        bounds: Rect,
        text: String,
    },
    Text {
        bounds: Rect,
        text: String,
    },
    Arrow {
        start: ArrowEndpoint,
        end: ArrowEndpoint,
        label: String,
    },
}

/// 一个可绘制、可选择的元素。
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub id: ElementId,
    pub kind: ElementKind,
    pub style: Style,
    /// 绘制顺序，越大越靠前。
    pub z: u32,
}

impl Element {
    /// 局部包围盒；绑定箭头须由 ElementStore 解析实际轮廓后再汇总。
    pub fn bounds(&self) -> Rect {
        match &self.kind {
            ElementKind::Shape { bounds, .. } | ElementKind::Text { bounds, .. } => *bounds,
            ElementKind::Arrow { start, end, .. } => {
                let point = |e: &ArrowEndpoint| match e {
                    ArrowEndpoint::Free(p) => *p,
                    ArrowEndpoint::Bound(_) => Point::ORIGIN,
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
