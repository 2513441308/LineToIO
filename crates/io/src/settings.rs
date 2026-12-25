//! 用户偏好读写与校验。文档解码始终使用文件格式自己的默认值。
use lineto_doc::{ArrowHead, FontFamily, ShapeKind, StrokeStyle, Style, TextAlign, VerticalAlign};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const VERSION: u32 = 1;
const MAX_BYTES: u64 = 64 * 1024;

pub const GRID_RANGE: std::ops::RangeInclusive<f64> = 8.0..=256.0;
pub const ZOOM_RANGE: std::ops::RangeInclusive<f64> = 0.25..=4.0;
pub const PASTE_OFFSET_RANGE: std::ops::RangeInclusive<f64> = 0.0..=256.0;
pub const SNAP_RANGE: std::ops::RangeInclusive<f64> = 0.0..=40.0;
pub const SHAPE_SIZE_RANGE: std::ops::RangeInclusive<f64> =
    ShapeKind::MIN_INTERACTIVE_SIZE..=4096.0;
pub const TEXT_SIZE_RANGE: std::ops::RangeInclusive<f64> = 32.0..=4096.0;
pub const STROKE_RANGE: std::ops::RangeInclusive<f32> = 0.5..=12.0;
pub const CORNER_RANGE: std::ops::RangeInclusive<f32> = 0.0..=256.0;
pub const FONT_RANGE: std::ops::RangeInclusive<f32> = 8.0..=96.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    version: u32,
    pub canvas: CanvasPreferences,
    pub shapes: ShapePreset,
    pub arrows: ArrowPreset,
    pub text: TextPreset,
    pub shortcuts: ShortcutPresets,
    pub tool_keys: ToolKeys,
    pub toolbar: ToolbarLayout,
    pub system_fonts: Option<Vec<String>>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            version: VERSION,
            canvas: CanvasPreferences::default(),
            shapes: ShapePreset::default(),
            arrows: ArrowPreset::default(),
            text: TextPreset::default(),
            shortcuts: ShortcutPresets::default(),
            tool_keys: ToolKeys::default(),
            toolbar: ToolbarLayout::default(),
            system_fonts: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolbarItem {
    Lock,
    Select,
    Rectangle,
    Circle,
    Polygon,
    Arrow,
    Text,
    Pen,
    Eraser,
    Frame,
    Fill,
    Vertices,
    Group,
    Ungroup,
    Webpage,
}

impl ToolbarItem {
    pub const ALL: [Self; 15] = [
        Self::Lock,
        Self::Select,
        Self::Rectangle,
        Self::Circle,
        Self::Polygon,
        Self::Arrow,
        Self::Text,
        Self::Pen,
        Self::Eraser,
        Self::Frame,
        Self::Fill,
        Self::Vertices,
        Self::Group,
        Self::Ungroup,
        Self::Webpage,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolbarLayout {
    pub left: Vec<ToolbarItem>,
    pub right: Vec<ToolbarItem>,
}

impl Default for ToolbarLayout {
    fn default() -> Self {
        use ToolbarItem::*;
        Self {
            left: vec![Lock, Select, Rectangle, Circle, Polygon],
            right: vec![Arrow, Text, Pen, Eraser],
        }
    }
}

impl ToolbarLayout {
    fn validate(&self) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        if self
            .left
            .iter()
            .chain(&self.right)
            .any(|item| !seen.insert(item))
        {
            return Err("工具栏内的同一工具只能显示一次。".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushPanelPosition {
    #[default]
    Left,
    Right,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CanvasPreferences {
    pub show_grid: bool,
    pub grid_spacing: f64,
    pub wheel_zoom_speed: f64,
    /// 逻辑点，0 表示关闭吸附。
    pub snap_radius: f64,
    /// 文档单位，每次粘贴沿两个轴应用同一偏移。
    pub paste_offset: f64,
    pub brush_panel_position: BrushPanelPosition,
}

impl Default for CanvasPreferences {
    fn default() -> Self {
        Self {
            show_grid: true,
            grid_spacing: 20.0,
            wheel_zoom_speed: 1.0,
            snap_radius: 14.0,
            paste_offset: 16.0,
            brush_panel_position: BrushPanelPosition::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShapePreset {
    pub fill: [u8; 4],
    pub stroke: [u8; 4],
    pub stroke_width: f32,
    pub corner_radius: f32,
    pub sizes: ShapeSizes,
}

impl Default for ShapePreset {
    fn default() -> Self {
        let style = Style::default();
        Self {
            fill: style.fill,
            stroke: style.stroke,
            stroke_width: style.stroke_width,
            corner_radius: style.corner_radius,
            sizes: ShapeSizes::default(),
        }
    }
}

// 配置字段沿用旧名称和展示顺序，缺省尺寸取自文档定义。
macro_rules! shape_sizes {
    ($($field:ident => $kind:ident),+ $(,)?) => {
        pub const SHAPE_KINDS: [ShapeKind; ShapeKind::ALL.len()] = [$(ShapeKind::$kind),+];

        #[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct ShapeSizes { $($field: [f64; 2]),+ }

        impl Default for ShapeSizes {
            fn default() -> Self {
                Self { $($field: ShapeKind::$kind.default_size().into()),+ }
            }
        }
        impl ShapeSizes {
            pub fn size(&self, kind: ShapeKind) -> [f64; 2] {
                match kind { $(ShapeKind::$kind => self.$field),+ }
            }
            pub fn size_mut(&mut self, kind: ShapeKind) -> &mut [f64; 2] {
                match kind { $(ShapeKind::$kind => &mut self.$field),+ }
            }
        }
    };
}

shape_sizes! {
    rect => Rect,
    rounded_rect => RoundedRect,
    terminator => Terminator,
    diamond => Diamond,
    ellipse => Ellipse,
    circle => Circle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineType {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeadType {
    None,
    #[default]
    End,
    Both,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ArrowPreset {
    pub stroke: [u8; 4],
    pub stroke_width: f32,
    pub line: LineType,
    pub head: HeadType,
}

impl Default for ArrowPreset {
    fn default() -> Self {
        let style = Style::default();
        Self {
            stroke: style.stroke,
            stroke_width: style.stroke_width,
            line: LineType::default(),
            head: HeadType::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TextPreset {
    pub color: [u8; 4],
    pub font_size: f32,
    pub font: Option<String>,
    pub size: [f64; 2],
    pub horizontal: HorizontalTextAlign,
    pub vertical: VerticalTextAlign,
}

impl Default for TextPreset {
    fn default() -> Self {
        let style = Style::default();
        Self {
            color: style.text_color,
            font_size: style.font_size,
            font: None,
            size: [160.0, 80.0],
            horizontal: HorizontalTextAlign::default(),
            vertical: VerticalTextAlign::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HorizontalTextAlign {
    Left,
    #[default]
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalTextAlign {
    Top,
    #[default]
    Center,
    Bottom,
}

pub const MAX_SHORTCUTS: usize = 12;
pub const DEFAULT_STROKE_SHORTCUTS: [f32; 3] = [1.0, 1.5, 3.0];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolKeys {
    pub select: char,
    pub rectangle: char,
    pub circle: char,
    pub polygon: char,
    pub arrow: char,
    pub text: char,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pen: Option<char>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eraser: Option<char>,
}

impl Default for ToolKeys {
    fn default() -> Self {
        Self {
            select: 'V',
            rectangle: 'R',
            circle: 'O',
            polygon: 'D',
            arrow: 'A',
            text: 'T',
            pen: None,
            eraser: None,
        }
    }
}

impl ToolKeys {
    fn original_keys(&self) -> [char; 6] {
        [
            self.select,
            self.rectangle,
            self.circle,
            self.polygon,
            self.arrow,
            self.text,
        ]
    }

    pub fn ink_keys(&self) -> [char; 2] {
        let used = self.original_keys();
        let available = |preferred, other| {
            std::iter::once(preferred)
                .chain('A'..='Z')
                .find(|key| !used.contains(key) && Some(*key) != other)
                .unwrap_or(preferred)
        };
        let pen = self.pen.unwrap_or_else(|| available('P', self.eraser));
        let eraser = self.eraser.unwrap_or_else(|| available('E', Some(pen)));
        [pen, eraser]
    }

    pub fn keys(&self) -> [char; 8] {
        let [select, rectangle, circle, polygon, arrow, text] = self.original_keys();
        let [pen, eraser] = self.ink_keys();
        [select, rectangle, circle, polygon, arrow, text, pen, eraser]
    }

    pub fn set_keys(
        &mut self,
        [select, rectangle, circle, polygon, arrow, text, pen, eraser]: [char; 8],
    ) {
        *self = Self {
            select,
            rectangle,
            circle,
            polygon,
            arrow,
            text,
            pen: Some(pen),
            eraser: Some(eraser),
        };
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut used = std::collections::HashSet::new();
        for key in self.keys() {
            if !key.is_ascii_uppercase() && !key.is_ascii_digit() {
                return Err("工具快捷键必须是一个英文字母（A–Z）或数字（0–9）。".into());
            }
            if !used.insert(key) {
                return Err(format!(
                    "快捷键 {key} 已分给多个工具，请为每个工具设置不同的按键。"
                ));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShortcutPresets {
    pub font_sizes: Vec<f32>,
    pub stroke_widths: Vec<f32>,
    pub colors: Vec<[u8; 4]>,
}

impl Default for ShortcutPresets {
    fn default() -> Self {
        Self {
            font_sizes: vec![14.0, 24.0, 36.0],
            stroke_widths: DEFAULT_STROKE_SHORTCUTS.to_vec(),
            colors: vec![
                [40, 40, 40, 255],
                [210, 55, 55, 255],
                [40, 100, 210, 255],
                [30, 135, 80, 255],
                [255, 255, 255, 255],
            ],
        }
    }
}

impl Preferences {
    pub fn text_style(&self) -> Style {
        Style {
            text_color: self.text.color,
            font_size: self.text.font_size,
            text_align: match self.text.horizontal {
                HorizontalTextAlign::Left => TextAlign::Left,
                HorizontalTextAlign::Center => TextAlign::Center,
                HorizontalTextAlign::Right => TextAlign::Right,
            },
            vertical_align: match self.text.vertical {
                VerticalTextAlign::Top => VerticalAlign::Top,
                VerticalTextAlign::Center => VerticalAlign::Center,
                VerticalTextAlign::Bottom => VerticalAlign::Bottom,
            },
            font_family: self
                .text
                .font
                .clone()
                .map_or(FontFamily::Sans, FontFamily::Installed),
            ..Style::default()
        }
    }

    pub fn shape_style(&self) -> Style {
        Style {
            fill: self.shapes.fill,
            stroke: self.shapes.stroke,
            stroke_width: self.shapes.stroke_width,
            corner_radius: self.shapes.corner_radius,
            ..self.text_style()
        }
    }

    pub fn arrow_style(&self) -> Style {
        Style {
            stroke: self.arrows.stroke,
            stroke_width: self.arrows.stroke_width,
            stroke_style: match self.arrows.line {
                LineType::Solid => StrokeStyle::Solid,
                LineType::Dashed => StrokeStyle::Dashed,
                LineType::Dotted => StrokeStyle::Dotted,
            },
            arrow_head: match self.arrows.head {
                HeadType::None => ArrowHead::None,
                HeadType::End => ArrowHead::End,
                HeadType::Both => ArrowHead::Both,
            },
            ..Style::default()
        }
    }

    pub fn parse(source: &str) -> Result<Self, String> {
        let settings: Self =
            toml::from_str(source).map_err(|err| format!("TOML 格式或字段有误：{err}"))?;
        settings.validate()?;
        Ok(settings)
    }

    fn validate(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err(format!(
                "配置版本 {} 不受支持，当前支持版本 {VERSION}。",
                self.version
            ));
        }
        in_range("canvas.grid_spacing", self.canvas.grid_spacing, GRID_RANGE)?;
        in_range(
            "canvas.wheel_zoom_speed",
            self.canvas.wheel_zoom_speed,
            ZOOM_RANGE,
        )?;
        in_range("canvas.snap_radius", self.canvas.snap_radius, SNAP_RANGE)?;
        in_range(
            "canvas.paste_offset",
            self.canvas.paste_offset,
            PASTE_OFFSET_RANGE,
        )?;
        in_range(
            "shapes.stroke_width",
            self.shapes.stroke_width,
            STROKE_RANGE,
        )?;
        in_range(
            "shapes.corner_radius",
            self.shapes.corner_radius,
            CORNER_RANGE,
        )?;
        in_range(
            "arrows.stroke_width",
            self.arrows.stroke_width,
            STROKE_RANGE,
        )?;
        in_range("text.font_size", self.text.font_size, FONT_RANGE)?;
        self.tool_keys.validate()?;
        self.toolbar.validate()?;
        for (field, len) in [
            ("shortcuts.font_sizes", self.shortcuts.font_sizes.len()),
            (
                "shortcuts.stroke_widths",
                self.shortcuts.stroke_widths.len(),
            ),
            ("shortcuts.colors", self.shortcuts.colors.len()),
        ] {
            if len > MAX_SHORTCUTS {
                return Err(format!("{field} 最多可填写 {MAX_SHORTCUTS} 个预设。"));
            }
        }
        for &size in &self.shortcuts.font_sizes {
            in_range("shortcuts.font_sizes", size, FONT_RANGE)?;
        }
        for &width in &self.shortcuts.stroke_widths {
            in_range("shortcuts.stroke_widths", width, STROKE_RANGE)?;
        }
        for kind in SHAPE_KINDS {
            let name = kind.spec().file_key;
            let [w, h] = self.shapes.sizes.size(kind);
            for value in [w, h] {
                in_range(&format!("shapes.sizes.{name}"), value, SHAPE_SIZE_RANGE)?;
            }
            if kind == ShapeKind::Circle && w != h {
                return Err("shapes.sizes.circle 的宽和高必须相同。".into());
            }
        }
        for value in self.text.size {
            in_range("text.size", value, TEXT_SIZE_RANGE)?;
        }
        if let Some(font) = &self.text.font {
            validate_font("text.font", font)?;
        }
        if let Some(fonts) = &self.system_fonts {
            if fonts.len() > 5 {
                return Err("system_fonts 最多可填写五个字体家族。".into());
            }
            for font in fonts {
                validate_font("system_fonts", font)?;
            }
        }
        Ok(())
    }
}

fn in_range<T: PartialOrd + std::fmt::Display>(
    field: &str,
    value: T,
    range: std::ops::RangeInclusive<T>,
) -> Result<(), String> {
    if range.contains(&value) {
        Ok(())
    } else {
        Err(format!(
            "{field} 必须在 {} 到 {} 之间。",
            range.start(),
            range.end()
        ))
    }
}

fn validate_font(field: &str, name: &str) -> Result<(), String> {
    if !crate::json::valid_font_name(name) {
        return Err(format!("{field} 需要填写有效的字体家族名称。"));
    }
    Ok(())
}

pub fn user_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let directory = std::env::var_os("APPDATA")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let directory = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|p| p.join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let directory = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .map(|p| p.join(".config"))
        });
    directory
        .filter(|p| p.is_absolute())
        .map(|p| p.join("LineToIO/settings.toml"))
}

pub struct SettingsFile {
    path: PathBuf,
    original: Option<Vec<u8>>,
    invalid: bool,
}

impl SettingsFile {
    pub fn open(path: PathBuf) -> Self {
        Self {
            path,
            original: None,
            invalid: false,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 读取并校验设置。日志只记录来源与固定结果类别，不记录配置内容或值。
    pub fn load(&mut self) -> Result<Preferences, String> {
        self.load_inner(false)
    }

    /// 手动重载要求文件存在，避免把当前设置替换为默认值。
    pub fn reload(&mut self) -> Result<Preferences, String> {
        self.load_inner(true)
    }

    fn load_inner(&mut self, require_file: bool) -> Result<Preferences, String> {
        let source = match read_source(&self.path) {
            Ok(source) => source,
            Err(error) => {
                tracing::event!(
                    target: "io",
                    tracing::Level::WARN,
                    event = "settings.load_result",
                    result = "failed",
                    reason = "read_failed"
                );
                return Err(error);
            }
        };
        let parsed = source.as_deref().map_or_else(
            || {
                if require_file {
                    Err("配置文件不存在。可保存当前设置来重新创建文件。".into())
                } else {
                    Ok(Preferences::default())
                }
            },
            |bytes| {
                let text = std::str::from_utf8(bytes)
                    .map_err(|_| "配置文件必须使用 UTF-8 编码。".to_owned())?;
                Preferences::parse(text.strip_prefix('\u{feff}').unwrap_or(text))
            },
        );
        self.original = source;
        self.invalid = self.original.is_some() && parsed.is_err();
        match &parsed {
            Ok(_) if self.original.is_none() => tracing::event!(
                target: "io",
                tracing::Level::INFO,
                event = "settings.load_result",
                result = "defaults",
                source = "missing_file"
            ),
            Ok(_) => tracing::event!(
                target: "io",
                tracing::Level::INFO,
                event = "settings.load_result",
                result = "ok",
                source = "file"
            ),
            Err(_) => tracing::event!(
                target: "io",
                tracing::Level::WARN,
                event = "settings.load_result",
                result = "failed",
                reason = if self.original.is_some() { "invalid_settings" } else { "missing_file" }
            ),
        }
        parsed
    }

    /// 保存设置。日志只记录固定阶段结果，不记录配置内容或值。
    pub fn save(&mut self, settings: &Preferences, reset_invalid: bool) -> Result<(), String> {
        let result = self.save_inner(settings, reset_invalid);
        if result.is_ok() {
            tracing::event!(
                target: "io",
                tracing::Level::INFO,
                event = "settings.save_result",
                result = "ok"
            );
        }
        result
    }

    fn save_inner(&mut self, settings: &Preferences, reset_invalid: bool) -> Result<(), String> {
        if let Err(error) = settings.validate() {
            settings_save_failed("validate", "invalid_settings");
            return Err(error);
        }
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .ok_or_else(|| {
                settings_save_failed("prepare_directory", "no_directory");
                "配置文件目录不可用。".to_owned()
            })?;
        fs::create_dir_all(parent).map_err(|err| {
            settings_save_failed("prepare_directory", "io_failed");
            format!("无法创建配置目录：{err}")
        })?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(self.path.with_extension("lock"))
            .map_err(|err| {
                settings_save_failed("lock", "io_failed");
                format!("无法打开设置锁文件：{err}")
            })?;
        lock.try_lock().map_err(|err| {
            settings_save_failed("lock", "locked");
            format!("无法锁定设置，请稍后再试：{err}")
        })?;
        if read_source(&self.path).map_err(|err| {
            settings_save_failed("compare", "io_failed");
            err
        })? != self.original
        {
            settings_save_failed("compare", "external_change");
            return Err("配置文件已被外部修改，请从文件重新加载后再保存。".into());
        }
        if self.invalid && !reset_invalid {
            settings_save_failed("validate", "invalid_existing");
            return Err("原配置无效，请先恢复默认值，或修好文件后重新加载。".into());
        }
        let source = toml::to_string_pretty(settings).map_err(|err| {
            settings_save_failed("encode", "encode_failed");
            format!("无法生成配置：{err}")
        })?;
        if let Some(original) = self.original.as_deref().filter(|_| self.invalid)
            && let Err(err) = backup_invalid(&self.path, original)
        {
            settings_save_failed("backup", "backup_failed");
            return Err(err);
        }
        crate::write_atomic(&self.path, source.as_bytes()).map_err(|err| {
            settings_save_failed("write", "write_failed");
            format!("无法写入配置文件：{err}")
        })?;
        self.original = Some(source.into_bytes());
        self.invalid = false;
        Ok(())
    }
}

fn settings_save_failed(stage: &'static str, reason: &'static str) {
    tracing::event!(
        target: "io",
        tracing::Level::WARN,
        event = "settings.save_result",
        stage = stage,
        result = "failed",
        reason = reason
    );
}

fn backup_invalid(path: &Path, original: &[u8]) -> Result<(), String> {
    for index in 0..1000 {
        let backup = if index == 0 {
            path.with_extension("toml.invalid.bak")
        } else {
            path.with_extension(format!("toml.invalid.{index}.bak"))
        };
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&backup)
        {
            Ok(mut file) => {
                if let Err(err) = file.write_all(original).and_then(|()| file.sync_all()) {
                    drop(file);
                    let _ = fs::remove_file(&backup);
                    return Err(format!("无法备份原配置：{err}"));
                }
                return Ok(());
            }
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                if read_source(&backup).ok().flatten().as_deref() == Some(original) {
                    return Ok(());
                }
            }
            Err(err) => return Err(format!("无法备份原配置到 {}：{err}", backup.display())),
        }
    }
    Err("设置备份已满，请移走旧备份后重试。原配置未修改。".into())
}

fn read_source(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let mut bytes = Vec::new();
    let failure = |err: io::Error| format!("无法读取设置文件 {}：{err}", path.display());
    match fs::metadata(path) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(format!("配置路径不是普通文件：{}", path.display()));
        }
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(failure(err)),
    }
    match fs::File::open(path) {
        Ok(file) => file
            .take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(failure)?,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(failure(err)),
    };
    if bytes.len() as u64 > MAX_BYTES {
        return Err("设置文件超过 64 KiB，请缩减大小后重新加载。".into());
    }
    Ok(Some(bytes))
}
