use super::{
    BAD, MAX_BODY, MAX_RESPONSE, Transport,
    code::{self, Brake, Verdict},
    proxy,
    sessions::Board,
    shots,
};
use crate::json::quote;
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
pub fn random_code() -> Result<String, String> {
    let mut raw = [0u8; 12];
    #[cfg(unix)]
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut raw))
        .map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        unsafe extern "system" {
            fn BCryptGenRandom(
                alg: *mut std::ffi::c_void,
                buf: *mut u8,
                size: u32,
                flags: u32,
            ) -> i32;
        }
        // SAFETY: the system RNG uses a null provider with flag 2. raw is writable for its whole length.
        if unsafe { BCryptGenRandom(std::ptr::null_mut(), raw.as_mut_ptr(), raw.len() as u32, 2) }
            != 0
        {
            return Err("Paylaşım kodu üretilemedi.".into());
        }
    }
    #[cfg(not(any(unix, windows)))]
    return Err("Bu platformda paylaşım desteklenmiyor.".into());
    Ok(raw.iter().map(|b| format!("{b:02x}")).collect())
}
pub enum Page {
    Denied,
    Conflict,
    Asset(&'static str, &'static str),
    Json(String, Option<String>),
    Events(Box<dyn FnMut() -> Option<String> + Send>),
}
pub trait Web: Send + Sync {
    fn deadline(&self, _end: Instant) {}
    /// Preflight the larger message budget. The handler rechecks all rights
    /// and the exact conversation after reading the request.
    fn allows_upload(&self, _headers: &HashMap<String, &str>) -> bool {
        false
    }
    fn request(&self, path: &str, headers: &HashMap<String, &str>, body: &[u8]) -> Page;
    fn revoke(&self);
}
/// Default share lifetime (8 hours); can be overridden with `--hours`.
const LIFE: Duration = Duration::from_secs(8 * 3600);
/// So many connections at once: two streams for each device that may be in, and what they ask.
const OPEN: usize = 24;
static UPLOADS: std::sync::LazyLock<shots::Turns> = std::sync::LazyLock::new(Default::default);
/// Shows a note of the page when the browser wants that done beside the page.
pub const WORKER: &str = include_str!("worker.js");
pub const MANIFEST: &str = r##"{"name":"Huddlemux","short_name":"Huddlemux","start_url":"/","display":"standalone","background_color":"#1c1e20","theme_color":"#1c1e20"}"##;
pub struct Host {
    cleaned: Arc<AtomicBool>,
    end: Instant,
    pub url: String,
    code: String,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
    told: Arc<Mutex<Vec<String>>>,
}
impl Host {
    pub fn start(
        dir: PathBuf,
        all: bool,
        write: bool,
        transport: Transport,
    ) -> Result<Self, String> {
        Self::start_for(dir, all, write, false, transport, LIFE)
    }
    pub fn start_for(
        dir: PathBuf,
        all: bool,
        write: bool,
        approve: bool,
        transport: Transport,
        life: Duration,
    ) -> Result<Self, String> {
        let board = Board::new(dir.clone(), all, write, transport)?.approving(approve);
        let told = board.told.clone();
        let stop = board.stop.clone();
        let code = code::short()?;
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let (proxy, url, login) = proxy::open(
            &dir,
            listener.local_addr().map_err(|e| e.to_string())?.port(),
        )?;
        let mut host = Self::run(
            listener,
            proxy,
            Service {
                stop,
                board: Some(board),
                web: None,
                login,
                url,
                code,
                brake: Brake::default(),
                open: AtomicUsize::new(0),
                following: AtomicUsize::new(0),
                seen: Mutex::default(),
                patience: PATIENCE,
            },
            None,
            life,
        )?;
        host.told = told;
        Ok(host)
    }
    /// What pages have answered since the last look, for the terminal.
    pub fn told(&self) -> Vec<String> {
        self.told
            .lock()
            .map_or(Vec::new(), |mut told| std::mem::take(&mut *told))
    }
    pub fn shared(plan: proxy::Plan, web: Arc<dyn Web>) -> Result<Self, String> {
        let listener = plan.listener.try_clone().map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let proxy = plan.launch()?;
        let local = plan.local;
        let login = plan.login.clone();
        let host = Self::run(
            listener,
            proxy,
            Service {
                stop: Arc::default(),
                board: None,
                web: Some(web),
                login: plan.login.clone(),
                url: plan.url.clone(),
                code: String::new(),
                brake: Brake::default(),
                open: AtomicUsize::new(0),
                following: AtomicUsize::new(0),
                seen: Mutex::default(),
                patience: PATIENCE,
            },
            Some(plan),
            LIFE,
        )?;
        // Test the loopback HTTP stack with the public landing page. This does
        // not authenticate a device or constitute an external TLS check.
        let check = || -> io::Result<bool> {
            let mut stream = TcpStream::connect(("127.0.0.1", local))?;
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            write!(
                stream,
                "GET / HTTP/1.1\r\nHost: {}\r\nTailscale-User-Login: {login}\r\n\r\n",
                &host.url[8..]
            )?;
            let mut status = [0; 15];
            stream.read_exact(&mut status)?;
            Ok(&status == b"HTTP/1.1 200 OK")
        };
        if !check().unwrap_or(false) || !host.active() {
            host.shutdown();
            return Err("Yerel web arayüzü doğrulanamadı. Yeniden dene.".into());
        }
        Ok(host)
    }
    fn run(
        listener: TcpListener,
        mut proxy: proxy::Proxy,
        service: Service,
        plan: Option<proxy::Plan>,
        life: Duration,
    ) -> Result<Self, String> {
        let Service {
            login,
            url,
            code,
            board,
            stop,
            web,
            ..
        } = service;
        let cleaned = Arc::new(AtomicBool::new(false));
        let finished = cleaned.clone();
        let service = Arc::new(Service {
            board,
            web,
            stop: stop.clone(),
            login,
            url: url.clone(),
            code: code.clone(),
            brake: Brake::default(),
            open: AtomicUsize::new(0),
            following: AtomicUsize::new(0),
            seen: Mutex::default(),
            patience: PATIENCE,
        });
        let end = Instant::now() + life;
        // `Instant` stands still while a Mac or a Linux computer sleeps. The clock on the wall does not.
        let wall = SystemTime::now().checked_add(life);
        if let Some(web) = &service.web {
            web.deadline(end);
        }
        let thread = thread::Builder::new()
            .name("huddlemux-serve".into())
            .spawn(move || {
                let mut last_check = Instant::now();
                while !service.stop.load(Ordering::Acquire)
                    && !over(end, wall, Instant::now(), SystemTime::now())
                    && proxy.alive()
                {
                    if let Some(plan) = &plan
                        && last_check.elapsed() > Duration::from_secs(60)
                    {
                        if !plan.verify(true) {
                            break;
                        }
                        last_check = Instant::now();
                    }
                    if service.receive(&listener).is_none() {
                        break;
                    }
                }
                service.stop.store(true, Ordering::Release);
                if let Some(w) = &service.web {
                    w.revoke();
                }
                service.farewell(&listener);
                drop(proxy);
                if let Some(board) = &service.board {
                    board.close()
                }
                let ok = plan.is_none_or(|plan| {
                    (0..6).any(|_| {
                        thread::sleep(Duration::from_millis(150));
                        plan.verify(false)
                    })
                });
                finished.store(ok, Ordering::Release);
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            cleaned,
            end,
            url,
            code,
            stop,
            thread: Some(thread),
            told: Arc::default(),
        })
    }
    pub fn code(&self) -> String {
        code::spaced(&self.code)
    }
    pub fn active(&self) -> bool {
        !self.stop.load(Ordering::Acquire)
    }
    /// The time until it ends by itself; nothing once it is over.
    pub fn left(&self) -> Duration {
        self.end.saturating_duration_since(Instant::now())
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = &self.thread {
            thread.thread().unpark()
        }
    }
    pub fn shutdown(self) {
        self.close_verified();
    }
    pub fn close_verified(mut self) -> bool {
        self.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.cleaned.load(Ordering::Acquire)
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.stop()
    }
}
struct Service {
    url: String,
    login: String,
    code: String,
    brake: Brake,
    stop: Arc<AtomicBool>,
    web: Option<Arc<dyn Web>>,
    board: Option<Board>,
    open: AtomicUsize,
    /// Pages that follow a chat. The end of the share cuts them off.
    following: AtomicUsize,
    /// When a page was here last: it asked for something or follows a chat.
    seen: Mutex<Option<Instant>>,
    /// How long a request may take to arrive.
    patience: Duration,
}
const PATIENCE: Duration = Duration::from_secs(10);
/// How long the door stays open for pages that ask why their stream ended.
const FAREWELL: Duration = if cfg!(test) {
    Duration::from_secs(60)
} else {
    Duration::from_millis(1500)
};
fn send(s: &mut TcpStream, status: &str, kind: &str, body: &str) -> io::Result<()> {
    send_with_cookie(s, status, kind, body, None)
}
fn send_with_cookie(
    s: &mut TcpStream,
    status: &str,
    kind: &str,
    body: &str,
    cookie: Option<(String, String)>,
) -> io::Result<()> {
    let cookie = cookie
        .filter(|(_, token)| token.bytes().all(|c| c.is_ascii_hexdigit()))
        .map_or(String::new(), |(name, token)| {
            format!("Set-Cookie: {name}={token}; Secure; HttpOnly; SameSite=Strict; Path=/\r\n")
        });
    write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Type: {kind}; charset=utf-8\r\nConnection: close\r\n{cookie}Cache-Control: no-store\r\nPragma: no-cache\r\nContent-Security-Policy: default-src 'none'; style-src 'self'; script-src 'self'; connect-src 'self'; img-src 'self' blob:; manifest-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'\r\nX-Frame-Options: DENY\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\r\n{body}",
        body.len()
    )
}
fn deny(s: &mut TcpStream) -> io::Result<()> {
    send(
        s,
        "403 Forbidden",
        "text/plain",
        "Erişim reddedildi. Bu cihazda bilgisayarınla aynı Tailscale hesabını kullan. Paylaşım bittiyse bilgisayarında yeniden başlat.",
    )
}
/// What the page looks like and what it does. The page of the desktop app has
/// the same parts in front of its own.
const STYLE: &str = concat!(
    include_str!("look.css"),
    "\n",
    include_str!("feed.css"),
    "\n",
    include_str!("facts.css"),
    "\n",
    include_str!("permit.css"),
    "\n",
    include_str!("mobile.css"),
    "\n",
    include_str!("attachments.css")
);
const SCRIPT: &str = concat!(
    include_str!("render.js"),
    "\n",
    include_str!("parts.js"),
    "\n",
    include_str!("steps.js"),
    "\n",
    include_str!("facts.js"),
    "\n",
    include_str!("feed.js"),
    "\n",
    include_str!("permit.js"),
    "\n",
    include_str!("herald.js"),
    "\n",
    include_str!("attachments.js"),
    "\n",
    include_str!("words.js"),
    "\n",
    include_str!("speak.js"),
    "\n",
    include_str!("choose.js"),
    "\n",
    include_str!("marks.js"),
    "\n",
    include_str!("shots.js"),
    "\n",
    include_str!("mobile.js")
);
/// Whether the browser has left. It says nothing after its request, so all that
/// can still be read is the end. Pings would tell only after many seconds.
fn gone(s: &TcpStream) -> bool {
    let _ = s.set_nonblocking(true);
    let found = s.peek(&mut [0]);
    let _ = s.set_nonblocking(false);
    match found {
        Ok(count) => count == 0,
        Err(e) => !matches!(
            e.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
        ),
    }
}
impl Service {
    fn can_upload(&self, path: &str, headers: &HashMap<String, &str>) -> bool {
        if let Some(web) = &self.web {
            let id = path
                .strip_prefix("POST /api/v1/sessions/")
                .and_then(|p| p.strip_suffix("/messages HTTP/1.1"));
            return id.is_some_and(|id| !id.is_empty() && !id.contains('/'))
                && web.allows_upload(headers);
        }
        path == "POST /rpc HTTP/1.1" && self.board.as_ref().is_some_and(|b| b.writable())
    }
    /// Takes whoever comes next or rests for a moment. Tells whether somebody
    /// came, or None when nobody can come any more.
    fn receive(self: &Arc<Self>, listener: &TcpListener) -> Option<bool> {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::park_timeout(Duration::from_millis(45));
                return Some(false);
            }
            Err(_) => return None,
        };
        // macOS and Windows hand on that the listener does not wait. A request in
        // pieces and a long answer would be dropped then.
        if stream.set_nonblocking(false).is_err() || self.open.load(Ordering::Relaxed) >= OPEN {
            return Some(true);
        }
        let server = self.clone();
        self.open.fetch_add(1, Ordering::Relaxed);
        let started = thread::Builder::new()
            .name("huddlemux-rpc".into())
            .spawn(move || {
                let _ = server.handle(stream);
                server.open.fetch_sub(1, Ordering::Relaxed);
            });
        if started.is_err() {
            self.open.fetch_sub(1, Ordering::Relaxed);
        }
        Some(true)
    }
    fn notice(&self) {
        if let Ok(mut seen) = self.seen.lock() {
            *seen = Some(Instant::now())
        }
    }
    /// Pages that are open when a share ends lose their stream and ask why.
    /// They get a no while the door is open. At a closed one they would take
    /// the computer for asleep and wait for it.
    fn farewell(self: &Arc<Self>, listener: &TcpListener) {
        let seen = self.seen.lock().map_or(None, |seen| *seen);
        if seen.is_none_or(|at| at.elapsed() > 2 * FAREWELL) {
            return;
        }
        let mut due = self.following.load(Ordering::Acquire).max(1);
        let mut end = Instant::now() + FAREWELL;
        while Instant::now() < end {
            match self.receive(listener) {
                Some(true) => {
                    due = due.saturating_sub(1);
                    if due == 0 {
                        // The last answer needs a moment to get through.
                        end = end.min(Instant::now() + Duration::from_millis(300))
                    }
                }
                Some(false) => {}
                None => break,
            }
        }
    }
    fn deliver(&self, mut s: TcpStream, page: Page) -> io::Result<()> {
        if self.stop.load(Ordering::Acquire) {
            return deny(&mut s);
        }
        match page {
            Page::Denied => deny(&mut s),
            Page::Conflict => send(&mut s, "409 Conflict", "application/json", "{}"),
            Page::Asset(kind, text) => send(&mut s, "200 OK", kind, text),
            Page::Json(body, token) => {
                let cookie = token.map(|token| (super::cookie(&self.url[8..]), token));
                send_with_cookie(&mut s, "200 OK", "application/json", &body, cookie)
            }
            Page::Events(next) => {
                self.following.fetch_add(1, Ordering::Release);
                let result = self.follow(s, next);
                if !self.stop.load(Ordering::Acquire) {
                    self.following.fetch_sub(1, Ordering::Release);
                }
                result
            }
        }
    }
    fn follow(
        &self,
        mut s: TcpStream,
        mut next: Box<dyn FnMut() -> Option<String> + Send>,
    ) -> io::Result<()> {
        s.set_write_timeout(Some(Duration::from_secs(2)))?;
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; frame-ancestors 'none'\r\nConnection: close\r\n\r\nretry: 1800\n\n")?;
        let mut ping = Instant::now();
        while !self.stop.load(Ordering::Acquire) && !gone(&s) {
            self.notice();
            let Some(frame) = next() else { break };
            if !frame.is_empty() {
                s.write_all(frame.as_bytes())?;
                ping = Instant::now()
            } else if ping.elapsed() > Duration::from_secs(8) {
                s.write_all(b": ping\n\n")?;
                ping = Instant::now()
            }
            thread::sleep(Duration::from_millis(70))
        }
        Ok(())
    }
    fn handle(&self, mut s: TcpStream) -> io::Result<()> {
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        s.set_write_timeout(Some(Duration::from_secs(10)))?;
        let start = Instant::now();
        let mut buf = Vec::new();
        let mut chunk = [0; 4096];
        let end = loop {
            let n = s.read(&mut chunk)?;
            if n == 0 || start.elapsed() > Duration::from_secs(8) {
                return Ok(());
            }
            buf.extend_from_slice(&chunk[..n]);
            if let Some(i) = buf.windows(4).position(|b| b == b"\r\n\r\n") {
                break i + 4;
            }
            if buf.len() >= 16 * 1024 {
                return deny(&mut s);
            }
        };
        if end > 16 * 1024 || !buf[..end].is_ascii() {
            return deny(&mut s);
        }
        let mut lines = std::str::from_utf8(&buf[..end - 4])
            .expect("ASCII")
            .split("\r\n");
        let path = lines.next().unwrap_or_default();
        let mut headers = HashMap::new();
        for line in lines {
            let Some((k, v)) = line.split_once(':') else {
                return deny(&mut s);
            };
            if k.is_empty()
                || !k.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                || v.chars().any(char::is_control)
                || headers.insert(k.to_ascii_lowercase(), v.trim()).is_some()
            {
                return deny(&mut s);
            }
        }
        let header = |k: &str| headers.get(k).copied().unwrap_or_default();
        if header("host") != &self.url[8..]
            || !header("tailscale-user-login").eq_ignore_ascii_case(&self.login)
            || (headers.contains_key("origin") && header("origin") != self.url)
            || headers.contains_key("transfer-encoding")
            || headers.contains_key("expect")
            || self.stop.load(Ordering::Acquire)
        {
            return deny(&mut s);
        }
        self.notice();
        if let Some(web) = &self.web {
            if path.starts_with("GET /")
                && path.ends_with(" HTTP/1.1")
                && header("content-length").is_empty()
                && end == buf.len()
            {
                return self.deliver(s, web.request(path, &headers, &[]));
            }
            if !path.starts_with("POST /api/v1/")
                || !path.ends_with(" HTTP/1.1")
                || header("origin") != self.url
                || header("content-type") != "application/json"
            {
                return deny(&mut s);
            }
        } else {
            match path {
                "GET / HTTP/1.1" => {
                    return send(&mut s, "200 OK", "text/html", include_str!("mobile.html"));
                }
                "GET /style.css HTTP/1.1" => {
                    return send(&mut s, "200 OK", "text/css", STYLE);
                }
                "GET /app.js HTTP/1.1" => {
                    return send(&mut s, "200 OK", "text/javascript", SCRIPT);
                }
                "GET /worker.js HTTP/1.1" => {
                    return send(&mut s, "200 OK", "text/javascript", WORKER);
                }
                "GET /manifest.json HTTP/1.1" => {
                    return send(&mut s, "200 OK", "application/manifest+json", MANIFEST);
                }
                "POST /rpc HTTP/1.1" | shots::ASKED
                    if header("content-type") == "application/json" =>
                {
                    match self.brake.check(&headers, &self.code) {
                        Verdict::Right => {}
                        Verdict::Wrong => return deny(&mut s),
                        Verdict::Over => {
                            self.stop.store(true, Ordering::Release);
                            return deny(&mut s);
                        }
                        Verdict::Wait => return send(&mut s, code::WAIT, "text/plain", code::SLOW),
                    }
                }
                _ => return deny(&mut s),
            }
        }
        let Ok(len) = header("content-length").parse::<usize>() else {
            return deny(&mut s);
        };
        if len == 0 || buf.len() - end > len {
            return deny(&mut s);
        }
        let large = len > MAX_BODY;
        let _turn = if large {
            if len > super::attachments::MAX_BODY || !self.can_upload(path, &headers) {
                return send(&mut s, "413 Content Too Large", "text/plain", BAD);
            }
            let Some(turn) = UPLOADS.take() else {
                return send(&mut s, code::WAIT, "text/plain", code::SLOW);
            };
            Some(turn)
        } else {
            None
        };
        let patience = if large {
            Duration::from_secs(40)
        } else {
            self.patience
        };
        let mut body = buf[end..].to_vec();
        while body.len() < len {
            if start.elapsed() > patience {
                // Not a no, which a page takes for the end of the share.
                return send(&mut s, "408 Request Timeout", "text/plain", BAD);
            }
            let n = s.read(&mut chunk)?;
            if n == 0 || body.len() + n > len {
                return deny(&mut s);
            }
            body.extend_from_slice(&chunk[..n]);
        }
        if self.stop.load(Ordering::Acquire) {
            return deny(&mut s);
        }
        if large && !large_message(&body, self.web.is_some()) {
            return send(&mut s, "413 Content Too Large", "text/plain", BAD);
        }
        if let Some(web) = &self.web {
            return self.deliver(s, web.request(path, &headers, &body));
        }
        let Some(board) = &self.board else {
            return deny(&mut s);
        };
        let reply = match path == shots::ASKED {
            true => {
                // Held until the picture is sent.
                let Some(_turn) = board.turns.take() else {
                    return send(&mut s, code::WAIT, "text/plain", code::SLOW);
                };
                match board.picture(&body) {
                    Ok(shot) if !self.stop.load(Ordering::Acquire) => {
                        return shots::send(&mut s, shot);
                    }
                    other => other.map(|_| String::new()),
                }
            }
            false => board.answer(&body),
        };
        let reply = reply.unwrap_or_else(|e| format!(r#"{{"error":{}}}"#, quote(&e)));
        if self.stop.load(Ordering::Acquire) {
            return deny(&mut s);
        }
        if reply.len() > MAX_RESPONSE {
            return send(&mut s, "413 Content Too Large", "text/plain", BAD);
        }
        send(&mut s, "200 OK", "application/json", &reply)
    }
}

/// No RPC other than a photo send gets the increased body limit. Keep
/// non-image metadata bounded even if the request includes a tiny image.
fn large_message(body: &[u8], desktop: bool) -> bool {
    let Some(v) = crate::json::parse(body) else {
        return false;
    };
    if !desktop && (!v["page"].yes() || v["op"].text() != "send") {
        return false;
    }
    let images = v["images"].items();
    let bytes: usize = images.iter().map(|i| i.text().len()).sum();
    (1..=super::attachments::MAX_IMAGES).contains(&images.len())
        && body.len().saturating_sub(bytes) <= 128 * 1024
}
/// Whether the time of a share is up, by either clock.
fn over(end: Instant, wall: Option<SystemTime>, now: Instant, there: SystemTime) -> bool {
    now >= end || wall.is_some_and(|wall| there >= wall)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddr;
    mod picture;

    #[test]
    fn a_share_ends_on_time_although_the_computer_slept() {
        let (now, there) = (Instant::now(), SystemTime::now());
        let hour = Duration::from_secs(3600);
        let (end, wall) = (now + hour * 2, Some(there + hour * 2));
        assert!(!over(end, wall, now + hour, there + hour));
        assert!(over(end, wall, now + hour, there + hour * 9));
        assert!(over(end, wall, now + hour * 2, there));
    }

    const LONG: usize = 3 * 1024 * 1024;
    /// Answers like the desktop app: a long page, a stream with long news, one
    /// that has nothing to say, and what was sent.
    #[derive(Default)]
    struct App(Mutex<Vec<usize>>);
    impl Web for App {
        fn request(&self, path: &str, _: &HashMap<String, &str>, body: &[u8]) -> Page {
            if path.contains("/long/events/") {
                let mut frames = vec![None, Some("a".repeat(LONG)), Some(String::new())];
                return Page::Events(Box::new(move || frames.pop().flatten()));
            }
            if path.contains("/events/") {
                return Page::Events(Box::new(|| Some(String::new())));
            }
            self.0.lock().unwrap().push(body.len());
            Page::Json(format!("\"{}\"", "a".repeat(LONG)), Some("ab12".into()))
        }
        fn revoke(&self) {}
    }
    struct Share {
        service: Arc<Service>,
        app: Arc<App>,
        address: SocketAddr,
        thread: thread::JoinHandle<()>,
    }
    /// A share without Tailscale in front of it.
    fn share() -> Share {
        patient(PATIENCE)
    }
    fn patient(patience: Duration) -> Share {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let app = Arc::new(App::default());
        let service = Arc::new(Service {
            url: "https://pc.lab.ts.net:8744".into(),
            login: "ben@ornek.test".into(),
            code: String::new(),
            brake: Brake::default(),
            stop: Arc::default(),
            web: Some(app.clone()),
            board: None,
            open: AtomicUsize::new(0),
            following: AtomicUsize::new(0),
            seen: Mutex::default(),
            patience,
        });
        let host = service.clone();
        let thread = thread::spawn(move || {
            while !host.stop.load(Ordering::Acquire) && host.receive(&listener).is_some() {}
            host.farewell(&listener)
        });
        Share {
            service,
            app,
            address,
            thread,
        }
    }
    impl Share {
        fn head(&self, what: &str, more: &str) -> Vec<u8> {
            let (host, login) = (&self.service.url[8..], &self.service.login);
            format!(
                "{what} HTTP/1.1\r\nHost: {host}\r\nTailscale-User-Login: {login}\r\n{more}\r\n"
            )
            .into()
        }
        fn post(&self, size: usize) -> Vec<u8> {
            let more = format!(
                "Origin: {}\r\nContent-Type: application/json\r\nContent-Length: {size}\r\n",
                self.service.url
            );
            self.head("POST /api/v1/x", &more)
        }
        fn visit(&self) -> TcpStream {
            let page = TcpStream::connect(self.address).unwrap();
            page.set_read_timeout(Some(Duration::from_secs(60)))
                .unwrap();
            page
        }
        /// A page that follows a chat.
        fn follow(&self, chat: &str) -> TcpStream {
            let mut page = self.visit();
            let what = format!("GET /api/v1/sessions/{chat}/events/0");
            page.write_all(&self.head(&what, "")).unwrap();
            let mut start = Vec::new();
            while !start.ends_with(b"retry: 1800\n\n") {
                let mut byte = [0];
                page.read_exact(&mut byte).unwrap();
                start.push(byte[0])
            }
            page
        }
        /// Ends without a word to the pages that were here.
        fn end(self) {
            *self.service.seen.lock().unwrap() = None;
            self.service.stop.store(true, Ordering::Release);
            self.thread.join().unwrap()
        }
    }
    /// A phone is slow: its message comes in pieces, and it reads in pieces.
    #[test]
    fn a_slow_visitor_is_waited_for() {
        let share = share();
        let body = br#"{"a":10}"#;
        let mut page = share.visit();
        // The host has taken the connection before the first word is said.
        let pause = || thread::sleep(Duration::from_millis(200));
        pause();
        let head = share.post(body.len());
        for part in [&head[..20], &head[20..], &body[..4], &body[4..]] {
            page.write_all(part).unwrap();
            pause()
        }
        // More than any buffer in between takes.
        let mut answer = Vec::new();
        page.read_to_end(&mut answer).unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 200 OK"), "{}", answer.len());
        assert!(answer.len() > LONG && answer.ends_with(b"a\""));
        assert_eq!(*share.app.0.lock().unwrap(), [body.len()]);
        share.end()
    }
    /// A browser keeps one cookie of a name for all ports of a computer.
    #[test]
    fn every_share_has_a_cookie_of_its_own() {
        let share = share();
        let mut page = share.visit();
        page.write_all(&share.head("GET /api/v1/x", "")).unwrap();
        let mut answer = String::new();
        page.read_to_string(&mut answer).unwrap();
        let cookie = "__Host-huddlemux-8744=ab12; Secure; HttpOnly; SameSite=Strict; Path=/\r\n";
        assert!(answer.contains(&format!("\r\nSet-Cookie: {cookie}")));
        share.end()
    }
    /// A long message over a slow line must not get a no. A page takes that for
    /// the end of the share and forgets the message.
    #[test]
    fn a_message_that_takes_too_long_is_not_refused() {
        // The time is up as soon as the head is there.
        let share = patient(Duration::ZERO);
        let mut page = share.visit();
        page.write_all(&share.post(4000)).unwrap();
        let mut answer = String::new();
        page.read_to_string(&mut answer).unwrap();
        assert!(answer.starts_with("HTTP/1.1 408"), "{answer}");
        assert!(share.app.0.lock().unwrap().is_empty());
        share.end()
    }
    /// The host looks again and again whether the page is there. The page still
    /// gets the time it needs for long news.
    #[test]
    fn long_news_reach_a_slow_page() {
        let share = share();
        let mut page = share.follow("long");
        thread::sleep(Duration::from_millis(200));
        let mut news = Vec::new();
        page.read_to_end(&mut news).unwrap();
        assert_eq!(news.len(), LONG);
        share.end()
    }
    /// Whoever looks through many chats must not fill the share with pages
    /// that are closed. A ping would tell after eight seconds at the earliest.
    #[test]
    fn a_closed_page_leaves_its_place_at_once() {
        let share = share();
        let pages: Vec<_> = (0..12).map(|_| share.follow("quiet")).collect();
        assert_eq!(share.service.open.load(Ordering::Relaxed), 12);
        let start = Instant::now();
        drop(pages);
        while share.service.open.load(Ordering::Relaxed) > 0 {
            assert!(start.elapsed() < Duration::from_secs(7), "still there");
            thread::sleep(Duration::from_millis(20))
        }
        share.end()
    }
    /// The streams of open pages end and the pages ask why. At a closed door
    /// they would take the computer for asleep and wait for it.
    #[test]
    fn open_pages_learn_that_the_share_is_over() {
        let share = share();
        // Somebody who left before is not waited for.
        drop(share.follow("quiet"));
        while share.service.open.load(Ordering::Relaxed) > 0 {
            thread::sleep(Duration::from_millis(5))
        }
        let pages = [share.follow("quiet"), share.follow("quiet")];
        share.service.stop.store(true, Ordering::Release);
        for (mut page, late) in pages.into_iter().zip([0, 1200]) {
            page.read_to_end(&mut Vec::new()).unwrap();
            // The second one has the slower line.
            thread::sleep(Duration::from_millis(late));
            let mut again = share.visit();
            again
                .write_all(&share.head("GET /api/v1/state", ""))
                .unwrap();
            let mut answer = String::new();
            again.read_to_string(&mut answer).unwrap();
            assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
        }
        assert!(share.app.0.lock().unwrap().is_empty(), "nothing is served");
        // Everybody was told. The share does not wait any longer.
        let start = Instant::now();
        share.thread.join().unwrap();
        assert!(start.elapsed() < FAREWELL / 3)
    }
    #[test]
    fn a_share_without_pages_ends_at_once() {
        let share = share();
        *share.service.seen.lock().unwrap() = Instant::now().checked_sub(3 * FAREWELL);
        let start = Instant::now();
        share.service.stop.store(true, Ordering::Release);
        share.thread.join().unwrap();
        assert!(start.elapsed() < FAREWELL / 3)
    }
    /// A share of the terminal without Tailscale in front of it.
    fn terminal(code: &str, board: Board) -> Service {
        Service {
            url: "https://pc.lab.ts.net:8743".into(),
            login: "ben@ornek.test".into(),
            code: code.into(),
            brake: Brake::default(),
            stop: Arc::default(),
            web: None,
            board: Some(board),
            open: AtomicUsize::new(0),
            following: AtomicUsize::new(0),
            seen: Mutex::default(),
            patience: PATIENCE,
        }
    }
    /// What a share of the terminal says to a page with a code, by its status.
    fn status(service: &Arc<Service>, code: &str) -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut page = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (host, login) = (&service.url[8..], &service.login);
        let body = r#"{"page":true,"op":"list"}"#;
        // In one piece: a refusal that leaves some of it unread breaks the connection.
        let request = format!(
            "POST /rpc HTTP/1.1\r\nHost: {host}\r\nTailscale-User-Login: {login}\r\nContent-Type: application/json\r\nX-Huddlemux-Code: {code}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        page.write_all(request.as_bytes()).unwrap();
        service.handle(listener.accept().unwrap().0).unwrap();
        let mut said = String::new();
        page.read_to_string(&mut said).unwrap();
        said.split(' ').nth(1).unwrap().to_owned()
    }
    #[test]
    fn whoever_guesses_the_code_has_to_wait() {
        let dir = std::env::temp_dir().join(random_code().unwrap());
        std::fs::create_dir(&dir).unwrap();
        let board = Board::new(dir.clone(), false, false, None).unwrap();
        let service = Arc::new(terminal("048213", board));
        assert_eq!(status(&service, "048213"), "200");
        for _ in 0..6 {
            assert_eq!(status(&service, "111111"), "403")
        }
        for code in ["111111", "048213"] {
            assert_eq!(status(&service, code), "429")
        }
        std::fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    fn per_share_secrets_are_fresh_and_not_prefixes() {
        let a = random_code().unwrap();
        assert_eq!(a.len(), 24);
        assert_ne!(a, random_code().unwrap());
    }
}
