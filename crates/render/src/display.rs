//! 显示列表：与渲染后端无关的绘制指令。

use lineto_doc::{Document, ElementKind, Style};
use lineto_geom::{Point, Rect};

/// 填充规则，透传给后端。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

/// 一个形状的绘制数据。
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeDisplay {
    pub bounds: Rect,
    pub style: Style,
    pub kind: lineto_doc::ShapeKind,
    pub text: String,
    pub selected: bool,
}

/// 单条绘制指令。
#[derive(Clone, Debug, PartialEq)]
pub enum DisplayItem {
    Shape(ShapeDisplay),
    Arrow {
        start: Point,
        end: Point,
        style: Style,
        selected: bool,
    },
}

/// 一帧的显示列表。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    pub items: Vec<DisplayItem>,
}

impl Display {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// 把文档转换成显示列表。`selection` 用于高亮当前选中元素。
#[allow(dead_code)] // 由 ui/io 层调用，骨架阶段尚无调用方。
pub fn build(doc: &Document, selection: &[lineto_doc::ElementId]) -> Display {
    let mut items = Vec::with_capacity(doc.elements().len());
    for element in doc.elements().iter() {
        let selected = selection.contains(&element.id);
        match &element.kind {
            ElementKind::Shape { kind, bounds, text } => {
                items.push(DisplayItem::Shape(ShapeDisplay {
                    bounds: *bounds,
                    style: element.style,
                    kind: *kind,
                    text: text.clone(),
                    selected,
                }));
            }
            ElementKind::Arrow {
                from,
                to,
                from_anchor,
                to_anchor,
                ..
            } => {
                let (start, end) =
                    doc.elements()
                        .resolve_arrow(*from, *to, *from_anchor, *to_anchor);
                items.push(DisplayItem::Arrow {
                    start,
                    end,
                    style: element.style,
                    selected,
                });
            }
        }
    }
    Display { items }
}
