//! What an agent asks the user, and what the user may answer. Whether an answer
//! fits its request is decided in `Ask::settle` and nowhere else.
use super::{unseen, visible};
use crate::model::clean;

/// More than this and the whole request is refused. It is never cut short.
const QUESTIONS: usize = 8;
const OPTIONS: usize = 12;
const NAME: usize = 256;
/// Bytes of everything the questions of a request say, and of a permission for a front
/// end that says nothing else in `Sink::room`.
pub(crate) const CARD: usize = 8 * 1024;
/// Bytes of a plan and of a permission in the window: a new file of a thousand lines.
pub const ROOM: usize = 64 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    /// "Komut", "Dosya değişikliği" or the tool name of the provider.
    pub action: String,
    /// The complete text of the card. Empty for questions.
    pub detail: String,
    /// The provider can remember a yes until the process of this chat ends. The
    /// text says exactly what is then allowed without asking.
    pub session: Option<String>,
    /// The remembered yes may outlive the chat.
    pub lasting: bool,
    /// `detail` is a plan in Markdown that waits for a go-ahead.
    pub plan: bool,
    /// Which sub-agent asks, when it is one that Huddlemux itself runs. Only for the eyes.
    pub by: String,
    /// Nobody can say whether a deny rule of the user forbids it. So only the user says yes to
    /// it, also where the mode of the chat would.
    pub unsure: bool,
    pub questions: Vec<Question>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    pub id: String,
    pub title: String,
    pub text: String,
    /// More than one choice may be picked.
    pub many: bool,
    /// Own words are allowed, beside or instead of the choices.
    pub free: bool,
    /// What the user types must not be readable on the screen.
    pub secret: bool,
    pub options: Vec<Choice>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub detail: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    Allow,
    /// Yes, and also to what `Ask::session` says.
    Session,
    #[default]
    Deny,
    /// No, with a note for the agent.
    DenyWith(String),
    /// One row per question, in the same order: the labels that were picked and
    /// at most one text of the user. An empty row leaves the question open.
    Choices(Vec<Vec<String>>),
}

/// Requests of which Ortak knows every field: those of Codex, of the tools that
/// belong to Claude Code, and the kinds of steps an ACP agent asks for.
pub(crate) fn known(action: &str) -> bool {
    matches!(
        action,
        "Komut" | "Dosya değişikliği" | "Ağ erişimi" | "Ek izinler" | "MCP aracı"
    ) || matches!(
        action,
        "Bash"
            | "Read"
            | "Edit"
            | "Write"
            | "MultiEdit"
            | "Grep"
            | "Glob"
            | "WebFetch"
            | "WebSearch"
    ) || matches!(
        action,
        "edit" | "delete" | "move" | "execute" | "read" | "search" | "fetch" | "think"
    )
}

/// A single line without characters that nobody could see.
fn line(text: &str) -> String {
    clean(&prose(text))
}
fn joiner(c: char) -> bool {
    matches!(c, '\u{200c}' | '\u{200d}')
}
/// What the eye gets of a text: joiners hold emoji together and are not seen.
fn seen(text: &str) -> String {
    clean(&text.replace(joiner, ""))
}
/// Text of several lines. Unlike on a permission, a hidden character may go:
/// no answer to a question or a plan grants anything. Joiners belong to emoji.
pub(super) fn prose(text: &str) -> String {
    let kept = |c: &char| *c == '\n' || joiner(*c) || !unseen(*c);
    let text = text.replace("\r\n", "\n").replace('\t', "    ");
    let text: String = text.chars().filter(kept).collect();
    if seen(&text).is_empty() {
        String::new()
    } else {
        text.trim().to_owned()
    }
}

impl Choice {
    pub fn new(label: &str, detail: &str) -> Self {
        Self {
            label: line(label),
            detail: prose(detail),
        }
    }
}
impl Question {
    pub fn new(id: &str, title: &str, text: &str) -> Self {
        Self {
            id: id.to_owned(),
            title: line(title),
            text: prose(text),
            ..Default::default()
        }
    }
    fn offers(&self, answer: &str) -> bool {
        self.options.iter().any(|o| o.label == answer)
    }
    fn size(&self) -> usize {
        let options = self.options.iter().map(|o| o.label.len() + o.detail.len());
        self.title.len() + self.text.len() + options.sum::<usize>()
    }
    /// It says something, every choice can be told from the others, and there
    /// is a way to answer.
    fn sound(&self) -> bool {
        let once = |i: usize, label: &str| {
            let mut before = self.options[..i].iter();
            before.all(|o| seen(&o.label) != seen(label))
        };
        !(self.title.is_empty() && self.text.is_empty())
            && self.id.len() <= NAME
            && self.options.len() <= OPTIONS
            && (self.free || !self.options.is_empty())
            && self
                .options
                .iter()
                .enumerate()
                .all(|(i, o)| !o.label.is_empty() && once(i, &o.label))
    }
    fn takes(&self, row: &[String]) -> bool {
        let own: Vec<_> = row.iter().filter(|s| !self.offers(s)).collect();
        let once = |(i, s): (usize, &String)| !row[..i].contains(s);
        (self.many || row.len() <= 1)
            && own.len() <= usize::from(self.free)
            && row.iter().enumerate().all(once)
            && own
                .iter()
                .all(|s| !s.trim().is_empty() && s.len() <= Ask::WORDS)
    }
}
impl Ask {
    /// Bytes the user may write in one answer or note.
    pub const WORDS: usize = 4 * 1024;

    /// A request for a yes or a no. The card must hold all of it.
    pub fn new(action: &str, detail: &str) -> Self {
        Self {
            action: visible(action),
            detail: visible(detail),
            ..Default::default()
        }
    }
    /// A plan that waits for a go-ahead.
    pub fn with_plan(action: &str, plan: &str) -> Self {
        Self {
            action: line(action),
            detail: prose(plan),
            plan: true,
            ..Default::default()
        }
    }
    pub fn with_questions(action: &str, questions: Vec<Question>) -> Self {
        Self {
            action: line(action),
            questions,
            ..Default::default()
        }
    }
    /// A plain permission: neither a question nor a plan.
    pub fn permission(&self) -> bool {
        !self.plan && self.questions.is_empty()
    }
    /// Whether a front end with this room cannot show all of a permission.
    pub(crate) fn exceeds(&self, room: usize) -> bool {
        self.permission() && self.detail.len() > room
    }
    /// Whether a card may take `detail` apart. If not, it has to show the text as
    /// it is: a field that means nothing to the user in a request of Codex can be
    /// all that matters to another tool.
    pub fn known(&self) -> bool {
        known(&self.action)
    }
    /// Whether the user can be shown all of it and can answer it.
    pub fn fits(&self) -> bool {
        let list = &self.questions;
        let once = |i: usize, id: &str| list[..i].iter().all(|q| q.id != id);
        let said = if list.is_empty() {
            !self.detail.trim().is_empty() && self.detail.len() <= ROOM
        } else {
            !self.plan
                && self.detail.is_empty()
                && list.len() <= QUESTIONS
                && list.iter().map(Question::size).sum::<usize>() <= CARD
                && list
                    .iter()
                    .enumerate()
                    .all(|(i, q)| q.sound() && once(i, &q.id))
        };
        let session = self
            .session
            .as_ref()
            .is_none_or(|s| self.permission() && !s.trim().is_empty() && s.len() <= CARD);
        said && session && !self.action.trim().is_empty() && self.action.len() <= NAME
    }
    /// The answer that counts. Whatever does not fit the request is a no, so a
    /// front end cannot allow anything by mistake.
    pub fn settle(&self, answer: Answer) -> Answer {
        match answer {
            Answer::Allow if self.questions.is_empty() => Answer::Allow,
            Answer::Session if self.permission() && self.session.is_some() => Answer::Session,
            Answer::Choices(rows) if self.answered(&rows) => Answer::Choices(rows),
            // Nothing is granted, so the start of a long note beats none at all.
            Answer::DenyWith(note) if !note.trim().is_empty() => {
                Answer::DenyWith(super::detail::head(note.trim(), Self::WORDS).to_owned())
            }
            _ => Answer::Deny,
        }
    }
    /// The answers in the words of a message, for questions that nobody waits for. With more
    /// than one question each goes along with its own, and so does a single one while the
    /// assistant is at something else.
    pub fn told(&self, rows: &[Vec<String>], busy: bool) -> String {
        let alone = self.questions.len() == 1 && !busy;
        let all = self.questions.iter().zip(rows);
        let words = all.filter(|(_, row)| !row.is_empty()).map(|(q, row)| {
            let said = row.join(", ");
            let asked = if q.text.is_empty() { &q.title } else { &q.text };
            match alone {
                true => said,
                false => format!("{asked}\n{said}"),
            }
        });
        words.collect::<Vec<_>>().join("\n\n")
    }
    fn answered(&self, rows: &[Vec<String>]) -> bool {
        !self.plan
            && rows.len() == self.questions.len()
            && rows.iter().any(|row| !row.is_empty())
            && self.questions.iter().zip(rows).all(|(q, row)| q.takes(row))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(rows: &[&[&str]]) -> Answer {
        let row = |r: &&[&str]| r.iter().map(|s| (*s).to_owned()).collect();
        Answer::Choices(rows.iter().map(row).collect())
    }
    fn question(id: &str, options: &[&str]) -> Question {
        Question {
            options: options.iter().map(|o| Choice::new(o, "")).collect(),
            ..Question::new(id, "Başlık", "Hangisi?")
        }
    }

    #[test]
    fn only_an_answer_that_fits_its_request_counts() {
        let plain = Ask::new("Komut", "ls");
        let session = Ask {
            session: Some("Aynı komut sorulmadan çalışır.".into()),
            ..plain.clone()
        };
        let plan = Ask::with_plan("Plan", "# Plan");
        let asking = Ask::with_questions("Soru", vec![question("a", &["Evet", "Hayır"])]);
        for ask in [&plain, &session, &plan, &asking] {
            assert!(ask.fits(), "{ask:?}");
            assert_eq!(ask.settle(Answer::Deny), Answer::Deny);
            let note = Answer::DenyWith("Önce test et.".into());
            assert_eq!(ask.settle(note.clone()), note);
        }
        let yes = Answer::Allow;
        for (ask, allow, whole) in [
            (&plain, true, false),
            (&session, true, true),
            (&plan, true, false),
            (&asking, false, false),
        ] {
            assert_eq!(ask.settle(yes.clone()) == yes, allow, "{ask:?}");
            let kept = ask.settle(Answer::Session) == Answer::Session;
            assert_eq!(kept, whole, "{ask:?}");
            let chosen = ask.settle(rows(&[&["Evet"]])) != Answer::Deny;
            assert_eq!(chosen, !ask.questions.is_empty(), "{ask:?}");
        }
        // Both at once is no request Ortak knows, so nothing can say yes to it.
        let both = Ask {
            plan: true,
            ..asking
        };
        assert!(!both.fits());
        assert_eq!(both.settle(Answer::Allow), Answer::Deny);
        assert_eq!(both.settle(rows(&[&["Evet"]])), Answer::Deny);
    }

    #[test]
    fn choices_must_have_been_offered() {
        let one = question("a", &["Evet", "Hayır"]);
        let many = Question {
            many: true,
            ..question("b", &["x", "y", "z"])
        };
        let free = Question {
            free: true,
            many: true,
            ..question("c", &["x"])
        };
        let ask = Ask::with_questions("Soru", vec![one, many, free]);
        let long = "x".repeat(Ask::WORDS + 1);
        for (answer, ok) in [
            (
                vec![&["Evet"][..], &["x", "z"], &["x", "kendi sözüm"]],
                true,
            ),
            (vec![&[], &[], &["yalnız bu"]], true),
            (vec![&["Hayır"], &[], &[]], true),
            // Nothing answered at all.
            (vec![&[], &[], &[]], false),
            (vec![&["Evet"], &["x"]], false),
            (vec![&["Evet"], &["x"], &["x"], &["x"]], false),
            (vec![&["Evet", "Hayır"], &[], &[]], false),
            (vec![&["Belki"], &[], &[]], false),
            (vec![&["evet"], &[], &[]], false),
            (vec![&[], &["x", "x"], &[]], false),
            (vec![&[], &["x", "başka"], &[]], false),
            (vec![&[], &[], &["bir", "iki"]], false),
            (vec![&[], &[], &["  \n"]], false),
            (vec![&[], &[], &[long.as_str()]], false),
        ] {
            let answer = rows(&answer);
            let settled = ask.settle(answer.clone());
            assert_eq!(settled == answer, ok, "{answer:?}");
            assert!(ok || settled == Answer::Deny);
        }
    }

    #[test]
    fn a_request_is_shown_whole_or_not_at_all() {
        let long = "x".repeat(ROOM);
        for ask in [Ask::new, Ask::with_plan] {
            assert!(ask("Write", &long).fits());
            assert!(!ask("Write", &format!("{long}x")).fits());
        }
        // Written out it is longer, and that is what the card shows.
        assert!(!Ask::new("Komut", &"\t".repeat(ROOM / 4)).fits());
        // Not every front end has so much room.
        let small = Ask::new("Komut", &"x".repeat(CARD));
        assert!(!small.exceeds(CARD) && small.exceeds(CARD - 1));
        assert!(!Ask::with_plan("Plan", &long).exceeds(CARD));
        for (action, detail) in [("Komut", " \n"), (" ", "ls"), (long.as_str(), "ls")] {
            assert!(!Ask::new(action, detail).fits());
        }
        let ask = |list| Ask::with_questions("Soru", list);
        let choices: Vec<_> = (0..13).map(|n| format!("s{n}")).collect();
        let choices: Vec<_> = choices.iter().map(String::as_str).collect();
        let list = |n: usize| (0..n).map(|n| question(&n.to_string(), &["x"])).collect();
        assert!(ask(vec![question("a", &choices[..12])]).fits());
        assert!(!ask(vec![question("a", &choices)]).fits());
        assert!(ask(list(8)).fits());
        assert!(!ask(list(9)).fits());
        assert!(!ask(vec![question("a", &["x"]), question("a", &["x"])]).fits());
        assert!(!ask(vec![question("a", &["x", "x"])]).fits());
        assert!(!ask(vec![question("a", &["x", " "])]).fits());
        assert!(!ask(vec![question("a", &[])]).fits());
        // Two choices that look alike, and one that nobody sees.
        assert!(!ask(vec![question("a", &["Evet", "Evet\u{200d}"])]).fits());
        assert!(!ask(vec![question("a", &["Evet \u{200d}", "Evet"])]).fits());
        assert!(!ask(vec![question("a", &["Evet", "\u{200c}"])]).fits());
        assert!(ask(vec![question("a", &["👩\u{200d}💻", "👩"])]).fits());
        let silent = Question {
            free: true,
            ..Question::new("a", "\u{200d}", "\n\u{200c} ")
        };
        assert!(!ask(vec![silent]).fits());
        assert!(!ask(vec![question("a", &[&long])]).fits());
        assert!(!ask(vec![Question::new("a", "", "\u{200b}")]).fits());
        let mut free = question("a", &[]);
        free.free = true;
        assert!(ask(vec![free]).fits());
    }

    #[test]
    fn a_remembered_yes_belongs_to_a_permission() {
        let with = |ask: Ask, text: &str| Ask {
            session: Some(text.into()),
            ..ask
        };
        assert!(with(Ask::new("Komut", "ls"), "Aynı komut.").fits());
        assert!(!with(Ask::new("Komut", "ls"), " ").fits());
        assert!(!with(Ask::new("Komut", "ls"), &"x".repeat(CARD + 1)).fits());
        assert!(!with(Ask::with_plan("Plan", "x"), "Her şey.").fits());
        let asking = Ask::with_questions("Soru", vec![question("a", &["x"])]);
        assert!(!with(asking, "Her şey.").fits());
    }

    #[test]
    fn hidden_characters_are_written_out_or_dropped() {
        assert_eq!(Ask::new("Ko\u{202e}mut", "a\tb").action, "Ko<U+202E>mut");
        assert_eq!(Ask::new("Komut", "a\tb").detail, "a<U+0009>b");
        // The other end of a connection cleans the text once more.
        let shown = Ask::new("Komut", "a\u{2060}\u{e0041}b\t").detail;
        assert_eq!(Ask::new("Komut", &shown).detail, shown);
        let plan = Ask::with_plan("Plan", "\r\n# Baş\u{202e}lık\r\n\t- iş\u{1b}[2J\n");
        assert_eq!(plan.detail, "# Başlık\n    - iş[2J");
        let q = Question::new("a", "İki\nsatır", " Bir\niki\u{200b} ");
        assert_eq!(
            (q.title.as_str(), q.text.as_str()),
            ("İki satır", "Bir\niki")
        );
        let c = Choice::new("Evet\u{200b}\n", "bir\niki");
        assert_eq!((c.label.as_str(), c.detail.as_str()), ("Evet", "bir\niki"));
        assert_eq!(Choice::new("\u{3164}\u{2060}", "").label, "");
        assert_eq!(Choice::new("👩\u{200d}💻", "").label, "👩\u{200d}💻");
    }

    #[test]
    fn a_long_note_keeps_its_start() {
        let ask = Ask::new("Komut", "ls");
        let Answer::DenyWith(note) = ask.settle(Answer::DenyWith("ş".repeat(Ask::WORDS))) else {
            panic!("the note is gone")
        };
        assert_eq!(note, "ş".repeat(Ask::WORDS / 2));
        assert_eq!(ask.settle(Answer::DenyWith(" \n".into())), Answer::Deny);
    }
}
