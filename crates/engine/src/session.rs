//! 编辑会话：持有文档、选择状态与历史。

use lineto_doc::{ArrowEndpoint, Document, ElementId};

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
    translation: Option<Translation>,
}

#[derive(Debug)]
struct Translation {
    id: ElementId,
    recorded: bool,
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
            translation: None,
        }
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    /// 用打开的文件替换当前文档。历史与选择一并清空：
    /// 上一个文件的撤销记录不该跨文件生效。
    pub fn load(&mut self, doc: Document) {
        self.end_translation();
        self.doc = doc;
        self.history = History::new(crate::history::DEFAULT_LIMIT);
        self.selection.clear();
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

    /// 开始单个形状的拖动。首次有效位移才记录快照；未移动不影响重做。
    /// 随后的同一形状 Translate 合并为一步，其他命令自动结束合并。
    pub fn begin_translation(&mut self, id: ElementId) {
        self.translation = self
            .doc
            .elements()
            .get(id)
            .filter(|e| {
                matches!(
                    e.kind,
                    lineto_doc::ElementKind::Shape { .. }
                        | lineto_doc::ElementKind::Text { .. }
                        | lineto_doc::ElementKind::Arrow {
                            start: ArrowEndpoint::Free(_),
                            ..
                        }
                        | lineto_doc::ElementKind::Arrow {
                            end: ArrowEndpoint::Free(_),
                            ..
                        }
                )
            })
            .map(|_| Translation {
                id,
                recorded: false,
            });
    }

    /// 结束拖动，保留当前位置；后续位移作为独立操作记录。
    pub fn end_translation(&mut self) {
        self.translation = None;
    }

    /// 执行命令。有效修改前自动记录快照；拖动中的位移共享首次快照。
    pub fn execute(&mut self, command: Command) {
        let grouped = matches!((&self.translation, &command),
            (Some(translation), Command::Translate { ids, .. }) if ids.as_slice() == [translation.id]);
        if !grouped {
            self.end_translation();
        }
        if let Command::TranslateShapeAndSnap {
            shape_id,
            dx,
            dy,
            snap_threshold,
        } = &command
        {
            self.execute_translate_shape_and_snap(*shape_id, *dx, *dy, *snap_threshold);
            return;
        }
        if !self.changes_document(&command) {
            return;
        }
        if !self
            .translation
            .as_ref()
            .is_some_and(|translation| translation.recorded)
        {
            self.history.record(self.doc.clone());
            if let Some(translation) = &mut self.translation {
                translation.recorded = true;
            }
        }
        match command {
            Command::AddShape {
                kind,
                bounds,
                style,
            } => {
                let id = self.doc.alloc_id();
                let type_name = lineto_doc::Element {
                    id,
                    name: String::new(),
                    kind: lineto_doc::ElementKind::Shape {
                        kind,
                        bounds,
                        text: String::new(),
                        text_runs: Vec::new(),
                    },
                    style: style.clone(),
                    z: 0,
                }
                .type_name();
                let name = self.doc.next_name(type_name);
                let element = lineto_doc::Element {
                    id,
                    name,
                    kind: lineto_doc::ElementKind::Shape {
                        kind,
                        bounds,
                        text: String::new(),
                        text_runs: Vec::new(),
                    },
                    style,
                    z: 0,
                };
                self.doc.add(element);
                self.selection.set(vec![id]);
            }
            Command::AddText {
                bounds,
                text,
                text_runs,
                style,
            } => {
                let id = self.doc.alloc_id();
                let name = self.doc.next_name("文字");
                self.doc.add(lineto_doc::Element {
                    id,
                    name,
                    kind: lineto_doc::ElementKind::Text {
                        bounds,
                        text,
                        text_runs,
                    },
                    style,
                    z: 0,
                });
                self.selection.set(vec![id]);
            }
            Command::Resize { id, bounds } => {
                if let Some(element) = self.doc.elements_mut().get_mut(id)
                    && let lineto_doc::ElementKind::Shape {
                        bounds: existing, ..
                    } = &mut element.kind
                {
                    *existing = bounds;
                }
            }
            Command::SetStyle { id, style } => {
                if let Some(element) = self.doc.elements_mut().get_mut(id) {
                    element.style = style;
                }
            }
            Command::EditText {
                id,
                text,
                text_runs,
                style,
            } => {
                if let Some(element) = self.doc.elements_mut().get_mut(id)
                    && let lineto_doc::ElementKind::Shape { text: existing, .. }
                    | lineto_doc::ElementKind::Text { text: existing, .. } = &mut element.kind
                {
                    *existing = text;
                    if let Some(runs) = element.kind.text_runs_mut() {
                        *runs = text_runs;
                    }
                    element.style = style;
                }
            }
            Command::SetText { id, text } => {
                if let Some(element) = self.doc.elements_mut().get_mut(id)
                    && let lineto_doc::ElementKind::Shape { text: existing, .. }
                    | lineto_doc::ElementKind::Text { text: existing, .. } = &mut element.kind
                {
                    *existing = text;
                }
            }
            Command::Connect { from, to, style } => self.add_arrow(
                ArrowEndpoint::Bound(from),
                ArrowEndpoint::Bound(to),
                style,
                false,
            ),
            Command::AddArrow { start, end, style } => self.add_arrow(start, end, style, true),
            Command::SetArrowEndpoints { id, start, end } => {
                if let Some(element) = self.doc.elements_mut().get_mut(id)
                    && let lineto_doc::ElementKind::Arrow {
                        start: a, end: b, ..
                    } = &mut element.kind
                {
                    *a = start;
                    *b = end;
                }
            }
            Command::Delete { ids } => {
                for id in ids {
                    self.doc.delete(id);
                }
                self.selection.clear();
            }
            Command::Translate { ids, dx, dy } => {
                for id in ids {
                    if let Some(element) = self.doc.elements_mut().get_mut(id) {
                        match &mut element.kind {
                            lineto_doc::ElementKind::Shape { bounds, .. }
                            | lineto_doc::ElementKind::Text { bounds, .. } => {
                                bounds.min_x += dx;
                                bounds.max_x += dx;
                                bounds.min_y += dy;
                                bounds.max_y += dy;
                            }
                            lineto_doc::ElementKind::Arrow { start, end, .. } => {
                                *start = start.translated(dx, dy);
                                *end = end.translated(dx, dy);
                            }
                        }
                    }
                }
            }
            Command::Paste { elements, dx, dy } => self.paste(&elements, dx, dy),
            Command::TranslateShapeAndSnap { .. } => {}
        }
    }

    /// 复合命令专用路径：校验、规划、临时文档应用、最终校验全部通过后一次记录并替换。
    fn execute_translate_shape_and_snap(
        &mut self,
        shape_id: ElementId,
        dx: f64,
        dy: f64,
        snap_threshold: f64,
    ) {
        if !dx.is_finite() || !dy.is_finite() || !snap_threshold.is_finite() || snap_threshold < 0.0
        {
            return;
        }
        let Some(original_bounds) =
            self.doc
                .elements()
                .get(shape_id)
                .and_then(|element| match &element.kind {
                    lineto_doc::ElementKind::Shape { bounds, .. } => Some(*bounds),
                    _ => None,
                })
        else {
            return;
        };
        let final_bounds = offset_rect(original_bounds, dx, dy);
        if final_bounds == original_bounds {
            return;
        }
        let Some(plan) =
            crate::snap::plan_reverse_snap(&self.doc, shape_id, final_bounds, snap_threshold)
        else {
            return;
        };
        let mut final_doc = self.doc.clone();
        let Some(element) = final_doc.elements_mut().get_mut(shape_id) else {
            return;
        };
        let lineto_doc::ElementKind::Shape { bounds, .. } = &mut element.kind else {
            return;
        };
        *bounds = final_bounds;
        if !crate::snap::apply_plan(&mut final_doc, &plan) {
            return;
        }
        let affected = plan.affected_arrows();
        if !crate::snap::validate_affected_arrows(&final_doc, &affected) {
            return;
        }
        self.history.record(self.doc.clone());
        self.doc = final_doc;
    }

    fn add_arrow(
        &mut self,
        start: ArrowEndpoint,
        end: ArrowEndpoint,
        style: lineto_doc::Style,
        select: bool,
    ) {
        let id = self.doc.alloc_id();
        let name = self.doc.next_name("箭头");
        self.doc.add(lineto_doc::Element {
            id,
            name,
            kind: lineto_doc::ElementKind::Arrow {
                start,
                end,
                label: String::new(),
            },
            style,
            z: 0,
        });
        if select {
            self.selection.set(vec![id]);
        }
    }

    /// 只有真正改变文档的命令才能消耗历史、使重做失效。
    fn changes_document(&self, command: &Command) -> bool {
        use lineto_doc::ElementKind;
        match command {
            Command::AddShape { .. } => true,
            Command::AddText { bounds, text, .. } => {
                !text.trim().is_empty()
                    && [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y]
                        .iter()
                        .all(|v| v.is_finite())
                    && bounds.width() > 0.0
                    && bounds.height() > 0.0
            }
            Command::Resize { id, bounds } => {
                [bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y]
                    .iter()
                    .all(|v| v.is_finite())
                    && bounds.width() >= 32.0
                    && bounds.height() >= 32.0
                    && matches!(self.doc.elements().get(*id).map(|e|&e.kind), Some(ElementKind::Shape{bounds:old,..}) if old != bounds)
            }
            Command::SetStyle { id, style } => self
                .doc
                .elements()
                .get(*id)
                .is_some_and(|e| e.style != *style),
            Command::AddArrow{start,end,..}=>self.doc.elements().valid_arrow(*start,*end),
            Command::SetArrowEndpoints{id,start,end}=>self.doc.elements().valid_arrow(*start,*end)&&matches!(self.doc.elements().get(*id).map(|e|&e.kind),Some(ElementKind::Arrow{start:a,end:b,..}) if a!=start||b!=end),
            Command::Connect { from, to, .. } => {
                from != to
                    && [from, to]
                        .into_iter()
                        .all(|id| self.doc.elements().get(*id).is_some_and(|e| e.is_shape()))
            }
            Command::EditText {
                id,
                text,
                text_runs,
                style,
            } => self.doc.elements().get(*id).is_some_and(|e|
                matches!(&e.kind,ElementKind::Shape{text:existing,text_runs:runs,..}|ElementKind::Text{text:existing,text_runs:runs,..}
                    if existing != text || runs != text_runs || e.style != *style)),
            Command::SetText { id, text } => matches!(
                self.doc.elements().get(*id).map(|e| &e.kind),
                Some(ElementKind::Shape { text: existing, .. } | ElementKind::Text {text:existing,..}) if existing != text
            ),
            Command::Delete { ids } => ids.iter().any(|id| self.doc.elements().get(*id).is_some()),
            Command::Translate{ids,dx,dy}=>dx.is_finite()&&dy.is_finite()&&ids.iter().any(|id|{
                match self.doc.elements().get(*id).map(|e|&e.kind){
                    Some(ElementKind::Shape{bounds,..}|ElementKind::Text{bounds,..})=>bounds.min_x+dx!=bounds.min_x||bounds.min_y+dy!=bounds.min_y||bounds.max_x+dx!=bounds.max_x||bounds.max_y+dy!=bounds.max_y,
                    Some(ElementKind::Arrow{start,end,..})=>start.translated(*dx,*dy)!=*start||end.translated(*dx,*dy)!=*end,
                    None=>false,
                }
            }),
            Command::Paste{elements,dx,dy}=>!elements.is_empty()&&dx.is_finite()&&dy.is_finite(),
            Command::TranslateShapeAndSnap { .. } => false,
        }
    }

    /// 粘贴：为每个元素分配新标识，按映射重绑箭头，再整体偏移。
    ///
    /// 绑定在粘贴集合内的箭头改指向新元素；绑定在集合外的端点先按原位置
    /// 解析成自由坐标，再一起平移，避免产生悬空引用。
    fn paste(&mut self, elements: &[lineto_doc::Element], dx: f64, dy: f64) {
        use std::collections::HashMap;
        // 先一次性分配新标识，建立旧→新映射，箭头绑定才能改指向。
        let mut remap: HashMap<ElementId, ElementId> = HashMap::new();
        for element in elements {
            remap.insert(element.id, self.doc.alloc_id());
        }
        let mut pasted = Vec::with_capacity(elements.len());
        for element in elements {
            let Some(&new_id) = remap.get(&element.id) else {
                continue;
            };
            let kind = match &element.kind {
                lineto_doc::ElementKind::Shape {
                    kind,
                    bounds,
                    text,
                    text_runs,
                } => lineto_doc::ElementKind::Shape {
                    kind: *kind,
                    bounds: offset_rect(*bounds, dx, dy),
                    text: text.clone(),
                    text_runs: text_runs.clone(),
                },
                lineto_doc::ElementKind::Text {
                    bounds,
                    text,
                    text_runs,
                } => lineto_doc::ElementKind::Text {
                    bounds: offset_rect(*bounds, dx, dy),
                    text: text.clone(),
                    text_runs: text_runs.clone(),
                },
                lineto_doc::ElementKind::Arrow { start, end, label } => {
                    // 集合内的绑定改指向新元素；集合外的先解析成当前位置。
                    let rebind = |endpoint: ArrowEndpoint| match endpoint {
                        ArrowEndpoint::Bound(old) => match remap.get(&old) {
                            Some(&new) => ArrowEndpoint::Bound(new),
                            None => ArrowEndpoint::Free(self.endpoint_position(old)),
                        },
                        free => free,
                    };
                    lineto_doc::ElementKind::Arrow {
                        start: rebind(*start).translated(dx, dy),
                        end: rebind(*end).translated(dx, dy),
                        label: label.clone(),
                    }
                }
            };
            pasted.push(lineto_doc::Element {
                id: new_id,
                name: String::new(),
                kind,
                style: element.style.clone(),
                z: 0,
            });
        }
        let ids: Vec<ElementId> = pasted.iter().map(|e| e.id).collect();
        for element in pasted {
            let name = self.doc.next_name(element.type_name());
            let mut element = element;
            element.name = name;
            self.doc.add(element);
        }
        self.selection.set(ids);
    }

    /// 某元素中心的当前坐标，用于把断开的箭头端点变成自由坐标。
    fn endpoint_position(&self, id: ElementId) -> lineto_geom::Point {
        self.doc
            .elements()
            .get(id)
            .map_or(lineto_geom::Point::new(0.0, 0.0), |e| e.bounds().center())
    }

    pub fn undo(&mut self) {
        self.end_translation();
        if let Some(previous) = self.history.undo(&self.doc) {
            self.doc = previous;
            self.selection.clear();
        }
    }

    pub fn redo(&mut self) {
        self.end_translation();
        if let Some(next) = self.history.redo(&self.doc) {
            self.doc = next;
            self.selection.clear();
        }
    }
}

/// 把矩形整体平移给定距离。
fn offset_rect(bounds: lineto_geom::Rect, dx: f64, dy: f64) -> lineto_geom::Rect {
    lineto_geom::Rect::new(
        bounds.min_x + dx,
        bounds.min_y + dy,
        bounds.max_x + dx,
        bounds.max_y + dy,
    )
}

#[cfg(test)]
// 测试里失败就该立刻中断，允许 expect/panic；生产代码仍然禁止。
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use lineto_doc::{ElementKind, ShapeKind, Style};
    use lineto_geom::Rect;

    fn add_shape(session: &mut Session, x: f64) -> ElementId {
        session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(x, 100.0, x + 140.0, 164.0),
            style: Style::default(),
        });
        session.selection().ids()[0]
    }

    #[test]
    fn created_objects_get_stable_type_numbered_names() {
        let mut session = Session::new();
        let first = add_shape(&mut session, 100.0);
        let second = add_shape(&mut session, 300.0);
        assert_eq!(
            session.doc().elements().get(first).map(|e| e.name.as_str()),
            Some("矩形-1")
        );
        assert_eq!(
            session
                .doc()
                .elements()
                .get(second)
                .map(|e| e.name.as_str()),
            Some("矩形-2")
        );
        session.execute(Command::AddShape {
            kind: ShapeKind::Circle,
            bounds: Rect::new(500.0, 100.0, 620.0, 220.0),
            style: Style::default(),
        });
        let circle = session.selection().ids()[0];
        assert_eq!(
            session
                .doc()
                .elements()
                .get(circle)
                .map(|e| e.name.as_str()),
            Some("圆形-1")
        );
        let before: Vec<_> = session
            .doc()
            .elements()
            .iter()
            .map(|e| e.name.clone())
            .collect();
        session.undo();
        session.redo();
        let after: Vec<_> = session
            .doc()
            .elements()
            .iter()
            .map(|e| e.name.clone())
            .collect();
        assert_eq!(before, after);
    }

    #[test]
    fn paste_rebinds_internal_arrows_and_offsets_everything() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 100.0);
        let b = add_shape(&mut session, 400.0);
        session.execute(Command::Connect {
            from: a,
            to: b,
            style: Style::default(),
        });
        let original: Vec<lineto_doc::Element> = session.doc().elements().iter().cloned().collect();
        let count_before = session.doc().elements().len();

        session.execute(Command::Paste {
            elements: original.clone(),
            dx: 20.0,
            dy: 30.0,
        });

        assert_eq!(
            session.doc().elements().len(),
            count_before * 2,
            "应各复制一份"
        );
        assert_eq!(
            session.selection().ids().len(),
            count_before,
            "粘贴后应选中新元素"
        );
        // 新形状整体偏移，旧形状原地不动。
        let new_ids: Vec<ElementId> = session.selection().ids().to_vec();
        for id in &new_ids {
            assert!(session.doc().elements().get(*id).is_some());
            assert!(
                !original.iter().any(|e| e.id == *id),
                "新元素不能复用旧标识"
            );
        }
        // 粘贴出的箭头两端都指向新形状，而不是旧形状。
        let new_arrow = new_ids
            .iter()
            .filter_map(|id| session.doc().elements().get(*id))
            .find(|e| matches!(e.kind, ElementKind::Arrow { .. }))
            .expect("应复制出箭头");
        match &new_arrow.kind {
            ElementKind::Arrow { start, end, .. } => {
                for endpoint in [start, end] {
                    match endpoint {
                        ArrowEndpoint::Bound(id) => {
                            assert!(new_ids.contains(id), "箭头应绑定到粘贴集合内的新形状");
                        }
                        ArrowEndpoint::Free(_) => panic!("集合内绑定不应退化为自由端点"),
                    }
                }
            }
            _ => unreachable!(),
        }
        // 一次粘贴算一步历史。
        session.undo();
        assert_eq!(session.doc().elements().len(), count_before);
    }

    #[test]
    fn paste_arrow_bound_outside_selection_becomes_free_snapshot() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 100.0);
        let b = add_shape(&mut session, 400.0);
        session.execute(Command::Connect {
            from: a,
            to: b,
            style: Style::default(),
        });
        // 只复制箭头本身，两端都指向不在剪贴板里的形状。
        let arrow = session
            .doc()
            .elements()
            .iter()
            .find(|e| matches!(e.kind, ElementKind::Arrow { .. }))
            .cloned()
            .expect("箭头存在");
        session.execute(Command::Paste {
            elements: vec![arrow],
            dx: 0.0,
            dy: 0.0,
        });
        let pasted = session
            .doc()
            .elements()
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::Arrow { .. }))
            .count();
        assert_eq!(pasted, 2, "应多出第二条箭头");
        // 粘贴出的箭头不能留下指向旧形状的悬空绑定。
        let new_arrow = session
            .doc()
            .elements()
            .iter_rev()
            .find(|e| matches!(e.kind, ElementKind::Arrow { .. }))
            .expect("新箭头");
        match &new_arrow.kind {
            ElementKind::Arrow { start, end, .. } => {
                assert!(matches!(start, ArrowEndpoint::Free(_)));
                assert!(matches!(end, ArrowEndpoint::Free(_)));
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn connect_rejects_missing_self_and_arrow_endpoints_without_history() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 100.0);
        let b = add_shape(&mut session, 400.0);
        session.execute(Command::Connect {
            from: a,
            to: b,
            style: Style::default(),
        });
        let arrow = session.doc().elements().iter().last().map(|e| e.id);
        assert!(arrow.is_some());
        for (from, to) in [(a, a), (a, ElementId(999)), (ElementId(999), b)]
            .into_iter()
            .chain(arrow.into_iter().flat_map(|id| [(id, b), (a, id)]))
        {
            session.execute(Command::Connect {
                from,
                to,
                style: Style::default(),
            });
            assert_eq!(session.doc().elements().len(), 3);
        }
        session.undo();
        assert_eq!(session.doc().elements().len(), 2);
        assert!(session.history().can_redo());
        session.execute(Command::Connect {
            from: a,
            to: a,
            style: Style::default(),
        });
        assert!(session.history().can_redo());
        session.redo();
        assert_eq!(session.doc().elements().len(), 3);
        session.execute(Command::Delete { ids: vec![a] });
        assert_eq!(session.doc().elements().len(), 1);
        assert!(session.doc().elements().iter().all(|e| e.is_shape()));
    }

    #[test]
    fn no_op_commands_preserve_redo_and_do_not_add_undo_steps() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 100.0);
        session.execute(Command::Translate {
            ids: vec![a],
            dx: 10.0,
            dy: 0.0,
        });
        session.undo();
        for command in [
            Command::Translate {
                ids: vec![a],
                dx: 0.0,
                dy: 0.0,
            },
            Command::Translate {
                ids: vec![ElementId(999)],
                dx: 10.0,
                dy: 0.0,
            },
            Command::Translate {
                ids: vec![],
                dx: 10.0,
                dy: 0.0,
            },
            Command::SetText {
                id: a,
                text: String::new(),
            },
            Command::SetText {
                id: ElementId(999),
                text: "missing".into(),
            },
            Command::Delete {
                ids: vec![ElementId(999)],
            },
            Command::Delete { ids: vec![] },
        ] {
            session.execute(command);
            assert!(session.history().can_redo());
        }
        session.redo();
        assert!(matches!(session.doc().elements().get(a).map(|e| &e.kind),
            Some(ElementKind::Shape { bounds, .. }) if bounds.min_x == 110.0));
        session.undo();
        session.undo();
        assert!(session.doc().is_empty());
        assert!(!session.history().can_undo());
    }

    #[test]
    fn translation_gesture_is_one_undo_step_even_after_205_frames() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 100.0);
        session.begin_translation(a);
        for _ in 0..205 {
            session.execute(Command::Translate {
                ids: vec![a],
                dx: 1.0,
                dy: 0.0,
            });
        }
        session.end_translation();
        session.undo();
        assert!(matches!(session.doc().elements().get(a).map(|e| &e.kind),
            Some(ElementKind::Shape { bounds, .. }) if bounds.min_x == 100.0));
        session.redo();
        assert!(matches!(session.doc().elements().get(a).map(|e| &e.kind),
            Some(ElementKind::Shape { bounds, .. }) if bounds.min_x == 305.0));
        session.undo();
        session.undo();
        assert!(session.doc().is_empty());
    }

    #[test]
    fn separate_gestures_and_commands_have_separate_history() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 100.0);
        session.begin_translation(a);
        session.execute(Command::Translate {
            ids: vec![a],
            dx: 10.0,
            dy: 0.0,
        });
        session.end_translation();
        session.begin_translation(a);
        session.execute(Command::Translate {
            ids: vec![a],
            dx: 20.0,
            dy: 0.0,
        });
        // A different command must close an unfinished gesture too.
        session.execute(Command::SetText {
            id: a,
            text: "kept separate".into(),
        });
        session.execute(Command::Translate {
            ids: vec![a],
            dx: 30.0,
            dy: 0.0,
        });
        session.undo();
        assert!(matches!(session.doc().elements().get(a).map(|e| &e.kind),
            Some(ElementKind::Shape { bounds, text, .. }) if bounds.min_x == 130.0 && text == "kept separate"));
        session.undo();
        session.undo();
        assert!(matches!(session.doc().elements().get(a).map(|e| &e.kind),
            Some(ElementKind::Shape { bounds, text, .. }) if bounds.min_x == 110.0 && text.is_empty()));
        session.undo();
        assert!(matches!(session.doc().elements().get(a).map(|e| &e.kind),
            Some(ElementKind::Shape { bounds, .. }) if bounds.min_x == 100.0));
    }

    #[test]
    fn empty_translation_gesture_preserves_redo() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 100.0);
        session.execute(Command::Translate {
            ids: vec![a],
            dx: 10.0,
            dy: 0.0,
        });
        session.undo();
        session.begin_translation(a);
        session.execute(Command::Translate {
            ids: vec![a],
            dx: 0.0,
            dy: 0.0,
        });
        session.end_translation();
        assert!(session.history().can_redo());
    }
    #[test]
    fn style_change_is_targeted_undoable_and_no_op_preserves_redo() {
        let mut s = Session::new();
        let a = add_shape(&mut s, 100.0);
        let b = add_shape(&mut s, 400.0);
        let original = s.doc().elements().get(a).cloned();
        let style = lineto_doc::Style {
            fill: [200, 100, 50, 128],
            text_color: [0, 120, 20, 255],
            ..Default::default()
        };
        s.execute(Command::SetStyle {
            id: a,
            style: style.clone(),
        });
        assert_eq!(s.doc().elements().get(a).map(|e| &e.style), Some(&style));
        assert_eq!(
            s.doc().elements().get(b).map(|e| e.style.clone()),
            Some(Default::default())
        );
        assert_eq!(
            s.doc().elements().get(a).map(|e| &e.kind),
            original.as_ref().map(|e| &e.kind)
        );
        s.undo();
        s.execute(Command::SetStyle {
            id: a,
            style: Default::default(),
        });
        s.execute(Command::SetStyle {
            id: ElementId(999),
            style: style.clone(),
        });
        assert!(s.history().can_redo());
        s.redo();
        assert_eq!(s.doc().elements().get(a).map(|e| &e.style), Some(&style));
    }
    #[test]
    fn resize_validates_target_preserves_content_and_undo_redo() {
        let mut s = Session::new();
        let a = add_shape(&mut s, 100.0);
        let b = add_shape(&mut s, 400.0);
        s.execute(Command::SetText {
            id: a,
            text: "中文\n文本".into(),
        });
        let before = s.doc().elements().get(a).cloned();
        let other = s.doc().elements().get(b).cloned();
        let r = Rect::new(100.0, 100.0, 300.0, 230.0);
        s.execute(Command::Resize { id: a, bounds: r });
        assert_eq!(s.doc().elements().get(a).map(|e| e.bounds()), Some(r));
        assert_eq!(s.doc().elements().get(b).cloned(), other);
        assert!(
            matches!(s.doc().elements().get(a).map(|e| &e.kind),Some(ElementKind::Shape{text,..}) if text=="中文\n文本")
        );
        s.undo();
        assert_eq!(s.doc().elements().get(a).cloned(), before);
        for bounds in [
            before.as_ref().map(|e| e.bounds()).unwrap_or_default(),
            Rect::new(0.0, 0.0, f64::NAN, 50.0),
            Rect::new(0.0, 0.0, 1.0, 1.0),
        ] {
            s.execute(Command::Resize { id: a, bounds });
        }
        s.execute(Command::Resize {
            id: ElementId(999),
            bounds: r,
        });
        assert!(s.history().can_redo());
        s.redo();
        assert_eq!(s.doc().elements().get(a).map(|e| e.bounds()), Some(r));
    }
    #[test]
    fn text_commands_edit_move_delete_undo_and_reject_non_shapes_as_connectors() {
        let mut s = Session::new();
        let shape = add_shape(&mut s, 400.0);
        let b = Rect::new(10.0, 20.0, 170.0, 100.0);
        s.execute(Command::AddText {
            bounds: b,
            text: "中文 English\n第二行".into(),
            text_runs: Vec::new(),
            style: Style::default(),
        });
        let id = s.selection().ids()[0];
        assert_ne!(id, shape);
        s.execute(Command::SetText {
            id,
            text: "新内容\n保留".into(),
        });
        s.undo();
        assert!(
            matches!(s.doc().elements().get(id).map(|e|&e.kind),Some(ElementKind::Text{text,..}) if text=="中文 English\n第二行")
        );
        s.execute(Command::SetText {
            id,
            text: "中文 English\n第二行".into(),
        });
        s.execute(Command::AddText {
            bounds: b,
            text: "  ".into(),
            text_runs: Vec::new(),
            style: Style::default(),
        });
        s.execute(Command::Connect {
            from: id,
            to: shape,
            style: Style::default(),
        });
        assert_eq!(s.doc().elements().len(), 2);
        assert!(s.history().can_redo());
        s.redo();
        s.begin_translation(id);
        s.execute(Command::Translate {
            ids: vec![id],
            dx: 40.0,
            dy: 30.0,
        });
        s.end_translation();
        assert_eq!(
            s.doc().elements().get(id).map(|e| e.bounds()),
            Some(Rect::new(50.0, 50.0, 210.0, 130.0))
        );
        s.execute(Command::Delete { ids: vec![id] });
        s.undo();
        assert!(
            matches!(s.doc().elements().get(id).map(|e|&e.kind),Some(ElementKind::Text{text,..}) if text=="新内容\n保留")
        );
        s.undo();
        assert_eq!(s.doc().elements().get(id).map(|e| e.bounds()), Some(b));
        assert_eq!(
            s.doc().elements().get(shape).map(|e| e.bounds()),
            Some(Rect::new(400.0, 100.0, 540.0, 164.0))
        );
    }
    #[test]
    fn inline_edit_commits_text_and_font_style_as_one_undo_step() {
        use lineto_doc::FontFamily;
        let mut s = Session::new();
        let id = add_shape(&mut s, 100.0);
        let other = add_shape(&mut s, 400.0);
        let before = s.doc().elements().get(id).cloned();
        let style = Style {
            font_family: FontFamily::Song,
            font_size: 28.0,
            text_color: [160, 20, 40, 255],
            ..Default::default()
        };
        s.execute(Command::EditText {
            id,
            text: "中文\ncentered".into(),
            text_runs: Vec::new(),
            style: style.clone(),
        });
        assert_eq!(s.doc().elements().get(id).map(|e| &e.style), Some(&style));
        assert_eq!(
            s.doc().elements().get(other).map(|e| e.style.clone()),
            Some(Style::default())
        );
        s.undo();
        assert_eq!(s.doc().elements().get(id).cloned(), before);
        s.execute(Command::EditText {
            id,
            text: String::new(),
            text_runs: Vec::new(),
            style: Style::default(),
        });
        assert!(s.history().can_redo());
        s.redo();
        assert!(
            matches!(s.doc().elements().get(id).map(|e|&e.kind),Some(ElementKind::Shape{text,..}) if text=="中文\ncentered")
        );
    }
    #[test]
    fn invalid_arrow_edits_do_not_replace_endpoints_or_discard_redo() {
        use lineto_geom::Point;
        let mut session = Session::new();
        let shape = add_shape(&mut session, 100.0);
        let start = ArrowEndpoint::Free(Point::new(300.0, 130.0));
        let end = ArrowEndpoint::Bound(shape);
        let style = Style::default();
        session.execute(Command::AddArrow {
            start,
            end,
            style: style.clone(),
        });
        let arrow = session.selection().ids()[0];
        let detached = ArrowEndpoint::Free(Point::new(450.0, 200.0));
        session.execute(Command::SetArrowEndpoints {
            id: arrow,
            start,
            end: detached,
        });
        session.undo();
        for (a, b) in [
            (start, start),
            (end, end),
            (start, ArrowEndpoint::Bound(arrow)),
            (start, ArrowEndpoint::Bound(ElementId(999))),
            (start, ArrowEndpoint::Free(Point::new(f64::NAN, 1.0))),
        ] {
            session.execute(Command::AddArrow {
                start: a,
                end: b,
                style: style.clone(),
            });
            session.execute(Command::SetArrowEndpoints {
                id: arrow,
                start: a,
                end: b,
            });
            assert!(session.history().can_redo());
            assert_eq!(session.doc().elements().len(), 2);
            assert!(
                matches!(session.doc().elements().get(arrow).map(|e|&e.kind),Some(ElementKind::Arrow{start:a,end:b,..}) if *a==start&&*b==end)
            );
        }
        session.redo();
        assert!(
            matches!(session.doc().elements().get(arrow).map(|e|&e.kind),Some(ElementKind::Arrow{end,..}) if *end==detached)
        );
    }
}
