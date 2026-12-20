use std::ffi::c_void;
use std::ptr;

type HInternet = *mut c_void;

const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
const WINHTTP_ADDREQ_FLAG_ADD: u32 = 0x2000_0000;
const WINHTTP_ADDREQ_FLAG_REPLACE: u32 = 0x8000_0000;
const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
const WINHTTP_QUERY_CUSTOM: u32 = 65535;
const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
const WINHTTP_OPTION_URL: u32 = 34;

#[link(name = "winhttp")]
extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access_type: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> HInternet;
    fn WinHttpConnect(session: HInternet, server: *const u16, port: u16, reserved: u32) -> HInternet;
    fn WinHttpOpenRequest(
        connect: HInternet,
        verb: *const u16,
        object: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> HInternet;
    fn WinHttpSetTimeouts(
        handle: HInternet,
        resolve: i32,
        connect: i32,
        send: i32,
        receive: i32,
    ) -> i32;
    fn WinHttpAddRequestHeaders(
        request: HInternet,
        headers: *const u16,
        len: u32,
        modifiers: u32,
    ) -> i32;
    fn WinHttpSendRequest(
        request: HInternet,
        headers: *const u16,
        headers_len: u32,
        optional: *const c_void,
        optional_len: u32,
        total_len: u32,
        context: usize,
    ) -> i32;
    fn WinHttpWriteData(
        request: HInternet,
        buffer: *const c_void,
        to_write: u32,
        written: *mut u32,
    ) -> i32;
    fn WinHttpReceiveResponse(request: HInternet, reserved: *mut c_void) -> i32;
    fn WinHttpQueryHeaders(
        request: HInternet,
        info_level: u32,
        name: *const u16,
        buffer: *mut c_void,
        buffer_len: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpQueryOption(
        handle: HInternet,
        option: u32,
        buffer: *mut c_void,
        buffer_len: *mut u32,
    ) -> i32;
    fn WinHttpReadData(
        request: HInternet,
        buffer: *mut c_void,
        to_read: u32,
        read: *mut u32,
    ) -> i32;
    fn WinHttpCloseHandle(handle: HInternet) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLastError() -> u32;
}

struct Handle(HInternet);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub struct ResponseMeta {
    pub status: u16,
    pub final_url: String,
    pub content_type: String,
    pub content_length: Option<u64>,
    pub content_range: String,
    pub etag: String,
}

pub struct Response {
    pub meta: ResponseMeta,
    pub body: Vec<u8>,
}

pub struct ParsedUrl<'a> {
    pub https: bool,
    pub host: &'a str,
    pub port: u16,
    pub path: &'a str,
}

pub fn parse_url(url: &str) -> Result<ParsedUrl<'_>, String> {
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(format!("unsupported URL scheme: {url}"));
    };
    let (authority, path) = match rest.find(['/', '?']) {
        Some(idx) => {
            if rest.as_bytes()[idx] == b'?' {
                (&rest[..idx], &rest[idx..])
            } else {
                (&rest[..idx], &rest[idx..])
            }
        }
        None => (rest, "/"),
    };
    let (host, port) = if let Some((h, p)) = authority.rsplit_once(':') {
        if !h.contains(']') || authority.starts_with('[') {
            let parsed = p.parse::<u16>().map_err(|_| format!("invalid port in {url}"))?;
            (h.trim_matches(['[', ']']), parsed)
        } else {
            (authority, if https { 443 } else { 80 })
        }
    } else {
        (authority, if https { 443 } else { 80 })
    };
    if host.is_empty() {
        return Err(format!("missing host in {url}"));
    }
    Ok(ParsedUrl { https, host, port, path })
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide_bytes(buf: &[u8]) -> String {
    let u16s: Vec<u16> = buf
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&v| v != 0)
        .collect();
    String::from_utf16_lossy(&u16s)
}

fn win_err(step: &str) -> String {
    let code = unsafe { GetLastError() };
    format!("HTTP {step} failed (Win32 error {code})")
}

fn query_custom_header(req: HInternet, name: &str) -> String {
    let wname = to_wide(name);
    let mut len = 0u32;
    unsafe {
        WinHttpQueryHeaders(req, WINHTTP_QUERY_CUSTOM, wname.as_ptr(), ptr::null_mut(), &mut len, ptr::null_mut());
    }
    if len == 0 {
        return String::new();
    }
    let mut buf = vec![0u8; len as usize];
    let ok = unsafe {
        WinHttpQueryHeaders(
            req,
            WINHTTP_QUERY_CUSTOM,
            wname.as_ptr(),
            buf.as_mut_ptr().cast(),
            &mut len,
            ptr::null_mut(),
        )
    };
    if ok == 0 { String::new() } else { from_wide_bytes(&buf[..len as usize]) }
}

fn query_final_url(req: HInternet, fallback: &str) -> String {
    let mut len = 0u32;
    unsafe {
        WinHttpQueryOption(req, WINHTTP_OPTION_URL, ptr::null_mut(), &mut len);
    }
    if len == 0 {
        return fallback.to_owned();
    }
    let mut buf = vec![0u8; len as usize];
    let ok = unsafe {
        WinHttpQueryOption(req, WINHTTP_OPTION_URL, buf.as_mut_ptr().cast(), &mut len)
    };
    if ok == 0 { fallback.to_owned() } else { from_wide_bytes(&buf[..len as usize]) }
}

pub fn request_stream<F>(
    method: &str,
    url: &str,
    user_agent: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout_ms: i32,
    mut on_chunk: F,
) -> Result<ResponseMeta, String>
where
    F: FnMut(&ResponseMeta, &[u8]) -> Result<(), String>,
{
    let parsed = parse_url(url)?;
    let path_owned = if parsed.path.starts_with('?') {
        format!("/{}", parsed.path)
    } else {
        parsed.path.to_owned()
    };
    let w_ua = to_wide(user_agent);
    let session = unsafe {
        let h = WinHttpOpen(w_ua.as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, ptr::null(), ptr::null(), 0);
        if h.is_null() {
            WinHttpOpen(w_ua.as_ptr(), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, ptr::null(), ptr::null(), 0)
        } else {
            h
        }
    };
    if session.is_null() {
        return Err(win_err("open"));
    }
    let session = Handle(session);

    let w_host = to_wide(parsed.host);
    let conn = Handle(unsafe { WinHttpConnect(session.0, w_host.as_ptr(), parsed.port, 0) });
    if conn.0.is_null() {
        return Err(win_err("connect"));
    }

    let w_method = to_wide(method);
    let w_path = to_wide(&path_owned);
    let flags = if parsed.https { WINHTTP_FLAG_SECURE } else { 0 };
    let req = Handle(unsafe {
        WinHttpOpenRequest(
            conn.0,
            w_method.as_ptr(),
            w_path.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            flags,
        )
    });
    if req.0.is_null() {
        return Err(win_err("open_request"));
    }

    unsafe {
        WinHttpSetTimeouts(req.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
    }

    for (k, v) in headers {
        let line = to_wide(&format!("{k}: {v}\r\n"));
        unsafe {
            WinHttpAddRequestHeaders(
                req.0,
                line.as_ptr(),
                u32::MAX,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }
    }

    let payload = body.unwrap_or(&[]);
    let total_len = u32::try_from(payload.len()).map_err(|_| "request body too large".to_owned())?;
    let sent = unsafe {
        WinHttpSendRequest(req.0, ptr::null(), 0, ptr::null(), 0, total_len, 0)
    };
    if sent == 0 {
        return Err(win_err("send"));
    }

    let mut offset = 0usize;
    while offset < payload.len() {
        let mut written = 0u32;
        let slice = &payload[offset..];
        let ok = unsafe {
            WinHttpWriteData(req.0, slice.as_ptr().cast(), slice.len() as u32, &mut written)
        };
        if ok == 0 {
            return Err(win_err("write"));
        }
        offset += written as usize;
    }

    if unsafe { WinHttpReceiveResponse(req.0, ptr::null_mut()) } == 0 {
        return Err(win_err("receive"));
    }

    let mut status = 0u32;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    unsafe {
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut status_len,
            ptr::null_mut(),
        );
    }

    let content_length = query_custom_header(req.0, "Content-Length").trim().parse::<u64>().ok();
    let meta = ResponseMeta {
        status: status as u16,
        final_url: query_final_url(req.0, url),
        content_type: query_custom_header(req.0, "Content-Type"),
        content_length,
        content_range: query_custom_header(req.0, "Content-Range"),
        etag: query_custom_header(req.0, "Etag"),
    };

    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let mut read = 0u32;
        let ok = unsafe {
            WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut read)
        };
        if ok == 0 {
            return Err(win_err("read"));
        }
        if read == 0 {
            break;
        }
        on_chunk(&meta, &buf[..read as usize])?;
    }

    Ok(meta)
}

pub fn request(
    method: &str,
    url: &str,
    user_agent: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    timeout_ms: i32,
) -> Result<Response, String> {
    let mut out = Vec::new();
    let meta = request_stream(method, url, user_agent, headers, body, timeout_ms, |_, chunk| {
        out.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok(Response { meta, body: out })
}
