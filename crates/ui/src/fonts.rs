//! 字体名称由文档枚举表达，只有实际可读的系统字体才提供为选项。
use lineto_doc::FontFamily;
pub(crate) const WORKSPACE_FONT: &str = "workspace_ui";
use std::{path::PathBuf, sync::Arc};

pub(crate) fn label(family: FontFamily) -> &'static str {
    match family {
        FontFamily::Sans => "无衬线（系统）",
        FontFamily::Hei => "黑体",
        FontFamily::Song => "宋体",
    }
}
pub(crate) fn font_id(style: lineto_doc::Style, zoom: f32) -> egui::FontId {
    egui::FontId::new(
        style.font_size * zoom,
        match style.font_family {
            FontFamily::Sans => egui::FontFamily::Proportional,
            FontFamily::Hei => egui::FontFamily::Name("system_hei".into()),
            FontFamily::Song => egui::FontFamily::Name("system_song".into()),
        },
    )
}
type FontReadResult = Result<(FontFamily, Vec<u8>), String>;

/// 名称发现不读取字体内容；最多一个后台读取任务，已加载数据由 Arc 复用。
pub(crate) struct FontLoader {
    definitions: egui::FontDefinitions,
    choices: Vec<(FontFamily, PathBuf)>,
    loaded: Vec<FontFamily>,
    /// 新 UI 字体占据首屏单文件预算；需要文档文字时复用后台读取原字形。
    document_base: Option<FontFamily>,
    failed: Vec<FontFamily>,
    receiver: Option<std::sync::mpsc::Receiver<FontReadResult>>,
    pending: Option<FontFamily>,
    pub warning: Option<String>,
    pub loaded_bytes: usize,
}
impl FontLoader {
    pub fn install(ctx: &egui::Context) -> Self {
        let root = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:/Windows"))
            .join("Fonts");
        let choices: Vec<_> = [
            (FontFamily::Hei, "simhei.ttf"),
            (FontFamily::Sans, "msyh.ttc"),
            (FontFamily::Song, "simsun.ttc"),
        ]
        .into_iter()
        .map(|(family, name)| (family, root.join(name)))
        .filter(|(_, path)| path.is_file())
        .collect();
        let mut this = Self {
            definitions: egui::FontDefinitions::default(),
            choices,
            loaded: Vec::new(),
            document_base: None,
            failed: Vec::new(),
            receiver: None,
            pending: None,
            warning: None,
            loaded_bytes: 0,
        };
        // 微软雅黑 Light 的字形较柔和；先检查大小，不把额外候选读入内存。
        let rounded_path = root.join("msyhl.ttc");
        let rounded = this.choices.first().and_then(|(base, _)| {
            std::fs::metadata(&rounded_path)
                .ok()
                .filter(|m| m.is_file() && m.len() < 12 * 1024 * 1024)?;
            let bytes = std::fs::read(&rounded_path).ok()?;
            Some((*base, bytes))
        });
        let (base, bytes) = if let Some((base, bytes)) = rounded {
            this.document_base = Some(base);
            (Some(base), Some(bytes))
        } else {
            this.choices
                .iter()
                .find_map(|(family, path)| {
                    std::fs::read(path)
                        .ok()
                        .map(|bytes| (Some(*family), Some(bytes)))
                })
                .unwrap_or((None, None))
        };
        if let (Some(base), Some(bytes)) = (base, bytes) {
            this.loaded_bytes = bytes.len();
            this.definitions.font_data.insert(
                "base_cjk".into(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            let mut fallback = this.definitions.families[&egui::FontFamily::Proportional].clone();
            if this.document_base.is_some() {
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
            for name in ["system_hei", "system_song"] {
                this.definitions
                    .families
                    .insert(egui::FontFamily::Name(name.into()), fallback.clone());
            }
            if this.document_base.is_none() {
                this.loaded.push(base);
            }
            ctx.set_fonts(this.definitions.clone());
            return this;
        }
        this.warning = Some(format!(
            "未能读取 {} 下的中文字体；中文可能显示为空框",
            root.display()
        ));
        // 即使字体缺失也保留合法别名，显示诊断而非访问不存在的 family。
        let defaults = this.definitions.families[&egui::FontFamily::Proportional].clone();
        for name in ["system_hei", "system_song"] {
            this.definitions
                .families
                .insert(egui::FontFamily::Name(name.into()), defaults.clone());
        }
        ctx.set_fonts(this.definitions.clone());
        this
    }
    pub fn choices(&self) -> Vec<FontFamily> {
        let mut choices = vec![FontFamily::Sans];
        for (f, _) in &self.choices {
            if !choices.contains(f) {
                choices.push(*f);
            }
        }
        choices
    }
    pub fn is_loaded(&self, family: FontFamily) -> bool {
        self.loaded.contains(&family)
    }
    pub fn pending(&self) -> Option<FontFamily> {
        self.pending
    }
    pub fn request(&mut self, family: FontFamily, ctx: &egui::Context) {
        // 文档无衬线继续匹配旧版本的基础字体，不把新工作区字形写进文档。
        let family = if family == FontFamily::Sans {
            let Some(base) = self.document_base else {
                return;
            };
            base
        } else {
            family
        };
        if self.is_loaded(family) || self.failed.contains(&family) || self.receiver.is_some() {
            return;
        }
        let Some(path) = self
            .choices
            .iter()
            .find(|(f, _)| *f == family)
            .map(|(_, p)| p.clone())
        else {
            return;
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        self.receiver = Some(receiver);
        self.pending = Some(family);
        std::thread::spawn(move || {
            let result = std::fs::read(&path)
                .map(|bytes| (family, bytes))
                .map_err(|error| format!("字体读取失败：{}：{error}", path.display()));
            let _ = sender.send(result);
            ctx.request_repaint();
        });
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
                    Ok((family, bytes)) => {
                        self.loaded_bytes += bytes.len();
                        let key = match family {
                            FontFamily::Song => "system_song",
                            FontFamily::Hei => "system_hei",
                            FontFamily::Sans => "system_sans",
                        };
                        self.definitions
                            .font_data
                            .insert(key.into(), Arc::new(egui::FontData::from_owned(bytes)));
                        if self.document_base == Some(family) {
                            let mut document =
                                self.definitions.families[&egui::FontFamily::Proportional].clone();
                            for face in &mut document {
                                if face == "base_cjk" {
                                    *face = key.into();
                                }
                            }
                            self.definitions
                                .families
                                .insert(egui::FontFamily::Proportional, document.clone());
                            // 未加载的文档候选也沿用原默认字体作回退。
                            for (family, name) in [
                                (FontFamily::Hei, "system_hei"),
                                (FontFamily::Song, "system_song"),
                            ] {
                                if !self.loaded.contains(&family) {
                                    self.definitions.families.insert(
                                        egui::FontFamily::Name(name.into()),
                                        document.clone(),
                                    );
                                }
                            }
                        }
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
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                self.pending = None;
                self.warning = Some("字体加载任务已结束，未返回数据".into());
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

#[cfg(all(test, target_os = "windows"))]
mod tests {
    #[test]
    fn system_font_provides_actual_chinese_glyphs() {
        let ctx = egui::Context::default();
        let available = super::install(&ctx).unwrap_or_default();
        assert!(available.len() >= 2);
        ctx.run_ui(egui::RawInput::default(), |_| {
            for &family in &available {
                let style = lineto_doc::Style {
                    font_family: family,
                    ..Default::default()
                };
                assert!(
                    ctx.fonts_mut(|f| f.has_glyphs(&super::font_id(style, 1.0), "中文图形文字"))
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
        assert!(choices.contains(&lineto_doc::FontFamily::Sans));
        println!("FONT_READY {}", start.elapsed().as_micros());
        if std::env::var_os("LINETO_FONT_PROBE").is_some() {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    }
    #[test]
    fn workspace_font_is_separate_from_deferred_document_fallback() {
        use super::*;
        let ctx = egui::Context::default();
        let mut fonts = FontLoader::install(&ctx);
        let Some(base) = fonts.document_base else {
            // 已装字体不含合格的圆润候选时，路径应回到单份基础字体。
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
        assert!(initial < 12 * 1024 * 1024 && !fonts.is_loaded(base));
        ctx.run_ui(egui::RawInput::default(), |_| {
            assert!(ctx.fonts_mut(|f| f.has_glyphs(
                &egui::FontId::new(16.0, ui.clone()),
                "命令查找 视图 操作说明"
            )));
        })
        .drop_without_applying_deltas();
        fonts.request(FontFamily::Sans, &ctx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while fonts.pending().is_some() && std::time::Instant::now() < deadline {
            fonts.poll(&ctx);
            std::thread::yield_now();
        }
        assert!(fonts.is_loaded(base) && fonts.loaded_bytes > initial);
        assert_eq!(fonts.definitions.families[&ui], defaults);
        assert!(
            !fonts.definitions.families[&egui::FontFamily::Proportional]
                .iter()
                .any(|face| face == "base_cjk")
        );
        assert_eq!(lineto_doc::Style::default().font_size, 14.0);
    }
    #[test]
    fn startup_reads_one_font_and_hover_preload_is_deduplicated() {
        use super::*;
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
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while fonts.pending().is_some() && std::time::Instant::now() < end {
            fonts.poll(&ctx);
            std::thread::yield_now();
        }
        assert!(fonts.is_loaded(FontFamily::Song));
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
    fn failed_font_load_reports_error_and_does_not_retry_every_frame() {
        use super::*;
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        loader.choices.retain(|(f, _)| *f != FontFamily::Song);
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
        use super::*;
        let start = std::time::Instant::now();
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        loader.request(FontFamily::Song, &ctx);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while loader.pending().is_some() && std::time::Instant::now() < end {
            loader.poll(&ctx);
            std::thread::yield_now();
        }
        assert!(loader.is_loaded(FontFamily::Song));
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
