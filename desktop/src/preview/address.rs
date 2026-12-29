//! Which addresses the preview opens. Those of this computer open at once, others only
//! after a yes, and everything that is no web page never.
use std::net::{Ipv4Addr, Ipv6Addr};

const LONGEST: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    url: String,
    host: String,
    port: Option<u16>,
    /// It is on this computer.
    near: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    /// A file, a program or a page of the browser itself.
    Kind,
    Wrong,
}
impl Refused {
    pub fn words(self) -> &'static str {
        match self {
            Self::Empty => "Önce bir adres yaz.",
            Self::Kind => "Önizleme yalnızca http ve https adreslerini açar.",
            Self::Wrong => "Bu adres anlaşılamadı. Örnek: localhost:5173",
        }
    }
}

/// The host in the way the browser writes it, and whether it is this computer. Spellings
/// that the browser would read as another host are refused: nobody is asked about a host
/// that is not the one that opens.
fn host(words: &str) -> Option<(String, bool)> {
    if let Some(six) = words.strip_prefix('[') {
        let six: Ipv6Addr = six.strip_suffix(']')?.parse().ok()?;
        return Some((
            format!("[{six}]"),
            six.is_loopback() || six.is_unspecified(),
        ));
    }
    let name = words.to_ascii_lowercase();
    let known = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_');
    if name.is_empty() || name.len() > 253 || !name.chars().all(known) || name.starts_with('.') {
        return None;
    }
    let last = name.trim_end_matches('.').rsplit('.').next()?;
    // The browser takes "127.1" and "0x7f000001" for numbers too.
    if last.starts_with(|c: char| c.is_ascii_digit()) {
        let four: Ipv4Addr = name.parse().ok()?;
        return Some((name, four.is_loopback() || four.is_unspecified()));
    }
    let near = name == "localhost" || name.ends_with(".localhost");
    Some((name, near))
}
/// The rest of an address. A few signs would not be taken by everybody who opens it.
fn path(rest: &str) -> String {
    let mut out = String::with_capacity(rest.len() + 1);
    if !rest.starts_with('/') {
        out.push('/')
    }
    for c in rest.chars() {
        match c {
            '"' | '<' | '>' | '^' | '`' | '{' | '|' | '}' => {
                out.push_str(&format!("%{:02X}", c as u32))
            }
            c => out.push(c),
        }
    }
    out
}
impl Address {
    /// A whole address, from the browser or from somebody else.
    pub fn read(url: &str) -> Result<Self, Refused> {
        let odd = |c: char| c.is_control() || c.is_whitespace() || c == '\\';
        if url.len() > LONGEST || url.contains(odd) {
            return Err(Refused::Wrong);
        }
        let (kind, rest) = url.split_once(':').ok_or(Refused::Wrong)?;
        let kind = kind.to_ascii_lowercase();
        if kind != "http" && kind != "https" {
            return Err(Refused::Kind);
        }
        let rest = rest.strip_prefix("//").ok_or(Refused::Wrong)?;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (place, rest) = rest.split_at(end);
        // A name before "@" is only there to look like a host.
        if place.contains('@') {
            return Err(Refused::Wrong);
        }
        let split = match place.rfind(':') {
            Some(at) if !place[at..].contains(']') => at,
            _ => place.len(),
        };
        let (name, port) = place.split_at(split);
        let port = match port.strip_prefix(':') {
            None | Some("") => None,
            Some(port) if port.bytes().all(|b| b.is_ascii_digit()) => {
                let port = port.parse().ok().filter(|port| *port > 0);
                Some(port.ok_or(Refused::Wrong)?)
            }
            Some(_) => return Err(Refused::Wrong),
        };
        let (host, near) = host(name).ok_or(Refused::Wrong)?;
        let number = port.map(|port| format!(":{port}")).unwrap_or_default();
        Ok(Self {
            url: format!("{kind}://{host}{number}{}", path(rest)),
            host,
            port,
            near,
        })
    }
    /// What somebody types: a port, a host with or without its beginning.
    pub fn typed(words: &str) -> Result<Self, Refused> {
        let words = words.trim();
        if words.is_empty() {
            return Err(Refused::Empty);
        }
        if words.contains("://") {
            return Self::read(words)?.reached();
        }
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let end = words.find(['/', '?', '#']).unwrap_or(words.len());
        let (place, rest) = words.split_at(end);
        let port = place.strip_prefix(':').unwrap_or(place);
        if digits(port) {
            return Self::read(&format!("http://localhost:{port}{rest}"));
        }
        // "javascript:…" and "mailto:…" have something else than a port behind the colon.
        if let Some((_, port)) = place.rsplit_once(':')
            && !place.ends_with(']')
            && !digits(port)
        {
            return Err(Refused::Kind);
        }
        let near = Self::read(&format!("http://{words}"))?;
        match near.near {
            true => near.reached(),
            false => Self::read(&format!("https://{words}")),
        }
    }
    /// A server says "0.0.0.0" when it listens to everybody. Windows cannot open that.
    fn reached(self) -> Result<Self, Refused> {
        let Some(rest) = ["0.0.0.0", "[::]"].iter().find_map(|all| {
            let (kind, rest) = self.url.split_once("://")?;
            Some((kind.to_owned(), rest.strip_prefix(all)?.to_owned()))
        }) else {
            return Ok(self);
        };
        Self::read(&format!("{}://localhost{}", rest.0, rest.1))
    }
    pub fn url(&self) -> &str {
        &self.url
    }
    pub fn host(&self) -> &str {
        &self.host
    }
    pub fn near(&self) -> bool {
        self.near
    }
    /// "localhost:5173", as people call it.
    pub fn place(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.host),
            None => self.host.clone(),
        }
    }
    /// The same page for a field: without what goes without saying.
    pub fn short(&self) -> &str {
        let bare = self.url.strip_prefix("http://").unwrap_or(&self.url);
        match bare.strip_suffix('/') {
            Some(only) if !only.contains('/') => only,
            _ => bare,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(words: &str) -> (String, bool) {
        let address = Address::typed(words).unwrap_or_else(|e| panic!("{words}: {e:?}"));
        (address.url, address.near)
    }

    #[test]
    fn people_type_only_a_part_of_it() {
        for (words, url) in [
            ("5173", "http://localhost:5173/"),
            (":3000/admin?a=1", "http://localhost:3000/admin?a=1"),
            (" localhost:8080 ", "http://localhost:8080/"),
            ("LOCALHOST", "http://localhost/"),
            (
                "127.0.0.1:8000/a b".split(' ').next().unwrap(),
                "http://127.0.0.1:8000/a",
            ),
            ("0.0.0.0:8000", "http://localhost:8000/"),
            ("http://[::]:4000/x", "http://localhost:4000/x"),
            ("[::1]:4000", "http://[::1]:4000/"),
            ("app.localhost:3000#a", "http://app.localhost:3000/#a"),
            ("https://localhost:5173", "https://localhost:5173/"),
        ] {
            assert_eq!(typed(words), (url.into(), true), "{words}");
        }
        assert_eq!(typed("ornek.com/a"), ("https://ornek.com/a".into(), false));
        assert_eq!(
            typed("http://ornek.com"),
            ("http://ornek.com/".into(), false)
        );
        assert_eq!(
            typed("192.168.1.5:80"),
            ("https://192.168.1.5:80/".into(), false)
        );
        assert_eq!(typed("5173/<a>").0, "http://localhost:5173/%3Ca%3E");
    }

    #[test]
    fn nothing_but_web_pages_opens() {
        for words in [
            "file:///etc/passwd",
            "chrome://settings",
            "javascript:alert(1)",
            "data:text/html,x",
            "mailto:a@b.c",
            "ms-settings:privacy",
            "edge://flags",
            "view-source:http://localhost",
            "ftp://localhost/a",
            "about:blank",
        ] {
            assert_eq!(Address::typed(words), Err(Refused::Kind), "{words}");
        }
        assert_eq!(Address::typed("  "), Err(Refused::Empty));
    }

    #[test]
    fn a_host_cannot_look_like_this_computer() {
        for words in [
            "http://localhost@ornek.com/",
            "http://localhost:5173@ornek.com",
            "http://localhost\\@ornek.com",
            "http://127.1/",
            "http://0x7f000001/",
            "http://2130706433/",
            "http://localhost:99999/",
            "http://localhost:0/",
            "http://local host/",
            "http://lоcalhost/",
            "http:///a",
            "http:localhost",
            "http://[::1/",
            "http://a\u{7}b/",
        ] {
            assert!(Address::read(words).is_err(), "{words}");
        }
        for words in [
            "http://localhost.ornek.com/",
            "http://127.0.0.1.ornek.com/",
            "http://notlocalhost/",
            "http://128.0.0.1/",
            "http://[::2]/",
        ] {
            assert!(!Address::read(words).unwrap().near(), "{words}");
        }
    }

    #[test]
    fn it_is_shown_short() {
        let short = |words: &str| Address::typed(words).unwrap().short().to_owned();
        assert_eq!(short("5173"), "localhost:5173");
        assert_eq!(short("5173/a/"), "localhost:5173/a/");
        assert_eq!(short("https://ornek.com"), "https://ornek.com/");
        assert_eq!(Address::typed("5173/a").unwrap().place(), "localhost:5173");
        assert_eq!(Address::typed("ornek.com").unwrap().place(), "ornek.com");
    }
}
