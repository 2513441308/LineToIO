//! 文档根类型。

use lineto_geom::{Point, Rect};

use crate::{ArrowEndpoint, Element, ElementId, ElementKind, ElementStore, IdGen};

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

enum IncidentArrow {
    Remove(ElementId),
    Detach(ElementId, ArrowEndpoint, ArrowEndpoint),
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

    /// External incident arrows cascade as before; a container's own children
    /// survive, with any attachment to the removed parent frozen in place.
    pub fn delete(&mut self, id: ElementId) {
        let Some(plan) = self.plan_delete(id) else {
            return;
        };
        for edit in plan {
            match edit {
                IncidentArrow::Remove(arrow) => {
                    self.elements.remove(arrow);
                }
                IncidentArrow::Detach(arrow, start, end) => {
                    if let Some(Element {
                        kind:
                            ElementKind::Arrow {
                                start: a, end: b, ..
                            },
                        ..
                    }) = self.elements.get_mut(arrow)
                    {
                        (*a, *b) = (start, end);
                    }
                    self.elements.clear_shared_arrow_start(arrow);
                }
            }
        }
        self.elements.remove(id);
    }

    pub fn can_delete(&self, id: ElementId) -> bool {
        self.plan_delete(id).is_some()
    }

    fn plan_delete(&self, id: ElementId) -> Option<Vec<IncidentArrow>> {
        let store = self.elements();
        let element = store.get(id)?;
        if store.is_locked(id)
            || store
                .children_of(id)
                .any(|child| store.container_of(child) == Some(id) && store.is_locked(child))
        {
            return None;
        }
        store
            .arrows_bound_to(id)
            .map(|arrow| {
                if element.is_shape() && store.is_locked(arrow) {
                    return None;
                }
                let mut parent = store.container_of(arrow);
                while let Some(parent_id) = parent {
                    if parent_id == id {
                        let ElementKind::Arrow {
                            mut start, mut end, ..
                        } = store.get(arrow)?.kind
                        else {
                            return None;
                        };
                        let route = store.arrow_route_for(arrow, start, end)?;
                        if start.binding() == Some(id) {
                            start = ArrowEndpoint::Free(*route.first()?);
                        } else if store.arrow_start_is_shared(arrow)
                            && let Some(source) = start.binding()
                        {
                            start = store.fixed_endpoint_at(source, *route.first()?)?;
                        }
                        if end.binding() == Some(id) {
                            end = ArrowEndpoint::Free(*route.last()?);
                        }
                        return store
                            .valid_arrow_structure(start, end)
                            .then_some(IncidentArrow::Detach(arrow, start, end));
                    }
                    parent = store.container_of(parent_id);
                }
                Some(IncidentArrow::Remove(arrow))
            })
            .collect()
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
