//! A small blocking HTTPS GET over WinHTTP, for background threads only
//! (the release check). Nothing here runs on the UI
//! thread, and nothing is sent beyond the request line and headers.

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;

/// Largest body accepted, so a misbehaving server cannot exhaust memory.
const BODY_LIMIT: usize = 8 * 1024 * 1024;

/// A finished response.
pub struct Response {
    pub status: u32,
    pub body: Vec<u8>,
}

impl Response {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Owns a WinHTTP handle and closes it when dropped.
struct Handle(*mut core::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        let raw = std::mem::replace(&mut self.0, std::ptr::null_mut());
        if raw.is_null() {
            return;
        }
        // Nothing useful to do if closing fails.
        let _ = unsafe { WinHttpCloseHandle(raw) };
    }
}

fn open(raw: *mut core::ffi::c_void, what: &str) -> Result<Handle, String> {
    if raw.is_null() {
        Err(format!("{what} failed ({})", windows::core::Error::from_win32().code().0))
    } else {
        Ok(Handle(raw))
    }
}

/// Split `https://host[:port]/path?query` into its parts.
fn split_url(url: &str) -> Option<(bool, String, u16, String)> {
    let (secure, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else {
        (false, url.strip_prefix("http://")?)
    };
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let default_port = if secure { 443 } else { 80 };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().ok()?),
        None => (authority, default_port),
    };
    if host.is_empty() {
        return None;
    }
    Some((secure, host.to_owned(), port, path.to_owned()))
}

/// GET `url` with extra header lines (each "Name: value"), waiting at most
/// `timeout_ms` for each network step.
pub fn get(url: &str, headers: &[&str], timeout_ms: i32) -> Result<Response, String> {
    let (secure, host, port, path) = split_url(url).ok_or_else(|| format!("not a web address: {url}"))?;
    let agent = HSTRING::from(format!("Waqt/{}", crate::identity::VERSION));
    unsafe {
        let session = open(
            WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0),
            "WinHttpOpen",
        )?;
        let _ = WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms);
        let connection = open(WinHttpConnect(session.0, &HSTRING::from(host), port, 0), "WinHttpConnect")?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let request = open(
            WinHttpOpenRequest(
                connection.0,
                &HSTRING::from("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                flags,
            ),
            "WinHttpOpenRequest",
        )?;
        let extra: Vec<u16> = headers.iter().flat_map(|h| h.encode_utf16().chain("\r\n".encode_utf16())).collect();
        let extra = (!extra.is_empty()).then_some(extra.as_slice());
        WinHttpSendRequest(request.0, extra, None, 0, 0, 0).map_err(|e| format!("send: {e}"))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|e| format!("receive: {e}"))?;

        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let _ = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut _),
            &mut size,
            std::ptr::null_mut(),
        );

        let mut body = Vec::new();
        loop {
            let mut ready = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut ready).map_err(|e| format!("read: {e}"))?;
            if ready == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + ready as usize, 0);
            let mut got = 0u32;
            WinHttpReadData(request.0, body[start..].as_mut_ptr() as *mut _, ready, &mut got).map_err(|e| format!("read: {e}"))?;
            body.truncate(start + got as usize);
            if body.len() > BODY_LIMIT {
                return Err("response too large".into());
            }
        }
        Ok(Response { status, body })
    }
}

/// Percent-encode one query value.
pub fn encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_split_into_their_parts() {
        let (secure, host, port, path) = split_url("https://api.github.com/repos/x?y=1").unwrap();
        assert!(secure);
        assert_eq!((host.as_str(), port, path.as_str()), ("api.github.com", 443, "/repos/x?y=1"));
        let (secure, host, port, path) = split_url("http://localhost:8080").unwrap();
        assert!(!secure);
        assert_eq!((host.as_str(), port, path.as_str()), ("localhost", 8080, "/"));
        assert!(split_url("ftp://x").is_none());
    }

    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(encode("Al Fātiḥa & co"), "Al%20F%C4%81ti%E1%B8%A5a%20%26%20co");
    }
}
