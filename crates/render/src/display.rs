//! 显示列表：与渲染后端无关的绘制指令。
//!
//! 指令只描述"画什么"，不描述"怎么画"。egui 后端把指令翻译成 `Painter` 调用；
//! 正式场景供多个后端消费；当前 SVG 验证样本并不保证与屏幕等效。

use crate::{BrushTrace, ShapeGeometry, shape_geometry};
use lineto_doc::{Document, Element, ElementId, ElementKind, StrokeStyle, Style, TextRun};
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
    pub outline: Option<Vec<Point>>,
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

/// Geometry resolved once per shape or stroke; text and image data remain in the display item.
#[derive(Clone, Debug, PartialEq)]
pub enum SceneGeometry {
    None,
    Shape(ShapeGeometry),
    Brush(BrushTrace),
}

/// Selection-free formal drawing data. Parallel slices share the same draw order.
#[derive(Debug, Default, PartialEq)]
pub struct Scene {
    display: Display,
    ids: Vec<ElementId>,
    geometry: Vec<SceneGeometry>,
}

impl Scene {
    pub fn ids(&self) -> &[ElementId] {
        &self.ids
    }
    pub fn geometry(&self) -> &[SceneGeometry] {
        &self.geometry
    }

    /// Heap capacity owned by the scene (excludes shared images/HTML and allocator metadata).
    pub fn owned_heap_bytes(&self) -> usize {
        fn capacity<T>(values: &Vec<T>) -> usize {
            values.capacity() * std::mem::size_of::<T>()
        }
        fn family(value: &lineto_doc::FontFamily) -> usize {
            match value {
                lineto_doc::FontFamily::Installed(name) => name.capacity(),
                _ => 0,
            }
        }
        fn text(text: &String, runs: &Vec<TextRun>, style: &Style) -> usize {
            text.capacity()
                + capacity(runs)
                + family(&style.font_family)
                + runs
                    .iter()
                    .filter_map(|r| r.style.font_family.as_ref())
                    .map(family)
                    .sum::<usize>()
        }
        capacity(&self.display.items)
            + capacity(&self.display.clips)
            + capacity(&self.ids)
            + capacity(&self.geometry)
            + self
                .display
                .items
                .iter()
                .map(|i| match i {
                    DisplayItem::Shape(s) => {
                        text(&s.text, &s.text_runs, &s.style)
                            + s.outline.as_ref().map_or(0, capacity)
                    }
                    DisplayItem::Text {
                        text: content,
                        text_runs,
                        style,
                        ..
                    } => text(content, text_runs, style),
                    DisplayItem::Arrow(a) => {
                        capacity(&a.route) + a.label.capacity() + family(&a.style.font_family)
                    }
                    DisplayItem::Stroke { points, style, .. } => {
                        capacity(points) + family(&style.font_family)
                    }
                    DisplayItem::Frame { name, .. } => name.capacity(),
                    DisplayItem::Webpage {
                        source: lineto_doc::WebpageSource::Url { url, .. },
                        ..
                    } => url.capacity(),
                    DisplayItem::Webpage { .. } | DisplayItem::Image { .. } => 0,
                })
                .sum::<usize>()
            + self
                .geometry
                .iter()
                .map(|g| match g {
                    SceneGeometry::Shape(ShapeGeometry::Polygon(points)) => capacity(points),
                    SceneGeometry::Brush(trace) => trace.owned_heap_bytes(),
                    _ => 0,
                })
                .sum::<usize>()
    }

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
        let mut scene = Self::default();
        scene.compose(doc, |_| None);
        scene
    }

    /// Reuse compiled entries from the preceding snapshot. The caller must establish
    /// that `invalidated` describes the complete transition; unknown transitions must
    /// use `from_document`. Order and clips always come from the new snapshot.
    /// Returns the number of entries that went through compilation, including skipped entries.
    pub fn update_from_document(&mut self, doc: &Document, invalidated: &[ElementId]) -> usize {
        let mut previous: std::collections::HashMap<_, _> = self
            .ids
            .drain(..)
            .zip(self.display.items.drain(..).zip(self.geometry.drain(..)))
            .collect();
        self.display.clips.clear();
        for id in invalidated {
            previous.remove(id);
        }
        self.compose(doc, |id| previous.remove(&id))
    }

    fn compose(
        &mut self,
        doc: &Document,
        mut reuse: impl FnMut(ElementId) -> Option<(DisplayItem, SceneGeometry)>,
    ) -> usize {
        let clips = doc.elements().frame_clips();
        let mut rebuilt = 0;
        for element in doc.elements().visible_in_draw_order() {
            let entry = reuse(element.id).or_else(|| {
                rebuilt += 1;
                compile_item(doc, element)
            });
            if let Some((item, geometry)) = entry {
                self.ids.push(element.id);
                self.display.items.push(item);
                self.display.clips.push(clips.get(&element.id).copied());
                self.geometry.push(geometry);
            }
        }
        self.display.bounds = doc.elements().bounds();
        rebuilt
    }
}

fn compile_item(doc: &Document, element: &Element) -> Option<(DisplayItem, SceneGeometry)> {
    let selected = false;
    let item = match &element.kind {
        ElementKind::Webpage { bounds, source } => DisplayItem::Webpage {
            id: element.id,
            bounds: *bounds,
            source: source.clone(),
            selected,
        },
        ElementKind::Frame { bounds, .. } => DisplayItem::Frame {
            bounds: *bounds,
            name: element.display_name().into(),
            selected,
        },
        ElementKind::Image { bounds, data } => DisplayItem::Image {
            bounds: *bounds,
            data: data.clone(),
            selected,
        },
        ElementKind::Stroke { points } => DisplayItem::Stroke {
            id: element.id,
            points: points.clone(),
            bounds: element.bounds(),
            style: element.style.clone(),
            selected,
        },
        ElementKind::Shape {
            kind,
            bounds,
            text,
            text_runs,
        } => DisplayItem::Shape(ShapeDisplay {
            bounds: *bounds,
            outline: doc.elements().custom_outline(element.id),
            style: element.style.clone(),
            kind: *kind,
            text: text.clone(),
            text_runs: text_runs.clone(),
            selected,
            corner_radius: element.style.corner_radius,
        }),
        ElementKind::Text {
            bounds,
            text,
            text_runs,
        } => DisplayItem::Text {
            bounds: *bounds,
            text: text.clone(),
            text_runs: text_runs.clone(),
            style: element.style.clone(),
            selected,
        },
        ElementKind::Arrow { start, end, label } => {
            let route = doc.elements().arrow_route_for(element.id, *start, *end)?;
            let (start, end) = (*route.first()?, *route.last()?);
            DisplayItem::Arrow(ArrowDisplay {
                start,
                end,
                route,
                style: element.style.clone(),
                selected,
                arrow_head: element.style.arrow_head,
                stroke_style: element.style.stroke_style,
                label: label.clone(),
            })
        }
    };
    let geometry = match &item {
        DisplayItem::Shape(shape) => SceneGeometry::Shape(shape.outline.clone().map_or_else(
            || shape_geometry(shape.kind, shape.bounds, shape.corner_radius.into()),
            ShapeGeometry::Polygon,
        )),
        DisplayItem::Stroke { points, style, .. } => {
            SceneGeometry::Brush(BrushTrace::new(points, style))
        }
        _ => SceneGeometry::None,
    };
    Some((item, geometry))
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
