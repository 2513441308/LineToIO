//! Headless composition for export. Raster and vector consumers use the same ordered marks.
//! The normal desktop editor keeps its own text backend and interaction overlays.

mod brush;
mod raster;
pub use raster::Rgba;

use crate::text_layout::{self, FaceId, FontSet, LayoutError, LayoutRequest, TextDirection};
use crate::{
    DisplayItem, Scene, SceneGeometry, ShapeGeometry, arrow_dash, arrow_head, arrow_stroke_width,
};
use lineto_doc::{ArrowHead, ElementId, RasterImage, Style, TextAlign, TextRun, VerticalAlign};
use lineto_geom::{Path, PathCommand, PathError, Point, Rect, Transform};
use std::sync::Arc;

pub type Color = [u8; 4];
const MAX_COORD: f64 = 1.0e8;
const MAX_COMMANDS: usize = 1_000_000;
const MAX_MARKS: usize = 100_000;
pub const MAX_SIDE: u16 = 8192;
pub const MAX_PIXELS: u32 = 16 * 1024 * 1024;
pub const MAX_DPI: u16 = 2400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Explicit crop in document units; `None` includes the visible ink and labels.
    pub crop: Option<Rect>,
    /// Exact pixel dimensions. If absent, document units are CSS points at 96 DPI.
    /// Crops are fitted proportionally and centered, never stretched.
    pub pixels: Option<[u16; 2]>,
    pub dpi: u16,
    pub background: Color,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            crop: None,
            pixels: None,
            dpi: 96,
            background: [0; 4],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub area: Rect,
    pub pixels: [u16; 2],
    pub dpi: u16,
    pub background: Color,
}

#[derive(Debug, PartialEq)]
pub enum Error {
    Empty,
    InvalidGeometry,
    SizeLimit,
    ComplexityLimit,
    MissingGlyph(ElementId),
    UnsupportedGlyph(ElementId),
    FontLayout(ElementId, LayoutError),
    OutlineNotPermitted(ElementId),
    UnsupportedBrush(ElementId),
    UnsupportedImage,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("没有可导出的可见图元"),
            Self::InvalidGeometry => f.write_str("导出范围或图元坐标无效"),
            Self::SizeLimit => f.write_str("导出尺寸或 DPI 超出上限"),
            Self::ComplexityLimit => f.write_str("图形或笔迹太复杂，请缩小导出范围或简化文档"),
            Self::MissingGlyph(id) => {
                write!(f, "对象 {} 的文字有缺字，请加载覆盖所需字符的字体", id.0)
            }
            Self::UnsupportedGlyph(id) => write!(f, "对象 {} 含不支持的字形效果", id.0),
            Self::FontLayout(id, _) => write!(f, "对象 {} 的文字无法排版", id.0),
            Self::OutlineNotPermitted(id) => write!(
                f,
                "对象 {} 使用的字面未获 SVG 轮廓化许可，请选 PNG 或换用已授权字体",
                id.0
            ),
            Self::UnsupportedBrush(id) => write!(f, "对象 {} 含无法导出的笔刷效果", id.0),
            Self::UnsupportedImage => f.write_str("图像尺寸超出离屏渲染器上限"),
        }
    }
}
impl std::error::Error for Error {}
impl From<PathError> for Error {
    fn from(_: PathError) -> Self {
        Self::InvalidGeometry
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub width: f64,
    pub dash: Option<crate::DashPattern>,
    pub round: bool,
}

#[derive(Debug, PartialEq)]
pub enum Mark {
    Fill {
        path: Path,
        color: Color,
        even_odd: bool,
    },
    Stroke {
        path: Path,
        color: Color,
        style: Stroke,
    },
    Image {
        bounds: Rect,
        data: Arc<RasterImage>,
    },
    /// Local clipping for inside outlines, frame titles, and hatch fills.
    Clip {
        path: Path,
        even_odd: bool,
        marks: Vec<Mark>,
    },
}

#[derive(Debug, PartialEq)]
pub struct Item {
    pub id: ElementId,
    pub clip: Option<Rect>,
    pub marks: Vec<Mark>,
    svg_outlines_permitted: bool,
    paint_bounds: Option<Rect>,
    source_bounds: Option<Rect>,
}

impl Item {
    pub fn painted_bounds(&self) -> Option<Rect> {
        self.paint_bounds
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct ExportScene {
    items: Vec<Item>,
    bounds: Option<Rect>,
    fallback_text: bool,
}

impl ExportScene {
    /// The permission callback authorizes the exact resolved face in this FontSet, not a family name.
    /// A missing/unsupported glyph errors instead of emitting an incomplete line.
    pub fn prepare(
        scene: &Scene,
        fonts: Option<&FontSet>,
        permit_outline: impl Fn(FaceId) -> bool,
    ) -> Result<Self, Error> {
        let mut result = Self::default();
        let mut budget = Budget::default();
        for (index, &id) in scene.ids().iter().enumerate() {
            let clip = scene.display().clips[index];
            if let Some(rect) = clip {
                check_rect(rect)?;
            }
            let mut item = Item {
                id,
                clip,
                marks: Vec::new(),
                svg_outlines_permitted: true,
                paint_bounds: None,
                source_bounds: None,
            };
            let context = TextContext {
                fonts,
                permit_outline: &permit_outline,
            };
            let mut text =
                |item: &mut Item, text: &str, runs: &[TextRun], style: &Style, bounds: Rect| {
                    let fallback = context.paint(item, text, runs, style, bounds)?;
                    result.fallback_text |= fallback;
                    Ok::<_, Error>(())
                };
            match &scene.display().items[index] {
                DisplayItem::Shape(shape) => {
                    let SceneGeometry::Shape(geometry) = &scene.geometry()[index] else {
                        return Err(Error::InvalidGeometry);
                    };
                    let path = geometry.path()?;
                    let width = f64::from(shape.style.stroke_width).clamp(0.5, 64.0);
                    item.marks.push(fill(path.clone(), shape.style.fill));
                    if matches!(geometry, ShapeGeometry::Rectangle { .. }) {
                        item.marks.push(Mark::Clip {
                            path: path.clone(),
                            even_odd: false,
                            marks: vec![stroke(path, shape.style.stroke, width * 2.0, None, false)],
                        });
                    } else {
                        item.marks
                            .push(stroke(path, shape.style.stroke, width, None, true));
                    }
                    text(
                        &mut item,
                        &shape.text,
                        &shape.text_runs,
                        &shape.style,
                        inset(shape.bounds, 8.0),
                    )?;
                }
                DisplayItem::Text {
                    bounds,
                    text: label,
                    text_runs,
                    style,
                    ..
                } => text(&mut item, label, text_runs, style, inset(*bounds, 8.0))?,
                DisplayItem::Arrow(arrow) => {
                    let width = arrow_stroke_width(arrow.style.stroke_width, 1.0);
                    item.marks.push(stroke(
                        poly(&arrow.route, false)?,
                        arrow.style.stroke,
                        width.into(),
                        arrow_dash(arrow.stroke_style, 1.0),
                        false,
                    ));
                    let mut head = |a, b| -> Result<(), Error> {
                        if let Some(triangle) = arrow_head(a, b, width, 1.0) {
                            item.marks
                                .push(fill(poly(&triangle, true)?, arrow.style.stroke));
                        }
                        Ok(())
                    };
                    if arrow.arrow_head != ArrowHead::None
                        && let [.., a, b] = arrow.route.as_slice()
                    {
                        head(*a, *b)?;
                    }
                    if arrow.arrow_head == ArrowHead::Both
                        && let [a, b, ..] = arrow.route.as_slice()
                    {
                        head(*b, *a)?;
                    }
                    let mid = arrow.route[arrow.route.len() / 2];
                    let label = Rect::new(mid.x - 100.0, mid.y - 36.0, mid.x + 100.0, mid.y - 4.0);
                    text(&mut item, &arrow.label, &[], &arrow.style, label)?;
                }
                DisplayItem::Stroke { style, .. } => {
                    let SceneGeometry::Brush(trace) = &scene.geometry()[index] else {
                        return Err(Error::InvalidGeometry);
                    };
                    brush::lower(id, trace, style, &mut item.marks)?;
                }
                DisplayItem::Image { bounds, data, .. } => item.marks.push(Mark::Image {
                    bounds: *bounds,
                    data: data.clone(),
                }),
                DisplayItem::Frame { bounds, name, .. } => {
                    item.marks.push(stroke(
                        rect_path(*bounds)?,
                        [55, 62, 72, 255],
                        1.0,
                        None,
                        false,
                    ));
                    let title = Rect::new(
                        bounds.min_x + 3.0,
                        bounds.min_y - 22.0,
                        bounds.max_x,
                        bounds.min_y,
                    );
                    clipped_text(&mut item, title, name, &mut text)?;
                }
                DisplayItem::Webpage { bounds, .. } => {
                    let outline = ShapeGeometry::Rectangle {
                        bounds: *bounds,
                        radius: 8.0_f64.min(bounds.width().min(bounds.height()) * 0.5),
                    }
                    .path()?;
                    item.marks.push(fill(outline.clone(), [246, 248, 252, 255]));
                    item.marks
                        .push(stroke(outline, [97, 110, 130, 255], 1.0, None, false));
                    clipped_text(
                        &mut item,
                        inset(*bounds, 8.0),
                        "网页卡片 · 静态占位",
                        &mut text,
                    )?;
                }
            }
            let bounds = budget.measure(&item.marks)?;
            item.source_bounds = bounds;
            let painted = match (bounds, clip) {
                (Some(b), Some(c)) => b.intersection(c),
                (b, None) => b,
                (None, Some(_)) => None,
            };
            item.paint_bounds = painted;
            if let Some(b) = painted {
                result.bounds = Some(result.bounds.map_or(b, |old| old.union(b)));
            }
            result.items.push(item);
            if result.items.len() > MAX_MARKS {
                return Err(Error::ComplexityLimit);
            }
        }
        Ok(result)
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }
    /// Filter prepared marks while retaining each item's inherited clipping.
    pub fn retain_items(&mut self, mut keep: impl FnMut(ElementId) -> bool) {
        self.items.retain(|item| keep(item.id));
        self.bounds = self
            .items
            .iter()
            .filter_map(Item::painted_bounds)
            .reduce(Rect::union);
    }
    pub fn has_font_fallback(&self) -> bool {
        self.fallback_text
    }
    pub fn ink_bounds(&self) -> Option<Rect> {
        self.bounds
    }
    pub fn items_in(&self, area: Rect) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(move |item| {
            item.paint_bounds
                .is_some_and(|bounds| bounds.intersects(area))
        })
    }
    pub fn check_svg(&self, viewport: Viewport) -> Result<(), Error> {
        self.items_in(viewport.area)
            .find(|item| !item.svg_outlines_permitted)
            .map_or(Ok(()), |item| Err(Error::OutlineNotPermitted(item.id)))
    }
    pub fn viewport(&self, options: Options) -> Result<Viewport, Error> {
        let area = options
            .crop
            .or_else(|| self.bounds.map(|b| expand(b, 1.0)))
            .ok_or(Error::Empty)?;
        check_rect(area)?;
        if area.width() < 0.001 || area.height() < 0.001 {
            return Err(Error::InvalidGeometry);
        }
        if !(1..=MAX_DPI).contains(&options.dpi) {
            return Err(Error::SizeLimit);
        }
        let scale = f64::from(options.dpi) / 96.0;
        let pixels = options.pixels.unwrap_or_else(|| {
            [
                (area.width() * scale).ceil() as u16,
                (area.height() * scale).ceil() as u16,
            ]
        });
        validate_pixels(pixels)?;
        let view = Viewport {
            area,
            pixels,
            dpi: options.dpi,
            background: options.background,
        };
        let (scale, _, _) = view.fit();
        // Protect the rasterizer from extremely large coordinates after fitting a tiny crop.
        let max_distance = 4_000_000.0 / scale;
        let safe = expand(area, max_distance);
        if self.items_in(area).any(|item| {
            item.source_bounds.is_some_and(|b| !safe.contains_rect(b))
                || item.clip.is_some_and(|b| !safe.contains_rect(b))
        }) {
            return Err(Error::SizeLimit);
        }
        Ok(view)
    }
    pub fn render(&self, options: Options) -> Result<Rgba, Error> {
        raster::render(self, self.viewport(options)?)
    }
}

impl Viewport {
    pub fn fit(self) -> (f64, f64, f64) {
        let [w, h] = self.pixels.map(f64::from);
        let s = (w / self.area.width()).min(h / self.area.height());
        (
            s,
            (w - self.area.width() * s) * 0.5,
            (h - self.area.height() * s) * 0.5,
        )
    }
}
pub fn validate_pixels([w, h]: [u16; 2]) -> Result<(), Error> {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || u32::from(w) * u32::from(h) > MAX_PIXELS
    {
        Err(Error::SizeLimit)
    } else {
        Ok(())
    }
}
fn check_rect(r: Rect) -> Result<(), Error> {
    if [r.min_x, r.min_y, r.max_x, r.max_y]
        .into_iter()
        .all(|x| x.abs() <= MAX_COORD)
        && r.width() >= 0.0
        && r.height() >= 0.0
    {
        Ok(())
    } else {
        Err(Error::InvalidGeometry)
    }
}
fn expand(b: Rect, n: f64) -> Rect {
    Rect::new(b.min_x - n, b.min_y - n, b.max_x + n, b.max_y + n)
}
fn inset(b: Rect, n: f64) -> Rect {
    expand(b, -n.min(b.width().min(b.height()) * 0.45))
}
fn rect_path(bounds: Rect) -> Result<Path, Error> {
    Ok(ShapeGeometry::Rectangle {
        bounds,
        radius: 0.0,
    }
    .path()?)
}
fn poly(points: &[Point], closed: bool) -> Result<Path, Error> {
    let Some((&first, rest)) = points.split_first() else {
        return Err(Error::InvalidGeometry);
    };
    if points.len() > MAX_COMMANDS {
        return Err(Error::ComplexityLimit);
    }
    let commands = std::iter::once(PathCommand::MoveTo(first))
        .chain(rest.iter().copied().map(PathCommand::LineTo))
        .chain(closed.then_some(PathCommand::Close))
        .collect();
    Ok(Path::new(commands)?)
}
fn fill(path: Path, color: Color) -> Mark {
    Mark::Fill {
        path,
        color,
        even_odd: false,
    }
}
fn stroke(
    path: Path,
    color: Color,
    width: f64,
    dash: Option<crate::DashPattern>,
    round: bool,
) -> Mark {
    Mark::Stroke {
        path,
        color,
        style: Stroke { width, dash, round },
    }
}

fn clipped_text(
    item: &mut Item,
    bounds: Rect,
    name: &str,
    text: &mut impl FnMut(&mut Item, &str, &[TextRun], &Style, Rect) -> Result<(), Error>,
) -> Result<(), Error> {
    let start = item.marks.len();
    text(
        item,
        name,
        &[],
        &Style {
            text_align: TextAlign::Left,
            vertical_align: VerticalAlign::Center,
            ..Default::default()
        },
        bounds,
    )?;
    let marks = item.marks.split_off(start);
    item.marks.push(Mark::Clip {
        path: rect_path(bounds)?,
        even_odd: false,
        marks,
    });
    Ok(())
}

struct TextContext<'a, F> {
    fonts: Option<&'a FontSet>,
    permit_outline: &'a F,
}
impl<F: Fn(FaceId) -> bool> TextContext<'_, F> {
    fn paint(
        &self,
        item: &mut Item,
        text: &str,
        runs: &[TextRun],
        style: &Style,
        bounds: Rect,
    ) -> Result<bool, Error> {
        if text.trim().is_empty() || style.text_color[3] == 0 {
            return Ok(false);
        }
        if text.len() > MAX_MARKS {
            return Err(Error::ComplexityLimit);
        }
        let fonts = self
            .fonts
            .ok_or(Error::FontLayout(item.id, LayoutError::NoFaces))?;
        let layout = text_layout::layout(
            fonts,
            LayoutRequest {
                text,
                runs,
                style,
                direction: TextDirection::Auto,
                width: Some(bounds.width().max(1.0)),
                line_height: None,
            },
        )
        .map_err(|e| Error::FontLayout(item.id, e))?;
        let offset = layout.origin_in(bounds, style.vertical_align);
        let map = Transform::translate(offset.x, offset.y);
        let mut fallback = false;
        let mut commands = 0;
        for line in layout.lines {
            for cluster in line.clusters {
                if cluster.missing {
                    return Err(Error::MissingGlyph(item.id));
                }
                fallback |= cluster.fallback;
                for glyph in &line.glyphs[cluster.glyphs] {
                    if glyph_uses_color_or_bitmap(fonts, glyph) {
                        return Err(Error::UnsupportedGlyph(item.id));
                    }
                    if let Some(path) = fonts
                        .glyph_outline(glyph)
                        .map_err(|e| Error::FontLayout(item.id, e))?
                    {
                        commands += path.commands().len();
                        if commands > MAX_COMMANDS || item.marks.len() >= MAX_MARKS {
                            return Err(Error::ComplexityLimit);
                        }
                        item.svg_outlines_permitted &= (self.permit_outline)(glyph.face);
                        item.marks
                            .push(fill(path.transformed(map)?, style.text_color));
                    } else if glyph.ink_bounds.is_some()
                        || !text[cluster.bytes.clone()].chars().all(nonprinting)
                    {
                        return Err(Error::UnsupportedGlyph(item.id));
                    }
                }
            }
        }
        Ok(fallback)
    }
}

fn glyph_uses_color_or_bitmap(fonts: &FontSet, glyph: &text_layout::PositionedGlyph) -> bool {
    use skrifa::{FontRef, GlyphId, MetadataProvider, instance::Size};
    fonts
        .face(glyph.face)
        .and_then(|source| FontRef::from_index(&source.bytes, source.index).ok())
        .is_some_and(|font| {
            let id = GlyphId::new(glyph.id);
            font.color_glyphs().get(id).is_some()
                || font
                    .bitmap_strikes()
                    .glyph_for_size(Size::new(glyph.size), id)
                    .is_some()
        })
}

fn nonprinting(ch: char) -> bool {
    ch.is_whitespace()
        || ch.is_control()
        || matches!(ch, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

#[derive(Default)]
struct Budget {
    commands: usize,
    marks: usize,
    images: std::collections::HashSet<*const RasterImage>,
    image_bytes: usize,
}
impl Budget {
    fn path(&mut self, path: &Path) -> Result<Option<Rect>, Error> {
        self.commands += path.commands().len();
        if self.commands > MAX_COMMANDS {
            return Err(Error::ComplexityLimit);
        }
        let bounds = path.bounds();
        if let Some(r) = bounds {
            check_rect(r)?;
        }
        Ok(bounds)
    }
    fn measure(&mut self, marks: &[Mark]) -> Result<Option<Rect>, Error> {
        let mut total: Option<Rect> = None;
        for mark in marks {
            self.marks += 1;
            if self.marks > MAX_MARKS {
                return Err(Error::ComplexityLimit);
            }
            let bounds = match mark {
                Mark::Fill { path, color, .. } => self.path(path)?.filter(|_| color[3] != 0),
                Mark::Stroke { path, color, style } => {
                    if !style.width.is_finite() || style.width <= 0.0 {
                        return Err(Error::InvalidGeometry);
                    }
                    let bounds = self.path(path)?.filter(|_| color[3] != 0);
                    if let (Some(b), Some(dash)) = (bounds, style.dash) {
                        // Bound dash tessellation by total segment length, not merely the path bounds.
                        let mut previous: Option<Point> = None;
                        let mut count = 0.0;
                        for command in path.commands() {
                            match *command {
                                PathCommand::MoveTo(p) => previous = Some(p),
                                PathCommand::LineTo(p) => {
                                    count += previous.map_or(0.0, |a| a.distance(p))
                                        / f64::from(dash.dash + dash.gap);
                                    previous = Some(p);
                                }
                                _ => {}
                            }
                        }
                        check_rect(b)?;
                        if count > MAX_COMMANDS as f64 {
                            return Err(Error::ComplexityLimit);
                        }
                        self.commands += count.ceil() as usize;
                        if self.commands > MAX_COMMANDS {
                            return Err(Error::ComplexityLimit);
                        }
                    }
                    bounds.map(|b| expand(b, style.width * 0.5))
                }
                Mark::Image { bounds, data } => {
                    check_rect(*bounds)?;
                    if data.size().iter().any(|side| *side > u32::from(u16::MAX)) {
                        return Err(Error::UnsupportedImage);
                    }
                    if self.images.insert(Arc::as_ptr(data)) {
                        self.image_bytes += data.rgba().len();
                        if self.image_bytes > 128 * 1024 * 1024 {
                            return Err(Error::SizeLimit);
                        }
                    }
                    Some(*bounds)
                }
                Mark::Clip { path, marks, .. } => {
                    let mask = self.path(path)?;
                    let children = self.measure(marks)?;
                    mask.zip(children).and_then(|(a, b)| a.intersection(b))
                }
            };
            if let Some(b) = bounds {
                total = Some(total.map_or(b, |a| a.union(b)));
            }
        }
        Ok(total)
    }
}
