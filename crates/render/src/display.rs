//! 显示列表：与渲染后端无关的绘制指令。
//!
//! 指令只描述"画什么"，不描述"怎么画"。egui 后端把指令翻译成 `Painter` 调用；
//! 将来的 SVG / PNG 后端读同一份指令，保证导出与屏幕显示一致。

use lineto_doc::{Document, ElementKind, StrokeStyle, Style, TextRun};
use lineto_geom::{Point, Rect};

/// 填充规则，透传给后端。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillRule {
    NonZero,
    EvenOdd,
}

/// 虚线样式。`None` 表示实线。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DashPattern {
    /// 线段长度，单位为文档坐标。
    pub dash: f32,
    /// 间隔长度，单位为文档坐标。
    pub gap: f32,
}

/// 一个形状的绘制数据。
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeDisplay {
    pub bounds: Rect,
    pub style: Style,
    pub kind: lineto_doc::ShapeKind,
    pub text: String,
    pub text_runs: Vec<TextRun>,
    pub selected: bool,
    /// 圆角半径，单位为文档坐标。仅圆角矩形和起止框使用。
    pub corner_radius: f32,
}

/// 一条连线的绘制数据。
#[derive(Clone, Debug, PartialEq)]
pub struct ArrowDisplay {
    pub start: Point,
    pub end: Point,
    pub route: Vec<Point>,
    pub style: Style,
    pub selected: bool,
    /// 箭头头型（无头、单头、双头）。
    pub arrow_head: lineto_doc::ArrowHead,
    /// 实线、虚线或点线。
    pub stroke_style: StrokeStyle,
    /// 可选的连线标签。
    pub label: String,
}

/// 单条绘制指令。
#[derive(Clone, Debug, PartialEq)]
pub enum DisplayItem {
    Webpage {
        id: lineto_doc::ElementId,
        bounds: Rect,
        source: lineto_doc::WebpageSource,
        selected: bool,
    },
    Frame {
        bounds: Rect,
        name: String,
        selected: bool,
    },
    Image {
        bounds: Rect,
        data: std::sync::Arc<lineto_doc::RasterImage>,
        selected: bool,
    },
    Stroke {
        id: lineto_doc::ElementId,
        points: Vec<Point>,
        bounds: Rect,
        style: Style,
        selected: bool,
    },
    Shape(ShapeDisplay),
    Arrow(ArrowDisplay),
    Text {
        bounds: Rect,
        text: String,
        text_runs: Vec<TextRun>,
        style: Style,
        selected: bool,
    },
}

/// 一帧的显示列表。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
    pub items: Vec<DisplayItem>,
    pub clips: Vec<Option<Rect>>,
    /// 所有元素的总包围盒，用于"适应画布"。
    pub bounds: Option<Rect>,
}

impl Display {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// 把文档转换成显示列表。`selection` 用于高亮当前选中元素。
pub fn build(doc: &Document, selection: &[lineto_doc::ElementId]) -> Display {
    Scene::from_document(doc).with_selection(selection)
}

/// 正式绘制数据不持有任何视图状态。对象编号随有效指令收集，跳过无效连线也不会错位。
pub struct Scene {
    display: Display,
    ids: Vec<lineto_doc::ElementId>,
}

impl Scene {
    pub fn display(&self) -> &Display {
        &self.display
    }

    pub fn with_selection(mut self, selection: &[lineto_doc::ElementId]) -> Display {
        if !selection.is_empty() {
            // 大选区逐项扫描会使全选重绘退化为平方级。集合只用于查询，层序仍由场景决定。
            let lookup = (selection.len() > 64).then(|| {
                selection
                    .iter()
                    .copied()
                    .collect::<std::collections::HashSet<_>>()
            });
            for (item, id) in self.display.items.iter_mut().zip(self.ids) {
                let selected = match item {
                    DisplayItem::Shape(s) => &mut s.selected,
                    DisplayItem::Arrow(a) => &mut a.selected,
                    DisplayItem::Webpage { selected, .. }
                    | DisplayItem::Frame { selected, .. }
                    | DisplayItem::Image { selected, .. }
                    | DisplayItem::Stroke { selected, .. }
                    | DisplayItem::Text { selected, .. } => selected,
                };
                *selected = lookup
                    .as_ref()
                    .map_or_else(|| selection.contains(&id), |ids| ids.contains(&id));
            }
        }
        self.display
    }

    pub fn from_document(doc: &Document) -> Self {
        let mut ids = Vec::with_capacity(doc.elements().len());
        let mut items = Vec::with_capacity(doc.elements().len());
        let clip_by_id = doc.elements().frame_clips();
        let mut clips = Vec::with_capacity(doc.elements().len());
        for element in doc.elements().visible_in_draw_order() {
            let selected = false;
            match &element.kind {
                ElementKind::Webpage { bounds, source } => items.push(DisplayItem::Webpage {
                    id: element.id,
                    bounds: *bounds,
                    source: source.clone(),
                    selected,
                }),
                ElementKind::Frame { bounds, .. } => items.push(DisplayItem::Frame {
                    bounds: *bounds,
                    name: element.display_name().into(),
                    selected,
                }),
                ElementKind::Image { bounds, data } => items.push(DisplayItem::Image {
                    bounds: *bounds,
                    data: data.clone(),
                    selected,
                }),
                ElementKind::Stroke { points } => {
                    items.push(DisplayItem::Stroke {
                        id: element.id,
                        points: points.clone(),
                        bounds: element.bounds(),
                        style: element.style.clone(),
                        selected,
                    });
                }
                ElementKind::Shape {
                    kind,
                    bounds,
                    text,
                    text_runs,
                } => {
                    items.push(DisplayItem::Shape(ShapeDisplay {
                        bounds: *bounds,
                        style: element.style.clone(),
                        kind: *kind,
                        text: text.clone(),
                        text_runs: text_runs.clone(),
                        selected,
                        corner_radius: element.style.corner_radius,
                    }));
                }
                ElementKind::Text {
                    bounds,
                    text,
                    text_runs,
                } => {
                    items.push(DisplayItem::Text {
                        bounds: *bounds,
                        text: text.clone(),
                        text_runs: text_runs.clone(),
                        style: element.style.clone(),
                        selected,
                    });
                }
                ElementKind::Arrow { start, end, label } => {
                    let Some(route) = doc.elements().arrow_route_for(element.id, *start, *end)
                    else {
                        continue;
                    };
                    let (Some(&start), Some(&end)) = (route.first(), route.last()) else {
                        continue;
                    };
                    items.push(DisplayItem::Arrow(ArrowDisplay {
                        start,
                        end,
                        route,
                        style: element.style.clone(),
                        selected,
                        arrow_head: element.style.arrow_head,
                        stroke_style: element.style.stroke_style,
                        label: label.clone(),
                    }));
                }
            }
            ids.push(element.id);
            clips.push(clip_by_id.get(&element.id).copied());
        }
        Self {
            ids,
            display: Display {
                items,
                clips,
                bounds: doc.elements().bounds(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_selection_matches_linear_lookup_without_reordering() {
        let mut d = Document::new();
        let mut ids = Vec::new();
        for i in 0..150 {
            let id = d.alloc_id();
            ids.push(id);
            d.add(lineto_doc::Element {
                id,
                name: String::new(),
                kind: ElementKind::Stroke {
                    points: vec![Point::new(i as f64, 10.)],
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
        }
        let mut selection: Vec<_> = ids.iter().rev().step_by(2).copied().collect();
        selection.extend([ids[1], d.alloc_id()]);
        for n in [0, 1, 64, 65, selection.len()] {
            let list = build(&d, &selection[..n]);
            assert_eq!(list.items.len(), ids.len());
            for (item, expected) in list.items.iter().zip(&ids) {
                assert!(
                    matches!(item, DisplayItem::Stroke{id,selected,..} if id==expected && *selected==selection[..n].contains(id))
                );
            }
        }
    }

    #[test]
    fn independent_text_is_not_a_shape_and_participates_in_display_bounds() {
        let mut d = Document::new();
        let id = d.alloc_id();
        d.add(lineto_doc::Element {
            id,
            name: String::new(),
            kind: ElementKind::Text {
                bounds: Rect::new(50.0, 60.0, 210.0, 140.0),
                text: "中文 English\n第二行".into(),
                text_runs: Vec::new(),
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        let display = build(&d, &[id]);
        assert!(
            d.elements()
                .get(id)
                .is_some_and(|e| !e.is_shape() && !e.is_arrow())
        );
        assert_eq!(display.bounds, Some(Rect::new(50.0, 60.0, 210.0, 140.0)));
        assert!(
            matches!(&display.items[..],[DisplayItem::Text{ text,selected:true,.. }] if text=="中文 English\n第二行")
        );
        if let Some(e) = d.elements_mut().get_mut(id)
            && let ElementKind::Text { text, .. } = &mut e.kind
        {
            *text = "A\0<&B".into();
        }
        assert!(
            Scene::from_document(&d)
                .svg_sample()
                .is_ok_and(|s| s.contains("A�&lt;&amp;B"))
        );
        d.delete(id);
        assert!(build(&d, &[]).is_empty());
    }
}
