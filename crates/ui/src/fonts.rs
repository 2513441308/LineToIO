//! 合并随包与系统字体，旧文档字体标识仅在显示时映射。
mod catalog;
use lineto_doc::{FontFamily, FontWeight, Style, TextRun};
use lineto_render::resolve_text_spans;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

pub(crate) const WORKSPACE_FONT: &str = "workspace_ui";

/// 界面文字入口：字体候选名称、字重预览等界面内文字。
/// 只接收字族、字重、像素字号与颜色，不读取文档字号、画布缩放或对齐。
pub(crate) struct UiText;

impl UiText {
    pub(crate) fn layout(
        painter: &egui::Painter,
        text: &str,
        family: &FontFamily,
        weight: FontWeight,
        px_size: f32,
        color: egui::Color32,
        width: f32,
    ) -> Arc<egui::Galley> {
        let real_bold = weight == FontWeight::Bold && real_bold_ready(painter, family);
        let mut job = egui::text::LayoutJob::simple(
            text.to_owned(),
            font_id_for_weight(painter.ctx(), family, weight, px_size, real_bold),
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
        family: &FontFamily,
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

pub(crate) const TEXT_PADDING: f32 = 8.0;

impl CanvasText {
    pub(crate) fn layout(
        painter: &egui::Painter,
        text: &str,
        style: &Style,
        zoom: f32,
        width: f32,
    ) -> Arc<egui::Galley> {
        layout_canvas(painter, text, &[], style, zoom, width, None)
    }

    pub(crate) fn layout_runs(
        painter: &egui::Painter,
        text: &str,
        runs: &[TextRun],
        style: &Style,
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
        style: &Style,
        zoom: f32,
    ) {
        if text.is_empty() {
            return;
        }
        let rect = rect.shrink(TEXT_PADDING * zoom);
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
        let y = vertical_align(style)
            .align_size_within_range(galley.size().y, rect.y_range())
            .min;
        let pos = egui::pos2(x, y);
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
        style: &Style,
        zoom: f32,
        width: f32,
    ) {
        let spans = resolve_text_spans(text, runs, style);
        let mut keys = std::collections::BTreeSet::new();
        let mut all_fake_bold = true;
        for span in &spans {
            let fake_bold = span.font_weight == FontWeight::Bold
                && !real_bold_ready(painter, &span.font_family);
            if fake_bold {
                keys.insert(bold_key(span.font_size * zoom));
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

fn text_color(style: &Style) -> egui::Color32 {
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

/// `bold_mask` 为 `Some(key)` 时只把对应像素大小的粗体区间画成可见颜色，
/// 其余区间保持透明；用于在不重复绘制正常文字的前提下补画粗体。
pub(crate) fn vertical_align(style: &Style) -> egui::Align {
    match style.vertical_align {
        lineto_doc::VerticalAlign::Top => egui::Align::Min,
        lineto_doc::VerticalAlign::Center => egui::Align::Center,
        lineto_doc::VerticalAlign::Bottom => egui::Align::Max,
    }
}

fn layout_canvas(
    painter: &egui::Painter,
    text: &str,
    runs: &[TextRun],
    style: &Style,
    zoom: f32,
    width: f32,
    bold_mask: Option<u32>,
) -> Arc<egui::Galley> {
    let color = text_color(style);
    let spans = resolve_text_spans(text, runs, style);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    if text.is_empty() {
        // 空行也参与对齐，使用输入第一个字符时的字体行高。
        job.append(
            "",
            0.0,
            egui::TextFormat::simple(font_id(painter.ctx(), style, zoom), color),
        );
    }
    for span in &spans {
        let piece = &text[span.bytes.clone()];
        let px_size = span.font_size * zoom;
        let real_bold =
            span.font_weight == FontWeight::Bold && real_bold_ready(painter, &span.font_family);
        let span_color = match bold_mask {
            Some(key)
                if span.font_weight == FontWeight::Bold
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
                painter.ctx(),
                &span.font_family,
                span.font_weight,
                px_size,
                real_bold,
            ),
            span_color,
        );
        if span.font_weight == FontWeight::Bold && !real_bold {
            format.extra_letter_spacing = fake_bold_tracking(px_size);
        }
        job.append(piece, 0.0, format);
    }
    job.halign = match style.text_align {
        lineto_doc::TextAlign::Left => egui::Align::LEFT,
        lineto_doc::TextAlign::Center => egui::Align::Center,
        lineto_doc::TextAlign::Right => egui::Align::RIGHT,
    };
    painter.layout_job(job)
}

#[cfg(test)]
pub(crate) const CORE_BUNDLED: [FontFamily; 3] =
    [FontFamily::Sans, FontFamily::Song, FontFamily::Kai];
const BASE: &str = "Noto Sans SC";
const SERIF: &str = "Noto Serif SC";
const KAI: &str = "LXGW WenKai Lite";
const FANGSONG: &str = "Zhuque Fangsong (technical preview)";

fn fallback(family: &FontFamily) -> &str {
    match family {
        FontFamily::Installed(name) => name,
        FontFamily::Song | FontFamily::StSong => SERIF,
        FontFamily::Kai | FontFamily::StKaiti => KAI,
        FontFamily::FangSong => FANGSONG,
        _ => BASE,
    }
}

fn legacy_system_names(family: &FontFamily) -> &[&str] {
    match family {
        FontFamily::Hei => &["SimHei", "黑体"],
        FontFamily::Song => &["SimSun", "宋体"],
        FontFamily::Kai => &["KaiTi", "KaiTi_GB2312", "楷体"],
        FontFamily::FangSong => &["FangSong", "FangSong_GB2312", "仿宋"],
        FontFamily::LiShu => &["LiSu", "隶书"],
        FontFamily::YouYuan => &["YouYuan", "幼圆"],
        FontFamily::StKaiti => &["STKaiti", "华文楷体"],
        FontFamily::StSong => &["STZhongsong", "华文中宋"],
        FontFamily::StXihei => &["STXihei", "华文细黑"],
        FontFamily::DengXian => &["DengXian", "等线"],
        // `sans` is also the default for new objects. Keep its bundled appearance stable.
        FontFamily::Sans | FontFamily::Installed(_) => &[],
    }
}

// Only the picker is filtered. The full catalog also resolves fonts from existing documents.
const COMMON_SYSTEM_FAMILIES: [&[&str]; 5] = [
    &["Microsoft YaHei", "微软雅黑"],
    &["SimSun", "宋体"],
    &["SimHei", "黑体"],
    &["KaiTi", "KaiTi_GB2312", "楷体"],
    &["Arial"],
];

type Aliases = Arc<HashMap<FontFamily, String>>;
fn aliases_id() -> egui::Id {
    egui::Id::new("lineto-font-aliases")
}

fn resolved_name<'a>(aliases: &'a HashMap<FontFamily, String>, family: &'a FontFamily) -> &'a str {
    aliases
        .get(family)
        .map_or_else(|| fallback(family), String::as_str)
}

pub(crate) fn label(family: &FontFamily) -> &str {
    match fallback(family) {
        KAI => "霞鹜文楷 轻便版",
        FANGSONG => "朱雀仿宋（预览版）",
        "LXGW ZhenKai Slab GB" => "霞鹜臻楷 Slab GB",
        name => name,
    }
}

pub(crate) fn current_label(ctx: &egui::Context, family: &FontFamily) -> String {
    if let Some(name) = ctx.data(|d| {
        d.get_temp::<Aliases>(aliases_id())
            .and_then(|a| a.get(family).cloned())
    }) {
        name
    } else {
        label(family).into()
    }
}

pub(crate) fn is_current(ctx: &egui::Context, current: &FontFamily, choice: &FontFamily) -> bool {
    let name = ctx.data(|d| d.get_temp::<Aliases>(aliases_id()));
    let current = name
        .as_ref()
        .map_or_else(|| fallback(current), |a| resolved_name(a, current));
    catalog::normalized(current) == catalog::normalized(fallback(choice))
}

fn face_key(name: &str, bold: bool) -> String {
    let face = if bold { "bold" } else { "regular" };
    format!("lineto:{face}:{}", catalog::normalized(name))
}

#[cfg(test)]
fn family_key(family: &FontFamily) -> String {
    face_key(fallback(family), false)
}
#[cfg(test)]
fn bold_family_key(family: &FontFamily) -> String {
    face_key(fallback(family), true)
}

fn resolved_face(ctx: &egui::Context, family: &FontFamily, bold: bool) -> Option<egui::FontFamily> {
    let aliases = ctx.data(|d| d.get_temp::<Aliases>(aliases_id()));
    let name = aliases
        .as_ref()
        .map_or_else(|| fallback(family), |a| resolved_name(a, family));
    // When a legacy system face is absent or failed, use the same bundled face as the loader.
    ctx.fonts(|fonts| {
        let definitions = fonts.definitions();
        let key = face_key(name, bold);
        if definitions.font_data.contains_key(&key) {
            return Some(egui::FontFamily::Name(key.into()));
        }
        // Do not mix the bundled bold with the installed regular once it is active.
        if bold
            && name != fallback(family)
            && definitions.font_data.contains_key(&face_key(name, false))
        {
            return None;
        }
        let key = face_key(fallback(family), bold);
        if definitions.font_data.contains_key(&key) {
            Some(egui::FontFamily::Name(key.into()))
        } else if family == &FontFamily::FangSong {
            let key = face_key(SERIF, bold);
            definitions
                .font_data
                .contains_key(&key)
                .then(|| egui::FontFamily::Name(key.into()))
        } else {
            None
        }
    })
}

/// 符号字体会把名称里的字母也映射成图案。候选与当前值共用此规则，
/// 只替换界面名称的字形，不改变文档或实际编辑字体。
pub(crate) fn name_preview<'a>(
    ctx: &egui::Context,
    family: &'a FontFamily,
    weight: FontWeight,
) -> (&'a FontFamily, FontWeight) {
    let id = font_id_for_weight(ctx, family, weight, 1.0, true);
    if ctx.data(|d| d.get_temp::<bool>(symbol_face_id(&id.family))) == Some(true) {
        (&FontFamily::Sans, FontWeight::Normal)
    } else {
        (family, weight)
    }
}

fn symbol_face_id(family: &egui::FontFamily) -> egui::Id {
    egui::Id::new("lineto-symbol-font").with(family)
}

fn real_bold_ready(painter: &egui::Painter, family: &FontFamily) -> bool {
    resolved_face(painter.ctx(), family, true).is_some()
}

pub(crate) fn font_id(ctx: &egui::Context, style: &Style, zoom: f32) -> egui::FontId {
    font_id_for_weight(
        ctx,
        &style.font_family,
        style.font_weight,
        style.font_size * zoom,
        style.font_weight == FontWeight::Bold,
    )
}

fn font_id_for_weight(
    ctx: &egui::Context,
    family: &FontFamily,
    weight: FontWeight,
    px_size: f32,
    real_bold: bool,
) -> egui::FontId {
    let family = (weight == FontWeight::Bold && real_bold)
        .then(|| resolved_face(ctx, family, true))
        .flatten()
        .or_else(|| resolved_face(ctx, family, false))
        .unwrap_or(egui::FontFamily::Proportional);
    egui::FontId::new(px_size, family)
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct LoadTask {
    family: FontFamily,
    bold: bool,
    /// 真正入队时分配的任务号，随队列、工作线程和回执传递；重复请求与缓存命中不分配。
    task_id: u64,
}

type Receiver<T> = std::sync::mpsc::Receiver<T>;
type FontRead = Result<(egui::FontData, bool), String>;

pub(crate) struct FontChoices {
    pub bundled: Vec<FontFamily>,
    pub system: Vec<FontFamily>,
}

pub(crate) struct FontLoader {
    definitions: egui::FontDefinitions,
    entries: Vec<catalog::Entry>,
    bundled_count: usize,
    index: HashMap<String, usize>,
    aliases: Aliases,
    discovery: Option<(u64, Receiver<Vec<catalog::Entry>>, std::time::Instant)>,
    failed: HashSet<LoadTask>,
    reading: Option<(LoadTask, Receiver<FontRead>, std::time::Instant)>,
    wanted: VecDeque<LoadTask>,
    missing_assets: Option<String>,
    pub warning: Option<String>,
    pub loaded_bytes: usize,
}

const FONT_DIRECTORY: &str = include_str!("../../../assets/font-directory.txt");

impl FontLoader {
    pub fn install(ctx: &egui::Context) -> Self {
        #[cfg(test)]
        let root = Some(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets")
                .join(FONT_DIRECTORY.trim()),
        );
        #[cfg(not(test))]
        let root = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|p| p.join(FONT_DIRECTORY.trim())));
        let mut loader = Self::install_from(ctx, root.as_deref());
        if !cfg!(test) {
            loader.start_discovery(ctx, catalog::system_dirs());
        }
        loader
    }

    fn install_from(ctx: &egui::Context, root: Option<&Path>) -> Self {
        let defaults = egui::FontDefinitions::default();
        let mut loader = Self {
            definitions: defaults,
            entries: Vec::new(),
            bundled_count: 0,
            index: HashMap::new(),
            aliases: Arc::default(),
            discovery: None,
            failed: HashSet::new(),
            reading: None,
            wanted: VecDeque::new(),
            missing_assets: None,
            warning: None,
            loaded_bytes: 0,
        };
        let bundle = catalog::bundled(root);
        if bundle.len() != catalog::BUNDLE.len()
            || bundle.iter().zip(catalog::BUNDLE).any(|(e, spec)| {
                fallback(&e.family) != spec.0 || (spec.2.is_some() && e.bold.is_none())
            })
        {
            loader.missing_assets = Some("应用的 fonts 目录不完整，请恢复随包字体文件。".into());
        }
        for entry in bundle {
            loader.add_entry(entry);
        }
        loader.bundled_count = loader.entries.len();
        if let Some(face) = loader.entry(BASE).map(|entry| entry.regular.clone()) {
            match face.load() {
                Ok((data, _)) => {
                    let key = face_key(BASE, false);
                    if let Some(default) = loader
                        .definitions
                        .families
                        .get_mut(&egui::FontFamily::Proportional)
                    {
                        default.insert(0, key.clone());
                    }
                    loader.register(key, data);
                }
                Err(error) => {
                    loader.missing_assets = Some(format!("无法加载随包基础字体：{error}"));
                    loader.failed.insert(LoadTask {
                        family: FontFamily::Installed(BASE.into()),
                        bold: false,
                        task_id: 0,
                    });
                }
            }
        }
        loader.definitions.families.insert(
            egui::FontFamily::Name(WORKSPACE_FONT.into()),
            loader.definitions.families[&egui::FontFamily::Proportional].clone(),
        );
        loader.warning.clone_from(&loader.missing_assets);
        ctx.data_mut(|d| d.insert_temp(aliases_id(), loader.aliases.clone()));
        ctx.set_fonts(loader.definitions.clone());
        loader
    }

    fn start_discovery(&mut self, ctx: &egui::Context, dirs: Vec<PathBuf>) {
        if dirs.is_empty() {
            return;
        }
        let task_id = lineto_log::next_task();
        let (sender, receiver) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        let started = std::time::Instant::now();
        tracing::event!(
            target: "ui",
            tracing::Level::DEBUG,
            event = "font.discovery.begin",
            task = task_id,
            source = "system_dirs"
        );
        let worker = std::thread::Builder::new()
            .name("font-catalog".into())
            .spawn(move || {
                let entries = catalog::discover(&dirs);
                if sender.send(entries).is_ok() {
                    ctx.request_repaint();
                }
            });
        match worker {
            Ok(_) => self.discovery = Some((task_id, receiver, started)),
            Err(_) => {
                tracing::event!(
                    target: "ui",
                    tracing::Level::WARN,
                    event = "font.discovery.finished",
                    task = task_id,
                    result = "failed",
                    reason = "spawn_failed"
                );
            }
        }
    }

    fn add_entry(&mut self, entry: catalog::Entry) {
        let key = catalog::normalized(fallback(&entry.family));
        // A bundled face wins an exact name collision: one row, portable rendering.
        if let std::collections::hash_map::Entry::Vacant(slot) = self.index.entry(key) {
            slot.insert(self.entries.len());
            self.entries.push(entry);
        }
    }

    fn entry(&self, name: &str) -> Option<&catalog::Entry> {
        self.index
            .get(&catalog::normalized(name))
            .and_then(|&i| self.entries.get(i))
    }

    fn merge(&mut self, entries: Vec<catalog::Entry>, ctx: &egui::Context) {
        for entry in entries {
            self.add_entry(entry);
        }
        let aliases = FontFamily::ALL
            .into_iter()
            .filter_map(|family| {
                let entry = legacy_system_names(&family)
                    .iter()
                    .find_map(|name| self.entry(name))?;
                Some((family, fallback(&entry.family).to_owned()))
            })
            .collect();
        self.aliases = Arc::new(aliases);
        ctx.data_mut(|d| d.insert_temp(aliases_id(), self.aliases.clone()));
    }

    pub fn picker_choices(&self, preferred: Option<&[String]>) -> FontChoices {
        let system_family = |name: &str| {
            let &index = self.index.get(&catalog::normalized(name))?;
            (index >= self.bundled_count).then(|| self.entries[index].family.clone())
        };
        let mut system = Vec::new();
        let matches: Vec<_> = match preferred {
            Some(names) => names
                .iter()
                .filter_map(|name| system_family(name))
                .collect(),
            None => COMMON_SYSTEM_FAMILIES
                .iter()
                .filter_map(|aliases| aliases.iter().find_map(|name| system_family(name)))
                .collect(),
        };
        for family in matches {
            if !system.contains(&family) {
                system.push(family);
            }
        }
        FontChoices {
            bundled: self.entries[..self.bundled_count]
                .iter()
                .map(|entry| entry.family.clone())
                .collect(),
            system,
        }
    }

    #[cfg(test)]
    pub fn choices(&self) -> Vec<FontFamily> {
        self.entries
            .iter()
            .map(|entry| entry.family.clone())
            .collect()
    }

    #[cfg(test)]
    pub fn is_loaded(&self, family: &FontFamily) -> bool {
        self.definitions.font_data.contains_key(&family_key(family))
    }

    #[cfg(test)]
    pub fn is_bold_loaded(&self, family: &FontFamily) -> bool {
        self.definitions
            .font_data
            .contains_key(&bold_family_key(family))
    }

    pub fn status(&self, family: &FontFamily) -> Option<&'static str> {
        let name = resolved_name(&self.aliases, family);
        let matches = |task: &LoadTask| fallback(&task.family) == name;
        if self.failed.iter().any(matches) {
            Some("加载失败")
        } else if self
            .pending()
            .is_some_and(|current| fallback(current) == name)
            || self.wanted.iter().any(matches)
        {
            Some("加载中")
        } else {
            None
        }
    }

    pub fn pending(&self) -> Option<&FontFamily> {
        self.reading.as_ref().map(|(task, _, _)| &task.family)
    }

    pub fn discovering(&self) -> bool {
        self.discovery.is_some()
    }

    pub fn request(&mut self, family: &FontFamily, ctx: &egui::Context) {
        self.request_face(family, false, ctx);
    }

    pub fn request_bold(&mut self, family: &FontFamily, ctx: &egui::Context) {
        self.request_face(family, true, ctx);
    }

    fn request_face(&mut self, family: &FontFamily, bold: bool, ctx: &egui::Context) {
        let preferred = resolved_name(&self.aliases, family);
        let entry = self
            .entry(preferred)
            .filter(|entry| {
                !self.failed.contains(&LoadTask {
                    family: entry.family.clone(),
                    bold: false,
                    task_id: 0,
                })
            })
            .or_else(|| self.entry(fallback(family)))
            .or_else(|| {
                (family == &FontFamily::FangSong)
                    .then(|| self.entry(SERIF))
                    .flatten()
            });
        let Some(entry) = entry else {
            return;
        };
        if bold && entry.bold.is_none() {
            return;
        }
        let probe = LoadTask {
            family: entry.family.clone(),
            bold,
            task_id: 0,
        };
        // 缓存命中、已失败或已在队列/读取中的同一字面不重复入队，也不分配任务号。
        if self.done(&probe)
            || self.reading.as_ref().is_some_and(|(current, _, _)| {
                current.family == probe.family && current.bold == probe.bold
            })
            || self
                .wanted
                .iter()
                .any(|queued| queued.family == probe.family && queued.bold == probe.bold)
        {
            return;
        }
        let task = LoadTask {
            task_id: lineto_log::next_task(),
            ..probe
        };
        let source = if self.wanted.is_empty() && self.reading.is_none() {
            "immediate"
        } else {
            "queued"
        };
        tracing::event!(
            target: "ui",
            tracing::Level::DEBUG,
            event = "font.task.enqueued",
            task = task.task_id,
            source = source,
            bold = bold
        );
        self.wanted.push_back(task);
        self.pump(ctx);
    }

    fn done(&self, task: &LoadTask) -> bool {
        self.failed
            .iter()
            .any(|failed| failed.family == task.family && failed.bold == task.bold)
            || self
                .definitions
                .font_data
                .contains_key(&face_key(fallback(&task.family), task.bold))
    }

    fn register(&mut self, key: String, data: egui::FontData) {
        self.loaded_bytes += data.font.len();
        self.definitions
            .font_data
            .insert(key.clone(), Arc::new(data));
        let mut chain = self.definitions.families[&egui::FontFamily::Proportional].clone();
        if !chain.contains(&key) {
            chain.insert(0, key.clone());
        }
        // For Latin bold faces, use the bundled bold for any missing CJK glyphs once ready.
        let cjk_bold = face_key(BASE, true);
        if key.starts_with("lineto:bold:")
            && key != cjk_bold
            && self.definitions.font_data.contains_key(&cjk_bold)
        {
            chain.insert(1, cjk_bold.clone());
        }
        if key == cjk_bold {
            for (family, chain) in &mut self.definitions.families {
                if matches!(family, egui::FontFamily::Name(name) if name.starts_with("lineto:bold:"))
                {
                    chain.insert(1, key.clone());
                }
            }
        }
        self.definitions
            .families
            .insert(egui::FontFamily::Name(key.into()), chain);
    }

    fn pump(&mut self, ctx: &egui::Context) {
        if self.reading.is_some() {
            return;
        }
        while let Some(task) = self.wanted.pop_front() {
            if self.done(&task) {
                continue;
            }
            let Some(entry) = self.entry(fallback(&task.family)) else {
                continue;
            };
            let face = if task.bold {
                entry.bold.as_ref()
            } else {
                Some(&entry.regular)
            };
            let Some(face) = face.cloned() else {
                continue;
            };
            let (sender, receiver) = std::sync::mpsc::channel();
            let next_frame = ctx.clone();
            let task_id = task.task_id;
            let started = std::time::Instant::now();
            match std::thread::Builder::new()
                .name("font-face".into())
                .spawn(move || {
                    let result = face.load().map_err(|e| {
                        // 原始错误可能带字体路径，不进入日志；界面提示仍保留原消息。
                        format!("字体读取失败：{}：{e}", face.path.display())
                    });
                    if sender.send(result).is_ok() {
                        next_frame.request_repaint();
                    }
                }) {
                Ok(_) => {
                    let _ = task_id;
                    self.reading = Some((task, receiver, started));
                    break;
                }
                Err(_) => {
                    tracing::event!(
                        target: "ui",
                        tracing::Level::WARN,
                        event = "font.task.finished",
                        task = task.task_id,
                        result = "failed",
                        reason = "spawn_failed"
                    );
                    self.failed.insert(task);
                    self.warning = Some("无法启动字体加载：线程创建失败".to_owned());
                }
            }
        }
    }

    /// Returns true only when the list has changed.
    pub fn poll(&mut self, ctx: &egui::Context) -> bool {
        use std::sync::mpsc::TryRecvError;
        let mut changed = false;
        if let Some((task_id, receiver, started)) = &self.discovery {
            let task_id = *task_id;
            let started = *started;
            let finished = match receiver.try_recv() {
                Ok(entries) => {
                    self.discovery = None;
                    let before = self.entries.len();
                    self.merge(entries, ctx);
                    changed = before != self.entries.len();
                    Some(("ok", None, self.entries.len() as u64))
                }
                Err(TryRecvError::Disconnected) => {
                    self.discovery = None;
                    Some(("failed", Some("channel_disconnected"), 0))
                }
                Err(TryRecvError::Empty) => None,
            };
            if let Some((result, reason, count)) = finished {
                let duration_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
                tracing::event!(
                    target: "ui",
                    tracing::Level::DEBUG,
                    event = "font.discovery.finished",
                    task = task_id,
                    result = result,
                    reason = reason,
                    count = count,
                    duration_us = duration_us
                );
            }
        }
        if let Some((task, receiver, started)) = &self.reading {
            let started = *started;
            let (result, disconnected) = match receiver.try_recv() {
                Ok(result) => (Some(result), false),
                Err(TryRecvError::Disconnected) => {
                    (Some(Err("字体加载任务未返回数据".into())), true)
                }
                Err(TryRecvError::Empty) => (None, false),
            };
            if let Some(result) = result {
                let task = task.clone();
                self.reading = None;
                // 回执在界面线程记录：成功 DEBUG、失败 WARN，沿用入队时的任务号。
                let duration_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
                match &result {
                    Ok(_) => tracing::event!(
                        target: "ui",
                        tracing::Level::DEBUG,
                        event = "font.task.finished",
                        task = task.task_id,
                        result = "ok",
                        duration_us = duration_us
                    ),
                    Err(_) => tracing::event!(
                        target: "ui",
                        tracing::Level::WARN,
                        event = "font.task.finished",
                        task = task.task_id,
                        result = "failed",
                        reason = if disconnected { "channel_disconnected" } else { "read_failed" },
                        duration_us = duration_us
                    ),
                }
                match result {
                    Ok((data, symbol)) => {
                        use skrifa::MetadataProvider as _;
                        let name = fallback(&task.family);
                        let needs_cjk_bold = task.bold
                            && name != BASE
                            && skrifa::FontRef::from_index(&data.font, data.index)
                                .is_ok_and(|font| font.charmap().map('中').is_none());
                        let key = face_key(name, task.bold);
                        if symbol {
                            let family = egui::FontFamily::Name(key.as_str().into());
                            ctx.data_mut(|d| d.insert_temp(symbol_face_id(&family), true));
                        }
                        self.register(key, data);
                        if needs_cjk_bold {
                            self.request_bold(&FontFamily::Sans, ctx);
                        }
                        self.warning.clone_from(&self.missing_assets);
                        ctx.set_fonts(self.definitions.clone());
                        ctx.request_repaint();
                    }
                    Err(message) => {
                        self.failed.insert(task);
                        self.warning = Some(message);
                    }
                }
            }
        }
        self.pump(ctx);
        changed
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
pub(crate) fn has_bold_file_for_test(family: &FontFamily) -> bool {
    catalog::BUNDLE
        .iter()
        .any(|spec| spec.0 == fallback(family) && spec.2.is_some())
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
    family: &FontFamily,
) -> bool {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while loader.pending().is_some() && std::time::Instant::now() < end {
        loader.poll(ctx);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    loader.is_loaded(family)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_folder_keeps_egui_fallback() {
        let ctx = egui::Context::default();
        let loader = FontLoader::install_from(&ctx, None);
        assert!(loader.warning.is_some());
        assert!(loader.choices().is_empty());
        assert_eq!(loader.loaded_bytes, 0);
        ctx.run_ui(egui::RawInput::default(), |_| {
            assert_eq!(resolved_face(&ctx, &FontFamily::YouYuan, false), None);
        })
        .drop_without_applying_deltas();
    }

    #[test]
    fn bundled_candidates_have_intended_coverage_and_cjk_fallback()
    -> Result<(), Box<dyn std::error::Error>> {
        use skrifa::MetadataProvider;
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        assert_eq!(loader.warning, None);
        let choices = loader.choices();
        assert_eq!(choices.len(), 9);
        for (i, family) in choices.iter().enumerate() {
            loader.request(family, &ctx);
            assert!(wait_loaded(&mut loader, &ctx, family), "{family:?}");
            let key = family_key(family);
            let data = loader
                .definitions
                .font_data
                .get(&key)
                .ok_or("missing face")?;
            let font = skrifa::FontRef::from_index(&data.font, data.index)?;
            let map = font.charmap();
            assert!(map.map('A').is_some(), "{family:?}");
            for glyph in "中文图形文字流程审批测试，。".chars() {
                assert_eq!(map.map(glyph).is_some(), i < 5, "{family:?}: {glyph}");
            }
            let chain = &loader.definitions.families[&egui::FontFamily::Name(key.clone().into())];
            assert_eq!(chain.first(), Some(&key));
            assert!(chain.contains(&face_key(BASE, false)));
        }
        Ok(())
    }

    #[test]
    fn discovered_families_are_deduplicated_and_legacy_names_use_the_installed_face()
    -> Result<(), Box<dyn std::error::Error>> {
        let ctx = egui::Context::default();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
        let mut loader = FontLoader::install(&ctx);
        // A portable library also makes a deterministic discovery fixture: two weights per family.
        let mut scanned = catalog::discover(&[root]);
        let inter = scanned
            .iter()
            .find(|e| fallback(&e.family) == "Inter")
            .ok_or("Inter missing")?;
        assert!(inter.regular.path.ends_with("Inter-Regular.ttf"));
        assert!(
            inter
                .bold
                .as_ref()
                .is_some_and(|b| b.path.ends_with("Inter-Bold.ttf"))
        );
        scanned.push(catalog::Entry {
            family: FontFamily::Installed("SimHei".into()),
            regular: inter.regular.clone(),
            bold: None,
        });
        loader.merge(scanned, &ctx);
        let choices = loader.choices();
        assert_eq!(choices.len(), 10);
        assert_eq!(choices.iter().filter(|f| fallback(f) == "Inter").count(), 1);
        assert_eq!(current_label(&ctx, &FontFamily::Hei), "SimHei");
        assert_eq!(loader.loaded_bytes, 8_331_336);
        loader.request(&FontFamily::Hei, &ctx);
        let simhei = FontFamily::Installed("SimHei".into());
        assert!(wait_loaded(&mut loader, &ctx, &simhei));
        ctx.run_ui(egui::RawInput::default(), |_| {
            assert_eq!(
                resolved_face(&ctx, &FontFamily::Hei, false),
                resolved_face(&ctx, &simhei, false)
            );
            assert_ne!(
                resolved_face(&ctx, &FontFamily::Hei, false),
                resolved_face(&ctx, &FontFamily::Sans, false)
            );
        })
        .drop_without_applying_deltas();
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    fn windows_catalog_finds_arial_and_loads_only_on_request()
    -> Result<(), Box<dyn std::error::Error>> {
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        loader.start_discovery(&ctx, catalog::system_dirs());
        let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while loader.discovering() && std::time::Instant::now() < until {
            loader.poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(!loader.discovering(), "系统字体目录发现超时");
        if !catalog::system_dirs()
            .iter()
            .any(|dir| dir.join("arial.ttf").is_file())
        {
            // Windows images with optional fonts removed still use the complete bundle.
            assert_eq!(loader.loaded_bytes, 8_331_336);
            assert!(loader.choices().len() >= catalog::BUNDLE.len());
            return Ok(());
        }
        let arial = FontFamily::Installed("Arial".into());
        assert!(loader.choices().contains(&arial));
        assert_eq!(loader.loaded_bytes, 8_331_336);
        assert!(!loader.is_loaded(&arial));
        loader.request(&arial, &ctx);
        assert!(wait_loaded(&mut loader, &ctx, &arial));
        let data = loader
            .definitions
            .font_data
            .get(&family_key(&arial))
            .ok_or("missing Arial")?;
        let font = skrifa::FontRef::from_index(&data.font, data.index)?;
        use skrifa::MetadataProvider;
        assert!(font.charmap().map('A').is_some());
        let grouped = loader.picker_choices(None);
        assert_eq!(grouped.bundled.len(), 9);
        assert!(grouped.system.contains(&arial));
        assert!(grouped.system.len() <= 5);
        let custom = loader.picker_choices(Some(&[
            "arial".into(),
            "Arial".into(),
            "LineToIO Missing Font".into(),
        ]));
        assert_eq!(custom.bundled, grouped.bundled);
        assert_eq!(custom.system, std::slice::from_ref(&arial));
        let mut symbols = Vec::new();
        for (name, file) in [
            ("Symbol", "symbol.ttf"),
            ("Wingdings", "wingding.ttf"),
            ("Webdings", "webdings.ttf"),
        ] {
            if catalog::system_dirs()
                .iter()
                .any(|dir| dir.join(file).is_file())
            {
                let family = FontFamily::Installed(name.into());
                assert!(!grouped.system.contains(&family));
                assert!(loader.choices().contains(&family), "missing {name}");
                assert!(!loader.is_loaded(&family), "discovery must not load {name}");
                loader.request(&family, &ctx);
                assert!(wait_loaded(&mut loader, &ctx, &family));
                symbols.push(family);
            }
        }
        ctx.run_ui(egui::RawInput::default(), |_| {
            assert_eq!(
                name_preview(&ctx, &arial, FontWeight::Normal),
                (&arial, FontWeight::Normal)
            );
            for family in &symbols {
                for weight in [FontWeight::Normal, FontWeight::Bold] {
                    let style = Style {
                        font_family: family.clone(),
                        font_weight: weight,
                        ..Style::default()
                    };
                    // Name fallback must not change the actual canvas face or the stored label.
                    assert_eq!(
                        name_preview(&ctx, family, weight),
                        (&FontFamily::Sans, FontWeight::Normal)
                    );
                    assert_eq!(
                        font_id(&ctx, &style, 1.0).family,
                        egui::FontFamily::Name(family_key(family).into())
                    );
                    assert_eq!(current_label(&ctx, family), label(family));
                }
            }
        })
        .drop_without_applying_deltas();
        println!("Windows symbol names verified: {symbols:?}");
        assert!(loader.choices().len() > catalog::BUNDLE.len());
        println!(
            "Windows + bundled font families: {}",
            loader.choices().len()
        );
        Ok(())
    }

    #[test]
    fn legacy_font_ids_share_the_same_resource_without_reserializing() {
        use lineto_doc::{Style, TextRun, TextStyle};
        use lineto_engine::{Command, Session};
        let aliases = [
            FontFamily::Sans,
            FontFamily::Sans,
            FontFamily::Song,
            FontFamily::Kai,
            FontFamily::FangSong,
            FontFamily::Sans,
            FontFamily::Sans,
            FontFamily::Kai,
            FontFamily::Song,
            FontFamily::Sans,
            FontFamily::Sans,
        ];
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        let mut session = Session::new();
        for (family, display) in FontFamily::ALL.into_iter().zip(aliases) {
            assert_eq!(family_key(&family), family_key(&display));
            assert_eq!(bold_family_key(&family), bold_family_key(&display));
            loader.request(&family, &ctx);
            assert!(wait_loaded(&mut loader, &ctx, &family));
            let runs = vec![TextRun {
                start: 0,
                end: 2,
                style: TextStyle {
                    font_family: Some(family.clone()),
                    ..TextStyle::default()
                },
            }];
            session.execute(Command::AddText {
                bounds: lineto_geom::Rect::new(0.0, 0.0, 120.0, 60.0),
                text: "旧图".into(),
                text_runs: runs,
                style: Style {
                    font_family: family,
                    ..Style::default()
                },
            });
        }
        assert_eq!(
            loader
                .definitions
                .font_data
                .keys()
                .filter(|key| key.starts_with("lineto:regular:"))
                .count(),
            4
        );
        let saved = lineto_io::json::to_string(session.doc());
        assert!(saved.is_ok());
        let saved = saved.unwrap_or_default();
        let result = lineto_io::json::from_str(&saved);
        assert!(result.is_ok());
        if let Ok(reopened) = result {
            assert_eq!(
                reopened.elements().iter().collect::<Vec<_>>(),
                session.doc().elements().iter().collect::<Vec<_>>()
            );
        }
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
        assert!(choices.contains(&FontFamily::Installed(BASE.into())));
        println!("FONT_READY {}", start.elapsed().as_micros());
        if std::env::var_os("LINETO_FONT_PROBE").is_some() {
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    }
    #[test]
    fn workspace_font_is_separate_from_deferred_document_fallback() {
        let ctx = egui::Context::default();
        let mut fonts = FontLoader::install(&ctx);
        let ui = egui::FontFamily::Name(WORKSPACE_FONT.into());
        let defaults = fonts.definitions.families[&ui].clone();
        assert_eq!(
            defaults.first().map(String::as_str),
            Some(family_key(&FontFamily::Sans).as_str())
        );
        let initial = fonts.loaded_bytes;
        assert_eq!(initial, 8_331_336);
        assert!(fonts.is_loaded(&FontFamily::Sans));
        ctx.run_ui(egui::RawInput::default(), |_| {
            assert!(ctx.fonts_mut(|f| f.has_glyphs(
                &egui::FontId::new(16.0, ui.clone()),
                "命令查找 视图 操作说明"
            )));
        })
        .drop_without_applying_deltas();
        // 读取另一种字族只替换它自己的命名 family，工作区和默认混排字体不受影响。
        let proportional = fonts.definitions.families[&egui::FontFamily::Proportional].clone();
        fonts.request(&FontFamily::Kai, &ctx);
        assert!(
            super::wait_loaded(&mut fonts, &ctx, &FontFamily::Kai),
            "楷体应完成加载"
        );
        assert!(fonts.loaded_bytes > initial);
        assert_eq!(fonts.definitions.families[&ui], defaults);
        assert_eq!(
            fonts.definitions.families[&egui::FontFamily::Proportional],
            proportional
        );
        let kai = egui::FontFamily::Name(family_key(&FontFamily::Kai).into());
        assert_eq!(
            fonts.definitions.families[&kai].first().map(String::as_str),
            Some(family_key(&FontFamily::Kai).as_str())
        );
        assert_eq!(lineto_doc::Style::default().font_size, 14.0);
    }
    #[test]
    fn bold_and_regular_produce_different_glyph_paint_counts() {
        let ctx = egui::Context::default();
        let bounds = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(200.0, 60.0));
        let mut regular = ctx.run_ui(egui::RawInput::default(), |ui| {
            let style = lineto_doc::Style::default();
            CanvasText::paint_runs(ui.painter(), bounds, "测试", &[], &style, 1.0);
        });
        regular.textures_delta.clear();
        let mut bold = ctx.run_ui(egui::RawInput::default(), |ui| {
            let style = lineto_doc::Style {
                font_weight: FontWeight::Bold,
                ..Default::default()
            };
            CanvasText::paint_runs(ui.painter(), bounds, "测试", &[], &style, 1.0);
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
    #[cfg(feature = "independent-text")]
    #[test]
    fn fixed_font_backend_comparison_reports_layout_differences() -> Result<(), String> {
        use lineto_render::text_layout::{FontFace, FontSet, LayoutRequest, TextDirection, layout};
        use skrifa::MetadataProvider;
        let inter = FontFamily::Installed("Inter".into());
        let cjk = FontFamily::Installed("Noto Sans SC".into());
        let fixtures = vec![
            (
                inter.clone(),
                FontWeight::Normal,
                Arc::<[u8]>::from(&include_bytes!("../../../assets/fonts/Inter-Regular.ttf")[..]),
            ),
            (
                inter.clone(),
                FontWeight::Bold,
                Arc::from(&include_bytes!("../../../assets/fonts/Inter-Bold.ttf")[..]),
            ),
            (
                cjk.clone(),
                FontWeight::Normal,
                Arc::from(&include_bytes!("../../../assets/fonts/NotoSansSC-Regular.otf")[..]),
            ),
        ];
        let rtl = FontFamily::Installed("B4 Arial fixture".into());
        #[cfg(windows)]
        let fixtures = {
            let mut fixtures = fixtures;
            let path =
                std::path::PathBuf::from(std::env::var_os("WINDIR").ok_or("WINDIR unavailable")?)
                    .join("Fonts/arial.ttf");
            let bytes = std::fs::read(path).map_err(|e| format!("Arial RTL fixture: {e}"))?;
            let f = skrifa::FontRef::new(&bytes).map_err(|e| format!("RTL fixture: {e}"))?;
            assert!("سلام".chars().all(|c| f.charmap().map(c).is_some()));
            fixtures.push((rtl.clone(), FontWeight::Normal, Arc::from(bytes)));
            fixtures
        };
        #[cfg(not(windows))]
        assert!(fixtures.iter().all(|(_, _, bytes)| {
            skrifa::FontRef::new(bytes)
                .is_ok_and(|f| f.charmap().map('中').is_some() || f.charmap().map('A').is_some())
        }));
        let fonts = FontSet::new(fixtures.iter().map(|(family, weight, bytes)| FontFace {
            family: family.clone(),
            weight: *weight,
            bytes: bytes.clone(),
            index: 0,
        }))
        .map_err(|e| format!("font set: {e:?}"))?;
        let ctx = egui::Context::default();
        let mut defs = egui::FontDefinitions::empty();
        let key = |f, w| {
            if w == FontWeight::Bold {
                bold_family_key(f)
            } else {
                family_key(f)
            }
        };
        for (family, weight, bytes) in &fixtures {
            let name = key(family, *weight);
            defs.font_data.insert(
                name.clone(),
                Arc::new(egui::FontData::from_owned(bytes.to_vec())),
            );
            defs.families.insert(
                egui::FontFamily::Name(name.as_str().into()),
                vec![name, family_key(&cjk)],
            );
        }
        defs.families.insert(
            egui::FontFamily::Proportional,
            vec![family_key(&inter), family_key(&cjk)],
        );
        ctx.set_fonts(defs);
        let missing = FontFamily::Installed("not in the supplied set".into());
        let runs = [TextRun {
            start: 2,
            end: 8,
            style: lineto_doc::TextStyle {
                font_family: Some(inter.clone()),
                font_weight: Some(FontWeight::Bold),
                font_size: Some(24.0),
            },
        }];
        let mixed = "中 e\u{301} ffi 字\u{10ffff}\nAV 中";
        for (name, text, family, width, sections) in [
            ("mixed", mixed, missing, 67.0, runs.as_slice()),
            ("rtl", "A سلام 12 Z", rtl, 240.0, &[]),
        ] {
            let style = Style {
                font_family: family,
                text_align: lineto_doc::TextAlign::Left,
                font_size: 20.0,
                ..Style::default()
            };
            let independent = layout(
                &fonts,
                LayoutRequest {
                    text,
                    runs: sections,
                    style: &style,
                    direction: TextDirection::Auto,
                    width: Some(f64::from(width)),
                    line_height: None,
                },
            )
            .map_err(|e| format!("layout: {e:?}"))?;
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let old = CanvasText::layout_runs(ui.painter(), text, sections, &style, 1.0, width);
                let old_rows: Vec<_> = old.rows.iter().map(|row| (row.text(), row.size.x, row.size.y, row.visuals.mesh_bounds)).collect();
                let new_rows: Vec<_> = independent.lines.iter().map(|row| (&text[row.bytes.clone()], row.bounds.width(), row.bounds.height(), row.clusters.iter().map(|c| c.scalars.clone()).collect::<Vec<_>>())).collect();
                let old_positions: Vec<_> = old.rows.iter().flat_map(|r| r.glyphs.iter().map(|g| (r.pos.x+g.pos.x, r.pos.y+g.pos.y))).collect();
                let new_positions: Vec<_> = independent.lines.iter().flat_map(|r| r.glyphs.iter().map(|g| (g.origin.x,g.origin.y))).collect();
                println!("{name}: egui rows={old_rows:?}; independent rows={new_rows:?}, ink={:?}", independent.ink_bounds);
                println!("{name}: egui positions={old_positions:?}; independent positions={new_positions:?}");
                assert_eq!(old.text(), text);
                assert!(independent.ink_bounds.is_some());
                assert!(old.rows.iter().any(|r| r.visuals.mesh_bounds.is_positive()));
                let mut independently_covered = independent.lines.iter().flat_map(|l| l.clusters.iter().flat_map(|c| c.scalars.clone()).chain(l.hard_break.clone())).collect::<Vec<_>>();
                independently_covered.sort_unstable();
                assert_eq!(independently_covered, (0..text.chars().count()).collect::<Vec<_>>());
                if name == "mixed" {
                    assert!(independent.lines.iter().flat_map(|l| &l.clusters).any(|c| c.scalars == (2..4)));
                    assert!(independent.lines.iter().flat_map(|l| &l.clusters).any(|c| c.missing));
                } else {
                    let arabic = independent.lines[0].clusters.iter().filter(|c| c.right_to_left && (2..6).contains(&c.scalars.start)).collect::<Vec<_>>();
                    assert!(arabic.len() >= 2);
                    assert!(arabic.windows(2).all(|c| c[0].scalars.start > c[1].scalars.start));
                    #[cfg(windows)]
                    assert!(arabic.iter().all(|c| !c.missing && !c.fallback));
                }
            });
            out.drop_without_applying_deltas();
        }
        Ok(())
    }

    #[test]
    fn fixed_fonts_match_legacy_scalar_sections() {
        let family = FontFamily::Installed("Inter".into());
        let regular = family_key(&family);
        let bold = bold_family_key(&family);
        let cjk = family_key(&FontFamily::Sans);
        let style = Style {
            font_family: FontFamily::Installed("Unavailable B4 test family".into()),
            font_size: 20.0,
            ..Default::default()
        };
        let text = "中 e\u{301} ffi 字\u{10ffff}\nAV 中";
        let runs = [TextRun {
            start: 2,
            end: 8,
            style: lineto_doc::TextStyle {
                font_family: Some(family),
                font_size: Some(24.0),
                font_weight: Some(FontWeight::Bold),
            },
        }];
        for ppp in [1.0, 1.5] {
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(ppp);
            let mut defs = egui::FontDefinitions::empty();
            for (key, bytes) in [
                (
                    &regular,
                    &include_bytes!("../../../assets/fonts/Inter-Regular.ttf")[..],
                ),
                (
                    &bold,
                    &include_bytes!("../../../assets/fonts/Inter-Bold.ttf")[..],
                ),
                (
                    &cjk,
                    &include_bytes!("../../../assets/fonts/NotoSansSC-Regular.otf")[..],
                ),
            ] {
                defs.font_data
                    .insert(key.clone(), Arc::new(egui::FontData::from_static(bytes)));
                defs.families.insert(
                    egui::FontFamily::Name(key.as_str().into()),
                    vec![key.clone(), cjk.clone()],
                );
            }
            defs.families.insert(
                egui::FontFamily::Proportional,
                vec![regular.clone(), cjk.clone()],
            );
            ctx.set_fonts(defs);
            ctx.run_ui(egui::RawInput::default(), |ui| {
                assert_eq!(ui.pixels_per_point(), ppp);
                let mut reference = egui::text::LayoutJob::default();
                reference.wrap.max_width = 66.0;
                reference.halign = egui::Align::Center;
                for (s, id) in [
                    ("中 ", egui::FontId::proportional(20.0)),
                    (
                        "e\u{301} ffi",
                        egui::FontId::new(24.0, egui::FontFamily::Name(bold.as_str().into())),
                    ),
                    (" 字\u{10ffff}\nAV 中", egui::FontId::proportional(20.0)),
                ] {
                    reference.append(s, 0.0, egui::TextFormat::simple(id, text_color(&style)));
                }
                let expected = ui.painter().layout_job(reference);
                let actual = CanvasText::layout_runs(ui.painter(), text, &runs, &style, 1.0, 66.0);
                assert_eq!(actual.text(), text);
                assert_eq!(actual.rect, expected.rect);
                assert!(actual.rows.len() > 2, "样本除硬换行外还应发生软换行");
                assert_eq!(actual.rows.len(), expected.rows.len());
                for (row, reference) in actual.rows.iter().zip(&expected.rows) {
                    assert_eq!(row.pos, reference.pos);
                    assert_eq!(row.row, reference.row);
                }
                for i in 0..=text.chars().count() {
                    let cursor = egui::text::CCursor::new(i);
                    let expected_caret = expected.pos_from_cursor(cursor);
                    assert_eq!(actual.pos_from_cursor(cursor), expected_caret);
                    let point = expected_caret.center().to_vec2();
                    assert_eq!(
                        actual.cursor_from_pos(point),
                        expected.cursor_from_pos(point)
                    );
                }
            })
            .drop_without_applying_deltas();
        }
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
            CanvasText::paint_runs(ui.painter(), bounds, "AB", &runs, &style, 1.0);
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
    fn startup_reads_one_font_and_explicit_load_is_deduplicated() {
        let ctx = egui::Context::default();
        let mut fonts = FontLoader::install(&ctx);
        assert_eq!(
            fonts
                .definitions
                .font_data
                .keys()
                .filter(|k| k.as_str() == family_key(&FontFamily::Sans))
                .count(),
            1
        );
        assert!(!fonts.is_loaded(&FontFamily::Song));
        let base_bytes = fonts.loaded_bytes;
        assert_eq!(base_bytes, 8_331_336, "首屏只读默认常规字体");
        fonts.request(&FontFamily::Song, &ctx);
        fonts.request(&FontFamily::Song, &ctx);
        assert_eq!(fonts.pending(), Some(&FontFamily::Installed(SERIF.into())));
        assert!(super::wait_loaded(&mut fonts, &ctx, &FontFamily::Song));
        let loaded_bytes = fonts.loaded_bytes;
        fonts.request(&FontFamily::Song, &ctx);
        assert!(fonts.pending().is_none());
        assert_eq!(fonts.loaded_bytes, loaded_bytes);
        assert!(loaded_bytes > base_bytes);
        ctx.run_ui(egui::RawInput::default(), |_| {
            let id = font_id(
                &ctx,
                &Style {
                    font_family: FontFamily::Song,
                    ..Default::default()
                },
                1.0,
            );
            assert_eq!(
                id.family,
                egui::FontFamily::Name(family_key(&FontFamily::Song).into())
            );
            ctx.fonts_mut(|f| {
                let mut font = f.fonts.font(&id.family);
                let chars = font.characters();
                assert!("中文宋体".chars().all(|c| chars.contains_key(&c)));
            });
        })
        .drop_without_applying_deltas();
    }
    #[test]
    fn picker_queue_loads_fonts_one_at_a_time_and_skips_loaded() {
        let ctx = egui::Context::default();
        let mut fonts = FontLoader::install(&ctx);
        let wanted = [&FontFamily::Kai, &FontFamily::Song];
        for family in wanted {
            fonts.request(family, &ctx);
        }
        // 第一个立刻开始，第二个排队；同一时刻只有一个读取任务。
        assert_eq!(fonts.pending(), Some(&FontFamily::Installed(KAI.into())));
        assert!(
            fonts
                .wanted
                .iter()
                .any(|task| task.family == FontFamily::Installed(SERIF.into()) && !task.bold)
        );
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
    fn font_task_logging_assigns_one_id_per_enqueue_and_keeps_it_through_failure() {
        let ctx = egui::Context::default();
        let (mut loader, _) = lineto_log::capture(|| FontLoader::install(&ctx));
        // 先把宋体路径改成不存在文件，验证读取失败时任务号与入队一致，且日志不含路径。
        if let Some(&index) = loader.index.get(&catalog::normalized(SERIF)) {
            loader.entries[index]
                .regular
                .path
                .set_file_name("secret-font-path-not-logged.otf");
        }
        let (_, events) = lineto_log::capture(|| {
            loader.request(&FontFamily::Song, &ctx);
            // 同一字面的重复请求（排队中、读取中、失败后）都不应再次入队。
            loader.request(&FontFamily::Song, &ctx);
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while loader.pending().is_some() && std::time::Instant::now() < end {
                loader.poll(&ctx);
                loader.request(&FontFamily::Song, &ctx);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            loader.request(&FontFamily::Song, &ctx);
        });
        let enqueued: Vec<_> = events
            .iter()
            .filter(|e| e.name() == Some("font.task.enqueued"))
            .collect();
        let finished: Vec<_> = events
            .iter()
            .filter(|e| e.name() == Some("font.task.finished"))
            .collect();
        assert_eq!(enqueued.len(), 1, "重复请求只入队一次：{events:?}");
        assert_eq!(finished.len(), 1, "读取失败只记一次完成：{events:?}");
        let task = enqueued[0].u64_field("task").unwrap_or(0);
        assert_ne!(task, 0, "真正入队时分配任务号");
        assert_eq!(
            finished[0].u64_field("task"),
            Some(task),
            "回执沿用同一任务号"
        );
        assert_eq!(finished[0].str_field("result"), Some("failed"));
        assert_eq!(finished[0].str_field("reason"), Some("read_failed"));
        let rendered: String = events
            .iter()
            .flat_map(|e| {
                [
                    lineto_log::format_text(e, "t"),
                    lineto_log::format_json(e, "t"),
                ]
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            !rendered.contains("secret-font-path-not-logged"),
            "字体路径不得进入日志：{rendered}"
        );
    }

    #[test]
    fn failed_font_load_reports_error_and_does_not_retry_every_frame() {
        let ctx = egui::Context::default();
        let mut loader = FontLoader::install(&ctx);
        if let Some(&index) = loader.index.get(&catalog::normalized(SERIF)) {
            loader.entries[index]
                .regular
                .path
                .set_file_name("not-provided-lineto-font.otf");
        }
        loader.request(&FontFamily::Song, &ctx);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while loader.pending().is_some() && std::time::Instant::now() < end {
            loader.poll(&ctx);
            std::thread::yield_now();
        }
        assert!(loader.warning.is_some());
        assert!(!loader.is_loaded(&FontFamily::Song));
        for _ in 0..3 {
            loader.request(&FontFamily::Song, &ctx);
            assert!(loader.pending().is_none());
        }
        ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label(egui::RichText::new("中文回退").font(font_id(
                &ctx,
                &lineto_doc::Style {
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
        loader.request(&FontFamily::Song, &ctx);
        assert!(super::wait_loaded(&mut loader, &ctx, &FontFamily::Song));
        let bytes = loader.loaded_bytes;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.label("图形 属性 字体 颜色 中文 English");
            ui.label(egui::RichText::new("中文宋体 English").font(font_id(
                &ctx,
                &lineto_doc::Style {
                    font_family: FontFamily::Song,
                    ..Default::default()
                },
                1.0,
            )));
        })
        .drop_without_applying_deltas();
        for _ in 0..20 {
            loader.request(&FontFamily::Song, &ctx);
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
            !loader.is_bold_loaded(&FontFamily::Sans),
            "首屏不应预加载粗体"
        );
        assert!(loader.entry(BASE).is_some_and(|entry| entry.bold.is_some()));
        loader.request_bold(&FontFamily::Sans, &ctx);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !loader.is_bold_loaded(&FontFamily::Sans) && std::time::Instant::now() < end {
            loader.poll(&ctx);
            std::thread::yield_now();
        }
        assert!(loader.is_bold_loaded(&FontFamily::Sans));
        let bounds = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(240.0, 80.0));
        let style = lineto_doc::Style {
            font_weight: FontWeight::Bold,
            ..Default::default()
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            CanvasText::paint_runs(ui.painter(), bounds, "粗体测试", &[], &style, 1.0);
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
        loader.request(&FontFamily::Song, &ctx);
        assert!(super::wait_loaded(&mut loader, &ctx, &FontFamily::Song));
        let style = lineto_doc::Style {
            font_family: FontFamily::Song,
            font_size: 36.0,
            font_weight: FontWeight::Bold,
            ..Default::default()
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let galley = CanvasText::layout(ui.painter(), "我好大个好人", &style, 1.0, 400.0);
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
            CanvasText::paint_runs(ui.painter(), bounds, "第一行\n第二行", &[], &style, 1.0);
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
