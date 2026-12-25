//! Explicit export preview. Jobs observe immutable document/font snapshots; they never write files.
use crate::{
    fonts::{ExportFace, FontLoader},
    ui_style,
};
use lineto_doc::{Document, ElementKind, FontFamily, FontWeight};
use lineto_engine::{Session, SessionId};
use lineto_geom::Rect;
use lineto_io::export::{self, Encoded, Format};
use lineto_log::DocVersion;
use lineto_render::{
    Scene,
    export::{ExportScene, MAX_DPI, MAX_SIDE, Options, Rgba},
    text_layout::{FontFace, FontSet},
};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Range {
    Artwork,
    View,
    Page,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Revision(SessionId, DocVersion, u64);
#[derive(Clone, Copy, Debug, PartialEq)]
struct Request {
    revision: Revision,
    options: Options,
    format: Format,
}
struct Preview {
    image: egui::ColorImage,
    encoded: Encoded,
    size: [u16; 2],
    fallback: bool,
}
struct Reply {
    request: Request,
    scene: Option<Arc<ExportScene>>,
    preview: Result<Preview, String>,
}
struct Ready {
    encoded: Encoded,
    texture: egui::TextureHandle,
    size: [u16; 2],
    fallback: bool,
}

pub(super) struct ExportDialog {
    range: Range,
    view: Option<Rect>,
    page: Option<Rect>,
    background: [u8; 4],
    transparent: bool,
    custom_size: bool,
    pixels: [u16; 2],
    dpi: u16,
    format: Format,
    active: bool,
    desired: Option<Request>,
    pending: Option<mpsc::Receiver<Reply>>,
    prepared: Option<(Revision, Arc<ExportScene>)>,
    ready: Option<(Request, Result<Ready, String>)>,
    font_requests: Vec<(FontFamily, FontWeight)>,
    font_doc: Option<(SessionId, DocVersion)>,
    choose_path: bool,
    overwrite: Option<PathBuf>,
    confirm_replace: bool,
    notice: Option<String>,
}

impl Default for ExportDialog {
    fn default() -> Self {
        Self {
            range: Range::Artwork,
            view: None,
            page: None,
            background: [255; 4],
            transparent: true,
            custom_size: false,
            pixels: [1200, 800],
            dpi: 96,
            format: Format::Png,
            active: false,
            desired: None,
            pending: None,
            prepared: None,
            ready: None,
            font_requests: Vec::new(),
            font_doc: None,
            choose_path: false,
            overwrite: None,
            confirm_replace: false,
            notice: None,
        }
    }
}

impl ExportDialog {
    pub fn begin(&mut self, view: Option<Rect>, doc: &Document) {
        // Keep an outstanding receiver so repeated open/close cannot create concurrent CPU jobs.
        let pending = self.pending.take();
        *self = Self {
            view,
            page: doc.settings().page,
            background: doc.settings().background.unwrap_or([255; 4]),
            pending,
            active: true,
            ..Self::default()
        };
    }
    pub fn close(&mut self) {
        self.active = false;
        self.desired = None;
        self.prepared = None;
        self.ready = None;
        self.overwrite = None;
        self.choose_path = false;
        self.confirm_replace = false;
    }
    fn options(&self) -> Options {
        Options {
            crop: match self.range {
                Range::Artwork => None,
                Range::View => self.view,
                Range::Page => self.page,
            },
            pixels: self.custom_size.then_some(self.pixels),
            dpi: self.dpi,
            background: if self.transparent {
                [0; 4]
            } else {
                self.background
            },
        }
    }
    fn ready(&self) -> Option<&Ready> {
        let (request, ready) = self.ready.as_ref()?;
        if Some(*request) == self.desired
            && request.options == self.options()
            && request.format == self.format
        {
            ready.as_ref().ok()
        } else {
            None
        }
    }
    pub fn tick(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        mut fonts: Option<&mut FontLoader>,
    ) {
        let doc_key = (session.id(), session.doc_version());
        if self.font_doc != Some(doc_key) {
            self.font_doc = Some(doc_key);
            self.font_requests = font_requests(session.doc());
        }
        if let Some(loader) = fonts.as_deref_mut() {
            for (family, weight) in &self.font_requests {
                loader.request(family, ctx);
                if *weight == FontWeight::Bold {
                    loader.request_bold(family, ctx);
                }
            }
        }
        let revision = Revision(
            doc_key.0,
            doc_key.1,
            fonts.as_ref().map_or(0, |l| l.export_epoch()),
        );
        let request = Request {
            revision,
            format: self.format,
            options: self.options(),
        };
        self.desired = Some(request);
        if self.ready.as_ref().is_some_and(|(key, _)| *key != request) {
            self.ready = None;
            self.overwrite = None;
            self.notice = None;
        }
        if self
            .prepared
            .as_ref()
            .is_some_and(|(key, _)| *key != revision)
        {
            self.prepared = None;
        }
        if let Some(job) = &self.pending {
            match job.try_recv() {
                Ok(reply) => {
                    self.pending = None;
                    if self.active && reply.request.revision == revision {
                        if let Some(scene) = reply.scene {
                            self.prepared = Some((revision, scene));
                        }
                        if reply.request == request {
                            self.ready = Some((
                                request,
                                reply.preview.map(|result| Ready {
                                    encoded: result.encoded,
                                    size: result.size,
                                    fallback: result.fallback,
                                    texture: ctx.load_texture(
                                        "export-preview",
                                        result.image,
                                        egui::TextureOptions::LINEAR,
                                    ),
                                }),
                            ));
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.ready = Some((request, Err("导出预览任务中断".into())));
                }
            }
        }
        if !self.active || self.ready.is_some() {
            return;
        }
        let cached = self.prepared.as_ref().map(|(_, scene)| scene.clone());
        let (doc, input) = if cached.is_some() {
            (None, Vec::new())
        } else {
            let input = fonts.map_or_else(Vec::new, |l| l.export_faces(&self.font_requests));
            (Some(session.doc().clone()), input)
        };
        let (send, recv) = mpsc::channel();
        let next_frame = ctx.clone();
        match std::thread::Builder::new()
            .name("export-preview".into())
            .spawn(move || {
                let scene = cached.map(Ok).unwrap_or_else(|| {
                    let doc = doc.ok_or_else(|| "缺少导出快照".to_owned())?;
                    prepare(&doc, input).map(Arc::new)
                });
                let reply = match scene {
                    Ok(scene) => Reply {
                        request,
                        preview: create_preview(&scene, request),
                        scene: Some(scene),
                    },
                    Err(error) => Reply {
                        request,
                        scene: None,
                        preview: Err(error),
                    },
                };
                if send.send(reply).is_ok() {
                    next_frame.request_repaint();
                }
            }) {
            Ok(_) => self.pending = Some(recv),
            Err(_) => self.ready = Some((request, Err("无法启动导出预览".into()))),
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, width: f32, height: f32) -> bool {
        let old = (self.options(), self.format);
        ui.heading("导出图像");
        egui::Grid::new("export-fields")
            .num_columns(2)
            .min_col_width(49.0)
            .show(ui, |ui| {
                ui.label("格式");
                ui.horizontal(|ui| {
                    for (value, label) in [(Format::Png, "PNG"), (Format::Svg, "SVG")] {
                        if ui_style::button(ui, label, self.format == value, egui::vec2(53.0, 26.0))
                            .clicked()
                        {
                            self.format = value;
                        }
                    }
                });
                ui.end_row();
                ui.label("范围");
                ui.horizontal(|ui| {
                    for (value, label, enabled) in [
                        (Range::Artwork, "可见图元", true),
                        (Range::View, "当前视口", self.view.is_some()),
                        (Range::Page, "文档页面", self.page.is_some()),
                    ] {
                        if ui
                            .add_enabled_ui(enabled, |ui| {
                                ui_style::button(
                                    ui,
                                    label,
                                    self.range == value,
                                    egui::vec2(74.0, 26.0),
                                )
                            })
                            .inner
                            .clicked()
                        {
                            self.range = value;
                        }
                    }
                });
                ui.end_row();
                ui.label("背景");
                ui.horizontal(|ui| {
                    for (value, label) in [(true, "透明"), (false, "文档底色")] {
                        if ui_style::button(
                            ui,
                            label,
                            self.transparent == value,
                            egui::vec2(74.0, 26.0),
                        )
                        .clicked()
                        {
                            self.transparent = value;
                        }
                    }
                });
                ui.end_row();
                ui.label("尺寸");
                ui.horizontal_wrapped(|ui| {
                    if ui_style::button(
                        ui,
                        if self.custom_size {
                            "指定像素"
                        } else {
                            "自动尺寸"
                        },
                        self.custom_size,
                        egui::vec2(76.0, 26.0),
                    )
                    .clicked()
                    {
                        self.custom_size = !self.custom_size;
                    }
                    if self.custom_size {
                        ui.add(egui::DragValue::new(&mut self.pixels[0]).range(1..=MAX_SIDE));
                        ui.label("×");
                        ui.add(egui::DragValue::new(&mut self.pixels[1]).range(1..=MAX_SIDE));
                    }
                    ui.add(
                        egui::DragValue::new(&mut self.dpi)
                            .range(1..=MAX_DPI)
                            .suffix(" DPI"),
                    );
                });
                ui.end_row();
            });
        if old != (self.options(), self.format) {
            self.overwrite = None;
            self.notice = None;
            ui.ctx().request_repaint();
        }
        let preview_h = (height - 233.0).clamp(42.0, 252.0);
        let (panel, _) = ui.allocate_exact_size(egui::vec2(width, preview_h), egui::Sense::hover());
        draw_preview(ui, panel, self.ready());
        if let Some((width, height, fallback)) =
            self.ready().map(|p| (p.size[0], p.size[1], p.fallback))
        {
            let status = if fallback {
                " · 使用了回退字面"
            } else {
                ""
            };
            ui.label(format!(
                "{width} × {height} px{status} · 以此预览为准，编辑画布可能不同"
            ));
        } else if let Some((key, Err(error))) = &self.ready
            && key.options == self.options()
            && key.format == self.format
        {
            ui.label(error);
        } else {
            ui.label("正在生成预览，字面就绪后自动更新…");
        }
        if let Some(notice) = &self.notice {
            ui.label(notice);
        }
        let ready = self.ready().is_some();
        ui.horizontal(|ui| {
            let replace = self.overwrite.is_some();
            let label = if replace {
                "确认覆盖副本"
            } else {
                "导出副本…"
            };
            if ui
                .add_enabled_ui(ready, |ui| {
                    ui_style::button(ui, label, true, egui::vec2(122.0, 32.0))
                })
                .inner
                .clicked()
            {
                self.confirm_replace = replace;
                self.choose_path = !replace;
            }
            ui_style::button(ui, "取消", false, egui::vec2(64.0, 32.0)).clicked()
        })
        .inner
    }

    /// Picker cancellation and file-write failures never reach editor state.
    pub fn save(&mut self, picker: impl FnOnce(Format) -> Option<PathBuf>) -> bool {
        let replace = std::mem::take(&mut self.confirm_replace);
        let choose = std::mem::take(&mut self.choose_path);
        if (!replace && !choose) || self.ready().is_none() {
            return false;
        }
        let target = if replace {
            self.overwrite.take()
        } else {
            picker(self.format)
        };
        let Some(target) = target else { return false };
        let Some(ready) = self.ready() else {
            return false;
        };
        let result = if replace {
            ready.encoded.replace_confirmed(&target)
        } else {
            ready.encoded.save_new(&target)
        };
        match result {
            Ok(()) => {
                self.close();
                true
            }
            Err(export::Error::Io(error))
                if !replace
                    && error.kind() == std::io::ErrorKind::AlreadyExists
                    && target.is_file() =>
            {
                self.notice = Some(format!(
                    "目标文件已存在：{}",
                    target.file_name().unwrap_or_default().to_string_lossy()
                ));
                self.overwrite = Some(target);
                false
            }
            Err(error) => {
                self.notice = Some(error.to_string());
                false
            }
        }
    }
}

pub(super) fn pick(format: Format, _path: Option<&Path>) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        lineto_io::dialog::pick_export(format, _path)
    }
    #[cfg(not(windows))]
    {
        let _ = format;
        None
    }
}

fn font_requests(doc: &Document) -> Vec<(FontFamily, FontWeight)> {
    let mut requested = vec![(FontFamily::Sans, FontWeight::Normal)];
    let mut seen = HashSet::from([(FontFamily::Sans, false)]);
    let mut push = |key: (FontFamily, FontWeight)| {
        if seen.insert((key.0.clone(), key.1 == FontWeight::Bold)) {
            requested.push(key);
        }
    };
    for element in doc.elements().visible_in_draw_order() {
        let (text, runs) = match &element.kind {
            ElementKind::Shape {
                text, text_runs, ..
            }
            | ElementKind::Text {
                text, text_runs, ..
            } => (text.as_str(), text_runs.as_slice()),
            ElementKind::Arrow { label, .. } => (label.as_str(), &[][..]),
            _ => continue,
        };
        for span in lineto_render::resolve_text_spans(text, runs, &element.style) {
            if span.font_weight == FontWeight::Bold {
                for key in [
                    (FontFamily::Sans, FontWeight::Bold),
                    (span.font_family.clone(), FontWeight::Normal),
                ] {
                    push(key);
                }
            }
            let key = (span.font_family, span.font_weight);
            push(key);
        }
    }
    requested
}

fn prepare(doc: &Document, input: Vec<ExportFace>) -> Result<ExportScene, String> {
    use skrifa::{MetadataProvider, string::StringId};
    let mut bytes: HashMap<_, Arc<[u8]>> = HashMap::new();
    let mut allowed: HashSet<_> = HashSet::new();
    let fonts: Vec<_> = input
        .into_iter()
        .map(|face| {
            let identity = Arc::as_ptr(&face.data);
            let data: Arc<[u8]> = bytes
                .entry(identity)
                .or_insert_with(|| Arc::from(face.data.font.as_ref()))
                .clone();
            let key = (data.as_ptr(), face.data.index);
            if face.bundled
                && skrifa::FontRef::from_index(&data, face.data.index).is_ok_and(|font| {
                    [StringId::LICENSE_DESCRIPTION, StringId::LICENSE_URL]
                        .into_iter()
                        .any(|id| {
                            font.localized_strings(id)
                                .english_or_first()
                                .is_some_and(|value| {
                                    let value = value.to_string().to_ascii_lowercase();
                                    value.contains("sil open font license")
                                        || value.contains("openfontlicense.org")
                                        || value.contains("scripts.sil.org/ofl")
                                })
                        })
                })
            {
                allowed.insert(key);
            }
            FontFace {
                family: face.family,
                weight: face.weight,
                bytes: data,
                index: face.data.index,
            }
        })
        .collect();
    let fonts = if fonts.is_empty() {
        None
    } else {
        Some(FontSet::new(fonts).map_err(|_| "无法读取导出字面".to_owned())?)
    };
    ExportScene::prepare(&Scene::from_document(doc), fonts.as_ref(), |id| {
        fonts
            .as_ref()
            .and_then(|set| set.face(id))
            .is_some_and(|face| allowed.contains(&(face.bytes.as_ptr(), face.index)))
    })
    .map_err(|err| err.to_string())
}

fn create_preview(scene: &ExportScene, request: Request) -> Result<Preview, String> {
    let pixels = scene
        .render(request.options)
        .map_err(|err| err.to_string())?;
    let encoded = match request.format {
        Format::Png => export::encode_png(&pixels),
        Format::Svg => export::encode(scene, request.options, request.format),
    }
    .map_err(|err| err.to_string())?;
    Ok(Preview {
        size: pixels.size,
        image: thumbnail(&pixels),
        encoded,
        fallback: scene.has_font_fallback(),
    })
}

fn thumbnail(source: &Rgba) -> egui::ColorImage {
    let [w, h] = source.size.map(usize::from);
    let step = w.max(h).div_ceil(1200).max(1);
    if step == 1 {
        return egui::ColorImage::from_rgba_unmultiplied([w, h], &source.pixels);
    }
    let mut pixels = Vec::new();
    for y in (0..h).step_by(step) {
        for x in (0..w).step_by(step) {
            let i = (y * w + x) * 4;
            pixels.extend_from_slice(&source.pixels[i..i + 4]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([w.div_ceil(step), h.div_ceil(step)], &pixels)
}

fn draw_preview(ui: &egui::Ui, panel: egui::Rect, ready: Option<&Ready>) {
    use egui::{Color32, Pos2, Stroke, StrokeKind, Vec2};
    let theme = lineto_theme::Theme::light();
    let painter = ui.painter().with_clip_rect(panel);
    let color = |[r, g, b, a]: [u8; 4]| Color32::from_rgba_unmultiplied(r, g, b, a);
    painter.rect_filled(panel, 6.0, color(theme.palette.island));
    if let Some(ready) = ready {
        let [w, h] = ready.size.map(f32::from);
        let available = panel.shrink(8.0);
        let scale = (available.width() / w).min(available.height() / h);
        let target = egui::Rect::from_center_size(available.center(), Vec2::new(w, h) * scale);
        let p = painter.with_clip_rect(target);
        p.rect_filled(target, 0.0, Color32::WHITE);
        for y in 0..(target.height() / 10.0).ceil() as usize {
            for x in 0..(target.width() / 10.0).ceil() as usize {
                if (x + y) % 2 == 0 {
                    p.rect_filled(
                        egui::Rect::from_min_size(
                            target.min + egui::vec2(x as f32 * 10.0, y as f32 * 10.0),
                            Vec2::splat(10.0),
                        ),
                        0.0,
                        color(theme.palette.border),
                    );
                }
            }
        }
        p.image(
            ready.texture.id(),
            target,
            egui::Rect::from_min_max(Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    painter.rect_stroke(
        panel,
        6.0,
        Stroke::new(1.0, color(theme.palette.border)),
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::{ShapeKind, Style};
    use lineto_engine::Command;

    fn ready_preview(
        dialog: &mut ExportDialog,
        ctx: &egui::Context,
        session: &Session,
        fonts: &mut FontLoader,
    ) -> Result<(), String> {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while std::time::Instant::now() < until {
            dialog.tick(ctx, session, Some(fonts));
            if let Some((_, ready)) = &dialog.ready {
                return ready.as_ref().map(|_| ()).map_err(Clone::clone);
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Err("export preview timed out".into())
    }

    #[test]
    fn export_font_ready_invalidates_stale_preview_and_reuses_current_geometry()
    -> Result<(), Box<dyn std::error::Error>> {
        let ctx = egui::Context::default();
        let mut fonts = FontLoader::install(&ctx);
        let mut session = Session::new();
        let version = fonts.export_epoch();
        session.execute(Command::AddText {
            bounds: Rect::new(0., 0., 120., 72.),
            text: "中文 & A\n第二行".into(),
            text_runs: Vec::new(),
            style: Style {
                font_family: FontFamily::Song,
                ..Default::default()
            },
        });
        let mut dialog = ExportDialog::default();
        dialog.begin(None, session.doc());
        ready_preview(&mut dialog, &ctx, &session, &mut fonts)?;
        assert_eq!(dialog.ready().map(|p| p.fallback), Some(true));
        let old = dialog
            .prepared
            .as_ref()
            .ok_or("missing fallback scene")?
            .1
            .clone();
        assert!(crate::fonts::wait_loaded(
            &mut fonts,
            &ctx,
            &FontFamily::Song
        ));
        assert_ne!(fonts.export_epoch(), version);
        dialog.tick(&ctx, &session, Some(&mut fonts));
        assert!(dialog.ready().is_none());
        dialog.choose_path = true;
        let mut picker_called = false;
        assert!(!dialog.save(|_| {
            picker_called = true;
            None
        }));
        assert!(!picker_called);
        ready_preview(&mut dialog, &ctx, &session, &mut fonts)?;
        assert_eq!(dialog.ready().map(|p| p.fallback), Some(false));
        let current = dialog
            .prepared
            .as_ref()
            .ok_or("missing current scene")?
            .1
            .clone();
        assert_ne!(old, current);
        dialog.format = Format::Svg;
        dialog.dpi = 180;
        assert!(
            dialog.ready().is_none(),
            "stale preview is not saveable before the next frame"
        );
        ready_preview(&mut dialog, &ctx, &session, &mut fonts)?;
        assert!(
            dialog
                .ready()
                .is_some_and(|ready| ready.encoded.bytes().starts_with(b"<svg"))
        );
        assert!(Arc::ptr_eq(
            &dialog.prepared.as_ref().ok_or("missing reused scene")?.1,
            &current
        ));
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn left_menu_export_opens_preview_and_cancel_keeps_the_editing_document()
    -> Result<(), Box<dyn std::error::Error>> {
        use super::super::{
            LineToIoApp,
            tests::{workspace_click, workspace_frame, workspace_label},
        };
        let ctx = egui::Context::default();
        let mut app = LineToIoApp::new();
        app.ensure_fonts(&ctx);
        app.session.execute(Command::AddShape {
            kind: ShapeKind::Rect,
            bounds: Rect::new(140., 120., 300., 200.),
            style: Style::default(),
        });
        let path = PathBuf::from("original.lto");
        app.file_path = Some(path.clone());
        let version = app.session.doc_version();
        let dirty = app.session.has_unsaved_changes();
        let selected = app.session.selection().ids().to_vec();
        for _ in 0..3 {
            workspace_frame(&ctx, &mut app, Vec::new()).drop_without_applying_deltas();
        }
        workspace_click(&ctx, &mut app, egui::pos2(34.0, 34.0));
        let menu = workspace_label(&ctx, &mut app, "导出图像…");
        workspace_click(&ctx, &mut app, menu);
        assert!(app.dialogs.is_open());
        let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
        let mut rendered = false;
        while std::time::Instant::now() < until {
            let output = workspace_frame(&ctx, &mut app, Vec::new());
            rendered |= output.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text().contains("以此预览为准")));
            output.drop_without_applying_deltas();
            if rendered {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(
            rendered,
            "the left menu did not reach the real export preview"
        );
        let cancel = workspace_label(&ctx, &mut app, "取消");
        workspace_click(&ctx, &mut app, cancel);
        assert!(!app.dialogs.is_open());
        assert_eq!(app.file_path, Some(path));
        assert_eq!(app.session.doc_version(), version);
        assert_eq!(app.session.has_unsaved_changes(), dirty);
        assert_eq!(app.session.selection().ids(), selected);
        Ok(())
    }

    #[test]
    fn export_picker_cancel_and_failed_write_leave_preview_and_source_unchanged()
    -> Result<(), Box<dyn std::error::Error>> {
        let ctx = egui::Context::default();
        let mut fonts = FontLoader::install(&ctx);
        let mut session = Session::new();
        session.execute(Command::AddStroke {
            points: vec![
                lineto_geom::Point::new(20., 25.),
                lineto_geom::Point::new(80., 60.),
            ],
            style: Style::default(),
        });
        let before = session.doc_version();
        let mut dialog = ExportDialog::default();
        dialog.begin(None, session.doc());
        ready_preview(&mut dialog, &ctx, &session, &mut fonts)?;
        dialog.choose_path = true;
        assert!(!dialog.save(|_| None));
        assert!(dialog.ready().is_some() && dialog.active);
        let root = std::env::temp_dir().join(format!("b5-export-ui-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let source = root.join("original.lto");
        let copy = root.join("copy.png");
        std::fs::write(&source, b"source unchanged")?;
        dialog.choose_path = true;
        assert!(!dialog.save(|_| Some(source.clone())));
        assert_eq!(std::fs::read(&source)?, b"source unchanged");
        dialog.choose_path = true;
        assert!(!dialog.save(|_| Some(root.join("missing/copy.png"))));
        assert!(dialog.notice.is_some());
        dialog.choose_path = true;
        assert!(dialog.save(|_| Some(copy.clone())));
        assert!(std::fs::read(copy)?.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert_eq!(session.doc_version(), before);
        assert!(session.has_unsaved_changes());
        std::fs::remove_dir_all(&root)?;
        if let Some(fixture) = std::env::var_os("LINETO_TEST_MIXED_DOCUMENT") {
            export_mixed_document(&ctx, &mut fonts, Path::new(&fixture))?;
        }
        Ok(())
    }

    fn export_mixed_document(
        ctx: &egui::Context,
        fonts: &mut FontLoader,
        source: &Path,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let original = std::fs::read(source)?;
        let mut session = Session::new();
        session.load(lineto_io::open(source)?);
        let version = session.doc_version();
        let dir = source.parent().ok_or("missing fixture directory")?;
        for (format, filename) in [(Format::Png, "desktop.png"), (Format::Svg, "desktop.svg")] {
            let mut dialog = ExportDialog::default();
            dialog.begin(None, session.doc());
            dialog.format = format;
            dialog.transparent = true;
            dialog.custom_size = true;
            dialog.pixels = [288, 192];
            ready_preview(&mut dialog, ctx, &session, fonts)?;
            let target = dir.join(filename);
            dialog.choose_path = true;
            assert!(!dialog.save(|_| None));
            assert!(!target.exists());
            dialog.choose_path = true;
            assert!(dialog.save(|_| Some(target.clone())), "{:?}", dialog.notice);
            assert!(target.is_file());
        }
        assert_eq!(session.doc_version(), version);
        assert!(!session.has_unsaved_changes());
        assert_eq!(std::fs::read(source)?, original);
        Ok(())
    }
}
