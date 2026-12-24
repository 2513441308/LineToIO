use super::*;
use vello_cpu::{
    Image, ImageSource, Pixmap, RenderContext, Resources,
    color::{AlphaColor, PremulRgba8, Srgb},
    kurbo::{self, Affine, BezPath},
    peniko::Fill,
};

/// Unassociated RGBA8 in row-major order, ready for PNG encoding or preview upload.
#[derive(Debug, PartialEq)]
pub struct Rgba {
    pub size: [u16; 2],
    pub pixels: Vec<u8>,
    pub dpi: u16,
}

pub(super) fn render(scene: &ExportScene, viewport: Viewport) -> Result<Rgba, Error> {
    let [w, h] = viewport.pixels;
    let mut ctx = RenderContext::new(w, h);
    if viewport.background[3] != 0 {
        ctx.set_paint(color(viewport.background));
        ctx.fill_rect(&kurbo::Rect::new(0.0, 0.0, w.into(), h.into()));
    }
    let (scale, x, y) = viewport.fit();
    ctx.set_transform(
        Affine::translate((x, y))
            * Affine::scale(scale)
            * Affine::translate((-viewport.area.min_x, -viewport.area.min_y)),
    );
    ctx.push_clip_path(&path(&rect_path(viewport.area)?));
    let mut images = std::collections::HashMap::new();
    for item in scene.items_in(viewport.area) {
        if let Some(clip) = item.clip {
            ctx.set_fill_rule(Fill::NonZero);
            ctx.push_clip_path(&path(&rect_path(clip)?));
        }
        for mark in &item.marks {
            paint(&mut ctx, mark, &mut images);
        }
        if item.clip.is_some() {
            ctx.pop_clip_path();
        }
    }
    ctx.pop_clip_path();
    let mut pixmap = Pixmap::new(w, h);
    ctx.flush();
    ctx.render(&mut pixmap, &mut Resources::new());
    let mut pixels = Vec::with_capacity(usize::from(w) * usize::from(h) * 4);
    for p in pixmap.data() {
        let straight = |c: u8| {
            if p.a == 0 {
                0
            } else {
                ((u16::from(c) * 255 + u16::from(p.a) / 2) / u16::from(p.a)).min(255) as u8
            }
        };
        pixels.extend_from_slice(&[straight(p.r), straight(p.g), straight(p.b), p.a]);
    }
    Ok(Rgba {
        size: [w, h],
        pixels,
        dpi: viewport.dpi,
    })
}

fn color([r, g, b, a]: Color) -> AlphaColor<Srgb> {
    AlphaColor::from_rgba8(r, g, b, a)
}
fn rule(even_odd: bool) -> Fill {
    if even_odd {
        Fill::EvenOdd
    } else {
        Fill::NonZero
    }
}
fn path(value: &Path) -> BezPath {
    let mut path = BezPath::new();
    let p = |p: Point| (p.x, p.y);
    for cmd in value.commands() {
        match *cmd {
            PathCommand::MoveTo(a) => path.move_to(p(a)),
            PathCommand::LineTo(a) => path.line_to(p(a)),
            PathCommand::QuadTo(a, b) => path.quad_to(p(a), p(b)),
            PathCommand::CubicTo(a, b, c) => path.curve_to(p(a), p(b), p(c)),
            PathCommand::Close => path.close_path(),
        }
    }
    path
}
fn paint(
    ctx: &mut RenderContext,
    mark: &Mark,
    images: &mut std::collections::HashMap<*const RasterImage, Arc<Pixmap>>,
) {
    match mark {
        Mark::Fill {
            path: p,
            color: rgba,
            even_odd,
        } if rgba[3] != 0 => {
            ctx.set_fill_rule(rule(*even_odd));
            ctx.set_paint(color(*rgba));
            ctx.fill_path(&path(p));
        }
        Mark::Stroke {
            path: p,
            color: rgba,
            style,
        } if rgba[3] != 0 => {
            let mut stroke = kurbo::Stroke::new(style.width)
                .with_join(kurbo::Join::Round)
                .with_caps(if style.round {
                    kurbo::Cap::Round
                } else {
                    kurbo::Cap::Butt
                });
            if let Some(d) = style.dash {
                stroke = stroke.with_dashes(0.0, [f64::from(d.dash), f64::from(d.gap)]);
            }
            ctx.set_paint(color(*rgba));
            ctx.set_stroke(stroke);
            ctx.stroke_path(&path(p));
        }
        Mark::Image { bounds: b, data } => {
            let [w, h] = data.size();
            let image = images.entry(Arc::as_ptr(data)).or_insert_with(|| {
                let pixels = data
                    .rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&[r, g, b, a]| {
                        let m = |v: u8| ((u16::from(v) * u16::from(a) + 127) / 255) as u8;
                        PremulRgba8 {
                            r: m(r),
                            g: m(g),
                            b: m(b),
                            a,
                        }
                    })
                    .collect();
                Arc::new(Pixmap::from_parts(pixels, w as u16, h as u16))
            });
            ctx.set_fill_rule(Fill::NonZero);
            ctx.set_paint(Image {
                image: ImageSource::Pixmap(image.clone()),
                sampler: Default::default(),
            });
            ctx.set_paint_transform(
                Affine::translate((b.min_x, b.min_y))
                    * Affine::scale_non_uniform(
                        b.width() / f64::from(w),
                        b.height() / f64::from(h),
                    ),
            );
            ctx.fill_rect(&kurbo::Rect::new(b.min_x, b.min_y, b.max_x, b.max_y));
            ctx.reset_paint_transform();
        }
        Mark::Clip {
            path: p,
            marks,
            even_odd,
        } => {
            ctx.set_fill_rule(rule(*even_odd));
            ctx.push_clip_path(&path(p));
            for m in marks {
                paint(ctx, m, images);
            }
            ctx.pop_clip_path();
        }
        _ => {}
    }
}
