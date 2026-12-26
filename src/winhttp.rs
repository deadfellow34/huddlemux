//! Dependency-free Windows CLI transport. The desktop has its own rustls transport.
//! Only the synchronous request thread owns WinHTTP handles and the header buffer.
use huddlemux_core::http::{SILENCE, Transport};
use std::{
    ffi::{CStr, c_void},
    io, ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError, SyncSender},
    },
    thread,
    time::Duration,
};

type Raw = *mut c_void;
#[link(name = "winhttp")]
unsafe extern "system" {
    fn WinHttpOpen(
        agent: *const u16,
        access: u32,
        proxy: *const u16,
        bypass: *const u16,
        flags: u32,
    ) -> Raw;
    fn WinHttpSetTimeouts(h: Raw, resolve: i32, connect: i32, send: i32, recv: i32) -> i32;
    fn WinHttpConnect(h: Raw, host: *const u16, port: u16, reserved: u32) -> Raw;
    fn WinHttpOpenRequest(
        h: Raw,
        method: *const u16,
        path: *const u16,
        version: *const u16,
        referrer: *const u16,
        accept: *const *const u16,
        flags: u32,
    ) -> Raw;
    fn WinHttpSetOption(h: Raw, option: u32, data: Raw, len: u32) -> i32;
    fn WinHttpSendRequest(
        h: Raw,
        headers: *const u16,
        length: u32,
        data: Raw,
        size: u32,
        total: u32,
        ctx: usize,
    ) -> i32;
    fn WinHttpReceiveResponse(h: Raw, reserved: Raw) -> i32;
    fn WinHttpQueryHeaders(
        h: Raw,
        level: u32,
        name: *const u16,
        buffer: Raw,
        size: *mut u32,
        index: *mut u32,
    ) -> i32;
    fn WinHttpQueryDataAvailable(h: Raw, count: *mut u32) -> i32;
    fn WinHttpReadData(h: Raw, buffer: Raw, n: u32, read: *mut u32) -> i32;
    fn WinHttpCloseHandle(h: Raw) -> i32;
}

struct Handle(Raw);
impl Handle {
    fn new(h: Raw) -> Result<Self, String> {
        check(i32::from(!h.is_null()))?;
        Ok(Self(h))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a successful WinHttpOpen, Connect or OpenRequest created this handle.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn check(ok: i32) -> Result<(), String> {
    if ok == 0 {
        Err(format!(
            "WinHTTP bağlantısı başarısız. {}",
            io::Error::last_os_error()
        ))
    } else {
        Ok(())
    }
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub struct Windows;
enum Part {
    Data(Vec<u8>),
    End(Result<(), String>),
}
struct Endpoint {
    host: String,
    path: &'static str,
    port: u16,
}
impl Endpoint {
    fn parse(url: &CStr) -> Result<Self, String> {
        let (host, path) = match url.to_bytes() {
            b"https://api.openai.com/v1/responses" => ("api.openai.com", "/v1/responses"),
            b"https://api.anthropic.com/v1/messages" => ("api.anthropic.com", "/v1/messages"),
            _ => {
                let url = url
                    .to_str()
                    .ok()
                    .and_then(|s| s.strip_suffix("/rpc"))
                    .ok_or("Desteklenmeyen adres.")?;
                let host = huddlemux_core::remote::endpoint(url)?;
                return Ok(Self {
                    host: host.into(),
                    path: "/rpc",
                    port: huddlemux_core::remote::PORT,
                });
            }
        };
        Ok(Self {
            host: host.into(),
            path,
            port: 443,
        })
    }
    fn request(
        &self,
        headers: Vec<u16>,
        mut body: Vec<u8>,
        tx: &SyncSender<Part>,
        cancel: &AtomicBool,
    ) -> Result<(), String> {
        let body_size = u32::try_from(body.len()).map_err(|_| "İstek çok büyük.")?;
        let secure = 0x0080_0000; // WINHTTP_FLAG_SECURE; use system certificate checks.
        #[cfg(test)]
        let secure = if self.host == "127.0.0.1" { 0 } else { secure };
        // SAFETY: all strings are NUL terminated UTF-16. WinHTTP is synchronous, so the
        // buffers outlive each call. The POST body stays allocated until response receipt.
        // Handles are closed in reverse order. No callbacks or cross-thread handles.
        unsafe {
            let session = Handle::new(WinHttpOpen(
                wide(concat!("Huddlemux/", env!("CARGO_PKG_VERSION"))).as_ptr(),
                if self.path == "/rpc" { 1 } else { 4 },
                ptr::null(),
                ptr::null(),
                0,
            ))?;
            // The last one is the longest silence. A model may think for long
            // before it writes, another Ortak answers at once.
            let silence = if self.path == "/rpc" {
                90
            } else {
                SILENCE as i32
            };
            check(WinHttpSetTimeouts(
                session.0,
                10000,
                15000,
                30000,
                silence * 1000,
            ))?;
            let conn = Handle::new(WinHttpConnect(
                session.0,
                wide(&self.host).as_ptr(),
                self.port,
                0,
            ))?;
            let request = Handle::new(WinHttpOpenRequest(
                conn.0,
                wide("POST").as_ptr(),
                wide(self.path).as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                secure,
            ))?;
            let h = request.0;
            // Do not forward either provider's credential to a redirect target.
            let mut never = 0u32;
            check(WinHttpSetOption(h, 88, ptr::from_mut(&mut never).cast(), 4))?;
            if cancel.load(Ordering::Acquire) {
                return Ok(());
            }
            check(WinHttpSendRequest(
                h,
                headers.as_ptr(),
                u32::MAX,
                body.as_mut_ptr().cast(),
                body_size,
                body_size,
                0,
            ))?;
            check(WinHttpReceiveResponse(h, ptr::null_mut()))?;
            let mut status = 0u32;
            let mut len = 4;
            check(WinHttpQueryHeaders(
                h,
                0x2000_0000 | 19,
                ptr::null(),
                ptr::from_mut(&mut status).cast(),
                &mut len,
                ptr::null_mut(),
            ))?;
            if !(200..300).contains(&status) {
                return Err(huddlemux_core::http::status_message(status as u16));
            }
            while !cancel.load(Ordering::Acquire) {
                let mut count = 0;
                check(WinHttpQueryDataAvailable(h, &mut count))?;
                if count == 0 {
                    break;
                }
                let mut chunk = vec![0u8; count.min(16384) as usize];
                let mut got = 0;
                check(WinHttpReadData(
                    h,
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as u32,
                    &mut got,
                ))?;
                if got == 0 {
                    break;
                }
                chunk.truncate(got as usize);
                if tx.send(Part::Data(chunk)).is_err() {
                    break;
                }
            }
        }
        Ok(())
    }
    fn stream(
        self,
        headers: &[String],
        body: &str,
        sink: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        if headers.iter().any(|s| s.contains(['\n', '\r', '\0'])) {
            return Err("Geçersiz HTTP başlığı.".into());
        }
        let headers = wide(&(headers.join("\r\n") + "\r\n"));
        let body = body.as_bytes().to_owned();
        let (tx, rx) = mpsc::sync_channel(8);
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        thread::Builder::new()
            .name("huddlemux-https".into())
            .spawn(move || {
                let done = self.request(headers, body, &tx, &stop);
                let _ = tx.send(Part::End(done));
            })
            .map_err(|e| e.to_string())?;
        loop {
            let keep = match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(Part::Data(bytes)) => sink(&bytes),
                Ok(Part::End(result)) => return result,
                Err(RecvTimeoutError::Timeout) => sink(&[]),
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("HTTP bağlantısı kesildi.".into());
                }
            };
            if !keep {
                cancelled.store(true, Ordering::Release);
                return Err("İstek durduruldu.".into());
            }
        }
    }
}
impl Transport for Windows {
    fn post(
        &mut self,
        url: &CStr,
        headers: &[String],
        body: &str,
        sink: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        Endpoint::parse(url)?.stream(headers, body, sink)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };
    #[test]
    fn windows_cli_does_not_follow_arbitrary_addresses_or_headers() {
        assert!(Endpoint::parse(c"http://api.openai.com/v1/responses").is_err());
        let server = Endpoint::parse(c"https://pc.example.ts.net:8743/rpc").unwrap();
        assert_eq!(
            (server.host.as_str(), server.port, server.path),
            ("pc.example.ts.net", 8743, "/rpc")
        );
        assert!(Endpoint::parse(c"https://pc.example.ts.net.attacker.com:8743/rpc").is_err());
        assert!(Endpoint::parse(c"https://pc.example.ts.net:8743/other").is_err());
        let e = Endpoint::parse(c"https://api.anthropic.com/v1/messages").unwrap();
        assert!(
            e.stream(&["Hello: value\r\nOther: bad".into()], "", &mut |_| true)
                .is_err()
        );
    }
    #[test]
    fn windows_cli_streams_before_response_finishes() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        let peer = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut data = vec![];
            while !data.ends_with(b"\r\n\r\n{}") {
                let mut b = [0u8; 1];
                stream.read_exact(&mut b).unwrap();
                data.push(b[0]);
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nabc")
                .unwrap();
            rx.recv_timeout(Duration::from_secs(5)).unwrap();
            stream.write_all(b"def").unwrap();
        });
        let mut bytes = vec![];
        Endpoint {
            host: "127.0.0.1".into(),
            path: "/",
            port,
        }
        .stream(&["Content-Type: application/json".into()], "{}", &mut |s| {
            if !s.is_empty() && bytes.is_empty() {
                tx.send(()).unwrap();
            }
            bytes.extend_from_slice(s);
            true
        })
        .unwrap();
        peer.join().unwrap();
        assert_eq!(bytes, b"abcdef");
    }
}
