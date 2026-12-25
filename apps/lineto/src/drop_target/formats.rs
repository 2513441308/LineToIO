use html5ever::{
    tendril::StrTendril,
    tokenizer::{BufferQueue, StartTag, Token, TokenSink, TokenSinkResult, Tokenizer},
};
use lineto_doc::{MAX_IMAGE_BYTES, webpage_url};
use lineto_ui::DropContent;
use std::{cell::RefCell, ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows::{
    Win32::{
        Foundation::HGLOBAL,
        System::{
            Com::{
                DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL, TYMED_ISTREAM,
            },
            DataExchange::RegisterClipboardFormatW,
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_HDROP, CF_UNICODETEXT, ReleaseStgMedium},
        },
        UI::Shell::{DragQueryFileW, FILEDESCRIPTORW, FILEGROUPDESCRIPTORW, HDROP},
    },
    core::w,
};

const MAX_TEXT: usize = 16 * 1024;
const MAX_HTML: usize = 512 * 1024;

pub(super) struct Formats {
    url: u16,
    html: u16,
    png: u16,
    jpeg: u16,
    file_group: u16,
    file_contents: u16,
}

impl Formats {
    pub(super) fn new() -> Self {
        unsafe {
            Self {
                url: RegisterClipboardFormatW(w!("UniformResourceLocatorW")) as u16,
                html: RegisterClipboardFormatW(w!("HTML Format")) as u16,
                png: RegisterClipboardFormatW(w!("PNG")) as u16,
                jpeg: RegisterClipboardFormatW(w!("JFIF")) as u16,
                file_group: RegisterClipboardFormatW(w!("FileGroupDescriptorW")) as u16,
                file_contents: RegisterClipboardFormatW(w!("FileContents")) as u16,
            }
        }
    }

    pub(super) fn accepts(&self, data: &IDataObject) -> bool {
        [
            CF_HDROP.0,
            self.url,
            self.html,
            self.png,
            self.jpeg,
            self.file_group,
            CF_UNICODETEXT.0,
        ]
        .into_iter()
        .any(|format| format != 0 && unsafe { data.QueryGetData(&descriptor(format)).is_ok() })
    }

    pub(super) fn read(&self, data: &IDataObject) -> Option<(DropContent, Option<String>)> {
        let html = Medium::get(data, self.html)
            .and_then(|medium| medium.bytes(MAX_HTML))
            .and_then(|raw| fragment(&raw));
        let mut link = [self.url, CF_UNICODETEXT.0].into_iter().find_map(|format| {
            let bytes = Medium::get(data, format)?.bytes(MAX_TEXT)?;
            let text: Vec<_> = bytes
                .chunks_exact(2)
                .map(|word| u16::from_le_bytes([word[0], word[1]]))
                .take_while(|word| *word != 0)
                .collect();
            webpage_url(&String::from_utf16(&text).ok()?).map(Into::into)
        });
        if link.is_none() {
            link = html.as_ref().and_then(|fragment| fragment.link.clone());
        }
        if let Some(path) = Medium::get(data, CF_HDROP.0).and_then(|medium| medium.path()) {
            return Some((DropContent::File(path), link));
        }
        for format in [self.png, self.jpeg] {
            if let Some(bytes) =
                Medium::get(data, format).and_then(|medium| medium.bytes(MAX_IMAGE_BYTES))
            {
                return Some((DropContent::ImageBytes(bytes), link));
            }
        }
        if let Some(image) = html.and_then(|fragment| fragment.image) {
            if image.starts_with("data:image/") {
                return Some((DropContent::ImageData(image), link));
            }
            let fallback = link.or_else(|| Some(image.clone()));
            return Some((DropContent::ImageUrl(image), fallback));
        }
        if let Some(bytes) = self.virtual_image(data) {
            return Some((DropContent::ImageBytes(bytes), link));
        }
        link.map(|url| (DropContent::Webpage(url), None))
    }

    fn virtual_image(&self, data: &IDataObject) -> Option<Vec<u8>> {
        let files = Medium::get(data, self.file_group)?.bytes(MAX_TEXT)?;
        let count = u32::from_le_bytes(files.get(..4)?.try_into().ok()?);
        let offset = std::mem::offset_of!(FILEGROUPDESCRIPTORW, fgd);
        let size = size_of::<FILEDESCRIPTORW>();
        let index = (0..count.min(16)).find(|&index| {
            let start = offset + index as usize * size;
            let Some(record) = files.get(start..start + size) else {
                return false;
            };
            // A complete FILEDESCRIPTORW consists of plain integer fields.
            let record =
                unsafe { std::ptr::read_unaligned(record.as_ptr().cast::<FILEDESCRIPTORW>()) };
            let filename = record.cFileName;
            let end = filename
                .iter()
                .position(|&ch| ch == 0)
                .unwrap_or(filename.len());
            let name = OsString::from_wide(&filename[..end]);
            image_path(std::path::Path::new(&name))
        })?;
        if self.file_contents == 0 {
            return None;
        }
        let format = FORMATETC {
            lindex: index as i32,
            tymed: (TYMED_ISTREAM.0 | TYMED_HGLOBAL.0) as u32,
            ..descriptor(self.file_contents)
        };
        let medium = Medium(unsafe { data.GetData(&format).ok()? });
        match medium.0.tymed as i32 {
            kind if kind == TYMED_HGLOBAL.0 => medium.bytes(MAX_IMAGE_BYTES),
            kind if kind == TYMED_ISTREAM.0 => medium.stream_bytes(),
            _ => None,
        }
    }
}

fn image_path(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "jfif"
            )
        })
}

fn descriptor(format: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
        ..Default::default()
    }
}

struct Medium(STGMEDIUM);

impl Medium {
    fn get(data: &IDataObject, format: u16) -> Option<Self> {
        if format == 0 {
            return None;
        }
        let medium = Self(unsafe { data.GetData(&descriptor(format)).ok()? });
        (medium.0.tymed == TYMED_HGLOBAL.0 as u32).then_some(medium)
    }

    fn global(&self) -> HGLOBAL {
        // get() verifies the active STGMEDIUM union member.
        unsafe { self.0.u.hGlobal }
    }

    fn bytes(&self, limit: usize) -> Option<Vec<u8>> {
        let global = self.global();
        let size = unsafe { GlobalSize(global) };
        if size == 0 || size > limit {
            return None;
        }
        let bytes = unsafe { GlobalLock(global) };
        if bytes.is_null() {
            return None;
        }
        // Copy the bytes while the storage is locked and the COM medium still owns it.
        let owned = unsafe { std::slice::from_raw_parts(bytes.cast::<u8>(), size) }.to_vec();
        unsafe {
            let _ = GlobalUnlock(global);
        }
        Some(owned)
    }

    fn path(&self) -> Option<PathBuf> {
        let drop = HDROP(self.global().0);
        let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
        (0..count.min(64)).find_map(|index| {
            let len = unsafe { DragQueryFileW(drop, index, None) };
            if len == 0 || len > 32767 {
                return None;
            }
            let mut path = vec![0; len as usize + 1];
            let written = unsafe { DragQueryFileW(drop, index, Some(&mut path)) };
            let path = PathBuf::from(OsString::from_wide(path.get(..written as usize)?));
            image_path(&path).then_some(path)
        })
    }

    fn stream_bytes(&self) -> Option<Vec<u8>> {
        // Called only for TYMED_ISTREAM. The medium owns the stream reference.
        let stream = unsafe { self.0.u.pstm.as_ref()? };
        let mut result = Vec::new();
        let mut buffer = [0_u8; 8192];
        loop {
            let mut count = 0;
            unsafe {
                stream
                    .Read(
                        buffer.as_mut_ptr().cast(),
                        buffer.len() as u32,
                        Some(&mut count),
                    )
                    .ok()
                    .ok()?
            };
            if count == 0 {
                return Some(result);
            }
            let count = count as usize;
            if result.len() + count > MAX_IMAGE_BYTES {
                return None;
            }
            result.extend_from_slice(buffer.get(..count)?);
        }
    }
}

impl Drop for Medium {
    fn drop(&mut self) {
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

#[derive(Default)]
struct Fragment {
    image: Option<String>,
    link: Option<String>,
    has_text: bool,
}

#[derive(Default)]
struct FragmentSink(RefCell<Fragment>);

impl TokenSink for FragmentSink {
    type Handle = ();

    fn process_token(&self, token: Token, _: u64) -> TokenSinkResult<()> {
        let mut fragment = self.0.borrow_mut();
        match token {
            Token::TagToken(tag) if tag.kind == StartTag => {
                let (field, name) = match tag.name.as_ref() {
                    "img" => (&mut fragment.image, "src"),
                    "a" => (&mut fragment.link, "href"),
                    _ => return TokenSinkResult::Continue,
                };
                if field.is_none() {
                    *field = tag
                        .attrs
                        .iter()
                        .find(|attr| attr.name.local.as_ref() == name)
                        .map(|attr| attr.value.to_string());
                }
            }
            Token::CharacterTokens(text) if !text.trim().is_empty() => fragment.has_text = true,
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn fragment(raw: &[u8]) -> Option<Fragment> {
    let end = raw.iter().position(|&byte| byte == 0).unwrap_or(raw.len());
    let html = std::str::from_utf8(raw.get(..end)?).ok()?;
    let header = html.split('<').next()?;
    let header_value = |name: &str| {
        header
            .lines()
            .find_map(|line| line.strip_prefix(name).map(str::trim))
    };
    let from_offsets = || {
        let start: usize = header_value("StartFragment:")?.parse().ok()?;
        let end: usize = header_value("EndFragment:")?.parse().ok()?;
        html.get(start..end)
    };
    let markup = from_offsets().or_else(|| {
        let (_, tail) = html.split_once("<!--StartFragment-->")?;
        Some(tail.split_once("<!--EndFragment-->")?.0)
    })?;
    let input = BufferQueue::default();
    input.push_back(StrTendril::from(markup));
    let parser = Tokenizer::new(FragmentSink::default(), Default::default());
    let _ = parser.feed(&input);
    parser.end();
    let parsed = parser.sink.0.into_inner();
    let base = header_value("SourceURL:").and_then(webpage_url);
    let address = |input: &str| -> Option<String> {
        let url = webpage_url(input).or_else(|| {
            let joined = base.as_ref()?.join(input).ok()?;
            webpage_url(joined.as_str())
        })?;
        Some(url.into())
    };
    let image = parsed
        .image
        .filter(|_| !parsed.has_text)
        .and_then(|source| {
            if source.starts_with("data:image/png;base64,")
                || source.starts_with("data:image/jpeg;base64,")
            {
                Some(source)
            } else {
                address(&source)
            }
        });
    let link = parsed.link.as_deref().and_then(address);
    Some(Fragment {
        image,
        link,
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_drop_extracts_image_source_and_preserves_link_fallback() {
        let fragment = fragment(
            br#"Version:1.0
SourceURL:https://example.com/album/
<html><!--StartFragment--><a href="/page"><img alt="Photo" src="../photo.png?a=1&amp;b=2"></a><!--EndFragment--></html>"#,
        ).expect("valid browser fragment");
        assert_eq!(
            fragment.image.as_deref(),
            Some("https://example.com/photo.png?a=1&b=2")
        );
        assert_eq!(fragment.link.as_deref(), Some("https://example.com/page"));
    }

    #[test]
    fn browser_drop_treats_text_link_with_icon_as_webpage() {
        let markup =
            r#"<a href="https://example.com/"><img src="https://example.com/icon.png">Example</a>"#;
        let start = "StartFragment:00000000\r\nEndFragment:00000000\r\n".len();
        let payload = format!(
            "StartFragment:{start:08}\r\nEndFragment:{:08}\r\n{markup}",
            start + markup.len()
        );
        let fragment = fragment(payload.as_bytes()).expect("valid byte offsets");
        assert!(fragment.image.is_none());
        assert_eq!(fragment.link.as_deref(), Some("https://example.com/"));
    }
}
