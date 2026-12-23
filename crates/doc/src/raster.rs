pub const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_IMAGE_PIXELS: usize = 16 * 1024 * 1024;

/// The canvas always displays the image at its oriented aspect ratio.
pub fn valid_image_bounds(bounds: lineto_geom::Rect, image: &RasterImage) -> bool {
    let width = bounds.width();
    let height = bounds.height();
    let [image_width, image_height] = image.size();
    let ratio = (width / height) / (f64::from(image_width) / f64::from(image_height));
    width.is_finite()
        && height.is_finite()
        && width > 0.0
        && height > 0.0
        && (ratio - 1.0).abs() <= 1e-6
}

/// Encoded source and oriented pixels are immutable and shared by snapshots.
#[derive(PartialEq)]
pub struct RasterImage {
    source: String,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl std::fmt::Debug for RasterImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RasterImage")
            .field("size", &self.size())
            .finish_non_exhaustive()
    }
}

impl RasterImage {
    pub fn new(source: String, width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let pixels = (width as usize).checked_mul(height as usize)?;
        if pixels == 0 || pixels > MAX_IMAGE_PIXELS || rgba.len() != pixels * 4 || source.is_empty()
        {
            return None;
        }
        Some(Self {
            source,
            width,
            height,
            rgba,
        })
    }

    pub fn size(&self) -> [u32; 2] {
        [self.width, self.height]
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
    pub fn source(&self) -> &str {
        &self.source
    }
}
