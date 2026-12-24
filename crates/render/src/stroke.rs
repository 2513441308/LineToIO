//! Renderer-neutral brush samples. Visual effects consume these exact points, not a second spline.
use lineto_doc::{Style, stroke_closed};
use lineto_geom::Point;

pub use lineto_doc::stroke_samples;

#[derive(Clone, Debug, PartialEq)]
pub struct BrushTrace {
    samples: Vec<(Point, f32)>,
    closed: bool,
}

impl BrushTrace {
    pub fn new(points: &[Point], style: &Style) -> Self {
        let mut samples = Vec::with_capacity(points.len());
        stroke_samples(points, style.brush, |point, pressure| {
            samples.push((point, pressure))
        });
        Self {
            samples,
            closed: stroke_closed(points, style),
        }
    }

    pub(crate) fn owned_heap_bytes(&self) -> usize {
        self.samples.capacity() * std::mem::size_of::<(Point, f32)>()
    }

    pub fn samples(&self) -> &[(Point, f32)] {
        &self.samples
    }
    pub fn is_closed(&self) -> bool {
        self.closed
    }
}
