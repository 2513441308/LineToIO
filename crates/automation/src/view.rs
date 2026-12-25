use crate::{Document, Error, Result, edit::rect, files::micros};
use lineto_doc::{ElementId, FontFamily, FontWeight};
use lineto_geom::Rect;
use lineto_io::export::{self, Format};
use lineto_render::{
    Scene,
    export::{ExportScene, Options},
    text_layout::{FontFace, FontSet},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    sync::{Arc, OnceLock},
    time::Instant,
};

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct View {
    pub scope: Scope,
    pub width: Option<u16>,
    pub height: Option<u16>,
    pub format: ImageFormat,
    pub background: Background,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Background {
    #[default]
    White,
    Document,
    Transparent,
}

impl Background {
    fn rgba(self, doc: &Document) -> [u8; 4] {
        match self {
            Self::White => [255; 4],
            Self::Document => doc.settings().background.unwrap_or([255; 4]),
            Self::Transparent => [0; 4],
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    #[default]
    All,
    Region {
        bounds: [f64; 4],
    },
    Objects {
        ids: Vec<String>,
        #[serde(default)]
        isolate: bool,
    },
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    #[default]
    Png,
    Svg,
}

pub struct Image {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    pub extension: &'static str,
    pub metadata: Value,
}

fn fonts() -> Result<&'static FontSet> {
    static FONTS: OnceLock<Option<FontSet>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            FontSet::new(
                [
                    (
                        "Inter",
                        FontWeight::Normal,
                        &include_bytes!("../../../assets/fonts/Inter-Regular.ttf")[..],
                    ),
                    (
                        "Inter",
                        FontWeight::Bold,
                        &include_bytes!("../../../assets/fonts/Inter-Bold.ttf")[..],
                    ),
                    (
                        "Noto Sans SC",
                        FontWeight::Normal,
                        &include_bytes!("../../../assets/fonts/NotoSansSC-Regular.otf")[..],
                    ),
                ]
                .map(|(family, weight, bytes)| FontFace {
                    family: FontFamily::Installed(family.into()),
                    weight,
                    bytes: Arc::from(bytes),
                    index: 0,
                }),
            )
            .ok()
        })
        .as_ref()
        .ok_or(Error::new("font_initialization_failed", "render", 7))
}

pub fn render(doc: &Document, view: View) -> Result<Image> {
    let start = Instant::now();
    tracing::info!(target: "automation", event = "render.started", stage = "prepare");
    let result = render_inner(doc, view);
    tracing::info!(target: "automation", event = "render.finished", duration_us = micros(start),
        result = if result.is_ok() {"ok"} else {"failed"},
        reason = result.as_ref().err().map(|e| e.code));
    result
}

fn render_inner(doc: &Document, view: View) -> Result<Image> {
    let scene = Scene::from_document(doc);
    let mut exported =
        ExportScene::prepare(&scene, Some(fonts()?), |_| true).map_err(render_error)?;
    tracing::info!(target: "automation", event = "scene.built", count = exported.items().len() as u64);
    let empty = exported.ink_bounds().is_none();
    let (scope, area) = crop(doc, &exported, &view.scope)?;
    if let Scope::Objects { ids, isolate: true } = &view.scope {
        exported.retain_items(|id| ids.iter().any(|selected| selected == &id.0.to_string()));
    }
    let options = Options {
        crop: Some(area),
        pixels: dimensions(view.width, view.height, area),
        dpi: 96,
        background: view.background.rgba(doc),
    };
    let viewport = exported.viewport(options).map_err(render_error)?;
    let (scale, x, y) = viewport.fit();
    let (format, mime) = match view.format {
        ImageFormat::Png => (Format::Png, "image/png"),
        ImageFormat::Svg => (Format::Svg, "image/svg+xml"),
    };
    let encoded = export::encode(&exported, options, format).map_err(|error| match error {
        export::Error::Scene(e) => render_error(e),
        _ => Error::new("image_encode_failed", "render", 5),
    })?;
    let bytes = encoded.bytes().to_vec();
    tracing::info!(target: "automation", event = "image.encoded", format = format.extension(), bytes = bytes.len() as u64);
    let mut warnings = Vec::new();
    if exported.has_font_fallback() {
        warnings.push("font_fallback");
    }
    if exported.items_in(area).any(|item| {
        doc.elements()
            .get(item.id)
            .is_some_and(|e| matches!(e.kind, lineto_doc::ElementKind::Webpage { .. }))
    }) {
        warnings.push("webpage_placeholder");
    }
    Ok(Image {
        bytes,
        mime,
        extension: format.extension(),
        metadata: json!({"scope":scope,"pixel_size":viewport.pixels,"background":options.background,
            "origin":[area.min_x-x/scale,area.min_y-y/scale],"scale":scale,"empty":empty,"warnings":warnings}),
    })
}

fn dimensions(width: Option<u16>, height: Option<u16>, area: Rect) -> Option<[u16; 2]> {
    let ratio = area.width() / area.height();
    match (width, height) {
        (Some(w), Some(h)) => Some([w, h]),
        (Some(w), None) => Some([w, (f64::from(w) / ratio).ceil() as u16]),
        (None, Some(h)) => Some([(f64::from(h) * ratio).ceil() as u16, h]),
        (None, None) => None,
    }
}

fn crop(doc: &Document, scene: &ExportScene, scope: &Scope) -> Result<(&'static str, Rect)> {
    match scope {
        Scope::All => Ok((
            "all",
            scene
                .ink_bounds()
                .map(pad)
                .unwrap_or(Rect::new(0., 0., 64., 64.)),
        )),
        Scope::Region { bounds } => Ok(("region", rect(*bounds).map_err(Error::input)?)),
        Scope::Objects { ids, .. } => {
            let mut result = None;
            for id in ids {
                let id = ElementId(id.parse().map_err(|_| Error::input("invalid_element_id"))?);
                let element = doc
                    .elements()
                    .get(id)
                    .filter(|element| doc.elements().is_visible(element))
                    .ok_or(Error::input("missing_or_hidden_element"))?;
                let bounds = scene
                    .items()
                    .iter()
                    .find(|item| item.id == id)
                    .and_then(|item| item.painted_bounds())
                    .unwrap_or_else(|| element.bounds());
                result = Some(result.map_or(bounds, |all: Rect| {
                    Rect::new(
                        all.min_x.min(bounds.min_x),
                        all.min_y.min(bounds.min_y),
                        all.max_x.max(bounds.max_x),
                        all.max_y.max(bounds.max_y),
                    )
                }));
            }
            result
                .map(|b| ("objects", pad(b)))
                .ok_or(Error::input("empty_object_selection"))
        }
    }
}

fn pad(b: Rect) -> Rect {
    Rect::new(b.min_x - 16., b.min_y - 16., b.max_x + 16., b.max_y + 16.)
}

fn render_error(error: lineto_render::export::Error) -> Error {
    use lineto_render::export::Error as E;
    Error::new(
        match error {
            E::SizeLimit | E::ComplexityLimit => "render_limit",
            E::MissingGlyph(_) | E::UnsupportedGlyph(_) => "render_missing_glyph",
            E::InvalidGeometry => "render_invalid_geometry",
            _ => "render_failed",
        },
        "render",
        5,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_defaults_and_invalid_values_follow_contract() -> std::result::Result<(), String> {
        for invalid in [
            json!("auto"),
            json!(true),
            json!(1),
            Value::Null,
            json!([0, 0, 0, 0]),
        ] {
            assert!(serde_json::from_value::<View>(json!({"background":invalid})).is_err());
        }
        let doc = Document::new();
        for args in [json!({}), json!({"background":"document"})] {
            let view: View = serde_json::from_value(args).map_err(|e| e.to_string())?;
            let image = render(&doc, view).map_err(|e| format!("{e:?}"))?;
            assert_eq!(image.metadata["background"], json!([255, 255, 255, 255]));
        }
        Ok(())
    }

    #[test]
    fn exported_background_matches_selected_mode_in_png_and_svg() -> std::result::Result<(), String>
    {
        let mut doc = Document::new();
        doc.set_settings(lineto_doc::DocumentSettings {
            background: Some([12, 34, 56, 128]),
            ..Default::default()
        })
        .map_err(|e| format!("{e:?}"))?;
        for (mode, expected) in [
            ("white", [255; 4]),
            ("document", [12, 34, 56, 128]),
            ("transparent", [0; 4]),
        ] {
            for format in ["png", "svg"] {
                let view: View = serde_json::from_value(
                    json!({"background":mode,"format":format,"width":8,"height":8}),
                )
                .map_err(|e| e.to_string())?;
                let image = render(&doc, view).map_err(|e| format!("{e:?}"))?;
                assert_eq!(image.metadata["background"], json!(expected));
                if format == "png" {
                    let decoded = lineto_io::raster::from_bytes(&image.bytes)?;
                    assert_eq!(decoded.size(), [8, 8]);
                    for pixel in decoded.rgba().chunks_exact(4) {
                        if expected[3] == 0 {
                            assert_eq!(pixel[3], 0);
                        }
                        for (&actual, expected) in pixel.iter().zip(expected) {
                            assert!(actual.abs_diff(expected) <= 2, "{mode}: {pixel:?}");
                        }
                    }
                } else {
                    let svg = String::from_utf8(image.bytes).map_err(|e| e.to_string())?;
                    if mode == "transparent" {
                        assert!(!svg.contains("fill=\"#"), "{svg}");
                    } else {
                        let color =
                            format!("#{:02x}{:02x}{:02x}", expected[0], expected[1], expected[2]);
                        assert!(svg.contains(&color), "{svg}");
                    }
                }
            }
        }
        let default = render(&doc, View::default()).map_err(|e| format!("{e:?}"))?;
        assert_eq!(default.metadata["background"], json!([255, 255, 255, 255]));
        Ok(())
    }
}
