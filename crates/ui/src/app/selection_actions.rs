use super::{Action, LineToIoApp, workspace_dialogs};

impl LineToIoApp {
    pub(super) fn execute_selection_action(&mut self, action: Action) {
        match action {
            Action::Delete => {
                self.session.execute(lineto_engine::Command::Delete {
                    ids: self.session.selection().ids().to_vec(),
                });
            }
            Action::Group | Action::Ungroup => {
                let ids = self.session.selection().ids().to_vec();
                self.session.execute(if action == Action::Group {
                    lineto_engine::Command::Group { ids }
                } else {
                    lineto_engine::Command::Ungroup { ids }
                });
            }
            Action::ToggleLock => {
                self.session.execute(lineto_engine::Command::SetLocked {
                    ids: self.session.selection().ids().to_vec(),
                    locked: !self.selection_is_locked(),
                });
            }
            _ => {}
        }
    }

    pub(super) fn handle_selection_shortcuts(&mut self, ctx: &egui::Context) {
        let (history, delete) = ctx.input(|i| {
            (
                workspace_dialogs::history_shortcut(i),
                Action::Delete.shortcut_pressed(i).then_some(Action::Delete),
            )
        });
        for action in [history, delete].into_iter().flatten() {
            // 禁用的快捷键仍须中断拖动，避免松手误提交。
            if !self.canvas.has_smart_pen_draft() && !action.enabled(&self.session, false) {
                self.canvas.cancel_drag_drafts();
            }
            self.execute_action(ctx, action);
        }
        if let Some(action) = [Action::Ungroup, Action::Group]
            .into_iter()
            .find(|action| ctx.input(|i| action.shortcut_pressed(i)))
        {
            self.execute_action(ctx, action);
        }
    }
}
