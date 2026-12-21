//! 发现只读 OpenType 目录和名称/字重元数据；只有实际使用的字面才完整读取。
use lineto_doc::FontFamily;

use skrifa::{FontRef, MetadataProvider, Tag, attribute::Style, string::StringId};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

pub(super) const BUNDLE: &[(&str, &str, Option<&str>)] = &[
    (
        "Noto Sans SC",
        "NotoSansSC-Regular.otf",
        Some("NotoSansSC-Bold.otf"),
    ),
    ("Noto Serif SC", "NotoSerifSC-Regular.otf", None),
    ("LXGW WenKai Lite", "LXGWWenKaiLite-Regular.ttf", None),
    (
        "Zhuque Fangsong (technical preview)",
        "ZhuqueFangsong-Regular.ttf",
        None,
    ),
    (
        "LXGW ZhenKai Slab GB",
        "LXGWZhenKaiSlabGB-Regular.ttf",
        None,
    ),
    ("Inter", "Inter-Regular.ttf", Some("Inter-Bold.ttf")),
    (
        "JetBrains Mono",
        "JetBrainsMono-Regular.ttf",
        Some("JetBrainsMono-Bold.ttf"),
    ),
    (
        "Source Serif 4",
        "SourceSerif4-Regular.ttf",
        Some("SourceSerif4-Bold.ttf"),
    ),
    (
        "Source Sans 3",
        "SourceSans3-Regular.ttf",
        Some("SourceSans3-Bold.ttf"),
    ),
];

#[derive(Clone, Debug)]
pub(super) struct Face {
    pub path: PathBuf,
    pub index: u32,
    pub weight: Option<f32>,
}

impl Face {
    pub fn local(path: PathBuf) -> Self {
        Self {
            path,
            index: 0,
            weight: None,
        }
    }

    pub fn load(&self) -> io::Result<(egui::FontData, bool)> {
        const MAX_FACE_FILE: u64 = 128 * 1024 * 1024;
        let file = File::open(&self.path)?;
        let mut bytes = Vec::new();
        file.take(MAX_FACE_FILE + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_FACE_FILE {
            return Err(io::Error::other("字体文件超过读取上限"));
        }
        let font = FontRef::from_index(&bytes, self.index).map_err(io::Error::other)?;
        let map = font.charmap();
        if !map.has_map() || font.outline_glyphs().format().is_none() {
            return Err(io::Error::other("不支持该字面的字符表或轮廓"));
        }
        let symbol = map.is_symbol();
        let mut data = egui::FontData::from_owned(bytes);
        data.index = self.index;
        if let Some(weight) = self.weight {
            data.tweak.coords.push(b"wght", weight);
        }
        Ok((data, symbol))
    }
}

pub(super) struct Entry {
    pub family: FontFamily,
    pub regular: Face,
    pub bold: Option<Face>,
}

pub(super) fn normalized(name: &str) -> String {
    name.to_lowercase()
}

pub(super) fn bundled(root: Option<&Path>) -> Vec<Entry> {
    BUNDLE
        .iter()
        .filter_map(|&(name, file, bold)| {
            let root = root?;
            let path = root.join(file);
            path.is_file().then(|| Entry {
                family: FontFamily::Installed(name.into()),
                regular: Face::local(path),
                bold: bold
                    .map(|file| root.join(file))
                    .filter(|path| path.is_file())
                    .map(Face::local),
            })
        })
        .collect()
}

pub(super) fn system_dirs() -> Vec<PathBuf> {
    if !cfg!(windows) {
        return Vec::new();
    }
    [
        ("LOCALAPPDATA", "Microsoft/Windows/Fonts"),
        ("WINDIR", "Fonts"),
    ]
    .into_iter()
    .filter_map(|(var, folder)| {
        std::env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .map(|p| p.join(folder))
    })
    .collect()
}

pub(super) fn discover(dirs: &[PathBuf]) -> Vec<Entry> {
    type Ranked = ((bool, u32), Face);
    #[derive(Default)]
    struct Family {
        name: String,
        regular: Option<Ranked>,
        bold: Option<Ranked>,
    }
    let mut families = BTreeMap::<String, Family>::new();
    let mut seen = BTreeSet::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|path| {
                path.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| {
                        ["ttf", "otf", "ttc", "otc"]
                            .iter()
                            .any(|known| ext.eq_ignore_ascii_case(known))
                    })
            })
            .collect();
        paths.sort_unstable();
        for path in paths {
            if !seen.insert(path.clone()) {
                continue;
            }
            let Ok(mut file) = File::open(&path) else {
                continue;
            };
            let Ok(offsets) = directory_offsets(&mut file) else {
                continue;
            };
            for (index, offset) in offsets.into_iter().enumerate() {
                let Ok(bytes) = metadata_font(&mut file, offset) else {
                    continue;
                };
                let Ok(font) = FontRef::new(&bytes) else {
                    continue;
                };
                let Some(name) = family_name(&font) else {
                    continue;
                };
                let attrs = font.attributes();
                let italic = attrs.style != Style::Normal;
                let weight = attrs.weight.value();
                let width = ((attrs.stretch.ratio() - 1.0).abs() * 100.0) as u32;
                let axis = font.axes().get_by_tag(Tag::new(b"wght"));
                let supports = |target| {
                    axis.as_ref()
                        .is_some_and(|a| a.min_value() <= target && target <= a.max_value())
                };
                let face = |weight| Face {
                    path: path.clone(),
                    index: index as u32,
                    weight,
                };
                let group = families.entry(normalized(&name)).or_default();
                let regular = face(supports(400.0).then_some(400.0));
                let rank = (
                    italic,
                    width
                        + if regular.weight.is_some() {
                            0
                        } else {
                            (weight - 400.0).abs() as u32
                        },
                );
                if group.regular.as_ref().is_none_or(|(old, _)| rank < *old) {
                    group.name = name;
                    group.regular = Some((rank, regular));
                }
                if !italic && (supports(700.0) || weight >= 600.0) {
                    let bold = face(supports(700.0).then_some(700.0));
                    let rank = (
                        italic,
                        width
                            + if bold.weight.is_some() {
                                0
                            } else {
                                (weight - 700.0).abs() as u32
                            },
                    );
                    if group.bold.as_ref().is_none_or(|(old, _)| rank < *old) {
                        group.bold = Some((rank, bold));
                    }
                }
            }
        }
    }
    families
        .into_values()
        .filter_map(|group| {
            let (_, regular) = group.regular?;
            let bold = group.bold.map(|(_, face)| face).filter(|b| {
                b.path != regular.path || b.index != regular.index || b.weight != regular.weight
            });
            Some(Entry {
                family: FontFamily::Installed(group.name),
                regular,
                bold,
            })
        })
        .collect()
}

fn family_name(font: &FontRef<'_>) -> Option<String> {
    [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME]
        .into_iter()
        .find_map(|id| {
            let name: String = font
                .localized_strings(id)
                .english_or_first()?
                .chars()
                .take(257)
                .collect();
            let name = name.trim();
            (!name.is_empty() && name.len() <= 256 && !name.chars().any(char::is_control))
                .then(|| name.to_owned())
        })
}

fn u16_at(bytes: &[u8], start: usize) -> u16 {
    bytes
        .get(start..start + 2)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u16::from_be_bytes)
}
fn u32_at(bytes: &[u8], start: usize) -> u32 {
    bytes
        .get(start..start + 4)
        .and_then(|b| b.try_into().ok())
        .map_or(0, u32::from_be_bytes)
}
fn chunk(file: &mut File, offset: u32, size: usize) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(offset.into()))?;
    let mut bytes = vec![0; size];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn directory_offsets(file: &mut File) -> io::Result<Vec<u32>> {
    let header = chunk(file, 0, 12)?;
    if !header.starts_with(b"ttcf") {
        return Ok(vec![0]);
    }
    let count = u32_at(&header, 8).min(256) as usize;
    let offsets = chunk(file, 12, count * 4)?;
    Ok((0..count).map(|i| u32_at(&offsets, i * 4)).collect())
}

// Build an in-memory SFNT directory of metadata tables for the existing OpenType parser.
// Collection offsets are absolute in the source. Glyph tables are never read here.
fn metadata_font(file: &mut File, offset: u32) -> io::Result<Vec<u8>> {
    let invalid = || io::Error::other("无效字体目录");
    let header = chunk(file, offset, 12)?;
    let count = u16_at(&header, 4) as usize;
    if count > 256 {
        return Err(invalid());
    }
    let directory = chunk(
        file,
        offset.checked_add(12).ok_or_else(invalid)?,
        count * 16,
    )?;
    let records: Vec<_> = directory.chunks_exact(16).collect();
    let has = |tag: &[u8; 4]| records.iter().any(|r| r.starts_with(tag));
    if !has(b"cmap") || !(has(b"glyf") || has(b"CFF ") || has(b"CFF2")) {
        return Err(invalid());
    }
    let mut tables: Vec<_> = records
        .into_iter()
        .filter(|r| {
            [b"name", b"OS/2", b"head", b"post", b"fvar"]
                .iter()
                .any(|tag| r.starts_with(*tag))
        })
        .collect();
    tables.sort_unstable_by_key(|r| &r[..4]);
    let mut result = header;
    result[4..6].copy_from_slice(&(tables.len() as u16).to_be_bytes());
    result.resize(12 + tables.len() * 16, 0);
    for (i, record) in tables.into_iter().enumerate() {
        let size = u32_at(record, 12) as usize;
        // post can contain a large glyph-name array; attributes only need its fixed header.
        let size = if record.starts_with(b"post") {
            size.min(32)
        } else {
            size
        };
        if size > 256 * 1024 {
            return Err(invalid());
        }
        let at = 12 + i * 16;
        let target = result.len() as u32;
        result[at..at + 16].copy_from_slice(record);
        result[at + 8..at + 12].copy_from_slice(&target.to_be_bytes());
        result[at + 12..at + 16].copy_from_slice(&(size as u32).to_be_bytes());
        result.extend(chunk(file, u32_at(record, 8), size)?);
    }
    Ok(result)
}
