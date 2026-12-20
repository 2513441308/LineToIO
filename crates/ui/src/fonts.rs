//! 字体名称由文档枚举表达，只有实际可读的系统字体才提供为选项。
use lineto_doc::{FontFamily, FontWeight, Style, TextRun};
use std::{collections::VecDeque, path::PathBuf, sync::Arc};

pub(crate) const WORKSPACE_FONT: &str = "workspace_ui";

/// 界面文字入口：字体候选名称、字重预览等界面内文字。
/// 只接收字族、字重、像素字号与颜色，不读取文档字号、画布缩放或对齐。
pub(crate) struct UiText;

impl UiText {
    pub(crate) fn layout(
        painter: &egui::Painter,
        text: &str,
        family: FontFamily,
        weight: FontWeight,
        px_size: f32,
        color: egui::Color32,
        width: f32,
    ) -> Arc<egui::Galley> {
        let real_bold = weight == FontWeight::Bold && real_bold_ready(painter, family);
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            font_id_for_weight(family, weight, px_size, real_bold),
            color,
            width,
        );
        job.halign = egui::Align::LEFT;
        if weight == FontWeight::Bold && !real_bold {
            job.sections[0].format.extra_letter_spacing = fake_bold_tracking(px_size);
        }
        painter.layout_job(job)
    }

    pub(crate) fn paint(
        painter: &egui::Painter,
        pos: egui::Pos2,
        galley: Arc<egui::Galley>,
        family: FontFamily,
        weight: FontWeight,
        px_size: f32,
        color: egui::Color32,
    ) {
        // 真实粗体字库就绪后不再叠画；未就绪或该字族没有粗体文件时走受控偏移降级。
        if weight == FontWeight::Bold && !real_bold_ready(painter, family) {
            paint_bold_offsets(painter, pos, galley.clone(), px_size, color);
        }
        painter.galley(pos, galley, color);
    }
}

/// 画布与文档文字入口：使用文档样式、缩放与分段文字样式。
/// 同一份排版结果既用于测量也用于绘制；粗体优先使用按需加载的真实粗体字库，
/// 没有粗体字库时才降级为受控同色偏移叠画。
pub(crate) struct CanvasText;

impl CanvasText {
    pub(crate) fn layout(
        painter: &egui::Painter,
        text: &str,
        style: Style,
        zoom: f32,
        width: f32,
    ) -> Arc<egui::Galley> {
        layout_canvas(painter, text, &[], style, zoom, width, None)
    }

    pub(crate) fn layout_runs(
        painter: &egui::Painter,
        text: &str,
        runs: &[TextRun],
        style: Style,
        zoom: f32,
        width: f32,
    ) -> Arc<egui::Galley> {
        layout_canvas(painter, text, runs, style, zoom, width, None)
    }

    pub(crate) fn paint_runs(
        painter: &egui::Painter,
        rect: egui::Rect,
        text: &str,
        runs: &[TextRun],
        style: Style,
        zoom: f32,
    ) {
        if text.is_empty() {
            return;
        }
        let rect = rect.shrink(8.0 * zoom);
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return;
        }
        let color = text_color(style);
        let galley = Self::layout_runs(painter, text, runs, style, zoom, rect.width());
        let x = match style.text_align {
            lineto_doc::TextAlign::Left => rect.min.x - galley.rect.min.x,
            lineto_doc::TextAlign::Center => rect.center().x - galley.rect.center().x,
            lineto_doc::TextAlign::Right => rect.max.x - galley.rect.max.x,
        };
        // 文字高于形状时以形状中心上下对称溢出并完整显示，不再裁到内容矩形；
        // 水平仍按 rect 宽度换行，视口裁剪交给画布自身裁剪。
        let pos = egui::pos2(x, rect.center().y - galley.size().y / 2.0);
        painter.galley(pos, galley.clone(), color);
        Self::paint_bold_runs(painter, pos, &galley, text, runs, style, zoom, rect.width());
    }

    /// 在已画好基础字形的画面上只补画降级粗体字形；供 `TextEdit` 正文沿用同一套粗体。
    /// 真实粗体字库已就绪的字族不需要补画。
    pub(crate) fn paint_bold_runs(
        painter: &egui::Painter,
        pos: egui::Pos2,
        base: &Arc<egui::Galley>,
        text: &str,
        runs: &[TextRun],
        style: Style,
        zoom: f32,
        width: f32,
    ) {
        let spans = effective_spans(text, runs, style);
        let mut keys = std::collections::BTreeSet::new();
        let mut all_fake_bold = true;
        for span in &spans {
            let fake_bold = span.style.font_weight == FontWeight::Bold
                && !real_bold_ready(painter, span.style.font_family);
            if fake_bold {
                keys.insert(bold_key(span.style.font_size * zoom));
            } else {
                all_fake_bold = false;
            }
        }
        if keys.is_empty() {
            return;
        }
        let color = text_color(style);
        if all_fake_bold && keys.len() == 1 {
            let Some(&key) = keys.iter().next() else {
                return;
            };
            paint_bold_offsets(painter, pos, base.clone(), key as f32 / 100.0, color);
            return;
        }
        for key in keys {
            let galley = layout_canvas(painter, text, runs, style, zoom, width, Some(key));
            paint_bold_offsets(painter, pos, galley, key as f32 / 100.0, color);
        }
    }
}

fn text_color(style: Style) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(
        style.text_color[0],
        style.text_color[1],
        style.text_color[2],
        style.text_color[3],
    )
}

/// 没有真实粗体字库时的降级强度：偏移不超过笔画宽度，避免细笔画被拆成平行重影；
/// 随字号与缩放一起变化，并设上限防止大字号过粗。
fn bold_strength(px_size: f32) -> f32 {
    (px_size * 0.03).clamp(0.4, 1.6)
}

/// 降级叠画时的字距补偿：不小于横向偏移再加保护间距，从规则上保证邻字墨迹不重叠。
fn fake_bold_tracking(px_size: f32) -> f32 {
    bold_strength(px_size) + 0.35
}

/// 降级粗体只向右与上下微偏移：不向左侧扩张，配合字距补偿即可杜绝邻字压边。
fn bold_offsets(px_size: f32) -> [egui::Vec2; 3] {
    let r = bold_strength(px_size);
    [
        egui::vec2(r, 0.0),
        egui::vec2(0.0, r * 0.7),
        egui::vec2(0.0, -r * 0.7),
    ]
}

fn paint_bold_offsets(
    painter: &egui::Painter,
    pos: egui::Pos2,
    galley: Arc<egui::Galley>,
    px_size: f32,
    color: egui::Color32,
) {
    for offset in bold_offsets(px_size) {
        painter.galley(pos + offset, galley.clone(), color);
    }
}

fn bold_key(px_size: f32) -> u32 {
    (px_size * 100.0).round().max(0.0) as u32
}

#[derive(Clone, Copy)]
struct StyledSpan {
    start: usize,
    end: usize,
    style: Style,
}

/// 把基准样式与分段样式解析为互不重叠的有效样式区间。
fn effective_spans(text: &str, runs: &[TextRun], style: Style) -> Vec<StyledSpan> {
    let char_count = text.chars().count();
    let mut boundaries = vec![0, char_count];
    boundaries.extend(
        runs.iter()
            .flat_map(|run| [run.start.min(char_count), run.end.min(char_count)]),
    );
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut spans = Vec::new();
    for pair in boundaries.windows(2) {
        let (start, end) = (pair[0], pair[1]);
        if start >= end {
            continue;
        }
        let mut span_style = style;
        if let Some(over) = runs.iter().find(|run| run.start <= start && run.end >= end) {
            if let Some(family) = over.style.font_family {
                span_style.font_family = family;
            }
            if let Some(size) = over.style.font_size {
                span_style.font_size = size;
            }
            if let Some(weight) = over.style.font_weight {
                span_style.font_weight = weight;
            }
        }
        spans.push(StyledSpan {
            start,
            end,
            style: span_style,
        });
    }
    spans
}

/// `bold_mask` 为 `Some(key)` 时只把对应像素大小的粗体区间画成可见颜色，
/// 其余区间保持透明；用于在不重复绘制正常文字的前提下补画粗体。
fn layout_canvas(
    painter: &egui::Painter,
    text: &str,
    runs: &[TextRun],
    style: Style,
    zoom: f32,
    width: f32,
    bold_mask: Option<u32>,
) -> Arc<egui::Galley> {
    let color = text_color(style);
    let spans = effective_spans(text, runs, style);
    let chars: Vec<char> = text.chars().collect();
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    for span in &spans {
        let piece: String = chars[span.start..span.end].iter().collect();
        let px_size = span.style.font_size * zoom;
        let real_bold = span.style.font_weight == FontWeight::Bold
            && real_bold_ready(painter, span.style.font_family);
        let span_color = match bold_mask {
            Some(key)
                if span.style.font_weight == FontWeight::Bold
                    && !real_bold
                    && bold_key(px_size) == key =>
            {
                color
            }
            Some(_) => egui::Color32::TRANSPARENT,
            None => color,
        };
        let mut format = egui::TextFormat::simple(
            font_id_for_weight(
                span.style.font_family,
                span.style.font_weight,
                px_size,
                real_bold,
            ),
            span_color,
        );
        if span.style.font_weight == FontWeight::Bold && !real_bold {
            format.extra_letter_spacing = fake_bold_tracking(px_size);
        }
        job.append(&piece, 0.0, format);
    }
    job.halign = match style.text_align {
        lineto_doc::TextAlign::Left => egui::Align::LEFT,
        lineto_doc::TextAlign::Center => egui::Align::Center,
        lineto_doc::TextAlign::Right => egui::Align::RIGHT,
    };
    painter.layout_job(job)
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

/// 带独立粗体字库的字族：系统里有对应的粗体文件时按需加载真实粗体面。
fn bold_font_file(family: FontFamily) -> Option<(&'static str, u32)> {
    match family {
        FontFamily::Sans => Some(("msyhbd.ttc", 0)),
        FontFamily::DengXian => Some(("Dengb.ttf", 0)),
        _ => None,
    }
}

/// 粗体面在 egui 字体表里独立登记的 family 名，避免与常规字面互相覆盖。
fn bold_family_key(family: FontFamily) -> String {
    format!("{}_bold", family_key(family))
}

/// 该字族的真实粗体字库是否已经加载完成；未加载或没有粗体文件时走降级叠画。
fn real_bold_ready(painter: &egui::Painter, family: FontFamily) -> bool {
    if bold_font_file(family).is_none() {
        return false;
    }
    let key = bold_family_key(family);
    painter
        .ctx()
        .fonts(|fonts| fonts.definitions().font_data.contains_key(&key))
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

fn family_egui(family: FontFamily) -> egui::FontFamily {
    match family {
        FontFamily::Sans => egui::FontFamily::Proportional,
        other => egui::FontFamily::Name(family_key(other).into()),
    }
}

/// 文档用的 `FontId`。无衬线继续使用工作区默认中西文混排字体。
pub(crate) fn font_id(style: lineto_doc::Style, zoom: f32) -> egui::FontId {
    font_id_for(style.font_family, style.font_size * zoom)
}

fn font_id_for(family: FontFamily, px_size: f32) -> egui::FontId {
    egui::FontId::new(px_size, family_egui(family))
}

/// 按字重选择字体：真实粗体已就绪时切到粗体 family，否则保持常规字面。
fn font_id_for_weight(
    family: FontFamily,
    weight: FontWeight,
    px_size: f32,
    real_bold: bool,
) -> egui::FontId {
    let family = if weight == FontWeight::Bold && real_bold {
        egui::FontFamily::Name(bold_family_key(family).into())
    } else {
        family_egui(family)
    };
    egui::FontId::new(px_size, family)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LoadTask {
    family: FontFamily,
    /// `true` 表示读取该字族的真实粗体面，`false` 表示常规字面。
    bold: bool,
}

type FontReadResult = Result<(LoadTask, Vec<u8>, u32), String>;

/// 名称发现不读取字体内容；最多一个后台读取任务，已加载数据由 Arc 复用。
pub(crate) struct FontLoader {
    definitions: egui::FontDefinitions,
    /// 系统上实际存在的字体文件。序号用于 TTC 内选取具体字面。
    choices: Vec<(FontFamily, PathBuf, u32)>,
    /// 系统上实际存在的粗体字体文件，仅带独立粗体字库的字族才有。
    bold_choices: Vec<(FontFamily, PathBuf, u32)>,
    loaded: Vec<FontFamily>,
    loaded_bold: Vec<FontFamily>,
    /// 首屏已读入的基础字形所对应的字族；再次选择它无需重复读取。
    document_base: Option<FontFamily>,
    failed: Vec<FontFamily>,
    failed_bold: Vec<FontFamily>,
    receiver: Option<std::sync::mpsc::Receiver<FontReadResult>>,
    pending: Option<LoadTask>,
    /// 等待读取的字体；同一时刻只有一个后台任务，避免抢磁盘与内存峰值。
    wanted: VecDeque<LoadTask>,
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
        // 粗体字库只在确实用到粗体时按需读取，不进入首屏。
        let bold_choices: Vec<_> = FontFamily::ALL
            .iter()
            .filter_map(|family| {
                let (name, index) = bold_font_file(*family)?;
                let path = root.join(name);
                path.is_file().then_some((*family, path, index))
            })
            .collect();
        let mut this = Self {
            definitions: egui::FontDefinitions::default(),
            choices,
            bold_choices,
            loaded: Vec::new(),
            loaded_bold: Vec::new(),
            document_base: None,
            failed: Vec::new(),
            failed_bold: Vec::new(),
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
                if this.bold_choices.iter().any(|(f, _, _)| *f == family) {
                    this.definitions.families.insert(
                        egui::FontFamily::Name(bold_family_key(family).into()),
                        fallback.clone(),
                    );
                }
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
            if this.bold_choices.iter().any(|(f, _, _)| *f == family) {
                this.definitions.families.insert(
                    egui::FontFamily::Name(bold_family_key(family).into()),
                    defaults.clone(),
                );
            }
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

    pub fn is_bold_loaded(&self, family: FontFamily) -> bool {
        self.loaded_bold.contains(&family)
    }

    pub fn pending(&self) -> Option<FontFamily> {
        self.pending.map(|task| task.family)
    }

    /// 请求按需读取常规字面。后台已有任务时排队，同一字族只排一次。
    pub fn request(&mut self, family: FontFamily, ctx: &egui::Context) {
        let family = if family == FontFamily::Sans {
            match self.document_base {
                Some(base) => base,
                None => return,
            }
        } else {
            family
        };
        let task = LoadTask {
            family,
            bold: false,
        };
        if self.is_loaded(family) || self.failed.contains(&family) {
            return;
        }
        if self.pending == Some(task) || self.wanted.contains(&task) {
            return;
        }
        if !self.choices.iter().any(|(f, _, _)| *f == family) {
            return;
        }
        if self.receiver.is_some() {
            self.wanted.push_back(task);
            return;
        }
        self.start(task, ctx);
    }

    /// 请求按需读取真实粗体面；没有粗体文件、已加载或已失败时直接返回。
    pub fn request_bold(&mut self, family: FontFamily, ctx: &egui::Context) {
        let family = if family == FontFamily::Sans {
            match self.document_base {
                Some(base) => base,
                None => return,
            }
        } else {
            family
        };
        if self.loaded_bold.contains(&family) || self.failed_bold.contains(&family) {
            return;
        }
        let task = LoadTask { family, bold: true };
        if self.pending == Some(task) || self.wanted.contains(&task) {
            return;
        }
        if !self.bold_choices.iter().any(|(f, _, _)| *f == family) {
            return;
        }
        if self.receiver.is_some() {
            self.wanted.push_back(task);
            return;
        }
        self.start(task, ctx);
    }

    fn start(&mut self, task: LoadTask, ctx: &egui::Context) {
        let found = {
            let table = if task.bold {
                &self.bold_choices
            } else {
                &self.choices
            };
            table
                .iter()
                .find(|(f, _, _)| *f == task.family)
                .map(|(_, path, index)| (path.clone(), *index))
        };
        let Some((path, index)) = found else {
            return;
        };
        let (sender, receiver) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        self.receiver = Some(receiver);
        self.pending = Some(task);
        std::thread::spawn(move || {
            let result = std::fs::read(&path)
                .map(|bytes| (task, bytes, index))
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
            let done = if next.bold {
                self.loaded_bold.contains(&next.family) || self.failed_bold.contains(&next.family)
            } else {
                self.is_loaded(next.family) || self.failed.contains(&next.family)
            };
            if done {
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
                    Ok((task, bytes, index)) => {
                        self.loaded_bytes += bytes.len();
                        let key = if task.bold {
                            bold_family_key(task.family)
                        } else {
                            family_key(task.family).to_owned()
                        };
                        let data = egui::FontData {
                            index,
                            ..egui::FontData::from_owned(bytes)
                        };
                        self.definitions
                            .font_data
                            .insert(key.clone(), Arc::new(data));
                        let mut fallbacks = vec![key.clone()];
                        fallbacks.extend(
                            self.definitions.families[&egui::FontFamily::Proportional].clone(),
                        );
                        self.definitions
                            .families
                            .insert(egui::FontFamily::Name(key.into()), fallbacks);
                        if task.bold {
                            self.loaded_bold.push(task.family);
                        } else {
                            self.loaded.push(task.family);
                        }
                        self.warning = None;
                        ctx.set_fonts(self.definitions.clone());
                        ctx.request_repaint();
                    }
                    Err(error) => {
                        if let Some(task) = pending {
                            if task.bold {
                                self.failed_bold.push(task.family);
                            } else {
                                self.failed.push(task.family);
                            }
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
pub(crate) fn has_bold_file_for_test(family: FontFamily) -> bool {
    bold_font_file(family).is_some()
}

#[cfg(test)]
pub(crate) fn bold_strength_for_test(px_size: f32) -> f32 {
    bold_strength(px_size)
}

#[cfg(test)]
pub(crate) fn fake_bold_tracking_for_test(px_size: f32) -> f32 {
    fake_bold_tracking(px_size)
}

#[cfg(test)]
pub(crate) fn bold_offsets_for_test(px_size: f32) -> [egui::Vec2; 3] {
    bold_offsets(px_size)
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
        let bounds = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(200.0, 60.0));
        let mut regular = ctx.run_ui(egui::RawInput::default(), |ui| {
            let style = lineto_doc::Style::default();
            CanvasText::paint_runs(ui.painter(), bounds, "测试", &[], style, 1.0);
        });
        regular.textures_delta.clear();
        let mut bold = ctx.run_ui(egui::RawInput::default(), |ui| {
            let style = lineto_doc::Style {
                font_weight: FontWeight::Bold,
                ..Default::default()
            };
            CanvasText::paint_runs(ui.painter(), bounds, "测试", &[], style, 1.0);
        });
        bold.textures_delta.clear();
        let regular_count = regular.shapes.len();
        let bold_count = bold.shapes.len();
        regular.drop_without_applying_deltas();
        bold.drop_without_applying_deltas();
        assert_eq!(
            regular_count, 1,
            "常规文字只应绘制一次，实际 {regular_count}"
        );
        assert!(
            bold_count > regular_count,
            "粗体应有额外叠画，常规 {regular_count}，粗体 {bold_count}"
        );
    }
    #[test]
    fn mixed_text_runs_only_overlay_bold_spans() {
        let ctx = egui::Context::default();
        let bounds = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(200.0, 60.0));
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let style = lineto_doc::Style::default();
            let runs = [TextRun {
                start: 1,
                end: 2,
                style: lineto_doc::TextStyle {
                    font_weight: Some(FontWeight::Bold),
                    ..Default::default()
                },
            }];
            CanvasText::paint_runs(ui.painter(), bounds, "AB", &runs, style, 1.0);
        });
        out.textures_delta.clear();
        let count = out.shapes.len();
        out.drop_without_applying_deltas();
        assert_eq!(
            count, 4,
            "基础字形 1 次 + 粗体区间 3 个受控偏移，实际 {count}"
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
        assert!(fonts.wanted.contains(&LoadTask {
            family: FontFamily::YouYuan,
            bold: false,
        }));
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
    #[test]
    fn bold_face_loads_on_demand_and_skips_fake_overlay() {
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        assert!(
            !loader.is_bold_loaded(FontFamily::Sans),
            "首屏不应预加载粗体"
        );
        if !loader
            .bold_choices
            .iter()
            .any(|(f, _, _)| *f == FontFamily::Sans)
        {
            return;
        }
        loader.request_bold(FontFamily::Sans, &ctx);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !loader.is_bold_loaded(FontFamily::Sans) && std::time::Instant::now() < end {
            loader.poll(&ctx);
            std::thread::yield_now();
        }
        assert!(loader.is_bold_loaded(FontFamily::Sans));
        let bounds = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(240.0, 80.0));
        let style = lineto_doc::Style {
            font_weight: FontWeight::Bold,
            ..Default::default()
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            CanvasText::paint_runs(ui.painter(), bounds, "粗体测试", &[], style, 1.0);
        });
        out.textures_delta.clear();
        let count = out.shapes.len();
        out.drop_without_applying_deltas();
        assert_eq!(count, 1, "真实粗体就绪后不应再叠画偏移：{count}");
    }
    #[test]
    fn fake_bold_strength_scales_with_glyph_size() {
        assert!(super::bold_strength(14.0) <= 0.8);
        assert!(super::bold_strength(14.0 * 0.5) >= 0.4);
        assert!(super::bold_strength(96.0) <= 1.6);
        assert!(super::fake_bold_tracking(14.0) > 0.0);
    }
    #[test]
    fn fake_bold_never_expands_into_next_glyph_cell() {
        for px in [10.0, 14.0, 24.0, 36.0, 72.0, 144.0] {
            let strength = super::bold_strength(px);
            let tracking = super::fake_bold_tracking(px);
            assert!(
                tracking >= strength + 0.3,
                "px={px} 字距 {tracking} 必须不小于横向偏移 {strength}"
            );
            for offset in super::bold_offsets(px) {
                assert!(offset.x >= 0.0, "降级粗体不应向左扩张: {offset:?}");
                assert!(offset.x <= strength + 0.01);
                assert!(offset.y.abs() <= strength);
            }
        }
    }
    #[test]
    fn song_bold_glyphs_are_spaced_without_overlap() {
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        loader.request(FontFamily::Song, &ctx);
        assert!(super::wait_loaded(&mut loader, &ctx, FontFamily::Song));
        let style = lineto_doc::Style {
            font_family: FontFamily::Song,
            font_size: 36.0,
            font_weight: FontWeight::Bold,
            ..Default::default()
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = CanvasText::layout(ui.painter(), "我好大个好人", style, 1.0, 400.0);
            let row = &galley.rows[0];
            let xs: Vec<f32> = row.glyphs.iter().map(|g| g.pos.x).collect();
            for pair in xs.windows(2) {
                assert!(
                    pair[1] - pair[0] >= 36.0 + super::bold_strength(36.0) - 0.6,
                    "宋体 36 粗体相邻字符步进过小，可能叠字: {xs:?}"
                );
            }
        });
        out.textures_delta.clear();
        out.drop_without_applying_deltas();
    }
    #[test]
    fn overflowing_text_is_centered_and_not_clipped_to_shape() {
        let ctx = egui::Context::default();
        let bounds = egui::Rect::from_min_size(egui::pos2(40.0, 40.0), egui::vec2(200.0, 60.0));
        let content = bounds.shrink(8.0);
        let style = lineto_doc::Style {
            font_size: 36.0,
            ..Default::default()
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            CanvasText::paint_runs(ui.painter(), bounds, "第一行\n第二行", &[], style, 1.0);
        });
        out.textures_delta.clear();
        let mut checked = false;
        for clipped in &out.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                let galley = &text.galley;
                if galley.rows.len() == 2 {
                    let size = galley.size();
                    assert!(size.y > content.height(), "用例应高于形状内容区");
                    let top = text.pos.y;
                    let center = top + size.y / 2.0;
                    assert!(
                        (center - content.center().y).abs() <= 0.5,
                        "溢出文字应以形状中心对称显示: center={center:?} content={content:?}"
                    );
                    assert!(
                        clipped.clip_rect.height() >= size.y,
                        "文字不应再被裁到形状内容区: clip={:?} size={size:?}",
                        clipped.clip_rect
                    );
                    checked = true;
                }
            }
        }
        out.drop_without_applying_deltas();
        assert!(checked, "未找到两行溢出的文字绘制");
    }
}
