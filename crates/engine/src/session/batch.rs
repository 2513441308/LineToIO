use super::*;

impl Session {
    /// 批内每条命令都在前一条规划后的临时文档上继续规划与校验；全部通过后只记录
    /// 一次历史、推进一次修订号，一次撤销即可整体回退。批内无变化的命令跳过；
    /// 任一条被拒绝则整批放弃，文档、历史与重做栈保持不变。不与进行中的拖动合并。
    pub fn execute_batch(&mut self, commands: Vec<Command>) -> CommandOutcome {
        self.execute_resolved_batch(commands.len(), true, |index, _, _| {
            Ok(commands[index].clone())
        })
        .0
    }

    /// Resolve each step against the previous step's planned change, before publishing any of it.
    /// The callback receives IDs produced by the previous step in engine allocation order.
    pub fn execute_resolved_batch(
        &mut self,
        count: usize,
        commit: bool,
        mut resolve: impl FnMut(usize, &Document, &[ElementId]) -> Result<Command, &'static str>,
    ) -> (CommandOutcome, Option<usize>) {
        if current_op().is_none() {
            return with_new_op(|_| self.execute_resolved_batch(count, commit, resolve));
        }
        let before = self.doc_version();
        let finalized = self.finalized_translation();
        let base = finalized.as_ref().unwrap_or(&self.doc);
        let mut working = base.clone();
        let mut changed = Vec::new();
        let mut selection = SelectionChange::Keep;
        let mut previous = Vec::new();
        let mut states = Vec::new();
        for index in 0..count {
            let step = resolve(index, &working, &previous).and_then(|command| {
                validate_batch_targets(&working, &command)?;
                plan_command(&working, &command)
            });
            previous.clear();
            match step {
                Ok(planned) => {
                    tracing::debug!(target: "engine", event = "item.planned", item = index as u64 + 1, result = "ok");
                    working = planned.doc;
                    previous.clone_from(&planned.changed);
                    changed.extend(planned.changed);
                    states.push("planned");
                    if !planned.assign_frames_after.is_empty() {
                        update_frame_assignments(&mut working, &planned.assign_frames_after);
                    }
                    if !matches!(planned.selection, SelectionChange::Keep) {
                        selection = planned.selection;
                    }
                }
                Err("unchanged") => states.push("unchanged"),
                Err(reason) => {
                    finish_items(states, count, Some(index), false, false);
                    self.log_rejected("batch", before, reason);
                    return (CommandOutcome::Rejected { reason }, Some(index));
                }
            }
        }
        // Pending ownership is the batch's starting point, not part of its net
        // effect. A no-op cannot finalize a gesture or change undo/redo.
        let mut change = ChangeSet::new(self.id, before, before);
        change.compare(base, &working);
        if change.is_empty() {
            finish_items(states, count, None, false, true);
            self.log_rejected("batch", before, "unchanged");
            return (CommandOutcome::Unchanged, None);
        }
        if !commit {
            finish_items(states, count, None, false, false);
            return (CommandOutcome::Applied { changed }, None);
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
            doc = after.packed(),
            commit_count = 1u64
        );
        finish_items(states, count, None, true, false);
        (CommandOutcome::Applied { changed }, None)
    }
}

fn finish_items(
    states: Vec<&str>,
    count: usize,
    rejected: Option<usize>,
    committed: bool,
    unchanged: bool,
) {
    for index in 0..count {
        let result = match states.get(index) {
            Some(&"unchanged") => "unchanged",
            Some(_) if committed => "applied",
            Some(_) if unchanged => "unchanged",
            Some(_) => "discarded",
            None if rejected == Some(index) => "rejected",
            None => "skipped",
        };
        tracing::info!(target: "engine", event = "item.finished", item = index as u64 + 1, result);
    }
}
