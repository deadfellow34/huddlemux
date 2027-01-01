//! Sub-agents that Huddlemux runs itself. Claude Code can only start others of its own kind.
//! Here it gets tools that hand work to Codex, and this program answers them: each sub-agent
//! is a thread of Codex without a window. Claude Code asks for the tools over the pipe that
//! carries the chat, so nothing listens on a port and no other program is needed.
//!
//! `Ear` sits where the pipe is read and takes the lines that are for the tools. `desk`
//! answers them and keeps the list of the sub-agents, `seat` runs one of them, and `Hands` is
//! what the connection of the chat holds.
use crate::{
    agents::Roster,
    chat::{self, Chat},
    connection::Connection,
    json::{Value, quote},
    mode::Mode,
    stream::{Answer, Ask, Picks},
};
use std::sync::{Arc, mpsc};

mod desk;
mod native;
mod place;
mod seat;
#[cfg(test)]
pub(crate) mod tests;
mod tools;
use desk::{Desk, Word};
pub(crate) use tools::{asked, names as tool_names, title as tool_title};

/// In the hello of a host that can do it, and the name under which a message brings the choice.
pub const FEATURE: &str = "hands-v1";
pub const UNREAD: &str = "Bunu anlayamadım. Örneğin /subagents codex, /subagents codex gpt-6 high, /subagents ikisi ya da /subagents claude yaz.";
/// Only an assistant that leads can hand work to another one.
pub const WHERE: &str = "Bu seçim yalnızca Claude Code sohbetlerinde çalışır.";
/// How the assistant is told that its sub-agents have ended. The log keeps that as a message
/// of the user, so whoever reads the log has to know it.
pub(crate) const NEWS: &str = "<task-notification>\nThe sub-agents that you started have ended.";
/// The levels of Codex. Any other word names a model.
const EFFORTS: [&str; 6] = ["minimal", "low", "medium", "high", "xhigh", "max"];
/// The name of the server that the tools seem to come from.
pub(crate) const SERVER: &str = "huddlemux";
/// A line of the tools is never longer than this. One of the chat can be.
const LINE: usize = 1024 * 1024;

/// Which assistant does the work that the one of the chat hands out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum By {
    /// The assistant of the chat starts sub-agents of its own kind.
    #[default]
    Own,
    Codex,
    /// It decides for each task.
    Both,
}
impl By {
    pub const ALL: [By; 3] = [By::Own, By::Codex, By::Both];
    /// The key in a file and over SSH. It never changes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Own => "own",
            Self::Codex => "codex",
            Self::Both => "both",
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|by| by.name() == name)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Own => "Claude",
            Self::Codex => "Codex",
            Self::Both => "İkisi de",
        }
    }
}
/// What the user has picked for the sub-agents of a chat.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub by: By,
    /// For those of Codex. None: what Codex itself is set to.
    pub model: Option<String>,
    pub effort: Option<String>,
}
impl Choice {
    pub fn encode(&self) -> String {
        let word = |s: &Option<String>| s.as_deref().map_or("null".into(), quote);
        format!(
            r#"{{"by":"{}","model":{},"effort":{}}}"#,
            self.by.name(),
            word(&self.model),
            word(&self.effort)
        )
    }
    /// What somebody has typed: "codex", "codex gpt-6 high", "ikisi", "claude".
    pub fn read(words: &str) -> Result<Self, &'static str> {
        let mut words = words.split_whitespace();
        let by = match words.next().unwrap_or_default().to_lowercase().as_str() {
            "codex" => By::Codex,
            "claude" => By::Own,
            "ikisi" | "both" => By::Both,
            _ => return Err(UNREAD),
        };
        let mut choice = Self {
            by,
            ..Self::default()
        };
        for word in words {
            let place = match word {
                "auto" | "otomatik" => continue,
                _ if EFFORTS.contains(&word) => &mut choice.effort,
                _ if chat::validate(word).is_ok() => &mut choice.model,
                _ => return Err(UNREAD),
            };
            if by == By::Own || place.replace(word.into()).is_some() {
                return Err(UNREAD);
            }
        }
        Ok(choice)
    }
    /// "Codex · gpt-6 · high"
    pub fn label(&self) -> String {
        let who = match self.by {
            By::Both => "Claude ve Codex",
            by => by.label(),
        };
        let more = [&self.model, &self.effort].into_iter().flatten();
        let more = more.filter(|_| self.by != By::Own).map(String::as_str);
        let all: Vec<_> = std::iter::once(who).chain(more).collect();
        all.join(" · ")
    }
    /// What does not read as a choice is none: the assistant keeps its own sub-agents.
    pub fn decode(v: &Value<'_>) -> Self {
        let word = |key: &str| {
            let word = v[key].text();
            (!word.is_empty() && word != "auto" && chat::validate(word).is_ok())
                .then(|| word.to_owned())
        };
        Self {
            by: By::parse(v["by"].text()).unwrap_or_default(),
            model: word("model"),
            effort: word("effort"),
        }
    }
}
/// Whether the assistant of this chat gets the tools.
pub(crate) fn wanted(chat: &Chat) -> bool {
    chat.connection == Connection::Claude
        && chat.hands.by != By::Own
        && !chat.background
        && !chat.no_agents
}
/// Its own sub-agents are switched off then, so that all of them are of Codex.
pub(crate) fn instead(chat: &Chat) -> bool {
    wanted(chat) && chat.hands.by == By::Codex
}
/// How freely its sub-agents work until it is known what is in force. They never get more
/// than the assistant that they work for, and nobody knows yet what its own settings allow.
fn at_first(chat: &Chat) -> Mode {
    match chat.rights() {
        (_, true) | (Mode::Provider, _) => Mode::Ask,
        (mode, _) => mode,
    }
}
/// The same in the first line that it gets.
const HELLO: &str = r#","sdkMcpServers":["huddlemux"]"#;
const MIXED: &str = r#","sdkMcpServers":["huddlemux"],"hooks":{"PreToolUse":[{"matcher":"^(Agent|Task)$","hookCallbackIds":["huddlemux-room"]}]}"#;
fn mixed(chat: &Chat) -> bool {
    chat.hands.by == By::Both && chat.subagent_limit.is_some()
}
/// The program with which Claude Code is started learns of the tools like this.
pub(crate) fn flags() -> [String; 2] {
    let server = format!(r#"{{"mcpServers":{{"{SERVER}":{{"type":"sdk","name":"{SERVER}"}}}}}}"#);
    ["--mcp-config".into(), server]
}

/// Takes the lines for the tools out of what Claude Code says. They are answered at once,
/// also while a card is open or nobody reads the chat.
pub(crate) struct Ear(mpsc::Sender<Word>, bool);
impl Ear {
    pub(crate) fn takes(&self, line: &[u8]) -> bool {
        let head = &line[..line.len().min(512)];
        let near = |word: &[u8]| head.windows(word.len()).any(|part| part == word);
        let control =
            near(b"control_request") && (near(b"mcp_message") || self.1 && near(b"hook_callback"));
        // A tool result can precede the type field, even on a very long line.
        let watch = self.1
            && (line.len() > head.len()
                || near(b"\"system\"")
                || near(b"control_cancel_request")
                || near(b"\"user\""));
        if !(control || watch) {
            return false;
        }
        let Some(v) = crate::json::parse(line) else {
            return false;
        };
        if v["type"].text() != "control_request" {
            // Keep native launches and completions in pipe order with the MCP calls.
            if watch && let Some(event) = native::event(&v) {
                let _ = self.0.send(Word::Native(event));
            }
            return false;
        }
        let request = &v["request"];
        let ours = match request["subtype"].text() {
            "mcp_message" => line.len() <= LINE && request["server_name"].text() == SERVER,
            "hook_callback" => self.1 && request["callback_id"].text() == "huddlemux-room",
            _ => false,
        };
        ours && self.0.send(Word::Line(line.to_vec())).is_ok()
    }
}
/// A permission that a sub-agent waits for.
pub(crate) struct Wish {
    pub key: u64,
    pub ask: Ask,
}
/// The sub-agents of one connection. All of them end with it.
pub(crate) struct Hands(Arc<Desk>);
impl Hands {
    /// `say` brings a line to Claude Code.
    pub(crate) fn open(
        chat: &Chat,
        say: impl Fn(&str) + Send + 'static,
    ) -> std::io::Result<(Self, Ear)> {
        Self::open_with(chat, say, seat::run)
    }
    fn open_with(
        chat: &Chat,
        say: impl Fn(&str) + Send + 'static,
        run: desk::Run,
    ) -> std::io::Result<(Self, Ear)> {
        let (tx, rx) = mpsc::channel();
        let desk = Arc::new(Desk::new(chat, tx.clone(), run));
        desk::attend(desk.clone(), rx, say)?;
        Ok((Self(desk), Ear(tx, mixed(chat))))
    }
    pub(crate) fn hello(&self) -> &'static str {
        if self.0.mixed() { MIXED } else { HELLO }
    }
    /// What counts for those that begin from now on.
    pub(crate) fn lead(&self, chat: &Chat) {
        self.0.lead(chat)
    }
    /// How freely they work now.
    pub(crate) fn mode(&self) -> Mode {
        self.0.mode()
    }
    /// A sub-agent that runs with more than that is interrupted, and goes on with this.
    pub(crate) fn rule(&self, mode: Mode) {
        self.0.rule(mode)
    }
    /// What `rule` does once the open card is answered. Until then they get no more than the
    /// user has picked meanwhile.
    pub(crate) fn guard(&self, picks: Option<Picks>) -> impl Fn() + use<> {
        let desk = self.0.clone();
        move || {
            if let Some(mode) = picks.as_ref().and_then(|picks| picks()) {
                desk.narrow(mode)
            }
        }
    }
    /// Brings the rows up to date. True when one has changed.
    pub(crate) fn report(&self, crew: &mut Roster) -> bool {
        self.0.report(crew)
    }
    /// The oldest permission that waits. It stays until it is answered.
    pub(crate) fn wish(&self) -> Option<Wish> {
        self.0.wish()
    }
    pub(crate) fn waits(&self, key: u64) -> bool {
        self.0.waits(key)
    }
    pub(crate) fn answer(&self, key: u64, answer: Answer) {
        self.0.answer(key, answer)
    }
    /// What the assistant has not asked for: those that ended after its last word.
    pub(crate) fn news(&self) -> Option<String> {
        self.0.news()
    }
    /// Ends the one with this name. False when there is none.
    pub(crate) fn end(&self, id: &str) -> bool {
        self.0.end(id)
    }
}
impl Hands {
    /// The assistant is gone. Its sub-agents end, and the rows say so.
    pub(crate) fn over(self, crew: &mut Roster) {
        self.0.close();
        self.0.report(crew);
    }
}
impl Drop for Hands {
    fn drop(&mut self) {
        self.0.close()
    }
}
