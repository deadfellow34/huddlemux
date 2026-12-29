//! A bounded loopback-only HTTP check, plus a single-use responsive browser page.
//! Neither command follows external redirects or starts a persistent helper.
use super::{Act, App, Msg, Task, Toast};
use crate::{app::blocking, suite::automation::Project};
use huddlemux_core::{model::clean, secrets, symbols::html_to_clean_text};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    time::{Duration, Instant},
};

#[derive(Debug, Clone)]
pub enum Action {
    Checked(u64, Result<String, String>),
    Responsive(u16),
    Opened(Result<(), String>),
}
#[derive(Default)]
pub struct Preview {
    pub(in crate::suite) project: Option<Project>,
    pub port: u16,
    pub pending: bool,
    pub report: String,
    seq: u64,
}
pub(in crate::suite) fn url(port: u16) -> String {
    format!("http://127.0.0.1:{port}/")
}

impl App {
    pub(super) fn check_preview(&mut self, port: u16) -> Task<Msg> {
        if port < 1024 {
            return Task::none();
        }
        let project = self.automation_project(self.current());
        let p = &mut self.extra.suite.preview;
        if p.pending {
            return Task::none();
        }
        p.seq = p.seq.wrapping_add(1);
        let seq = p.seq;
        p.port = port;
        p.project = Some(project);
        p.pending = true;
        p.report.clear();
        blocking(
            move || probe(port).map_err(|e| wrong(&e).into()),
            move |r| Act::Preview(Action::Checked(seq, r)).into(),
        )
    }
    pub(super) fn preview_act(&mut self, a: Action) -> Task<Msg> {
        match a {
            Action::Checked(seq, result) => {
                let p = &mut self.extra.suite.preview;
                if p.seq == seq && p.pending {
                    p.pending = false;
                    p.report = result.unwrap_or_else(|error| {
                        format!("{}\n{}", url(p.port), crate::lang::say(&error))
                    });
                }
            }
            Action::Responsive(port) if port >= 1024 => {
                let en = crate::lang::english();
                return blocking(
                    move || open(port, en),
                    |r| Act::Preview(Action::Opened(r)).into(),
                );
            }
            Action::Opened(Err(e)) => return self.toast(Toast::error(e)),
            _ => {}
        }
        Task::none()
    }
}

/// Why there is nothing to see, in plain words.
fn wrong(e: &io::Error) -> &'static str {
    match e.kind() {
        io::ErrorKind::ConnectionRefused => "Bu portta yanıt veren bir sayfa yok.",
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "Sayfa 5 saniyede yanıt vermedi.",
        io::ErrorKind::InvalidData => "Bu port bir web sayfası gibi yanıt vermiyor.",
        _ => "Sayfa denetlenemedi.",
    }
}

const MAX: usize = 64 * 1024;
fn probe(port: u16) -> io::Result<String> {
    let start = Instant::now();
    let deadline = start + Duration::from_secs(5);
    let mut tcp =
        TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(2))?;
    tcp.set_write_timeout(Some(Duration::from_secs(1)))?;
    write!(
        tcp,
        "GET / HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nAccept: text/html, text/plain, application/json\r\nConnection: close\r\n\r\n"
    )?;
    let mut data = Vec::new();
    let mut buf = [0; 4096];
    while data.len() < MAX {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        tcp.set_read_timeout(Some(left))?;
        let n = tcp.read(&mut buf)?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n.min(MAX - data.len())]);
    }
    summary(port, &data, start.elapsed())
}

fn summary(port: u16, data: &[u8], time: Duration) -> io::Result<String> {
    let text = String::from_utf8_lossy(data);
    let (head, body) = text
        .split_once("\r\n\r\n")
        .ok_or(io::ErrorKind::InvalidData)?;
    let code = head
        .lines()
        .next()
        .and_then(|s| s.strip_prefix("HTTP/"))
        .and_then(|s| s.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|c| (100..600).contains(c))
        .ok_or(io::ErrorKind::InvalidData)?;
    let mime = head
        .lines()
        .filter_map(|s| s.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case("Content-Type"))
        .map_or("", |(_, s)| {
            s.trim().split(';').next().unwrap_or_default().trim()
        });
    let snippet = if mime.starts_with("text/") || mime == "application/json" {
        let body = if mime == "text/html" {
            html_to_clean_text(body)
        } else {
            body.to_string()
        };
        secrets::redact(&clean(&body))
            .chars()
            .take(900)
            .collect::<String>()
    } else {
        String::new()
    };
    Ok(format!(
        "{}\nHTTP {code} · {} ms · {}{} B\n\n{snippet}",
        url(port),
        time.as_millis(),
        if data.len() == MAX { "≥" } else { "" },
        data.len()
    ))
}

fn page(port: u16, en: bool) -> String {
    include_str!("preview.html")
        .replace("@URL@", &url(port))
        .replace("@LANG@", if en { "en" } else { "tr" })
        .replace("@RELOAD@", if en { "Refresh" } else { "Yenile" })
        .replace("@OPEN@", if en { "Open directly" } else { "Doğrudan aç" })
        .replace(
            "@HELP@",
            if en {
                "If framing is blocked, open directly."
            } else {
                "Site bu görünümü engelliyorsa doğrudan aç."
            },
        )
}

fn open(port: u16, en: bool) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    if addr.port() == port {
        return Err("Port kullanılamıyor.".into());
    }
    let id = huddlemux_core::remote::random_code()?;
    let html = page(port, en);
    crate::platform::open_target(format!("http://{addr}/{id}").into())?;
    let stop = Instant::now() + Duration::from_secs(12);
    while Instant::now() < stop {
        match listener.accept() {
            Ok((mut socket, _)) => {
                if send_page(&mut socket, &id, &html, port).is_ok() {
                    return Ok(());
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(40))
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Tarayıcı önizlemeye bağlanmadı.".into())
}
fn send_page(socket: &mut TcpStream, id: &str, html: &str, port: u16) -> io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_millis(500)))?;
    socket.set_write_timeout(Some(Duration::from_secs(1)))?;
    let mut buf = [0; 8192];
    let mut end = 0;
    let until = Instant::now() + Duration::from_secs(1);
    while end < buf.len() && Instant::now() < until {
        let n = socket.read(&mut buf[end..])?;
        if n == 0 {
            break;
        }
        end += n;
        if buf[..end].windows(4).any(|s| s == b"\r\n\r\n") {
            break;
        }
    }
    let req = std::str::from_utf8(&buf[..end]).map_err(|_| io::ErrorKind::InvalidData)?;
    let host = format!("host: {}", socket.local_addr()?);
    if !req.starts_with(&format!("GET /{id} HTTP/1."))
        || !req.lines().any(|s| s.eq_ignore_ascii_case(&host))
    {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; frame-src http://127.0.0.1:{port}; style-src 'unsafe-inline'; script-src 'unsafe-inline'; frame-ancestors 'none'\r\nConnection: close\r\n\r\n{html}",
        html.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probe_reads_status_but_never_forwards_headers_or_script() {
        let report=summary(3000,b"HTTP/1.1 404 Not Found\r\nSet-Cookie: secret\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<script>hidden</script><h2>Oops</h2>",Duration::from_millis(12)).unwrap();
        assert!(report.contains("HTTP 404") && report.contains("12 ms") && report.contains("Oops"));
        assert!(!report.contains("secret") && !report.contains("hidden"));
        assert!(summary(3000, b"bad", Duration::ZERO).is_err());
    }
    #[test]
    fn responsive_page_uses_only_local_port() {
        let document = page(5173, true);
        assert!(document.contains("http://127.0.0.1:5173/"));
        assert!(document.contains("sandbox=") && !document.contains("@URL@"));
    }
}
