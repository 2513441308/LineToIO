//! 字体名称由文档枚举表达，只有实际可读的系统字体才提供为选项。
use lineto_doc::{FontFamily, FontWeight};
use std::{collections::VecDeque, path::PathBuf, sync::Arc};

pub(crate) const WORKSPACE_FONT: &str = "workspace_ui";

/// 统一的文本排版与绘制入口；属性面板、原位编辑器和画布都通过它处理字重。
pub(crate) struct TextRenderer;

impl TextRenderer {
    pub(crate) fn layout(
        painter: &egui::Painter,
        text: &str,
        style: lineto_doc::Style,
        zoom: f32,
        width: f32,
    ) -> Arc<egui::Galley> {
        Self::layout_colored(painter, text, style, zoom, width, text_color(style))
    }

    pub(crate) fn layout_colored(
        painter: &egui::Painter,
        text: &str,
        style: lineto_doc::Style,
        zoom: f32,
        width: f32,
        color: egui::Color32,
    ) -> Arc<egui::Galley> {
        let mut job =
            egui::text::LayoutJob::simple(text.to_owned(), font_id(style, zoom), color, width);
        job.halign = match style.text_align {
            lineto_doc::TextAlign::Left => egui::Align::LEFT,
            lineto_doc::TextAlign::Center => egui::Align::Center,
            lineto_doc::TextAlign::Right => egui::Align::RIGHT,
        };
        if style.font_weight == FontWeight::Bold {
            job.sections[0].format.extra_letter_spacing = bold_strength(style, zoom) * 0.35;
        }
        painter.layout_job(job)
    }

    pub(crate) fn paint_galley(
        painter: &egui::Painter,
        pos: egui::Pos2,
        galley: Arc<egui::Galley>,
        style: lineto_doc::Style,
        color: egui::Color32,
        zoom: f32,
    ) {
        paint_galley(painter, pos, galley, style, color, zoom);
    }

    pub(crate) fn paint_overlay(
        painter: &egui::Painter,
        pos: egui::Pos2,
        galley: Arc<egui::Galley>,
        style: lineto_doc::Style,
        color: egui::Color32,
        zoom: f32,
    ) {
        for offset in bold_offsets(style, zoom) {
            if offset != egui::Vec2::ZERO {
                painter.galley(pos + offset, galley.clone(), color);
            }
        }
    }

    pub(crate) fn bold_overlay_strength(style: lineto_doc::Style, zoom: f32) -> f32 {
        bold_strength(style, zoom)
    }
}

fn text_color(style: lineto_doc::Style) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(
        style.text_color[0],
        style.text_color[1],
        style.text_color[2],
        style.text_color[3],
    )
}

fn bold_strength(style: lineto_doc::Style, zoom: f32) -> f32 {
    (style.font_size * zoom * 0.09).clamp(1.2, 4.0)
}

pub(crate) fn label(family: FontFamily) -> &'static str {
    match family {
        FontFamily::Sans => "微软雅黑",
        FontFamily::Hei => "黑体",
        FontFamily::Song => "宋体",
        FontFamily::Kai => "楷体",
        FontFamily::FangSong => "仿宋",
        FontFamily::LiShu => "隶书",
        FontFamily::YouYuan => "幼圆",
        FontFamily::StKaiti => "华文楷体",
        FontFamily::StSong => "华文中宋",
        FontFamily::StXihei => "华文细黑",
        FontFamily::DengXian => "等线",
    }
}

/// 每种字体对应的系统文件名与 TTC 内序号。
///
/// 只在这里声明映射；`FontLoader::install` 过滤掉系统上不存在的项，
/// 因此缺少某个字体时它自然不出现在候选里，不需要额外兜底分支。
fn font_file(family: FontFamily) -> (&'static str, u32) {
    match family {
        FontFamily::Sans => ("msyh.ttc", 0),
        FontFamily::Hei => ("simhei.ttf", 0),
        FontFamily::Song => ("simsun.ttc", 0),
        FontFamily::Kai => ("simkai.ttf", 0),
        FontFamily::FangSong => ("simfang.ttf", 0),
        FontFamily::LiShu => ("SIMLI.TTF", 0),
        FontFamily::YouYuan => ("SIMYOU.TTF", 0),
        FontFamily::StKaiti => ("STKAITI.TTF", 0),
        FontFamily::StSong => ("STSONG.TTF", 0),
        FontFamily::StXihei => ("STXIHEI.TTF", 0),
        FontFamily::DengXian => ("Deng.ttf", 0),
    }
}

/// 每个字体在 egui 里登记的 family 名。
pub(crate) fn family_key(family: FontFamily) -> &'static str {
    match family {
        FontFamily::Sans => "system_sans",
        FontFamily::Hei => "system_hei",
        FontFamily::Song => "system_song",
        FontFamily::Kai => "system_kai",
        FontFamily::FangSong => "system_fangsong",
        FontFamily::LiShu => "system_lishu",
        FontFamily::YouYuan => "system_youyuan",
        FontFamily::StKaiti => "system_stkaiti",
        FontFamily::StSong => "system_stsong",
        FontFamily::StXihei => "system_stxihei",
        FontFamily::DengXian => "system_dengxian",
    }
}

/// 文档用的 `FontId`。无衬线继续使用工作区默认中西文混排字体。
pub(crate) fn font_id(style: lineto_doc::Style, zoom: f32) -> egui::FontId {
    let family = match style.font_family {
        FontFamily::Sans => egui::FontFamily::Proportional,
        other => egui::FontFamily::Name(family_key(other).into()),
    };
    egui::FontId::new(style.font_size * zoom, family)
}

/// 粗体用同色微偏移叠画模拟，不依赖每种中文字体都附带粗体文件；
/// 系统只有雅黑、宋体、等线提供独立的粗体字库，其余字族会静默回退成常规体。
fn bold_offsets(style: lineto_doc::Style, zoom: f32) -> [egui::Vec2; 4] {
    match style.font_weight {
        FontWeight::Normal => [egui::Vec2::ZERO; 4],
        FontWeight::Bold => {
            let r = bold_strength(style, zoom);
            [
                egui::vec2(r, 0.0),
                egui::vec2(-r, 0.0),
                egui::vec2(0.0, r * 0.7),
                egui::vec2(0.0, -r * 0.7),
            ]
        }
    }
}

/// 按字重绘制一段已排版文本：常规一次画完，粗体先偏移叠画再加原位置。
pub(crate) fn paint_galley(
    painter: &egui::Painter,
    pos: egui::Pos2,
    galley: Arc<egui::Galley>,
    style: lineto_doc::Style,
    color: egui::Color32,
    zoom: f32,
) {
    for offset in bold_offsets(style, zoom) {
        if offset != egui::Vec2::ZERO {
            painter.galley(pos + offset, galley.clone(), color);
        }
    }
    painter.galley(pos, galley, color);
}

type FontReadResult = Result<(FontFamily, Vec<u8>, u32), String>;

/// 名称发现不读取字体内容；最多一个后台读取任务，已加载数据由 Arc 复用。
pub(crate) struct FontLoader {
    definitions: egui::FontDefinitions,
    /// 系统上实际存在的字体文件。序号用于 TTC 内选取具体字面。
    choices: Vec<(FontFamily, PathBuf, u32)>,
    loaded: Vec<FontFamily>,
    /// 首屏已读入的基础字形所对应的字族；再次选择它无需重复读取。
    document_base: Option<FontFamily>,
    failed: Vec<FontFamily>,
    receiver: Option<std::sync::mpsc::Receiver<FontReadResult>>,
    pending: Option<FontFamily>,
    /// 等待读取的字体；同一时刻只有一个后台任务，避免抢磁盘与内存峰值。
    wanted: VecDeque<FontFamily>,
    pub warning: Option<String>,
    pub loaded_bytes: usize,
}
impl FontLoader {
    pub fn install(ctx: &egui::Context) -> Self {
        let root = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:/Windows"))
            .join("Fonts");
        let choices: Vec<_> = FontFamily::ALL
            .iter()
            .map(|family| {
                let (name, index) = font_file(*family);
                (*family, root.join(name), index)
            })
            .filter(|(_, path, _)| path.is_file())
            .collect();
        let mut this = Self {
            definitions: egui::FontDefinitions::default(),
            choices,
            loaded: Vec::new(),
            document_base: None,
            failed: Vec::new(),
            receiver: None,
            pending: None,
            wanted: VecDeque::new(),
            warning: None,
            loaded_bytes: 0,
        };
        // 微软雅黑 Light 字形较柔和；先检查大小，不把额外候选读入内存。
        let rounded_path = root.join("msyhl.ttc");
        let rounded = std::fs::metadata(&rounded_path)
            .ok()
            .filter(|m| m.is_file() && m.len() < 12 * 1024 * 1024)
            .and_then(|_| std::fs::read(&rounded_path).ok());
        let (base, bytes) = if let Some(bytes) = rounded {
            (Some(FontFamily::Sans), bytes)
        } else {
            match this.choices.iter().find_map(|(family, path, _)| {
                std::fs::read(path).ok().map(|bytes| (*family, bytes))
            }) {
                Some((family, bytes)) => (Some(family), bytes),
                None => (None, Vec::new()),
            }
        };
        if let Some(base) = base {
            this.loaded_bytes = bytes.len();
            this.definitions.font_data.insert(
                "base_cjk".into(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            let mut fallback = this.definitions.families[&egui::FontFamily::Proportional].clone();
            if base == FontFamily::Sans {
                let mut ui = vec!["base_cjk".into()];
                ui.extend(fallback.iter().cloned());
                this.definitions
                    .families
                    .insert(egui::FontFamily::Name(WORKSPACE_FONT.into()), ui);
            }
            fallback.push("base_cjk".into());
            this.definitions
                .families
                .insert(egui::FontFamily::Proportional, fallback.clone());
            // 文档字体一律登记为命名 family：未加载时绑定回退链而不是缺失，
            // 这样旧文件里的任意字族都有合法别名，不会访问不存在的 family。
            for family in FontFamily::ALL {
                let key = family_key(family);
                this.definitions
                    .families
                    .insert(egui::FontFamily::Name(key.into()), fallback.clone());
            }
            this.document_base = Some(base);
            this.loaded.push(base);
            ctx.set_fonts(this.definitions.clone());
            return this;
        }
        this.warning = Some(format!(
            "未能读取 {} 下的中文字体；中文可能显示为空框",
            root.display()
        ));
        // 即使字体缺失也保留合法别名，显示诊断而非访问不存在的 family。
        let defaults = this.definitions.families[&egui::FontFamily::Proportional].clone();
        for family in FontFamily::ALL {
            let key = family_key(family);
            this.definitions
                .families
                .insert(egui::FontFamily::Name(key.into()), defaults.clone());
        }
        ctx.set_fonts(this.definitions.clone());
        this
    }

    /// 界面上可选的字体：系统里确实存在文件，无衬线总是可用。
    pub fn choices(&self) -> Vec<FontFamily> {
        FontFamily::ALL
            .iter()
            .copied()
            .filter(|family| {
                *family == FontFamily::Sans || self.choices.iter().any(|(f, _, _)| f == family)
            })
            .collect()
    }

    pub fn is_loaded(&self, family: FontFamily) -> bool {
        self.loaded.contains(&family)
    }

    pub fn pending(&self) -> Option<FontFamily> {
        self.pending
    }

    /// 请求按需读取。后台已有任务时排队，同一字族只排一次。
    pub fn request(&mut self, family: FontFamily, ctx: &egui::Context) {
        let family = if family == FontFamily::Sans {
            match self.document_base {
                Some(base) => base,
                None => return,
            }
        } else {
            family
        };
        if self.is_loaded(family) || self.failed.contains(&family) {
            return;
        }
        if self.pending == Some(family) || self.wanted.contains(&family) {
            return;
        }
        if !self.choices.iter().any(|(f, _, _)| *f == family) {
            return;
        }
        if self.receiver.is_some() {
            self.wanted.push_back(family);
            return;
        }
        self.start(family, ctx);
    }

    fn start(&mut self, family: FontFamily, ctx: &egui::Context) {
        let Some((_, path, index)) = self
            .choices
            .iter()
            .find(|(f, _, _)| *f == family)
            .map(|(f, p, i)| (*f, p.clone(), *i))
        else {
            return;
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        self.receiver = Some(receiver);
        self.pending = Some(family);
        std::thread::spawn(move || {
            let result = std::fs::read(&path)
                .map(|bytes| (family, bytes, index))
                .map_err(|error| format!("字体读取失败：{}：{error}", path.display()));
            let _ = sender.send(result);
            ctx.request_repaint();
        });
    }

    /// 完成一个任务后立即启动队列里的下一个，保持界面响应。
    fn pump(&mut self, ctx: &egui::Context) {
        if self.receiver.is_some() {
            return;
        }
        while let Some(next) = self.wanted.pop_front() {
            if self.is_loaded(next) || self.failed.contains(&next) {
                continue;
            }
            self.start(next, ctx);
            return;
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.receiver else {
            return;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.receiver = None;
                let pending = self.pending.take();
                match result {
                    Ok((family, bytes, index)) => {
                        self.loaded_bytes += bytes.len();
                        let key = family_key(family);
                        let data = egui::FontData {
                            index,
                            ..egui::FontData::from_owned(bytes)
                        };
                        self.definitions
                            .font_data
                            .insert(key.into(), Arc::new(data));
                        let mut fallbacks = vec![key.into()];
                        fallbacks.extend(
                            self.definitions.families[&egui::FontFamily::Proportional].clone(),
                        );
                        self.definitions
                            .families
                            .insert(egui::FontFamily::Name(key.into()), fallbacks);
                        self.loaded.push(family);
                        self.warning = None;
                        ctx.set_fonts(self.definitions.clone());
                        ctx.request_repaint();
                    }
                    Err(error) => {
                        if let Some(f) = pending {
                            self.failed.push(f);
                        }
                        self.warning = Some(error);
                    }
                }
                self.pump(ctx);
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                self.pending = None;
                self.warning = Some("字体加载任务已结束，未返回数据".into());
                self.pump(ctx);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
}

#[cfg(test)]
pub(crate) fn install(ctx: &egui::Context) -> Result<Vec<FontFamily>, String> {
    let loader = FontLoader::install(ctx);
    if let Some(error) = loader.warning {
        Err(error)
    } else {
        Ok(loader.choices())
    }
}

#[cfg(test)]
pub(crate) fn wait_loaded(
    loader: &mut FontLoader,
    ctx: &egui::Context,
    family: FontFamily,
) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while loader.pending().is_some() && std::time::Instant::now() < end {
        loader.poll(ctx);
        std::thread::yield_now();
    }
    loader.is_loaded(family)
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    #[test]
    fn every_document_font_resolves_to_real_chinese_glyphs() {
        let ctx = egui::Context::default();
        let available = super::install(&ctx).unwrap_or_default();
        assert!(
            available.len() >= 9,
            "至少九种候选字体，实际 {} 种",
            available.len()
        );
        let mut labels: Vec<_> = available.iter().map(|f| label(*f)).collect();
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), available.len(), "候选名称不能重复");
        ctx.run_ui(egui::RawInput::default(), |_| {
            for &family in &available {
                let style = lineto_doc::Style {
                    font_family: family,
                    ..Default::default()
                };
                assert!(
                    ctx.fonts_mut(|f| f.has_glyphs(&font_id(style, 1.0), "中文图形文字")),
                    "{} 必须有中文回退字形",
                    label(family)
                );
            }
        })
        .drop_without_applying_deltas();
    }
    #[test]
    fn startup_font_memory_probe() {
        let start = std::time::Instant::now();
        let ctx = egui::Context::default();
        let choices = super::install(&ctx).unwrap_or_default();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label("图形 属性 字体 颜色 中文 English");
        })
        .drop_without_applying_deltas();
        assert!(choices.contains(&FontFamily::Sans));
        println!("FONT_READY {}", start.elapsed().as_micros());
        if std::env::var_os("LINETO_FONT_PROBE").is_some() {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    }
    #[test]
    fn workspace_font_is_separate_from_deferred_document_fallback() {
        let ctx = egui::Context::default();
        let mut fonts = FontLoader::install(&ctx);
        let Some(base) = fonts.document_base else {
            // 已装字体不含合格的基础候选时，路径应回到单份基础字体。
            assert!(
                !fonts
                    .definitions
                    .families
                    .contains_key(&egui::FontFamily::Name(WORKSPACE_FONT.into()))
            );
            return;
        };
        let ui = egui::FontFamily::Name(WORKSPACE_FONT.into());
        let defaults = fonts.definitions.families[&ui].clone();
        assert_eq!(defaults.first().map(String::as_str), Some("base_cjk"));
        let initial = fonts.loaded_bytes;
        assert!(initial < 12 * 1024 * 1024 && fonts.is_loaded(base));
        ctx.run_ui(egui::RawInput::default(), |_| {
            assert!(ctx.fonts_mut(|f| f.has_glyphs(
                &egui::FontId::new(16.0, ui.clone()),
                "命令查找 视图 操作说明"
            )));
        })
        .drop_without_applying_deltas();
        // 读取另一种字族只替换它自己的命名 family，工作区和默认混排字体不受影响。
        let proportional = fonts.definitions.families[&egui::FontFamily::Proportional].clone();
        fonts.request(FontFamily::Kai, &ctx);
        assert!(
            super::wait_loaded(&mut fonts, &ctx, FontFamily::Kai),
            "楷体应完成加载"
        );
        assert!(fonts.loaded_bytes > initial);
        assert_eq!(fonts.definitions.families[&ui], defaults);
        assert_eq!(
            fonts.definitions.families[&egui::FontFamily::Proportional],
            proportional
        );
        let kai = egui::FontFamily::Name(family_key(FontFamily::Kai).into());
        assert_eq!(
            fonts.definitions.families[&kai].first().map(String::as_str),
            Some("system_kai")
        );
        assert_eq!(lineto_doc::Style::default().font_size, 14.0);
    }
    #[test]
    fn bold_and_regular_produce_different_glyph_paint_counts() {
        let ctx = egui::Context::default();
        let mut regular = ctx.run_ui(egui::RawInput::default(), |ui| {
            let style = lineto_doc::Style::default();
            let galley = ui.painter().layout_no_wrap(
                "测试".into(),
                font_id(style, 1.0),
                egui::Color32::BLACK,
            );
            paint_galley(
                ui.painter(),
                egui::pos2(10.0, 10.0),
                galley,
                style,
                egui::Color32::BLACK,
                1.0,
            );
        });
        regular.textures_delta.clear();
        let mut bold = ctx.run_ui(egui::RawInput::default(), |ui| {
            let style = lineto_doc::Style {
                font_weight: FontWeight::Bold,
                ..Default::default()
            };
            let galley = ui.painter().layout_no_wrap(
                "测试".into(),
                font_id(style, 1.0),
                egui::Color32::BLACK,
            );
            paint_galley(
                ui.painter(),
                egui::pos2(10.0, 10.0),
                galley,
                style,
                egui::Color32::BLACK,
                1.0,
            );
        });
        bold.textures_delta.clear();
        let regular_count = regular.shapes.len();
        let bold_count = bold.shapes.len();
        regular.drop_without_applying_deltas();
        bold.drop_without_applying_deltas();
        assert!(
            bold_count > regular_count,
            "粗体应有额外叠画，常规 {regular_count}，粗体 {bold_count}"
        );
    }
    #[test]
    fn startup_reads_one_font_and_hover_preload_is_deduplicated() {
        let ctx = egui::Context::default();
        let mut fonts = FontLoader::install(&ctx);
        assert_eq!(
            fonts
                .definitions
                .font_data
                .keys()
                .filter(|k| k.as_str() == "base_cjk")
                .count(),
            1
        );
        assert!(!fonts.is_loaded(FontFamily::Song));
        let base_bytes = fonts.loaded_bytes;
        assert!(base_bytes < 12 * 1024 * 1024, "首屏不加载全部 TTC");
        fonts.request(FontFamily::Song, &ctx);
        fonts.request(FontFamily::Song, &ctx);
        assert_eq!(fonts.pending(), Some(FontFamily::Song));
        assert!(super::wait_loaded(&mut fonts, &ctx, FontFamily::Song));
        let loaded_bytes = fonts.loaded_bytes;
        fonts.request(FontFamily::Song, &ctx);
        assert!(fonts.pending().is_none());
        assert_eq!(fonts.loaded_bytes, loaded_bytes);
        assert!(loaded_bytes > base_bytes);
        ctx.run_ui(egui::RawInput::default(), |_| {
            assert!(ctx.fonts_mut(|f| f.has_glyphs(
                &font_id(
                    lineto_doc::Style {
                        font_family: FontFamily::Song,
                        ..Default::default()
                    },
                    1.0
                ),
                "中文宋体"
            )));
        })
        .drop_without_applying_deltas();
    }
    #[test]
    fn picker_queue_loads_fonts_one_at_a_time_and_skips_loaded() {
        let ctx = egui::Context::default();
        let mut fonts = FontLoader::install(&ctx);
        let wanted = [FontFamily::Kai, FontFamily::YouYuan];
        for family in wanted {
            fonts.request(family, &ctx);
        }
        // 第一个立刻开始，第二个排队；同一时刻只有一个读取任务。
        assert_eq!(fonts.pending(), Some(FontFamily::Kai));
        assert!(fonts.wanted.contains(&FontFamily::YouYuan));
        for family in wanted {
            assert!(super::wait_loaded(&mut fonts, &ctx, family), "{family:?}");
        }
        assert!(fonts.wanted.is_empty());
        let bytes = fonts.loaded_bytes;
        for family in wanted {
            fonts.request(family, &ctx);
        }
        assert!(fonts.pending().is_none());
        assert_eq!(fonts.loaded_bytes, bytes);
    }
    #[test]
    fn failed_font_load_reports_error_and_does_not_retry_every_frame() {
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        loader.choices.retain(|(f, _, _)| *f != FontFamily::Song);
        loader.choices.push((
            FontFamily::Song,
            std::env::temp_dir().join(format!(
                "lineto-missing-font-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos()
            )),
            0,
        ));
        loader.request(FontFamily::Song, &ctx);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while loader.pending().is_some() && std::time::Instant::now() < end {
            loader.poll(&ctx);
            std::thread::yield_now();
        }
        assert!(loader.warning.is_some());
        assert!(!loader.is_loaded(FontFamily::Song));
        for _ in 0..3 {
            loader.request(FontFamily::Song, &ctx);
            assert!(loader.pending().is_none());
        }
        ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label(egui::RichText::new("中文回退").font(font_id(
                lineto_doc::Style {
                    font_family: FontFamily::Song,
                    ..Default::default()
                },
                1.0,
            )));
        })
        .drop_without_applying_deltas();
    }
    #[test]
    fn selected_font_memory_probe() {
        let start = std::time::Instant::now();
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        loader.request(FontFamily::Song, &ctx);
        assert!(super::wait_loaded(&mut loader, &ctx, FontFamily::Song));
        let bytes = loader.loaded_bytes;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label("图形 属性 字体 颜色 中文 English");
            ui.label(egui::RichText::new("中文宋体 English").font(font_id(
                lineto_doc::Style {
                    font_family: FontFamily::Song,
                    ..Default::default()
                },
                1.0,
            )));
        })
        .drop_without_applying_deltas();
        for _ in 0..20 {
            loader.request(FontFamily::Song, &ctx);
        }
        assert_eq!(loader.loaded_bytes, bytes);
        assert!(loader.pending().is_none());
        println!("FONT_READY {}", start.elapsed().as_micros());
        if std::env::var_os("LINETO_FONT_PROBE").is_some() {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    }
}
