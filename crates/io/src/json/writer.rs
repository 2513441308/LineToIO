//! Legacy JSON writer and element encodings shared with the portable manifest.
use lineto_doc::{
    ArrowEndpoint, ArrowHead, BrushFill, BrushKind, BrushStyle, Document, Element, ElementKind,
    FontFamily, FontWeight, ShapeKind, StrokeStyle, Style, TextAlign, TextRun, VerticalAlign,
    WebpageSource,
};
use lineto_geom::Rect;

use super::{
    Error, groups, invalid, syntax, valid_font_name, valid_webpage_bounds, validate_arrows,
};
use crate::FORMAT_VERSION;

// ---------------------------------------------------------------- 写出

/// 把文档写成 JSON 文本。
pub fn to_string(doc: &Document) -> Result<String, Error> {
    encode(doc, false)
}

pub(crate) fn encode_legacy(doc: &Document) -> Result<String, Error> {
    if groups::needs_v10(doc) {
        return Err(Error::UnsupportedDocumentStructure);
    }
    to_string(doc)
}

pub(crate) fn encode(doc: &Document, block: bool) -> Result<String, Error> {
    if doc.settings() != lineto_doc::DocumentSettings::default() {
        return Err(Error::UnsupportedDocumentSettings);
    }
    if doc.elements().has_extended_structure() && !(block && groups::block_structure_supported(doc))
    {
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
    validate_arrows(doc, FORMAT_VERSION).map_err(|failure| failure.error)?;
    let (image_ids, images) = collect_images(doc)?;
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
    out.push_str(if groups::needs_v10(doc) {
        "10"
    } else if let Some(version) = webpage_version {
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
            write_string(&mut out, source.source());
        }
        out.push(']');
    }
    groups::write(&mut out, doc, block)?;
    write_elements(&mut out, doc, &image_ids)?;
    out.push_str("}\n");
    syntax::check_generated(&out)?;
    Ok(out)
}

pub(super) fn write_elements(
    out: &mut String,
    doc: &Document,
    image_ids: &ImageIds<'_>,
) -> Result<(), Error> {
    out.push_str(",\n  \"elements\": [");
    for (i, element) in doc.elements().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("\n    ");
        write_element(out, element, image_ids)?;
    }
    if !doc.elements().is_empty() {
        out.push_str("\n  ");
    }
    out.push_str("]\n");
    Ok(())
}

pub(crate) type ImageIds<'a> = std::collections::HashMap<&'a str, usize>;
pub(crate) type ImageTable<'a> = Vec<&'a lineto_doc::RasterImage>;

pub(crate) fn collect_images(doc: &Document) -> Result<(ImageIds<'_>, ImageTable<'_>), Error> {
    let mut ids = ImageIds::new();
    let mut images = Vec::new();
    let mut remaining = crate::MAX_DOCUMENT_PIXELS;
    for element in doc.elements().iter() {
        if let ElementKind::Image { data, .. } = &element.kind
            && let std::collections::hash_map::Entry::Vacant(entry) = ids.entry(data.source())
        {
            remaining = remaining
                .checked_sub(data.rgba().len() / 4)
                .ok_or_else(|| invalid("文档图像总像素超过上限"))?;
            entry.insert(images.len());
            images.push(data.as_ref());
        }
    }
    Ok((ids, images))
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

pub(super) fn write_rect(out: &mut String, rect: Rect) -> Result<(), Error> {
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

pub(super) fn write_rgba(out: &mut String, rgba: [u8; 4]) {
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
pub(super) fn write_f64(out: &mut String, value: f64) -> Result<(), Error> {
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

pub(super) fn write_string(out: &mut String, text: &str) {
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

pub(super) fn shape_name(kind: ShapeKind) -> &'static str {
    kind.spec().file_key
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
