//! 仅供架构验证。字体依赖查看器，复杂笔刷按中心线近似。
use crate::{DisplayItem, Scene, stroke_samples};
use lineto_doc::{
    ArrowHead, FontWeight, ShapeOutline, StrokeStyle, Style, TextAlign, VerticalAlign,
};
use lineto_geom::{Point, Rect};
use std::fmt::Write;

fn color(name: &str, [r, g, b, a]: [u8; 4]) -> String {
    format!(
        r##"{name}="#{r:02x}{g:02x}{b:02x}" {name}-opacity="{}""##,
        f32::from(a) / 255.
    )
}
fn coords(points: &[Point]) -> String {
    points
        .iter()
        .map(|p| format!("{},{}", p.x, p.y))
        .collect::<Vec<_>>()
        .join(" ")
}
fn label(out: &mut String, b: Rect, text: &str, s: &Style) -> std::fmt::Result {
    let (anchor, x) = match s.text_align {
        TextAlign::Left => ("start", b.min_x),
        TextAlign::Center => ("middle", b.center().x),
        TextAlign::Right => ("end", b.max_x),
    };
    let size = f64::from(s.font_size);
    let step = size * 1.2;
    let height = step * text.lines().count() as f64;
    let top = match s.vertical_align {
        VerticalAlign::Top => b.min_y,
        VerticalAlign::Center => b.center().y - height / 2.,
        VerticalAlign::Bottom => b.max_y - height,
    };
    let weight = if s.font_weight == FontWeight::Bold {
        700
    } else {
        400
    };
    for (i, line) in text.lines().enumerate() {
        let y = top + step * i as f64 + size;
        let clean: String = line
            .chars()
            .map(|c| match c {
                '\t' | ' '..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}' => c,
                _ => '\u{fffd}',
            })
            .collect();
        let escaped = clean
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        writeln!(
            out,
            r#"<text x="{x}" y="{y}" text-anchor="{anchor}" font-size="{size}" font-weight="{weight}" xml:space="preserve" {}>{escaped}</text>"#,
            color("fill", s.text_color)
        )?;
    }
    Ok(())
}
fn head(out: &mut String, a: Point, b: Point, s: &Style) -> std::fmt::Result {
    let len = a.distance(b);
    if len < 1. {
        return Ok(());
    }
    let size = (10. + 2.5 * f64::from(s.stroke_width.clamp(0.75, 12.)))
        .clamp(5., 34.)
        .min(len * 0.85);
    let dx = (b.x - a.x) * size / len;
    let dy = (b.y - a.y) * size / len;
    let pts = [
        b,
        Point::new(b.x - dx - dy / 2., b.y - dy + dx / 2.),
        Point::new(b.x - dx + dy / 2., b.y - dy - dx / 2.),
    ];
    writeln!(
        out,
        r#"<polygon points="{}" {}/>"#,
        coords(&pts),
        color("fill", s.stroke)
    )
}

impl Scene {
    /// 输出验证样本。默认字体由查看器决定，局部字形和笔压效果不保证一致。
    pub fn svg_sample(&self) -> Result<String, std::fmt::Error> {
        let display = self.display();
        let b = display.bounds.unwrap_or_default();
        let mut pad = 18_f64;
        let mut out = String::new();
        for (index, (item, clip)) in display.items.iter().zip(&display.clips).enumerate() {
            if let Some(b) = clip {
                writeln!(
                    out,
                    r#"<defs><clipPath id="frame-{index}"><rect x="{}" y="{}" width="{}" height="{}"/></clipPath></defs><g clip-path="url(#frame-{index})">"#,
                    b.min_x,
                    b.min_y,
                    b.width(),
                    b.height()
                )?;
            }
            let s = match item {
                DisplayItem::Webpage { bounds, source, .. } => {
                    writeln!(
                        out,
                        r##"<rect x="{}" y="{}" width="{}" height="{}" fill="white" stroke="#8b7560"/>"##,
                        bounds.min_x,
                        bounds.min_y,
                        bounds.width(),
                        bounds.height()
                    )?;
                    label(&mut out, *bounds, source.label(), &Style::default())?;
                    if clip.is_some() {
                        writeln!(out, "</g>")?;
                    }
                    continue;
                }
                DisplayItem::Frame {
                    bounds: b, name, ..
                } => {
                    writeln!(
                        out,
                        r##"<rect x="{}" y="{}" width="{}" height="{}" fill="none" stroke="#8b7560"/>"##,
                        b.min_x,
                        b.min_y,
                        b.width(),
                        b.height()
                    )?;
                    let title = Rect::new(b.min_x, b.min_y - 22.0, b.max_x, b.min_y);
                    label(
                        &mut out,
                        title,
                        name,
                        &Style {
                            text_align: TextAlign::Left,
                            font_size: 14.0,
                            ..Style::default()
                        },
                    )?;
                    pad = pad.max(24.0);
                    continue;
                }
                DisplayItem::Image { bounds, data, .. } => {
                    let source = data
                        .source()
                        .replace('&', "&amp;")
                        .replace('"', "&quot;")
                        .replace('<', "&lt;");
                    writeln!(
                        out,
                        r#"<image x="{}" y="{}" width="{}" height="{}" href="{}"/>"#,
                        bounds.min_x,
                        bounds.min_y,
                        bounds.width(),
                        bounds.height(),
                        source
                    )?;
                    if clip.is_some() {
                        writeln!(out, "</g>")?;
                    }
                    continue;
                }
                DisplayItem::Shape(v) => &v.style,
                DisplayItem::Arrow(v) => &v.style,
                DisplayItem::Text { style, .. } | DisplayItem::Stroke { style, .. } => style,
            };
            let w = s.stroke_width;
            pad = pad.max(f64::from(w));
            let stroke = format!(r#"{} stroke-width="{w}""#, color("stroke", s.stroke));
            match item {
                DisplayItem::Webpage { .. }
                | DisplayItem::Frame { .. }
                | DisplayItem::Image { .. } => {
                    unreachable!("already emitted")
                }
                DisplayItem::Shape(v) => {
                    let b = v.bounds;
                    let c = b.center();
                    let (rx, ry) = (b.width() / 2., b.height() / 2.);
                    let paint = format!("{} {stroke}", color("fill", s.fill));
                    writeln!(out, r#"<g class="shape">"#)?;
                    match v.kind.outline() {
                        ShapeOutline::Polygon(poly) => {
                            let pts: Vec<_> = poly
                                .vertices
                                .iter()
                                .map(|p| Point::new(c.x + rx * p.x, c.y + ry * p.y))
                                .collect();
                            writeln!(out, r#"<polygon points="{}" {paint}/>"#, coords(&pts))?;
                        }
                        ShapeOutline::Ellipse => writeln!(
                            out,
                            r#"<ellipse cx="{}" cy="{}" rx="{rx}" ry="{ry}" {paint}/>"#,
                            c.x, c.y
                        )?,
                        outline => {
                            let r = match outline {
                                ShapeOutline::Terminator => rx.min(ry),
                                ShapeOutline::RoundedRect => {
                                    f64::from(v.corner_radius).clamp(0., rx.min(ry))
                                }
                                _ => 0.,
                            };
                            writeln!(
                                out,
                                r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{r}" {paint}/>"#,
                                b.min_x,
                                b.min_y,
                                b.width(),
                                b.height()
                            )?;
                        }
                    }
                    label(&mut out, b, &v.text, s)?;
                }
                DisplayItem::Text { bounds, text, .. } => {
                    writeln!(out, r#"<g class="text">"#)?;
                    label(&mut out, *bounds, text, s)?;
                }
                DisplayItem::Arrow(v) => {
                    let dash = match v.stroke_style {
                        StrokeStyle::Solid => "",
                        StrokeStyle::Dashed => r#"stroke-dasharray="8 5""#,
                        StrokeStyle::Dotted => r#"stroke-dasharray="1 4""#,
                    };
                    writeln!(
                        out,
                        r#"<g class="arrow"><polyline points="{}" fill="none" {stroke} {dash}/>"#,
                        coords(&v.route)
                    )?;
                    if v.arrow_head != ArrowHead::None
                        && let [.., a, b] = v.route.as_slice()
                    {
                        head(&mut out, *a, *b, s)?;
                    }
                    if v.arrow_head == ArrowHead::Both
                        && let [a, b, ..] = v.route.as_slice()
                    {
                        head(&mut out, *b, *a, s)?;
                    }
                }
                DisplayItem::Stroke { points, .. } => {
                    let mut path = Vec::new();
                    stroke_samples(points, s.brush, |p, _| path.push(p));
                    writeln!(out, r#"<g class="stroke">"#)?;
                    if let [p] = path.as_slice() {
                        writeln!(
                            out,
                            r#"<circle cx="{}" cy="{}" r="{}" {}/>"#,
                            p.x,
                            p.y,
                            w / 2.,
                            color("fill", s.stroke)
                        )?;
                    } else {
                        writeln!(
                            out,
                            r#"<polyline points="{}" fill="none" stroke-linecap="round" stroke-linejoin="round" {stroke}/>"#,
                            coords(&path)
                        )?;
                    }
                }
            }
            writeln!(out, "</g>")?;
            if clip.is_some() {
                writeln!(out, "</g>")?;
            }
        }
        Ok(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}"><desc>验证样本，字体由查看器替代，富文本和笔刷效果为近似显示。</desc>
{out}</svg>"#,
            b.min_x - pad,
            b.min_y - pad,
            b.width() + 2. * pad,
            b.height() + 2. * pad
        ))
    }
}
