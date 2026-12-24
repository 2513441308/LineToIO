//! Optional, headless horizontal OpenType layout. Coordinates are document units, y down.
//! No system discovery, file IO, device DPI, egui, or font substitution outside the supplied set.

use crate::{ResolvedTextSpan, resolve_text_spans};
use harfrust::{BufferFlags, Direction, Script, ShapeOptions, ShaperData, UnicodeBuffer, script};
use lineto_doc::{FontFamily, FontWeight, Style, TextAlign, TextRun, VerticalAlign};
use lineto_geom::{Path, PathCommand, Point, Rect};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{
    FontRef, GlyphId, MetadataProvider,
    instance::{LocationRef, Size},
};
use std::{ops::Range, sync::Arc};
use unicode_bidi::ParagraphBidiInfo;
use unicode_segmentation::UnicodeSegmentation;

/// Slot in the immutable `FontSet` used for this layout. Not a document font identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceId(usize);

pub struct FontFace {
    pub family: FontFamily,
    pub weight: FontWeight,
    pub bytes: Arc<[u8]>,
    pub index: u32,
}

struct Face {
    source: FontFace,
    shaper: ShaperData,
}

/// The caller supplies only ready faces, in fallback priority order. A matching family/weight
/// takes priority over that order, followed by another weight of the same family. Capture
/// this set with each layout; it is never mutated.
pub struct FontSet(Vec<Face>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    NoFaces,
    InvalidFace(usize),
    InvalidRequest,
    TextTooLong,
    InvalidGlyphOutline,
}

impl FontSet {
    pub fn new(faces: impl IntoIterator<Item = FontFace>) -> Result<Self, LayoutError> {
        let mut ready = Vec::new();
        for (index, source) in faces.into_iter().enumerate() {
            let font = FontRef::from_index(&source.bytes, source.index)
                .map_err(|_| LayoutError::InvalidFace(index))?;
            if font
                .metrics(Size::unscaled(), LocationRef::default())
                .units_per_em
                == 0
            {
                return Err(LayoutError::InvalidFace(index));
            }
            ready.push(Face {
                shaper: ShaperData::new(&font),
                source,
            });
        }
        if ready.is_empty() {
            return Err(LayoutError::NoFaces);
        }
        Ok(Self(ready))
    }

    pub fn face(&self, id: FaceId) -> Option<&FontFace> {
        self.0.get(id.0).map(|f| &f.source)
    }

    /// Outline in layout coordinates for exactly the concrete face, size and ID drawn by layout.
    /// No outline is returned for spaces, or glyphs that have only a bitmap/color representation.
    pub fn glyph_outline(&self, glyph: &PositionedGlyph) -> Result<Option<Path>, LayoutError> {
        let source = self
            .face(glyph.face)
            .ok_or(LayoutError::InvalidGlyphOutline)?;
        let font = FontRef::from_index(&source.bytes, source.index)
            .map_err(|_| LayoutError::InvalidGlyphOutline)?;
        let Some(outline) = font.outline_glyphs().get(GlyphId::new(glyph.id)) else {
            return Ok(None);
        };
        let mut pen = Pen {
            origin: glyph.origin,
            commands: Vec::new(),
        };
        outline
            .draw(
                DrawSettings::unhinted(Size::new(glyph.size), LocationRef::default()),
                &mut pen,
            )
            .map_err(|_| LayoutError::InvalidGlyphOutline)?;
        if pen.commands.is_empty() {
            return Ok(None);
        }
        Path::new(pen.commands)
            .map(Some)
            .map_err(|_| LayoutError::InvalidGlyphOutline)
    }
}

struct Pen {
    origin: Point,
    commands: Vec<PathCommand>,
}
impl Pen {
    fn point(&self, x: f32, y: f32) -> Point {
        Point::new(self.origin.x + f64::from(x), self.origin.y - f64::from(y))
    }
}
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.commands.push(PathCommand::MoveTo(self.point(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.commands.push(PathCommand::LineTo(self.point(x, y)));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.commands
            .push(PathCommand::QuadTo(self.point(a, b), self.point(x, y)));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.commands.push(PathCommand::CubicTo(
            self.point(a, b),
            self.point(c, d),
            self.point(x, y),
        ));
    }
    fn close(&mut self) {
        self.commands.push(PathCommand::Close);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextDirection {
    #[default]
    Auto,
    LeftToRight,
    RightToLeft,
}

pub struct LayoutRequest<'a> {
    pub text: &'a str,
    pub runs: &'a [TextRun],
    pub style: &'a Style,
    pub direction: TextDirection,
    /// Width of the alignment box (positive, finite); `None` uses the longest line.
    pub width: Option<f64>,
    /// Minimum line box height; larger font metrics are not clipped.
    pub line_height: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PositionedGlyph {
    pub face: FaceId,
    pub id: u32,
    pub size: f32,
    /// Baseline position including the shaping offset; y increases down the page.
    pub origin: Point,
    pub ink_bounds: Option<Rect>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextCluster {
    pub bytes: Range<usize>,
    pub scalars: Range<usize>,
    pub glyphs: Range<usize>,
    pub x: Range<f64>,
    pub right_to_left: bool,
    pub face: FaceId,
    /// Requested family not loaded, alternate weight chosen, or coverage fallback used.
    pub fallback: bool,
    /// Shaped output includes `.notdef` (glyph ID 0).
    pub missing: bool,
    stops: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    pub bytes: Range<usize>,
    pub scalars: Range<usize>,
    /// Hard break (if any); omitted from the glyphs and logical line span.
    pub hard_break: Range<usize>,
    pub bounds: Rect,
    pub baseline: f64,
    pub glyphs: Vec<PositionedGlyph>,
    /// Visual left-to-right order; each cluster carries logical indices independently.
    pub clusters: Vec<TextCluster>,
    carets: Vec<CaretPosition>,
}

/// At a soft line break or bidi boundary, the same scalar can have two visual carets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Affinity {
    Upstream,
    Downstream,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextCaret {
    pub scalar: usize,
    pub affinity: Affinity,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct CaretPosition {
    caret: TextCaret,
    x: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLayout {
    pub lines: Vec<TextLine>,
    pub width: f64,
    pub height: f64,
    /// Union of scaled font glyph bounds (not hinted/rasterized pixel bounds).
    pub ink_bounds: Option<Rect>,
}

impl TextLayout {
    /// Alignment in a local y-down content rectangle; deliberately permits overflow.
    pub fn origin_in(&self, content: Rect, vertical: VerticalAlign) -> Point {
        let gap = content.height() - self.height;
        let y = match vertical {
            VerticalAlign::Top => 0.0,
            VerticalAlign::Center => gap * 0.5,
            VerticalAlign::Bottom => gap,
        };
        Point::new(content.min_x, content.min_y + y)
    }

    /// Return the exact stop when available. Inside a combining sequence, snap to the
    /// preceding/following grapheme edge according to affinity.
    pub fn caret_rect(&self, caret: TextCaret) -> Option<Rect> {
        let matching_lines = self.lines.iter().filter(|line| {
            line.scalars.start <= caret.scalar && caret.scalar <= line.hard_break.end
        });
        let mut fallback = None;
        for line in matching_lines {
            for p in &line.carets {
                let rect = Rect::new(p.x, line.bounds.min_y, p.x, line.bounds.max_y);
                if p.caret == caret {
                    return Some(rect);
                }
                if p.caret.scalar == caret.scalar {
                    fallback = Some((0, rect));
                }
                let distance = match caret.affinity {
                    Affinity::Upstream => caret.scalar.checked_sub(p.caret.scalar),
                    Affinity::Downstream => p.caret.scalar.checked_sub(caret.scalar),
                };
                if let Some(d) = distance.filter(|&d| fallback.is_none_or(|(best, _)| d < best)) {
                    fallback = Some((d, rect));
                }
            }
        }
        fallback.map(|(_, rect)| rect)
    }

    pub fn hit_test(&self, point: Point) -> Option<TextCaret> {
        if !point.x.is_finite() || !point.y.is_finite() {
            return None;
        }
        let index = self
            .lines
            .partition_point(|line| line.bounds.max_y <= point.y)
            .min(self.lines.len().saturating_sub(1));
        let line = self.lines.get(index)?;
        // At a bidi boundary two distinct logical stops can share the same x.
        // Resolve from the cluster the pointer is inside, not from insertion order.
        if let Some(c) = line
            .clusters
            .iter()
            .find(|c| c.x.start <= point.x && point.x < c.x.end)
        {
            let fraction = (point.x - c.x.start) / (c.x.end - c.x.start);
            let logical = if c.right_to_left {
                1.0 - fraction
            } else {
                fraction
            };
            let i = (logical * (c.stops.len() - 1) as f64).round() as usize;
            return Some(c.caret_at(i));
        }
        line.carets
            .iter()
            .min_by(|a, b| (a.x - point.x).abs().total_cmp(&(b.x - point.x).abs()))
            .map(|p| p.caret)
    }

    /// One rectangle per selected visual cluster (bidi selections need not be contiguous).
    /// Combining clusters are atomic; multiple graphemes in a ligature divide its advance equally.
    pub fn selection_rects(&self, scalars: Range<usize>) -> Vec<Rect> {
        if scalars.is_empty() {
            return Vec::new();
        }
        self.lines
            .iter()
            .flat_map(|line| {
                line.clusters.iter().filter_map(|c| {
                    if c.scalars.start >= scalars.end || c.scalars.end <= scalars.start {
                        return None;
                    }
                    let a = c
                        .stops
                        .partition_point(|&s| s <= scalars.start)
                        .saturating_sub(1);
                    let b = c
                        .stops
                        .partition_point(|&s| s < scalars.end)
                        .min(c.stops.len() - 1);
                    let (x, x2) = (c.stop_x(a), c.stop_x(b));
                    Some(Rect::new(
                        x.min(x2),
                        line.bounds.min_y,
                        x.max(x2),
                        line.bounds.max_y,
                    ))
                })
            })
            .collect()
    }
}

impl TextCluster {
    fn caret_at(&self, i: usize) -> TextCaret {
        let affinity = if i + 1 == self.stops.len() {
            Affinity::Upstream
        } else {
            Affinity::Downstream
        };
        TextCaret {
            scalar: self.stops[i],
            affinity,
        }
    }

    fn stop_x(&self, i: usize) -> f64 {
        let t = i as f64 / (self.stops.len() - 1) as f64;
        let t = if self.right_to_left { 1.0 - t } else { t };
        self.x.start + (self.x.end - self.x.start) * t
    }
}

struct Unit {
    bytes: Range<usize>,
    face: FaceId,
    size: f32,
    script: Script,
    fallback: bool,
    legal_after: bool,
}

struct Typesetter<'a> {
    fonts: &'a FontSet,
    refs: Vec<FontRef<'a>>,
    text: &'a str,
    scalar_bytes: Vec<usize>,
    spans: Vec<ResolvedTextSpan>,
    base: &'a Style,
    min_height: f64,
}

/// Shape and wrap paragraphs using provided OpenType faces. CJK soft breaks honor a basic
/// opening/closing punctuation set; whitespace/dash/ZWSP are preferred elsewhere, with
/// grapheme-only emergency breaks. This is not a complete Unicode line-break implementation.
/// A grapheme split by rich-text spans uses the style at its first scalar. Uses unhinted,
/// default variation positions; no vertical text or platform rasterization.
pub fn layout(fonts: &FontSet, request: LayoutRequest<'_>) -> Result<TextLayout, LayoutError> {
    let valid_size = |size: f64| size.is_finite() && size > 0.0 && size <= 1_000_000.0;
    if !valid_size(request.style.font_size.into())
        || !request.width.is_none_or(valid_size)
        || !request.line_height.is_none_or(valid_size)
    {
        return Err(LayoutError::InvalidRequest);
    }
    if request.text.len() > 1_048_576 || request.runs.len() > 4096 {
        return Err(LayoutError::TextTooLong);
    }
    let spans = resolve_text_spans(request.text, request.runs, request.style);
    if spans.iter().any(|s| !valid_size(s.font_size.into())) {
        return Err(LayoutError::InvalidRequest);
    }
    let t = Typesetter {
        fonts,
        text: request.text,
        base: request.style,
        min_height: request.line_height.unwrap_or(0.0),
        spans,
        scalar_bytes: request
            .text
            .char_indices()
            .map(|(i, _)| i)
            .chain([request.text.len()])
            .collect(),
        refs: fonts
            .0
            .iter()
            .enumerate()
            .map(|(i, f)| {
                FontRef::from_index(&f.source.bytes, f.source.index)
                    .map_err(|_| LayoutError::InvalidFace(i))
            })
            .collect::<Result<_, _>>()?,
    };
    let level = match request.direction {
        TextDirection::Auto => None,
        TextDirection::LeftToRight => Some(unicode_bidi::Level::ltr()),
        TextDirection::RightToLeft => Some(unicode_bidi::Level::rtl()),
    };
    let mut lines = Vec::new();
    let mut start = 0;
    for (i, part) in t.text.grapheme_indices(true).filter(|(_, g)| {
        matches!(
            *g,
            "\r" | "\n" | "\r\n" | "\u{0085}" | "\u{2028}" | "\u{2029}"
        )
    }) {
        t.paragraph(start..i, i + part.len(), level, request.width, &mut lines);
        start = i + part.len();
    }
    t.paragraph(
        start..t.text.len(),
        t.text.len(),
        level,
        request.width,
        &mut lines,
    );
    let width = request
        .width
        .unwrap_or_else(|| lines.iter().map(|l| l.bounds.width()).fold(0.0, f64::max));
    let mut y = 0.0;
    let mut ink_bounds = None;
    for line in &mut lines {
        let remaining = width - line.bounds.width();
        let x = match t.base.text_align {
            TextAlign::Left => 0.0,
            TextAlign::Center => remaining * 0.5,
            TextAlign::Right => remaining,
        };
        line.bounds = shift(line.bounds, x, y);
        for glyph in &mut line.glyphs {
            glyph.origin.x += x;
            glyph.origin.y += y;
            glyph.ink_bounds = glyph.ink_bounds.map(|b| shift(b, x, y));
            if let Some(b) = glyph.ink_bounds {
                ink_bounds = Some(ink_bounds.map_or(b, |old: Rect| old.union(b)));
            }
        }
        for cluster in &mut line.clusters {
            cluster.x.start += x;
            cluster.x.end += x;
        }
        for caret in &mut line.carets {
            caret.x += x;
        }
        line.baseline += y;
        y = line.bounds.max_y;
    }
    Ok(TextLayout {
        lines,
        width,
        height: y,
        ink_bounds,
    })
}

fn shift(r: Rect, x: f64, y: f64) -> Rect {
    Rect::new(r.min_x + x, r.min_y + y, r.max_x + x, r.max_y + y)
}

impl Typesetter<'_> {
    fn scalar(&self, byte: usize) -> usize {
        self.scalar_bytes.partition_point(|&b| b < byte)
    }

    fn face_for(&self, family: &FontFamily, weight: FontWeight, text: &str) -> (FaceId, bool) {
        let rank = |i: usize| {
            let f = &self.fonts.0[i].source;
            let family_rank = if f.family != *family {
                2
            } else {
                u8::from(f.weight != weight)
            };
            (family_rank, i)
        };
        let coverage = |i: usize| {
            let map = self.refs[i].charmap();
            text.chars()
                .filter(|&c| !invisible(c) && !map.map(c).is_some_and(|id| id.to_u32() != 0))
                .count()
        };
        // If no face covers the entire cluster, keep the cluster together in the best
        // coverage rather than replacing its base character just because a mark is absent.
        let i = (0..self.refs.len())
            .min_by_key(|&i| (coverage(i), rank(i)))
            .unwrap_or(0);
        (FaceId(i), rank(i).0 != 0)
    }

    fn units(&self, paragraph: Range<usize>) -> Vec<Unit> {
        let mut units = Vec::new();
        let mut detector = UnicodeBuffer::new();
        let mut previous_script = script::UNKNOWN;
        let mut graphemes = self.text[paragraph.clone()]
            .grapheme_indices(true)
            .peekable();
        while let Some((i, g)) = graphemes.next() {
            let start = paragraph.start + i;
            let index = self.spans.partition_point(|s| s.bytes.end <= start);
            let (family, weight, size) = self.spans.get(index).map_or(
                (
                    &self.base.font_family,
                    self.base.font_weight,
                    self.base.font_size,
                ),
                |s| (&s.font_family, s.font_weight, s.font_size),
            );
            let (face, fallback) = self.face_for(family, weight, g);
            detector.push_str(g);
            detector.guess_segment_properties();
            let mut current_script = detector.script();
            detector.clear();
            if matches!(
                current_script,
                script::COMMON | script::INHERITED | script::UNKNOWN
            ) {
                current_script = previous_script;
            } else {
                previous_script = current_script;
            }
            let last = g.chars().next_back().unwrap_or(' ');
            let next = graphemes.peek().and_then(|(_, s)| s.chars().next());
            units.push(Unit {
                bytes: start..start + g.len(),
                face,
                size,
                script: current_script,
                fallback,
                legal_after: break_after(last, next),
            });
        }
        units
    }

    fn paragraph(
        &self,
        paragraph: Range<usize>,
        break_end: usize,
        level: Option<unicode_bidi::Level>,
        width: Option<f64>,
        lines: &mut Vec<TextLine>,
    ) {
        let units = self.units(paragraph.clone());
        let start = paragraph.start;
        let bidi = ParagraphBidiInfo::new(&self.text[paragraph.clone()], level);
        if units.is_empty() {
            lines.push(self.line(start..start, break_end, start, &bidi, &[]));
            return;
        }
        let proof = self.line(paragraph.clone(), break_end, start, &bidi, &units);
        let Some(limit) = width.filter(|&w| proof.bounds.width() > w && units.len() > 1) else {
            lines.push(proof);
            return;
        };
        let mut advances = vec![0.0; units.len()];
        for c in &proof.clusters {
            let a = units.partition_point(|u| u.bytes.start < c.bytes.start);
            let b = units.partition_point(|u| u.bytes.start < c.bytes.end);
            if a < b {
                advances[a..b].fill((c.x.end - c.x.start) / (b - a) as f64);
            }
        }
        let mut a = 0;
        while a < units.len() {
            let mut estimated = 0.0;
            let mut b = a;
            let mut legal = a;
            while b < units.len() && (b == a || estimated + advances[b] <= limit) {
                estimated += advances[b];
                b += 1;
                if units[b - 1].legal_after {
                    legal = b;
                }
            }
            if b < units.len() && legal > a {
                b = legal;
            }
            loop {
                let bytes = units[a].bytes.start..units[b - 1].bytes.end;
                let hard_end = if b == units.len() {
                    break_end
                } else {
                    bytes.end
                };
                let line = self.line(bytes, hard_end, start, &bidi, &units[a..b]);
                if line.bounds.width() <= limit || b == a + 1 {
                    lines.push(line);
                    break;
                }
                let shrink = ((b - a) as f64 * limit / line.bounds.width()).floor() as usize;
                b = a + shrink.clamp(1, b - a - 1);
                if let Some(pos) = (a + 1..=b).rev().find(|&pos| units[pos - 1].legal_after) {
                    b = pos;
                }
            }
            a = b;
        }
    }

    fn line(
        &self,
        bytes: Range<usize>,
        break_end: usize,
        paragraph: usize,
        bidi: &ParagraphBidiInfo<'_>,
        units: &[Unit],
    ) -> TextLine {
        let scalars = self.scalar(bytes.start)..self.scalar(bytes.end);
        let mut line = TextLine {
            bytes: bytes.clone(),
            scalars: scalars.clone(),
            hard_break: scalars.end..self.scalar(break_end),
            bounds: Rect::default(),
            baseline: 0.0,
            glyphs: Vec::new(),
            clusters: Vec::new(),
            carets: Vec::new(),
        };
        let (mut x, mut ascent, mut below) = (0.0_f64, 0.0_f64, 0.0_f64);
        if units.is_empty() {
            let (face, _) = self.face_for(&self.base.font_family, self.base.font_weight, "");
            font_height(
                &self.refs[face.0],
                self.base.font_size,
                &mut ascent,
                &mut below,
            );
            line.carets.push(CaretPosition {
                caret: TextCaret {
                    scalar: scalars.start,
                    affinity: Affinity::Downstream,
                },
                x: 0.0,
            });
        } else {
            let local = bytes.start - paragraph..bytes.end - paragraph;
            for (run, rtl) in visual_ranges(bidi, local) {
                // Keep extended graphemes together even when their internal bidi controls
                // have a different resolved level. Assign by each grapheme's leading byte.
                let a = units.partition_point(|u| u.bytes.start < paragraph + run.start);
                let b = units.partition_point(|u| u.bytes.start < paragraph + run.end);
                let segments = units[a..b].chunk_by(|a, b| {
                    a.face == b.face
                        && a.size == b.size
                        && a.script == b.script
                        && a.fallback == b.fallback
                });
                let mut shape = |chunk: &[Unit]| {
                    let first = &chunk[0];
                    font_height(
                        &self.refs[first.face.0],
                        first.size,
                        &mut ascent,
                        &mut below,
                    );
                    self.shape(chunk, bytes.clone(), rtl, &mut x, &mut line);
                };
                if rtl {
                    segments.rev().for_each(&mut shape);
                } else {
                    segments.for_each(&mut shape);
                }
            }
        }
        let height = (ascent + below)
            .max(self.min_height)
            .max(f64::from(self.base.font_size) * 0.01);
        line.baseline = ascent + (height - ascent - below) * 0.5;
        line.bounds = Rect::new(0.0, 0.0, x, height);
        for glyph in &mut line.glyphs {
            glyph.origin.y += line.baseline;
            glyph.ink_bounds = glyph.ink_bounds.map(|b| shift(b, 0.0, line.baseline));
        }
        line
    }

    fn shape(
        &self,
        units: &[Unit],
        line_bytes: Range<usize>,
        rtl: bool,
        x: &mut f64,
        line: &mut TextLine,
    ) {
        let first = &units[0];
        let start = first.bytes.start;
        let end = units.last().map_or(first.bytes.end, |u| u.bytes.end);
        let font = &self.refs[first.face.0];
        let mut buffer = UnicodeBuffer::new();
        buffer.set_pre_context(&self.text[line_bytes.start..start]);
        buffer.set_post_context(&self.text[end..line_bytes.end]);
        for unit in units {
            for c in self.text[unit.bytes.clone()].chars() {
                buffer.add(c, (unit.bytes.start - start) as u32);
            }
        }
        buffer.set_direction(if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        if first.script != script::UNKNOWN {
            buffer.set_script(first.script);
        }
        buffer.guess_segment_properties();
        let mut flags = BufferFlags::empty();
        if start == line_bytes.start {
            flags |= BufferFlags::BEGINNING_OF_TEXT;
        }
        if end == line_bytes.end {
            flags |= BufferFlags::END_OF_TEXT;
        }
        buffer.set_flags(flags);
        let shaper = self.fonts.0[first.face.0].shaper.shaper(font).build();
        let shaped = shaper.shape(buffer, ShapeOptions::new());
        let scale = f64::from(first.size) / f64::from(shaper.units_per_em());
        let gm = font.glyph_metrics(Size::new(first.size), LocationRef::default());
        let infos = shaped.glyph_infos();
        let pos = shaped.glyph_positions();
        let mut a = 0;
        while a < infos.len() {
            let group = infos[a..]
                .iter()
                .take_while(|g| g.cluster == infos[a].cluster)
                .count();
            let b = a + group;
            let logical_start = start + infos[a].cluster as usize;
            let logical_end = if rtl {
                a.checked_sub(1).map(|i| &infos[i])
            } else {
                infos.get(b)
            }
            .map_or(end, |g| start + g.cluster as usize);
            let g_start = line.glyphs.len();
            let x_start = *x;
            let mut missing = false;
            for (g, p) in infos[a..b].iter().zip(&pos[a..b]) {
                let gx = *x + f64::from(p.x_offset) * scale;
                let gy = -f64::from(p.y_offset) * scale;
                let bounds = gm
                    .bounds(GlyphId::new(g.glyph_id))
                    .filter(|r| r.x_max > r.x_min && r.y_max > r.y_min)
                    .map(|r| {
                        Rect::new(
                            gx + f64::from(r.x_min),
                            gy - f64::from(r.y_max),
                            gx + f64::from(r.x_max),
                            gy - f64::from(r.y_min),
                        )
                    });
                missing |= g.glyph_id == 0;
                line.glyphs.push(PositionedGlyph {
                    id: g.glyph_id,
                    face: first.face,
                    size: first.size,
                    origin: Point::new(gx, gy),
                    ink_bounds: bounds,
                });
                *x += f64::from(p.x_advance) * scale;
            }
            let s = self.scalar(logical_start)..self.scalar(logical_end);
            let u = units.partition_point(|u| u.bytes.start < logical_start);
            let mut stops: Vec<_> = units[u..]
                .iter()
                .take_while(|u| u.bytes.start < logical_end)
                .map(|u| self.scalar(u.bytes.start))
                .collect();
            if stops.is_empty() {
                stops.push(s.start);
            }
            stops.push(s.end);
            let cluster = TextCluster {
                bytes: logical_start..logical_end,
                scalars: s,
                glyphs: g_start..line.glyphs.len(),
                x: x_start..*x,
                right_to_left: rtl,
                face: first.face,
                fallback: first.fallback,
                missing,
                stops,
            };
            for i in 0..cluster.stops.len() {
                line.carets.push(CaretPosition {
                    caret: cluster.caret_at(i),
                    x: cluster.stop_x(i),
                });
            }
            line.clusters.push(cluster);
            a = b;
        }
    }
}

// UAX #9 resolves embedding against the paragraph, then reorders each line. The
// library clones all levels given to `visual_runs`; supply only this line's slice,
// retaining the already-resolved context and the original paragraph base level.
fn visual_ranges(bidi: &ParagraphBidiInfo<'_>, bytes: Range<usize>) -> Vec<(Range<usize>, bool)> {
    if !bidi.has_rtl() && bidi.paragraph_level.is_ltr() {
        return vec![(bytes, false)];
    }
    let line = ParagraphBidiInfo {
        text: &bidi.text[bytes.clone()],
        original_classes: bidi.original_classes[bytes.clone()].to_vec(),
        levels: bidi.levels[bytes.clone()].to_vec(),
        paragraph_level: bidi.paragraph_level,
        is_pure_ltr: false,
    };
    let (levels, runs) = line.visual_runs(0..bytes.len());
    runs.into_iter()
        .map(|r| {
            (
                bytes.start + r.start..bytes.start + r.end,
                levels[r.start].is_rtl(),
            )
        })
        .collect()
}

fn font_height(font: &FontRef<'_>, size: f32, ascent: &mut f64, below: &mut f64) {
    let m = font.metrics(Size::new(size), LocationRef::default());
    *ascent = ascent.max(f64::from(m.ascent));
    *below = below.max(f64::from(-m.descent + m.leading));
}

fn invisible(c: char) -> bool {
    matches!(c, '\u{00ad}' | '\u{034f}' | '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
}

fn break_after(last: char, next: Option<char>) -> bool {
    const OPEN: &str = "([{〈《「『【〔〖（［｛“‘";
    const CLOSE: &str = ")]},.;:!?〉》」』】〕〗），。！？：；、］｝”’";
    let cjk = |c| matches!(c, '\u{2e80}'..='\u{a4cf}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{323af}');
    if OPEN.contains(last)
        || next
            .is_some_and(|n| CLOSE.contains(n) || matches!(n, '\u{00a0}' | '\u{202f}' | '\u{2060}'))
    {
        return false;
    }
    (last.is_whitespace() && !matches!(last, '\u{00a0}' | '\u{202f}'))
        || matches!(last, '-' | '\u{2010}' | '\u{200b}')
        || cjk(last)
        || next.is_some_and(cjk)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lineto_doc::TextStyle;

    fn fixed() -> Result<FontSet, LayoutError> {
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
    }

    #[test]
    fn mixed_styles_faces_clusters_wrap_and_ink_are_reproducible() -> Result<(), LayoutError> {
        let fonts = fixed()?;
        let style = Style {
            font_family: FontFamily::Installed("Inter".into()),
            font_size: 20.0,
            text_align: TextAlign::Right,
            ..Style::default()
        };
        let runs = [TextRun {
            start: 2,
            end: 8,
            style: TextStyle {
                font_size: Some(24.0),
                font_weight: Some(FontWeight::Bold),
                ..TextStyle::default()
            },
        }];
        let text = "中 e\u{301} ffi 字\u{10ffff}\r\nAV 中\n";
        let req = || LayoutRequest {
            text,
            runs: &runs,
            style: &style,
            direction: TextDirection::Auto,
            width: Some(67.0),
            line_height: Some(28.0),
        };
        let got = layout(&fonts, req())?;
        assert_eq!(got, layout(&fonts, req())?);
        let ink = got.ink_bounds.ok_or(LayoutError::InvalidGlyphOutline)?;
        assert!(ink.width() > 0.0 && ink.height() > 0.0);
        assert!(got.lines.len() > 3);
        let mut covered = Vec::new();
        for line in &got.lines {
            assert_eq!(line.bounds.max_x, 67.0);
            assert!(line.bounds.height() >= 28.0);
            assert!(line.bounds.min_y < line.baseline && line.baseline < line.bounds.max_y);
            for cluster in &line.clusters {
                assert_eq!(
                    text[cluster.bytes.clone()].chars().count(),
                    cluster.scalars.len()
                );
                covered.extend(cluster.scalars.clone());
            }
            covered.extend(line.hard_break.clone());
        }
        covered.sort_unstable();
        assert_eq!(covered, (0..text.chars().count()).collect::<Vec<_>>());
        assert_eq!(
            got.lines.last().map(|l| l.scalars.clone()),
            Some(text.chars().count()..text.chars().count())
        );
        let first = &got.lines[0].clusters[0];
        assert_eq!(&text[first.bytes.clone()], "中");
        assert!(first.fallback && !first.missing);
        assert_eq!(
            fonts.face(first.face).map(|f| &f.family),
            Some(&FontFamily::Installed("Noto Sans SC".into()))
        );
        let clusters: Vec<_> = got.lines.iter().flat_map(|l| l.clusters.iter()).collect();
        let combined = clusters
            .iter()
            .find(|c| c.scalars == (2..4))
            .ok_or(LayoutError::InvalidRequest)?;
        assert_eq!(
            fonts.face(combined.face).map(|f| f.weight),
            Some(FontWeight::Bold)
        );
        let serif = FontSet::new([FontFace {
            family: style.font_family.clone(),
            weight: FontWeight::Normal,
            bytes: Arc::from(&include_bytes!("../../../assets/fonts/SourceSerif4-Regular.ttf")[..]),
            index: 0,
        }])?;
        let ligature = layout(
            &serif,
            LayoutRequest {
                text: "ffi",
                runs: &[],
                style: &style,
                direction: TextDirection::Auto,
                width: None,
                line_height: None,
            },
        )?;
        let c = &ligature.lines[0].clusters[0];
        assert_eq!(c.scalars, 0..3);
        assert_eq!(c.glyphs.len(), 1);
        assert_eq!(ligature.selection_rects(1..2).len(), 1);
        assert!(
            clusters
                .iter()
                .any(|c| c.missing && &text[c.bytes.clone()] == "\u{10ffff}")
        );
        assert_eq!(got.selection_rects(3..4), got.selection_rects(2..4));
        let left = got.caret_rect(TextCaret {
            scalar: 3,
            affinity: Affinity::Upstream,
        });
        let right = got.caret_rect(TextCaret {
            scalar: 3,
            affinity: Affinity::Downstream,
        });
        assert_ne!(left, right);
        for g in got
            .lines
            .iter()
            .flat_map(|l| &l.glyphs)
            .filter(|g| g.ink_bounds.is_some())
        {
            assert!(ink.contains_rect(g.ink_bounds.ok_or(LayoutError::InvalidGlyphOutline)?));
            assert!(fonts.glyph_outline(g)?.is_some());
        }
        Ok(())
    }

    #[test]
    fn bidi_visual_order_does_not_reverse_number_runs_and_preserves_logical_indices()
    -> Result<(), LayoutError> {
        let fonts = fixed()?;
        let style = Style {
            font_family: FontFamily::Installed("Missing face".into()),
            ..Style::default()
        };
        // Unicode ordering must work even when the supplied faces do not cover the script.
        let text = "A سلام 12 Z";
        let got = layout(
            &fonts,
            LayoutRequest {
                text,
                runs: &[],
                style: &style,
                direction: TextDirection::Auto,
                width: None,
                line_height: None,
            },
        )?;
        let line = &got.lines[0];
        let visual: String = line
            .clusters
            .iter()
            .map(|c| &text[c.bytes.clone()])
            .collect();
        assert_eq!(visual, "A 12 مالس Z");
        assert!(line.clusters.iter().all(|c| c.fallback));
        let a = got.caret_rect(TextCaret {
            scalar: 2,
            affinity: Affinity::Upstream,
        });
        let b = got.caret_rect(TextCaret {
            scalar: 2,
            affinity: Affinity::Downstream,
        });
        assert_ne!(a, b, "same logical index gets two visual locations");
        let nums: Vec<_> = line
            .clusters
            .iter()
            .filter(|c| c.scalars.start == 7 || c.scalars.start == 8)
            .collect();
        assert_eq!(
            nums.iter().map(|c| c.scalars.start).collect::<Vec<_>>(),
            [7, 8]
        );
        for c in nums {
            assert_eq!(
                got.hit_test(Point::new(
                    c.x.start * 0.9 + c.x.end * 0.1,
                    line.bounds.center().y
                ))
                .map(|p| p.scalar),
                Some(c.scalars.start)
            );
        }
        let explicit = layout(
            &fonts,
            LayoutRequest {
                text: "abc 12",
                runs: &[],
                style: &style,
                direction: TextDirection::RightToLeft,
                width: None,
                line_height: None,
            },
        )?;
        assert_eq!(
            explicit.lines[0]
                .clusters
                .iter()
                .map(|c| c.scalars.start)
                .collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 5]
        );
        Ok(())
    }

    #[test]
    fn line_slices_match_full_paragraph_reordering() {
        for text in [
            "abc def",
            "A سلام 12 Z",
            "בא (12) abc  שלום",
            "A\u{2067}با 12\u{2069} Z",
        ] {
            for level in [None, Some(unicode_bidi::Level::rtl())] {
                let bidi = ParagraphBidiInfo::new(text, level);
                let edges: Vec<_> = text
                    .char_indices()
                    .map(|(i, _)| i)
                    .chain([text.len()])
                    .collect();
                for (i, &a) in edges.iter().enumerate() {
                    for &b in &edges[i + 1..] {
                        let (levels, runs) = bidi.visual_runs(a..b);
                        let expected: Vec<_> = runs
                            .into_iter()
                            .map(|r| {
                                let rtl = levels[r.start].is_rtl();
                                (r, rtl)
                            })
                            .collect();
                        assert_eq!(
                            visual_ranges(&bidi, a..b),
                            expected,
                            "{text:?} {level:?} {a}..{b}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn one_grapheme_can_overflow_without_a_loop_and_invalid_inputs_are_rejected()
    -> Result<(), LayoutError> {
        let fonts = fixed()?;
        let style = Style::default();
        let req = |w| LayoutRequest {
            text: "中文",
            runs: &[],
            style: &style,
            direction: TextDirection::Auto,
            width: Some(w),
            line_height: None,
        };
        assert_eq!(
            layout(&fonts, req(f64::INFINITY)),
            Err(LayoutError::InvalidRequest)
        );
        let narrow = layout(&fonts, req(0.01))?;
        assert_eq!(narrow.lines.len(), 2);
        assert!(narrow.lines.iter().all(|l| l.bounds.width() > narrow.width));
        assert!(matches!(FontSet::new([]), Err(LayoutError::NoFaces)));
        Ok(())
    }
}
