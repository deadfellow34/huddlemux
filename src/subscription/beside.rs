//! What an assistant says about its own settings and the servers of its tools. Nobody has
//! asked for that, but whoever misses a tool has to learn why.
use super::{Pipe, claude_compact, claude_stead, codex_own, hooks};
use crate::{
    json::Value,
    model::clean,
    secrets,
    stream::{Event, Sink},
};
use std::sync::{Arc, Mutex};

const CONFIG: &str = "Codex ayarlarıyla ilgili uyardı: ";
const REVIEW: &str = "Codex’in otomatik denetimi uyardı: ";
const MANY: &str = "MCP sunucuları açılamadı, araçları bu sohbette yok: ";
const ONE: &str = "” adlı MCP sunucusu açılamadı, araçları bu sohbette yok";
/// What Codex puts in front of the reason, after the name of the server.
const STARTS: &str = "MCP startup failed: ";
/// So many letters of the words of a program are shown, and of the name of a server.
pub(crate) const WORDS: usize = 240;
const NAME: usize = 60;
/// More than that is not worth a line of its own.
const MOST: usize = 32;

/// Whether a notice is one of these, which an SSH host passes on.
pub(crate) fn told(notice: &str) -> bool {
    [CONFIG, REVIEW].iter().any(|says| notice.starts_with(says))
        || told_of_servers(notice)
        || claude_compact::told(notice)
        || claude_stead::told(notice)
        || codex_own::told(notice)
        || hooks::told(notice)
}
/// Whether a notice is about servers that are not there. `servers` tells the same as a list.
pub(crate) fn told_of_servers(notice: &str) -> bool {
    notice.starts_with(MANY) || notice.contains(ONE)
}
/// What a chat has heard of it. It counts for all processes that the chat gets in turn, so
/// nothing is said again with each of them.
#[derive(Clone, Debug, Default)]
pub struct Told(Arc<Mutex<Heard>>);
#[derive(Debug, Default)]
struct Heard {
    warnings: Vec<String>,
    /// The servers that did not start.
    servers: Vec<String>,
}
impl Told {
    fn hear(&self, news: impl FnOnce(&mut Heard) -> Option<String>, out: &mut dyn Sink) {
        let news = news(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()));
        if let Some(news) = news {
            out.event(Event::Notice(news))
        }
    }
    /// The chat did not begin. The next try may say why once more.
    pub(super) fn forget(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Heard::default()
    }
}
impl Heard {
    fn warning(&mut self, words: &str) -> Option<String> {
        let text = format!("{CONFIG}{}", shown(words, WORDS));
        let new = !self.warnings.contains(&text) && self.warnings.len() < MOST;
        new.then(|| {
            self.warnings.push(text.clone());
            text
        })
    }
    fn failed(&mut self, server: &str, why: &str) -> Option<String> {
        let (name, why) = (shown(server, NAME), shown(why, WORDS));
        if name.is_empty() || self.servers.contains(&name) || self.servers.len() >= MOST {
            return None;
        }
        self.servers.push(name);
        // The window has one line for it, and a later text takes the place of an earlier one.
        Some(match (&*self.servers, &*why) {
            ([name], "") => format!("“{name}{ONE}"),
            ([name], why) => format!("“{name}{ONE}: {why}"),
            (names, _) => format!("{MANY}{}", names.join(", ")),
        })
    }
}
/// The reason of Codex, without the name of the server in front of it.
pub(super) fn reason(why: &str) -> &str {
    why.split_once(STARTS).map_or(why, |(_, why)| why)
}
/// Words of a program in one line, without what signs somebody in.
pub(crate) fn shown(words: &str, most: usize) -> String {
    let words = bare(&secrets::mask(&clean(words)));
    match words.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", words[..end].trim_end()),
        None => words,
    }
}
/// Of an address only the host is shown. A key can stand in every other part of it.
fn bare(words: &str) -> String {
    let (mut out, mut rest) = (String::new(), words);
    while let Some(sign) = rest.find("://") {
        let (before, address) = rest.split_at(sign + 3);
        let ends = |c: char| c.is_whitespace() || "\"'`<>(){}|\\,".contains(c);
        let (address, after) = address.split_at(address.find(ends).unwrap_or(address.len()));
        let host = address.find(['/', '?', '#']).unwrap_or(address.len());
        let (host, page) = address.split_at(host);
        out.push_str(before);
        out.push_str(host.rsplit('@').next().unwrap_or_default());
        if page.len() > 1 {
            out.push_str("/…")
        }
        rest = after
    }
    out + rest
}
/// Whether this line of Codex is about its settings, a server that did not start or a step
/// that its own review has turned down.
/// `warning` is left out: it comes with each new chat of somebody who has many skills.
pub(super) fn about(v: &Value<'_>) -> bool {
    match v["method"].text() {
        "configWarning" | "guardianWarning" => true,
        "mcpServer/startupStatus/updated" => v["params"]["status"].text() == "failed",
        _ => false,
    }
}
impl Pipe {
    /// Tells the user such a line of Codex.
    pub(super) fn warned(&self, v: &Value<'_>, out: &mut dyn Sink) -> bool {
        if !about(v) {
            return false;
        }
        let p = &v["params"];
        if let Some(told) = &self.told {
            match v["method"].text() {
                "configWarning" => {
                    let words = format!("{} {}", p["summary"].text(), p["details"].text());
                    told.hear(|heard| heard.warning(&words), out)
                }
                // Each one is about another step.
                "guardianWarning" => {
                    let words = shown(p["message"].text(), WORDS);
                    out.event(Event::Notice(format!("{REVIEW}{words}")))
                }
                _ => {
                    let why = reason(p["error"].text());
                    told.hear(|heard| heard.failed(p["name"].text(), why), out)
                }
            }
        }
        true
    }
    /// Claude Code names all servers at the start of each turn, without a reason. One that
    /// waits for a sign-in is no failure: many people have some that they never use.
    pub(super) fn missing(&self, init: &Value<'_>, out: &mut dyn Sink) {
        let Some(told) = &self.told else {
            return;
        };
        let servers = init["mcp_servers"].items().iter();
        for server in servers.filter(|server| server["status"].text() == "failed") {
            told.hear(|heard| heard.failed(server["name"].text(), ""), out)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::{
        json,
        subscription::{codex_stop::tests::conn, rpc, window::Window},
    };

    /// Recorded from `codex app-server` 0.179 with a broken configuration.
    const BROKEN: &str = r#"{"method":"configWarning","params":{"summary":"Invalid configuration; using defaults.","details":"/home/a/.codex/config.toml:2:13: unclosed table, expected `]`","path":"/home/a/.codex/config.toml","range":{"start":{"line":2,"column":13},"end":{"line":2,"column":13}}}}"#;
    fn server(name: &str, status: &str, why: &str) -> String {
        format!(
            r#"{{"method":"mcpServer/startupStatus/updated","params":{{"threadId":"d","name":"{name}","environmentId":null,"status":"{status}","durationMs":4,"error":{why},"failureReason":null}}}}"#
        )
    }
    const GONE: &str = r#""MCP client for `depo` failed to start: MCP startup failed: No such file or directory (os error 2)""#;

    #[test]
    fn a_server_that_does_not_start_is_told_once_in_a_chat() {
        let turn = r#"{"id":5,"result":{"turn":{"id":"t2"}}}
{"method":"turn/completed","params":{"threadId":"d","turn":{"id":"t2","status":"completed"}}}"#;
        let lines = [
            server("depo", "starting", "null"),
            server("depo", "failed", GONE),
            server("depo", "failed", GONE),
            server("arama", "ready", "null"),
        ];
        let script = format!("read ask; echo '{}\n{turn}'; read end", lines.join("\n"));
        let (mut window, told) = (Window::new(), Told::default());
        // Another process of the same chat says it again.
        for _ in 0..2 {
            let mut codex = conn(&script);
            codex.pipe.told = Some(told.clone());
            codex.codex_turn(Some("[]"), &mut window).unwrap();
        }
        let line = "“depo” adlı MCP sunucusu açılamadı, araçları bu sohbette yok: No such file or directory (os error 2)";
        assert_eq!(window.take(), [line]);
        assert_eq!(window.said, "", "it is no part of the answer");
        assert!(super::told(line));
        // The next one stands in the same line of the window.
        let more = server("posta", "failed", "null");
        let more = json::parse(more.as_bytes()).unwrap();
        let mut pipe = conn("read end").pipe;
        pipe.told = Some(told);
        assert!(pipe.warned(&more, &mut window));
        let both = "MCP sunucuları açılamadı, araçları bu sohbette yok: depo, posta";
        assert_eq!(window.take(), [both]);
        assert!(super::told(both));
    }

    #[test]
    fn what_the_review_of_codex_says_is_told_each_time() {
        let warns = r#"{"method":"guardianWarning","params":{"threadId":"d","message":"Automatic approval review rejected too many requests; interrupting the turn."}}"#;
        let turn = r#"{"id":5,"result":{"turn":{"id":"t2"}}}
{"method":"turn/completed","params":{"threadId":"d","turn":{"id":"t2","status":"interrupted","error":{"message":"x","codexErrorInfo":"tooManyDenials"}}}}"#;
        let (mut window, told) = (Window::new(), Told::default());
        for _ in 0..2 {
            let mut codex = conn(&format!("read ask; echo '{warns}\n{turn}'; read end"));
            codex.pipe.told = Some(told.clone());
            assert!(codex.codex_turn(Some("[]"), &mut window).is_err());
            let line = "Codex’in otomatik denetimi uyardı: Automatic approval review rejected too many requests; interrupting the turn.";
            assert_eq!(window.take(), [line]);
            assert!(super::told(line));
        }
    }

    #[test]
    fn a_broken_configuration_is_told_while_the_chat_begins() {
        let refused =
            r#"{"id":3,"error":{"code":-32600,"message":"failed to load configuration"}}"#;
        let mut window = Window::new();
        let mut pipe = conn(&format!("read ask; echo '{BROKEN}\n{refused}'; read end")).pipe;
        let told = Told::default();
        pipe.told = Some(told.clone());
        assert!(rpc(&mut pipe, 3, "thread/start", "{}", Some(&mut window)).is_err());
        let line = "Codex ayarlarıyla ilgili uyardı: Invalid configuration; using defaults. /home/a/.codex/config.toml:2:13: unclosed table, expected `]`";
        assert_eq!(window.take(), [line]);
        assert!(super::told(line));
        // It is the reason why the next try fails as well.
        let warning = json::parse(BROKEN.as_bytes()).unwrap();
        pipe.warned(&warning, &mut window);
        assert_eq!(window.take(), [""; 0]);
        told.forget();
        pipe.warned(&warning, &mut window);
        assert_eq!(window.take(), [line]);
    }

    #[test]
    fn a_server_that_failed_for_claude_is_told_and_one_without_a_sign_in_is_not() {
        let mut pipe = conn("read end").pipe;
        pipe.told = Some(Told::default());
        let mut window = Window::new();
        // At the first message Claude Code still waits for its servers.
        for (depo, lines) in [("pending", 0), ("failed", 1), ("failed", 0)] {
            let init = format!(
                r#"{{"type":"system","subtype":"init","mcp_servers":[{{"name":"depo","status":"{depo}","source":"user"}},{{"name":"takvim","status":"needs-auth","source":"claude.ai"}}]}}"#
            );
            pipe.missing(&json::parse(init.as_bytes()).unwrap(), &mut window);
            let line = "“depo” adlı MCP sunucusu açılamadı, araçları bu sohbette yok";
            assert_eq!(window.take(), vec![line; lines]);
            assert!(super::told(line));
        }
    }

    #[test]
    fn no_key_in_the_words_of_a_program_is_shown() {
        for (words, line) in [
            (
                "url (http://127.0.0.1:9/mcp?api_key=abcdef0123456789abcdef), when",
                "url (http://127.0.0.1:9/…), when",
            ),
            (
                "https://ali:gizli@a.example/s/0a1b2c3d4e5f/mcp yok",
                "https://a.example/… yok",
            ),
            (
                "https://a.example/ yok\n\u{202e}1",
                "https://a.example yok 1",
            ),
        ] {
            assert_eq!(shown(words, WORDS), line)
        }
        let key = format!("Bearer sk-ant-api03-{}", "a1B2c3D4".repeat(6));
        assert!(!shown(&key, WORDS).contains("a1B2"));
        let long = shown(&"ş ".repeat(400), WORDS);
        assert!(long.chars().count() <= WORDS + 1 && long.ends_with('…'));
    }
}
