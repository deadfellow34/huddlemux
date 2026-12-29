//! Which documents may come, and in which bounds they live.
use super::{Page, Wait};
use crate::preview::{
    address::Address,
    engine::{Blocked, News, Port},
};
use serde_json::{Value, json};

/// Added to every page. What is not named here is forbidden: windows of its own, downloads,
/// and addresses that start a program. The browser keeps to it for all frames below, too.
const SANDBOX: &str = "sandbox allow-scripts allow-same-origin allow-forms allow-modals allow-pointer-lock allow-presentation allow-orientation-lock";

/// No page is this large. The browser would hold all of it before it is shown.
const LARGE: u64 = 32_000_000;
/// So many names of documents are kept, for the way back.
const PASSED: usize = 500;

/// Every document waits twice: before it is asked for and before it is shown.
pub fn watch() -> Value {
    let stage = |stage: &str| json!({"resourceType": "Document", "requestStage": stage});
    json!({"patterns": [stage("Request"), stage("Response")]})
}
/// A line of the browser about the sandbox is no fault of the page. Some of them say what
/// was blocked. None: it is about something else.
pub fn sandboxed(said: &Value) -> Option<Option<Blocked>> {
    let text = said["entry"]["text"].as_str().unwrap_or_default();
    if !text.contains("sandbox") {
        return None;
    }
    Some(match text {
        _ if text.starts_with("Download ") => Some(Blocked::Download),
        _ if text.contains("external protocol") => Some(Blocked::Program),
        // The page says this one by itself.
        _ => None,
    })
}
fn header<'a>(head: &'a Value, name: &str) -> Option<&'a str> {
    let all = head.as_array()?;
    let own = all.iter().find(|h| {
        let known = h["name"].as_str();
        known.is_some_and(|known| known.eq_ignore_ascii_case(name))
    })?;
    own["value"].as_str()
}
/// Whether a server points to a page: to a path, or to a whole address of the web.
fn leads_on(to: &str) -> bool {
    // The browser leaves these out before it reads the address.
    let to: String = to
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let to = to.trim_matches(|c: char| c <= ' ');
    let Some(end) = to.find([':', '/', '\\', '?', '#']) else {
        return true;
    };
    let web = ["http", "https"]
        .iter()
        .any(|own| to[..end].eq_ignore_ascii_case(own));
    web || !to[end..].starts_with(':')
}
/// A page that locks itself into a sandbox without an origin. The browser does not tell
/// such a page, or the guard beside it, where it goes. So it could start a program.
fn locks_itself(head: &Value) -> bool {
    let all = head.as_array().into_iter().flatten();
    let policies = all.filter(|h| {
        let name = h["name"].as_str();
        name.is_some_and(|name| name.eq_ignore_ascii_case("content-security-policy"))
    });
    let mut parts =
        policies.flat_map(|h| h["value"].as_str().unwrap_or_default().split([',', ';']));
    parts.any(|part| {
        let mut words = part.split_ascii_whitespace();
        let sandbox = words
            .next()
            .is_some_and(|word| word.eq_ignore_ascii_case("sandbox"));
        sandbox && !words.any(|word| word.eq_ignore_ascii_case("allow-same-origin"))
    })
}
/// The browser would save it as a file. The sandbox does not let it, but says nothing.
fn is_file(head: &Value) -> bool {
    let sent = header(head, "content-disposition")
        .unwrap_or_default()
        .trim_start();
    if sent.len() >= 10 && sent.as_bytes()[..10].eq_ignore_ascii_case(b"attachment") {
        return true;
    }
    let kind = header(head, "content-type")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let kind = kind.split(';').next().unwrap_or_default().trim();
    let Some((group, rest)) = kind.split_once('/') else {
        return false;
    };
    let read = ["json", "xml", "javascript"]
        .iter()
        .any(|word| rest.contains(word));
    group == "application" && !read
}
impl<P: Port> Page<P> {
    fn may(&self, address: &Address) -> bool {
        address.near() || self.allowed.contains(address.host())
    }
    fn stop(&mut self, request: &str) {
        let no = json!({"requestId": request, "errorReason": "Aborted"});
        self.call("Fetch.failRequest", no)
    }
    pub(super) fn paused(&mut self, said: &Value) {
        let Some(request) = said["requestId"].as_str() else {
            return;
        };
        let on = json!({"requestId": request});
        let main = said["frameId"].as_str() == Some(&self.own);
        let url = said["request"]["url"].as_str().unwrap_or_default();
        let web = url.starts_with("http://") || url.starts_with("https://");
        // A frame inside of the page is a part of the page. It is in the same sandbox.
        if !main {
            return match web {
                true => self.call("Fetch.continueRequest", on),
                false => self.stop(request),
            };
        }
        if let Some(status) = said["responseStatusCode"].as_u64() {
            let loader = said["networkId"].as_str().unwrap_or_default();
            return self.arrived((request, loader), status, &said["responseHeaders"]);
        }
        if said["responseErrorReason"].is_string() {
            return self.call("Fetch.continueRequest", on);
        }
        match Address::read(url) {
            Ok(address) if self.may(&address) => self.call("Fetch.continueRequest", on),
            Ok(address) => {
                self.stop(request);
                self.port.tell(News::Leaves(address.url().to_owned()))
            }
            Err(_) => {
                self.stop(request);
                self.blocks(Blocked::Program)
            }
        }
    }
    fn arrived(&mut self, (request, loader): (&str, &str), status: u64, head: &Value) {
        let on = json!({"requestId": request});
        if matches!(status, 301 | 302 | 303 | 307 | 308) && header(head, "location").is_some() {
            // The next address comes here again before it is asked for, unless it is none of
            // the web. That one would go straight to a program.
            return match leads_on(header(head, "location").unwrap_or_default()) {
                true => self.call("Fetch.continueRequest", on),
                false => {
                    self.stop(request);
                    self.blocks(Blocked::Program)
                }
            };
        }
        // These have no document, and the page stays where it is.
        if matches!(status, 100..=199 | 204 | 205 | 304) {
            return self.call("Fetch.continueRequest", on);
        }
        if is_file(head) {
            self.stop(request);
            return self.blocks(Blocked::Download);
        }
        let long = header(head, "content-length").and_then(|long| long.trim().parse().ok());
        if long.is_some_and(|long: u64| long > LARGE) || locks_itself(head) {
            let no = json!({"requestId": request, "errorReason": "BlockedByResponse"});
            return self.call("Fetch.failRequest", no);
        }
        if self.passed.len() == PASSED {
            self.passed.pop_front();
        }
        self.passed.push_back(loader.to_owned());
        let wait = Wait::Body(request.to_owned(), status, head.clone());
        self.ask("Fetch.getResponseBody", on, wait)
    }
    /// A document that the browser had fetched before anybody went there does not wait at
    /// the guard. It has no sandbox, and nobody was asked about its host. So it goes, and is
    /// asked for once more.
    pub(super) fn passed_by(&mut self, frame: &Value) -> bool {
        let url = frame["url"].as_str().unwrap_or_default();
        let web = url.starts_with("http://") || url.starts_with("https://");
        let known = frame["loaderId"].as_str().unwrap_or_default();
        if !web || frame["unreachableUrl"].is_string() || self.passed.iter().any(|own| own == known)
        {
            self.again = None;
            return false;
        }
        let Ok(address) = Address::read(url) else {
            self.call("Page.navigate", json!({"url": "about:blank"}));
            return true;
        };
        let may = self.may(&address);
        // Once is enough: this way there is nothing fetched beforehand.
        if may && self.again.as_deref() != Some(url) {
            self.again = Some(url.to_owned());
            self.go(address.url());
            return true;
        }
        self.call("Page.navigate", json!({"url": "about:blank"}));
        match may {
            true => log::warn!("preview: a page came past the guard twice"),
            false => self.port.tell(News::Leaves(address.url().to_owned())),
        }
        true
    }
    /// The document goes on to the browser with the sandbox in its head. The browser reads
    /// a head only once, so it is not enough to change it on the way.
    pub(super) fn deliver(
        &mut self,
        request: String,
        status: u64,
        head: Value,
        body: Result<Value, String>,
    ) {
        let text = match &body {
            Ok(all) => all["body"].as_str(),
            Err(_) => None,
        };
        let Some(text) = text else {
            let no = json!({"requestId": request, "errorReason": "Failed"});
            return self.call("Fetch.failRequest", no);
        };
        let plain = body.as_ref().is_ok_and(|all| all["base64Encoded"] != true);
        let mut packed = String::new();
        if plain {
            huddlemux_core::picture::encode(text.as_bytes(), &mut packed)
        } else {
            packed.push_str(text)
        }
        let mut head = match head {
            Value::Array(all) => all,
            _ => Vec::new(),
        };
        // They are about the bytes on the wire, which are unpacked now.
        head.retain(|h| {
            let name = h["name"].as_str().unwrap_or_default().to_ascii_lowercase();
            !matches!(
                &*name,
                "content-encoding" | "content-length" | "transfer-encoding"
            )
        });
        head.push(json!({"name": "Content-Security-Policy", "value": SANDBOX}));
        let page = json!({
            "requestId": request, "responseCode": status, "responseHeaders": head, "body": packed,
        });
        self.call("Fetch.fulfillRequest", page)
    }
}
