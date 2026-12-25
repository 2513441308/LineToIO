use super::*;
use egui::Pos2;
use lineto_doc::{RasterImage, WebpageSource};
use lineto_engine::{Command, CommandOutcome};
use lineto_geom::Point;
use std::{path::PathBuf, sync::Arc, sync::mpsc};

pub struct CanvasDrop {
    pub position: Pos2,
    pub content: DropContent,
    pub fallback_url: Option<String>,
}

pub enum DropContent {
    File(PathBuf),
    ImageBytes(Vec<u8>),
    ImageData(String),
    ImageUrl(String),
    Webpage(String),
}

type DownloadImage = fn(&str) -> Result<Vec<u8>, String>;

#[derive(Default)]
pub(super) struct CanvasDrops {
    receiver: Option<mpsc::Receiver<CanvasDrop>>,
    download: Option<DownloadImage>,
    pending: Option<mpsc::Receiver<PendingImage>>,
}

struct PendingImage {
    op: u64,
    generation: u64,
    center: Point,
    image: Result<Arc<RasterImage>, String>,
    fallback_url: Option<String>,
}

impl LineToIoApp {
    pub fn set_canvas_drop_receiver(
        &mut self,
        receiver: mpsc::Receiver<CanvasDrop>,
        download: DownloadImage,
    ) {
        self.canvas_drops = CanvasDrops {
            receiver: Some(receiver),
            download: Some(download),
            ..Default::default()
        };
    }

    pub(super) fn show_canvas(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.canvas
            .trace_arrow_frame("canvas-in", &ctx, self.toolbar.active, &self.session);
        self.canvas.show(ui, &mut self.session, &mut self.toolbar);
        self.apply_canvas_drops(&ctx);
        self.canvas
            .trace_arrow_frame("canvas-out", &ctx, self.toolbar.active, &self.session);
    }

    fn apply_canvas_drops(&mut self, ctx: &egui::Context) {
        if let Some(pending) = &self.canvas_drops.pending {
            match pending.try_recv() {
                Ok(done) => {
                    self.canvas_drops.pending = None;
                    if done.generation != self.session.document_generation()
                        || self.canvas.overlay_input_blocked
                        || self.canvas.text_editor.is_open()
                    {
                        drop_log(done.op, "cancelled", "workspace_changed");
                    } else {
                        self.finish_image_drop(ctx, done);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.canvas_drops.pending = None,
                Err(mpsc::TryRecvError::Empty) => return,
            }
        }

        let Some(event) = self
            .canvas_drops
            .receiver
            .as_ref()
            .and_then(|r| r.try_recv().ok())
        else {
            return;
        };
        ctx.request_repaint();
        // The native event owns the drop position, even if the OS pointer has since moved.
        let op = lineto_log::next_op();
        let Some(center) = self.canvas.drop_position(event.position) else {
            drop_log(op, "ignored", "outside_canvas");
            return;
        };
        if let DropContent::Webpage(url) = event.content {
            self.place_dropped_webpage(ctx, center, &url, op);
            return;
        }
        let generation = self.session.document_generation();
        let download = self.canvas_drops.download;
        let repaint = ctx.clone();
        let (sender, receiver) = mpsc::channel();
        drop_log(op, "started", "read_image");
        let started = std::thread::Builder::new()
            .name("lineto-canvas-drop".into())
            .spawn(move || {
                let image = match event.content {
                    DropContent::File(path) => lineto_io::raster::open(&path),
                    DropContent::ImageBytes(bytes) => lineto_io::raster::from_bytes(&bytes),
                    DropContent::ImageData(source) => lineto_io::raster::from_source(&source),
                    DropContent::ImageUrl(url) => download
                        .ok_or_else(|| "当前平台无法读取网页图片".to_owned())
                        .and_then(|fetch| fetch(&url))
                        .and_then(|bytes| lineto_io::raster::from_bytes(&bytes)),
                    DropContent::Webpage(_) => return,
                };
                let _ = sender.send(PendingImage {
                    op,
                    generation,
                    center,
                    image,
                    fallback_url: event.fallback_url,
                });
                repaint.request_repaint();
            });
        if started.is_ok() {
            self.canvas_drops.pending = Some(receiver);
        } else {
            drop_log(op, "failed", "worker_start_failed");
            self.notify(ctx.input(|i| i.time), "无法开始读取拖入的图片");
        }
    }

    fn finish_image_drop(&mut self, ctx: &egui::Context, done: PendingImage) {
        match done.image {
            Ok(data) => {
                let data = self.reuse_document_image(data);
                let bounds = self.canvas.image_placement_bounds(done.center, &data);
                self.insert_dropped_object(
                    ctx,
                    Command::AddImage { bounds, data },
                    done.op,
                    "image",
                );
            }
            Err(error) => {
                if let Some(url) = done
                    .fallback_url
                    .filter(|url| lineto_doc::webpage_url(url).is_some())
                {
                    drop_log(done.op, "fallback", "image_unavailable");
                    if self.place_dropped_webpage(ctx, done.center, &url, done.op) {
                        self.notify(ctx.input(|i| i.time), "图片无法读取，已保留网页链接");
                    }
                } else {
                    drop_log(done.op, "failed", "image_unavailable");
                    self.notify(ctx.input(|i| i.time), error);
                }
            }
        }
    }

    fn place_dropped_webpage(
        &mut self,
        ctx: &egui::Context,
        center: Point,
        input: &str,
        op: u64,
    ) -> bool {
        let Some(url) = lineto_doc::webpage_url(input) else {
            drop_log(op, "ignored", "invalid_webpage_url");
            return false;
        };
        let bounds = lineto_geom::Rect::new(
            center.x - 200.0,
            center.y - 150.0,
            center.x + 200.0,
            center.y + 150.0,
        );
        self.insert_dropped_object(
            ctx,
            Command::AddWebpage {
                bounds,
                source: WebpageSource::Url {
                    url: url.into(),
                    direct: false,
                },
            },
            op,
            "webpage",
        )
    }

    fn insert_dropped_object(
        &mut self,
        ctx: &egui::Context,
        command: Command,
        op: u64,
        kind: &str,
    ) -> bool {
        self.canvas.cancel_drag_drafts();
        if matches!(
            self.session.execute(command),
            CommandOutcome::Applied { .. }
        ) {
            self.toolbar.active = Tool::Select;
            drop_log(op, "applied", kind);
            ctx.request_repaint();
            true
        } else {
            drop_log(op, "failed", kind);
            self.notify(ctx.input(|i| i.time), "无法在画布上放置拖入的内容");
            false
        }
    }

    pub(super) fn reuse_document_image(&self, data: Arc<RasterImage>) -> Arc<RasterImage> {
        self.session
            .doc()
            .elements()
            .iter()
            .find_map(|element| match &element.kind {
                lineto_doc::ElementKind::Image { data: existing, .. }
                    if existing.source() == data.source() =>
                {
                    Some(existing.clone())
                }
                _ => None,
            })
            .unwrap_or(data)
    }
}

fn drop_log(op: u64, result: &'static str, reason: &str) {
    tracing::info!(target: "app", event = "app.canvas_drop", op, result, reason);
}
