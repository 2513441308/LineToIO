//! 实体存储。
//!
//! 参照 CADCraft 的 copy-on-write 设计：元素按绘制顺序分块存放，克隆只复制指针。
//! v0.1 元素数量在千级，先采用 `Vec<Element>` 的简单实现，接口保持不变；
//! 后续需要更大画布时再替换为分块存储，调用方不受影响。

use std::collections::HashMap;

use crate::{Element, ElementId};

/// 按绘制顺序保存的元素集合。
#[derive(Clone, Debug, Default)]
pub struct ElementStore {
    items: Vec<Element>,
    index: HashMap<ElementId, usize>,
}

impl ElementStore {
    pub fn new() -> Self {
        ElementStore::default()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Element> {
        self.items.iter()
    }

    /// 反向迭代：最后绘制的最在上层，命中测试从它开始。
    pub fn iter_rev(&self) -> impl Iterator<Item = &Element> {
        self.items.iter().rev()
    }

    pub fn get(&self, id: ElementId) -> Option<&Element> {
        self.index.get(&id).and_then(|&i| self.items.get(i))
    }

    pub fn get_mut(&mut self, id: ElementId) -> Option<&mut Element> {
        let i = *self.index.get(&id)?;
        self.items.get_mut(i)
    }

    /// 插入或替换元素，保持绘制顺序稳定。
    pub fn insert(&mut self, element: Element) {
        if let Some(&i) = self.index.get(&element.id) {
            self.items[i] = element;
        } else {
            let i = self.items.len();
            self.index.insert(element.id, i);
            self.items.push(element);
        }
    }

    pub fn remove(&mut self, id: ElementId) -> Option<Element> {
        let i = self.index.remove(&id)?;
        let removed = self.items.remove(i);
        // 重新建立被移除位置之后的索引。
        for (offset, element) in self.items[i..].iter().enumerate() {
            self.index.insert(element.id, i + offset);
        }
        Some(removed)
    }

    /// 所有元素的包围盒，空集合返回 `None`。
    pub fn bounds(&self) -> Option<lineto_geom::Rect> {
        let mut bounds = self.items.iter().map(|element| match &element.kind {
            crate::ElementKind::Shape { bounds, .. } | crate::ElementKind::Text { bounds, .. } => {
                *bounds
            }
            crate::ElementKind::Arrow {
                from,
                to,
                from_anchor,
                to_anchor,
                ..
            } => {
                let (start, end) = self.resolve_arrow(*from, *to, *from_anchor, *to_anchor);
                lineto_geom::Rect::from_points(start, end)
            }
        });
        let first = bounds.next()?;
        Some(bounds.fold(first, |acc, rect| acc.union(rect)))
    }

    /// 正式连接与临时预览共用的轮廓端点；目标缺省时使用光标。
    /// 两轮廓重叠导致端点次序反向时折叠为中点，避免画出反向穿越箭头。
    pub fn connection_points(
        &self,
        from: ElementId,
        to: Option<ElementId>,
        pointer: lineto_geom::Point,
    ) -> Option<(lineto_geom::Point, lineto_geom::Point)> {
        use crate::ElementKind;
        let source = self.get(from)?;
        let ElementKind::Shape { kind, bounds, .. } = &source.kind else {
            return None;
        };
        let c = bounds.center();
        let target = to.and_then(|id| self.get(id));
        let end_center = match target.map(|e| &e.kind) {
            Some(ElementKind::Shape { bounds, .. }) => bounds.center(),
            Some(_) => return None,
            None => pointer,
        };
        if ![end_center.x, end_center.y].iter().all(|v| v.is_finite()) {
            return Some((c, c));
        }
        let start = crate::boundary_point(
            *kind,
            *bounds,
            f64::from(source.style.corner_radius),
            end_center,
        );
        let end = match target {
            Some(Element {
                kind: ElementKind::Shape { kind, bounds, .. },
                style,
                ..
            }) => crate::boundary_point(*kind, *bounds, f64::from(style.corner_radius), c),
            _ => end_center,
        };
        let direction = (end_center.x - c.x, end_center.y - c.y);
        if (end.x - start.x) * direction.0 + (end.y - start.y) * direction.1 <= 1e-9 {
            let midpoint =
                lineto_geom::Point::new((c.x + end_center.x) / 2.0, (c.y + end_center.y) / 2.0);
            Some((midpoint, midpoint))
        } else {
            Some((start, end))
        }
    }

    /// 解析箭头两端当前的实际坐标（形状锚点会随形状移动）。
    pub fn resolve_arrow(
        &self,
        from: ElementId,
        to: ElementId,
        from_anchor: lineto_geom::Point,
        to_anchor: lineto_geom::Point,
    ) -> (lineto_geom::Point, lineto_geom::Point) {
        self.connection_points(from, Some(to), to_anchor)
            .unwrap_or((from_anchor, to_anchor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, ElementKind, ShapeKind, Style};
    use lineto_geom::{Point, Rect};

    #[test]
    fn connected_bounds_use_resolved_endpoints_and_follow_shapes() {
        for x in [100.0, -1000.0] {
            let mut doc = Document::new();
            let a = doc.alloc_id();
            let b = doc.alloc_id();
            for (id, x) in [(a, x), (b, x + 300.0)] {
                doc.add(Element {
                    id,
                    kind: ElementKind::Shape {
                        kind: ShapeKind::Rect,
                        bounds: Rect::new(x, 100.0, x + 140.0, 164.0),
                        text: String::new(),
                    },
                    style: Style::default(),
                    z: 0,
                });
            }
            let arrow = doc.alloc_id();
            doc.add(Element {
                id: arrow,
                kind: ElementKind::Arrow {
                    from: a,
                    to: b,
                    from_anchor: Point::new(1.0, 0.5),
                    to_anchor: Point::new(0.0, 0.5),
                    label: String::new(),
                },
                style: Style::default(),
                z: 0,
            });
            assert_eq!(
                doc.elements().bounds(),
                Some(Rect::new(x, 100.0, x + 440.0, 164.0))
            );
            if let Some(Element {
                kind: ElementKind::Shape { bounds, .. },
                ..
            }) = doc.elements_mut().get_mut(a)
            {
                bounds.min_y += 200.0;
                bounds.max_y += 200.0;
            }
            assert_eq!(
                doc.elements().bounds(),
                Some(Rect::new(x, 100.0, x + 440.0, 364.0))
            );
            doc.delete(a);
            assert_eq!(
                doc.elements().bounds(),
                Some(Rect::new(x + 300.0, 100.0, x + 440.0, 164.0))
            );
            doc.delete(b);
            assert_eq!(doc.elements().bounds(), None);
        }
    }
    #[test]
    fn vertical_reverse_and_resized_connections_use_real_outlines() {
        let mut d = Document::new();
        let a = d.alloc_id();
        let b = d.alloc_id();
        for (id, kind, bounds) in [
            (a, ShapeKind::Ellipse, Rect::new(100.0, 100.0, 244.0, 204.0)),
            (b, ShapeKind::Diamond, Rect::new(102.0, 350.0, 242.0, 470.0)),
        ] {
            d.add(Element {
                id,
                kind: ElementKind::Shape {
                    kind,
                    bounds,
                    text: String::new(),
                },
                style: Style::default(),
                z: 0,
            });
        }
        let anchors = (Point::new(1.0, 0.5), Point::new(0.0, 0.5));
        assert_eq!(
            d.elements().resolve_arrow(a, b, anchors.0, anchors.1),
            (Point::new(172.0, 204.0), Point::new(172.0, 350.0))
        );
        assert_eq!(
            d.elements().resolve_arrow(b, a, anchors.0, anchors.1),
            (Point::new(172.0, 350.0), Point::new(172.0, 204.0))
        );
        if let Some(Element {
            kind: ElementKind::Shape { bounds, .. },
            ..
        }) = d.elements_mut().get_mut(a)
        {
            *bounds = Rect::new(100.0, 100.0, 244.0, 300.0);
        }
        assert_eq!(
            d.elements().resolve_arrow(a, b, anchors.0, anchors.1),
            (Point::new(172.0, 300.0), Point::new(172.0, 350.0))
        );
        if let Some(Element {
            kind: ElementKind::Shape { bounds, .. },
            ..
        }) = d.elements_mut().get_mut(b)
        {
            *bounds = Rect::new(102.0, 140.0, 242.0, 260.0);
        }
        let (start, end) = d.elements().resolve_arrow(a, b, anchors.0, anchors.1);
        assert_eq!(start, end);
        assert!(start.x.is_finite() && start.y.is_finite());
    }
}
