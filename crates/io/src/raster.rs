use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use lineto_doc::{MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS, RasterImage};
use std::{
    io::{Cursor, Read},
    path::Path,
    sync::Arc,
};

pub fn open(path: &Path) -> Result<Arc<RasterImage>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| {
            file.take(MAX_IMAGE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|error| format!("无法读取图像：{error}"))?;
    from_bytes(&bytes)
}

pub fn from_bytes(bytes: &[u8]) -> Result<Arc<RasterImage>, String> {
    decode(bytes, None, MAX_IMAGE_PIXELS)
}

pub fn from_source(source: &str) -> Result<Arc<RasterImage>, String> {
    decode_source(source, MAX_IMAGE_PIXELS)
}

pub(crate) fn decode_source(
    source: &str,
    remaining_pixels: usize,
) -> Result<Arc<RasterImage>, String> {
    let (format, bytes) = encoded_parts(source)?;
    decode(&bytes, Some(format), remaining_pixels)
}

pub(crate) fn encoded_parts(source: &str) -> Result<(ImageFormat, Vec<u8>), String> {
    if source.len() > 32 + MAX_IMAGE_BYTES.div_ceil(3) * 4 {
        return Err("图像文件超过 16 MiB".into());
    }
    let Some((header, payload)) = source.split_once(',') else {
        return Err("图像数据无效".into());
    };
    let format = match header {
        "data:image/png;base64" => ImageFormat::Png,
        "data:image/jpeg;base64" => ImageFormat::Jpeg,
        _ => return Err("图像格式不支持".into()),
    };
    let bytes = STANDARD
        .decode(payload)
        .map_err(|_| "图像数据无效".to_owned())?;
    Ok((format, bytes))
}

pub(crate) fn decode(
    bytes: &[u8],
    expected: Option<ImageFormat>,
    remaining_pixels: usize,
) -> Result<Arc<RasterImage>, String> {
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("图像文件超过 16 MiB".into());
    }
    let format = match image::guess_format(bytes) {
        Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg))
            if expected.is_none_or(|value| value == format) =>
        {
            format
        }
        _ => return Err("请选择有效的 PNG 或 JPEG 图像".into()),
    };
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let error = |error| format!("无法解码图像：{error}");
    let mut decoder = reader.into_decoder().map_err(error)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_IMAGE_PIXELS as u64 {
        return Err("图像超过 1600 万像素".into());
    }
    if u64::from(width) * u64::from(height) > remaining_pixels as u64 {
        return Err("文档图像总像素超过上限".into());
    }
    let orientation = decoder.orientation().map_err(error)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(error)?;
    image.apply_orientation(orientation);
    let rgba = image.into_rgba8();
    let source = format!(
        "data:{};base64,{}",
        format.to_mime_type(),
        STANDARD.encode(bytes)
    );
    RasterImage::new(source, rgba.width(), rgba.height(), rgba.into_raw())
        .map(Arc::new)
        .ok_or_else(|| "图像尺寸无效".into())
}
