//! Serialize abandoned-copy cleanup after any in-flight recovery writer.
use super::*;

impl DesktopStorage {
    pub(super) fn retire_recovery(&mut self) {
        if (self.checkpointed.is_some() || self.recovery_task.is_some() || self.recovered.is_some())
            && !self.retired.iter().any(|(id, _)| *id == self.group)
        {
            self.retired.push((self.group, self.recovered.take()));
            self.checkpointed = None;
            self.cleanup_after = Instant::now();
        }
    }

    pub(in crate::app) fn closing(&self) -> bool {
        self.closing.is_some()
    }

    pub(in crate::app) fn needs_cleanup(&self) -> bool {
        self.recovery_task.is_some()
            || self.checkpointed.is_some()
            || self.recovered.is_some()
            || !self.retired.is_empty()
            || self.closing()
    }
}

impl LineToIoApp {
    pub(in crate::app) fn close_document(&mut self, ctx: &egui::Context, op: u64) {
        if self.disk.store.is_some() {
            self.disk.retire_recovery();
            if self.disk.needs_cleanup() {
                self.disk.cleanup_after = Instant::now();
                self.disk.closing = Some(op);
                ctx.request_repaint();
                return;
            }
        }
        self.close_confirmed = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        self.log_document_change(
            DocumentChange::Close.event(),
            op,
            "requested",
            "close_requested",
        );
    }

    pub(super) fn poll_recovery_cleanup(&mut self, ctx: &egui::Context, store: &Store) -> bool {
        if let Some((group, point)) = self.disk.retired.first().cloned() {
            let now = Instant::now();
            if now < self.disk.cleanup_after {
                ctx.request_repaint_after(self.disk.cleanup_after - now);
                return true;
            }
            let store = store.clone();
            self.launch_recovery(ctx, move || {
                store.clear(group)?;
                if let Some(point) = point {
                    store.discard(&point)?;
                }
                Ok(RecoveryResult::Cleared(group))
            });
            return true;
        }
        if let Some(op) = self.disk.closing.take() {
            self.close_document(ctx, op);
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_cleanup_cancels_close_and_can_be_retried() -> Result<(), Box<dyn std::error::Error>> {
        let root =
            std::env::temp_dir().join(format!("lineto-cleanup-failure-{}", std::process::id()));
        std::fs::write(&root, b"not a directory")?;
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.disk.store = Some(Store::new(root.clone()));
        app.disk.scan_startup = false;
        app.disk.checkpointed = Some(app.session.doc_version());
        app.close_document(&ctx, lineto_log::next_op());
        app.poll_storage(&ctx);
        let end = Instant::now() + Duration::from_secs(5);
        while app.disk.recovery_task.is_some() {
            if Instant::now() >= end {
                return Err("cleanup timed out".into());
            }
            std::thread::sleep(Duration::from_millis(1));
            app.poll_storage(&ctx);
        }
        assert!(!app.close_confirmed);
        assert!(!app.disk.closing());
        assert!(!app.disk.retired.is_empty());
        assert!(!app.document_modal_open());
        assert!(
            app.file_notice
                .as_ref()
                .is_some_and(|(message, _)| message.contains("已取消关闭"))
        );
        std::fs::remove_file(&root)?;
        app.close_document(&ctx, lineto_log::next_op());
        while !app.close_confirmed {
            if Instant::now() >= end {
                return Err("cleanup retry timed out".into());
            }
            std::thread::sleep(Duration::from_millis(1));
            app.poll_storage(&ctx);
        }
        assert!(app.disk.retired.is_empty());
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}
