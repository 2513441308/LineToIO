use lineto_doc::{MAX_IMAGE_BYTES, webpage_url};
use std::{
    ffi::c_void,
    time::{Duration, Instant},
};
use windows::{
    Win32::Networking::WinHttp::*,
    core::{PCWSTR, w},
};

struct InternetHandle(*mut c_void);

impl InternetHandle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }
}

impl Drop for InternetHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

pub(super) fn image(input: &str) -> Result<Vec<u8>, String> {
    fetch(input).ok_or_else(|| "无法读取网页图片".into())
}

fn fetch(input: &str) -> Option<Vec<u8>> {
    let url = webpage_url(input)?;
    let host: Vec<_> = url.host_str()?.encode_utf16().chain([0]).collect();
    let path_and_query = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let path: Vec<_> = path_and_query.encode_utf16().chain([0]).collect();
    let flags = if url.scheme() == "https" {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    let null = PCWSTR::null();
    let deadline = Instant::now() + Duration::from_secs(15);
    // The handles have nested lifetimes. All buffers passed to WinHTTP are valid
    // for their synchronous call, and the response body is capped before decoding.
    unsafe {
        let session = InternetHandle::new(WinHttpOpen(
            w!("LineToIO"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null,
            null,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 3000, 4000, 4000, 4000).ok()?;
        let connection = InternetHandle::new(WinHttpConnect(
            session.0,
            PCWSTR(host.as_ptr()),
            url.port_or_known_default()?,
            0,
        ))?;
        let request = InternetHandle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            PCWSTR(path.as_ptr()),
            null,
            null,
            std::ptr::null(),
            flags,
        ))?;
        let disable = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disable.to_ne_bytes()),
        )
        .ok()?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;
        let mut status = 0_u32;
        let mut size = size_of::<u32>() as u32;
        let mut index = 0;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null,
            Some((&mut status as *mut u32).cast()),
            &mut size,
            &mut index,
        )
        .ok()?;
        if !(200..300).contains(&status) {
            return None;
        }
        let mut body = Vec::new();
        let mut buffer = [0_u8; 8192];
        while Instant::now() < deadline {
            let mut read = 0;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut read,
            )
            .ok()?;
            if read == 0 {
                return Some(body);
            }
            let read = read as usize;
            if read > buffer.len() || body.len() + read > MAX_IMAGE_BYTES {
                return None;
            }
            body.extend_from_slice(&buffer[..read]);
        }
        None
    }
}
