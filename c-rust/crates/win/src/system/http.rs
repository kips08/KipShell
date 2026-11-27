//! HTTPS GET over WinHTTP for the weather and lyrics workers (worker threads only: it blocks).

use windows::core::{w, HSTRING};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_OPTION_IPV6_FAST_FALLBACK, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HttpError {
    /// No answer: offline, DNS, TLS, timeout, or a body over the size cap.
    Network,
    /// The server answered with something other than 200.
    Status(u32),
}

struct Handle(*mut std::ffi::c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: closes a WinHTTP handle we opened.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

/// GET `url` (https only) with every WinHTTP timeout at `timeout_ms`; the body as text.
pub fn get(url: &str, timeout_ms: i32, max_bytes: usize) -> Result<String, HttpError> {
    use HttpError::Network;
    let rest = url.strip_prefix("https://").ok_or(Network)?;
    let (host, path) = rest.split_at(rest.find('/').ok_or(Network)?);
    // SAFETY: WinHTTP calls on handles we own (closed by `Handle`); every out-pointer is a local
    // and the read buffer is a local Vec that WinHTTP writes at most `avail` bytes into.
    unsafe {
        let session = Handle(WinHttpOpen(w!("IslandDock/0.1"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0));
        if session.0.is_null() {
            return Err(Network);
        }
        WinHttpSetTimeouts(session.0, timeout_ms, timeout_ms, timeout_ms, timeout_ms).map_err(|_| Network)?;
        // Try IPv4 alongside IPv6: on networks whose IPv6 route is dead (seen on a phone
        // hotspot's NAT64) every request otherwise times out. Ignored before Windows 10 2004.
        let on: u32 = 1;
        let _ = WinHttpSetOption(Some(session.0), WINHTTP_OPTION_IPV6_FAST_FALLBACK, Some(&on.to_ne_bytes()));
        let conn = Handle(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0));
        if conn.0.is_null() {
            return Err(Network);
        }
        let req = Handle(WinHttpOpenRequest(conn.0, w!("GET"), &HSTRING::from(path), None, None, std::ptr::null(), WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE.0)));
        if req.0.is_null() {
            return Err(Network);
        }
        if let Err(e) = WinHttpSendRequest(req.0, None, None, 0, 0, 0).and_then(|_| WinHttpReceiveResponse(req.0, std::ptr::null_mut())) {
            eprintln!("http: {host} failed: {e}");
            return Err(Network);
        }
        let (mut status, mut size) = (0u32, std::mem::size_of::<u32>() as u32);
        WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut status as *mut u32 as _), &mut size, std::ptr::null_mut())
            .map_err(|_| Network)?;
        if status != 200 {
            return Err(HttpError::Status(status));
        }
        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(req.0, &mut avail).map_err(|_| Network)?;
            if avail == 0 {
                break;
            }
            if body.len() + avail as usize > max_bytes {
                return Err(Network);
            }
            let mut chunk = vec![0u8; avail as usize];
            let mut read = 0u32;
            WinHttpReadData(req.0, chunk.as_mut_ptr() as _, avail, &mut read).map_err(|_| Network)?;
            body.extend_from_slice(&chunk[..read as usize]);
        }
        String::from_utf8(body).map_err(|_| Network)
    }
}
