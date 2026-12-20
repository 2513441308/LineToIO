//! 测试用文字墨迹栅格化。
//!
//! 从 epaint 的 TextShape 与字体图集直接生成物理像素墨迹掩码，用来区分
//! Advance（布局步进）、Glyph bounds（字形外框）和 Ink bounds（实际墨迹），
//! 并检测相邻字/相邻行墨迹重叠及编辑态与成品态的像素一致性。

use egui::epaint::{ClippedShape, ColorImage};
use egui::{Context, Pos2, Rect, Vec2};
use std::collections::BTreeMap;
use std::io::Write;

#[derive(Clone)]
pub(crate) struct GlyphMask {
    pub row: usize,
    pub col: usize,
    pub chr: char,
    /// 掩码左上角对应的缓冲像素坐标。
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    pub alpha: Vec<u8>,
}

impl GlyphMask {
    fn expand_to(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let nx0 = self.x.min(x0);
        let ny0 = self.y.min(y0);
        let nx1 = (self.x + self.w as i32).max(x1);
        let ny1 = (self.y + self.h as i32).max(y1);
        if nx0 == self.x
            && ny0 == self.y
            && nx1 == self.x + self.w as i32
            && ny1 == self.y + self.h as i32
        {
            return;
        }
        let nw = (nx1 - nx0) as usize;
        let nh = (ny1 - ny0) as usize;
        let mut next = vec![0u8; nw * nh];
        let dx = (self.x - nx0) as usize;
        let dy = (self.y - ny0) as usize;
        for row in 0..self.h {
            let src = row * self.w;
            let dst = (row + dy) * nw + dx;
            next[dst..dst + self.w].copy_from_slice(&self.alpha[src..src + self.w]);
        }
        self.x = nx0;
        self.y = ny0;
        self.w = nw;
        self.h = nh;
        self.alpha = next;
    }

    fn write(&mut self, sx: i32, sy: i32, alpha: u8) {
        if alpha == 0 {
            return;
        }
        let lx = (sx - self.x) as usize;
        let ly = (sy - self.y) as usize;
        let idx = ly * self.w + lx;
        if alpha > self.alpha[idx] {
            self.alpha[idx] = alpha;
        }
    }

    pub(crate) fn ink_pixels(&self, threshold: u8) -> usize {
        self.alpha.iter().filter(|&&a| a >= threshold).count()
    }

    pub(crate) fn ink_bbox(&self, threshold: u8) -> Option<(i32, i32, i32, i32)> {
        let mut bounds: Option<(i32, i32, i32, i32)> = None;
        for row in 0..self.h {
            for col in 0..self.w {
                if self.alpha[row * self.w + col] >= threshold {
                    let px = self.x + col as i32;
                    let py = self.y + row as i32;
                    bounds = Some(match bounds {
                        Some((x0, y0, x1, y1)) => (x0.min(px), y0.min(py), x1.max(px), y1.max(py)),
                        None => (px, py, px, py),
                    });
                }
            }
        }
        bounds
    }
}

pub(crate) struct InkRender {
    pub width: usize,
    pub height: usize,
    pub ppp: f32,
    pub origin_px: (i32, i32),
    pub glyphs: Vec<GlyphMask>,
    pub combined: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct OverlapStats {
    /// 双方覆盖率都达到 strong 阈值的像素数：实际墨迹覆盖。
    pub strong: usize,
    /// 双方都有可见墨迹（>= weak）的像素数：包含边缘接触。
    pub weak: usize,
}

/// 栅格化所有文字形状；同一字符被多次叠画（粗体偏移）时合并为同一字符掩码。
pub(crate) fn rasterize(ctx: &Context, shapes: &[ClippedShape], area: Rect, ppp: f32) -> InkRender {
    let atlas: ColorImage = ctx.fonts(|fonts| fonts.image());
    let atlas_w = atlas.size[0];
    let origin_x = (area.min.x * ppp).round() as i32;
    let origin_y = (area.min.y * ppp).round() as i32;
    let width = (area.width() * ppp).round().max(1.0) as usize;
    let height = (area.height() * ppp).round().max(1.0) as usize;
    let mut glyphs: BTreeMap<(usize, usize, char), GlyphMask> = BTreeMap::new();

    for clipped in shapes {
        let egui::Shape::Text(text) = &clipped.shape else {
            continue;
        };
        let clip_x0 = (clipped.clip_rect.min.x * ppp).floor() as i32;
        let clip_y0 = (clipped.clip_rect.min.y * ppp).floor() as i32;
        let clip_x1 = (clipped.clip_rect.max.x * ppp).ceil() as i32;
        let clip_y1 = (clipped.clip_rect.max.y * ppp).ceil() as i32;
        let shape_x = (text.pos.x * ppp).round() as i32;
        let shape_y = (text.pos.y * ppp).round() as i32;
        for (row_idx, placed) in text.galley.rows.iter().enumerate() {
            let row_x = (placed.pos.x * ppp).round() as i32;
            let row_y = (placed.pos.y * ppp).round() as i32;
            for (col_idx, glyph) in placed.row.glyphs.iter().enumerate() {
                let uv = glyph.uv_rect;
                if uv.is_nothing() {
                    continue;
                }
                let glyph_x = ((glyph.pos.x + uv.offset.x) * ppp).round() as i32;
                let glyph_y = ((glyph.pos.y + uv.offset.y) * ppp).round() as i32;
                let x0 = shape_x + row_x + glyph_x;
                let y0 = shape_y + row_y + glyph_y;
                let w = (uv.max[0] - uv.min[0]) as usize;
                let h = (uv.max[1] - uv.min[1]) as usize;
                let key = (row_idx, col_idx, glyph.chr);
                let mask = glyphs.entry(key).or_insert_with(|| GlyphMask {
                    row: row_idx,
                    col: col_idx,
                    chr: glyph.chr,
                    x: x0,
                    y: y0,
                    w,
                    h,
                    alpha: vec![0u8; w * h],
                });
                mask.expand_to(x0, y0, x0 + w as i32, y0 + h as i32);
                let bx0 = x0.max(clip_x0).max(origin_x);
                let by0 = y0.max(clip_y0).max(origin_y);
                let bx1 = (x0 + w as i32).min(clip_x1).min(origin_x + width as i32);
                let by1 = (y0 + h as i32).min(clip_y1).min(origin_y + height as i32);
                for sy in by0..by1 {
                    let ty = uv.min[1] as i32 + (sy - y0);
                    for sx in bx0..bx1 {
                        let tx = uv.min[0] as i32 + (sx - x0);
                        if tx < 0 || ty < 0 || tx >= atlas_w as i32 || ty >= atlas.size[1] as i32 {
                            continue;
                        }
                        let alpha = atlas.pixels[ty as usize * atlas_w + tx as usize].a();
                        mask.write(sx, sy, alpha);
                    }
                }
            }
        }
    }

    let glyphs: Vec<GlyphMask> = glyphs.into_values().collect();
    let mut combined = vec![0u8; width * height];
    for mask in &glyphs {
        for row in 0..mask.h {
            let sy = mask.y + row as i32;
            if sy < origin_y || sy >= origin_y + height as i32 {
                continue;
            }
            for col in 0..mask.w {
                let sx = mask.x + col as i32;
                if sx < origin_x || sx >= origin_x + width as i32 {
                    continue;
                }
                let a = mask.alpha[row * mask.w + col];
                let idx = (sy - origin_y) as usize * width + (sx - origin_x) as usize;
                if a > combined[idx] {
                    combined[idx] = a;
                }
            }
        }
    }

    InkRender {
        width,
        height,
        ppp,
        origin_px: (origin_x, origin_y),
        glyphs,
        combined,
    }
}

impl InkRender {
    pub(crate) fn ink_pixels(&self, threshold: u8) -> usize {
        self.combined.iter().filter(|&&a| a >= threshold).count()
    }

    pub(crate) fn ink_mass(&self) -> u64 {
        self.combined.iter().map(|&a| a as u64).sum()
    }

    pub(crate) fn ink_bbox(&self, threshold: u8) -> Option<(i32, i32, i32, i32)> {
        let mut bounds: Option<(i32, i32, i32, i32)> = None;
        for y in 0..self.height {
            for x in 0..self.width {
                if self.combined[y * self.width + x] >= threshold {
                    let px = self.origin_px.0 + x as i32;
                    let py = self.origin_px.1 + y as i32;
                    bounds = Some(match bounds {
                        Some((x0, y0, x1, y1)) => (x0.min(px), y0.min(py), x1.max(px), y1.max(py)),
                        None => (px, py, px, py),
                    });
                }
            }
        }
        bounds
    }

    fn pair_overlap(a: &GlyphMask, b: &GlyphMask, threshold: u8) -> usize {
        let x0 = a.x.max(b.x);
        let y0 = a.y.max(b.y);
        let x1 = (a.x + a.w as i32).min(b.x + b.w as i32);
        let y1 = (a.y + a.h as i32).min(b.y + b.h as i32);
        if x0 >= x1 || y0 >= y1 {
            return 0;
        }
        let mut count = 0;
        for sy in y0..y1 {
            for sx in x0..x1 {
                let av = a.alpha[(sy - a.y) as usize * a.w + (sx - a.x) as usize];
                let bv = b.alpha[(sy - b.y) as usize * b.w + (sx - b.x) as usize];
                if av >= threshold && bv >= threshold {
                    count += 1;
                }
            }
        }
        count
    }

    /// 同一行相邻字符墨迹重叠统计（按 strong/weak 阈值分别计数）。
    pub(crate) fn adjacent_char_overlap(&self, weak: u8, strong: u8) -> OverlapStats {
        let mut stats = OverlapStats::default();
        for pair in self.glyphs.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            if a.row != b.row {
                continue;
            }
            stats.weak += Self::pair_overlap(a, b, weak);
            stats.strong += Self::pair_overlap(a, b, strong);
        }
        stats
    }

    /// 相邻字符的 Glyph bounds（墨迹外框）有交叠的对数；用于区分自然接近与实际墨迹覆盖。
    pub(crate) fn adjacent_bbox_overlap_pairs(&self) -> usize {
        self.glyphs
            .windows(2)
            .filter(|pair| {
                let (a, b) = (&pair[0], &pair[1]);
                a.row == b.row
                    && a.x < b.x + b.w as i32
                    && b.x < a.x + a.w as i32
                    && a.y < b.y + b.h as i32
                    && b.y < a.y + a.h as i32
            })
            .count()
    }

    /// 相邻两行之间任意字符对的墨迹重叠统计。
    pub(crate) fn adjacent_line_overlap(&self, weak: u8, strong: u8) -> OverlapStats {
        let mut stats = OverlapStats::default();
        for a in &self.glyphs {
            for b in &self.glyphs {
                if b.row != a.row + 1 {
                    continue;
                }
                stats.weak += Self::pair_overlap(a, b, weak);
                stats.strong += Self::pair_overlap(a, b, strong);
            }
        }
        stats
    }

    pub(crate) fn row_count(&self) -> usize {
        self.glyphs.iter().map(|g| g.row + 1).max().unwrap_or(0)
    }

    /// 保存当前墨迹渲染图（BMP），用于失败时直观比较。
    pub(crate) fn save_bmp(&self, path: &std::path::Path) {
        let row_padded = (self.width * 3 + 3) & !3;
        let data_size = row_padded * self.height;
        let file_size = 54 + data_size;
        let mut bytes = Vec::with_capacity(file_size);
        bytes.extend_from_slice(b"BM");
        bytes.extend_from_slice(&(file_size as u32).to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&54u32.to_le_bytes());
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(&(self.width as i32).to_le_bytes());
        bytes.extend_from_slice(&(self.height as i32).to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&24u16.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&(data_size as u32).to_le_bytes());
        bytes.extend_from_slice(&2835i32.to_le_bytes());
        bytes.extend_from_slice(&2835i32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        for y in (0..self.height).rev() {
            for x in 0..self.width {
                let a = self.combined[y * self.width + x];
                // 黑字白底，便于观察
                let v = 255u8.saturating_sub(a);
                bytes.push(v);
                bytes.push(v);
                bytes.push(v);
            }
            while bytes.len() % 4 != 0 {
                bytes.push(0);
            }
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut file) = std::fs::File::create(path) {
            let _ = file.write_all(&bytes);
        }
    }
}

/// 统计两个同尺寸渲染的墨迹差异（combined 像素的覆盖率交集/并集与逐像素差）。
pub(crate) fn compare_renders(
    a: &InkRender,
    b: &InkRender,
    threshold: u8,
) -> (f32, f32, usize, usize) {
    if a.width != b.width || a.height != b.height {
        return (0.0, f32::MAX, 0, 0);
    }
    let mut inter = 0usize;
    let mut union = 0usize;
    let mut diff = 0f32;
    for (pa, pb) in a.combined.iter().zip(b.combined.iter()) {
        let ia = *pa >= threshold;
        let ib = *pb >= threshold;
        if ia && ib {
            inter += 1;
        }
        if ia || ib {
            union += 1;
        }
        diff += (*pa as f32 - *pb as f32).abs();
    }
    let iou = if union == 0 {
        1.0
    } else {
        inter as f32 / union as f32
    };
    let diff_ratio = if union == 0 {
        0.0
    } else {
        diff / (union as f32 * 255.0)
    };
    (iou, diff_ratio, inter, union)
}

pub(crate) fn area(size: Vec2) -> Rect {
    Rect::from_min_size(Pos2::ZERO, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::text_editor::TextEditor;
    use crate::fonts::{CanvasText, FontLoader};
    use lineto_doc::{FontFamily, FontWeight, Style, TextAlign};
    use lineto_engine::Session;

    const INK_AREA: Vec2 = Vec2::new(800.0, 260.0);
    const SAMPLE_TEXT: &str = "我是一个矮是啊啊\n好人啊啊图形文字";
    const SAMPLE_OUTER: Rect = Rect {
        min: Pos2::new(20.0, 20.0),
        max: Pos2::new(780.0, 240.0),
    };

    fn load_all(ctx: &Context) -> Vec<FontFamily> {
        let mut loader = FontLoader::install(ctx);
        let choices = loader.choices();
        for &family in &choices {
            loader.request(family, ctx);
            let _ = crate::fonts::wait_loaded(&mut loader, ctx, family);
            if crate::fonts::has_bold_file_for_test(family) {
                loader.request_bold(family, ctx);
                let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while !loader.is_bold_loaded(family) && std::time::Instant::now() < end {
                    loader.poll(ctx);
                    std::thread::yield_now();
                }
            }
        }
        choices
    }

    fn render_final(
        ctx: &Context,
        outer: Rect,
        text: &str,
        style: Style,
        zoom: f32,
        ppp: f32,
    ) -> InkRender {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            CanvasText::paint_runs(ui.painter(), outer, text, &[], style, zoom);
        });
        out.textures_delta.clear();
        let ink = rasterize(ctx, &out.shapes, area(INK_AREA), ppp);
        out.drop_without_applying_deltas();
        ink
    }

    fn render_edit(
        ctx: &Context,
        outer: Rect,
        text: &str,
        style: Style,
        zoom: f32,
        ppp: f32,
    ) -> InkRender {
        let mut editor = TextEditor::default();
        let mut session = Session::new();
        editor.begin(None, lineto_geom::Rect::default(), text.into(), style);
        for _ in 0..2 {
            ctx.run_ui(egui::RawInput::default(), |_| {
                editor.show_at(ctx, &mut session, outer, zoom)
            })
            .drop_without_applying_deltas();
        }
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {
            editor.show_at(ctx, &mut session, outer, zoom)
        });
        out.textures_delta.clear();
        let ink = rasterize(ctx, &out.shapes, area(INK_AREA), ppp);
        out.drop_without_applying_deltas();
        ink
    }

    fn style_for(family: FontFamily, size: f32, weight: FontWeight, align: TextAlign) -> Style {
        Style {
            font_family: family,
            font_size: size,
            font_weight: weight,
            text_align: align,
            ..Default::default()
        }
    }

    fn failure_dir() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(".tmp")
            .join("text-ink-fail")
    }

    fn save_failure(tag: &str, renders: &[(&str, &InkRender)]) {
        let dir = failure_dir();
        for (name, ink) in renders {
            ink.save_bmp(&dir.join(format!("{tag}-{name}.bmp")));
        }
    }

    fn bbox_close(a: &InkRender, b: &InkRender) -> bool {
        match (a.ink_bbox(64), b.ink_bbox(64)) {
            (Some((ax0, ay0, ax1, ay1)), Some((bx0, by0, bx1, by1))) => {
                (ax0 - bx0).abs() <= 1
                    && (ay0 - by0).abs() <= 1
                    && (ax1 - bx1).abs() <= 1
                    && (ay1 - by1).abs() <= 1
            }
            _ => false,
        }
    }

    struct CaseResult {
        fake_bold: bool,
        bbox_touch_pairs: usize,
    }

    fn run_case(
        ctx: &Context,
        family: FontFamily,
        size: f32,
        align: TextAlign,
        zoom: f32,
        ppp: f32,
    ) -> CaseResult {
        let normal = style_for(family, size, FontWeight::Normal, align);
        let bold = style_for(family, size, FontWeight::Bold, align);
        let nf = render_final(ctx, SAMPLE_OUTER, SAMPLE_TEXT, normal, zoom, ppp);
        let ne = render_edit(ctx, SAMPLE_OUTER, SAMPLE_TEXT, normal, zoom, ppp);
        let bf = render_final(ctx, SAMPLE_OUTER, SAMPLE_TEXT, bold, zoom, ppp);
        let be = render_edit(ctx, SAMPLE_OUTER, SAMPLE_TEXT, bold, zoom, ppp);
        let tag = format!(
            "{:?}_{:.0}_{:?}_{:.2}_{:.2}_{}",
            family,
            size,
            align,
            zoom,
            ppp,
            if crate::fonts::has_bold_file_for_test(family) {
                "real"
            } else {
                "fake"
            }
        );
        let renders = [
            ("normal-final", &nf),
            ("normal-edit", &ne),
            ("bold-final", &bf),
            ("bold-edit", &be),
        ];

        let mut failure = String::new();
        for (label, final_ink, edit_ink) in [("normal", &nf, &ne), ("bold", &bf, &be)] {
            let (iou, diff, _, _) = compare_renders(final_ink, edit_ink, 64);
            if iou < 0.98 || diff > 0.01 || !bbox_close(final_ink, edit_ink) {
                failure.push_str(&format!(
                    "{label} 编辑态/成品态像素不一致: iou={iou:.4} diff={diff:.4} bbox_close={} final_bbox={:?} edit_bbox={:?}; ",
                    bbox_close(final_ink, edit_ink),
                    final_ink.ink_bbox(64),
                    edit_ink.ink_bbox(64)
                ));
            }
        }

        let fake_bold = !crate::fonts::has_bold_file_for_test(family);
        let normal_mass = nf.ink_mass();
        if bf.ink_mass() < normal_mass || be.ink_mass() < ne.ink_mass() {
            failure.push_str(&format!(
                "粗体墨迹总量反而减少: normal_mass={normal_mass} bold_final_mass={} bold_edit_mass={}; ",
                bf.ink_mass(),
                be.ink_mass()
            ));
        }

        let n_char = nf.adjacent_char_overlap(32, 128);
        let ne_char = ne.adjacent_char_overlap(32, 128);
        let b_char = bf.adjacent_char_overlap(32, 128);
        let be_char = be.adjacent_char_overlap(32, 128);
        let n_line = nf.adjacent_line_overlap(32, 128);
        let ne_line = ne.adjacent_line_overlap(32, 128);
        let b_line = bf.adjacent_line_overlap(32, 128);
        let be_line = be.adjacent_line_overlap(32, 128);
        let bbox_touch_pairs = bf
            .adjacent_bbox_overlap_pairs()
            .max(be.adjacent_bbox_overlap_pairs());

        if fake_bold {
            // 正常字形接触（weak）允许少量抗锯齿边缘相接；strong 才是实际墨迹覆盖。
            // 降级加粗的布局留白必须保证不产生新的实际覆盖，也不能明显多于正常字重的接触。
            let normal_char_strong = n_char.strong.max(ne_char.strong);
            let bold_char_strong = b_char.strong.max(be_char.strong);
            let normal_char_weak = n_char.weak.max(ne_char.weak);
            let bold_char_weak = b_char.weak.max(be_char.weak);
            let normal_line_strong = n_line.strong.max(ne_line.strong);
            let bold_line_strong = b_line.strong.max(be_line.strong);
            let normal_line_weak = n_line.weak.max(ne_line.weak);
            let bold_line_weak = b_line.weak.max(be_line.weak);
            if bold_char_strong > normal_char_strong {
                failure.push_str(&format!(
                    "相邻字实际墨迹覆盖: normal={normal_char_strong} bold={bold_char_strong}; "
                ));
            }
            if bold_char_weak > normal_char_weak + 4 {
                failure.push_str(&format!(
                    "相邻字边缘接触异常增多: normal={normal_char_weak} bold={bold_char_weak}; "
                ));
            }
            if bold_line_strong > normal_line_strong {
                failure.push_str(&format!(
                    "相邻行实际墨迹覆盖: normal={normal_line_strong} bold={bold_line_strong}; "
                ));
            }
            if bold_line_weak > normal_line_weak + 4 {
                failure.push_str(&format!(
                    "相邻行边缘接触异常增多: normal={normal_line_weak} bold={bold_line_weak}; "
                ));
            }
        }

        if !failure.is_empty() {
            save_failure(&tag, &renders);
            assert!(
                false,
                "[{tag}] {failure} 失败渲染图保留在 {}",
                failure_dir().display()
            );
        }
        CaseResult {
            fake_bold,
            bbox_touch_pairs,
        }
    }

    #[test]
    fn bold_overlap_matrix_all_fonts_sizes_alignments_and_states() {
        let ppp = 1.25f32;
        let ctx = Context::default();
        ctx.set_pixels_per_point(ppp);
        let families = load_all(&ctx);
        let fake_count = families
            .iter()
            .filter(|&&f| !crate::fonts::has_bold_file_for_test(f))
            .count();
        assert!(
            fake_count >= 9,
            "需要覆盖至少 9 个降级加粗字族，实际 {fake_count}"
        );
        assert!(families.contains(&FontFamily::Sans), "缺少微软雅黑对照字族");
        assert!(families.contains(&FontFamily::DengXian), "缺少等线对照字族");
        let mut cases = 0usize;
        let mut bbox_touch_cases = 0usize;
        for &family in &families {
            for size in [14.0f32, 24.0, 36.0, 48.0] {
                for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
                    let result = run_case(&ctx, family, size, align, 1.0, ppp);
                    if result.fake_bold && result.bbox_touch_pairs > 0 {
                        bbox_touch_cases += 1;
                    }
                    cases += 1;
                }
            }
        }
        println!(
            "[ink-matrix] families={} fake_bold={} cases={} (每例 normal/bold × final/edit = 4 状态), 粗体字形外框相接但无实墨覆盖的例数={}",
            families.len(),
            fake_count,
            cases,
            bbox_touch_cases
        );
    }

    #[test]
    fn bold_layout_and_edit_final_match_scale_with_zoom_and_dpi() {
        for ppp in [1.0f32, 1.25, 1.5] {
            let ctx = Context::default();
            ctx.set_pixels_per_point(ppp);
            let families = load_all(&ctx);
            for &family in families
                .iter()
                .filter(|&&f| {
                    matches!(
                        f,
                        FontFamily::Hei | FontFamily::Song | FontFamily::StKaiti | FontFamily::Sans
                    )
                })
                .collect::<Vec<_>>()
            {
                for size in [14.0f32, 24.0] {
                    for zoom in [1.0f32, 2.0] {
                        let _ = run_case(&ctx, family, size, TextAlign::Center, zoom, ppp);
                    }
                }
            }
        }
    }

    #[test]
    fn inline_bold_overlay_origin_offsets_and_advance_scale() {
        let ppp = 1.25f32;
        let ctx = Context::default();
        ctx.set_pixels_per_point(ppp);
        let families = load_all(&ctx);
        let text = "我是一个矮是啊啊好人";
        let outer = SAMPLE_OUTER;
        for &family in &families {
            if crate::fonts::has_bold_file_for_test(family) {
                continue;
            }
            for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
                for (size, zoom) in [(14.0f32, 1.0f32), (24.0, 1.0), (24.0, 2.0), (36.0, 1.0)] {
                    let style = style_for(family, size, FontWeight::Bold, align);
                    let mut editor = TextEditor::default();
                    let mut session = Session::new();
                    editor.begin(None, lineto_geom::Rect::default(), text.into(), style);
                    for _ in 0..2 {
                        ctx.run_ui(egui::RawInput::default(), |_| {
                            editor.show_at(&ctx, &mut session, outer, zoom)
                        })
                        .drop_without_applying_deltas();
                    }
                    let mut out = ctx.run_ui(egui::RawInput::default(), |_| {
                        editor.show_at(&ctx, &mut session, outer, zoom)
                    });
                    let shapes: Vec<&egui::epaint::TextShape> = out
                        .shapes
                        .iter()
                        .filter_map(|clipped| match &clipped.shape {
                            egui::Shape::Text(t) if t.galley.text() == text => Some(t),
                            _ => None,
                        })
                        .collect();
                    let expected_offsets = crate::fonts::bold_offsets_for_test(size * zoom);
                    assert_eq!(
                        shapes.len(),
                        1 + expected_offsets.len(),
                        "[{family:?} {size} {align:?} zoom={zoom}] 应只有一个正文加 3 个叠画偏移，实际 {}",
                        shapes.len()
                    );
                    let Some(base) = shapes.first().copied() else {
                        assert!(false, "[{family:?}] 缺少正文 TextShape");
                        continue;
                    };
                    for shape in shapes.iter().skip(1) {
                        let dx = shape.pos.x - base.pos.x;
                        let dy = shape.pos.y - base.pos.y;
                        let matched = expected_offsets
                            .iter()
                            .any(|off| (dx - off.x).abs() < 0.02 && (dy - off.y).abs() < 0.02);
                        assert!(
                            matched,
                            "[{family:?} {size} {align:?} zoom={zoom}] 叠画原点偏移错误: dx={dx:.2} dy={dy:.2}, 期望集合={expected_offsets:?}; base={:?} overlay={:?} galley_rect={:?}",
                            base.pos, shape.pos, base.galley.rect
                        );
                    }
                    let Some(row) = base.galley.rows.first() else {
                        assert!(false, "[{family:?} {size}] 正文没有行");
                        continue;
                    };
                    assert!(row.row.glyphs.len() >= 2, "测试文本至少需要两个字形");
                    let step = row.row.glyphs[1].pos.x - row.row.glyphs[0].pos.x;
                    let expected_advance =
                        size * zoom + crate::fonts::fake_bold_tracking_for_test(size * zoom);
                    let tracking = crate::fonts::fake_bold_tracking_for_test(size * zoom);
                    assert!(
                        (step - expected_advance).abs() < 0.65
                            && step > size * zoom + tracking * 0.5,
                        "[{family:?} {size} {align:?} zoom={zoom}] 排版步进未按缩放应用字距补偿: step={step:.2} expected={expected_advance:.2} tracking={tracking:.2}"
                    );
                    out.drop_without_applying_deltas();
                }
            }
        }
        for &family in &families {
            if crate::fonts::has_bold_file_for_test(family) {
                continue;
            }
            let style = style_for(family, 24.0, FontWeight::Normal, TextAlign::Center);
            let mut editor = TextEditor::default();
            let mut session = Session::new();
            editor.begin(None, lineto_geom::Rect::default(), text.into(), style);
            for _ in 0..2 {
                ctx.run_ui(egui::RawInput::default(), |_| {
                    editor.show_at(&ctx, &mut session, outer, 1.0)
                })
                .drop_without_applying_deltas();
            }
            let out = ctx.run_ui(egui::RawInput::default(), |_| {
                editor.show_at(&ctx, &mut session, outer, 1.0)
            });
            let count = out
                .shapes
                .iter()
                .filter(|clipped| match &clipped.shape {
                    egui::Shape::Text(t) => t.galley.text() == text,
                    _ => false,
                })
                .count();
            assert_eq!(count, 1, "[{family:?}] 常规字重不应追加叠画");
        }
    }
}
