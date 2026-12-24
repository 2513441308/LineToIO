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

// ---------------------------------------------------------------- 写出

/// 把文档写成 JSON 文本。
pub fn to_string(doc: &Document) -> Result<String, Error> {
    if doc.settings() != lineto_doc::DocumentSettings::default() {
        return Err(Error::UnsupportedDocumentSettings);
    }
    if doc.elements().has_extended_structure() {
        return Err(Error::UnsupportedDocumentStructure);
    }
    let mut out = String::with_capacity(256 + doc.elements().len() * 256);
    out.push_str("{\n  \"version\": ");
    let has_fixed = doc.elements().iter().any(|e| {
        matches!(
            e.kind,
            ElementKind::Arrow {
                start: ArrowEndpoint::Fixed { .. },
                ..
            } | ElementKind::Arrow {
                end: ArrowEndpoint::Fixed { .. },
                ..
            }
        )
    });
    let has_installed_font = doc.elements().iter().any(|e| {
        matches!(e.style.font_family, FontFamily::Installed(_))
            || e.kind
                .text_runs()
                .iter()
                .any(|run| matches!(run.style.font_family, Some(FontFamily::Installed(_))))
    });
    let has_new_elements = doc
        .elements()
        .iter()
        .any(|e| e.locked || matches!(e.kind, ElementKind::Stroke { .. }));
    let has_brush_style = doc
        .elements()
        .iter()
        .any(|e| e.style.brush != BrushStyle::default());
    let mut images = Vec::new();
    let mut image_ids = std::collections::HashMap::new();
    for element in doc.elements().iter() {
        if let ElementKind::Image { data, .. } = &element.kind {
            image_ids.entry(data.source()).or_insert_with(|| {
                images.push(data.source());
                images.len() - 1
            });
        }
    }
    let has_images = !images.is_empty();
    if !doc.elements().valid_frames() {
        return Err(invalid("画框成员关系无效"));
    }
    let has_frames = doc
        .elements()
        .iter()
        .any(|e| matches!(e.kind, ElementKind::Frame { .. }));
    let webpage_version = doc
        .elements()
        .iter()
        .filter_map(|element| match &element.kind {
            ElementKind::Webpage {
                source: WebpageSource::Url { url, direct: false },
                ..
            } if lineto_doc::webpage_url(url).is_some_and(|url| url.scheme() == "https") => {
                Some("8")
            }
            ElementKind::Webpage { .. } => Some("9"),
            _ => None,
        })
        .max();
    out.push_str(if let Some(version) = webpage_version {
        version
    } else if has_frames {
        "7"
    } else if has_images {
        "6"
    } else if has_brush_style {
        "5"
    } else if has_new_elements {
        "4"
    } else if has_installed_font {
        "3"
    } else if has_fixed {
        "2"
    } else {
        "1"
    });
    if has_images {
        out.push_str(",\n  \"images\": [");
        for (index, source) in images.into_iter().enumerate() {
            if index != 0 {
                out.push(',');
            }
            write_string(&mut out, source);
        }
        out.push(']');
    }
    out.push_str(",\n  \"elements\": [");
    for (i, element) in doc.elements().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("\n    ");
        write_element(&mut out, element, &image_ids)?;
    }
    if !doc.elements().is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("]\n}\n");
    Ok(out)
}

fn write_element(
    out: &mut String,
    element: &Element,
    image_ids: &std::collections::HashMap<&str, usize>,
) -> Result<(), Error> {
    out.push_str("{\"id\":");
    out.push_str(&element.id.0.to_string());
    out.push_str(",\"name\":");
    write_string(out, &element.name);
    out.push_str(",\"z\":");
    out.push_str(&element.z.to_string());
    if element.locked {
        out.push_str(",\"locked\":true");
    }
    out.push_str(",\"style\":");
    write_style(out, &element.style)?;
    out.push_str(",\"kind\":");
    match &element.kind {
        ElementKind::Webpage { bounds, source } => {
            if source.normalized().is_none() || !valid_webpage_bounds(*bounds) {
                return Err(invalid("网页内容或边界无效"));
            }
            out.push_str("{\"webpage\":{\"bounds\":");
            write_rect(out, *bounds)?;
            match source {
                WebpageSource::Url { url, direct } => {
                    out.push_str(",\"url\":");
                    write_string(out, url);
                    if *direct {
                        out.push_str(",\"direct\":true");
                    }
                }
                WebpageSource::Html(html) => {
                    out.push_str(",\"html\":");
                    write_string(out, html);
                }
            }
            out.push_str("}}");
        }
        ElementKind::Frame { bounds, members } => {
            out.push_str("{\"frame\":{\"bounds\":");
            write_rect(out, *bounds)?;
            out.push_str(",\"members\":[");
            for (index, id) in members.iter().enumerate() {
                if index != 0 {
                    out.push(',');
                }
                out.push_str(&id.0.to_string());
            }
            out.push_str("]}}");
        }
        ElementKind::Image { bounds, data } => {
            if !lineto_doc::valid_image_bounds(*bounds, data) {
                return Err(invalid("图像边界或长宽比无效"));
            }
            out.push_str("{\"image\":{\"bounds\":");
            write_rect(out, *bounds)?;
            out.push_str(",\"resource\":");
            out.push_str(&image_ids[data.source()].to_string());
            out.push_str("}}");
        }
        ElementKind::Stroke { points } => {
            if !lineto_doc::valid_stroke_points(points) {
                return Err(invalid("笔迹点无效"));
            }
            out.push_str("{\"stroke\":[");
            for (index, point) in points.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push('[');
                write_f64(out, point.x)?;
                out.push(',');
                write_f64(out, point.y)?;
                out.push(']');
            }
            out.push_str("]}");
        }
        ElementKind::Shape {
            kind,
            bounds,
            text,
            text_runs,
        } => {
            out.push_str("{\"shape\":{\"kind\":\"");
            out.push_str(shape_name(*kind));
            out.push_str("\",\"bounds\":");
            write_rect(out, *bounds)?;
            out.push_str(",\"text\":");
            write_string(out, text);
            out.push_str(",\"text_runs\":");
            write_text_runs(out, text_runs)?;
            out.push_str("}}");
        }
        ElementKind::Text {
            bounds,
            text,
            text_runs,
        } => {
            out.push_str("{\"text\":{\"bounds\":");
            write_rect(out, *bounds)?;
            out.push_str(",\"text\":");
            write_string(out, text);
            out.push_str(",\"text_runs\":");
            write_text_runs(out, text_runs)?;
            out.push_str("}}");
        }
        ElementKind::Arrow { start, end, label } => {
            out.push_str("{\"arrow\":{\"start\":");
            write_endpoint(out, *start)?;
            out.push_str(",\"end\":");
            write_endpoint(out, *end)?;
            out.push_str(",\"label\":");
            write_string(out, label);
            out.push_str("}}");
        }
    }
    out.push('}');
    Ok(())
}

fn write_style(out: &mut String, style: &Style) -> Result<(), Error> {
    out.push_str("{\"fill\":");
    write_rgba(out, style.fill);
    out.push_str(",\"stroke\":");
    write_rgba(out, style.stroke);
    out.push_str(",\"text_color\":");
    write_rgba(out, style.text_color);
    out.push_str(",\"stroke_width\":");
    write_f64(out, f64::from(style.stroke_width))?;
    if style.brush != BrushStyle::default() {
        let brush = style.brush;
        if !brush.is_persistent() {
            return Err(invalid("笔迹样式无法保存"));
        }
        let kind = match brush.kind {
            BrushKind::Ballpoint => "ballpoint",
            BrushKind::Fountain => "fountain",
            BrushKind::Highlighter => "highlighter",
            BrushKind::Crayon => "crayon",
            BrushKind::Laser => return Err(invalid("激光轨迹不能保存为笔迹")),
        };
        let fill = match brush.fill {
            BrushFill::None => "none",
            BrushFill::Solid => "solid",
            BrushFill::Hatch => "hatch",
        };
        out.push_str(&format!(
            ",\"brush\":{{\"kind\":\"{kind}\",\"fill\":\"{fill}\",\"smoothing\":{},\"pressure\":{}}}",
            brush.smoothing, brush.pressure
        ));
    }
    out.push_str(",\"corner_radius\":");
    write_f64(out, f64::from(style.corner_radius))?;
    out.push_str(",\"font_size\":");
    write_f64(out, f64::from(style.font_size))?;
    out.push_str(",\"font_family\":");
    write_font(out, &style.font_family)?;
    out.push_str(",\"font_weight\":\"");
    out.push_str(weight_name(style.font_weight));
    out.push_str("\",\"text_align\":\"");
    out.push_str(align_name(style.text_align));
    if style.vertical_align != VerticalAlign::Center {
        out.push_str("\",\"vertical_align\":\"");
        out.push_str(match style.vertical_align {
            VerticalAlign::Top => "top",
            VerticalAlign::Center => "center",
            VerticalAlign::Bottom => "bottom",
        });
    }
    out.push_str("\",\"stroke_style\":\"");
    out.push_str(stroke_style_name(style.stroke_style));
    out.push_str("\",\"arrow_head\":\"");
    out.push_str(arrow_head_name(style.arrow_head));
    out.push_str("\"}");
    Ok(())
}

fn write_text_runs(out: &mut String, runs: &[TextRun]) -> Result<(), Error> {
    out.push('[');
    for (i, run) in runs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"start\":");
        out.push_str(&run.start.to_string());
        out.push_str(",\"end\":");
        out.push_str(&run.end.to_string());
        out.push_str(",\"style\":{");
        let mut first = true;
        if let Some(family) = &run.style.font_family {
            out.push_str("\"font_family\":");
            write_font(out, family)?;
            first = false;
        }
        if let Some(size) = run.style.font_size {
            if !first {
                out.push(',');
            }
            out.push_str("\"font_size\":");
            write_f64(out, f64::from(size))?;
            first = false;
        }
        if let Some(weight) = run.style.font_weight {
            if !first {
                out.push(',');
            }
            out.push_str("\"font_weight\":\"");
            out.push_str(weight_name(weight));
            out.push('"');
        }
        out.push_str("}}");
    }
    out.push(']');
    Ok(())
}

fn write_rect(out: &mut String, rect: Rect) -> Result<(), Error> {
    out.push_str("{\"min_x\":");
    write_f64(out, rect.min_x)?;
    out.push_str(",\"min_y\":");
    write_f64(out, rect.min_y)?;
    out.push_str(",\"max_x\":");
    write_f64(out, rect.max_x)?;
    out.push_str(",\"max_y\":");
    write_f64(out, rect.max_y)?;
    out.push('}');
    Ok(())
}

fn write_endpoint(out: &mut String, endpoint: ArrowEndpoint) -> Result<(), Error> {
    match endpoint {
        ArrowEndpoint::Free(p) => {
            out.push_str("{\"free\":{\"x\":");
            write_f64(out, p.x)?;
            out.push_str(",\"y\":");
            write_f64(out, p.y)?;
            out.push_str("}}");
        }
        ArrowEndpoint::Bound(id) => {
            out.push_str("{\"bound\":");
            out.push_str(&id.0.to_string());
            out.push('}');
        }
        ArrowEndpoint::Fixed { target, direction } => {
            out.push_str("{\"bound\":");
            out.push_str(&target.0.to_string());
            out.push_str(",\"direction\":{\"x\":");
            write_f64(out, direction.x)?;
            out.push_str(",\"y\":");
            write_f64(out, direction.y)?;
            out.push_str("}}");
        }
    }
    Ok(())
}

fn write_rgba(out: &mut String, rgba: [u8; 4]) {
    out.push('[');
    for (i, v) in rgba.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&v.to_string());
    }
    out.push(']');
}

/// 浮点写出：整数值不带小数点，其余用最短可往返表示。
fn write_f64(out: &mut String, value: f64) -> Result<(), Error> {
    if !value.is_finite() {
        return Err(invalid("数值必须是有限数"));
    }
    if value == value.trunc() && value.abs() < 1e15 {
        out.push_str(&(value as i64).to_string());
    } else {
        out.push_str(&format!("{value}"));
    }
    Ok(())
}

fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn shape_name(kind: ShapeKind) -> &'static str {
    kind.spec().file_key
}

pub(crate) fn valid_font_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name.trim() == name
        && !name.chars().any(char::is_control)
}

fn write_font(out: &mut String, family: &FontFamily) -> Result<(), Error> {
    let legacy = match family {
        FontFamily::Installed(name) => {
            if !valid_font_name(name) {
                return Err(invalid("无效字体家族名"));
            }
            // Explicitly distinguish real family names from reserved legacy IDs.
            out.push_str("{\"name\":");
            write_string(out, name);
            out.push('}');
            return Ok(());
        }
        FontFamily::Sans => "sans",
        FontFamily::Hei => "hei",
        FontFamily::Song => "song",
        FontFamily::Kai => "kai",
        FontFamily::FangSong => "fangsong",
        FontFamily::LiShu => "lishu",
        FontFamily::YouYuan => "youyuan",
        FontFamily::StKaiti => "stkaiti",
        FontFamily::StSong => "stsong",
        FontFamily::StXihei => "stxihei",
        FontFamily::DengXian => "dengxian",
    };
    write_string(out, legacy);
    Ok(())
}

fn weight_name(weight: FontWeight) -> &'static str {
    match weight {
        FontWeight::Normal => "normal",
        FontWeight::Bold => "bold",
    }
}

fn align_name(align: TextAlign) -> &'static str {
    match align {
        TextAlign::Left => "left",
        TextAlign::Center => "center",
        TextAlign::Right => "right",
    }
}

fn stroke_style_name(style: StrokeStyle) -> &'static str {
    match style {
        StrokeStyle::Solid => "solid",
        StrokeStyle::Dashed => "dashed",
        StrokeStyle::Dotted => "dotted",
    }
}

fn arrow_head_name(head: ArrowHead) -> &'static str {
    match head {
        ArrowHead::None => "none",
        ArrowHead::End => "end",
        ArrowHead::Both => "both",
    }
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
    let mut parser = Parser::new(text);
    let value = parser
        .parse_value()
        .map_err(|error| fail(FailureKind::Syntax, error))?;
    parser.skip_ws();
    if parser.peek().is_some() {
        return Err(fail(FailureKind::Syntax, invalid("文档结束后还有多余内容")));
    }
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
    let mut image_cache = std::collections::HashMap::new();
    let mut doc = Document::new();
    for item in elements {
        let element = read_element(version, item, images, &mut image_cache)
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
    Ok(doc)
}

fn read_element<'a>(
    version: u32,
    value: &Value,
    images: &'a [Value],
    image_cache: &mut std::collections::HashMap<&'a str, std::sync::Arc<lineto_doc::RasterImage>>,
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
        let resource: usize = get_unsigned(obj, "resource")?;
        let source = images
            .get(resource)
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("找不到图像资源"))?;
        let data = match image_cache.entry(source) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.get().clone(),
            std::collections::hash_map::Entry::Vacant(entry) => entry
                .insert(crate::raster::from_source(source).map_err(|error| invalid(&error))?)
                .clone(),
        };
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
        fill: read_rgba(obj.get("fill")).unwrap_or(default.fill),
        stroke: read_rgba(obj.get("stroke")).unwrap_or(default.stroke),
        text_color: read_rgba(obj.get("text_color")).unwrap_or(default.text_color),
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
    if let Some(point) = obj.get("free").and_then(Value::as_object) {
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

fn read_rgba(value: Option<&Value>) -> Option<[u8; 4]> {
    let arr = value?.as_array()?;
    let mut out = [0u8; 4];
    for (i, item) in arr.iter().take(4).enumerate() {
        out[i] = item.as_number()? as u8;
    }
    Some(out)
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

fn is_json_number(text: &str) -> bool {
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let integer = unsigned.split(['.', 'e', 'E']).next().unwrap_or_default();
    !integer.is_empty()
        && (integer.len() == 1 || !integer.starts_with('0'))
        && integer.bytes().all(|b| b.is_ascii_digit())
        && !unsigned.contains(".e")
        && !unsigned.contains(".E")
        && !unsigned.ends_with('.')
}

type Object = std::collections::BTreeMap<String, Value>;

/// 只覆盖本格式所需的 JSON 子集：对象、数组、字符串、数字、布尔、null。
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Null,
    Bool(bool),
    Number(String),
    Str(String),
    Array(Vec<Value>),
    Object(Object),
}

impl Value {
    fn as_object(&self) -> Option<&Object> {
        match self {
            Value::Object(o) => Some(o),
            _ => None,
        }
    }
    fn as_array(&self) -> Option<&Vec<Value>> {
        match self {
            Value::Array(a) => Some(a),
            _ => None,
        }
    }
    fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }
    fn as_number(&self) -> Option<f64> {
        match self {
            Value::Number(n) => n.parse::<f64>().ok().filter(|n| n.is_finite()),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Parser {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn parse_value(&mut self) -> Result<Value, Error> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => Ok(Value::Str(self.parse_string()?)),
            Some(b't') => self.parse_literal("true", Value::Bool(true)),
            Some(b'f') => self.parse_literal("false", Value::Bool(false)),
            Some(b'n') => self.parse_literal("null", Value::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.parse_number(),
            Some(c) => Err(invalid(&format!("意外的字符 {}", c as char))),
            None => Err(invalid("意外的结尾")),
        }
    }

    fn parse_object(&mut self) -> Result<Value, Error> {
        self.expect(b'{')?;
        let mut map = Object::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Value::Object(map));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(b':')?;
            let value = self.parse_value()?;
            map.insert(key, value);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Value::Object(map));
                }
                _ => return Err(invalid("对象缺少 , 或 }")),
            }
        }
    }

    fn parse_array(&mut self) -> Result<Value, Error> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Value::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Value::Array(items));
                }
                _ => return Err(invalid("数组缺少 , 或 ]")),
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, Error> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return Err(invalid("字符串未闭合")),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let esc = self.peek().ok_or_else(|| invalid("转义未完成"))?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            // 代理对：高代理后紧跟 \u 低代理才组成一个字符。
                            if (0xD800..0xDC00).contains(&code)
                                && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                            {
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                let combined = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                                out.push(
                                    char::from_u32(combined)
                                        .ok_or_else(|| invalid("非法代理对"))?,
                                );
                            } else {
                                out.push(char::from_u32(code).ok_or_else(|| invalid("非法转义"))?);
                            }
                        }
                        other => {
                            return Err(invalid(&format!("未知转义 \\{}", other as char)));
                        }
                    }
                }
                Some(_) => {
                    let start = self.pos;
                    while let Some(c) = self.peek() {
                        if c == b'"' || c == b'\\' {
                            break;
                        }
                        self.pos += 1;
                    }
                    // 输入来自已通过 UTF-8 校验的 &str，这段字节一定是合法边界。
                    out.push_str(
                        std::str::from_utf8(&self.bytes[start..self.pos])
                            .map_err(|_| invalid("字符串含非法 UTF-8"))?,
                    );
                }
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u32, Error> {
        if self.pos + 4 > self.bytes.len() {
            return Err(invalid("\\u 转义不完整"));
        }
        let mut value = 0u32;
        for i in 0..4 {
            let c = self.bytes[self.pos + i];
            let digit = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => return Err(invalid("\\u 含非十六进制字符")),
            };
            value = value * 16 + u32::from(digit);
        }
        self.pos += 4;
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<Value, Error> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == b'.' || c == b'e' || c == b'E' || c == b'+' || c == b'-' {
                self.pos += 1;
            } else {
                break;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| invalid("数字含非法字节"))?;
        if !is_json_number(text) || !text.parse::<f64>().is_ok_and(f64::is_finite) {
            return Err(invalid(&format!("非法数字 {text}")));
        }
        Ok(Value::Number(text.into()))
    }

    fn parse_literal(&mut self, word: &str, value: Value) -> Result<Value, Error> {
        if self.bytes[self.pos..].starts_with(word.as_bytes()) {
            self.pos += word.len();
            Ok(value)
        } else {
            Err(invalid(&format!("期望 {word}")))
        }
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_ascii_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), Error> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(invalid(&format!("期望 {}", byte as char)))
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
}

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
        ] {
            assert!(from_str(bad).is_err(), "应拒绝 {bad:?}");
        }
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
