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
        let mut iter = self.items.iter();
        let first = iter.next()?.bounds();
        Some(iter.fold(first, |acc, e| acc.union(e.bounds())))
    }

    /// 解析箭头两端当前的实际坐标（形状锚点会随形状移动）。
    pub fn resolve_arrow(
        &self,
        from: ElementId,
        to: ElementId,
        from_anchor: lineto_geom::Point,
        to_anchor: lineto_geom::Point,
    ) -> (lineto_geom::Point, lineto_geom::Point) {
        let start = self
            .get(from)
            .map(|e| anchor_point(e.bounds(), from_anchor))
            .unwrap_or(from_anchor);
        let end = self
            .get(to)
            .map(|e| anchor_point(e.bounds(), to_anchor))
            .unwrap_or(to_anchor);
        (start, end)
    }
}

/// 把 0..1 的相对锚点换算成包围盒上的绝对坐标。
fn anchor_point(bounds: lineto_geom::Rect, anchor: lineto_geom::Point) -> lineto_geom::Point {
    lineto_geom::Point::new(
        bounds.min_x + bounds.width() * anchor.x,
        bounds.min_y + bounds.height() * anchor.y,
    )
}
