//! UI-independent event contract. A sink belongs to one session and one turn.
use crate::{connection::Capabilities, hud::Hud, mode::Mode};
use std::time::Duration;

/// Tells which mode waits to be taken (`Sink::picks`).
pub type Picks = Box<dyn Fn() -> Option<Mode> + Send>;
pub(crate) mod ask;
pub(crate) mod change;
mod commands;
pub(crate) mod detail;
pub(crate) mod diff;
pub(crate) mod pieces;
mod proposal;
pub(crate) use ask::CARD;
pub use ask::{Answer, Ask, Choice, Question, ROOM};
pub use commands::CommandInfo;
pub(crate) use proposal::proposal;
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OptionList {
    pub id: String,
    pub label: String,
    pub current: String,
    pub items: Vec<(String, String)>,
    pub method: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub model: OptionList,
    pub effort: OptionList,
    pub mode: OptionList,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub status: String,
    pub patch: String,
    pub kind: String,
    pub detail: String,
    // The next three are untrusted text for the window, and for the terminal at
    // `Detail::Full`. Below that it shows only the command that runs. They never go to the
    // disk or an activity line: `label` and `detail` do. Over SSH they go only to a window
    // that asks for them (remote::bridge::story), and to the page of a share the first two,
    // without what signs somebody in (remote::sessions::phone::steps).
    /// What was asked: the command, path, pattern, address or MCP call.
    pub input: String,
    /// The end of what came back.
    pub output: String,
    /// Why Ortak answered a request without a card, and what the user can do.
    pub reason: String,
    pub duration: Option<u64>,
    pub exit: Option<i64>,
}
impl Tool {
    /// Tool titles may contain file paths and arguments. Keep activity labels generic.
    pub fn label(&self) -> &'static str {
        match self.kind.as_str() {
            "Bash" => "Bash",
            "PowerShell" => "PowerShell",
            "Read" => "Read",
            "Write" => "Write",
            "Edit" => "Edit",
            "Grep" => "Grep",
            "Glob" => "Glob",
            "MCP" | "mcpToolCall" => "MCP",
            "read" | "read_file" => "Dosya okuma",
            "execute" | "commandExecution" => "Komut",
            "edit" | "fileChange" | "write" => "Dosya değişikliği",
            "search" | "webSearch" => "Arama",
            "fetch" => "Kaynak okuma",
            "imageView" => "Görsel inceleme",
            "imageGeneration" => "Görsel oluşturma",
            "requestUserInput" | "elicitation" => "Soru",
            "permissions" => "İzin isteği",
            _ => "Araç",
        }
    }
}
// Events are handed over one at a time. A box around every tool step saves nothing.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum Event {
    Options(Box<Settings>, Capabilities),
    Tool(Tool),
    Agents(Vec<crate::agents::Agent>),
    /// All commands that run on without the assistant waiting for them.
    Chores(Vec<crate::chores::Chore>),
    /// All MCP servers of the assistant, as they are now.
    Servers(Vec<crate::servers::Server>),
    Limits(Vec<crate::allowance::Card>),
    History(bool, String),
    Notice(String),
    Plan(Vec<String>),
    /// What the assistant says between its steps, when the provider keeps that
    /// apart from the answer. It comes in pieces; an empty one starts the next
    /// remark. The same text is in `Progress::note`, but only the latest. Whoever sees
    /// no summaries misses nothing, except for the one that `needed` knows.
    Remark(String),
    /// The plan a turn made, in Markdown and in one piece of at most 64 KiB. A
    /// later one takes its place. The user decides about it with a new message.
    Proposal(String),
    /// The questions that the assistant has asked without waiting for an answer: it works on, and
    /// the user answers with a message. They stand in its answer as text too. Each list takes the
    /// place of the one before.
    Standing(Vec<Question>),
    /// What the assistant thinks that the user could write next. It comes after the answer.
    Next(String),
    /// The mode in force. Told when it is not the one the user picked, and from then
    /// on whenever it changes. None: one that only the provider has a name for.
    Mode(Option<Mode>),
    Commands(Vec<CommandInfo>),
    /// Another chat can take this one along up to here. Told while a turn runs, each time
    /// instead of the one before. None: no earlier point counts any longer.
    Mark(Option<crate::fork::Fork>),
    /// The name that Claude Code has just given a new chat. Its log can be found by it while
    /// the first turn still runs; the chat itself is told at the end.
    Session(String),
    Stop(String),
    Failure(crate::failure::Failure),
    /// What the assistant said about the failure before this, where Huddlemux knows no reason.
    /// These are its own words, in one line, short and without what signs somebody in. They
    /// are for the card alone and for no report.
    Reason(String),
}
/// Codex begins its answer anew. The first half stays, as nothing can be taken back.
pub(crate) const AGAIN: &str = "Bağlantı koptu, yanıt baştan yazılıyor.";
/// Whether a remark is of Huddlemux itself and the answer cannot be understood without it, so
/// that it is shown at every level. The sentence tells it, and no field beside it, because it
/// also comes over SSH: for another version it is a remark like any other.
pub fn needed(remark: &str) -> bool {
    remark == AGAIN
}
/// Characters that leave no mark on the screen or turn the text around them. A
/// request could say more with them than the user sees.
pub(crate) fn unseen(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{17b4}'..='\u{17b5}'
                | '\u{180b}'..='\u{180f}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{3164}'
                | '\u{feff}'
                | '\u{ffa0}'
                | '\u{fff0}'..='\u{fffb}'
                | '\u{1bca0}'..='\u{1bca3}'
                | '\u{1d173}'..='\u{1d17a}'
                | '\u{e0000}'..='\u{e0fff}'
        )
}
pub fn visible(detail: &str) -> String {
    let mut out = String::new();
    let mut shaped = false;
    for c in detail.chars() {
        // One of these gives the sign before it another look, as in many emoji.
        // More of them in a row change nothing that could be seen.
        let shapes = matches!(c, '\u{fe00}'..='\u{fe0f}');
        if (c != '\n' && unseen(c)) || (shapes && shaped) {
            out.push_str(&format!("<U+{:04X}>", c as u32))
        } else {
            out.push(c)
        }
        shaped = shapes
    }
    out
}
/// What becomes of messages into the running turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Steering {
    /// The turn takes them. Never told when that is not certain.
    Ready,
    /// The provider has read the last one. Claude Code does that between two steps, so
    /// it can take as long as a command runs.
    Accepted,
    /// It was not read, or nobody knows.
    Unconfirmed,
}
pub trait Sink {
    fn steering(&mut self, _state: Steering) {}
    fn take_direction(&mut self) -> Option<String> {
        None
    }
    /// One complete instruction for a provider that can take pictures mid-turn.
    fn take_direction_with_pictures(&mut self) -> Option<(String, Vec<crate::picture::Picture>)> {
        self.take_direction().map(|text| (text, Vec::new()))
    }
    /// A mode the user picked, handed over once. Claude Code can change it while a
    /// turn runs. For everybody else it counts from the next message, with the chat.
    fn take_mode(&mut self) -> Option<Mode> {
        None
    }
    /// Looks at the mode that waits to be taken. While a card is open nobody takes it, and it
    /// can count for others already.
    fn picks(&self) -> Option<Picks> {
        None
    }
    /// A chore that the user ends, by its name.
    fn take_end(&mut self) -> Option<String> {
        None
    }
    /// What the user wants of an MCP server.
    fn take_server(&mut self) -> Option<crate::servers::Order> {
        None
    }
    fn session(&mut self, _chat: &crate::chat::Chat) {}
    fn state(&mut self) -> &mut Hud;
    fn push(&mut self, text: &str);
    fn refresh(&mut self) {}
    fn limits(&mut self, mut cards: Vec<crate::allowance::Card>, full: bool) {
        if cards.is_empty() && !full {
            return;
        }
        let owner = self.state().owner();
        if full {
            self.state().quota = None;
            if cards.is_empty() {
                let now = crate::time::now();
                cards.push(crate::allowance::Card::cleared(owner, now));
            }
        }
        cards.iter_mut().for_each(|card| card.whose = owner.1);
        crate::allowance::update(&mut self.state().limits, cards, full);
        let event = Event::Limits(self.state().limits.clone());
        self.event(event);
        self.refresh();
    }
    fn agents(&mut self) {
        let rows = self.state().progress.agents.rows.clone();
        if !rows.is_empty() {
            self.event(Event::Agents(rows));
            self.refresh()
        }
    }
    fn cancelled(&self) -> bool {
        false
    }
    /// The message waits until another window is done with the chat.
    fn waits(&mut self, on: bool) {
        self.state().progress.phase = if on { crate::takeover::WAITS } else { "" }.into();
        self.refresh()
    }
    fn event(&mut self, _e: Event) {}
    fn approve(&mut self, _action: &str, _detail: &str) -> bool {
        false
    }
    fn approve_while(
        &mut self,
        action: &str,
        detail: &str,
        alive: &mut dyn FnMut() -> bool,
    ) -> bool {
        alive() && self.approve(action, detail) && alive()
    }
    /// Shows a request and waits for the answer. `alive` turns false once the
    /// provider no longer waits for one. Here everything but a yes is a no.
    fn ask(&mut self, ask: &Ask, alive: &mut dyn FnMut() -> bool) -> Answer {
        if ask.permission() && self.approve_while(&ask.action, &ask.detail, alive) {
            Answer::Allow
        } else {
            Answer::Deny
        }
    }
    /// Whether questions and plans can be shown. Without that the agent gets a
    /// no and the user reads on the step why.
    fn questions(&self) -> bool {
        false
    }
    /// Bytes of a permission that can be shown. A longer one is refused, and the user
    /// reads on the step why.
    fn room(&self) -> usize {
        ask::CARD
    }
    /// How long a request may wait for its answer. None: until the turn ends.
    fn patience(&self) -> Option<Duration> {
        Some(Duration::from_secs(120))
    }
    /// Shows a request without waiting. None: the answer comes from `decision`.
    fn request(&mut self, _key: u64, ask: &Ask) -> Option<Answer> {
        Some(self.ask(ask, &mut || true))
    }
    fn decision(&mut self) -> Option<(u64, Answer)> {
        None
    }
    fn withdraw(&mut self, _key: u64) {}
}

#[cfg(test)]
mod tests {
    use super::visible;

    #[test]
    fn a_character_that_nobody_can_see_is_written_out() {
        assert_eq!(visible("a\tb\u{202e}\nİş"), "a<U+0009>b<U+202E>\nİş");
        for hidden in [
            "\u{ad}",
            "\u{61c}",
            "\u{200b}",
            "\u{2028}",
            "\u{2060}",
            "\u{2064}",
            "\u{3164}",
            "\u{ffa0}",
            "\u{e0041}",
        ] {
            let shown = visible(&format!("a{hidden}b"));
            assert!(
                shown.starts_with("a<U+") && shown.ends_with(">b"),
                "{shown}"
            );
            assert_eq!(visible(&shown), shown);
        }
        // An emoji keeps its look, but a row of such signs could hide a message.
        for emoji in ["ı ❤\u{fe0f} ş", "1\u{fe0f}\u{20e3}"] {
            assert_eq!(visible(emoji), emoji);
        }
        let row = visible("❤\u{fe0f}\u{fe01}\u{fe0f}");
        assert_eq!(row, "❤\u{fe0f}<U+FE01><U+FE0F>");
        assert_eq!(visible(&row), row);
    }
}
