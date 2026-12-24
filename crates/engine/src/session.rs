//! 编辑会话：持有文档、选择状态与历史。

use std::collections::HashSet;

use lineto_doc::{ArrowEndpoint, Document, Element, ElementId, ElementKind, LayerId, ShapeKind};
use lineto_log::{DocVersion, current_op, with_new_op};

use crate::{ChangeSet, Command, History, SessionId};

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

/// A clipboard snapshot. Layer IDs are deliberately not copied between documents.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DocumentFragment {
    elements: Vec<Element>,
    containers: Vec<(ElementId, ElementId)>,
}

impl std::ops::Deref for DocumentFragment {
    type Target = [Element];
    fn deref(&self) -> &[Element] {
        &self.elements
    }
}

/// 一次命令或一批命令的执行结果。
///
/// 调用方可以忽略返回值来保持原有调用写法；需要区分成功、无变化和拒绝时再匹配。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    /// 已写入文档并推进修订号。`changed` 按执行顺序列出本次涉及的对象编号，
    /// 是变化摘要而不是完整列表差异，同一步内可能重复。
    Applied { changed: Vec<ElementId> },
    /// 命令合法但没有改变文档；不消耗历史，也不清空重做。
    Unchanged,
    /// 被拒绝并附带固定原因码；文档、历史与重做栈都保持不变。
    Rejected { reason: &'static str },
}

/// 提交一条规划结果时对会话选区的影响。
#[derive(Debug)]
enum SelectionChange {
    Keep,
    Clear,
    Set(Vec<ElementId>),
}

/// 在临时文档上完成规划与校验的结果，尚未触碰会话状态。
#[derive(Debug)]
struct PlannedCommand {
    doc: Document,
    selection: SelectionChange,
    changed: Vec<ElementId>,
    /// 提交后需重新归属画框的受影响对象编号；为空表示不需要。
    assign_frames_after: Vec<ElementId>,
}

fn planned(doc: Document, selection: SelectionChange, changed: Vec<ElementId>) -> PlannedCommand {
    PlannedCommand {
        doc,
        selection,
        changed,
        assign_frames_after: Vec::new(),
    }
}

/// 一次编辑会话。
#[derive(Debug)]
pub struct Session {
    id: SessionId,
    last_change: Option<ChangeSet>,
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
            id: SessionId::allocate(),
            last_change: None,
            doc: Document::new(),
            history: History::new(crate::history::DEFAULT_LIMIT),
            selection: Selection::default(),
            translation: None,
            saved_revision: 0,
            document_generation: 0,
            last_command_op: None,
        }
    }

    /// A process-local identity independent of numeric IDs in loaded documents.
    pub fn id(&self) -> SessionId {
        self.id
    }

    pub fn doc(&self) -> &Document {
        &self.doc
    }

    /// Last successful change, including undo, redo and document replacement.
    pub fn last_change(&self) -> Option<&ChangeSet> {
        self.last_change.as_ref()
    }

    fn compare_documents(&self, next: &Document) -> ChangeSet {
        let version = self.doc_version();
        let mut change = ChangeSet::new(self.id, version, version);
        change.compare(&self.doc, next);
        change
    }

    fn record_change(&mut self, mut change: ChangeSet) {
        change.after = self.doc_version();
        if !change.layers_changed.is_empty()
            || !change.layer_membership_changed.is_empty()
            || !change.relations_changed.is_empty()
        {
            let store = self.doc.elements();
            self.selection.ids.retain(|&id| {
                store
                    .get(id)
                    .is_some_and(|element| store.is_visible(element))
            });
        }
        self.last_change = Some(change);
    }

    /// 用打开的文件替换当前文档。历史与选择一并清空：
    /// 上一个文件的撤销记录不该跨文件生效。
    pub fn load(&mut self, doc: Document) {
        let before = self.doc_version();
        self.translation = None;
        self.doc = doc;
        self.history = History::new(crate::history::DEFAULT_LIMIT);
        self.saved_revision = self.history.revision();
        self.document_generation += 1;
        self.selection.clear();
        self.last_command_op = None;
        let version = self.doc_version();
        self.last_change = Some(ChangeSet::new(self.id, before, version));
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
                self.doc.elements().is_visible(e)
                    && !self.doc.elements().is_locked(id)
                    && matches!(
                        e.kind,
                        lineto_doc::ElementKind::Shape { .. }
                            | lineto_doc::ElementKind::Text { .. }
                            | lineto_doc::ElementKind::Stroke { .. }
                            | lineto_doc::ElementKind::Image { .. }
                            | lineto_doc::ElementKind::Frame { .. }
                            | lineto_doc::ElementKind::Webpage { .. }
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
        let finalized = self.finalized_translation();
        self.translation = None;
        if let Some(doc) = finalized {
            let change = self.compare_documents(&doc);
            if !change.is_empty() {
                self.doc = doc;
                self.history.advance_revision();
                self.record_change(change);
            }
        }
    }

    /// 执行命令。有效修改前自动记录快照；拖动中的位移共享首次快照。
    ///
    /// 每次调用记录一条 `command.finished`：成功且修订号变化为 INFO，
    /// 合并拖动、无变化或拒绝为 DEBUG，拒绝原因使用固定原因码。
    pub fn execute(&mut self, command: Command) -> CommandOutcome {
        if current_op().is_none() {
            return with_new_op(|_| self.execute(command));
        }
        let before = self.doc_version();
        let name = command.name();
        let grouped = matches!((&self.translation, &command),
            (Some(translation), Command::Translate { ids, .. }) if ids.as_slice() == [translation.id]);
        let finalized = if grouped {
            None
        } else {
            self.finalized_translation()
        };
        match plan_command(finalized.as_ref().unwrap_or(&self.doc), &command) {
            Ok(planned) => {
                let PlannedCommand {
                    doc: mut next,
                    selection,
                    changed,
                    assign_frames_after,
                } = planned;
                if !grouped && !assign_frames_after.is_empty() {
                    update_frame_assignments(&mut next, &assign_frames_after);
                }
                let change = self.compare_documents(&next);
                let merged = grouped
                    && self
                        .translation
                        .as_ref()
                        .is_some_and(|translation| translation.recorded);
                if merged {
                    self.history.advance_revision();
                    self.doc = next;
                } else {
                    let previous = std::mem::replace(&mut self.doc, next);
                    self.record_command_history(previous, finalized);
                    if grouped {
                        if let Some(translation) = &mut self.translation {
                            translation.recorded = true;
                        }
                    } else {
                        self.translation = None;
                    }
                }
                self.apply_selection(selection);
                self.record_change(change);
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
                CommandOutcome::Applied { changed }
            }
            Err(reason) => {
                self.log_rejected(name, before, reason);
                if reason == "unchanged" {
                    CommandOutcome::Unchanged
                } else {
                    CommandOutcome::Rejected { reason }
                }
            }
        }
    }

    /// 原子执行一批命令。
    ///
    /// 批内每条命令都在前一条规划后的临时文档上继续规划与校验；全部通过后只记录
    /// 一次历史、推进一次修订号，一次撤销即可整体回退。批内无变化的命令跳过；
    /// 任一条被拒绝则整批放弃，文档、历史与重做栈保持不变。不与进行中的拖动合并。
    pub fn execute_batch(&mut self, commands: Vec<Command>) -> CommandOutcome {
        if current_op().is_none() {
            return with_new_op(|_| self.execute_batch(commands));
        }
        let before = self.doc_version();
        let finalized = self.finalized_translation();
        let base = finalized.as_ref().unwrap_or(&self.doc);
        let mut working = base.clone();
        let mut changed = Vec::new();
        let mut selection = SelectionChange::Keep;
        for command in &commands {
            match validate_batch_targets(&working, command)
                .and_then(|()| plan_command(&working, command))
            {
                Ok(planned) => {
                    working = planned.doc;
                    changed.extend(planned.changed);
                    if !planned.assign_frames_after.is_empty() {
                        update_frame_assignments(&mut working, &planned.assign_frames_after);
                    }
                    if !matches!(planned.selection, SelectionChange::Keep) {
                        selection = planned.selection;
                    }
                }
                Err("unchanged") => {}
                Err(reason) => {
                    self.log_rejected("batch", before, reason);
                    return CommandOutcome::Rejected { reason };
                }
            }
        }
        // Pending ownership is the batch's starting point, not part of its net
        // effect. A no-op cannot finalize a gesture or change undo/redo.
        let mut change = ChangeSet::new(self.id, before, before);
        change.compare(base, &working);
        if change.is_empty() {
            self.log_rejected("batch", before, "unchanged");
            return CommandOutcome::Unchanged;
        }
        if finalized.is_some() {
            change = self.compare_documents(&working);
        }
        self.translation = None;
        let previous = std::mem::replace(&mut self.doc, working);
        self.record_command_history(previous, finalized);
        self.apply_selection(selection);
        self.record_change(change);
        self.last_command_op = current_op();
        let after = self.doc_version();
        tracing::event!(
            target: "engine",
            tracing::Level::INFO,
            event = "command.finished",
            command = "batch",
            result = "applied",
            doc_before = before.packed(),
            doc = after.packed()
        );
        CommandOutcome::Applied { changed }
    }

    fn record_command_history(&mut self, previous: Document, finalized: Option<Document>) {
        if let Some(finalized) = finalized {
            // The undo target includes the finalized frame ownership; it never had
            // the content identity of the exposed, still-dragging snapshot.
            self.history.advance_revision();
            self.history.record(finalized);
        } else {
            self.history.record(previous);
        }
    }

    fn finalized_translation(&self) -> Option<Document> {
        let translation = self.translation.as_ref().filter(|drag| drag.recorded)?;
        let mut doc = self.doc.clone();
        let store = doc.elements();
        let affected: Vec<_> = store
            .with_descendants(&[translation.id])
            .into_iter()
            .filter(|&id| id == translation.id || store.container_of(id).is_some())
            .collect();
        update_frame_assignments(&mut doc, &affected).then_some(doc)
    }

    fn apply_selection(&mut self, change: SelectionChange) {
        match change {
            SelectionChange::Keep => {}
            SelectionChange::Clear => self.selection.clear(),
            SelectionChange::Set(ids) => self.selection.set(ids),
        }
    }

    fn log_rejected(&mut self, name: &'static str, before: DocVersion, reason: &'static str) {
        let after = self.doc_version();
        tracing::event!(
            target: "engine",
            tracing::Level::DEBUG,
            event = "command.finished",
            command = name,
            result = "rejected",
            reason = reason,
            doc_before = before.packed(),
            doc = after.packed()
        );
    }

    /// 生成箭头编辑或新增共享箭头后的文档及箭头 ID，不改变当前会话。
    pub fn preview_arrow_change(
        &self,
        command: &Command,
    ) -> Result<(Document, ElementId), &'static str> {
        match command {
            Command::SetArrowEndpoints { id, start, end } => {
                plan_arrow_endpoints(&self.doc, *id, *start, *end)
            }
            Command::AddArrowWithSharedStart {
                existing_id,
                start,
                end,
                style,
            } => plan_shared_arrow(&self.doc, *existing_id, *start, *end, style.clone()),
            _ => Err("unsupported"),
        }
    }

    /// 在源文档中把选区外的绑定转成复制当时的可见坐标。
    /// 无法确定可见坐标时保留原剪贴板，由界面提示。
    pub fn copy_elements(&self, ids: &[ElementId]) -> Option<Vec<Element>> {
        let fragment = self.copy_fragment(ids)?;
        // The compatibility projection cannot preserve generic containment.
        fragment.containers.is_empty().then_some(fragment.elements)
    }

    pub fn copy_fragment(&self, ids: &[ElementId]) -> Option<DocumentFragment> {
        let store = self.doc.elements();
        let copied = store.with_descendants(ids);
        let seen: HashSet<_> = copied.iter().copied().collect();
        let containers = copied
            .iter()
            .filter_map(|&id| {
                store
                    .container_of(id)
                    .filter(|p| seen.contains(p))
                    .map(|p| (id, p))
            })
            .collect();
        let elements: Option<Vec<_>> = copied
            .iter()
            .map(|id| {
                let mut element = store.get(*id)?.clone();
                if let ElementKind::Arrow { start, end, .. } = &mut element.kind {
                    let external = |endpoint: ArrowEndpoint| {
                        endpoint.binding().is_some_and(|id| !seen.contains(&id))
                    };
                    if external(*start) || external(*end) {
                        let route = store.arrow_route_for(*id, *start, *end)?;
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
            .collect();
        Some(DocumentFragment {
            elements: elements?,
            containers,
        })
    }

    pub fn undo(&mut self) {
        if current_op().is_none() {
            with_new_op(|_| self.undo());
            return;
        }
        self.end_translation();
        let before = self.doc_version();
        let applied = if let Some(previous) = self.history.undo(&self.doc) {
            let mut change = self.compare_documents(&previous);
            change.before = before;
            self.doc = previous;
            self.record_change(change);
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
        self.end_translation();
        let before = self.doc_version();
        let applied = if let Some(next) = self.history.redo(&self.doc) {
            let mut change = self.compare_documents(&next);
            change.before = before;
            self.doc = next;
            self.record_change(change);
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

/// 规划并校验一条命令：只在传入文档的临时副本上计算变更，不触碰会话状态。
///
/// 成功时返回替换用的新文档、选择变化、本次涉及的对象编号，以及提交后需重新
/// 归属画框的对象编号；失败时返回固定原因码，`unchanged` 表示命令合法但没有变化。
fn plan_command(doc: &Document, command: &Command) -> Result<PlannedCommand, &'static str> {
    use lineto_doc::ElementKind;
    if matches!(
        command,
        Command::AddWebpage { .. }
            | Command::AddFrame { .. }
            | Command::AddImage { .. }
            | Command::AddStroke { .. }
            | Command::AddShape { .. }
            | Command::AddText { .. }
            | Command::Connect { .. }
            | Command::AddArrow { .. }
            | Command::AddArrowWithSharedStart { .. }
            | Command::Paste { .. }
    ) {
        require_write_layer(doc, LayerId::DEFAULT)?;
    }
    match command {
        Command::SetDocumentSettings(settings) => {
            let mut next = doc.clone();
            match next.set_settings(*settings) {
                Ok(true) => Ok(planned(next, SelectionChange::Keep, Vec::new())),
                Ok(false) => Err("unchanged"),
                Err(_) => Err("invalid_document_settings"),
            }
        }
        Command::CreateDocumentLayer { name } => {
            let mut next = doc.clone();
            next.elements_mut().create_layer(name.clone())?;
            Ok(planned(next, SelectionChange::Keep, Vec::new()))
        }
        Command::UpdateDocumentLayer(layer) => {
            let mut next = doc.clone();
            next.elements_mut().set_layer(layer.clone())?;
            Ok(planned(next, SelectionChange::Keep, Vec::new()))
        }
        Command::ReorderDocumentLayer { id, to } => {
            let mut next = doc.clone();
            next.elements_mut().reorder_layer(*id, *to)?;
            Ok(planned(next, SelectionChange::Keep, Vec::new()))
        }
        Command::RemoveDocumentLayer { id } => {
            let mut next = doc.clone();
            next.elements_mut().remove_layer(*id)?;
            Ok(planned(next, SelectionChange::Keep, Vec::new()))
        }
        Command::MoveToDocumentLayer { ids, layer } => {
            let mut next = doc.clone();
            let changed = next.elements_mut().move_to_layer(ids, *layer)?;
            Ok(planned(next, SelectionChange::Keep, changed))
        }
        Command::SetContainer { child, parent } => {
            let mut next = doc.clone();
            next.elements_mut().set_container(*child, *parent)?;
            Ok(planned(next, SelectionChange::Keep, vec![*child]))
        }
        Command::PasteFragment {
            fragment,
            layer,
            dx,
            dy,
        } => {
            require_write_layer(doc, *layer)?;
            plan_paste_fragment(
                doc,
                &fragment.elements,
                &fragment.containers,
                *layer,
                *dx,
                *dy,
            )
        }
        Command::AddWebpage { bounds, source } => {
            let size = ShapeKind::MIN_INTERACTIVE_SIZE;
            let source = source
                .normalized()
                .filter(|_| {
                    valid_frame_bounds(*bounds) && bounds.width() >= size && bounds.height() >= size
                })
                .ok_or("invalid_webpage")?;
            let mut next = doc.clone();
            let id = next.alloc_id();
            let name = next.next_name("网页");
            next.add(Element {
                id,
                name,
                kind: ElementKind::Webpage {
                    bounds: *bounds,
                    source,
                },
                style: lineto_doc::Style::default(),
                locked: false,
                z: 0,
            });
            let mut result = planned(next, SelectionChange::Set(vec![id]), vec![id]);
            result.assign_frames_after = vec![id];
            Ok(result)
        }
        Command::AddFrame { bounds } => {
            let size = ShapeKind::MIN_INTERACTIVE_SIZE;
            if !(bounds.width().is_finite()
                && bounds.height().is_finite()
                && bounds.width() >= size
                && bounds.height() >= size)
            {
                return Err("invalid_geometry");
            }
            let mut next = doc.clone();
            let id = next.alloc_id();
            let clips = next.elements().frame_clips();
            let members = next
                .elements()
                .iter()
                .filter_map(|element| {
                    (!matches!(element.kind, ElementKind::Frame { .. })
                        && !clips.contains_key(&element.id)
                        && next.elements().container_of(element.id).is_none()
                        && next.elements().element_layer(element.id) == LayerId::DEFAULT
                        && next
                            .elements()
                            .content_bounds(element)
                            .is_some_and(|b| bounds.contains_rect(b)))
                    .then_some(element.id)
                })
                .collect();
            let name = next.next_name("画框");
            next.add(Element {
                id,
                name,
                kind: ElementKind::Frame {
                    bounds: *bounds,
                    members,
                },
                style: lineto_doc::Style::default(),
                locked: false,
                z: 0,
            });
            Ok(planned(next, SelectionChange::Set(vec![id]), vec![id]))
        }
        Command::SetWebpageSource { id, source } => {
            ensure_unlocked(doc, *id)?;
            let source = source.normalized().ok_or("invalid_webpage")?;
            let mut next = doc.clone();
            let Some(ElementKind::Webpage {
                source: current, ..
            }) = next
                .elements_mut()
                .get_mut(*id)
                .map(|element| &mut element.kind)
            else {
                return Err("wrong_kind");
            };
            if *current == source {
                return Err("unchanged");
            }
            *current = source;
            Ok(planned(next, SelectionChange::Keep, vec![*id]))
        }
        Command::RenameFrame { id, name } => {
            ensure_unlocked(doc, *id)?;
            let Some(element) = doc
                .elements()
                .get(*id)
                .filter(|e| matches!(e.kind, ElementKind::Frame { .. }))
            else {
                return Err("wrong_kind");
            };
            let trimmed = name.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 120 || trimmed.contains(['\r', '\n'])
            {
                return Err("invalid_name");
            }
            if trimmed == element.name {
                return Err("unchanged");
            }
            let mut next = doc.clone();
            if let Some(element) = next.elements_mut().get_mut(*id) {
                element.name = trimmed.to_owned();
            }
            Ok(planned(next, SelectionChange::Keep, vec![*id]))
        }
        Command::AddStroke { points, style } => {
            if !lineto_doc::valid_stroke_points(points) {
                return Err("invalid_geometry");
            }
            if !style.brush.is_persistent() {
                return Err("invalid_style");
            }
            let mut next = doc.clone();
            let id = next.alloc_id();
            let name = next.next_name("笔迹");
            next.add(Element {
                id,
                name,
                kind: ElementKind::Stroke {
                    points: points.clone(),
                },
                style: style.clone(),
                locked: false,
                z: 0,
            });
            let mut result = planned(next, SelectionChange::Clear, vec![id]);
            result.assign_frames_after = vec![id];
            Ok(result)
        }
        Command::SetLocked { ids, locked } => {
            let targets: Vec<ElementId> = ids
                .iter()
                .copied()
                .filter(|id| {
                    doc.elements().get(*id).is_some_and(|e| {
                        e.locked != *locked
                            && doc.elements().is_visible(e)
                            && !doc.elements().has_inherited_lock(e.id)
                    })
                })
                .collect();
            if targets.is_empty() {
                return Err("unchanged");
            }
            let mut next = doc.clone();
            for &id in &targets {
                if let Some(element) = next.elements_mut().get_mut(id) {
                    element.locked = *locked;
                }
            }
            Ok(planned(next, SelectionChange::Keep, targets))
        }
        Command::AddShape {
            kind,
            bounds,
            style,
        } => {
            let mut next = doc.clone();
            let id = next.alloc_id();
            let type_name = Element {
                id,
                name: String::new(),
                kind: ElementKind::Shape {
                    kind: *kind,
                    bounds: *bounds,
                    text: String::new(),
                    text_runs: Vec::new(),
                },
                style: style.clone(),
                locked: false,
                z: 0,
            }
            .type_name();
            let name = next.next_name(type_name);
            next.add(Element {
                id,
                name,
                kind: ElementKind::Shape {
                    kind: *kind,
                    bounds: *bounds,
                    text: String::new(),
                    text_runs: Vec::new(),
                },
                style: style.clone(),
                locked: false,
                z: 0,
            });
            let mut result = planned(next, SelectionChange::Set(vec![id]), vec![id]);
            result.assign_frames_after = vec![id];
            Ok(result)
        }
        Command::AddImage { bounds, data } => {
            if !lineto_doc::valid_image_bounds(*bounds, data) {
                return Err("invalid_geometry");
            }
            let mut next = doc.clone();
            let id = next.alloc_id();
            let name = next.next_name("图像");
            next.add(Element {
                id,
                name,
                kind: ElementKind::Image {
                    bounds: *bounds,
                    data: data.clone(),
                },
                style: lineto_doc::Style::default(),
                locked: false,
                z: 0,
            });
            let mut result = planned(next, SelectionChange::Set(vec![id]), vec![id]);
            result.assign_frames_after = vec![id];
            Ok(result)
        }
        Command::AddText {
            bounds,
            text,
            text_runs,
            style,
        } => {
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
            let mut next = doc.clone();
            let id = next.alloc_id();
            let name = next.next_name("文字");
            next.add(Element {
                id,
                name,
                kind: ElementKind::Text {
                    bounds: *bounds,
                    text: text.clone(),
                    text_runs: text_runs.clone(),
                },
                style: style.clone(),
                locked: false,
                z: 0,
            });
            let mut result = planned(next, SelectionChange::Set(vec![id]), vec![id]);
            result.assign_frames_after = vec![id];
            Ok(result)
        }
        Command::Resize { id, bounds } => {
            ensure_unlocked(doc, *id)?;
            if let Some(ElementKind::Image { bounds: old, data }) =
                doc.elements().get(*id).map(|element| &element.kind)
            {
                if old == bounds {
                    return Err("unchanged");
                }
                if !lineto_doc::valid_image_bounds(*bounds, data)
                    || bounds.width() < ShapeKind::MIN_INTERACTIVE_SIZE
                    || bounds.height() < ShapeKind::MIN_INTERACTIVE_SIZE
                {
                    return Err("invalid_geometry");
                }
            } else {
                if ![bounds.min_x, bounds.min_y, bounds.max_x, bounds.max_y]
                    .iter()
                    .all(|v| v.is_finite())
                    || bounds.width() < ShapeKind::MIN_INTERACTIVE_SIZE
                    || bounds.height() < ShapeKind::MIN_INTERACTIVE_SIZE
                {
                    return Err("invalid_geometry");
                }
                match doc.elements().get(*id).map(|e| &e.kind) {
                    None => return Err("missing_target"),
                    Some(
                        ElementKind::Shape { bounds: old, .. }
                        | ElementKind::Frame { bounds: old, .. }
                        | ElementKind::Webpage { bounds: old, .. },
                    ) if old == bounds => return Err("unchanged"),
                    Some(
                        ElementKind::Shape { .. }
                        | ElementKind::Frame { .. }
                        | ElementKind::Webpage { .. },
                    ) => {}
                    Some(_) => return Err("wrong_kind"),
                }
            }
            let mut next = doc.clone();
            if let Some(element) = next.elements_mut().get_mut(*id)
                && let ElementKind::Shape {
                    bounds: existing, ..
                }
                | ElementKind::Image {
                    bounds: existing, ..
                }
                | ElementKind::Frame {
                    bounds: existing, ..
                }
                | ElementKind::Webpage {
                    bounds: existing, ..
                } = &mut element.kind
            {
                *existing = *bounds;
            }
            let mut result = planned(next, SelectionChange::Keep, vec![*id]);
            result.assign_frames_after = vec![*id];
            Ok(result)
        }
        Command::MoveLayer { id, to } => {
            ensure_unlocked(doc, *id)?;
            let store = doc.elements();
            let from = store.position(*id).ok_or("missing_target")?;
            let target = if store.layers().len() == 1 {
                (*to < store.len()).then_some(*to)
            } else {
                store
                    .iter()
                    .filter(|e| store.element_layer(e.id) == store.element_layer(*id))
                    .nth(*to)
                    .and_then(|e| store.position(e.id))
            }
            .ok_or("invalid_layer")?;
            if target == from {
                return Err("unchanged");
            }
            let mut next = doc.clone();
            next.elements_mut().move_to(*id, target);
            Ok(planned(next, SelectionChange::Keep, vec![*id]))
        }
        Command::SetStyle { id, style } => {
            ensure_unlocked(doc, *id)?;
            match doc.elements().get(*id) {
                None => return Err("missing_target"),
                Some(_) if !style.brush.is_persistent() => return Err("invalid_style"),
                Some(e) if e.style == *style => return Err("unchanged"),
                Some(_) => {}
            }
            let mut next = doc.clone();
            if let Some(element) = next.elements_mut().get_mut(*id) {
                element.style = style.clone();
            }
            Ok(planned(next, SelectionChange::Keep, vec![*id]))
        }
        Command::EditText {
            id,
            text,
            text_runs,
            style,
        } => {
            ensure_unlocked(doc, *id)?;
            match doc.elements().get(*id) {
                None => return Err("missing_target"),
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
                        if existing == text && runs == text_runs && e.style == *style {
                            return Err("unchanged");
                        }
                    }
                    _ => return Err("wrong_kind"),
                },
            }
            let mut next = doc.clone();
            if let Some(element) = next.elements_mut().get_mut(*id)
                && let ElementKind::Shape { text: existing, .. }
                | ElementKind::Text { text: existing, .. } = &mut element.kind
            {
                *existing = text.clone();
                if let Some(runs) = element.kind.text_runs_mut() {
                    *runs = text_runs.clone();
                }
                element.style = style.clone();
            }
            Ok(planned(next, SelectionChange::Keep, vec![*id]))
        }
        Command::SetText { id, text } => {
            ensure_unlocked(doc, *id)?;
            match doc.elements().get(*id) {
                None => return Err("missing_target"),
                Some(e) => match &e.kind {
                    ElementKind::Shape { text: existing, .. }
                    | ElementKind::Text { text: existing, .. } => {
                        if existing == text {
                            return Err("unchanged");
                        }
                    }
                    _ => return Err("wrong_kind"),
                },
            }
            let mut next = doc.clone();
            if let Some(element) = next.elements_mut().get_mut(*id)
                && let ElementKind::Shape { text: existing, .. }
                | ElementKind::Text { text: existing, .. } = &mut element.kind
            {
                *existing = text.clone();
            }
            Ok(planned(next, SelectionChange::Keep, vec![*id]))
        }
        Command::Connect { from, to, style } => {
            let start = ArrowEndpoint::Bound(*from);
            let end = ArrowEndpoint::Bound(*to);
            if !doc.elements().valid_arrow(start, end) {
                return Err("invalid_arrow");
            }
            let mut next = doc.clone();
            let id = next.alloc_id();
            let name = next.next_name("箭头");
            next.add(Element {
                id,
                name,
                kind: ElementKind::Arrow {
                    start,
                    end,
                    label: String::new(),
                },
                style: style.clone(),
                locked: false,
                z: 0,
            });
            let mut result = planned(next, SelectionChange::Keep, vec![id]);
            result.assign_frames_after = vec![id];
            Ok(result)
        }
        Command::AddArrow { start, end, style } => {
            if !doc.elements().valid_arrow(*start, *end) {
                return Err("invalid_arrow");
            }
            let mut next = doc.clone();
            let id = next.alloc_id();
            let name = next.next_name("箭头");
            next.add(Element {
                id,
                name,
                kind: ElementKind::Arrow {
                    start: *start,
                    end: *end,
                    label: String::new(),
                },
                style: style.clone(),
                locked: false,
                z: 0,
            });
            let mut result = planned(next, SelectionChange::Set(vec![id]), vec![id]);
            result.assign_frames_after = vec![id];
            Ok(result)
        }
        Command::Delete { ids } => {
            let ids: Vec<_> = ids
                .iter()
                .copied()
                .filter(|&id| ensure_unlocked(doc, id).is_ok())
                .collect();
            if !ids.iter().any(|id| doc.can_delete(*id)) {
                return Err("missing_target");
            }
            let mut next = doc.clone();
            for id in ids {
                next.delete(id);
            }
            let changed = doc.elements().iter()
                .filter(|element| match next.elements().get(element.id) {
                    None => true,
                    Some(after) => matches!((&element.kind, &after.kind),
                        (ElementKind::Arrow { start, end, .. }, ElementKind::Arrow { start: a, end: b, .. }) if (start, end) != (a, b)),
                }).map(|element| element.id).collect();
            Ok(planned(next, SelectionChange::Clear, changed))
        }
        Command::Translate { ids, dx, dy } => {
            let (dx, dy) = (*dx, *dy);
            let store = doc.elements();
            let roots: Vec<_> = ids
                .iter()
                .copied()
                .filter(|&id| ensure_unlocked(doc, id).is_ok())
                .collect();
            let mut targets = store.with_descendants(&roots);
            if targets.iter().any(|&id| store.is_locked(id)) {
                return Err("locked_member");
            }
            if !dx.is_finite() || !dy.is_finite() {
                return Err("invalid_parameters");
            }
            if targets.is_empty() {
                return Err("missing_target");
            }
            let mut found = false;
            let mut changed = false;
            for id in &targets {
                match doc.elements().get(*id).map(|e| &e.kind) {
                    Some(ElementKind::Shape { bounds, .. } | ElementKind::Text { bounds, .. }) => {
                        found = true;
                        let moved = offset_rect(*bounds, dx, dy);
                        if ![moved.min_x, moved.min_y, moved.max_x, moved.max_y]
                            .into_iter()
                            .all(f64::is_finite)
                        {
                            return Err("invalid_geometry");
                        }
                        changed |= moved != *bounds;
                    }
                    Some(ElementKind::Image { bounds, data }) => {
                        found = true;
                        let next = offset_rect(*bounds, dx, dy);
                        if !lineto_doc::valid_image_bounds(next, data) {
                            return Err("invalid_geometry");
                        }
                        changed |= next != *bounds;
                    }
                    Some(
                        ElementKind::Frame { bounds, .. } | ElementKind::Webpage { bounds, .. },
                    ) => {
                        found = true;
                        let next = offset_rect(*bounds, dx, dy);
                        if !valid_frame_bounds(next) {
                            return Err("invalid_geometry");
                        }
                        changed |= next != *bounds;
                    }
                    Some(ElementKind::Arrow { start, end, .. }) => {
                        found = true;
                        let (a, b) = (start.translated(dx, dy), end.translated(dx, dy));
                        if [a,b].into_iter().any(|e| matches!(e, ArrowEndpoint::Free(p) if !p.x.is_finite() || !p.y.is_finite())) {
                            return Err("invalid_geometry");
                        }
                        changed |= a != *start || b != *end;
                    }
                    Some(ElementKind::Stroke { points }) => {
                        found = true;
                        for point in points {
                            let moved = lineto_geom::Point::new(point.x + dx, point.y + dy);
                            if !moved.x.is_finite() || !moved.y.is_finite() {
                                return Err("invalid_geometry");
                            }
                            changed |= moved != *point;
                        }
                    }
                    None => {}
                }
            }
            if !changed {
                return Err(if found { "unchanged" } else { "missing_target" });
            }
            let mut next = doc.clone();
            let mut changed_arrows = Vec::new();
            for id in &targets {
                if let Some(element) = next.elements_mut().get_mut(*id) {
                    match &mut element.kind {
                        ElementKind::Shape { bounds, .. }
                        | ElementKind::Text { bounds, .. }
                        | ElementKind::Image { bounds, .. }
                        | ElementKind::Frame { bounds, .. }
                        | ElementKind::Webpage { bounds, .. } => {
                            bounds.min_x += dx;
                            bounds.max_x += dx;
                            bounds.min_y += dy;
                            bounds.max_y += dy;
                        }
                        ElementKind::Arrow { start, end, .. } => {
                            let next_start = start.translated(dx, dy);
                            let next_end = end.translated(dx, dy);
                            if next_start != *start || next_end != *end {
                                *start = next_start;
                                *end = next_end;
                                changed_arrows.push(*id);
                            }
                        }
                        ElementKind::Stroke { points } => {
                            for point in points {
                                point.x += dx;
                                point.y += dy;
                            }
                        }
                    }
                }
            }
            for id in changed_arrows {
                next.elements_mut().clear_shared_arrow_start(id);
            }
            targets.retain(|&id| next.elements().get(id) != doc.elements().get(id));
            let mut frame_candidates = roots;
            for &id in &targets {
                if store.container_of(id).is_some() && !frame_candidates.contains(&id) {
                    frame_candidates.push(id);
                }
            }
            let mut result = planned(next, SelectionChange::Keep, targets);
            result.assign_frames_after = frame_candidates;
            Ok(result)
        }
        Command::TranslateShapeAndSnap {
            shape_id,
            dx,
            dy,
            snap_threshold,
        } => {
            ensure_unlocked(doc, *shape_id)?;
            let (dx, dy, snap_threshold) = (*dx, *dy, *snap_threshold);
            if !dx.is_finite()
                || !dy.is_finite()
                || !snap_threshold.is_finite()
                || snap_threshold < 0.0
            {
                return Err("invalid_parameters");
            }
            let Some(original_bounds) =
                doc.elements()
                    .get(*shape_id)
                    .and_then(|element| match &element.kind {
                        ElementKind::Shape { bounds, .. } => Some(*bounds),
                        _ => None,
                    })
            else {
                return Err("missing_target");
            };
            let final_bounds = offset_rect(original_bounds, dx, dy);
            if final_bounds == original_bounds {
                return Err("unchanged");
            }
            let translated = plan_command(
                doc,
                &Command::Translate {
                    ids: vec![*shape_id],
                    dx,
                    dy,
                },
            )?;
            let Some(plan) = crate::snap::plan_reverse_snap(
                &translated.doc,
                *shape_id,
                final_bounds,
                snap_threshold,
            ) else {
                return Err("invalid_plan");
            };
            let mut final_doc = translated.doc;
            if !crate::snap::apply_plan(&mut final_doc, &plan) {
                return Err("apply_failed");
            }
            let affected = plan.affected_arrows();
            if !crate::snap::validate_affected_arrows(&final_doc, &affected) {
                return Err("invalid_arrow");
            }
            update_frame_assignments(&mut final_doc, &translated.assign_frames_after);
            let mut changed = translated.changed;
            for id in affected {
                if !changed.contains(&id) {
                    changed.push(id);
                }
            }
            Ok(planned(final_doc, SelectionChange::Keep, changed))
        }
        Command::SetArrowEndpoints { id, start, end } => {
            let (mut next, id) = plan_arrow_endpoints(doc, *id, *start, *end)?;
            update_frame_assignments(&mut next, &[id]);
            Ok(planned(next, SelectionChange::Keep, vec![id]))
        }
        Command::AddArrowWithSharedStart {
            existing_id,
            start,
            end,
            style,
        } => {
            let (next, id) = plan_shared_arrow(doc, *existing_id, *start, *end, style.clone())?;
            let mut result = planned(next, SelectionChange::Set(vec![id]), vec![*existing_id, id]);
            result.assign_frames_after = vec![*existing_id, id];
            Ok(result)
        }
        Command::Paste { elements, dx, dy } => {
            plan_paste_fragment(doc, elements, &[], LayerId::DEFAULT, *dx, *dy)
        }
    }
}

/// 在临时文档中重绑并验证一整批粘贴内容，失败不改变原文档。
fn plan_paste_fragment(
    doc: &Document,
    elements: &[Element],
    containers: &[(ElementId, ElementId)],
    layer: LayerId,
    dx: f64,
    dy: f64,
) -> Result<PlannedCommand, &'static str> {
    use std::collections::HashMap;

    if elements.is_empty() {
        return Err("empty_selection");
    }
    if !dx.is_finite() || !dy.is_finite() {
        return Err("invalid_parameters");
    }
    let mut next = doc.clone();
    let mut remap = HashMap::with_capacity(elements.len());
    for element in elements {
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
    for source in elements {
        let mut element = source.clone();
        element.id = remap[&element.id];
        match &mut element.kind {
            ElementKind::Webpage { bounds, source } => {
                *bounds = offset_rect(*bounds, dx, dy);
                if !valid_frame_bounds(*bounds) || source.normalized().is_none() {
                    return Err("invalid_webpage");
                }
            }
            ElementKind::Frame { bounds, members } => {
                *bounds = offset_rect(*bounds, dx, dy);
                if !valid_frame_bounds(*bounds) {
                    return Err("invalid_geometry");
                }
                *members = members
                    .iter()
                    .filter_map(|id| remap.get(id).copied())
                    .collect();
            }
            ElementKind::Image { bounds, data } => {
                *bounds = offset_rect(*bounds, dx, dy);
                if !lineto_doc::valid_image_bounds(*bounds, data) {
                    return Err("invalid_geometry");
                }
            }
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
            ElementKind::Stroke { points } => {
                if !element.style.brush.is_persistent() {
                    return Err("invalid_style");
                }
                for point in points.iter_mut() {
                    point.x += dx;
                    point.y += dy;
                }
                if !lineto_doc::valid_stroke_points(points) {
                    return Err("invalid_geometry");
                }
            }
        }
        if !matches!(element.kind, ElementKind::Frame { .. }) {
            element.name = next.next_name(element.type_name());
        }
        element.z = 0;
        ids.push(element.id);
        next.add(element);
    }
    let links: Option<Vec<_>> = containers
        .iter()
        .map(|(child, parent)| Some((*remap.get(child)?, *remap.get(parent)?)))
        .collect();
    next.elements_mut().restore_fragment_structure(
        &ids,
        &links.ok_or("invalid_container")?,
        layer,
    )?;
    let store = next.elements();
    for id in &ids {
        if let Some(ElementKind::Arrow { start, end, .. }) = store.get(*id).map(|e| &e.kind)
            && !store.valid_arrow_structure(*start, *end)
        {
            return Err("invalid_arrow");
        }
    }
    let mut result = planned(next, SelectionChange::Set(ids.clone()), ids.clone());
    result.assign_frames_after = ids;
    Ok(result)
}

/// 生成箭头端点修改后的文档及箭头编号，不改变会话。
fn plan_arrow_endpoints(
    doc: &Document,
    id: ElementId,
    mut start: ArrowEndpoint,
    end: ArrowEndpoint,
) -> Result<(Document, ElementId), &'static str> {
    ensure_unlocked(doc, id)?;
    let elements = doc.elements();
    let element = elements.get(id).ok_or("missing_target")?;
    let ElementKind::Arrow {
        start: old_start,
        end: old_end,
        ..
    } = element.kind
    else {
        return Err("wrong_kind");
    };
    if (start, end) == (old_start, old_end) {
        return Err("unchanged");
    }
    // 编辑终点时把共享起点冻结在操作前的位置，然后按拆分后的路线校验。
    if start == old_start
        && elements.arrow_start_is_shared(id)
        && let ArrowEndpoint::Fixed { target, .. } = start
        && let Some((visible, _)) = elements.arrow_points_for(id, old_start, old_end)
        && let Some(fixed) = elements.fixed_endpoint_at(target, visible)
    {
        start = fixed;
    }
    let mut next = doc.clone();
    let next_elements = next.elements_mut();
    next_elements.clear_shared_arrow_start(id);
    let Some(Element {
        kind:
            ElementKind::Arrow {
                start: next_start,
                end: next_end,
                ..
            },
        ..
    }) = next_elements.get_mut(id)
    else {
        return Err("missing_target");
    };
    (*next_start, *next_end) = (start, end);
    next_elements
        .arrow_route_for(id, start, end)
        .is_some()
        .then_some((next, id))
        .ok_or("invalid_arrow")
}

/// 生成共享起点新增箭头后的文档及箭头编号，不改变会话。
fn plan_shared_arrow(
    doc: &Document,
    existing_id: ElementId,
    start: ArrowEndpoint,
    end: ArrowEndpoint,
    style: lineto_doc::Style,
) -> Result<(Document, ElementId), &'static str> {
    require_write_layer(doc, LayerId::DEFAULT)?;
    ensure_unlocked(doc, existing_id)?;
    let current = doc.elements();
    let mut next = doc.clone();
    let Some(element) = next.elements_mut().get_mut(existing_id) else {
        return Err("missing_target");
    };
    let lineto_doc::ElementKind::Arrow {
        start: existing_start,
        end: existing_end,
        ..
    } = &mut element.kind
    else {
        return Err("missing_target");
    };
    let (previous_start, existing_end) = (*existing_start, *existing_end);
    *existing_start = start;
    let id = next.alloc_id();
    let name = next.next_name("箭头");
    next.add(lineto_doc::Element {
        id,
        name,
        kind: lineto_doc::ElementKind::Arrow {
            start,
            end,
            label: String::new(),
        },
        style,
        locked: false,
        z: 0,
    });
    next.elements_mut().mark_shared_arrow_start(existing_id);
    next.elements_mut().mark_shared_arrow_start(id);
    if next
        .elements()
        .arrow_route_for(existing_id, start, existing_end)
        .is_none()
        || next.elements().arrow_route_for(id, start, end).is_none()
    {
        return Err("invalid_arrow");
    }
    // 共享组起点一起移动。已有不可见的成员允许保持不可见，但不能遮住可见成员。
    let existing_was_shared = current.arrow_start_is_shared(existing_id);
    for member in current.iter() {
        let ElementKind::Arrow {
            start: member_start,
            end: member_end,
            ..
        } = member.kind
        else {
            continue;
        };
        if member.id != existing_id
            && (member_start == start || (existing_was_shared && member_start == previous_start))
            && current.arrow_start_is_shared(member.id)
            && next
                .elements()
                .arrow_route_for(member.id, member_start, member_end)
                .is_none()
            && current
                .arrow_route_for(member.id, member_start, member_end)
                .is_some()
        {
            return Err("invalid_arrow");
        }
    }
    Ok((next, id))
}

fn validate_batch_targets(doc: &Document, command: &Command) -> Result<(), &'static str> {
    match command {
        Command::Translate { ids, .. } => {
            for &id in ids {
                ensure_unlocked(doc, id)?;
            }
        }
        Command::Delete { ids } => {
            if ids.is_empty() {
                return Err("missing_target");
            }
            for &id in ids {
                ensure_unlocked(doc, id)?;
                if !doc.can_delete(id) {
                    return Err("locked_dependency");
                }
            }
        }
        Command::SetLocked { ids, .. } => {
            for &id in ids {
                let element = doc.elements().get(id).ok_or("missing_target")?;
                if doc.elements().has_inherited_lock(id) {
                    return Err("locked");
                }
                if !doc.elements().is_visible(element) {
                    return Err("hidden_target");
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn require_write_layer(doc: &Document, id: LayerId) -> Result<(), &'static str> {
    match doc.elements().layer(id) {
        Some(layer) if layer.locked => Err("locked_layer"),
        Some(layer) if !layer.visible => Err("hidden_layer"),
        Some(_) => Ok(()),
        None => Err("missing_layer"),
    }
}

fn ensure_unlocked(doc: &Document, id: ElementId) -> Result<(), &'static str> {
    let store = doc.elements();
    let element = store.get(id).ok_or("missing_target")?;
    if store.is_locked(id) {
        return Err("locked");
    }
    if !store.is_visible(element) {
        return Err("hidden_target");
    }
    Ok(())
}

/// 把矩形整体平移给定距离。
fn valid_frame_bounds(bounds: lineto_geom::Rect) -> bool {
    bounds.width().is_finite()
        && bounds.height().is_finite()
        && bounds.width() > 0.0
        && bounds.height() > 0.0
}

fn update_frame_assignments(doc: &mut Document, moved: &[ElementId]) -> bool {
    let store = doc.elements();
    let frames: Vec<_> = store.frames_topmost_first().collect();
    if frames.is_empty() {
        return false;
    }
    // 画框移动或缩放后，也要把新罩住的无归属对象纳入归属。
    let frames_changed = frames.iter().any(|(id, _)| moved.contains(id));
    let affected: HashSet<_> = moved
        .iter()
        .copied()
        .chain(moved.iter().flat_map(|&id| store.arrows_bound_to(id)))
        .collect();
    let candidates = if frames_changed {
        store.iter().map(|e| e.id).collect::<Vec<_>>()
    } else {
        let mut ids: Vec<_> = affected.iter().copied().collect();
        // Member lists retain the prior drawing-order insertion semantics.
        ids.sort_unstable_by_key(|&id| store.position(id));
        ids
    };
    let updates: Vec<_> = candidates
        .into_iter()
        .filter_map(|id| {
            let element = store.get(id)?;
            if matches!(element.kind, ElementKind::Frame { .. }) || store.container_of(id).is_some()
            {
                return None;
            }
            let previous = store.frame_of(id);
            if !affected.contains(&id) && !(frames_changed && previous.is_none()) {
                return None;
            }
            let bounds = store.content_bounds(element)?;
            if previous
                .is_some_and(|(frame, rect)| moved.contains(&frame) || rect.intersects(bounds))
            {
                return None;
            }
            let owner = frames
                .iter()
                .find(|(frame_id, frame)| {
                    store.element_layer(*frame_id) == store.element_layer(id)
                        && frame.contains_rect(bounds)
                })
                .map(|(id, _)| *id);
            (previous.map(|(id, _)| id) != owner).then_some((id, owner))
        })
        .collect();
    let changed = !updates.is_empty();
    for (id, owner) in updates {
        doc.elements_mut().set_frame_owner(id, owner);
    }
    changed
}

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

    fn add_rect(session: &mut Session, bounds: Rect) -> ElementId {
        session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds,
            style: Style::default(),
        });
        session.selection().ids()[0]
    }

    /// 创建共享起点的两根箭头，返回源形状、两个目标形状和两根箭头。
    fn shared_group(
        session: &mut Session,
    ) -> (ElementId, ElementId, ElementId, ElementId, ElementId) {
        let source = add_rect(session, Rect::new(0.0, 0.0, 200.0, 100.0));
        let right = add_rect(session, Rect::new(450.0, 0.0, 550.0, 100.0));
        let top = add_rect(session, Rect::new(50.0, -200.0, 150.0, -100.0));
        let fixed = ArrowEndpoint::Fixed {
            target: source,
            direction: Point::new(1.0, 0.0),
        };
        session.execute(Command::AddArrow {
            start: ArrowEndpoint::Bound(source),
            end: ArrowEndpoint::Bound(right),
            style: Style::default(),
        });
        let first = session.selection().ids()[0];
        session.execute(Command::AddArrowWithSharedStart {
            existing_id: first,
            start: fixed,
            end: ArrowEndpoint::Bound(top),
            style: Style::default(),
        });
        let second = session.selection().ids()[0];
        (source, right, top, first, second)
    }

    fn arrow_route_points(session: &Session, id: ElementId) -> Option<Vec<Point>> {
        let element = session.doc().elements().get(id)?;
        let ElementKind::Arrow { start, end, .. } = &element.kind else {
            return None;
        };
        session.doc().elements().arrow_route_for(id, *start, *end)
    }

    #[test]
    fn change_receipt_matches_bound_arrow_move_and_inverse_history() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 0.0);
        let b = add_shape(&mut session, 300.0);
        session.execute(Command::AddArrow {
            start: ArrowEndpoint::Bound(a),
            end: ArrowEndpoint::Bound(b),
            style: Style::default(),
        });
        let arrow = session.selection().ids()[0];
        let before = session.doc().clone();
        let before_version = session.doc_version();
        session.execute_batch(vec![
            Command::Translate {
                ids: vec![a],
                dx: 20.0,
                dy: 0.0,
            },
            Command::Translate {
                ids: vec![a],
                dx: 10.0,
                dy: 0.0,
            },
        ]);
        let change = session.last_change().expect("receipt").clone();
        let actual: Vec<_> = session
            .doc()
            .elements()
            .iter()
            .filter(|e| before.elements().get(e.id) != Some(e))
            .map(|e| e.id)
            .collect();
        assert_eq!(actual, vec![a]);
        assert_eq!(change.modified, actual);
        assert_eq!(change.invalidated, vec![a, arrow]);
        assert!(change.relations_changed.is_empty());
        assert_eq!(change.before, before_version);
        assert_eq!(change.after, session.doc_version());
        session.undo();
        let undo = session.last_change().expect("inverse receipt");
        assert_eq!(undo.before, change.after);
        assert_eq!(undo.after, change.before);
        assert_eq!(undo.modified, change.modified);
        assert!(before.elements().iter().eq(session.doc().elements().iter()));
        session.redo();
        assert_eq!(session.last_change(), Some(&change));
        session.load(Document::new());
        assert!(
            session
                .last_change()
                .is_some_and(|c| c.replaced && c.session == change.session)
        );
        let mut other = Session::new();
        other.load(Document::new());
        assert_ne!(other.last_change().map(|c| c.session), Some(change.session));
    }

    #[test]
    fn change_receipt_tracks_frame_adoption_and_cascade_deletion() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 0.0);
        let b = add_shape(&mut session, 300.0);
        session.execute(Command::AddFrame {
            bounds: Rect::new(-10.0, 90.0, 200.0, 180.0),
        });
        let frame = session.selection().ids()[0];
        let add = session.last_change().expect("added frame");
        assert_eq!(add.added, vec![frame]);
        assert_eq!(add.relations_changed, vec![a, frame]);
        assert_eq!(add.invalidated, vec![a, frame]);
        session.execute(Command::AddArrow {
            start: ArrowEndpoint::Bound(a),
            end: ArrowEndpoint::Bound(b),
            style: Style::default(),
        });
        let arrow = session.selection().ids()[0];
        session.execute(Command::Delete { ids: vec![a] });
        let delete = session.last_change().expect("deletion receipt");
        assert_eq!(delete.removed, vec![a, arrow]);
        assert_eq!(delete.modified, vec![frame]);
        assert!(
            !session
                .doc()
                .elements()
                .iter()
                .any(|e| e.id == a || e.id == arrow)
        );
        session.undo();
        assert_eq!(
            session.last_change().expect("restored objects").added,
            vec![a, arrow]
        );
    }

    #[test]
    fn containers_move_copy_and_unparent_through_one_undo_each() -> Result<(), &'static str> {
        use lineto_doc::ParentRelation;
        let mut s = Session::new();
        let parent = add_shape(&mut s, 0.0);
        let child = add_shape(&mut s, 200.0);
        let grandchild = add_shape(&mut s, 400.0);
        s.execute(Command::AddArrow {
            start: ArrowEndpoint::Bound(parent),
            end: ArrowEndpoint::Bound(grandchild),
            style: Style::default(),
        });
        let arrow = s.selection().ids()[0];
        assert!(matches!(
            s.execute_batch(vec![
                Command::SetContainer {
                    child,
                    parent: Some(parent)
                },
                Command::SetContainer {
                    child: grandchild,
                    parent: Some(child)
                },
                Command::SetContainer {
                    child: arrow,
                    parent: Some(parent)
                },
            ]),
            CommandOutcome::Applied { .. }
        ));
        assert_eq!(
            s.last_change()
                .ok_or("relationship receipt")?
                .relations_changed,
            vec![parent, child, grandchild, arrow]
        );
        let before = s.doc_version();
        s.execute(Command::Translate {
            ids: vec![parent, child, grandchild, child],
            dx: 50.0,
            dy: 0.0,
        });
        for (id, x) in [(parent, 50.0), (child, 250.0), (grandchild, 450.0)] {
            assert_eq!(
                s.doc()
                    .elements()
                    .get(id)
                    .ok_or("missing moved item")?
                    .bounds()
                    .min_x,
                x
            );
        }
        assert_eq!(
            s.last_change().ok_or("move receipt")?.modified,
            vec![parent, child, grandchild]
        );
        assert!(
            s.last_change()
                .ok_or("route invalidation")?
                .invalidated
                .contains(&arrow)
        );
        s.undo();
        assert_eq!(s.doc_version(), before);
        let fragment = s.copy_fragment(&[parent, child]).ok_or("copy failed")?;
        assert_eq!(fragment.len(), 4);
        let mut dest = Session::new();
        dest.execute(Command::CreateDocumentLayer {
            name: "副本".into(),
        });
        let layer = dest.last_change().ok_or("layer receipt")?.layers_changed[0];
        let landing = add_shape(&mut dest, 900.0);
        assert!(matches!(
            dest.execute(Command::PasteFragment {
                fragment,
                layer,
                dx: 12.0,
                dy: 0.0
            }),
            CommandOutcome::Applied { .. }
        ));
        let p = dest.selection().ids();
        let (new_parent, new_child) = (p[0], p[1]);
        let store = dest.doc().elements();
        assert_ne!(new_parent, landing);
        assert_eq!(
            store.parent_of(new_child),
            Some(ParentRelation::Container(new_parent))
        );
        assert!(p.iter().all(|&id| store.element_layer(id) == layer));
        let copied_arrow = p
            .iter()
            .find_map(|&id| match store.get(id)?.kind {
                ElementKind::Arrow { start, end, .. } => Some((start, end)),
                _ => None,
            })
            .ok_or("missing copied arrow")?;
        assert_eq!(copied_arrow.0, ArrowEndpoint::Bound(new_parent));
        assert_ne!(copied_arrow.1, ArrowEndpoint::Bound(grandchild));
        assert!(
            copied_arrow
                .1
                .binding()
                .is_some_and(|id| store.container_of(id) == Some(new_child))
        );
        assert!(store.valid_relationships());
        dest.undo();
        assert_eq!(dest.doc().elements().len(), 1);
        dest.redo();
        assert_eq!(
            dest.doc().elements().container_of(new_child),
            Some(new_parent)
        );
        let external = s.execute(Command::AddArrow {
            start: ArrowEndpoint::Bound(parent),
            end: ArrowEndpoint::Free(Point::new(700.0, 132.0)),
            style: Style::default(),
        });
        assert!(matches!(external, CommandOutcome::Applied { .. }));
        let external = s.selection().ids()[0];
        s.execute(Command::Delete { ids: vec![parent] });
        let store = s.doc().elements();
        assert!(store.get(parent).is_none() && store.get(external).is_none());
        assert_eq!(store.parent_of(child), None);
        assert_eq!(store.parent_of(arrow), None);
        assert!(
            matches!(store.get(arrow).map(|e| &e.kind), Some(ElementKind::Arrow { start: ArrowEndpoint::Free(p), end: ArrowEndpoint::Bound(id), .. }) if *p == Point::new(140.0,132.0) && *id == grandchild)
        );
        assert_eq!(
            store.parent_of(grandchild),
            Some(ParentRelation::Container(child))
        );
        s.undo();
        assert_eq!(
            s.doc().elements().parent_of(child),
            Some(ParentRelation::Container(parent))
        );
        assert!(s.doc().elements().get(arrow).is_some());
        Ok(())
    }

    #[test]
    fn frame_keeps_legacy_ownership_while_nested_objects_inherit_its_clip()
    -> Result<(), &'static str> {
        use lineto_doc::ParentRelation;
        let mut s = Session::new();
        let parent = add_shape(&mut s, 0.0);
        let child = add_shape(&mut s, 500.0);
        let other = add_shape(&mut s, 1000.0);
        let clip = Rect::new(-20.0, 80.0, 170.0, 185.0);
        s.execute(Command::AddFrame { bounds: clip });
        let frame = s.selection().ids()[0];
        assert_eq!(
            s.doc().elements().parent_of(parent),
            Some(ParentRelation::Frame(frame))
        );
        assert_eq!(
            s.execute(Command::SetContainer {
                child: parent,
                parent: Some(other)
            }),
            CommandOutcome::Rejected {
                reason: "multiple_parents"
            }
        );
        s.execute(Command::SetContainer {
            child,
            parent: Some(parent),
        });
        assert_eq!(s.doc().elements().clip_of(child), Some(clip));
        assert!(s.doc().elements().frame_of(child).is_none());
        let t = crate::HitTolerance::default();
        assert_eq!(crate::hit_test(s.doc(), Point::new(560.0, 132.0), &t), None);
        s.execute(Command::SetLocked {
            ids: vec![parent],
            locked: true,
        });
        assert!(s.doc().elements().is_locked(child));
        assert_eq!(
            s.execute(Command::SetText {
                id: child,
                text: "blocked".into()
            }),
            CommandOutcome::Rejected { reason: "locked" }
        );
        s.undo();
        s.execute(Command::Translate {
            ids: vec![frame, child],
            dx: 20.0,
            dy: 0.0,
        });
        let store = s.doc().elements();
        assert_eq!(
            store.get(child).ok_or("missing child")?.bounds().min_x,
            520.0
        );
        assert_eq!(
            store.clip_of(child),
            Some(Rect::new(0.0, 80.0, 190.0, 185.0))
        );
        assert!(
            s.last_change()
                .ok_or("move receipt")?
                .invalidated
                .contains(&child)
        );
        s.execute(Command::Delete { ids: vec![frame] });
        assert_eq!(s.doc().elements().parent_of(parent), None);
        assert_eq!(
            s.doc().elements().parent_of(child),
            Some(ParentRelation::Container(parent))
        );
        assert_eq!(
            crate::hit_test(s.doc(), Point::new(560.0, 132.0), &t),
            Some(child)
        );
        s.undo();
        assert_eq!(crate::hit_test(s.doc(), Point::new(560.0, 132.0), &t), None);
        Ok(())
    }

    #[test]
    fn locked_container_member_aborts_layer_batch_without_touching_saved_state_or_redo()
    -> Result<(), &'static str> {
        let mut s = Session::new();
        let parent = add_shape(&mut s, 0.0);
        let child = add_shape(&mut s, 200.0);
        s.execute(Command::SetContainer {
            child,
            parent: Some(parent),
        });
        s.execute(Command::SetLocked {
            ids: vec![child],
            locked: true,
        });
        s.execute(Command::CreateDocumentLayer {
            name: "对象".into(),
        });
        let layer = s.last_change().ok_or("layer receipt")?.layers_changed[0];
        s.mark_saved();
        s.execute(Command::Translate {
            ids: vec![parent],
            dx: 5.0,
            dy: 0.0,
        });
        assert!(!s.has_unsaved_changes());
        s.execute(Command::SetText {
            id: parent,
            text: "重做".into(),
        });
        s.undo();
        s.selection_mut().set(vec![parent, child]);
        let version = s.doc_version();
        let receipt = s.last_change().cloned();
        assert_eq!(
            s.execute_batch(vec![
                Command::SetText {
                    id: parent,
                    text: "临时".into()
                },
                Command::MoveToDocumentLayer {
                    ids: vec![parent],
                    layer
                },
            ]),
            CommandOutcome::Rejected { reason: "locked" }
        );
        assert_eq!(s.doc_version(), version);
        assert_eq!(s.last_change(), receipt.as_ref());
        assert_eq!(s.selection().ids(), &[parent, child]);
        assert!(!s.has_unsaved_changes() && s.history().can_redo());
        assert_eq!(s.doc().elements().element_layer(parent), LayerId::DEFAULT);
        assert_eq!(s.doc().elements().container_of(child), Some(parent));
        s.redo();
        assert!(
            matches!(s.doc().elements().get(parent).map(|e| &e.kind), Some(ElementKind::Shape { text, .. }) if text == "重做")
        );
        Ok(())
    }

    #[test]
    fn implicit_frame_adoption_has_a_distinct_undo_version() {
        for batch in [false, true] {
            let mut session = Session::new();
            let shape = add_shape(&mut session, 0.0);
            session.execute(Command::AddFrame {
                bounds: Rect::new(290.0, 90.0, 460.0, 180.0),
            });
            let frame = session.selection().ids()[0];
            session.begin_translation(shape);
            session.execute(Command::Translate {
                ids: vec![shape],
                dx: 300.0,
                dy: 0.0,
            });
            let before = session.doc_version();
            assert_eq!(session.doc().elements().frame_of(shape), None);
            let receipt = session.last_change().cloned();
            let settings = lineto_doc::DocumentSettings {
                background: Some([0, 0, 0, 0]),
                ..Default::default()
            };
            assert_eq!(
                session.execute_batch(vec![
                    Command::SetDocumentSettings(settings),
                    Command::SetDocumentSettings(Default::default()),
                ]),
                CommandOutcome::Unchanged
            );
            assert_eq!(session.doc_version(), before);
            assert_eq!(session.last_change(), receipt.as_ref());
            assert_eq!(session.doc().elements().frame_of(shape), None);
            let command = Command::SetText {
                id: shape,
                text: "after drag".into(),
            };
            if batch {
                session.execute_batch(vec![command]);
            } else {
                session.execute(command);
            }
            let after = session.doc_version();
            assert_eq!(
                session.last_change().expect("adoption and text").before,
                before
            );
            session.undo();
            assert_eq!(
                session.doc().elements().frame_of(shape).map(|(id, _)| id),
                Some(frame)
            );
            assert_ne!(session.doc_version(), before);
            assert_ne!(session.doc_version(), after);
            session.redo();
            assert_eq!(session.doc_version(), after);
            session.undo();
            session.undo();
            assert_eq!(session.doc().elements().frame_of(shape), None);
            assert_eq!(
                session
                    .doc()
                    .elements()
                    .get(shape)
                    .expect("restored shape")
                    .bounds()
                    .min_x,
                0.0
            );
        }
    }

    #[test]
    fn document_settings_are_atomic_undoable_and_distinct_from_object_changes() {
        use lineto_doc::{DocumentGrid, DocumentSettings};
        let mut session = Session::new();
        let id = add_shape(&mut session, 0.0);
        let old_version = session.doc_version();
        let old_receipt = session.last_change().cloned();
        let initial = session.doc().settings();
        let settings = DocumentSettings {
            page: Some(Rect::new(-20.0, -10.0, 500.0, 320.0)),
            background: Some([18, 30, 90, 0]),
            grid: Some(DocumentGrid {
                origin: Point::new(1.0, 2.0),
                spacing: 12.0,
            }),
        };
        let invalid = DocumentSettings {
            page: Some(Rect::new(-f64::MAX, 0.0, f64::MAX, 1.0)),
            ..settings
        };
        assert_eq!(
            session.execute_batch(vec![
                Command::SetDocumentSettings(settings),
                Command::SetDocumentSettings(invalid)
            ]),
            CommandOutcome::Rejected {
                reason: "invalid_document_settings"
            }
        );
        assert_eq!(session.doc().settings(), initial);
        assert_eq!(session.doc_version(), old_version);
        assert_eq!(session.last_change(), old_receipt.as_ref());
        assert_eq!(
            session.execute_batch(vec![
                Command::SetDocumentSettings(settings),
                Command::SetDocumentSettings(initial)
            ]),
            CommandOutcome::Unchanged
        );
        assert_eq!(session.doc_version(), old_version);
        for batch in [true, false] {
            // Undo clears selection; verify each settings entrypoint preserves it.
            session.selection_mut().set(vec![id]);
            let command = Command::SetDocumentSettings(settings);
            let outcome = if batch {
                session.execute_batch(vec![command])
            } else {
                session.execute(command)
            };
            assert_eq!(
                outcome,
                CommandOutcome::Applied {
                    changed: Vec::new()
                }
            );
            assert_eq!(session.doc().settings(), settings);
            assert_eq!(session.selection().ids(), &[id]);
            let receipt = session.last_change().expect("settings receipt");
            assert!(receipt.settings_changed);
            assert!(
                receipt.modified.is_empty()
                    && receipt.added.is_empty()
                    && receipt.removed.is_empty()
            );
            let receipt = receipt.clone();
            assert_eq!(
                session.execute(Command::SetDocumentSettings(settings)),
                CommandOutcome::Unchanged
            );
            assert_eq!(session.last_change(), Some(&receipt));
            session.undo();
            assert_eq!(session.doc().settings(), initial);
            assert!(
                session
                    .last_change()
                    .expect("undo receipt")
                    .settings_changed
            );
            session.redo();
            assert_eq!(session.doc().settings(), settings);
            session.undo();
        }
    }

    #[test]
    fn rejected_or_net_zero_batches_keep_the_last_commit_receipt() {
        let mut session = Session::new();
        let id = add_shape(&mut session, 0.0);
        let before = session.last_change().cloned();
        let no_change = session.execute_batch(vec![
            Command::Translate {
                ids: vec![id],
                dx: 20.0,
                dy: 0.0,
            },
            Command::Translate {
                ids: vec![id],
                dx: -20.0,
                dy: 0.0,
            },
        ]);
        assert_eq!(no_change, CommandOutcome::Unchanged);
        assert_eq!(session.last_change(), before.as_ref());
        assert_eq!(
            session.execute_batch(vec![Command::Delete {
                ids: vec![ElementId(999)]
            }]),
            CommandOutcome::Rejected {
                reason: "missing_target"
            }
        );
        assert_eq!(session.last_change(), before.as_ref());
        session.undo();
        assert!(session.doc().is_empty());
    }

    #[test]
    fn shared_start_rejects_addition_that_would_hide_another_member() {
        let mut session = Session::new();
        let source = add_rect(&mut session, Rect::new(-50.0, -50.0, 50.0, 50.0));
        let close_target = add_rect(&mut session, Rect::new(190.0, -5.0, 210.0, 5.0));
        let start = ArrowEndpoint::Fixed {
            target: source,
            direction: Point::new(1.0, 0.0),
        };
        session.execute(Command::AddArrow {
            start: ArrowEndpoint::Bound(source),
            end: ArrowEndpoint::Bound(close_target),
            style: Style::default(),
        });
        let first = session.selection().ids()[0];
        session.execute(Command::AddArrowWithSharedStart {
            existing_id: first,
            start,
            end: ArrowEndpoint::Free(Point::new(200.0, 100.0)),
            style: Style::default(),
        });
        let second = session.selection().ids()[0];
        assert_ne!(first, second);
        session.execute(Command::Translate {
            ids: vec![close_target],
            dx: -145.0,
            dy: 0.0,
        });
        let before_route = arrow_route_points(&session, first).expect("旧箭头仍然可见");
        let before = session.doc_version();
        let count = session.doc().elements().len();
        let candidate = Command::AddArrowWithSharedStart {
            existing_id: second,
            start,
            end: ArrowEndpoint::Free(Point::new(200.0, -100.0)),
            style: Style::default(),
        };
        assert!(matches!(
            session.preview_arrow_change(&candidate),
            Err("invalid_arrow")
        ));
        session.execute(candidate);
        assert_eq!(session.doc_version(), before, "不能提交遮住旧箭头的新箭头");
        assert_eq!(session.doc().elements().len(), count);
        assert_eq!(arrow_route_points(&session, first), Some(before_route));
        assert_eq!(session.selection().ids(), &[second]);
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

    #[test]
    fn shared_start_membership_and_routes_follow_undo_redo_and_source_move() {
        let mut session = Session::new();
        let (source, _right, _top, first, second) = shared_group(&mut session);
        let route_start = |session: &Session, id: ElementId| {
            arrow_route_points(session, id)
                .and_then(|route| route.first().copied())
                .unwrap_or(Point::new(f64::NAN, f64::NAN))
        };
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
        let initial = route_start(&session, first);
        assert_eq!(route_start(&session, second), initial);
        assert_eq!(initial, Point::new(150.0, 0.0));

        // Undo 撤销第二根共享箭头时，共享关系必须与元素同时消失。
        session.undo();
        assert!(session.doc().elements().get(second).is_none());
        assert!(!session.doc().elements().arrow_start_is_shared(first));
        assert!(!session.doc().elements().arrow_start_is_shared(second));

        // Redo 恢复元素及运行时共享成员关系，重新共同计算。
        session.redo();
        assert!(session.doc().elements().get(second).is_some());
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
        assert_eq!(route_start(&session, first), initial);
        assert_eq!(route_start(&session, second), initial);

        session.execute(Command::Translate {
            ids: vec![source],
            dx: 40.0,
            dy: 20.0,
        });
        let moved_first = route_start(&session, first);
        let moved_second = route_start(&session, second);
        assert_eq!(moved_first, moved_second);
        assert_ne!(moved_first, initial);
        assert!(moved_first.x.is_finite() && moved_first.y.is_finite());
        let bounds = session
            .doc()
            .elements()
            .get(source)
            .map(|element| element.bounds())
            .expect("源形状存在");
        assert!((moved_first.y - bounds.min_y).abs() <= 1e-9);

        // 移动源形状的 Undo/Redo 也必须保持同一个共享组。
        session.undo();
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
        assert_eq!(route_start(&session, first), initial);
        session.redo();
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
        assert_eq!(route_start(&session, first), moved_first);
        assert_eq!(route_start(&session, second), moved_first);
    }

    #[test]
    fn deleting_shared_arrows_and_source_shape_cleans_membership_with_undo_redo() {
        let mut session = Session::new();
        let (_source, _right, _top, first, second) = shared_group(&mut session);
        session.execute(Command::Delete { ids: vec![first] });
        assert!(session.doc().elements().get(first).is_none());
        assert!(!session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
        assert!(arrow_route_points(&session, second).is_some());

        session.undo();
        assert!(session.doc().elements().get(first).is_some());
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
        session.redo();
        assert!(session.doc().elements().get(first).is_none());
        assert!(!session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));

        session.execute(Command::Delete { ids: vec![second] });
        assert!(session.doc().elements().get(second).is_none());
        assert!(!session.doc().elements().arrow_start_is_shared(first));
        assert!(!session.doc().elements().arrow_start_is_shared(second));
        session.undo();
        assert!(session.doc().elements().get(second).is_some());
        assert!(session.doc().elements().arrow_start_is_shared(second));
        session.redo();
        assert!(session.doc().elements().get(second).is_none());
        assert!(!session.doc().elements().arrow_start_is_shared(second));

        let mut source_deleted = Session::new();
        let (source, _right, _top, first, second) = shared_group(&mut source_deleted);
        source_deleted.execute(Command::Delete { ids: vec![source] });
        assert!(source_deleted.doc().elements().get(source).is_none());
        assert!(source_deleted.doc().elements().get(first).is_none());
        assert!(source_deleted.doc().elements().get(second).is_none());
        assert!(!source_deleted.doc().elements().arrow_start_is_shared(first));
        assert!(
            !source_deleted
                .doc()
                .elements()
                .arrow_start_is_shared(second)
        );
        assert!(source_deleted.doc().elements().iter().all(|e| e.is_shape()));
        assert!(
            source_deleted
                .doc()
                .elements()
                .bounds()
                .is_some_and(|bounds| bounds.min_x.is_finite() && bounds.max_x.is_finite())
        );

        source_deleted.undo();
        assert!(source_deleted.doc().elements().get(source).is_some());
        assert!(source_deleted.doc().elements().get(first).is_some());
        assert!(source_deleted.doc().elements().get(second).is_some());
        assert!(source_deleted.doc().elements().arrow_start_is_shared(first));
        assert!(
            source_deleted
                .doc()
                .elements()
                .arrow_start_is_shared(second)
        );
        let restored = arrow_route_points(&source_deleted, first).expect("撤销后应有路线");
        let restored_second = arrow_route_points(&source_deleted, second).expect("撤销后应有路线");
        assert_eq!(restored[0], restored_second[0]);
        assert_eq!(restored[0], Point::new(150.0, 0.0));
        source_deleted.redo();
        assert!(source_deleted.doc().elements().get(source).is_none());
        assert!(source_deleted.doc().elements().get(first).is_none());
        assert!(source_deleted.doc().elements().get(second).is_none());
        assert!(!source_deleted.doc().elements().arrow_start_is_shared(first));
        assert!(
            !source_deleted
                .doc()
                .elements()
                .arrow_start_is_shared(second)
        );
    }

    #[test]
    fn active_split_membership_supports_undo_redo_for_endpoints_and_translate() {
        let mut session = Session::new();
        let (_source, _right, _top, first, second) = shared_group(&mut session);
        let shared_point = Point::new(150.0, 0.0);
        let (stored_start, _) = match &session.doc().elements().get(second).expect("箭头存在").kind
        {
            ElementKind::Arrow { start, end, .. } => (*start, *end),
            _ => panic!("应为箭头"),
        };
        session.execute(Command::SetArrowEndpoints {
            id: second,
            start: stored_start,
            end: ArrowEndpoint::Free(Point::new(320.0, 80.0)),
        });
        assert!(!session.doc().elements().arrow_start_is_shared(second));
        assert!(session.doc().elements().arrow_start_is_shared(first));
        let split_route = arrow_route_points(&session, second).expect("拆分箭头应有路线");
        assert!((split_route[0].x - shared_point.x).abs() <= 1e-9);
        assert!((split_route[0].y - shared_point.y).abs() <= 1e-9);
        let remaining_route = arrow_route_points(&session, first).expect("剩余箭头应有路线");
        assert_eq!(remaining_route[0], Point::new(200.0, 50.0));

        session.undo();
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
        assert!(matches!(
            arrow_route_points(&session, second).map(|route| route[0]),
            Some(point) if (point.x - shared_point.x).abs() <= 1e-9
                && (point.y - shared_point.y).abs() <= 1e-9
        ));
        session.redo();
        assert!(!session.doc().elements().arrow_start_is_shared(second));
        assert!(session.doc().elements().arrow_start_is_shared(first));
        let redone = arrow_route_points(&session, second).expect("重做后拆分箭头应有路线");
        assert!((redone[0].x - shared_point.x).abs() <= 1e-9);
        assert!((redone[0].y - shared_point.y).abs() <= 1e-9);

        let mut translated = Session::new();
        let source = add_rect(&mut translated, Rect::new(0.0, 0.0, 200.0, 100.0));
        let fixed = ArrowEndpoint::Fixed {
            target: source,
            direction: Point::new(0.0, 1.0),
        };
        translated.execute(Command::AddArrow {
            start: ArrowEndpoint::Bound(source),
            end: ArrowEndpoint::Free(Point::new(300.0, 50.0)),
            style: Style::default(),
        });
        let first = translated.selection().ids()[0];
        translated.execute(Command::AddArrowWithSharedStart {
            existing_id: first,
            start: fixed,
            end: ArrowEndpoint::Free(Point::new(100.0, -150.0)),
            style: Style::default(),
        });
        let second = translated.selection().ids()[0];
        let initial = arrow_route_points(&translated, first)
            .and_then(|route| route.first().copied())
            .expect("初始共享起点");
        assert_eq!(initial, Point::new(150.0, 0.0));
        assert!(translated.doc().elements().arrow_start_is_shared(second));

        translated.execute(Command::Translate {
            ids: vec![second],
            dx: 30.0,
            dy: 0.0,
        });
        assert!(!translated.doc().elements().arrow_start_is_shared(second));
        assert!(translated.doc().elements().arrow_start_is_shared(first));
        let translated_route =
            arrow_route_points(&translated, second).expect("平移拆分箭头应有路线");
        assert_eq!(translated_route[0], Point::new(100.0, 100.0));
        assert_eq!(
            arrow_route_points(&translated, first).expect("剩余箭头应有路线")[0],
            Point::new(200.0, 50.0)
        );

        translated.undo();
        assert!(translated.doc().elements().arrow_start_is_shared(first));
        assert!(translated.doc().elements().arrow_start_is_shared(second));
        assert_eq!(
            arrow_route_points(&translated, first).expect("撤销后路线")[0],
            initial
        );
        assert_eq!(
            arrow_route_points(&translated, second).expect("撤销后路线")[0],
            initial
        );
        translated.redo();
        assert!(!translated.doc().elements().arrow_start_is_shared(second));
        assert!(translated.doc().elements().arrow_start_is_shared(first));
        assert_eq!(
            arrow_route_points(&translated, second).expect("重做后路线")[0],
            Point::new(100.0, 100.0)
        );
        assert_eq!(
            arrow_route_points(&translated, first).expect("重做后路线")[0],
            Point::new(200.0, 50.0)
        );
    }

    #[test]
    fn copy_paste_does_not_pollute_shared_membership_or_original_group() {
        let mut session = Session::new();
        let (source, right, top, first, second) = shared_group(&mut session);
        let initial = arrow_route_points(&session, first).expect("初始路线")[0];
        assert_eq!(initial, Point::new(150.0, 0.0));

        let single = session.copy_elements(&[second]).expect("复制单根箭头");
        assert_eq!(single.len(), 1);
        match &single[0].kind {
            ElementKind::Arrow { start, end, .. } => {
                assert!(matches!(start, ArrowEndpoint::Free(_)));
                assert!(matches!(end, ArrowEndpoint::Free(_)));
            }
            _ => panic!("应复制出箭头"),
        }
        session.execute(Command::Paste {
            elements: single,
            dx: 50.0,
            dy: 30.0,
        });
        let pasted_single = session.selection().ids()[0];
        assert!(
            !session
                .doc()
                .elements()
                .arrow_start_is_shared(pasted_single)
        );
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
        assert!(arrow_route_points(&session, pasted_single).is_some());

        let full: Vec<ElementId> = vec![source, right, top, first, second];
        let snapshot = session.copy_elements(&full).expect("复制完整共享组");
        session.execute(Command::Paste {
            elements: snapshot,
            dx: 400.0,
            dy: 300.0,
        });
        let new_ids = session.selection().ids().to_vec();
        assert_eq!(new_ids.len(), full.len());
        let new_arrows: Vec<ElementId> = new_ids
            .iter()
            .copied()
            .filter(|id| {
                matches!(
                    session.doc().elements().get(*id).map(|e| &e.kind),
                    Some(ElementKind::Arrow { .. })
                )
            })
            .collect();
        assert_eq!(new_arrows.len(), 2);
        for id in &new_arrows {
            assert!(!session.doc().elements().arrow_start_is_shared(*id));
            match &session.doc().elements().get(*id).expect("新箭头存在").kind {
                ElementKind::Arrow {
                    start:
                        ArrowEndpoint::Fixed {
                            target: new_target, ..
                        },
                    ..
                } => assert!(new_ids.contains(new_target)),
                _ => panic!("完整组复制应重映射 Fixed 目标"),
            }
        }
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
        let new_start_before = arrow_route_points(&session, new_arrows[0]).expect("新箭头路线")[0];
        session.execute(Command::Translate {
            ids: vec![source],
            dx: 40.0,
            dy: 20.0,
        });
        assert_eq!(
            arrow_route_points(&session, new_arrows[0]).expect("新箭头路线")[0],
            new_start_before,
            "新粘贴箭头不能加入旧共享组"
        );
        let moved_old = arrow_route_points(&session, first).expect("旧箭头路线")[0];
        assert_eq!(
            arrow_route_points(&session, second).expect("旧箭头路线")[0],
            moved_old
        );
        assert_ne!(moved_old, initial);
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert!(session.doc().elements().arrow_start_is_shared(second));
    }

    #[test]
    fn document_clone_preserves_shared_metadata_independently() {
        let mut session = Session::new();
        let (source, _right, _top, first, second) = shared_group(&mut session);
        let initial = arrow_route_points(&session, first).expect("原文档路线")[0];
        let mut cloned = session.doc().clone();
        assert!(cloned.elements().arrow_start_is_shared(first));
        assert!(cloned.elements().arrow_start_is_shared(second));
        let (start, end) = match &cloned.elements().get(first).expect("克隆箭头").kind {
            ElementKind::Arrow { start, end, .. } => (*start, *end),
            _ => panic!("应为箭头"),
        };
        assert_eq!(
            cloned.elements().arrow_route(start, end).expect("克隆路线")[0],
            initial
        );
        if let Some(element) = cloned.elements_mut().get_mut(source)
            && let ElementKind::Shape { bounds, .. } = &mut element.kind
        {
            *bounds = Rect::new(40.0, 20.0, 240.0, 120.0);
        }
        let (start, end) = match &cloned.elements().get(first).expect("克隆箭头").kind {
            ElementKind::Arrow { start, end, .. } => (*start, *end),
            _ => panic!("应为箭头"),
        };
        let moved = cloned.elements().arrow_route(start, end).expect("克隆路线")[0];
        assert_ne!(moved, initial);
        assert!(cloned.elements().arrow_start_is_shared(first));
        assert_eq!(
            arrow_route_points(&session, first).expect("原文档不变")[0],
            initial
        );
        assert!(session.doc().elements().arrow_start_is_shared(first));

        cloned.delete(source);
        assert!(!cloned.elements().arrow_start_is_shared(first));
        assert!(!cloned.elements().arrow_start_is_shared(second));
        assert!(cloned.elements().get(first).is_none());
        assert!(session.doc().elements().get(first).is_some());
        assert!(session.doc().elements().arrow_start_is_shared(first));
        assert_eq!(
            arrow_route_points(&session, first).expect("原文档仍共享")[0],
            initial
        );
    }

    #[test]
    fn command_outcome_reports_applied_unchanged_and_rejected() {
        let mut session = Session::new();
        let bounds = Rect::new(100.0, 100.0, 240.0, 164.0);
        let outcome = session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds,
            style: Style::default(),
        });
        let id = match outcome {
            CommandOutcome::Applied { changed } => {
                assert_eq!(changed, vec![session.selection().ids()[0]]);
                changed[0]
            }
            other => panic!("新建应生效：{other:?}"),
        };
        let revision = session.history().revision();

        let same_style = session.execute(Command::SetStyle {
            id,
            style: Style::default(),
        });
        assert_eq!(same_style, CommandOutcome::Unchanged);
        assert_eq!(session.history().revision(), revision);

        let locked = session.execute(Command::SetLocked {
            ids: vec![id],
            locked: true,
        });
        assert!(matches!(locked, CommandOutcome::Applied { .. }));
        let after_lock = session.history().revision();
        let rejected = session.execute(Command::SetStyle {
            id,
            style: Style::default(),
        });
        assert_eq!(rejected, CommandOutcome::Rejected { reason: "locked" });
        assert_eq!(session.history().revision(), after_lock);

        let missing = session.execute(Command::Resize {
            id: ElementId(999),
            bounds: Rect::new(0.0, 0.0, 140.0, 64.0),
        });
        assert_eq!(
            missing,
            CommandOutcome::Rejected {
                reason: "missing_target"
            }
        );
    }

    #[test]
    fn batch_is_one_undo_step_and_skips_unchanged_commands() {
        let mut session = Session::new();
        let id = add_rect(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
        let style = Style {
            stroke_width: 3.0,
            ..Default::default()
        };
        let before_version = session.doc_version();
        let before_revision = session.history().revision();

        let outcome = session.execute_batch(vec![
            Command::Translate {
                ids: vec![id],
                dx: 20.0,
                dy: 5.0,
            },
            Command::SetStyle {
                id,
                style: style.clone(),
            },
        ]);
        match outcome {
            CommandOutcome::Applied { changed } => {
                assert_eq!(changed, vec![id, id]);
            }
            other => panic!("整批应生效：{other:?}"),
        }
        let after_version = session.doc_version();
        assert_ne!(after_version, before_version, "整批只推进一次修订号");
        let element = session.doc().elements().get(id).expect("元素保留");
        assert_eq!(element.style, style);
        match &element.kind {
            ElementKind::Shape { bounds, .. } => {
                assert_eq!(*bounds, Rect::new(20.0, 5.0, 160.0, 69.0))
            }
            other => panic!("图形类型被改变：{other:?}"),
        }

        session.undo();
        assert_eq!(session.history().revision(), before_revision);
        assert_eq!(session.doc_version(), before_version);
        let restored = session.doc().elements().get(id).expect("撤销后元素保留");
        assert_eq!(restored.style, Style::default());
        match &restored.kind {
            ElementKind::Shape { bounds, .. } => {
                assert_eq!(*bounds, Rect::new(0.0, 0.0, 140.0, 64.0))
            }
            other => panic!("撤销后图形类型被改变：{other:?}"),
        }
        session.redo();
        let redone = session.doc().elements().get(id).expect("重做后元素保留");
        assert_eq!(redone.style, style);
    }

    #[test]
    fn rejected_batch_preserves_document_history_and_redo_stack() {
        let mut session = Session::new();
        let id = add_rect(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
        session.execute(Command::Translate {
            ids: vec![id],
            dx: 50.0,
            dy: 0.0,
        });
        session.undo();
        assert!(session.history().can_redo());
        let before_doc = session.doc().clone();
        let before_revision = session.history().revision();
        let count = session.doc().elements().len();

        let outcome = session.execute_batch(vec![
            Command::Translate {
                ids: vec![id],
                dx: 10.0,
                dy: 10.0,
            },
            Command::Delete {
                ids: vec![ElementId(999)],
            },
        ]);
        assert_eq!(
            outcome,
            CommandOutcome::Rejected {
                reason: "missing_target"
            }
        );
        assert_eq!(session.history().revision(), before_revision);
        assert!(session.history().can_redo(), "失败的批次不能清空重做");
        assert_eq!(session.doc().elements().len(), count);
        assert_eq!(
            session.doc().elements().get(id),
            before_doc.elements().get(id),
            "批内已规划的第一条也不能写入文档"
        );
    }

    #[test]
    fn empty_or_all_unchanged_batch_is_rejected_without_history() {
        let mut session = Session::new();
        let id = add_rect(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
        let before_revision = session.history().revision();

        assert_eq!(session.execute_batch(Vec::new()), CommandOutcome::Unchanged);
        assert_eq!(
            session.execute_batch(vec![Command::SetStyle {
                id,
                style: Style::default(),
            }]),
            CommandOutcome::Unchanged
        );
        assert_eq!(session.history().revision(), before_revision);
    }

    #[test]
    fn applied_batch_ends_active_translation_without_merging_history() {
        let mut session = Session::new();
        let a = add_rect(&mut session, Rect::new(0.0, 0.0, 140.0, 64.0));
        let b = add_rect(&mut session, Rect::new(300.0, 0.0, 440.0, 64.0));
        session.begin_translation(a);
        session.execute(Command::Translate {
            ids: vec![a],
            dx: 5.0,
            dy: 0.0,
        });
        assert!(matches!(
            session.execute(Command::Translate {
                ids: vec![a],
                dx: 5.0,
                dy: 0.0
            }),
            CommandOutcome::Applied { .. }
        ));

        let outcome = session.execute_batch(vec![Command::SetStyle {
            id: b,
            style: Style::default(),
        }]);
        assert_eq!(outcome, CommandOutcome::Unchanged);
        let style = Style {
            stroke_width: 2.0,
            ..Default::default()
        };
        assert!(matches!(
            session.execute_batch(vec![Command::SetStyle { id: b, style }]),
            CommandOutcome::Applied { .. }
        ));
        assert!(session.translation.is_none());
        assert_eq!(session.selection().ids(), &[b]);
        session.undo();
        assert_eq!(
            session.doc().elements().get(a).map(|e| e.bounds().min_x),
            Some(10.0)
        );
        session.undo();
        assert_eq!(
            session.doc().elements().get(a).map(|e| e.bounds().min_x),
            Some(0.0)
        );
    }
    #[test]
    fn batch_rejects_mixed_locked_targets_without_writing() {
        let mut session = Session::new();
        let a = add_shape(&mut session, 0.0);
        let b = add_shape(&mut session, 300.0);
        session.execute(Command::SetLocked {
            ids: vec![b],
            locked: true,
        });
        session.execute(Command::Translate {
            ids: vec![a],
            dx: 5.0,
            dy: 0.0,
        });
        session.undo();
        let before = session.doc().elements().get(a).cloned();
        let version = session.doc_version();
        for command in [
            Command::Translate {
                ids: vec![a, b],
                dx: 40.0,
                dy: 0.0,
            },
            Command::Delete { ids: vec![a, b] },
        ] {
            assert_eq!(
                session.execute_batch(vec![command]),
                CommandOutcome::Rejected { reason: "locked" }
            );
            assert_eq!(session.doc().elements().get(a), before.as_ref());
            assert_eq!(session.doc_version(), version);
            assert!(session.history().can_redo());
        }
    }

    #[test]
    fn rejected_batch_does_not_finalize_a_live_frame_assignment() {
        let mut session = Session::new();
        session.execute(Command::AddFrame {
            bounds: Rect::new(0.0, 0.0, 200.0, 200.0),
        });
        let frame = session.selection().ids()[0];
        let shape = add_shape(&mut session, 300.0);
        session.begin_translation(shape);
        session.execute(Command::Translate {
            ids: vec![shape],
            dx: -280.0,
            dy: 0.0,
        });
        assert!(session.doc().elements().frame_of(shape).is_none());
        assert_eq!(
            session.execute_batch(vec![Command::Delete {
                ids: vec![ElementId(999)]
            }]),
            CommandOutcome::Rejected {
                reason: "missing_target"
            }
        );
        assert!(session.doc().elements().frame_of(shape).is_none());
        session.end_translation();
        assert_eq!(
            session.doc().elements().frame_of(shape).map(|(id, _)| id),
            Some(frame)
        );
    }

    #[test]
    fn batch_plans_frame_membership_before_the_next_command() {
        let mut session = Session::new();
        session.execute(Command::AddFrame {
            bounds: Rect::new(0.0, 0.0, 200.0, 200.0),
        });
        let frame = session.selection().ids()[0];
        let shape = add_shape(&mut session, 300.0);
        let before = session.history().revision();
        assert!(matches!(
            session.execute_batch(vec![
                Command::Translate {
                    ids: vec![shape],
                    dx: -280.0,
                    dy: 0.0
                },
                Command::Translate {
                    ids: vec![frame],
                    dx: 300.0,
                    dy: 0.0
                },
            ]),
            CommandOutcome::Applied { .. }
        ));
        let store = session.doc().elements();
        assert_eq!(store.get(shape).map(|e| e.bounds().min_x), Some(320.0));
        assert_eq!(store.frame_of(shape).map(|(id, _)| id), Some(frame));
        assert_eq!(session.history().revision(), before + 1);
        session.undo();
        assert_eq!(session.history().revision(), before);
    }

    #[test]
    fn moving_or_resizing_frame_adopts_unowned_objects() {
        let mut session = Session::new();
        session.execute(Command::AddFrame {
            bounds: Rect::new(0.0, 0.0, 200.0, 200.0),
        });
        let frame = session.selection().ids()[0];
        let outside = add_rect(&mut session, Rect::new(300.0, 40.0, 400.0, 120.0));
        session.execute(Command::Translate {
            ids: vec![frame],
            dx: 200.0,
            dy: 0.0,
        });
        assert_eq!(
            session.doc().elements().frame_of(outside).map(|(id, _)| id),
            Some(frame)
        );
        session.undo();
        assert!(session.doc().elements().frame_of(outside).is_none());
        session.redo();
        assert_eq!(
            session.doc().elements().frame_of(outside).map(|(id, _)| id),
            Some(frame)
        );

        let mut live = Session::new();
        live.execute(Command::AddFrame {
            bounds: Rect::new(0.0, 0.0, 200.0, 200.0),
        });
        let frame = live.selection().ids()[0];
        let outside = add_rect(&mut live, Rect::new(300.0, 40.0, 400.0, 120.0));
        live.begin_translation(frame);
        live.execute(Command::Translate {
            ids: vec![frame],
            dx: 200.0,
            dy: 0.0,
        });
        assert!(live.doc().elements().frame_of(outside).is_none());
        live.end_translation();
        assert_eq!(
            live.doc().elements().frame_of(outside).map(|(id, _)| id),
            Some(frame)
        );

        let mut resized = Session::new();
        resized.execute(Command::AddFrame {
            bounds: Rect::new(0.0, 0.0, 200.0, 200.0),
        });
        let frame = resized.selection().ids()[0];
        let outside = add_rect(&mut resized, Rect::new(260.0, 40.0, 360.0, 100.0));
        resized.execute(Command::Resize {
            id: frame,
            bounds: Rect::new(0.0, 0.0, 400.0, 200.0),
        });
        assert_eq!(
            resized.doc().elements().frame_of(outside).map(|(id, _)| id),
            Some(frame)
        );
    }

    #[test]
    fn new_and_pasted_elements_join_existing_frame() {
        let mut session = Session::new();
        session.execute(Command::AddFrame {
            bounds: Rect::new(0.0, 0.0, 400.0, 300.0),
        });
        let frame = session.selection().ids()[0];
        let inside = add_rect(&mut session, Rect::new(50.0, 50.0, 150.0, 120.0));
        assert_eq!(
            session.doc().elements().frame_of(inside).map(|(id, _)| id),
            Some(frame)
        );

        let outside = add_rect(&mut session, Rect::new(600.0, 50.0, 700.0, 120.0));
        let copied = session.copy_elements(&[outside]).expect("复制画框外矩形");
        session.execute(Command::Paste {
            elements: copied,
            dx: -550.0,
            dy: 0.0,
        });
        let pasted = session.selection().ids()[0];
        assert_eq!(
            session.doc().elements().frame_of(pasted).map(|(id, _)| id),
            Some(frame)
        );
    }

    #[test]
    fn image_resize_rejects_short_side_below_minimum() {
        let image =
            lineto_doc::RasterImage::new("data:image/png;base64,AA==".into(), 3, 1, vec![255; 12])
                .expect("构造图像");
        let mut session = Session::new();
        session.execute(Command::AddImage {
            bounds: Rect::new(0.0, 0.0, 300.0, 100.0),
            data: image.into(),
        });
        let id = session.selection().ids()[0];
        assert_eq!(
            session.execute(Command::Resize {
                id,
                bounds: Rect::new(0.0, 0.0, 32.0, 32.0 / 3.0),
            }),
            CommandOutcome::Rejected {
                reason: "invalid_geometry"
            }
        );
        assert!(matches!(
            session.execute(Command::Resize {
                id,
                bounds: Rect::new(0.0, 0.0, 96.0, 32.0),
            }),
            CommandOutcome::Applied { .. }
        ));
        assert_eq!(
            session.doc().elements().get(id).map(|e| e.bounds()),
            Some(Rect::new(0.0, 0.0, 96.0, 32.0))
        );
    }
}
