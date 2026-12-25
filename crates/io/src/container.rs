//! Portable `.lto` archive: fixed names, stored entries, and no extraction.
use std::{
    io::{Read, Seek, SeekFrom, Write},
    sync::Arc,
};

use lineto_doc::{Document, MAX_IMAGE_BYTES};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    MAX_DOCUMENT_BYTES, MAX_DOCUMENT_PIXELS,
    json::{self, Error, manifest},
    raster,
};

pub(crate) const MAGIC: [u8; 4] = *b"PK\x03\x04";
const MANIFEST: &str = "manifest.json";
const MAX_ASSETS: usize = 4096;
const MAX_DIRECTORY_BYTES: u64 = 1024 * 1024;

fn bad(reason: &str) -> Error {
    Error::Invalid(reason.into())
}

fn archive_error(error: zip::result::ZipError) -> Error {
    match error {
        zip::result::ZipError::Io(error) => error.into(),
        _ => bad("单文件容器目录或资源无效"),
    }
}

fn asset_name(index: usize, format: &str) -> String {
    format!("assets/{index}.{format}")
}

pub(crate) fn write(file: &mut (impl Write + Seek), doc: &Document) -> Result<(), Error> {
    if !doc.elements().valid_relationships() {
        return Err(bad("文档关系无效"));
    }
    json::validate_arrows(doc, manifest::VERSION).map_err(|failure| failure.error)?;
    let (ids, images) = json::collect_images(doc)?;
    if images.len() > MAX_ASSETS {
        return Err(bad("图像资源数量超过上限"));
    }
    let formats = images
        .iter()
        .map(
            |image| match image.source().split_once(',').map(|(header, _)| header) {
                Some("data:image/png;base64") => Ok("png"),
                Some("data:image/jpeg;base64") => Ok("jpeg"),
                _ => Err(bad("图像编码类型无效")),
            },
        )
        .collect::<Result<Vec<_>, _>>()?;
    let text = manifest::encode(doc, &ids, &formats)?;
    let mut bytes_left = MAX_DOCUMENT_BYTES
        .checked_sub(text.len())
        .ok_or_else(|| bad("容器超过大小上限"))?;
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut archive = ZipWriter::new(file);
    archive
        .start_file(MANIFEST, options)
        .map_err(archive_error)?;
    archive.write_all(text.as_bytes())?;
    drop(text);
    let mut remaining = MAX_DOCUMENT_PIXELS;
    for (index, (image, format)) in images.into_iter().zip(formats).enumerate() {
        let (expected, bytes) = raster::encoded_parts(image.source()).map_err(|e| bad(&e))?;
        bytes_left = bytes_left
            .checked_sub(bytes.len())
            .ok_or_else(|| bad("容器超过大小上限"))?;
        let decoded = raster::decode(&bytes, Some(expected), remaining).map_err(|e| bad(&e))?;
        if decoded.as_ref() != image {
            return Err(bad("图像编码内容与文档像素不一致"));
        }
        remaining -= image.rgba().len() / 4;
        archive
            .start_file(asset_name(index, format), options)
            .map_err(archive_error)?;
        archive.write_all(&bytes)?;
    }
    let file = archive.finish().map_err(archive_error)?;
    if file.seek(SeekFrom::End(0))? > MAX_DOCUMENT_BYTES as u64 {
        return Err(bad("容器超过大小上限"));
    }
    Ok(())
}

/// Restrict metadata size and count before the archive reader builds its index.
fn preflight(file: &mut (impl Read + Seek)) -> Result<(usize, u64), Error> {
    let len = file.seek(SeekFrom::End(0))?;
    if !(22..=MAX_DOCUMENT_BYTES as u64).contains(&len) {
        return Err(bad("容器大小无效"));
    }
    file.seek(SeekFrom::End(-22))?;
    let mut tail = [0; 22];
    file.read_exact(&mut tail)?;
    if tail[..4] != *b"PK\x05\x06" || tail[4..8] != [0; 4] || tail[20..] != [0; 2] {
        return Err(bad("容器目录结束标记无效"));
    }
    let count = usize::from(u16::from_le_bytes([tail[10], tail[11]]));
    let size = u64::from(u32::from_le_bytes([tail[12], tail[13], tail[14], tail[15]]));
    let start = u64::from(u32::from_le_bytes([tail[16], tail[17], tail[18], tail[19]]));
    if tail[8..10] != tail[10..12]
        || !(1..=MAX_ASSETS + 1).contains(&count)
        || size > MAX_DIRECTORY_BYTES
        || size < 46 * count as u64
        || start + size != len - 22
    {
        return Err(bad("容器目录范围或条目数量无效"));
    }
    file.rewind()?;
    Ok((count, start))
}

pub(crate) fn read(file: &mut (impl Read + Seek)) -> Result<Document, Error> {
    let (count, directory) = preflight(file)?;
    let mut archive = ZipArchive::new(file).map_err(archive_error)?;
    if archive.len() != count || archive.offset() != 0 || !archive.comment().is_empty() {
        return Err(bad("容器索引与目录不一致"));
    }
    let mut cursor = EntryCursor { end: 0, directory };
    let text = String::from_utf8(cursor.read(&mut archive, 0, MANIFEST, MAX_DOCUMENT_BYTES)?)
        .map_err(|_| bad("清单不是 UTF-8"))?;
    let manifest = manifest::Manifest::parse(&text)?;
    drop(text);
    let formats = manifest.assets()?;
    if formats.len() + 1 != count {
        return Err(bad("容器资源数量与清单不一致"));
    }
    let mut remaining = MAX_DOCUMENT_PIXELS;
    let mut assets = Vec::with_capacity(formats.len());
    for (index, format) in formats.into_iter().enumerate() {
        let bytes = cursor.read(
            &mut archive,
            index + 1,
            &asset_name(index, format),
            MAX_IMAGE_BYTES,
        )?;
        let expected = if format == "png" {
            image::ImageFormat::Png
        } else {
            image::ImageFormat::Jpeg
        };
        let image = raster::decode(&bytes, Some(expected), remaining).map_err(|e| bad(&e))?;
        remaining -= image.rgba().len() / 4;
        assets.push(image);
    }
    if cursor.end != directory {
        return Err(bad("容器资源与目录之间有多余内容"));
    }
    let mut seen = vec![false; assets.len()];
    let doc = manifest.document(|index| {
        let used = seen
            .get_mut(index)
            .ok_or_else(|| bad("找不到清单中的图像资源"))?;
        let asset = assets
            .get(index)
            .ok_or_else(|| bad("找不到清单中的图像资源"))?;
        *used = true;
        Ok(Arc::clone(asset))
    })?;
    if seen.iter().any(|used| !used) {
        return Err(bad("容器含未引用的图像资源"));
    }
    Ok(doc)
}

struct EntryCursor {
    end: u64,
    directory: u64,
}

impl EntryCursor {
    fn read<R: Read + Seek>(
        &mut self,
        archive: &mut ZipArchive<R>,
        index: usize,
        name: &str,
        limit: usize,
    ) -> Result<Vec<u8>, Error> {
        let entry = archive.by_index_data(index).map_err(archive_error)?;
        let size = entry.size();
        if entry.name_raw() != name.as_bytes()
            || !entry.is_file()
            || entry.encrypted()
            || entry.compression() != CompressionMethod::Stored
            || size != entry.compressed_size()
            || size == 0
            || size > limit as u64
            || entry.header_start() != self.end
        {
            return Err(bad("容器条目名称、类型或范围无效"));
        }
        let mut entry = archive.by_index(index).map_err(archive_error)?;
        self.end = entry
            .data_start()
            .and_then(|start| start.checked_add(size))
            .filter(|&end| end <= self.directory)
            .ok_or_else(|| bad("容器条目与目录重叠"))?;
        let mut bytes = Vec::new();
        (&mut entry).take(size + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != size {
            return Err(bad("容器条目长度与目录不一致"));
        }
        Ok(bytes)
    }
}
