//! 实体存储。
//!
//! 参照 CADCraft 的 copy-on-write 设计：元素按绘制顺序分块存放，克隆只复制指针。
//! v0.1 元素数量在千级，先采用 `Vec<Element>` 的简单实现，接口保持不变；
//! 后续需要更大画布时再替换为分块存储，调用方不受影响。

use std::collections::{HashMap, HashSet};

use crate::{ArrowEndpoint, Element, ElementId, ElementKind};

/// 按绘制顺序保存的元素集合。
#[derive(Clone, Debug, Default)]
pub struct ElementStore {
    items: Vec<Element>,
    index: HashMap<ElementId, usize>,
    /// 共享起点的运行时成员关系，只用于当前文档会话，不写入 `.lto`。
    shared_start_arrows: HashSet<ElementId>,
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
        let id = element.id;
        if let Some(&i) = self.index.get(&id) {
            self.items[i] = element;
        } else {
            let i = self.items.len();
            self.index.insert(id, i);
            self.items.push(element);
        }
        // 新写入或替换的元素必须重新通过显式登记才能成为共享成员。
        self.shared_start_arrows.remove(&id);
        self.retain_valid_shared_members();
    }

    /// 将箭头登记为共享起点组成员。只有以 `Fixed` 为起点且源形状存在的箭头可以登记。
    pub fn mark_shared_arrow_start(&mut self, id: ElementId) {
        if self.shared_member_is_valid(id) {
            self.shared_start_arrows.insert(id);
        } else {
            self.shared_start_arrows.remove(&id);
        }
    }

    /// 取消某个箭头的共享起点身份，例如用户主动拖动该箭头之后。
    pub fn clear_shared_arrow_start(&mut self, id: ElementId) {
        self.shared_start_arrows.remove(&id);
    }

    /// 查询当前文档会话中的运行时共享起点成员。
    pub fn arrow_start_is_shared(&self, id: ElementId) -> bool {
        self.shared_start_arrows.contains(&id) && self.shared_member_is_valid(id)
    }

    /// 成员必须仍是有效箭头，起点引用真实存在的 Shape。
    fn shared_member_is_valid(&self, id: ElementId) -> bool {
        let Some(element) = self.get(id) else {
            return false;
        };
        let ElementKind::Arrow {
            start: ArrowEndpoint::Fixed { target, .. },
            ..
        } = &element.kind
        else {
            return false;
        };
        matches!(
            self.get(*target).map(|source| &source.kind),
            Some(ElementKind::Shape { .. })
        )
    }

    /// 清掉因替换、删除源形状或历史外部修改留下的悬空成员。
    fn retain_valid_shared_members(&mut self) {
        if self.shared_start_arrows.is_empty() {
            return;
        }
        let stale: Vec<ElementId> = self
            .shared_start_arrows
            .iter()
            .copied()
            .filter(|&id| !self.shared_member_is_valid(id))
            .collect();
        for id in stale {
            self.shared_start_arrows.remove(&id);
        }
    }

    #[cfg(test)]
    fn shared_members_are_consistent(&self) -> bool {
        self.shared_start_arrows
            .iter()
            .all(|&id| self.shared_member_is_valid(id))
    }

    pub fn position(&self, id: ElementId) -> Option<usize> {
        self.index.get(&id).copied()
    }

    /// 调整绘制位置，只更新移动区间内的索引。
    pub fn move_to(&mut self, id: ElementId, to: usize) {
        let Some(from) = self.position(id) else {
            return;
        };
        if to >= self.len() || from == to {
            return;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        for index in from.min(to)..=from.max(to) {
            self.index.insert(self.items[index].id, index);
        }
    }

    pub fn remove(&mut self, id: ElementId) -> Option<Element> {
        let i = self.index.remove(&id)?;
        let removed = self.items.remove(i);
        self.shared_start_arrows.remove(&id);
        // 重新建立被移除位置之后的索引。
        for (offset, element) in self.items[i..].iter().enumerate() {
            self.index.insert(element.id, i + offset);
        }
        self.retain_valid_shared_members();
        Some(removed)
    }

    /// 单个元素的实际可见包围盒（含箭头绕行段）。
    pub fn visible_bounds(&self, element: &Element) -> Option<lineto_geom::Rect> {
        match element.kind {
            crate::ElementKind::Arrow { start, end, .. } => self
                .arrow_route_for(element.id, start, end)?
                .into_iter()
                .map(|p| lineto_geom::Rect::from_points(p, p))
                .reduce(lineto_geom::Rect::union),
            _ => Some(element.bounds()),
        }
    }

    /// 所有元素的包围盒，空集合返回 `None`。
    pub fn bounds(&self) -> Option<lineto_geom::Rect> {
        let mut bounds = self
            .items
            .iter()
            .filter_map(|element| self.visible_bounds(element));
        let first = bounds.next()?;
        Some(bounds.fold(first, |acc, rect| acc.union(rect)))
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
                    name: String::new(),
                    kind: ElementKind::Shape {
                        kind: ShapeKind::Rect,
                        bounds: Rect::new(x, 100.0, x + 140.0, 164.0),
                        text: String::new(),
                        text_runs: Vec::new(),
                    },
                    style: Style::default(),
                    locked: false,
                    z: 0,
                });
            }
            let arrow = doc.alloc_id();
            doc.add(Element {
                id: arrow,
                name: String::new(),
                kind: ElementKind::Arrow {
                    start: crate::ArrowEndpoint::Bound(a),
                    end: crate::ArrowEndpoint::Bound(b),
                    label: String::new(),
                },
                style: Style::default(),
                locked: false,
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
                name: String::new(),
                kind: ElementKind::Shape {
                    kind,
                    bounds,
                    text: String::new(),
                    text_runs: Vec::new(),
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
        }
        let resolved = |store: &ElementStore, a, b| {
            store
                .arrow_points(
                    crate::ArrowEndpoint::Bound(a),
                    crate::ArrowEndpoint::Bound(b),
                )
                .unwrap_or((
                    Point::new(f64::NAN, f64::NAN),
                    Point::new(f64::NAN, f64::NAN),
                ))
        };
        assert_eq!(
            resolved(d.elements(), a, b),
            (Point::new(172.0, 204.0), Point::new(172.0, 350.0))
        );
        assert_eq!(
            resolved(d.elements(), b, a),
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
            resolved(d.elements(), a, b),
            (Point::new(172.0, 300.0), Point::new(172.0, 350.0))
        );
        if let Some(Element {
            kind: ElementKind::Shape { bounds, .. },
            ..
        }) = d.elements_mut().get_mut(b)
        {
            *bounds = Rect::new(102.0, 140.0, 242.0, 260.0);
        }
        let (start, end) = resolved(d.elements(), a, b);
        assert_eq!(start, end);
        assert!(start.x.is_finite() && start.y.is_finite());
    }

    #[test]
    fn shared_member_metadata_is_cleaned_on_replace_remove_and_invalid_mark() {
        let mut doc = Document::new();
        let mut add_shape = |bounds: Rect| {
            let id = doc.alloc_id();
            doc.add(Element {
                id,
                name: String::new(),
                kind: ElementKind::Shape {
                    kind: ShapeKind::Rect,
                    bounds,
                    text: String::new(),
                    text_runs: Vec::new(),
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
            id
        };
        let source = add_shape(Rect::new(0.0, 0.0, 200.0, 100.0));
        let target = add_shape(Rect::new(400.0, 0.0, 500.0, 100.0));
        let fixed = ArrowEndpoint::Fixed {
            target: source,
            direction: Point::new(1.0, 0.0),
        };
        let mut arrows = Vec::new();
        for _ in 0..2 {
            let id = doc.alloc_id();
            doc.add(Element {
                id,
                name: String::new(),
                kind: ElementKind::Arrow {
                    start: fixed,
                    end: ArrowEndpoint::Bound(target),
                    label: String::new(),
                },
                style: Style::default(),
                locked: false,
                z: 0,
            });
            doc.elements_mut().mark_shared_arrow_start(id);
            arrows.push(id);
        }
        assert!(doc.elements().shared_members_are_consistent());
        assert!(doc.elements().arrow_start_is_shared(arrows[0]));
        assert!(doc.elements().arrow_start_is_shared(arrows[1]));

        // 用普通 Fixed 箭头替换同编号元素时，旧共享登记必须清除。
        doc.add(Element {
            id: arrows[1],
            name: String::new(),
            kind: ElementKind::Arrow {
                start: ArrowEndpoint::Fixed {
                    target: source,
                    direction: Point::new(0.0, 1.0),
                },
                end: ArrowEndpoint::Bound(target),
                label: String::new(),
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        assert!(!doc.elements().arrow_start_is_shared(arrows[1]));
        assert!(doc.elements().arrow_start_is_shared(arrows[0]));
        assert!(doc.elements().shared_members_are_consistent());

        // 直接删除源形状时，引用它的运行时成员不能残留。
        doc.elements_mut().mark_shared_arrow_start(arrows[1]);
        assert!(doc.elements().shared_members_are_consistent());
        assert!(doc.elements_mut().remove(source).is_some());
        assert!(!doc.elements().arrow_start_is_shared(arrows[0]));
        assert!(!doc.elements().arrow_start_is_shared(arrows[1]));
        assert!(doc.elements().shared_members_are_consistent());

        // 源形状不存在时再次登记也必须被拒绝，不能留下悬空成员。
        doc.elements_mut().mark_shared_arrow_start(arrows[0]);
        assert!(!doc.elements().arrow_start_is_shared(arrows[0]));
        assert!(doc.elements().shared_members_are_consistent());
    }
}
