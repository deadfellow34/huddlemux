//! Explicit, short-lived Tailscale Serve sharing. No listener is created on app startup.
pub mod attachments;
pub mod bridge;
mod code;
pub mod folders;
mod host;
pub mod live;
mod metrics;
pub mod permit;
mod proxy;
pub mod record;
mod sessions;
mod shots;
use crate::{
    chat::Message,
    http,
    json::{self, quote},
    model::{clean, safe},
};
pub use host::{Host, MANIFEST, Page, WORKER, Web, random_code};
pub use proxy::{Plan, prepare, ssh_devices};
use std::{
    ffi::CString,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

pub type Transport = Option<fn() -> Box<dyn http::Transport>>;
pub const PORT: u16 = 8743;
pub const WARNING: &str = "Mesaj ana bilgisayardaki asistana gider. Ücret doğabilir. Önceden izinli araçlar ve proje hook’ları çalışabilir. Yeni araç izinleri reddedilir.";
const MAX_BODY: usize = 640 * 1024;
const MAX_RESPONSE: usize = 4 * 1024 * 1024;
/// The host answered and let nobody in.
pub const DENIED: &str = "Tailscale hesabı veya paylaşım kodu geçersiz.";
const BAD: &str = "Geçersiz Huddlemux isteği.";
const URL_ERROR: &str = "Ana bilgisayarın https://cihaz.ornek.ts.net:8743 adresini gir.";
const EXPIRED: &str = "Paylaşım sona erdi. Bilgisayarında yeniden başlat.";

/// The name of the cookie of the share at this host and port. A browser does not
/// tell ports apart, so two shares of a computer would overwrite one name.
pub fn cookie(host: &str) -> String {
    let port = host.rsplit_once(':').map_or("", |(_, port)| port);
    format!("__Host-huddlemux-{port}")
}
pub fn endpoint(url: &str) -> Result<&str, String> {
    let name = url
        .strip_prefix("https://")
        .and_then(|s| s.strip_suffix(&format!(":{PORT}")))
        .ok_or(URL_ERROR)?;
    let labels: Vec<_> = name.split('.').collect();
    if labels.len() != 4
        || labels[2..] != ["ts", "net"]
        || !labels.iter().all(|s| {
            !s.is_empty()
                && s.len() <= 63
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return Err(URL_ERROR.into());
    }
    Ok(name)
}
#[derive(Clone, Debug, Default)]
pub struct Session {
    pub key: u64,
    pub title: String,
    pub connection: String,
    pub project: String,
    pub model: String,
    pub acp: bool,
    /// When something was written in it last. Older hosts do not say.
    pub at: Option<i64>,
    /// An answer is being written for one of the devices.
    pub busy: bool,
    /// It stands on top of the list.
    pub pin: bool,
    /// It was put away.
    pub away: bool,
    /// Nothing was ever said in it. Only the host itself asks for these.
    pub silent: bool,
}
impl Session {
    fn encode(&self) -> String {
        let at = self.at.map_or(String::new(), |at| format!(r#","at":{at}"#));
        let busy = if self.busy { r#","busy":true"# } else { "" };
        let pin = if self.pin { r#","pin":true"# } else { "" };
        let away = if self.away { r#","away":true"# } else { "" };
        format!(
            r#"{{"key":{},"title":{},"connection":{},"project":{},"model":{},"acp":{}{at}{busy}{pin}{away}}}"#,
            self.key,
            quote(&self.title),
            quote(&self.connection),
            quote(&self.project),
            quote(&self.model),
            self.acp
        )
    }
}
#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub writable: bool,
    pub sessions: Vec<Session>,
    pub messages: Vec<Message>,
    pub older: String,
    pub revision: u64,
    pub active: bool,
    pub delta: String,
    pub offset: usize,
    pub notice: String,
}
impl Reply {
    pub fn encode(&self) -> String {
        let sessions = self
            .sessions
            .iter()
            .map(Session::encode)
            .collect::<Vec<_>>()
            .join(",");
        let messages = self
            .messages
            .iter()
            .map(encode_message)
            .collect::<Vec<_>>()
            .join(",");
        format!(
            r#"{{"v":1,"writable":{},"sessions":[{sessions}],"messages":[{messages}],"older":{},"revision":{},"active":{},"delta":{},"offset":{},"notice":{}}}"#,
            self.writable,
            quote(&self.older),
            self.revision,
            self.active,
            quote(&self.delta),
            self.offset,
            quote(&self.notice)
        )
    }
    pub fn decode(buf: &[u8]) -> Result<Self, String> {
        let v = json::parse(buf).ok_or("Ana bilgisayardan beklenmeyen yanıt.")?;
        if v["error"].exists() {
            return Err(clean(v["error"].text()));
        }
        if v["v"].number() != Some(1) {
            return Err("Uzak Huddlemux sürümü uyumsuz.".into());
        }
        Ok(Self {
            writable: v["writable"].yes(),
            sessions: v["sessions"]
                .items()
                .iter()
                .map(|s| {
                    Ok(Session {
                        key: s["key"].number().ok_or(BAD)?,
                        title: clean(s["title"].text()),
                        connection: clean(s["connection"].text()),
                        project: clean(s["project"].text()),
                        model: clean(s["model"].text()),
                        acp: s["acp"].yes(),
                        at: s["at"].number().filter(|t| crate::time::plausible(*t)),
                        busy: s["busy"].yes(),
                        pin: s["pin"].yes(),
                        away: s["away"].yes(),
                        silent: false,
                    })
                })
                .collect::<Result<_, String>>()?,
            messages: v["messages"].items().iter().map(decode_message).collect(),
            older: v["older"].text().into(),
            revision: v["revision"].number().ok_or(BAD)?,
            active: v["active"].yes(),
            delta: safe(v["delta"].text()),
            offset: v["offset"].number().ok_or(BAD)?,
            notice: clean(v["notice"].text()),
        })
    }
}
/// "at", "pictures" and "mark" are optional both ways: written only when known, so a
/// message without them keeps the old byte shape, and an old decoder that reads
/// "user" and "text" by name ignores them.
fn encode_message(m: &Message) -> String {
    let at = m.at.map_or(String::new(), |t| format!(r#","at":{t}"#));
    let pictures = match m.pictures {
        0 => String::new(),
        n => format!(r#","pictures":{n}"#),
    };
    let mark = m
        .mark
        .as_ref()
        .map(|mark| format!(r#","mark":{}"#, quote(mark)));
    let mark = mark.unwrap_or_default();
    let text = quote(&m.text);
    format!(r#"{{"user":{},"text":{text}{at}{pictures}{mark}}}"#, m.user)
}
fn decode_message(s: &json::Value<'_>) -> Message {
    Message {
        user: s["user"].yes(),
        text: safe(s["text"].text()),
        at: s["at"]
            .number::<i64>()
            .filter(|t| crate::time::plausible(*t)),
        pictures: s["pictures"].number().unwrap_or(0),
        mark: Some(s["mark"].text())
            .filter(|id| crate::model::safe_id(id))
            .map(Into::into),
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    List(String),
    Read(u64, String),
    Load(u64, u64),
    Send(u64, u64, String),
    Poll(u64, u64, usize),
    Cancel(u64, u64),
}
impl Request {
    pub fn encode(&self) -> String {
        match self {
            Self::List(q) => format!(r#"{{"op":"list","query":{}}}"#, quote(q)),
            Self::Read(key, b) => format!(r#"{{"op":"read","key":{key},"before":{}}}"#, quote(b)),
            Self::Load(key, r) => format!(r#"{{"op":"load","key":{key},"revision":{r}}}"#),
            Self::Send(key, r, s) => format!(
                r#"{{"op":"send","key":{key},"revision":{r},"text":{}}}"#,
                quote(s)
            ),
            Self::Poll(key, r, o) => {
                format!(r#"{{"op":"poll","key":{key},"revision":{r},"offset":{o}}}"#)
            }
            Self::Cancel(key, r) => format!(r#"{{"op":"cancel","key":{key},"revision":{r}}}"#),
        }
    }
    pub fn decode(data: &[u8]) -> Result<Self, String> {
        let v = json::parse(data).ok_or(BAD)?;
        let op = v["op"].text();
        if op == "list" {
            return Ok(Self::List(v["query"].text().chars().take(200).collect()));
        }
        let k = v["key"].number().ok_or(BAD)?;
        if op == "read" {
            return Ok(Self::Read(k, v["before"].text().into()));
        }
        let rev = v["revision"].number().ok_or(BAD)?;
        Ok(match op {
            "load" => Self::Load(k, rev),
            "send" => Self::Send(k, rev, v["text"].text().to_owned()),
            "poll" => Self::Poll(k, rev, v["offset"].number().ok_or(BAD)?),
            "cancel" => Self::Cancel(k, rev),
            _ => return Err(BAD.into()),
        })
    }
}
// Intentionally no Debug/Display. The pairing code must never appear in diagnostics.
#[derive(Clone)]
pub struct Client {
    url: CString,
    code: String,
    transport: Transport,
    code_header: Arc<OnceLock<&'static str>>,
}
impl Client {
    pub fn new(addr: &str, code: &str, transport: Transport) -> Result<Self, String> {
        let url = addr.trim().trim_end_matches('/');
        endpoint(url)?;
        let code = code.trim().replace([' ', '-'], "").to_ascii_lowercase();
        if !code::fits(&code) {
            return Err("6 haneli paylaşım kodunu denetle.".into());
        }
        Ok(Self {
            url: CString::new(format!("{url}/rpc")).map_err(|_| URL_ERROR)?,
            code,
            transport,
            code_header: Arc::default(),
        })
    }
    pub fn call(&self, req: &Request) -> Result<Reply, String> {
        let mut transport: Box<dyn http::Transport> = match self.transport {
            Some(make) => make(),
            None => Box::new(http::Client::new()?),
        };
        const CURRENT: &str = "X-Huddlemux-Code";
        const LEGACY: &str = "X-Ortak-Code";
        let start = Instant::now();
        let mut header = self.code_header.get().copied().unwrap_or(CURRENT);
        let body = req.encode();
        loop {
            let mut bytes = Vec::new();
            let headers = [
                "Content-Type: application/json".into(),
                format!("{header}: {}", self.code),
            ];
            let mut receive = |chunk: &[u8]| {
                if start.elapsed() > Duration::from_secs(25)
                    || bytes.len() + chunk.len() > MAX_RESPONSE
                {
                    return false;
                }
                bytes.extend_from_slice(chunk);
                true
            };
            match transport.post(&self.url, &headers, &body, &mut receive) {
                Ok(()) => {
                    let reply = Reply::decode(&bytes)?;
                    let _ = self.code_header.set(header);
                    return Ok(reply);
                }
                Err(e) if e == http::status_message(403) || e == http::status_message(401) => {
                    // A pre-rename server rejects the new header, and its codes are long. Negotiate
                    // once on the initial list only. Never replay a send or cancel.
                    if header == CURRENT && self.code.len() == code::LONG && self.code_header.get().is_none() && matches!(req, Request::List(_)) {
                        header = LEGACY;
                        continue;
                    }
                    return Err(DENIED.to_owned());
                }
                Err(e) if e == http::status_message(429) => return Err(code::SLOW.to_owned()),
                Err(_) => return Err("Uzak bağlantı kesildi. Ağı, adresi ve paylaşımı denetle. Yeniden göndermeden önce geçmişi kontrol et.".to_owned()),
            }
        }
    }
}

/// The chats that work in this folder with their names, the newest first.
pub(crate) fn chats_of(
    index: &crate::index::Index,
    dir: &std::path::Path,
) -> Vec<(crate::chat::Chat, String)> {
    let Ok(dir) = dir.canonicalize() else {
        return Vec::new();
    };
    let report = bridge::chats::report(index);
    let all = bridge::chats::shown(&report).filter(|(at, ..)| *at == dir);
    all.map(|(_, chat, s)| {
        let name = sessions::label(&report, s, &chat);
        (chat, name)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_legacy_host_is_negotiated_only_on_the_first_read_only_list() {
        struct OldServer;
        impl http::Transport for OldServer {
            fn post(
                &mut self,
                _: &std::ffi::CStr,
                headers: &[String],
                _: &str,
                receive: &mut dyn FnMut(&[u8]) -> bool,
            ) -> Result<(), String> {
                assert_eq!(headers.len(), 2);
                if headers[1].starts_with("X-Huddlemux-Code: ") {
                    return Err(http::status_message(403));
                }
                assert!(headers[1].starts_with("X-Ortak-Code: "));
                assert!(receive(Reply::default().encode().as_bytes()));
                Ok(())
            }
        }
        let client = Client::new(
            "https://pc.lab.ts.net:8743",
            &"a".repeat(24),
            Some(|| Box::new(OldServer)),
        )
        .unwrap();
        let send = Request::Send(1, 0, "hello".into());
        assert_eq!(client.call(&send).unwrap_err(), DENIED);
        let copy = client.clone();
        client.call(&Request::List(String::new())).unwrap();
        assert!(copy.call(&send).is_ok());
    }
    #[test]
    fn a_short_code_is_sent_once_and_a_wait_is_said() {
        struct Share;
        impl http::Transport for Share {
            fn post(
                &mut self,
                _: &std::ffi::CStr,
                headers: &[String],
                _: &str,
                _: &mut dyn FnMut(&[u8]) -> bool,
            ) -> Result<(), String> {
                // Another try with the old name of the header would count as a wrong code.
                let code = headers[1].strip_prefix("X-Huddlemux-Code: ").unwrap();
                Err(http::status_message(if code == "111111" {
                    429
                } else {
                    403
                }))
            }
        }
        let says = |code: &str| {
            let at = "https://pc.lab.ts.net:8743";
            let client = Client::new(at, code, Some(|| Box::new(Share))).unwrap();
            client.call(&Request::List(String::new())).unwrap_err()
        };
        assert_eq!(says("048 213"), DENIED);
        assert_eq!(says("111-111"), code::SLOW);
        assert!(Client::new("https://pc.lab.ts.net:8743", "12345", None).is_err());
    }
    #[test]
    fn validates_endpoint_and_requests() {
        for url in [
            "https://pc.lab.ts.net:8743/other",
            "http://pc.lab.ts.net:8743",
            "https://evil@pc.lab.ts.net:8743",
            "https://pc.lab.ts.net.evil:8743",
            "https://pc.lab.ts.net:443",
            "https://127.0.0.1:8743",
            "https://pc.lab.ts.net:8743\nX: evil",
        ] {
            assert!(endpoint(url).is_err(), "{url}")
        }
        assert_eq!(
            endpoint("https://pc.lab.ts.net:8743").unwrap(),
            "pc.lab.ts.net"
        );
        for r in [
            Request::List("İ".into()),
            Request::Read(1, "3.4".into()),
            Request::Send(1, 2, "Öğren\n\"\"".into()),
            Request::Load(2, 1),
            Request::Poll(2, 1, 0),
            Request::Cancel(1, 2),
        ] {
            assert_eq!(Request::decode(r.encode().as_bytes()).unwrap(), r)
        }
    }
    #[test]
    fn message_times_are_optional_both_ways() {
        // A reply from an older host has no "at".
        let old = r#"{"v":1,"writable":true,"sessions":[],"messages":[{"user":true,"text":"Soru"},{"user":false,"text":"Yanıt"}],"older":"","revision":3,"active":false,"delta":"","offset":0,"notice":""}"#;
        let r = Reply::decode(old.as_bytes()).unwrap();
        assert!(r.messages.iter().all(|m| m.at.is_none()));
        assert_eq!(
            (r.messages[0].user, r.messages[0].text.as_str()),
            (true, "Soru")
        );
        // An unknown time keeps the old byte shape, so nothing changes for old peers.
        let encoded = r.encode();
        assert!(
            encoded.contains(r#"{"user":true,"text":"Soru"}"#),
            "{encoded}"
        );
        assert!(!encoded.contains(r#""at""#), "{encoded}");
        // A known time round-trips; the old decoder's keys are still there.
        let original = Reply {
            messages: vec![
                Message {
                    user: true,
                    text: "Soru".into(),
                    pictures: 2,
                    ..Default::default()
                },
                Message {
                    user: false,
                    text: "Yanıt".into(),
                    at: Some(1_798_000_000),
                    mark: Some("turn-1".into()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let encoded = original.encode();
        assert!(
            encoded.contains(r#"{"user":false,"text":"Yanıt","at":1798000000,"mark":"turn-1"}"#),
            "{encoded}"
        );
        let decoded = Reply::decode(encoded.as_bytes()).unwrap();
        assert_eq!(decoded.messages, original.messages);
        let v = json::parse(encoded.as_bytes()).unwrap();
        let row = &v["messages"].items()[1];
        assert!(!row["user"].yes() && row["text"].text() == "Yanıt");
        // Anything but a plausible integer is no time at all.
        for bad in [
            r#""1798000000""#,
            "1e9",
            "-5",
            "99999999999999",
            "1.5",
            "null",
        ] {
            let json = format!(
                r#"{{"v":1,"messages":[{{"user":false,"text":"x","at":{bad}}}],"revision":0,"offset":0}}"#
            );
            let r = Reply::decode(json.as_bytes()).unwrap();
            assert_eq!(r.messages[0].at, None, "{bad}");
        }
    }
}
