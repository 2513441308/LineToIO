//! 本地 JSON 文件格式。
//!
//! 手写序列化，不引入 serde：格式很小，手写能让字段名成为显式契约，
//! 也避免为一次读写拉进 proc-macro 依赖链。字段名即格式契约，改变需要提升
//! [`crate::FORMAT_VERSION`] 并提供迁移。
//!
//! 顶层结构：
//!
//! ```json
//! {
//!   "version": 1,
//!   "elements": [
//!     { "id": 1, "z": 0, "style": {...}, "kind": { "shape": {...} } }
//!   ]
//! }
//! ```
//!
//! 读出时按文件里的最大标识推进分配器，保证打开后新建元素不会复用旧编号。

use lineto_doc::{
    ArrowEndpoint, ArrowHead, BrushFill, BrushKind, BrushStyle, Document, Element, ElementId,
    ElementKind, FontFamily, FontWeight, ShapeKind, StrokeStyle, Style, TextAlign, TextRun,
    TextStyle, VerticalAlign, WebpageSource,
};
use lineto_geom::{Point, Rect};

use crate::FORMAT_VERSION;

pub(crate) mod manifest;
mod syntax;
mod writer;
use syntax::{Object, Value};
pub(crate) use writer::collect_images;
#[cfg(test)]
use writer::shape_name;
pub use writer::to_string;

/// 序列化错误。
#[derive(Debug)]
pub enum Error {
    /// 输入不是合法 JSON 或字段缺失。
    Invalid(String),
    /// 文件版本高于当前程序。
    UnsupportedVersion(u32),
    /// The current legacy writer cannot preserve formal document settings.
    UnsupportedDocumentSettings,
    UnsupportedDocumentStructure,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Invalid(msg) => write!(f, "文件格式错误：{msg}"),
            Error::UnsupportedDocumentStructure => write!(f, "当前文件格式无法保留图层或容器关系"),
            Error::UnsupportedDocumentSettings => {
                write!(f, "当前文件格式无法保留页面、背景或文档网格设置")
            }
            Error::UnsupportedVersion(v) => {
                write!(
                    f,
                    "文件版本 {v} 高于当前程序支持的 {FORMAT_VERSION}，请升级程序"
                )
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Invalid(e.to_string())
    }
}

pub(crate) fn valid_font_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name.trim() == name
        && !name.chars().any(char::is_control)
}

// ---------------------------------------------------------------- 读入

/// 从 JSON 文本读入文档。
pub fn from_str(text: &str) -> Result<Document, Error> {
    decode(text).map_err(|failure| failure.error)
}

/// 解码失败时的固定类别。日志只记类别，不记原始错误串（可能带字段值）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    Syntax,
    Version,
    Structure,
    Element,
    Arrow,
}

impl FailureKind {
    pub fn label(self) -> &'static str {
        match self {
            FailureKind::Syntax => "syntax",
            FailureKind::Version => "unsupported_version",
            FailureKind::Structure => "structure",
            FailureKind::Element => "element",
            FailureKind::Arrow => "arrow",
        }
    }
}

/// 解码失败：保留原始错误给界面提示，同时携带可安全记录的固定类别。
#[derive(Debug)]
pub struct DecodeFailure {
    pub error: Error,
    pub kind: FailureKind,
}

pub(crate) fn decode(text: &str) -> Result<Document, DecodeFailure> {
    let fail = |kind: FailureKind, error: Error| DecodeFailure { error, kind };
    let value = syntax::parse(text).map_err(|error| fail(FailureKind::Syntax, error))?;
    let root = value
        .as_object()
        .ok_or_else(|| fail(FailureKind::Structure, invalid("顶层必须是对象")))?;
    let version =
        get_unsigned(root, "version").map_err(|error| fail(FailureKind::Structure, error))?;
    if version == 0 {
        return Err(fail(FailureKind::Version, invalid("文件版本必须大于 0")));
    }
    if version > FORMAT_VERSION {
        return Err(fail(
            FailureKind::Version,
            Error::UnsupportedVersion(version),
        ));
    }
    let elements = root
        .get("elements")
        .and_then(Value::as_array)
        .ok_or_else(|| fail(FailureKind::Structure, invalid("缺少 elements 数组")))?;

    let images = match root.get("images") {
        Some(Value::Array(images)) if version >= 6 => images.as_slice(),
        Some(_) => {
            return Err(fail(
                FailureKind::Structure,
                invalid("图像资源需要版本 6 的 images 数组"),
            ));
        }
        None => &[],
    };
    let mut images = LegacyImages::new(images);
    read_document(version, elements, |id| images.get(id))
}

fn read_document(
    version: u32,
    elements: &[Value],
    mut load_image: impl FnMut(usize) -> Result<std::sync::Arc<lineto_doc::RasterImage>, Error>,
) -> Result<Document, DecodeFailure> {
    let fail = |kind: FailureKind, error: Error| DecodeFailure { kind, error };
    let mut doc = Document::new();
    for item in elements {
        let element = read_element(version, item, &mut load_image)
            .map_err(|error| fail(FailureKind::Element, error))?;
        if doc.elements().get(element.id).is_some() {
            return Err(fail(
                FailureKind::Element,
                invalid(&format!("元素编号 {} 重复", element.id.0)),
            ));
        }
        doc.reserve_ids_above(element.id);
        doc.add(element);
    }
    if !doc.elements().valid_frames() {
        return Err(fail(
            FailureKind::Element,
            invalid("画框成员不存在、重复或包含画框"),
        ));
    }
    validate_arrows(&doc, version)?;
    Ok(doc)
}

pub(crate) fn validate_arrows(doc: &Document, version: u32) -> Result<(), DecodeFailure> {
    let fail = |kind, error| DecodeFailure { kind, error };
    for element in doc.elements().iter() {
        if let ElementKind::Arrow { start, end, .. } = element.kind {
            for endpoint in [start, end] {
                if matches!(endpoint, ArrowEndpoint::Fixed { .. }) && version < 2 {
                    return Err(fail(
                        FailureKind::Arrow,
                        invalid("固定端点需要版本 2 或更高"),
                    ));
                }
            }
            if !doc.elements().valid_arrow_structure(start, end) {
                return Err(fail(
                    FailureKind::Arrow,
                    invalid(&format!("箭头 {} 的端点或绑定目标无效", element.id.0)),
                ));
            }
        }
    }
    Ok(())
}

struct LegacyImages<'a> {
    table: &'a [Value],
    cache: std::collections::HashMap<&'a str, std::sync::Arc<lineto_doc::RasterImage>>,
    remaining_pixels: usize,
}

impl<'a> LegacyImages<'a> {
    fn new(table: &'a [Value]) -> Self {
        Self {
            table,
            cache: Default::default(),
            remaining_pixels: crate::MAX_DOCUMENT_PIXELS,
        }
    }

    fn get(&mut self, resource: usize) -> Result<std::sync::Arc<lineto_doc::RasterImage>, Error> {
        let source = self
            .table
            .get(resource)
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("找不到图像资源"))?;
        if let Some(image) = self.cache.get(source) {
            return Ok(image.clone());
        }
        let data = crate::raster::decode_source(source, self.remaining_pixels)
            .map_err(|error| invalid(&error))?;
        self.remaining_pixels -= data.rgba().len() / 4;
        self.cache.insert(source, data.clone());
        Ok(data)
    }
}

fn read_element(
    version: u32,
    value: &Value,
    load_image: &mut impl FnMut(usize) -> Result<std::sync::Arc<lineto_doc::RasterImage>, Error>,
) -> Result<Element, Error> {
    let obj = value.as_object().ok_or_else(|| invalid("元素必须是对象"))?;
    let id = get_unsigned(obj, "id")?;
    let z = if obj.contains_key("z") {
        get_unsigned(obj, "z")?
    } else {
        0
    };
    let style = obj
        .get("style")
        .map(|style| read_style(version, style))
        .transpose()?
        .unwrap_or_default();
    let kind_obj = obj
        .get("kind")
        .and_then(Value::as_object)
        .ok_or_else(|| invalid("元素缺少 kind"))?;

    if kind_obj.len() != 1 {
        return Err(invalid("元素必须恰好指定一种类型"));
    }
    let locked = match obj.get("locked") {
        None => false,
        Some(Value::Bool(locked)) if version >= 4 => *locked,
        _ => return Err(invalid("locked 必须是版本 4 的布尔值")),
    };
    let kind = if let Some(page) = kind_obj.get("webpage") {
        if version < 8 {
            return Err(invalid("网页卡片需要版本 8 或更高"));
        }
        let obj = page
            .as_object()
            .ok_or_else(|| invalid("webpage 必须是对象"))?;
        let bounds = read_rect(
            obj.get("bounds")
                .ok_or_else(|| invalid("webpage 缺少 bounds"))?,
        )?;
        if !valid_webpage_bounds(bounds) {
            return Err(invalid("网页边界无效"));
        }
        let source = match (obj.get("url"), obj.get("html"), obj.get("direct")) {
            (Some(Value::Str(url)), None, direct) => {
                let direct = match direct {
                    None => false,
                    Some(Value::Bool(direct)) if version >= 9 => *direct,
                    _ => return Err(invalid("网页视图模式需要版本 9 的布尔值")),
                };
                let url = lineto_doc::webpage_url(url)
                    .filter(|url| version >= 9 || url.scheme() == "https")
                    .ok_or_else(|| invalid("网页地址无效"))?;
                WebpageSource::Url {
                    url: url.into(),
                    direct,
                }
            }
            (None, Some(Value::Str(html)), None) if version >= 9 => {
                WebpageSource::Html(html.as_str().into())
                    .normalized()
                    .ok_or_else(|| invalid("静态 HTML 内容无效"))?
            }
            _ => return Err(invalid("网页卡片必须指定网址或静态 HTML")),
        };
        ElementKind::Webpage { bounds, source }
    } else if let Some(frame) = kind_obj.get("frame") {
        if version < 7 {
            return Err(invalid("画框需要版本 7 或更高"));
        }
        let obj = frame
            .as_object()
            .ok_or_else(|| invalid("frame 必须是对象"))?;
        let bounds = read_rect(
            obj.get("bounds")
                .ok_or_else(|| invalid("frame 缺少 bounds"))?,
        )?;
        if bounds.width() <= 0.0
            || bounds.height() <= 0.0
            || !bounds.width().is_finite()
            || !bounds.height().is_finite()
        {
            return Err(invalid("画框边界无效"));
        }
        let members = obj
            .get("members")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("frame 缺少 members 数组"))?;
        let members = members
            .iter()
            .map(|value| match value {
                Value::Number(value) => value
                    .parse()
                    .map(ElementId)
                    .map_err(|_| invalid("画框成员编号无效")),
                _ => Err(invalid("画框成员编号无效")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        ElementKind::Frame { bounds, members }
    } else if let Some(image) = kind_obj.get("image") {
        if version < 6 {
            return Err(invalid("图像需要版本 6 或更高"));
        }
        let obj = image
            .as_object()
            .ok_or_else(|| invalid("image 必须是对象"))?;
        let bounds = read_rect(
            obj.get("bounds")
                .ok_or_else(|| invalid("image 缺少 bounds"))?,
        )?;
        let data = load_image(get_unsigned(obj, "resource")?)?;
        if !lineto_doc::valid_image_bounds(bounds, &data) {
            return Err(invalid("图像边界或长宽比无效"));
        }
        ElementKind::Image { bounds, data }
    } else if let Some(stroke) = kind_obj.get("stroke") {
        if version < 4 {
            return Err(invalid("笔迹需要版本 4 或更高"));
        }
        let points = stroke
            .as_array()
            .filter(|points| points.len() <= lineto_doc::MAX_STROKE_POINTS)
            .ok_or_else(|| invalid("笔迹的点列表无效或过长"))?;
        let points = points
            .iter()
            .map(|point| {
                let coords = point
                    .as_array()
                    .ok_or_else(|| invalid("笔迹点必须包含两个坐标"))?;
                match coords.as_slice() {
                    [x, y] => match (x.as_number(), y.as_number()) {
                        (Some(x), Some(y)) => Ok(Point::new(x, y)),
                        _ => Err(invalid("笔迹点坐标无效")),
                    },
                    _ => Err(invalid("笔迹点必须包含两个坐标")),
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        if !lineto_doc::valid_stroke_points(&points) {
            return Err(invalid("笔迹点无效"));
        }
        ElementKind::Stroke { points }
    } else if let Some(shape) = kind_obj.get("shape") {
        let s = shape
            .as_object()
            .ok_or_else(|| invalid("shape 必须是对象"))?;
        ElementKind::Shape {
            kind: read_shape_kind(get_str(s, "kind")?)?,
            bounds: read_rect(
                s.get("bounds")
                    .ok_or_else(|| invalid("shape 缺少 bounds"))?,
            )?,
            text: s
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            text_runs: read_text_runs(version, s.get("text_runs"))?,
        }
    } else if let Some(text) = kind_obj.get("text") {
        let t = text.as_object().ok_or_else(|| invalid("text 必须是对象"))?;
        ElementKind::Text {
            bounds: read_rect(t.get("bounds").ok_or_else(|| invalid("text 缺少 bounds"))?)?,
            text: t
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            text_runs: read_text_runs(version, t.get("text_runs"))?,
        }
    } else if let Some(arrow) = kind_obj.get("arrow") {
        let a = arrow
            .as_object()
            .ok_or_else(|| invalid("arrow 必须是对象"))?;
        ElementKind::Arrow {
            start: read_endpoint(a.get("start").ok_or_else(|| invalid("arrow 缺少 start"))?)?,
            end: read_endpoint(a.get("end").ok_or_else(|| invalid("arrow 缺少 end"))?)?,
            label: a
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }
    } else {
        return Err(invalid("未知的元素类型"));
    };

    Ok(Element {
        id: ElementId(id),
        name: obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        kind,
        style,
        locked,
        z,
    })
}

fn read_style(version: u32, value: &Value) -> Result<Style, Error> {
    let obj = value
        .as_object()
        .ok_or_else(|| invalid("style 必须是对象"))?;
    let default = Style::default();
    Ok(Style {
        fill: read_rgba(obj.get("fill"))?.unwrap_or(default.fill),
        stroke: read_rgba(obj.get("stroke"))?.unwrap_or(default.stroke),
        text_color: read_rgba(obj.get("text_color"))?.unwrap_or(default.text_color),
        stroke_width: opt_f32(obj, "stroke_width")?.unwrap_or(default.stroke_width),
        corner_radius: opt_f32(obj, "corner_radius")?.unwrap_or(default.corner_radius),
        font_size: opt_f32(obj, "font_size")?.unwrap_or(default.font_size),
        font_family: obj
            .get("font_family")
            .map(|value| read_font(version, value))
            .transpose()?
            .unwrap_or(default.font_family),
        // 旧文件没有 weight 字段，缺失时按常规字重读入，不需要提升格式版本。
        font_weight: obj
            .get("font_weight")
            .and_then(Value::as_str)
            .map(read_weight)
            .transpose()?
            .unwrap_or(default.font_weight),
        text_align: obj
            .get("text_align")
            .and_then(Value::as_str)
            .map(read_align)
            .transpose()?
            .unwrap_or(default.text_align),
        vertical_align: match obj.get("vertical_align").and_then(Value::as_str) {
            Some("top") => VerticalAlign::Top,
            Some("bottom") => VerticalAlign::Bottom,
            Some("center") | None => VerticalAlign::Center,
            Some(other) => return Err(invalid(&format!("未知垂直对齐 {other}"))),
        },
        stroke_style: obj
            .get("stroke_style")
            .and_then(Value::as_str)
            .map(read_stroke_style)
            .transpose()?
            .unwrap_or(default.stroke_style),
        arrow_head: obj
            .get("arrow_head")
            .and_then(Value::as_str)
            .map(read_arrow_head)
            .transpose()?
            .unwrap_or(default.arrow_head),
        brush: obj
            .get("brush")
            .map(|value| read_brush(version, value))
            .transpose()?
            .unwrap_or_default(),
    })
}

fn read_brush(version: u32, value: &Value) -> Result<BrushStyle, Error> {
    if version < 5 {
        return Err(invalid("画笔样式需要版本 5"));
    }
    let obj = value
        .as_object()
        .ok_or_else(|| invalid("brush 必须是对象"))?;
    let kind = match obj.get("kind").and_then(Value::as_str) {
        Some("ballpoint") => BrushKind::Ballpoint,
        Some("fountain") => BrushKind::Fountain,
        Some("highlighter") => BrushKind::Highlighter,
        Some("crayon") => BrushKind::Crayon,
        _ => return Err(invalid("未知画笔类型")),
    };
    let fill = match obj.get("fill").and_then(Value::as_str) {
        Some("none") => BrushFill::None,
        Some("solid") => BrushFill::Solid,
        Some("hatch") => BrushFill::Hatch,
        _ => return Err(invalid("未知笔迹填充")),
    };
    let percent = |name| {
        let value = opt_f32(obj, name)?.unwrap_or(50.0);
        if !(0.0..=100.0).contains(&value) || value.fract() != 0.0 {
            return Err(invalid("画笔调节值必须是 0 到 100 的整数"));
        }
        Ok(value as u8)
    };
    Ok(BrushStyle {
        kind,
        fill,
        smoothing: percent("smoothing")?,
        pressure: percent("pressure")?,
    })
}

fn read_text_runs(version: u32, value: Option<&Value>) -> Result<Vec<TextRun>, Error> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(invalid("text_runs 必须是数组"));
    };
    let mut runs = Vec::with_capacity(items.len());
    for item in items {
        let obj = item
            .as_object()
            .ok_or_else(|| invalid("text_runs 项必须是对象"))?;
        let start = get_unsigned(obj, "start")?;
        let end = get_unsigned(obj, "end")?;
        if start >= end {
            return Err(invalid("text_runs 区间必须满足 start < end"));
        }
        let style = obj
            .get("style")
            .and_then(Value::as_object)
            .ok_or_else(|| invalid("text_runs 缺少 style"))?;
        runs.push(TextRun {
            start,
            end,
            style: TextStyle {
                font_family: style
                    .get("font_family")
                    .map(|value| read_font(version, value))
                    .transpose()?,
                font_size: opt_f32(style, "font_size")?,
                font_weight: style
                    .get("font_weight")
                    .and_then(Value::as_str)
                    .map(read_weight)
                    .transpose()?,
            },
        });
    }
    Ok(runs)
}

fn valid_webpage_bounds(bounds: Rect) -> bool {
    bounds.width().is_finite()
        && bounds.height().is_finite()
        && bounds.width() >= 32.0
        && bounds.height() >= 32.0
}

fn read_rect(value: &Value) -> Result<Rect, Error> {
    let obj = value
        .as_object()
        .ok_or_else(|| invalid("rect 必须是对象"))?;
    Ok(Rect::new(
        get_number(obj, "min_x")?,
        get_number(obj, "min_y")?,
        get_number(obj, "max_x")?,
        get_number(obj, "max_y")?,
    ))
}

fn read_endpoint(value: &Value) -> Result<ArrowEndpoint, Error> {
    let obj = value.as_object().ok_or_else(|| invalid("端点必须是对象"))?;
    if obj.contains_key("free") && (obj.contains_key("bound") || obj.contains_key("direction")) {
        return Err(invalid("端点不能同时是自由位置和绑定"));
    }
    if let Some(value) = obj.get("free") {
        let point = value
            .as_object()
            .ok_or_else(|| invalid("自由端点必须是对象"))?;
        return Ok(ArrowEndpoint::Free(Point::new(
            get_number(point, "x")?,
            get_number(point, "y")?,
        )));
    }
    if obj.contains_key("bound") {
        let target = ElementId(get_unsigned(obj, "bound")?);
        if let Some(direction) = obj.get("direction") {
            let direction = direction
                .as_object()
                .ok_or_else(|| invalid("固定端点方向必须是对象"))?;
            return Ok(ArrowEndpoint::Fixed {
                target,
                direction: Point::new(get_number(direction, "x")?, get_number(direction, "y")?),
            });
        }
        return Ok(ArrowEndpoint::Bound(target));
    }
    Err(invalid("端点缺少 free 或 bound"))
}

fn read_rgba(value: Option<&Value>) -> Result<Option<[u8; 4]>, Error> {
    let Some(value) = value else { return Ok(None) };
    let Some([r, g, b, a]) = value.as_array().map(Vec::as_slice) else {
        return Err(invalid("颜色必须有四个 RGBA 分量"));
    };
    let channel = |value: &Value| match value {
        Value::Number(n) => n
            .parse::<u8>()
            .map_err(|_| invalid("颜色分量必须是 0 到 255 的整数")),
        _ => Err(invalid("颜色分量必须是 0 到 255 的整数")),
    };
    Ok(Some([channel(r)?, channel(g)?, channel(b)?, channel(a)?]))
}

fn opt_f32(obj: &Object, key: &str) -> Result<Option<f32>, Error> {
    obj.get(key)
        .map(|_| {
            let value = get_number(obj, key)? as f32;
            if value.is_finite() {
                Ok(value)
            } else {
                Err(invalid(&format!("数值字段 {key} 超出范围")))
            }
        })
        .transpose()
}

fn get_unsigned<T: std::str::FromStr>(obj: &Object, key: &str) -> Result<T, Error> {
    if let Some(Value::Number(raw)) = obj.get(key)
        && raw.bytes().all(|digit| digit.is_ascii_digit())
        && let Ok(number) = raw.parse()
    {
        return Ok(number);
    }
    Err(invalid(&format!("字段 {key} 必须是范围内的非负整数")))
}

fn get_number(obj: &Object, key: &str) -> Result<f64, Error> {
    obj.get(key)
        .and_then(Value::as_number)
        .ok_or_else(|| invalid(&format!("缺少数值字段 {key}")))
}

fn get_str<'a>(obj: &'a Object, key: &str) -> Result<&'a str, Error> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| invalid(&format!("缺少字符串字段 {key}")))
}

fn read_shape_kind(name: &str) -> Result<ShapeKind, Error> {
    ShapeKind::ALL
        .iter()
        .copied()
        .find(|kind| kind.spec().file_key == name)
        .ok_or_else(|| invalid(&format!("未知形状 {name}")))
}

fn read_font(version: u32, value: &Value) -> Result<FontFamily, Error> {
    if version >= 3
        && let Some(object) = value.as_object()
    {
        let name = get_str(object, "name")?;
        if valid_font_name(name) {
            return Ok(FontFamily::Installed(name.into()));
        }
        return Err(invalid("无效字体家族名"));
    }
    let name = value.as_str().ok_or_else(|| invalid("无效字体标识"))?;
    Ok(match name {
        "sans" => FontFamily::Sans,
        "hei" => FontFamily::Hei,
        "song" => FontFamily::Song,
        "kai" => FontFamily::Kai,
        "fangsong" => FontFamily::FangSong,
        "lishu" => FontFamily::LiShu,
        "youyuan" => FontFamily::YouYuan,
        "stkaiti" => FontFamily::StKaiti,
        "stsong" => FontFamily::StSong,
        "stxihei" => FontFamily::StXihei,
        "dengxian" => FontFamily::DengXian,
        _ => return Err(invalid("未知旧版字体标识")),
    })
}

fn read_weight(name: &str) -> Result<FontWeight, Error> {
    match name {
        "normal" => Ok(FontWeight::Normal),
        "bold" => Ok(FontWeight::Bold),
        other => Err(invalid(&format!("未知字重 {other}"))),
    }
}

fn read_align(name: &str) -> Result<TextAlign, Error> {
    match name {
        "left" => Ok(TextAlign::Left),
        "center" => Ok(TextAlign::Center),
        "right" => Ok(TextAlign::Right),
        other => Err(invalid(&format!("未知对齐 {other}"))),
    }
}

fn read_stroke_style(name: &str) -> Result<StrokeStyle, Error> {
    match name {
        "solid" => Ok(StrokeStyle::Solid),
        "dashed" => Ok(StrokeStyle::Dashed),
        "dotted" => Ok(StrokeStyle::Dotted),
        other => Err(invalid(&format!("未知线型 {other}"))),
    }
}

fn read_arrow_head(name: &str) -> Result<ArrowHead, Error> {
    match name {
        "none" => Ok(ArrowHead::None),
        "end" => Ok(ArrowHead::End),
        "both" => Ok(ArrowHead::Both),
        other => Err(invalid(&format!("未知箭头头型 {other}"))),
    }
}

fn invalid(msg: &str) -> Error {
    Error::Invalid(msg.to_owned())
}

// ---------------------------------------------------------------- 极简 JSON

#[cfg(test)]
// 测试里失败就该立刻中断，允许 expect/panic；生产代码仍然禁止。
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;

    #[test]
    fn stable_shape_keys_match_existing_files() {
        for (kind, key) in [
            (ShapeKind::Rect, "rect"),
            (ShapeKind::RoundedRect, "rounded_rect"),
            (ShapeKind::Diamond, "diamond"),
            (ShapeKind::Ellipse, "ellipse"),
            (ShapeKind::Circle, "circle"),
            (ShapeKind::Terminator, "terminator"),
        ] {
            assert_eq!(shape_name(kind), key);
            assert_eq!(read_shape_kind(key).ok(), Some(kind));
        }
        assert!(read_shape_kind("unknown_shape").is_err());
    }

    fn sample() -> Document {
        let mut doc = Document::new();
        let id = doc.alloc_id();
        doc.add(Element {
            id,
            name: String::new(),
            kind: ElementKind::Shape {
                kind: ShapeKind::Diamond,
                bounds: Rect::new(10.0, 20.0, 150.0, 140.0),
                text: "开始 \"引号\"\n第二行".into(),
                text_runs: Vec::new(),
            },
            style: Style::default(),
            locked: false,
            z: 3,
        });
        doc
    }

    #[test]
    fn image_resources_round_trip_portrait_jpeg_and_landscape_png()
    -> Result<(), Box<dyn std::error::Error>> {
        use std::io::Cursor;
        let mut doc = Document::new();
        for (width, height, format) in [
            (120, 60, image::ImageFormat::Png),
            (60, 120, image::ImageFormat::Jpeg),
        ] {
            let raster = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
                width,
                height,
                image::Rgb([21, 120, 205]),
            ));
            let mut encoded = Cursor::new(Vec::new());
            raster.write_to(&mut encoded, format)?;
            let path =
                std::env::temp_dir().join(format!("lineto-image-{}-{width}", std::process::id()));
            std::fs::write(&path, encoded.get_ref())?;
            let data = crate::raster::open(&path)?;
            assert_eq!(data.size(), [width, height]);
            std::fs::remove_file(path)?;
            for x in [20.0, 180.0] {
                let id = doc.alloc_id();
                doc.add(Element {
                    id,
                    name: "图像".into(),
                    kind: ElementKind::Image {
                        bounds: Rect::new(x, 0.0, x + f64::from(width), f64::from(height)),
                        data: data.clone(),
                    },
                    style: Style::default(),
                    locked: false,
                    z: 0,
                });
            }
        }
        let serialized = to_string(&doc)?;
        assert_eq!(serialized.matches("data:image/").count(), 2);
        let round_trip = from_str(&serialized)?;
        assert_eq!(doc.elements().len(), round_trip.elements().len());
        for (original, reopened) in doc.elements().iter().zip(round_trip.elements().iter()) {
            assert_eq!(original, reopened);
        }
        let mut decoded = round_trip
            .elements()
            .iter()
            .filter_map(|element| match &element.kind {
                ElementKind::Image { data, .. } => Some(data),
                _ => None,
            });
        let first = decoded.next().ok_or("缺少第一份资源")?;
        let copy = decoded.next().ok_or("缺少重复引用")?;
        assert!(std::sync::Arc::ptr_eq(first, copy));
        assert!(from_str(&serialized.replacen("\"resource\":0", "\"resource\":99", 1)).is_err());
        Ok(())
    }

    #[test]
    fn round_trip_preserves_elements_and_style() {
        let mut doc = sample();
        let first = doc.elements().iter().next().expect("示例").id;
        let last = doc.elements().len() - 1;
        doc.elements_mut().move_to(first, last);
        doc.elements_mut()
            .get_mut(first)
            .expect("示例")
            .style
            .vertical_align = VerticalAlign::Top;
        let text = to_string(&doc).expect("写出");
        let back = from_str(&text).expect("读回");
        let a: Vec<_> = doc.elements().iter().cloned().collect();
        let b: Vec<_> = back.elements().iter().cloned().collect();
        assert_eq!(a, b);
    }

    #[test]
    fn arrow_bindings_survive_round_trip() {
        let mut doc = Document::new();
        let a = doc.alloc_id();
        let b = doc.alloc_id();
        doc.add(Element {
            id: a,
            name: String::new(),
            kind: ElementKind::Shape {
                kind: ShapeKind::Rect,
                bounds: Rect::new(0.0, 0.0, 80.0, 40.0),
                text: String::new(),
                text_runs: Vec::new(),
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        doc.add(Element {
            id: b,
            name: String::new(),
            kind: ElementKind::Shape {
                kind: ShapeKind::Ellipse,
                bounds: Rect::new(200.0, 0.0, 280.0, 40.0),
                text: String::new(),
                text_runs: Vec::new(),
            },
            style: Style::default(),
            locked: false,
            z: 1,
        });
        let arrow_id = doc.alloc_id();
        doc.add(Element {
            id: arrow_id,
            name: String::new(),
            kind: ElementKind::Arrow {
                start: ArrowEndpoint::Bound(a),
                end: ArrowEndpoint::Bound(b),
                label: String::new(),
            },
            style: Style::default(),
            locked: false,
            z: 2,
        });
        let text = to_string(&doc).expect("写出");
        let back = from_str(&text).expect("读回");
        let arrow = back
            .elements()
            .iter()
            .find(|e| matches!(e.kind, ElementKind::Arrow { .. }))
            .expect("箭头存在");
        match &arrow.kind {
            ElementKind::Arrow { start, end, .. } => {
                assert_eq!(*start, ArrowEndpoint::Bound(a));
                assert_eq!(*end, ArrowEndpoint::Bound(b));
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn ids_do_not_collide_after_load() {
        let mut doc = sample();
        let element = doc.elements().iter().next().cloned().expect("示例元素");
        let ids = [9007199254740992, 9007199254740993, u64::MAX];
        for id in ids {
            doc.add(Element {
                id: ElementId(id),
                ..element.clone()
            });
        }
        let text = to_string(&doc).expect("写出");
        let mut back = from_str(&text).expect("读回");
        assert_eq!(back.elements().len(), doc.elements().len());
        for id in ids {
            assert_eq!(
                back.elements().get(ElementId(id)),
                doc.elements().get(ElementId(id))
            );
        }
        let new_id = back.alloc_id();
        let existing: Vec<_> = back.elements().iter().map(|e| e.id).collect();
        assert!(!existing.contains(&new_id), "新编号不能复用文件里的标识");
        let duplicate = text.replace("9007199254740993", "9007199254740992");
        assert!(from_str(&duplicate).is_err());
    }

    #[test]
    fn rejects_newer_version() {
        let text = format!("{{\"version\":{},\"elements\":[]}}", FORMAT_VERSION + 1);
        assert!(matches!(from_str(&text), Err(Error::UnsupportedVersion(_))));
    }

    #[test]
    fn named_font_round_trip_preserves_element_and_inline_names() -> Result<(), Error> {
        let mut doc = Document::new();
        let id = doc.alloc_id();
        let family = FontFamily::Installed("示例字体 \"A\"".into());
        let mut element = Element {
            id,
            name: String::new(),
            kind: ElementKind::Text {
                bounds: Rect::new(0.0, 0.0, 100.0, 30.0),
                text: "样例".into(),
                text_runs: vec![TextRun {
                    start: 0,
                    end: 1,
                    style: TextStyle {
                        font_family: Some(FontFamily::Installed("song".into())),
                        ..Default::default()
                    },
                }],
            },
            style: Style {
                font_family: family,
                vertical_align: VerticalAlign::Bottom,
                ..Style::default()
            },
            locked: false,
            z: 0,
        };
        doc.add(element.clone());
        let text = to_string(&doc)?;
        assert!(text.contains("\"version\": 3"));
        assert_eq!(from_str(&text)?.elements().get(id), Some(&element));
        for version in [1, 2] {
            assert!(
                from_str(&text.replace("\"version\": 3", &format!("\"version\": {version}")))
                    .is_err()
            );
        }
        element.style.font_family = FontFamily::Sans;
        let mut inline_only = Document::new();
        inline_only.add(element.clone());
        let text = to_string(&inline_only)?;
        assert!(text.contains("\"version\": 3"));
        assert_eq!(from_str(&text)?.elements().get(id), Some(&element));
        assert!(from_str(&text.replace("\"name\":\"song\"", "\"name\":\" \"")).is_err());
        Ok(())
    }

    #[test]
    fn escapes_and_unicode_round_trip() {
        let mut doc = Document::new();
        let id = doc.alloc_id();
        doc.add(Element {
            id,
            name: String::new(),
            kind: ElementKind::Text {
                bounds: Rect::new(0.0, 0.0, 100.0, 30.0),
                text: "反斜杠 \\ 制表\t 中文 🎨".into(),
                text_runs: Vec::new(),
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        let text = to_string(&doc).expect("写出");
        let back = from_str(&text).expect("读回");
        match &back.elements().iter().next().expect("元素").kind {
            ElementKind::Text { text, .. } => {
                assert_eq!(text, "反斜杠 \\ 制表\t 中文 🎨");
            }
            _ => panic!("应为文本"),
        }
    }

    #[test]
    fn invalid_input_is_rejected_not_panicking() {
        for bad in [
            "",
            "{",
            "[]",
            "{\"version\":1}",
            "{\"version\":1,\"elements\":{}}",
            "{\"version\":1,\"elements\":[]} trailing",
            "{\"version\":1.5,\"elements\":[]}",
            "{\"version\":4294967296,\"elements\":[]}",
            "{\"version\":1,\"elements\":[],\"number\":1e999}",
            r#"{"version":1,"version":2,"elements":[]}"#,
            r#"{"version":1,"elements":[],"extra":"\uD800\uE000"}"#,
            "{\"version\":1,\"elements\":[],\"extra\":\"raw\ncontrol\"}",
            "{\"version\":1,\x0b\"elements\":[]}",
        ] {
            assert!(from_str(bad).is_err(), "应拒绝 {bad:?}");
        }
        let input = format!(
            r#"{{"version":1,"elements":[],"extra":{}null{}}}"#,
            "[".repeat(65),
            "]".repeat(65)
        );
        assert!(from_str(&input).is_err(), "超出嵌套上限不得构造文档");
    }

    #[test]
    fn legacy_colour_distinguishes_absent_null_and_transparency() -> Result<(), Error> {
        let fixture = |style: &str, extra: &str| {
            format!(
                r#"{{"version":4,"elements":[{{"id":5,{extra}"style":{style},"kind":{{"stroke":[[0,0],[3,0]]}}}}]}}"#
            )
        };
        let unset = from_str(&fixture("{}", ""))?;
        let explicit = from_str(&fixture(r#"{"stroke":[23,42,99,0]}"#, r#""locked":false,"#))?;
        assert_eq!(
            unset.elements().get(ElementId(5)).map(|e| e.style.stroke),
            Some(Style::default().stroke)
        );
        assert_eq!(
            explicit
                .elements()
                .get(ElementId(5))
                .map(|e| (e.style.stroke, e.locked)),
            Some(([23, 42, 99, 0], false))
        );
        for style in [
            r#"{"stroke":null}"#,
            r#"{"stroke":[23,42,99]}"#,
            r#"{"stroke":[23,42,99,256]}"#,
        ] {
            assert!(from_str(&fixture(style, "")).is_err());
        }
        assert!(from_str(&fixture("{}", r#""locked":null,"#)).is_err());
        Ok(())
    }

    #[test]
    fn legacy_image_budget_counts_unique_decoded_pixels() -> Result<(), Box<dyn std::error::Error>>
    {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let image = |pixel: [u8; 4]| -> Result<Value, Box<dyn std::error::Error>> {
            let mut data = Vec::new();
            let mut encoder = png::Encoder::new(&mut data, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&pixel)?;
            writer.finish()?;
            Ok(Value::Str(format!(
                "data:image/png;base64,{}",
                STANDARD.encode(data)
            )))
        };
        let first = image([5, 47, 81, 0])?;
        let second = image([5, 47, 81, 255])?;
        let table = [first.clone(), first, second];
        let mut images = LegacyImages::new(&table);
        images.remaining_pixels = 1;
        let first = images.get(0)?;
        assert_eq!(first.rgba(), [5, 47, 81, 0]);
        assert!(std::sync::Arc::ptr_eq(&first, &images.get(1)?));
        assert!(images.get(2).is_err());
        assert!(images.get(3).is_err());
        assert_eq!(images.cache.len(), 1);
        assert_eq!(images.remaining_pixels, 0);
        Ok(())
    }

    #[test]
    fn older_files_without_new_style_fields_still_load_with_defaults() {
        let text = r#"{
          "version": 1,
          "elements": [
            {"id":1,"z":0,"style":{"fill":[255,255,255,0],"stroke":[60,60,60,255],"text_color":[30,30,30,255],"stroke_width":1.5,"corner_radius":8,"font_size":14,"font_family":"sans","font_weight":"normal","text_align":"center"},"kind":{"shape":{"kind":"ellipse","bounds":{"min_x":0,"min_y":0,"max_x":100,"max_y":60},"text":"旧文件"}}},
            {"id":2,"z":0,"style":{"fill":[255,255,255,0],"stroke":[60,60,60,255],"text_color":[30,30,30,255],"stroke_width":1.5,"corner_radius":8,"font_size":14,"font_family":"sans","font_weight":"normal","text_align":"center"},"kind":{"arrow":{"start":{"bound":1},"end":{"free":{"x":200,"y":30}},"label":""}}}
          ]
        }"#;
        let doc = from_str(text).expect("旧文件应可读");
        let ellipse = doc
            .elements()
            .iter()
            .find(|e| matches!(e.kind, ElementKind::Shape { .. }))
            .expect("椭圆");
        assert_eq!(ellipse.style.vertical_align, VerticalAlign::Center);
        assert_eq!(ellipse.style.stroke_style, lineto_doc::StrokeStyle::Solid);
        assert_eq!(ellipse.style.arrow_head, lineto_doc::ArrowHead::End);
        assert!(ellipse.kind.text_runs().is_empty());
    }

    #[test]
    fn object_names_survive_file_round_trip() {
        let mut doc = Document::new();
        let id = doc.alloc_id();
        doc.add(Element {
            id,
            name: "矩形-1".into(),
            kind: ElementKind::Shape {
                kind: ShapeKind::Rect,
                bounds: Rect::new(0.0, 0.0, 100.0, 60.0),
                text: String::new(),
                text_runs: Vec::new(),
            },
            style: Style::default(),
            locked: false,
            z: 0,
        });
        let back = from_str(&to_string(&doc).expect("写出")).expect("读回");
        assert_eq!(
            back.elements().iter().next().map(|e| e.display_name()),
            Some("矩形-1")
        );
    }
}
