//! 文档根类型。

use lineto_geom::{Point, Rect};

use crate::{Element, ElementId, ElementStore, IdGen};

/// A square grid, expressed in document units, not screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DocumentGrid {
    pub origin: Point,
    pub spacing: f64,
}

/// Formal document overrides. `None` preserves the inherited canvas behavior;
/// an explicit transparent background is distinct from no override.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DocumentSettings {
    pub page: Option<Rect>,
    pub background: Option<[u8; 4]>,
    pub grid: Option<DocumentGrid>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentSettingsError {
    InvalidPage,
    InvalidGrid,
}

/// 一张图。克隆开销低，可作为撤销快照。
#[derive(Clone, Debug, Default)]
pub struct Document {
    elements: ElementStore,
    ids: IdGen,
    settings: DocumentSettings,
}

impl Document {
    pub fn new() -> Self {
        Document {
            elements: ElementStore::new(),
            ids: IdGen::new(),
            settings: DocumentSettings::default(),
        }
    }

    pub fn settings(&self) -> DocumentSettings {
        self.settings
    }

    /// Validates the entire update before writing. Returns whether content changed.
    pub fn set_settings(
        &mut self,
        settings: DocumentSettings,
    ) -> Result<bool, DocumentSettingsError> {
        if let Some(page) = settings.page
            && ![page.width(), page.height()]
                .into_iter()
                .all(|n| n.is_finite() && n > 0.0)
        {
            return Err(DocumentSettingsError::InvalidPage);
        }
        if let Some(grid) = settings.grid
            && (!grid.origin.x.is_finite()
                || !grid.origin.y.is_finite()
                || !grid.spacing.is_finite()
                || grid.spacing <= 0.0)
        {
            return Err(DocumentSettingsError::InvalidGrid);
        }
        let changed = self.settings != settings;
        self.settings = settings;
        Ok(changed)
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
        let orphaned: Vec<_> = self.elements.arrows_bound_to(id).collect();
        self.elements.remove(id);
        for arrow in orphaned {
            self.elements.remove(arrow);
        }
    }

    pub fn can_delete(&self, id: ElementId) -> bool {
        self.elements.get(id).is_some_and(|e| {
            !e.locked
                && (!e.is_shape()
                    || !self.elements.arrows_bound_to(id).any(|arrow| {
                        self.elements
                            .get(arrow)
                            .is_some_and(|element| element.locked)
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
