//! 编辑会话：持有文档、选择状态与历史。

use lineto_doc::{Document, ElementId};

use crate::{Command, History};

/// 当前选中的元素集合。
#[derive(Clone, Debug, Default)]
pub struct Selection {
    ids: Vec<ElementId>,
}

impl Selection {
    pub fn ids(&self) -> &[ElementId] {
        &self.ids
    }

    pub fn contains(&self, id: ElementId) -> bool {
        self.ids.contains(&id)
    }

    pub fn set(&mut self, ids: Vec<ElementId>) {
        self.ids = ids;
    }

    pub fn clear(&mut self) {
        self.ids.clear();
    }
}

/// 一次编辑会话。
#[derive(Debug)]
pub struct Session {
    doc: Document,
    history: History,
    selection: Selection,
}

impl Default for Session {
    fn default() -> Self {
        Session::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Session {
            doc: Document::new(),
            history: History::new(crate::history::DEFAULT_LIMIT),
            selection: Selection::default(),
        }
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn selection_mut(&mut self) -> &mut Selection {
        &mut self.selection
    }

    pub fn history(&self) -> &History {
        &self.history
    }

    /// 执行命令。修改文档前自动记录快照。
    pub fn execute(&mut self, command: Command) {
        self.history.record(self.doc.clone());
        match command {
            Command::AddShape {
                kind,
                bounds,
                style,
            } => {
                let id = self.doc.alloc_id();
                let element = lineto_doc::Element {
                    id,
                    kind: lineto_doc::ElementKind::Shape {
                        kind,
                        bounds,
                        text: String::new(),
                    },
                    style,
                    z: 0,
                };
                self.doc.add(element);
                self.selection.set(vec![id]);
            }
            Command::SetText { id, text } => {
                if let Some(element) = self.doc.elements_mut().get_mut(id)
                    && let lineto_doc::ElementKind::Shape { text: existing, .. } = &mut element.kind
                {
                    *existing = text;
                }
            }
            Command::Connect { from, to } => {
                let id = self.doc.alloc_id();
                let element = lineto_doc::Element {
                    id,
                    kind: lineto_doc::ElementKind::Arrow {
                        from,
                        to,
                        from_anchor: lineto_geom::Point::new(1.0, 0.5),
                        to_anchor: lineto_geom::Point::new(0.0, 0.5),
                        label: String::new(),
                    },
                    style: lineto_doc::Style::default(),
                    z: 0,
                };
                self.doc.add(element);
            }
            Command::Delete { ids } => {
                for id in ids {
                    self.doc.delete(id);
                }
                self.selection.clear();
            }
            Command::Translate { ids, dx, dy } => {
                for id in ids {
                    if let Some(element) = self.doc.elements_mut().get_mut(id)
                        && let lineto_doc::ElementKind::Shape { bounds, .. } = &mut element.kind
                    {
                        bounds.min_x += dx;
                        bounds.max_x += dx;
                        bounds.min_y += dy;
                        bounds.max_y += dy;
                    }
                }
            }
        }
    }

    pub fn undo(&mut self) {
        if let Some(previous) = self.history.undo(&self.doc) {
            self.doc = previous;
            self.selection.clear();
        }
    }

    pub fn redo(&mut self) {
        if let Some(next) = self.history.redo(&self.doc) {
            self.doc = next;
            self.selection.clear();
        }
    }
}
