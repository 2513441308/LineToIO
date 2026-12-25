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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use lineto_doc::Style;
    use lineto_geom::Rect;

    fn canvas() -> (Session, Vec<ElementId>) {
        let mut session = Session::new();
        let mut ids = Vec::new();
        for x in [0.0, 100.0, 200.0] {
            session.execute(Command::AddShape {
                kind: ShapeKind::Rect,
                bounds: Rect::new(x, 0.0, x + 40.0, 40.0),
                style: Style::default(),
            });
            ids.push(session.selection().ids()[0]);
        }
        session.mark_saved();
        (session, ids)
    }

    #[test]
    fn group_changes_are_reported_for_single_and_batch_with_history() {
        for batch in [false, true] {
            let (mut session, ids) = canvas();
            let members = &ids[..2];
            for grouped in [true, false] {
                let command = if grouped {
                    Command::Group {
                        ids: members.to_vec(),
                    }
                } else {
                    Command::Ungroup { ids: vec![ids[0]] }
                };
                let outcome = if batch {
                    session.execute_batch(vec![command])
                } else {
                    session.execute(command)
                };
                assert!(matches!(outcome, CommandOutcome::Applied { .. }));
                let change = session.last_change().unwrap();
                assert_eq!(change.relations_changed, members);
                assert_eq!(change.invalidated, members);
                assert!(change.modified.is_empty());
                assert_eq!(
                    session.doc().elements().group_of(ids[0]),
                    grouped.then_some(members)
                );
                assert!(session.doc().elements().group_of(ids[2]).is_none());
                assert!(session.has_unsaved_changes());
                session.undo();
                assert!(!session.has_unsaved_changes());
                assert_eq!(
                    session.doc().elements().group_of(ids[0]),
                    (!grouped).then_some(members)
                );
                assert_eq!(session.last_change().unwrap().relations_changed, members);
                session.redo();
                assert_eq!(
                    session.doc().elements().group_of(ids[0]),
                    grouped.then_some(members)
                );
                assert_eq!(session.last_change().unwrap().relations_changed, members);
                session.mark_saved();
            }
        }
    }

    #[test]
    fn group_and_ungroup_dry_runs_preserve_saved_document_and_redo() {
        let (mut session, ids) = canvas();
        for grouped in [false, true] {
            if grouped {
                session.execute(Command::Group {
                    ids: ids[..2].to_vec(),
                });
                session.mark_saved();
            }
            session.execute(Command::Translate {
                ids: vec![ids[2]],
                dx: 1.0,
                dy: 0.0,
            });
            session.undo();
            let before = session.doc_version();
            let command = if grouped {
                Command::Ungroup { ids: vec![ids[0]] }
            } else {
                Command::Group {
                    ids: ids[..2].to_vec(),
                }
            };
            let (outcome, failure) =
                session.execute_resolved_batch(1, false, |_, _, _| Ok(command.clone()));
            assert!(matches!(outcome, CommandOutcome::Applied { .. }));
            assert_eq!(failure, None);
            assert_eq!(session.doc_version(), before);
            assert!(!session.has_unsaved_changes());
            assert!(session.history().can_redo());
            assert_eq!(
                session.doc().elements().group_of(ids[0]),
                grouped.then_some(&ids[..2])
            );
        }
    }

    #[test]
    fn cancelling_or_rejecting_group_batch_preserves_document() {
        let (mut session, ids) = canvas();
        let before = session.doc_version();
        assert!(matches!(
            session.execute_batch(vec![
                Command::Group {
                    ids: ids[..2].to_vec()
                },
                Command::Ungroup { ids: vec![ids[0]] },
            ]),
            CommandOutcome::Unchanged
        ));
        assert_eq!(session.doc_version(), before);
        assert!(matches!(
            session.execute_batch(vec![
                Command::Group {
                    ids: ids[..2].to_vec()
                },
                Command::Delete {
                    ids: vec![ElementId(99999)]
                },
            ]),
            CommandOutcome::Rejected { .. }
        ));
        assert_eq!(session.doc_version(), before);
        assert!(!session.has_unsaved_changes());
        assert!(session.doc().elements().group_of(ids[0]).is_none());
    }
}
