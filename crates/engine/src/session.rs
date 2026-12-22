//! 编辑会话：持有文档、选择状态与历史。

use lineto_doc::{ArrowEndpoint, Document, Element, ElementId, ElementKind, ShapeKind};
use lineto_log::{DocVersion, current_op, with_new_op};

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
    saved_revision: u64,
    document_generation: u64,
    /// 最近一次真正改变文档的命令或历史操作编号，供绘制入队等阶段引用。
    last_command_op: Option<u64>,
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
            saved_revision: 0,
            document_generation: 0,
            last_command_op: None,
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
        self.saved_revision = self.history.revision();
        self.document_generation += 1;
        self.selection.clear();
        self.last_command_op = None;
        let version = self.doc_version();
        tracing::event!(
            target: "engine",
            tracing::Level::INFO,
            event = "session.loaded",
            doc = version.packed()
        );
    }

    /// 当前文档版本：代数与修订号必须一起看。
    pub fn doc_version(&self) -> DocVersion {
        DocVersion::new(self.document_generation, self.history.revision())
    }

    /// 最近一次真正改变文档的命令、粘贴或历史操作编号。
    pub fn last_command_op(&self) -> Option<u64> {
        self.last_command_op
    }

    /// 会话替换文档后，旧画布手势不能再提交给同编号的对象。
    pub fn document_generation(&self) -> u64 {
        self.document_generation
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

    pub fn has_unsaved_changes(&self) -> bool {
        self.history.revision() != self.saved_revision
    }

    /// 必须在写盘成功后调用。撤销或重做到这一版会恢复已保存状态。
    pub fn mark_saved(&mut self) {
        self.saved_revision = self.history.revision();
        self.end_translation();
        let version = self.doc_version();
        tracing::event!(
            target: "engine",
            tracing::Level::INFO,
            event = "session.mark_saved",
            doc = version.packed()
        );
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
    ///
    /// 每次调用记录一条 `command.finished`：成功且修订号变化为 INFO，
    /// 合并拖动、无变化或拒绝为 DEBUG，拒绝原因使用固定原因码。
    pub fn execute(&mut self, command: Command) {
        if current_op().is_none() {
            with_new_op(|_| self.execute(command));
            return;
        }
        let before = self.doc_version();
        let name = command.name();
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
            let outcome =
                self.execute_translate_shape_and_snap(*shape_id, *dx, *dy, *snap_threshold);
            self.log_command(name, before, outcome);
            return;
        }
        if let Command::Paste { elements, dx, dy } = command {
            let outcome = self.paste(elements, dx, dy);
            self.log_command(name, before, outcome);
            return;
        }
        if let Err(reason) = self.classify(&command) {
            self.log_command(name, before, Err(reason));
            return;
        }
        let merged = self
            .translation
            .as_ref()
            .is_some_and(|translation| translation.recorded);
        if !merged {
            self.history.record(self.doc.clone());
            if let Some(translation) = &mut self.translation {
                translation.recorded = true;
            }
        } else {
            self.history.advance_revision();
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
            Command::MoveLayer { id, to } => self.doc.elements_mut().move_to(id, to),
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
            Command::Paste { .. } | Command::TranslateShapeAndSnap { .. } => {}
        }
        // 命令实际应用后再记录，保证事件时间顺序与文档变更一致。
        self.last_command_op = current_op();
        let after = self.doc_version();
        if merged {
            tracing::event!(
                target: "engine",
                tracing::Level::DEBUG,
                event = "command.finished",
                command = name,
                result = "applied",
                reason = "merged",
                doc_before = before.packed(),
                doc = after.packed()
            );
        } else {
            tracing::event!(
                target: "engine",
                tracing::Level::INFO,
                event = "command.finished",
                command = name,
                result = "applied",
                doc_before = before.packed(),
                doc = after.packed()
            );
        }
    }

    /// 复合命令专用路径：校验、规划、临时文档应用、最终校验全部通过后一次记录并替换。
    fn execute_translate_shape_and_snap(
        &mut self,
        shape_id: ElementId,
        dx: f64,
        dy: f64,
        snap_threshold: f64,
    ) -> Result<(), &'static str> {
        if !dx.is_finite() || !dy.is_finite() || !snap_threshold.is_finite() || snap_threshold < 0.0
        {
            return Err("invalid_parameters");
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
            return Err("missing_target");
        };
        let final_bounds = offset_rect(original_bounds, dx, dy);
        if final_bounds == original_bounds {
            return Err("unchanged");
        }
        let Some(plan) =
            crate::snap::plan_reverse_snap(&self.doc, shape_id, final_bounds, snap_threshold)
        else {
            return Err("invalid_plan");
        };
        let mut final_doc = self.doc.clone();
        let Some(element) = final_doc.elements_mut().get_mut(shape_id) else {
            return Err("missing_target");
        };
        let lineto_doc::ElementKind::Shape { bounds, .. } = &mut element.kind else {
            return Err("missing_target");
        };
        *bounds = final_bounds;
        if !crate::snap::apply_plan(&mut final_doc, &plan) {
            return Err("apply_failed");
        }
        let affected = plan.affected_arrows();
        if !crate::snap::validate_affected_arrows(&final_doc, &affected) {
            return Err("invalid_arrow");
        }
        self.history.record(self.doc.clone());
        self.doc = final_doc;
        Ok(())
    }

    fn log_command(
        &mut self,
        name: &'static str,
        before: DocVersion,
        outcome: Result<(), &'static str>,
    ) {
        let after = self.doc_version();
        match outcome {
            Ok(()) => {
                self.last_command_op = current_op();
                tracing::event!(
                    target: "engine",
                    tracing::Level::INFO,
                    event = "command.finished",
                    command = name,
                    result = "applied",
                    doc_before = before.packed(),
                    doc = after.packed()
                )
            }
            Err(reason) => tracing::event!(
                target: "engine",
                tracing::Level::DEBUG,
                event = "command.finished",
                command = name,
                result = "rejected",
                reason = reason,
                doc_before = before.packed(),
                doc = after.packed()
            ),
        }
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
    /// 拒绝时返回固定原因码：同值、无目标、类型不符、几何/参数无效或非法箭头。
    fn classify(&self, command: &Command) -> Result<(), &'static str> {
        use lineto_doc::ElementKind;
        match command {
            Command::AddShape { .. } => Ok(()),
            Command::AddText { bounds, text, .. } => {
                if text.trim().is_empty() {
                    return Err("empty_text");
                }
                if ![bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y]
                    .iter()
                    .all(|v| v.is_finite())
                    || bounds.width() <= 0.0
                    || bounds.height() <= 0.0
                {
                    return Err("invalid_geometry");
                }
                Ok(())
            }
            Command::Resize { id, bounds } => {
                if ![bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y]
                    .iter()
                    .all(|v| v.is_finite())
                    || bounds.width() < ShapeKind::MIN_INTERACTIVE_SIZE
                    || bounds.height() < ShapeKind::MIN_INTERACTIVE_SIZE
                {
                    return Err("invalid_geometry");
                }
                match self.doc.elements().get(*id).map(|e| &e.kind) {
                    None => Err("missing_target"),
                    Some(ElementKind::Shape { bounds: old, .. }) if old == bounds => {
                        Err("unchanged")
                    }
                    Some(ElementKind::Shape { .. }) => Ok(()),
                    Some(_) => Err("wrong_kind"),
                }
            }
            Command::MoveLayer { id, to } => match self.doc.elements().position(*id) {
                None => Err("missing_target"),
                Some(from) if from == *to => Err("unchanged"),
                Some(_) if *to >= self.doc.elements().len() => Err("invalid_layer"),
                Some(_) => Ok(()),
            },
            Command::SetStyle { id, style } => match self.doc.elements().get(*id) {
                None => Err("missing_target"),
                Some(e) if e.style == *style => Err("unchanged"),
                Some(_) => Ok(()),
            },
            Command::AddArrow { start, end, .. } => self
                .doc
                .elements()
                .valid_arrow(*start, *end)
                .then_some(())
                .ok_or("invalid_arrow"),
            Command::SetArrowEndpoints { id, start, end } => {
                if !self.doc.elements().valid_arrow(*start, *end) {
                    return Err("invalid_arrow");
                }
                match self.doc.elements().get(*id).map(|e| &e.kind) {
                    None => Err("missing_target"),
                    Some(ElementKind::Arrow {
                        start: a, end: b, ..
                    }) if a != start || b != end => Ok(()),
                    Some(ElementKind::Arrow { .. }) => Err("unchanged"),
                    Some(_) => Err("wrong_kind"),
                }
            }
            Command::Connect { from, to, .. } => self
                .doc
                .elements()
                .valid_arrow(ArrowEndpoint::Bound(*from), ArrowEndpoint::Bound(*to))
                .then_some(())
                .ok_or("invalid_arrow"),
            Command::EditText {
                id,
                text,
                text_runs,
                style,
            } => match self.doc.elements().get(*id) {
                None => Err("missing_target"),
                Some(e) => match &e.kind {
                    ElementKind::Shape {
                        text: existing,
                        text_runs: runs,
                        ..
                    }
                    | ElementKind::Text {
                        text: existing,
                        text_runs: runs,
                        ..
                    } => {
                        if existing != text || runs != text_runs || e.style != *style {
                            Ok(())
                        } else {
                            Err("unchanged")
                        }
                    }
                    _ => Err("wrong_kind"),
                },
            },
            Command::SetText { id, text } => match self.doc.elements().get(*id) {
                None => Err("missing_target"),
                Some(e) => match &e.kind {
                    ElementKind::Shape { text: existing, .. }
                    | ElementKind::Text { text: existing, .. } => {
                        if existing != text {
                            Ok(())
                        } else {
                            Err("unchanged")
                        }
                    }
                    _ => Err("wrong_kind"),
                },
            },
            Command::Delete { ids } => {
                if ids.iter().any(|id| self.doc.elements().get(*id).is_some()) {
                    Ok(())
                } else {
                    Err("missing_target")
                }
            }
            Command::Translate { ids, dx, dy } => {
                if !dx.is_finite() || !dy.is_finite() {
                    return Err("invalid_parameters");
                }
                if ids.is_empty() {
                    return Err("missing_target");
                }
                let mut found = false;
                for id in ids {
                    match self.doc.elements().get(*id).map(|e| &e.kind) {
                        Some(
                            ElementKind::Shape { bounds, .. } | ElementKind::Text { bounds, .. },
                        ) => {
                            found = true;
                            if bounds.min_x + dx != bounds.min_x
                                || bounds.min_y + dy != bounds.min_y
                                || bounds.max_x + dx != bounds.max_x
                                || bounds.max_y + dy != bounds.max_y
                            {
                                return Ok(());
                            }
                        }
                        Some(ElementKind::Arrow { start, end, .. }) => {
                            found = true;
                            if start.translated(*dx, *dy) != *start
                                || end.translated(*dx, *dy) != *end
                            {
                                return Ok(());
                            }
                        }
                        None => {}
                    }
                }
                if found {
                    Err("unchanged")
                } else {
                    Err("missing_target")
                }
            }
            Command::Paste { .. } | Command::TranslateShapeAndSnap { .. } => Err("unsupported"),
        }
    }

    /// 在源文档中把选区外的绑定转成复制当时的可见坐标。
    /// 无法确定可见坐标时保留原剪贴板，由界面提示。
    pub fn copy_elements(&self, ids: &[ElementId]) -> Option<Vec<Element>> {
        let store = self.doc.elements();
        ids.iter()
            .map(|id| {
                let mut element = store.get(*id)?.clone();
                if let ElementKind::Arrow { start, end, .. } = &mut element.kind {
                    let external = |endpoint: ArrowEndpoint| {
                        endpoint.binding().is_some_and(|id| !ids.contains(&id))
                    };
                    if external(*start) || external(*end) {
                        let route = store.arrow_route(*start, *end)?;
                        if external(*start) {
                            *start = ArrowEndpoint::Free(*route.first()?);
                        }
                        if external(*end) {
                            *end = ArrowEndpoint::Free(*route.last()?);
                        }
                    }
                }
                Some(element)
            })
            .collect()
    }

    /// 先在临时文档中重绑并验证整个选区，成功后才替换画布和选择。
    fn paste(&mut self, elements: Vec<Element>, dx: f64, dy: f64) -> Result<(), &'static str> {
        use std::collections::HashMap;

        if elements.is_empty() {
            return Err("empty_selection");
        }
        if !dx.is_finite() || !dy.is_finite() {
            return Err("invalid_parameters");
        }
        let mut next = self.doc.clone();
        let mut remap = HashMap::with_capacity(elements.len());
        for element in &elements {
            if remap.insert(element.id, next.alloc_id()).is_some() {
                return Err("duplicate_id");
            }
        }
        let place = |endpoint| match endpoint {
            ArrowEndpoint::Bound(old) => remap.get(&old).copied().map(ArrowEndpoint::Bound),
            ArrowEndpoint::Fixed { target, direction } => remap
                .get(&target)
                .map(|&target| ArrowEndpoint::Fixed { target, direction }),
            free => Some(free.translated(dx, dy)),
        };
        let mut ids = Vec::with_capacity(elements.len());
        for mut element in elements {
            element.id = remap[&element.id];
            match &mut element.kind {
                ElementKind::Shape { bounds, .. } | ElementKind::Text { bounds, .. } => {
                    *bounds = offset_rect(*bounds, dx, dy);
                    if ![bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y]
                        .into_iter()
                        .all(f64::is_finite)
                    {
                        return Err("invalid_geometry");
                    }
                }
                ElementKind::Arrow { start, end, .. } => {
                    let (Some(a), Some(b)) = (place(*start), place(*end)) else {
                        return Err("invalid_geometry");
                    };
                    (*start, *end) = (a, b);
                }
            }
            element.name = next.next_name(element.type_name());
            element.z = 0;
            ids.push(element.id);
            next.add(element);
        }
        let store = next.elements();
        for id in &ids {
            if let Some(ElementKind::Arrow { start, end, .. }) = store.get(*id).map(|e| &e.kind)
                && !store.valid_arrow_structure(*start, *end)
            {
                return Err("invalid_arrow");
            }
        }
        self.history.record(std::mem::replace(&mut self.doc, next));
        self.selection.set(ids);
        Ok(())
    }

    pub fn undo(&mut self) {
        if current_op().is_none() {
            with_new_op(|_| self.undo());
            return;
        }
        let before = self.doc_version();
        self.end_translation();
        let applied = if let Some(previous) = self.history.undo(&self.doc) {
            self.doc = previous;
            self.selection.clear();
            true
        } else {
            false
        };
        self.log_history("history.undo.finished", before, applied);
    }

    pub fn redo(&mut self) {
        if current_op().is_none() {
            with_new_op(|_| self.redo());
            return;
        }
        let before = self.doc_version();
        self.end_translation();
        let applied = if let Some(next) = self.history.redo(&self.doc) {
            self.doc = next;
            self.selection.clear();
            true
        } else {
            false
        };
        self.log_history("history.redo.finished", before, applied);
    }

    fn log_history(&mut self, event: &'static str, before: DocVersion, applied: bool) {
        let after = self.doc_version();
        if applied {
            self.last_command_op = current_op();
            tracing::event!(
                target: "engine",
                tracing::Level::INFO,
                event = event,
                result = "applied",
                doc_before = before.packed(),
                doc = after.packed()
            );
        } else {
            tracing::event!(
                target: "engine",
                tracing::Level::DEBUG,
                event = event,
                result = "empty",
                reason = "nothing_to_apply",
                doc_before = before.packed(),
                doc = after.packed()
            );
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
    use lineto_geom::{Point, Rect};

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
                        _ => panic!("自动绑定应保留"),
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
        let snapshot = session.copy_elements(&[arrow.id]).expect("复制可见端点");
        let mut destination = Session::new();
        let _ = add_shape(&mut destination, 1200.0); // 与源目标有相同的编号
        destination.execute(Command::Paste {
            elements: snapshot,
            dx: 16.0,
            dy: 16.0,
        });
        let pasted = destination
            .doc()
            .elements()
            .iter()
            .filter(|e| matches!(e.kind, ElementKind::Arrow { .. }))
            .count();
        assert_eq!(pasted, 1, "目标图应得到一条箭头");
        // 粘贴出的箭头不能留下指向旧形状的悬空绑定。
        let new_arrow = destination
            .doc()
            .elements()
            .iter_rev()
            .find(|e| matches!(e.kind, ElementKind::Arrow { .. }))
            .expect("新箭头");
        match &new_arrow.kind {
            ElementKind::Arrow { start, end, .. } => {
                assert_eq!(*start, ArrowEndpoint::Free(Point::new(256.0, 148.0)));
                assert_eq!(*end, ArrowEndpoint::Free(Point::new(416.0, 148.0)));
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn paste_fixed_endpoint_remaps_shape_or_preserves_visible_point() {
        let mut session = Session::new();
        let shape = add_shape(&mut session, 100.0);
        let direction = Point::new(0.0, -1.0);
        let start = ArrowEndpoint::Fixed {
            target: shape,
            direction,
        };
        let end = ArrowEndpoint::Free(Point::new(460.0, 30.0));
        session.execute(Command::AddArrow {
            start,
            end,
            style: Style::default(),
        });
        let arrow = session.selection().ids()[0];
        let export_arrow = session.doc().elements().get(arrow).unwrap().clone();
        let (a, b) = session.doc().elements().arrow_points(start, end).unwrap();
        for with_shape in [false, true] {
            let ids = if with_shape {
                vec![shape, arrow]
            } else {
                vec![arrow]
            };
            let elements = session.copy_elements(&ids).expect("复制快照");
            session.execute(Command::Paste {
                elements,
                dx: 15.0,
                dy: 20.0,
            });
            let selected = session.selection().ids();
            let copied = session
                .doc()
                .elements()
                .get(*selected.last().unwrap())
                .unwrap();
            let ElementKind::Arrow { start, end, .. } = copied.kind else {
                panic!("expected arrow")
            };
            if with_shape {
                assert_eq!(
                    start,
                    ArrowEndpoint::Fixed {
                        target: selected[0],
                        direction
                    }
                );
            } else {
                assert_eq!(
                    start,
                    ArrowEndpoint::Free(Point::new(a.x + 15.0, a.y + 20.0))
                );
            }
            assert_eq!(
                session.doc().elements().arrow_points(start, end),
                Some((
                    Point::new(a.x + 15.0, a.y + 20.0),
                    Point::new(b.x + 15.0, b.y + 20.0)
                ))
            );
            session.undo();
        }
        session.execute(Command::Delete { ids: vec![shape] });
        assert!(session.doc().elements().get(arrow).is_none());
        session.undo();
        assert_eq!(session.doc().elements().get(arrow), Some(&export_arrow));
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
    fn overlapping_targets_preserve_existing_connection_and_reject_new_ones() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 100.0);
        let b = add_shape(&mut session, 400.0);
        let (start, end) = (ArrowEndpoint::Bound(a), ArrowEndpoint::Bound(b));
        session.execute(Command::Connect {
            from: a,
            to: b,
            style: Style::default(),
        });
        session.execute(Command::Translate {
            ids: vec![b],
            dx: -300.0,
            dy: 0.0,
        });
        assert!(session.doc().elements().valid_arrow_structure(start, end));
        assert!(session.doc().elements().arrow_route(start, end).is_none());
        session.execute(Command::Connect {
            from: a,
            to: b,
            style: Style::default(),
        });
        session.execute(Command::AddArrow {
            start,
            end,
            style: Style::default(),
        });
        assert_eq!(session.doc().elements().len(), 3);
        session.undo();
        assert_eq!(session.doc().elements().len(), 3);
        assert!(session.doc().elements().arrow_route(start, end).is_some());
        session.redo();
        assert!(session.doc().elements().arrow_route(start, end).is_none());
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
    fn layer_moves_preserve_lookup_and_history() {
        let mut s = Session::new();
        let a = add_shape(&mut s, 0.0);
        let b = add_shape(&mut s, 0.0);
        let c = add_shape(&mut s, 0.0);
        let order = |s: &Session| s.doc().elements().iter().map(|e| e.id).collect::<Vec<_>>();
        for (to, expected) in [
            (0, [c, a, b]),
            (1, [a, c, b]),
            (2, [a, b, c]),
            (1, [a, c, b]),
        ] {
            let before = order(&s);
            s.execute(Command::MoveLayer { id: c, to });
            assert_eq!(order(&s), expected);
            for id in expected {
                assert_eq!(s.doc().elements().get(id).map(|e| e.id), Some(id));
            }
            s.undo();
            assert_eq!(order(&s), before);
            s.execute(Command::MoveLayer { id: c, to: 3 });
            s.redo();
            assert_eq!(order(&s), expected);
        }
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
    fn save_point_follows_undo_redo_and_distinguishes_a_new_branch() {
        let mut session = Session::new();
        assert!(!session.has_unsaved_changes());
        let a = add_shape(&mut session, 100.0);
        session.mark_saved();
        assert!(!session.has_unsaved_changes());
        session.undo();
        assert!(session.has_unsaved_changes());
        session.redo();
        assert!(!session.has_unsaved_changes());
        session.execute(Command::Delete { ids: vec![a] });
        assert!(session.has_unsaved_changes());
        session.undo();
        assert!(!session.has_unsaved_changes());
        session.undo();
        add_shape(&mut session, 200.0);
        assert!(session.has_unsaved_changes());
        session.load(Document::new());
        assert!(!session.has_unsaved_changes());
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
