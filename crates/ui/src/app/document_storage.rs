//! Desktop file tasks and application of successful disk receipts.
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

use lineto_engine::SaveStamp;
use lineto_io::{
    Document,
    recovery::{RecoveryId, RecoveryPoint, Store},
    storage::{self, FileVersion},
};
use lineto_log::DocVersion;

use super::{DocumentChange, LineToIoApp};

#[path = "recovery_cleanup.rs"]
mod cleanup;

const INTERVAL: Duration = Duration::from_secs(60);
type DiskResult<T> = Result<T, storage::Error>;

struct Task<T>(Receiver<DiskResult<T>>);

impl<T: Send + 'static> Task<T> {
    fn spawn(
        ctx: &egui::Context,
        work: impl FnOnce() -> DiskResult<T> + Send + 'static,
    ) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("lineto-storage".into())
            .spawn(move || {
                let _ = tx.send(work());
                ctx.request_repaint();
            })?;
        Ok(Self(rx))
    }

    fn poll(&self) -> Option<DiskResult<T>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(std::io::Error::other("文件任务意外中断").into()))
            }
        }
    }
}

struct Saving {
    task: Task<(PathBuf, FileVersion)>,
    op: u64,
    stamp: SaveStamp,
    then: Option<(u64, DocumentChange)>,
}

enum RecoveryResult {
    Found(Vec<RecoveryPoint>),
    Saved(RecoveryId, DocVersion),
    Preview(Document, RecoveryPoint),
    Cleared(RecoveryId),
}

pub(super) struct DesktopStorage {
    pub(super) store: Option<Store>,
    source: Option<FileVersion>,
    writing: Option<Saving>,
    recovery_task: Option<Task<RecoveryResult>>,
    scan_startup: bool,
    points: Vec<RecoveryPoint>,
    recovered: Option<RecoveryPoint>,
    group: RecoveryId,
    checkpointed: Option<DocVersion>,
    deadline: Instant,
    retired: Vec<(RecoveryId, Option<RecoveryPoint>)>,
    closing: Option<u64>,
    cleanup_after: Instant,
}

impl Default for DesktopStorage {
    fn default() -> Self {
        Self {
            store: None,
            source: None,
            writing: None,
            recovery_task: None,
            scan_startup: true,
            points: Vec::new(),
            recovered: None,
            group: RecoveryId::new(),
            checkpointed: None,
            deadline: Instant::now() + INTERVAL,
            retired: Vec::new(),
            closing: None,
            cleanup_after: Instant::now(),
        }
    }
}

impl DesktopStorage {
    pub(super) fn writing(&self) -> bool {
        self.writing.is_some()
    }

    pub(super) fn modal(&self) -> bool {
        !self.points.is_empty()
    }

    pub(super) fn continue_after_save(
        &mut self,
        next: (u64, DocumentChange),
    ) -> Result<(), (u64, DocumentChange)> {
        let Some(saving) = self.writing.as_mut() else {
            return Err(next);
        };
        saving.then = Some(next);
        Ok(())
    }

    pub(super) fn load(&self, path: &Path) -> DiskResult<(Document, Option<FileVersion>)> {
        if self.store.is_some() {
            storage::load(path).map(|(doc, stamp)| (doc, Some(stamp)))
        } else {
            Ok((lineto_io::open(path)?, None))
        }
    }

    pub(super) fn switched(&mut self, source: Option<FileVersion>) {
        self.retire_recovery();
        self.source = source;
        self.group = RecoveryId::new();
        self.checkpointed = None;
        self.recovered = None;
        self.deadline = Instant::now() + INTERVAL;
    }
}

impl LineToIoApp {
    pub(super) fn document_modal_open(&self) -> bool {
        self.pending_document_change.is_some() || self.disk.modal() || self.disk.closing()
    }

    pub(super) fn queue_save(&mut self, ctx: &egui::Context, op: u64, path: PathBuf) -> bool {
        let Some(store) = self.disk.store.clone() else {
            return false;
        };
        if self.disk.writing() || self.disk.recovery_task.is_some() {
            self.notify(ctx.input(|i| i.time), "文件任务正在进行，请稍后保存");
            return false;
        }
        let snapshot = self.session.begin_save();
        let stamp = snapshot.stamp();
        let source = self.file_path.clone().zip(self.disk.source.clone());
        let group = self.disk.group;
        let recovered = self.disk.recovered.clone();
        match Task::spawn(ctx, move || {
            lineto_log::with_op(op, || {
                let target = storage::target_path(&path)?;
                let expected = match source {
                    Some((path, version)) if same_path(&storage::target_path(&path)?, &target) => {
                        version
                    }
                    _ => storage::observe(&target)?,
                };
                if recovered.is_some() && expected.exists() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::AlreadyExists,
                        "请为恢复副本选择新文件名",
                    )
                    .into());
                }
                let saved = store.save(&target, snapshot.document(), &expected)?;
                // A failed cleanup cannot turn a successful formal write into a failed save.
                // Recovery for newer revisions is scheduled again on the UI thread.
                let _ = store.clear(group);
                if let Some(point) = recovered {
                    let _ = store.discard(&point);
                }
                Ok((target, saved))
            })
        }) {
            Ok(task) => {
                self.disk.writing = Some(Saving {
                    task,
                    op,
                    stamp,
                    then: None,
                });
                self.notify(ctx.input(|i| i.time), "正在保存…");
                true
            }
            Err(error) => {
                self.notify(ctx.input(|i| i.time), format!("无法启动保存：{error}"));
                false
            }
        }
    }

    fn poll_save(&mut self, ctx: &egui::Context) {
        let Some(result) = self.disk.writing.as_ref().and_then(|job| job.task.poll()) else {
            return;
        };
        let Some(Saving {
            op, stamp, then, ..
        }) = self.disk.writing.take()
        else {
            return;
        };
        let now = ctx.input(|i| i.time);
        let (result, reason) = match result {
            Ok((path, source)) if lineto_log::with_op(op, || self.session.accept_save(stamp)) => {
                let name = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("文件");
                self.notify(now, format!("已保存：{name}"));
                self.disk.source = Some(source);
                self.disk.recovered = None;
                self.disk.checkpointed = None;
                self.file_path = Some(path);
                self.last_save_op = Some(op);
                ("saved", "ok")
            }
            Ok(_) => ("stale", "document_changed"),
            Err(error) => {
                self.notify(now, format!("保存失败：{error}"));
                let why = if matches!(error, storage::Error::Changed) {
                    "external_change"
                } else {
                    "write_failed"
                };
                ("failed", why)
            }
        };
        tracing::event!(target: "ui", tracing::Level::INFO, event = "document.save_finished", op = op,
            result = result, reason = reason, doc = stamp.version().packed());
        if let Some((next_op, change)) = then {
            if result == "saved"
                && !self.session.has_unsaved_changes()
                && !self.canvas.text_editor.is_open()
            {
                lineto_log::with_parent(op, || self.apply_document_change(ctx, next_op, change));
            } else if result == "saved" {
                self.pending_document_change = Some((next_op, change));
            } else {
                self.log_document_change(change.event(), next_op, "cancelled", "save_failed");
            }
        }
    }

    pub(super) fn poll_storage(&mut self, ctx: &egui::Context) {
        self.poll_save(ctx);
        let Some(store) = self.disk.store.clone() else {
            return;
        };
        if let Some(result) = self.disk.recovery_task.as_ref().and_then(Task::poll) {
            self.disk.recovery_task = None;
            self.apply_recovery(ctx, result);
        }
        if !self.session.has_unsaved_changes() {
            self.disk.retire_recovery();
        }
        if self.disk.recovery_task.is_some() || self.disk.writing() {
            return;
        }
        if self.poll_recovery_cleanup(ctx, &store) {
            return;
        }
        let group = self.disk.group;
        if self.disk.scan_startup {
            self.disk.scan_startup = false;
            self.launch_recovery(ctx, move || store.latest(group).map(RecoveryResult::Found));
            return;
        }
        let now = Instant::now();
        let version = self.session.doc_version();
        if now < self.disk.deadline {
            ctx.request_repaint_after(self.disk.deadline - now);
        } else if self.session.has_unsaved_changes() && self.disk.checkpointed != Some(version) {
            if self.canvas.text_editor.is_open() || ctx.input(|i| i.pointer.any_down()) {
                ctx.request_repaint_after(Duration::from_secs(1));
                return;
            }
            self.disk.deadline = now + INTERVAL;
            let doc = self.session.doc().clone();
            self.launch_recovery(ctx, move || {
                store.checkpoint(group, &doc)?;
                Ok(RecoveryResult::Saved(group, version))
            });
        }
    }

    fn launch_recovery(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce() -> DiskResult<RecoveryResult> + Send + 'static,
    ) {
        match Task::spawn(ctx, work) {
            Ok(task) => self.disk.recovery_task = Some(task),
            Err(error) => self.notify(ctx.input(|i| i.time), format!("无法启动恢复任务：{error}")),
        }
    }

    fn apply_recovery(&mut self, ctx: &egui::Context, result: DiskResult<RecoveryResult>) {
        match result {
            Ok(RecoveryResult::Found(points)) => self.disk.points = points,
            Ok(RecoveryResult::Saved(group, version)) if group == self.disk.group => {
                self.disk.checkpointed = Some(version)
            }
            Ok(RecoveryResult::Cleared(group)) => {
                self.disk.retired.retain(|(id, _)| *id != group);
                if group == self.disk.group {
                    self.disk.checkpointed = None;
                }
            }
            Ok(RecoveryResult::Preview(doc, point))
                if !self.session.has_unsaved_changes()
                    && !self.disk.writing()
                    && !self.canvas.text_editor.is_open() =>
            {
                self.session.load_recovered(doc);
                self.canvas.reset_document_view();
                self.style_editor.reset_document();
                self.file_path = None;
                self.disk.switched(None);
                self.disk.recovered = Some(point);
                self.disk.points.clear();
                self.notify(
                    ctx.input(|i| i.time),
                    "已打开恢复副本。请另存为新文件，原件未改动。",
                );
            }
            Ok(RecoveryResult::Preview(_, _)) => {
                self.notify(ctx.input(|i| i.time), "请先处理当前文档的未保存修改")
            }
            Ok(_) => {}
            Err(error) => {
                self.disk.cleanup_after = Instant::now() + Duration::from_secs(5);
                let message = if self.disk.closing.take().is_some() {
                    format!("恢复副本处理失败，已取消关闭：{error}")
                } else {
                    format!("本地恢复：{error}")
                };
                self.notify(ctx.input(|i| i.time), message);
            }
        }
    }

    pub(super) fn show_document_dialogs(&mut self, ctx: &egui::Context) {
        if self.pending_document_change.is_some() {
            self.show_unsaved_dialog(ctx);
        } else {
            self.show_recovery(ctx);
        }
    }

    fn show_recovery(&mut self, ctx: &egui::Context) {
        use crate::ui_style::{CONTROL_HEIGHT, column_width};
        let Some(point) = self.disk.points.first().cloned() else {
            return;
        };
        let Some(store) = self.disk.store.clone() else {
            return;
        };
        let busy = self.disk.recovery_task.is_some() || self.disk.writing();
        let can_preview = !self.session.has_unsaved_changes() && !self.canvas.text_editor.is_open();
        let response = egui::Modal::new(egui::Id::new("document_recovery"))
            .frame(crate::ui_style::frame())
            .show(ctx, |ui| {
                ui.set_width(380.0_f32.min(ctx.content_rect().width() - 48.0).max(1.0));
                ui.heading("发现本地恢复副本");
                ui.label(format!(
                    "有 {} 份文档可恢复。预览会打开未命名副本，不覆盖原文件。",
                    self.disk.points.len()
                ));
                ui.add_space(self.theme.spacing.sm);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = self.theme.spacing.md;
                    let size = egui::vec2(column_width(ui, 3), CONTROL_HEIGHT);
                    ui.add_enabled_ui(!busy, |ui| {
                        let button = |ui: &mut egui::Ui, text, primary| {
                            crate::ui_style::button(ui, text, primary, size).clicked()
                        };
                        if ui
                            .add_enabled_ui(can_preview, |ui| button(ui, "预览副本", true))
                            .inner
                        {
                            Some(0)
                        } else if button(ui, "丢弃最新副本", false) {
                            Some(1)
                        } else if button(ui, "稍后", false) {
                            Some(2)
                        } else {
                            None
                        }
                    })
                    .inner
                })
                .inner
            });
        match response.inner {
            Some(0) => self.launch_recovery(ctx, move || {
                store
                    .preview(&point)
                    .map(|doc| RecoveryResult::Preview(doc, point))
            }),
            Some(1) => {
                let excluded = self.disk.group;
                self.launch_recovery(ctx, move || {
                    store.discard(&point)?;
                    store.latest(excluded).map(RecoveryResult::Found)
                });
            }
            Some(2) => self.disk.points.clear(),
            _ if response.should_close() && !busy => self.disk.points.clear(),
            _ => {}
        }
    }
}

fn same_path(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        a.to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::DocumentSettings;
    use lineto_engine::Command;
    use std::fs;

    fn edit(app: &mut LineToIoApp, rgb: u8) {
        app.session
            .execute(Command::SetDocumentSettings(DocumentSettings {
                background: Some([rgb, 10, 20, 255]),
                ..Default::default()
            }));
    }

    #[test]
    fn abandoned_recovery_is_removed_even_when_checkpoint_finishes_late()
    -> Result<(), Box<dyn std::error::Error>> {
        use super::super::UnsavedChoice;
        for inflight in [false, true] {
            for action in 0..4 {
                let root = std::env::temp_dir().join(format!(
                    "lineto-discard-{}-{inflight}-{action}",
                    std::process::id()
                ));
                fs::create_dir_all(&root)?;
                let store = Store::new(root.join("recovery"));
                let ctx = egui::Context::default();
                let mut app = LineToIoApp::new();
                app.disk.store = Some(store.clone());
                app.disk.scan_startup = false;
                edit(&mut app, 10);
                let group = app.disk.group;
                let version = app.session.doc_version();
                let doc = app.session.doc().clone();
                let (release, wait) = mpsc::sync_channel(1);
                if inflight {
                    // Hold the first real writer until after discard/undo.
                    let writer = store.clone();
                    app.launch_recovery(&ctx, move || {
                        wait.recv().map_err(std::io::Error::other)?;
                        writer.checkpoint(group, &doc)?;
                        Ok(RecoveryResult::Saved(group, version))
                    });
                } else {
                    store.checkpoint(group, &doc)?;
                    app.disk.checkpointed = Some(version);
                }
                let unrelated = RecoveryId::new();
                store.checkpoint(unrelated, &Document::new())?;
                match action {
                    0 => app.new_document(&ctx),
                    1 => {
                        let path = root.join("other.lto");
                        lineto_io::save(&path, &Document::new())?;
                        app.open_with_picker(&ctx, || Some(path));
                    }
                    2 => app.request_document_change(
                        &ctx,
                        lineto_log::next_op(),
                        DocumentChange::Close,
                    ),
                    _ => app.session.undo(),
                }
                if action < 3 {
                    app.resolve_document_change(&ctx, UnsavedChoice::Discard);
                }
                if inflight && action == 2 {
                    assert!(
                        !app.close_confirmed,
                        "close waits for the writer and cleanup"
                    );
                    assert!(app.document_modal_open());
                }
                app.poll_storage(&ctx);
                if inflight {
                    release.send(())?;
                }
                finish(&mut app, &ctx)?;
                app.poll_storage(&ctx);
                finish(&mut app, &ctx)?;
                if action == 2 {
                    assert!(app.close_confirmed);
                }
                drop(app);
                let mut restart = LineToIoApp::new();
                restart.disk.store = Some(store.clone());
                restart.poll_storage(&ctx);
                finish(&mut restart, &ctx)?;
                assert_eq!(
                    restart.disk.points.len(),
                    1,
                    "only unrelated recovery survives: {inflight}/{action}"
                );
                assert_eq!(store.latest(unrelated)?.len(), 0);
                fs::remove_dir_all(root)?;
            }
        }
        Ok(())
    }

    #[test]
    fn cancelled_or_failed_switch_keeps_recovery_copy() -> Result<(), Box<dyn std::error::Error>> {
        use super::super::UnsavedChoice;
        let root =
            std::env::temp_dir().join(format!("lineto-keep-recovery-{}", std::process::id()));
        let store = Store::new(root.join("recovery"));
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.disk.store = Some(store.clone());
        app.disk.scan_startup = false;
        edit(&mut app, 10);
        let before = app.session.doc_version();
        store.checkpoint(app.disk.group, app.session.doc())?;
        app.disk.checkpointed = Some(before);
        app.new_document(&ctx);
        app.resolve_document_change(&ctx, UnsavedChoice::Cancel);
        app.open_with_picker(&ctx, || Some(root.join("missing.lto")));
        app.resolve_document_change(&ctx, UnsavedChoice::Discard);
        app.poll_storage(&ctx);
        finish(&mut app, &ctx)?;
        assert_eq!(app.session.doc_version(), before);
        assert!(app.session.has_unsaved_changes());
        assert_eq!(store.latest(RecoveryId::new())?.len(), 1);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn discarded_recovered_preview_clears_original_recovery_group()
    -> Result<(), Box<dyn std::error::Error>> {
        use super::super::UnsavedChoice;
        let root =
            std::env::temp_dir().join(format!("lineto-preview-discard-{}", std::process::id()));
        let store = Store::new(root.join("recovery"));
        store.checkpoint(RecoveryId::new(), &Document::new())?;
        let point = store.latest(RecoveryId::new())?.remove(0);
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.disk.store = Some(store.clone());
        app.disk.scan_startup = false;
        app.apply_recovery(
            &ctx,
            Ok(RecoveryResult::Preview(store.preview(&point)?, point)),
        );
        app.new_document(&ctx);
        app.resolve_document_change(&ctx, UnsavedChoice::Discard);
        app.poll_storage(&ctx);
        finish(&mut app, &ctx)?;
        assert!(store.latest(RecoveryId::new())?.is_empty());
        edit(&mut app, 20);
        app.disk.deadline = Instant::now();
        app.poll_storage(&ctx);
        finish(&mut app, &ctx)?;
        assert_eq!(store.latest(RecoveryId::new())?.len(), 1);
        app.session.undo();
        app.poll_storage(&ctx);
        finish(&mut app, &ctx)?;
        assert!(store.latest(RecoveryId::new())?.is_empty());
        app.session.redo();
        app.disk.deadline = Instant::now();
        app.poll_storage(&ctx);
        finish(&mut app, &ctx)?;
        assert_eq!(store.latest(RecoveryId::new())?.len(), 1);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    fn finish(app: &mut LineToIoApp, ctx: &egui::Context) -> Result<(), &'static str> {
        let end = Instant::now() + Duration::from_secs(5);
        while app.disk.writing()
            || app.disk.recovery_task.is_some()
            || !app.disk.retired.is_empty()
            || app.disk.closing.is_some()
        {
            if Instant::now() > end {
                return Err("storage worker timed out");
            }
            app.poll_storage(ctx);
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    #[test]
    fn desktop_storage_round_trips_legacy_after_undo_and_redo()
    -> Result<(), Box<dyn std::error::Error>> {
        use lineto_doc::{ArrowEndpoint, ElementId, ElementKind};

        let root = std::env::temp_dir().join(format!("lineto-legacy-ui-{}", std::process::id()));
        fs::create_dir(&root)?;
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../io/tests/fixtures");
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.disk.store = Some(Store::new(root.join("recovery")));
        app.disk.scan_startup = false;
        for (index, count) in [2, 2, 1, 1, 1, 2, 2, 1].into_iter().enumerate() {
            let version = index + 1;
            let fixture = format!("v{version}.lto");
            let original = fs::read(fixtures.join(&fixture))?;
            let path = root.join(fixture);
            fs::write(&path, &original)?;
            app.open_with_picker(&ctx, || Some(path.clone()));
            assert_eq!(app.file_path.as_ref(), Some(&path));
            assert_eq!(app.session.doc().elements().len(), count);
            assert!(!app.session.has_unsaved_changes());
            assert!(app.session.selection().ids().is_empty());
            if version == 2 {
                let shape = ElementId(1);
                let before = app.session.doc().clone();
                let opened = app.session.doc_version();
                app.session.selection_mut().set(vec![shape]);
                app.session.execute(Command::Translate {
                    ids: vec![shape],
                    dx: 13.,
                    dy: -4.,
                });
                app.session.execute(Command::SetText {
                    id: shape,
                    text: "中文 Mixed".into(),
                });
                assert!(app.session.has_unsaved_changes());
                app.session.undo();
                app.session.undo();
                assert_eq!(app.session.doc_version(), opened);
                assert!(
                    app.session
                        .doc()
                        .elements()
                        .iter()
                        .eq(before.elements().iter())
                );
                assert!(!app.session.has_unsaved_changes());
                app.session.redo();
                app.session.redo();
                assert!(matches!(
                    app.session.doc().elements().get(shape).map(|e| &e.kind),
                    Some(ElementKind::Shape { bounds, text, .. })
                        if bounds.min_x == 13. && bounds.min_y == -4. && text == "中文 Mixed"
                ));
                assert!(matches!(
                    app.session.doc().elements().get(ElementId(2)).map(|e| &e.kind),
                    Some(ElementKind::Arrow { start: ArrowEndpoint::Fixed { target, direction }, .. })
                        if *target == shape && *direction == lineto_geom::Point::new(1., 0.)
                ));
            }
            if version == 3 {
                style_legacy_text_selection(&mut app, &ctx)?;
            }
            let expected = app.session.doc().clone();
            let selection = app.session.selection().ids().to_vec();
            let output = root.join(format!("copy-{version}.lto"));
            assert!(app.save_with_picker(&ctx, true, |_, _| Some(output.clone())));
            finish(&mut app, &ctx)?;
            assert_eq!(
                app.file_path.as_ref(),
                Some(&storage::target_path(&output)?)
            );
            assert!(!app.session.has_unsaved_changes());
            assert_eq!(app.session.selection().ids(), selection);
            assert_eq!(fs::read(&path)?, original);
            if version == 2
                && let Some(cli_copy) = std::env::var_os("LINETO_TEST_LEGACY_CLI_COPY")
            {
                assert_eq!(fs::read(&output)?, fs::read(cli_copy)?);
            }
            app.new_document(&ctx);
            app.open_with_picker(&ctx, || Some(output.clone()));
            assert_eq!(app.file_path.as_ref(), Some(&output));
            assert!(
                app.session
                    .doc()
                    .elements()
                    .iter()
                    .eq(expected.elements().iter())
            );
            assert!(app.session.selection().ids().is_empty());
            assert!(!app.session.has_unsaved_changes());
        }
        fs::remove_dir_all(root)?;
        Ok(())
    }

    fn style_legacy_text_selection(app: &mut LineToIoApp, ctx: &egui::Context) -> DiskResult<()> {
        use crate::canvas::text_editor::TextAction;
        use lineto_doc::{Element, ElementId, ElementKind, FontWeight, TextStyle};
        let id = ElementId(1);
        let read = |app: &LineToIoApp| -> DiskResult<Element> {
            app.session
                .doc()
                .elements()
                .get(id)
                .cloned()
                .ok_or_else(|| {
                    std::io::Error::new(std::io::ErrorKind::InvalidData, "legacy shape missing")
                        .into()
                })
        };
        let original = read(app)?;
        let ElementKind::Shape {
            bounds,
            text,
            text_runs,
            ..
        } = &original.kind
        else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "legacy shape expected",
            )
            .into());
        };
        assert_eq!(text, "旧图");
        assert!(text_runs.is_empty());
        app.session.selection_mut().set(vec![id]);
        let editor = &mut app.canvas.text_editor;
        editor.begin_with_runs(
            Some(id),
            *bounds,
            text.clone(),
            text_runs.clone(),
            original.style.clone(),
        );
        editor.set_selection_for_test(1..2);
        let selection_style = TextStyle {
            font_size: Some(36.),
            font_weight: Some(FontWeight::Bold),
            ..Default::default()
        };
        assert!(editor.apply_style_to_selection(selection_style.clone()));
        assert!(!app.session.has_unsaved_changes());
        editor.request(TextAction::Accept);
        ctx.run_ui(egui::RawInput::default(), |_| {
            editor.show(ctx, &mut app.session)
        })
        .drop_without_applying_deltas();
        let edited = read(app)?;
        assert_eq!(edited.style, original.style);
        assert!(
            matches!(&edited.kind, ElementKind::Shape { bounds: b, text: t, text_runs: runs, .. }
            if b == bounds && t == text && runs.len() == 1 && runs[0].start == 1 && runs[0].end == 2
                && runs[0].style == selection_style)
        );
        assert!(app.session.has_unsaved_changes());
        app.session.undo();
        assert_eq!(read(app)?, original);
        assert!(!app.session.has_unsaved_changes());
        app.session.redo();
        assert_eq!(read(app)?, edited);
        assert!(app.session.has_unsaved_changes());
        Ok(())
    }

    #[test]
    fn desktop_storage_saves_snapshot_and_refuses_changed_file()
    -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::temp_dir().join(format!("lineto-async-save-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let store = Store::new(root.join("recovery"));
        let path = root.join("formal.lto");
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.disk.store = Some(store);
        app.disk.scan_startup = false;
        edit(&mut app, 1);
        let version_on_disk = app.session.doc_version();
        assert!(app.save_with_picker(&ctx, true, |_, _| Some(path.clone())));
        assert!(
            app.file_path.is_none(),
            "path is not installed before the receipt"
        );
        edit(&mut app, 2);
        assert!(!app.queue_save(&ctx, lineto_log::next_op(), path.clone()));
        finish(&mut app, &ctx)?;
        assert_eq!(
            lineto_io::open(&path)?.settings().background,
            Some([1, 10, 20, 255])
        );
        assert!(app.session.has_unsaved_changes());
        app.session.undo();
        assert_eq!(app.session.doc_version(), version_on_disk);
        assert!(!app.session.has_unsaved_changes());
        let external = Document::new();
        lineto_io::save(&path, &external)?;
        let before = fs::read(&path)?;
        assert!(app.save_with_picker(&ctx, false, |_, _| None));
        finish(&mut app, &ctx)?;
        assert_eq!(fs::read(&path)?, before);
        assert!(
            app.file_notice
                .as_ref()
                .is_some_and(|(notice, _)| notice.contains("磁盘上的文件已改动"))
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }

    fn check_recovery_buttons(
        ctx: &egui::Context,
        app: &mut LineToIoApp,
    ) -> Result<(), &'static str> {
        use crate::app::tests::{painted_shapes, workspace_frame};
        for _ in 0..3 {
            workspace_frame(ctx, app, vec![]).drop_without_applying_deltas();
        }
        let out = workspace_frame(ctx, app, vec![]);
        let shapes = painted_shapes(&out);
        let button = |label: &str| -> Result<_, &'static str> {
            let text = shapes
                .iter()
                .find_map(|s| {
                    let egui::Shape::Text(t) = s else { return None };
                    (t.galley.text() == label).then(|| t.galley.rect.translate(t.pos.to_vec2()))
                })
                .ok_or("缺少恢复操作文字")?;
            let height = crate::ui_style::CONTROL_HEIGHT;
            let rect = shapes
                .iter()
                .find_map(|s| {
                    let egui::Shape::Rect(r) = s else { return None };
                    (r.rect.contains(text.center()) && (r.rect.height() - height).abs() < 1.0)
                        .then_some(r.rect)
                })
                .ok_or("缺少恢复按钮")?;
            assert!(rect.shrink(4.0).contains_rect(text), "{label} 文字贴边");
            Ok(rect)
        };
        let [a, b, c] = [
            button("预览副本")?,
            button("丢弃最新副本")?,
            button("稍后")?,
        ];
        assert!((a.right() + c.left() - b.left() - b.right()).abs() < 1.0);
        assert!((a.union(c).center().x - ctx.content_rect().center().x).abs() < 1.0);
        out.drop_without_applying_deltas();
        Ok(())
    }

    #[test]
    fn desktop_storage_recovers_untitled_copy_without_replacing_original()
    -> Result<(), Box<dyn std::error::Error>> {
        let root =
            std::env::temp_dir().join(format!("lineto-async-recovery-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        let store = Store::new(root.join("recovery"));
        let formal = storage::target_path(&root.join("formal.lto"))?;
        let corrupt = root.join("corrupt.lto");
        fs::write(&corrupt, b"PK\x03\x04incomplete")?;
        let ctx = egui::Context::default();
        let mut before = LineToIoApp::new();
        before.disk.store = Some(store.clone());
        before.disk.scan_startup = false;
        before.disk.deadline = Instant::now();
        let fixture = match std::env::var_os("LINETO_TEST_MIXED_DOCUMENT") {
            Some(path) => lineto_io::open(&PathBuf::from(path))?,
            None => lineto_io::json::from_str(include_str!("../../../io/tests/fixtures/v6.lto"))?,
        };
        before.session.load(fixture);
        edit(&mut before, 6);
        let saved_a = lineto_io::encode_document(before.session.doc())?;
        assert!(before.save_with_picker(&ctx, true, |_, _| Some(formal.clone())));
        edit(&mut before, 7);
        let checkpoint = lineto_io::encode_document(before.session.doc())?;
        finish(&mut before, &ctx)?;
        assert!(before.session.has_unsaved_changes());
        assert_eq!(fs::read(&formal)?, saved_a);

        let current = before.session.doc_version();
        before.apply_document_change(&ctx, lineto_log::next_op(), DocumentChange::Open(corrupt));
        assert_eq!(before.session.doc_version(), current);
        assert_eq!(before.file_path.as_ref(), Some(&formal));
        assert!(before.session.has_unsaved_changes());
        assert_eq!(
            lineto_io::encode_document(before.session.doc())?,
            checkpoint
        );
        assert!(
            before
                .file_notice
                .as_ref()
                .is_some_and(|(message, _)| message.contains("打开失败"))
        );

        before.poll_storage(&ctx);
        finish(&mut before, &ctx)?;
        drop(before);
        if let Some(exe) = std::env::var_os("LINETO_TEST_CHECKPOINT_EXE") {
            interrupt_checkpoint(&exe, &root, &checkpoint)?;
        }
        assert_eq!(fs::read(&formal)?, saved_a);
        let mut after = LineToIoApp::new();
        after.disk.store = Some(store.clone());
        after.poll_storage(&ctx);
        finish(&mut after, &ctx)?;
        check_recovery_buttons(&ctx, &mut after)?;
        let point = after
            .disk
            .points
            .first()
            .ok_or("missing recovery point")?
            .clone();
        after.apply_recovery(
            &ctx,
            Ok(RecoveryResult::Preview(store.preview(&point)?, point)),
        );
        assert!(after.file_path.is_none());
        assert!(after.session.has_unsaved_changes());
        assert_eq!(
            after.session.doc().settings().background,
            Some([7, 10, 20, 255])
        );
        assert!(after.save_with_picker(&ctx, true, |_, _| Some(formal.clone())));
        finish(&mut after, &ctx)?;
        assert_eq!(fs::read(&formal)?, saved_a);
        assert!(after.session.has_unsaved_changes());
        let recovered = root.join("recovered.lto");
        assert!(after.save_with_picker(&ctx, true, |_, _| Some(recovered.clone())));
        finish(&mut after, &ctx)?;
        assert_eq!(fs::read(&recovered)?, checkpoint);
        assert!(
            lineto_io::open(&recovered)?.elements().iter().eq(after
                .session
                .doc()
                .elements()
                .iter())
        );
        assert!(!after.session.has_unsaved_changes());
        assert_eq!(fs::read(&formal)?, saved_a);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    fn interrupt_checkpoint(
        exe: &std::ffi::OsStr,
        root: &Path,
        checkpoint: &[u8],
    ) -> DiskResult<()> {
        let fixture = root.join("checkpoint-input.lto");
        fs::write(&fixture, checkpoint)?;
        let mut child = std::process::Command::new(exe)
            .args([
                "--exact",
                "recovery::tests::interrupted_recovery_write_keeps_last_complete_checkpoint",
            ])
            .env("LINETO_TEST_MIXED_DOCUMENT", fixture)
            .env("LINETO_TEST_CHECKPOINT_CHILD", root)
            .spawn()?;
        let deadline = Instant::now() + Duration::from_secs(8);
        let staged = loop {
            if root.join("staged").is_file() {
                break true;
            }
            if !matches!(child.try_wait(), Ok(None)) || Instant::now() >= deadline {
                break false;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        let killed = child.kill();
        let status = child.wait()?;
        assert!(staged && killed.is_ok() && !status.success());
        Ok(())
    }
}
