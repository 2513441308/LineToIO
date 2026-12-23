//! 文档根类型。

use crate::{Element, ElementId, ElementStore, IdGen};

/// 一张图。克隆开销低，可作为撤销快照。
#[derive(Clone, Debug, Default)]
pub struct Document {
    elements: ElementStore,
    ids: IdGen,
}

impl Document {
    pub fn new() -> Self {
        Document {
            elements: ElementStore::new(),
            ids: IdGen::new(),
        }
    }

    pub fn elements(&self) -> &ElementStore {
        &self.elements
    }

    pub fn elements_mut(&mut self) -> &mut ElementStore {
        &mut self.elements
    }

    pub fn alloc_id(&mut self) -> ElementId {
        loop {
            let id = self.ids.alloc();
            if self.elements.get(id).is_none() {
                return id;
            }
        }
    }

    /// 载入已有元素后推进标识分配器，防止新元素复用文件里的编号。
    pub fn reserve_ids_above(&mut self, id: ElementId) {
        self.ids.ensure_above(id);
    }

    /// 删除元素，同时删除引用它的箭头（避免悬空引用）。
    pub fn delete(&mut self, id: ElementId) {
        if !self.can_delete(id) {
            return;
        }
        self.elements.remove(id);
        let orphaned: Vec<ElementId> = self
            .elements
            .iter()
            .filter_map(|e| match &e.kind {
                crate::ElementKind::Arrow { start, end, .. }
                    if start.binding() == Some(id) || end.binding() == Some(id) =>
                {
                    Some(e.id)
                }
                _ => None,
            })
            .collect();
        for arrow in orphaned {
            self.elements.remove(arrow);
        }
    }

    pub fn can_delete(&self, id: ElementId) -> bool {
        self.elements.get(id).is_some_and(|e| {
            !e.locked
                && (!e.is_shape()
                    || !self.elements.iter().any(|arrow| {
                        arrow.locked
                            && matches!(&arrow.kind, crate::ElementKind::Arrow { start, end, .. }
                        if start.binding() == Some(id) || end.binding() == Some(id))
                    }))
        })
    }

    /// 当前是否为空文档。
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    pub fn add(&mut self, element: Element) {
        self.elements.insert(element);
    }

    /// 生成下一个同类对象名称，例如 `矩形-1`、`矩形-2`；已有名称不会被改写。
    pub fn next_name(&self, type_name: &str) -> String {
        let prefix = format!("{type_name}-");
        let mut max = 0usize;
        for element in self.elements.iter() {
            if let Some(rest) = element.name.strip_prefix(&prefix)
                && let Ok(number) = rest.parse::<usize>()
            {
                max = max.max(number);
            }
        }
        format!("{prefix}{}", max + 1)
    }
}
