//! Questions to the assistant: something is sent, and the answer is heard while it is being made.
use super::{request_path, Handle};
use windows::core::*;
use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::Networking::WinHttp::*;

/// `hear` returns whether it wants more. The status, and what came with it when that is not 200.
pub fn post(url: &str, headers: &[(&str, &str)], body: &[u8], mut hear: impl FnMut(&[u8]) -> bool) -> Result<(u32, Vec<u8>)> {
    // Only https, and only whole addresses.
    let rest = url.strip_prefix("https://").ok_or(Error::from(E_INVALIDARG))?;
    let host = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    let (name, port) = match host.rsplit_once(':') {
        Some((n, p)) => (n, p.parse::<u16>().map_err(|_| Error::from(E_INVALIDARG))?),
        None => (host, 443),
    };
    if name.is_empty() || name.contains('@') {
        return Err(E_INVALIDARG.into());
    }
    let path = HSTRING::from_wide(&request_path(&rest[host.len()..].encode_utf16().collect::<Vec<_>>()));
    unsafe {
        let agent = HSTRING::from(concat!("Smooth/", env!("CARGO_PKG_VERSION")));
        let s = Handle::new(WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, None, None, 0))?;
        // Finding, reaching, sending to and hearing from the server. It may think for a while.
        WinHttpSetTimeouts(s.0, 5_000, 10_000, 60_000, 120_000)?;
        let c = Handle::new(WinHttpConnect(s.0, &HSTRING::from(name), port, 0))?;
        let r = Handle::new(WinHttpOpenRequest(c.0, w!("POST"), &path, None, None, std::ptr::null(), WINHTTP_FLAG_SECURE))?;
        // What is sent along is meant for this server only.
        WinHttpSetOption(Some(r.0), WINHTTP_OPTION_REDIRECT_POLICY, Some(&WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes()))?;
        for (k, v) in headers {
            WinHttpAddRequestHeaders(r.0, &format!("{k}: {v}\r\n").encode_utf16().collect::<Vec<_>>(), WINHTTP_ADDREQ_FLAG_ADD)?;
        }
        let n = body.len() as u32;
        WinHttpSendRequest(r.0, None, Some(body.as_ptr() as _), n, n, 0)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut())?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, None, Some(&mut code as *mut _ as _), &mut n, std::ptr::null_mut())?;
        let (mut wrong, mut b) = (vec![], [0u8; 16384]);
        loop {
            // Reading waits until the buffer is full; this only until there is something.
            let mut n = 0;
            WinHttpQueryDataAvailable(r.0, &mut n)?;
            let want = n.min(b.len() as u32);
            if want == 0 {
                break;
            }
            WinHttpReadData(r.0, b.as_mut_ptr() as _, want, &mut n)?;
            let got = &b[..n as usize];
            if code != 200 {
                wrong.extend_from_slice(got);
            }
            if n == 0 || wrong.len() > 1 << 16 || code == 200 && !hear(got) {
                break;
            }
        }
        Ok((code, wrong))
    }
}

#[cfg(test)]
mod tests {
    use super::post;
    #[test]
    fn only_whole_https_addresses() {
        for url in ["http://example.com/a", "", "https://", "https://a@b.c/", "https://a.b:x/"] {
            assert!(post(url, &[("k", "v")], b"x", |_| true).is_err(), "{url}");
        }
    }
}
