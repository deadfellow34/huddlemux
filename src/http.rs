//! In-process HTTPS. Resolve the OS libcurl only when the user chooses API mode.
//! This keeps the dashboard and subscription clients usable without a TLS library.
use std::ffi::{CStr, CString, c_char, c_int, c_long, c_void};
use std::sync::OnceLock;
type Handle = *mut c_void;
type Set = unsafe extern "C" fn(Handle, c_int, ...) -> c_int;
type Get = unsafe extern "C" fn(Handle, c_int, ...) -> c_int;
struct Library {
    init: unsafe extern "C" fn() -> Handle,
    reset: unsafe extern "C" fn(Handle),
    close: unsafe extern "C" fn(Handle),
    perform: unsafe extern "C" fn(Handle) -> c_int,
    append: unsafe extern "C" fn(Handle, *const c_char) -> Handle,
    free: unsafe extern "C" fn(Handle),
    set: Set,
    get: Get,
}
#[cfg(unix)]
fn load() -> Option<Library> {
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> Handle;
        fn dlsym(handle: Handle, name: *const c_char) -> Handle;
    }
    #[cfg(target_os = "macos")]
    let name = c"/usr/lib/libcurl.4.dylib";
    #[cfg(not(target_os = "macos"))]
    let name = c"libcurl.so.4";
    // SAFETY: name is NUL-terminated. The handle remains open for process lifetime.
    let lib = unsafe { dlopen(name.as_ptr(), 2) };
    if lib.is_null() {
        return None;
    }
    macro_rules! symbol {
        ($name:expr,$ty:ty) => {{
            // SAFETY: these signatures follow the stable libcurl easy.h/curl.h C ABI.
            let ptr = unsafe { dlsym(lib, $name.as_ptr()) };
            if ptr.is_null() {
                return None;
            }
            // SAFETY: the symbol was resolved in the loaded library and checked above.
            unsafe { std::mem::transmute::<Handle, $ty>(ptr) }
        }};
    }
    let initialize = symbol!(c"curl_global_init", unsafe extern "C" fn(c_long) -> c_int);
    // SAFETY: OnceLock runs this only once, with CURL_GLOBAL_DEFAULT.
    if unsafe { initialize(3) } != 0 {
        return None;
    }
    Some(Library {
        init: symbol!(c"curl_easy_init", unsafe extern "C" fn() -> Handle),
        reset: symbol!(c"curl_easy_reset", unsafe extern "C" fn(Handle)),
        close: symbol!(c"curl_easy_cleanup", unsafe extern "C" fn(Handle)),
        perform: symbol!(c"curl_easy_perform", unsafe extern "C" fn(Handle) -> c_int),
        append: symbol!(
            c"curl_slist_append",
            unsafe extern "C" fn(Handle, *const c_char) -> Handle
        ),
        free: symbol!(c"curl_slist_free_all", unsafe extern "C" fn(Handle)),
        set: symbol!(c"curl_easy_setopt", Set),
        get: symbol!(c"curl_easy_getinfo", Get),
    })
}
#[cfg(not(unix))]
fn load() -> Option<Library> {
    None
}

pub struct Client {
    lib: &'static Library,
    handle: Handle,
    /// `SILENCE`, but for the tests.
    silence: u64,
}
/// Seconds without a byte after which an answer counts as lost. The whole answer
/// has no limit: a model may think and write for long, and the user can stop it.
pub const SILENCE: u64 = 300;
impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: this Client owns one successfully initialized easy handle.
        unsafe { (self.lib.close)(self.handle) }
    }
}

struct Sink<'a>(&'a mut dyn FnMut(&[u8]) -> bool);
extern "C" fn receive(ptr: *mut c_char, size: usize, count: usize, data: Handle) -> usize {
    let Some(len) = size.checked_mul(count) else {
        return 0;
    };
    if len == 0 || len > isize::MAX as usize || ptr.is_null() || data.is_null() {
        return 0;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: libcurl supplies len readable bytes. data points at the exclusive
        // stack sink for this synchronous perform call; bytes do not escape it.
        let sink = unsafe { &mut *data.cast::<Sink<'_>>() };
        let chunk = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) };
        if (sink.0)(chunk) { len } else { 0 }
    }))
    .unwrap_or(0)
}
// libcurl may invoke this while it has no body bytes to deliver. An empty
// slice lets the synchronous UI handle keystrokes and cancellation during a wait.
extern "C" fn tick(data: Handle, _: i64, _: i64, _: i64, _: i64) -> c_int {
    if data.is_null() {
        return 1;
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: callbacks are serialized on the calling thread until perform returns.
        let sink = unsafe { &mut *data.cast::<Sink<'_>>() };
        c_int::from(!(sink.0)(&[]))
    }))
    .unwrap_or(1)
}
impl Client {
    pub fn new() -> Result<Self, String> {
        static LIB: OnceLock<Option<Library>> = OnceLock::new();
        let lib = LIB
            .get_or_init(load)
            .as_ref()
            .ok_or("Sistemin libcurl kitaplığı bulunamadı. API bağlantısı açılamıyor.")?;
        // SAFETY: the global library was initialized successfully.
        let handle = unsafe { (lib.init)() };
        if handle.is_null() {
            return Err("HTTPS başlatılamadı.".into());
        }
        let silence = SILENCE;
        Ok(Self {
            lib,
            handle,
            silence,
        })
    }
    pub fn post(
        &mut self,
        url: &CStr,
        headers: &[String],
        body: &str,
        on_data: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        self.send(url, headers, Some(body), on_data)
    }
    /// Reads a page that counts as lost after so many seconds without a byte.
    pub fn get(
        &mut self,
        url: &CStr,
        headers: &[String],
        silence: u64,
        on_data: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        let usual = std::mem::replace(&mut self.silence, silence);
        let done = self.send(url, headers, None, on_data);
        self.silence = usual;
        done
    }
    /// A POST with a body, or a GET without one.
    fn send(
        &mut self,
        url: &CStr,
        headers: &[String],
        body: Option<&str>,
        on_data: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        let mut sink = Sink(on_data);
        let h = self.handle;
        let lib = self.lib;
        let mut list = std::ptr::null_mut();
        let mut status: c_long = 0;
        let mut error = 0;
        let headers = headers
            .iter()
            .map(|s| CString::new(s.as_str()).map_err(|_| "Geçersiz HTTP başlığı"))
            .collect::<Result<Vec<_>, _>>()?;
        // SAFETY: each option passes its documented ABI type. libcurl copies header
        // strings and borrows the list, sink and body until perform returns. Reset
        // removes all borrowed pointers before the list or request data is dropped.
        unsafe {
            for field in &headers {
                let p = (lib.append)(list, field.as_ptr());
                if p.is_null() {
                    (lib.free)(list);
                    return Err("HTTP başlığı oluşturulamadı.".into());
                }
                list = p;
            }
            let set = lib.set;
            if url.to_bytes().ends_with(b"/rpc") {
                error |= set(h, 10177, c"*".as_ptr()); // CURLOPT_NOPROXY for tailnet traffic
            }
            error |= set(h, 10002, url.as_ptr()); // URL
            error |= set(h, 10023, list); // HTTPHEADER
            if let Some(body) = body {
                error |= set(h, 60, body.len() as c_long); // POSTFIELDSIZE
                error |= set(h, 10015, body.as_ptr()); // POSTFIELDS
            }
            let data = (&mut sink as *mut Sink<'_>).cast::<c_void>();
            error |= set(h, 10001, data);
            error |= set(h, 10057, data); // XFERINFODATA
            error |= set(
                h,
                20219,
                tick as extern "C" fn(Handle, i64, i64, i64, i64) -> c_int,
            );
            error |= set(h, 43, 0 as c_long); // NOPROGRESS
            error |= set(
                h,
                20011,
                receive as extern "C" fn(*mut c_char, usize, usize, Handle) -> usize,
            );
            let silence = self.silence as c_long;
            for (option, value) in [(45, 1), (78, 15), (19, 1), (20, silence), (99, 1)] {
                // fail on HTTP errors, connect timeout, less than a byte in a
                // second for so many seconds, NOSIGNAL
                error |= set(h, option, value as c_long);
            }
            if error == 0 {
                error = (lib.perform)(h);
                (lib.get)(h, 0x200002, &mut status as *mut c_long); // CURLINFO_RESPONSE_CODE
            }
            (lib.reset)(h); // keeps the connection pool for the next turn
            (lib.free)(list);
        }
        match status {
            300.. => Err(status_message(status as u16)),
            200..=299 if error == 0 => Ok(()),
            _ => Err(format!("HTTPS bağlantısı tamamlanamadı (libcurl {error}).")),
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
    };
    #[test]
    fn streams_a_post_without_a_subprocess() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = CString::new(format!("http://{}/test", l.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = l.accept().unwrap();
            let mut r = BufReader::new(&conn);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(r.read_line(&mut headers).unwrap() > 0)
            }
            assert!(headers.starts_with("POST /test ") && headers.contains("X-Test: yes"));
            let mut body = [0; 4];
            r.read_exact(&mut body).unwrap();
            assert_eq!(&body, b"body");
            conn.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
            )
            .unwrap();
        });
        let mut data = Vec::new();
        Client::new()
            .unwrap()
            .post(&url, &["X-Test: yes".into()], "body", &mut |b| {
                data.extend_from_slice(b);
                true
            })
            .unwrap();
        server.join().unwrap();
        assert_eq!(data, b"hello")
    }
    #[test]
    fn a_page_is_read_without_a_body() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = CString::new(format!("http://{}/page", l.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            ["POST /page ", "GET /page ", "POST /page "].map(|first| {
                let (mut conn, _) = l.accept().unwrap();
                let mut r = BufReader::new(&conn);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(r.read_line(&mut headers).unwrap() > 0)
                }
                assert!(headers.starts_with(first), "{headers}");
                let sends = headers.contains("Content-Length: 4");
                let mut body = [0; 4];
                if sends {
                    r.read_exact(&mut body).unwrap()
                }
                conn.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                )
                .unwrap();
                sends
            })
        });
        let mut client = Client::new().unwrap();
        let mut data = Vec::new();
        let mut keep = |b: &[u8]| {
            data.extend_from_slice(b);
            true
        };
        // Neither leaves anything behind for the next request.
        client.post(&url, &[], "body", &mut keep).unwrap();
        client.get(&url, &[], 5, &mut keep).unwrap();
        client.post(&url, &[], "body", &mut keep).unwrap();
        assert_eq!(server.join().unwrap(), [true, false, true]);
        assert_eq!((data.as_slice(), client.silence), (&b"okokok"[..], SILENCE));
    }
    /// An answer may take as long as it needs while something still arrives.
    #[test]
    fn only_silence_ends_a_long_answer() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = CString::new(format!("http://{}/test", l.local_addr().unwrap())).unwrap();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = l.accept().unwrap();
            let head = b"HTTP/1.1 200 OK\r\nContent-Length: 40\r\nConnection: close\r\n\r\n";
            conn.write_all(head).unwrap();
            for _ in 0..10 {
                conn.write_all(b"slow").unwrap();
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
            // The second request gets no answer at all.
            let (conn, _) = l.accept().unwrap();
            conn
        });
        let mut client = Client::new().unwrap();
        client.silence = 2;
        let mut data = Vec::new();
        client
            .post(&url, &[], "", &mut |b| {
                data.extend_from_slice(b);
                true
            })
            .unwrap();
        assert_eq!(data.len(), 40);
        let time = std::time::Instant::now();
        let error = client.post(&url, &[], "", &mut |_| true).unwrap_err();
        assert!(error.contains("libcurl 28"), "{error}");
        assert!(time.elapsed() < std::time::Duration::from_secs(20));
        drop(server.join().unwrap());
    }
}

pub fn status_message(code: u16) -> String {
    match code {
        401 | 403 => {
            format!("API erişimi reddedildi (HTTP {code}). Anahtarı ve model erişimini kontrol et.")
        }
        429 => "API limiti veya kredi sınırı aşıldı (HTTP 429).".into(),
        _ => format!(
            "API isteği başarısız (HTTP {code}). Model adını ve bağlam uzunluğunu kontrol et."
        ),
    }
}
pub(crate) fn failure(message: &str) -> Option<crate::failure::Failure> {
    [401, 403, 429]
        .into_iter()
        .find(|&code| message == status_message(code))
        .map(|code| {
            use crate::failure::{Failure, Kind};
            Failure::of(match code {
                401 => Kind::Login,
                429 => Kind::Limit,
                _ => Kind::Refused,
            })
        })
}
pub trait Transport {
    fn post(
        &mut self,
        url: &CStr,
        headers: &[String],
        body: &str,
        on_data: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String>;
}
impl Transport for Client {
    fn post(
        &mut self,
        url: &CStr,
        headers: &[String],
        body: &str,
        on_data: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        self.post(url, headers, body, on_data)
    }
}
