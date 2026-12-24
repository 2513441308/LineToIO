//! File encoders never read the document path or mutate the editing session.
use base64::display::Base64Display;
use lineto_geom::{Path as GeometryPath, PathCommand, Point, Rect};
use lineto_render::export::{Color, ExportScene, Mark, Options, Rgba, Viewport};
use std::{
    fmt::Write as _,
    io::{self, Write as _},
    path::Path,
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Png,
    Svg,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Svg => "svg",
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Scene(lineto_render::export::Error),
    Encoding,
    SizeLimit,
    WrongExtension,
    Io(io::Error),
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Scene(error) => error.fmt(f),
            Self::Encoding => f.write_str("无法编码导出图像"),
            Self::SizeLimit => f.write_str("导出文件超过大小上限"),
            Self::WrongExtension => f.write_str("文件扩展名与导出格式不匹配"),
            Self::Io(error) => write!(f, "无法写入导出副本：{error}"),
        }
    }
}
impl std::error::Error for Error {}
impl From<lineto_render::export::Error> for Error {
    fn from(e: lineto_render::export::Error) -> Self {
        Self::Scene(e)
    }
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<std::fmt::Error> for Error {
    fn from(_: std::fmt::Error) -> Self {
        Self::Encoding
    }
}

/// A serialized export, already validated and independent of the destination.
pub struct Encoded {
    format: Format,
    bytes: Vec<u8>,
}
impl Encoded {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
    /// Never replaces an existing target, even if another process wins the final create race.
    /// On filesystems without hard links this fails closed; it never publishes a partial file.
    pub fn save_new(&self, path: &Path) -> Result<(), Error> {
        self.validate_extension(path)?;
        let (temporary, mut file) = crate::create_save_file(path)?;
        let written = file.write_all(&self.bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = written.and_then(|()| std::fs::hard_link(&temporary, path));
        let _ = std::fs::remove_file(&temporary);
        result.map_err(Into::into)
    }
    /// Call only after confirming replacement of this exact user-selected destination.
    pub fn replace_confirmed(&self, path: &Path) -> Result<(), Error> {
        self.validate_extension(path)?;
        Ok(crate::write_atomic(path, &self.bytes)?)
    }
    fn validate_extension(&self, path: &Path) -> Result<(), Error> {
        if !path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(self.format.extension()))
        {
            return Err(Error::WrongExtension);
        }
        Ok(())
    }
}

pub fn encode(scene: &ExportScene, options: Options, format: Format) -> Result<Encoded, Error> {
    match format {
        Format::Png => encode_png(&scene.render(options)?),
        Format::Svg => {
            let view = scene.viewport(options)?;
            scene.check_svg(view)?;
            let bytes = svg(scene, view)?.into_bytes();
            Ok(Encoded { format, bytes })
        }
    }
}

/// Encode the exact pixels also used by the export preview; no second layout or raster pass.
pub fn encode_png(rgba: &Rgba) -> Result<Encoded, Error> {
    lineto_render::export::validate_pixels(rgba.size)?;
    Ok(Encoded {
        format: Format::Png,
        bytes: png(rgba.size.map(u32::from), &rgba.pixels, Some(rgba.dpi))?,
    })
}
fn png([w, h]: [u32; 2], rgba: &[u8], dpi: Option<u16>) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    if let Some(dpi) = dpi {
        if !(1..=lineto_render::export::MAX_DPI).contains(&dpi) {
            return Err(Error::SizeLimit);
        }
        let ppm = (f64::from(dpi) / 0.0254).round() as u32;
        encoder.set_pixel_dims(Some(png::PixelDimensions {
            xppu: ppm,
            yppu: ppm,
            unit: png::Unit::Meter,
        }));
    }
    let mut writer = encoder.write_header().map_err(|_| Error::Encoding)?;
    writer.write_image_data(rgba).map_err(|_| Error::Encoding)?;
    writer.finish().map_err(|_| Error::Encoding)?;
    Ok(bytes)
}

const SVG_LIMIT: usize = 128 * 1024 * 1024;
struct Svg {
    text: String,
    clips: usize,
    images: std::collections::HashMap<*const lineto_doc::RasterImage, usize>,
}
fn svg(scene: &ExportScene, view: Viewport) -> Result<String, Error> {
    let [w, h] = view.pixels;
    let inches = |px| f64::from(px) / f64::from(view.dpi);
    let mut output = Svg {
        text: String::new(),
        clips: 0,
        images: Default::default(),
    };
    write!(
        output.text,
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{}in" height="{}in" viewBox="0 0 {w} {h}">"#,
        inches(w),
        inches(h)
    )?;
    if view.background[3] != 0 {
        write!(output.text, r#"<rect width="{w}" height="{h}""#)?;
        output.color("fill", view.background)?;
        output.text.push_str("/>");
    }
    let (scale, x, y) = view.fit();
    write!(
        output.text,
        r#"<g transform="translate({x} {y}) scale({scale}) translate({} {})">"#,
        -view.area.min_x, -view.area.min_y
    )?;
    output.rect_clip(view.area)?;
    for item in scene.items_in(view.area) {
        if let Some(clip) = item.clip {
            output.rect_clip(clip)?;
        }
        for mark in &item.marks {
            output.mark(mark)?;
        }
        if item.clip.is_some() {
            output.text.push_str("</g>");
        }
    }
    output.text.push_str("</g></g></svg>");
    Ok(output.text)
}
impl Svg {
    fn color(&mut self, name: &str, [r, g, b, a]: Color) -> Result<(), Error> {
        write!(
            self.text,
            r##" {name}="#{r:02x}{g:02x}{b:02x}" {name}-opacity="{}""##,
            f64::from(a) / 255.0
        )?;
        Ok(())
    }
    fn rect_clip(&mut self, bounds: Rect) -> Result<(), Error> {
        let id = self.clips;
        self.clips += 1;
        write!(
            self.text,
            r#"<defs><clipPath id="c{id}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath></defs><g clip-path="url(#c{id})">"#,
            bounds.min_x,
            bounds.min_y,
            bounds.width(),
            bounds.height()
        )?;
        Ok(())
    }
    fn path(&mut self, path: &GeometryPath) -> Result<(), Error> {
        let xy = |p: Point| format!("{} {}", p.x, p.y);
        self.text.push_str("<path d=\"");
        for cmd in path.commands() {
            match *cmd {
                PathCommand::MoveTo(a) => write!(self.text, "M{} ", xy(a))?,
                PathCommand::LineTo(a) => write!(self.text, "L{} ", xy(a))?,
                PathCommand::QuadTo(a, b) => write!(self.text, "Q{} {} ", xy(a), xy(b))?,
                PathCommand::CubicTo(a, b, c) => {
                    write!(self.text, "C{} {} {} ", xy(a), xy(b), xy(c))?
                }
                PathCommand::Close => self.text.push_str("Z "),
            }
        }
        self.text.push('"');
        Ok(())
    }
    fn mark(&mut self, mark: &Mark) -> Result<(), Error> {
        match mark {
            Mark::Fill {
                path,
                color,
                even_odd,
            } if color[3] != 0 => {
                self.path(path)?;
                self.color("fill", *color)?;
                if *even_odd {
                    self.text.push_str(r#" fill-rule="evenodd""#);
                }
                self.text.push_str("/>");
            }
            Mark::Stroke { path, color, style } if color[3] != 0 => {
                self.path(path)?;
                self.color("stroke", *color)?;
                let cap = if style.round { "round" } else { "butt" };
                write!(
                    self.text,
                    r#" fill="none" stroke-width="{}" stroke-linecap="{cap}" stroke-linejoin="round""#,
                    style.width
                )?;
                if let Some(d) = style.dash {
                    write!(self.text, r#" stroke-dasharray="{} {}""#, d.dash, d.gap)?;
                }
                self.text.push_str("/>");
            }
            Mark::Clip {
                path,
                even_odd,
                marks,
            } => {
                let id = self.clips;
                self.clips += 1;
                write!(self.text, r#"<defs><clipPath id="c{id}">"#)?;
                self.path(path)?;
                if *even_odd {
                    self.text.push_str(r#" clip-rule="evenodd""#);
                }
                write!(
                    self.text,
                    r#"/></clipPath></defs><g clip-path="url(#c{id})">"#
                )?;
                for m in marks {
                    self.mark(m)?;
                }
                self.text.push_str("</g>");
            }
            Mark::Image { bounds: b, data } => {
                let key = Arc::as_ptr(data);
                let id = if let Some(&id) = self.images.get(&key) {
                    id
                } else {
                    let id = self.images.len();
                    let encoded = png(data.size(), data.rgba(), None)?;
                    if self
                        .text
                        .len()
                        .saturating_add(encoded.len().div_ceil(3) * 4)
                        > SVG_LIMIT
                    {
                        return Err(Error::SizeLimit);
                    }
                    write!(
                        self.text,
                        r#"<defs><image id="i{id}" width="1" height="1" preserveAspectRatio="none" xlink:href="data:image/png;base64,{}"/></defs>"#,
                        Base64Display::new(&encoded, &base64::engine::general_purpose::STANDARD)
                    )?;
                    self.images.insert(key, id);
                    id
                };
                write!(
                    self.text,
                    r##"<use xlink:href="#i{id}" transform="translate({} {}) scale({} {})"/>"##,
                    b.min_x,
                    b.min_y,
                    b.width(),
                    b.height()
                )?;
            }
            _ => {}
        }
        if self.text.len() > SVG_LIMIT {
            return Err(Error::SizeLimit);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::{
        ArrowEndpoint, BrushFill, BrushKind, Document, Element, ElementKind, FontFamily,
        FontWeight, RasterImage, ShapeKind, StrokeStyle, Style, TextRun, TextStyle, WebpageSource,
    };
    use lineto_render::{
        Scene,
        text_layout::{FontFace, FontSet},
    };

    fn mixed_document()
    -> Result<(Document, Vec<lineto_doc::ElementId>, Rect), Box<dyn std::error::Error>> {
        let mut doc = Document::new();
        let mut add = |kind, style| {
            let id = doc.alloc_id();
            doc.add(Element {
                id,
                name: "画框".into(),
                kind,
                style,
                locked: false,
                z: 0,
            });
            id
        };
        let clip = Rect::new(10.0, 35.0, 240.0, 230.0);
        let frame = add(
            ElementKind::Frame {
                bounds: clip,
                members: vec![],
            },
            Style::default(),
        );
        let shape = add(
            ElementKind::Shape {
                kind: ShapeKind::Rect,
                bounds: Rect::new(15.0, 40.0, 80.0, 85.0),
                text: String::new(),
                text_runs: vec![],
            },
            Style {
                fill: [200, 0, 0, 255],
                stroke: [0; 4],
                ..Style::default()
            },
        );
        let text = add(
            ElementKind::Text {
                bounds: Rect::new(15.0, 85.0, 125.0, 135.0),
                text: "中文 TEST\n第二行".into(),
                text_runs: vec![TextRun {
                    start: 0,
                    end: 2,
                    style: TextStyle {
                        font_weight: Some(FontWeight::Bold),
                        ..Default::default()
                    },
                }],
            },
            Style::default(),
        );
        let data = RasterImage::new(
            "https://example.invalid/not-a-real-image".into(),
            2,
            1,
            vec![15, 180, 40, 128, 15, 180, 40, 128],
        )
        .ok_or("image fixture")?;
        let image = add(
            ElementKind::Image {
                bounds: Rect::new(45.0, 45.0, 85.0, 65.0),
                data: Arc::new(data),
            },
            Style::default(),
        );
        let arrow = add(
            ElementKind::Arrow {
                start: ArrowEndpoint::Bound(shape),
                end: ArrowEndpoint::Free(Point::new(110.0, 66.0)),
                label: String::new(),
            },
            Style {
                stroke_style: StrokeStyle::Dashed,
                ..Style::default()
            },
        );
        let mut brush_ids = Vec::new();
        for (i, kind) in [
            BrushKind::Ballpoint,
            BrushKind::Fountain,
            BrushKind::Highlighter,
            BrushKind::Crayon,
        ]
        .into_iter()
        .enumerate()
        {
            let x = 20.0 + i as f64 * 51.0;
            let mut points = vec![
                Point::new(x, 145.0),
                Point::new(x + 38.0, 154.0),
                Point::new(x + 26.0, 180.0),
            ];
            let mut style = Style {
                stroke: [20, 40, 160, 128],
                fill: [170, 40, 140, 150],
                stroke_width: 6.0,
                ..Style::default()
            };
            style.brush.kind = kind;
            if kind == BrushKind::Crayon {
                points.push(points[0]);
                style.brush.fill = BrushFill::Hatch;
            }
            brush_ids.push(add(ElementKind::Stroke { points }, style));
        }
        let webpage = add(
            ElementKind::Webpage {
                bounds: Rect::new(138.0, 85.0, 264.0, 133.0),
                source: WebpageSource::Html(
                    "<script src='https://example.invalid/private'></script>".into(),
                ),
            },
            Style::default(),
        );
        doc.elements_mut().set_frame_owner(webpage, Some(frame));
        let mut expected = vec![frame, shape, text, image, arrow];
        expected.extend(brush_ids);
        expected.push(webpage);
        Ok((doc, expected, clip))
    }

    #[test]
    fn production_export_encodes_one_mixed_scene_with_alpha_clipping_and_print_scale()
    -> Result<(), Box<dyn std::error::Error>> {
        let (doc, expected, clip) = mixed_document()?;
        let font = |bytes: &'static [u8], weight| FontFace {
            family: FontFamily::Sans,
            weight,
            bytes: Arc::from(bytes),
            index: 0,
        };
        let fonts = FontSet::new([
            font(
                include_bytes!("../../../assets/fonts/NotoSansSC-Regular.otf"),
                FontWeight::Normal,
            ),
            font(
                include_bytes!("../../../assets/fonts/NotoSansSC-Bold.otf"),
                FontWeight::Bold,
            ),
        ])
        .map_err(|e| format!("{e:?}"))?;
        let formal = Scene::from_document(&doc);
        let scene = ExportScene::prepare(&formal, Some(&fonts), |_| true)?;
        assert_eq!(
            scene.items().iter().map(|i| i.id).collect::<Vec<_>>(),
            expected
        );
        assert_eq!(scene.items().last().and_then(|i| i.clip), Some(clip));
        let options = Options {
            crop: Some(Rect::new(0.0, 0.0, 288.0, 240.0)),
            pixels: Some([288, 240]),
            dpi: 144,
            ..Options::default()
        };
        let preview = scene.render(options)?;
        let bitmap = encode_png(&preview)?;
        let decoded = image::load_from_memory_with_format(bitmap.bytes(), image::ImageFormat::Png)?
            .into_rgba8();
        assert_eq!(decoded.as_raw(), &preview.pixels);
        let ppm = png::Decoder::new(std::io::Cursor::new(bitmap.bytes()))
            .read_info()?
            .info()
            .pixel_dims
            .ok_or("missing print metadata")?;
        assert_eq!(
            (ppm.xppu, ppm.yppu, ppm.unit),
            (5669, 5669, png::Unit::Meter)
        );
        assert_eq!(decoded.get_pixel(0, 0).0, [0; 4]);
        assert_eq!(decoded.get_pixel(25, 50).0, [200, 0, 0, 255]);
        let overlay = decoded.get_pixel(55, 52).0;
        assert!(
            (92..=111).contains(&overlay[0])
                && (84..=95).contains(&overlay[1])
                && overlay[3] == 255,
            "{overlay:?}"
        );
        assert_eq!(decoded.get_pixel(250, 100).0, [0; 4]);
        assert_eq!(decoded.get_pixel(231, 128).0, [246, 248, 252, 255]);
        assert!((20..120).any(|x| (90..132).any(|y| decoded.get_pixel(x, y).0[3] != 0)));
        let svg = encode(&scene, options, Format::Svg)?;
        let markup = std::str::from_utf8(svg.bytes())?;
        for wanted in [
            "width=\"2in\"",
            "viewBox=\"0 0 288 240\"",
            "stroke-dasharray=\"8 5\"",
            "data:image/png;base64,",
            "clip-rule=\"evenodd\"",
            "<path",
            "<clipPath",
        ] {
            assert!(markup.contains(wanted), "{wanted}");
        }
        for disallowed in ["example.invalid", "<script", "<text", "<foreignObject"] {
            assert!(!markup.contains(disallowed));
        }
        let restricted = ExportScene::prepare(&formal, Some(&fonts), |_| false)?;
        assert!(matches!(
            encode(&restricted, options, Format::Svg),
            Err(Error::Scene(
                lineto_render::export::Error::OutlineNotPermitted(_)
            ))
        ));
        assert_eq!(restricted.render(options)?, preview);
        assert!(matches!(
            scene.viewport(Options {
                pixels: Some([8192, 8192]),
                ..options
            }),
            Err(lineto_render::export::Error::SizeLimit)
        ));
        if std::env::var_os("LINETO_WRITE_EXPORT_FIXTURE").is_some() {
            bitmap.replace_confirmed(&std::env::temp_dir().join("b5-formal-fixture.png"))?;
            svg.replace_confirmed(&std::env::temp_dir().join("b5-formal-fixture.svg"))?;
        }
        Ok(())
    }

    #[test]
    fn export_write_does_not_replace_without_consent_or_leave_partial_files()
    -> Result<(), Box<dyn std::error::Error>> {
        let payload = encode_png(&Rgba {
            size: [1, 1],
            pixels: vec![90, 20, 10, 128],
            dpi: 300,
        })?;
        let root = std::env::temp_dir().join(format!("b5-export-write-{}", std::process::id()));
        std::fs::create_dir(&root)?;
        let target = root.join("copy.png");
        payload.save_new(&target)?;
        assert_eq!(std::fs::read(&target)?, payload.bytes());
        std::fs::write(&target, b"keep this copy")?;
        assert!(payload.save_new(&target).is_err());
        assert_eq!(std::fs::read(&target)?, b"keep this copy");
        let blocked = root.join("folder.png");
        std::fs::create_dir(&blocked)?;
        std::fs::write(blocked.join("marker"), b"keep this folder")?;
        assert!(payload.replace_confirmed(&blocked).is_err());
        assert_eq!(std::fs::read(blocked.join("marker"))?, b"keep this folder");
        assert!(payload.save_new(&root.join("missing/target.png")).is_err());
        assert!(matches!(
            payload.replace_confirmed(&root.join("source.lto")),
            Err(Error::WrongExtension)
        ));
        assert_eq!(std::fs::read_dir(&root)?.count(), 2);
        payload.replace_confirmed(&target)?;
        assert_eq!(std::fs::read(&target)?, payload.bytes());
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }
}
