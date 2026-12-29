//! Small windows over the page, one at a time, and what they need to know.
use crate::{
    app::{App, Msg, focus},
    git::roads,
    remind,
    theme::Ink,
    view::El,
};
use iced::Task;

pub enum Card {
    Merge(roads::Taking),
    Remind(remind::Form),
    Before(crate::git::before::Form),
    Digest(crate::digest::Form),
    Pdf(crate::pdf::Shown),
    Compare(crate::compare::Both),
    Author(crate::author::Form),
    Board(crate::board::Form),
    Week(crate::usage::week::Form),
    Suite(crate::suite::DialogKind),
    Storage(crate::storage::Sure),
    Sketch(Box<crate::sketch::Sketch>),
    /// Full access for every new chat, asked before it counts.
    Full,
    Drawing(crate::drawing::Large),
    Account(crate::accounts::Form),
}
#[derive(Default)]
pub struct Extra {
    pub card: Option<Card>,
    pub roads: roads::Roads,
    pub reminders: remind::Reminders,
    /// The next commit was read already.
    pub checked: bool,
    /// The window is small and shows only what runs.
    pub mini: Option<crate::mini::Mini>,
    /// Chats that are offered no cheaper model any more.
    pub dear: std::collections::HashSet<u64>,
    /// Messages that are put into clear words, by their chat.
    pub tidy: std::collections::HashMap<u64, crate::composer::tidy::Desk>,
    /// Questions about a line so far.
    pub tries: u64,
    pub board: crate::board::Board,
    /// What was begun for a list and is followed.
    pub jobs: Vec<crate::jobs::Job>,
    pub consoles: crate::console::Consoles,
    pub shells: crate::shells::Known,
    pub typed: crate::preferences::Typed,
    pub picker: crate::preferences::Picker,
    pub color_target: Option<bool>,
    /// The computers with full access (bypass) for the current window session (policy = 1).
    pub bypass_session: std::collections::HashSet<String>,
    /// Project keys where full-access (bypass) is remembered (policy = 2).
    pub bypass_projects: std::collections::HashSet<String>,
    /// The computers where new chats may begin with full access in this run.
    pub begin_full: std::collections::HashSet<String>,
    pub persona: crate::preferences::Own,
    pub bar: crate::titlebar::Bar,
    pub suite: crate::suite::Suite,
    pub storage: crate::storage::Own,
    pub preview: crate::preview::Preview,
    pub drawings: crate::sketch::Drawings,
    pub snip: crate::pictures::snip::Taking,
    pub alike: crate::alike::Own,
    pub sought: crate::preferences::Sought,
    pub welcome: crate::welcome::Own,
    pub accounts: crate::accounts::Own,
}
#[derive(Clone, Debug)]
pub enum Act {
    Leave,
    Roads(roads::Act),
    Console(crate::console::Act),
    Shells(crate::shells::Act),
    Colors(crate::preferences::ColorAct),
    Persona(crate::preferences::PersonaAct),
    Remind(remind::Act),
    Before(crate::git::before::Act),
    Digest(crate::digest::Act),
    Pdf(crate::pdf::Act),
    Compare(crate::compare::Act),
    Author(crate::author::Act),
    Board(crate::board::Act),
    Week(crate::usage::week::Act),
    Cheaper(crate::composer::cheaper::Act),
    Tidy(crate::composer::tidy::Act),
    /// Takes what the assistant thinks comes next into the box.
    Next,
    Mini(crate::mini::Act),
    Sheet(crate::sheets::Act),
    Bar(crate::titlebar::Act),
    Suite(crate::suite::Act),
    Storage(crate::storage::Act),
    Preview(crate::preview::Act),
    Sketch(crate::sketch::Act),
    Alike(crate::alike::Act),
    Sought(crate::preferences::SoughtAct),
    Welcome(crate::welcome::Act),
    Drawing(crate::drawing::Act),
    Account(crate::accounts::Act),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Extra(act)
    }
}
impl App {
    pub(crate) fn extra_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Leave => {
                self.extra.card = None;
                focus()
            }
            Act::Roads(act) => self.roads_act(act),
            Act::Compare(act) => self.compare_act(act),
            Act::Author(act) => self.author_act(act),
            Act::Board(act) => self.board_act(act),
            Act::Week(act) => self.week_act(act),
            Act::Cheaper(act) => self.cheaper_act(act),
            Act::Tidy(act) => self.tidy_act(act),
            Act::Next => self.next_takes(),
            Act::Mini(act) => self.mini_act(act),
            Act::Sheet(act) => self.sheet_act(act),
            Act::Bar(act) => self.bar_act(act),
            Act::Digest(act) => self.digest_act(act),
            Act::Pdf(act) => self.pdf_act(act),
            Act::Before(act) => self.before_act(act),
            Act::Remind(act) => self.remind_act(act),
            Act::Console(act) => self.console_act(act),
            Act::Shells(act) => self.shells_act(act),
            Act::Colors(act) => self.colors_act(act),
            Act::Persona(act) => self.persona_act(act),
            Act::Suite(act) => self.suite_act(act),
            Act::Storage(act) => self.storage_act(act),
            Act::Preview(act) => self.preview_do(act),
            Act::Sketch(act) => self.sketch_act(act),
            Act::Alike(act) => self.alike_act(act),
            Act::Sought(act) => self.sought_act(act),
            Act::Welcome(act) => self.welcome_act(act),
            Act::Drawing(act) => self.drawing_act(act),
            Act::Account(act) => self.account_act(act),
        }
    }
    pub(crate) fn extra_window(&self, c: Ink) -> Option<El<'_>> {
        Some(match self.extra.card.as_ref()? {
            Card::Merge(taking) => self.taking_card(taking, c),
            Card::Compare(both) => self.compare_card(both, c),
            Card::Author(form) => self.author_card(form, c),
            Card::Board(form) => self.board_card(form, c),
            Card::Week(form) => self.week_card(form, c),
            Card::Digest(form) => self.digest_card(form, c),
            Card::Pdf(shown) => self.pdf_card(shown, c),
            Card::Before(form) => self.before_card(form, c),
            Card::Remind(form) => self.remind_card(form, c),
            Card::Suite(kind) => self.suite_card(*kind, c),
            Card::Storage(sure) => self.storage_card(sure, c),
            Card::Sketch(sketch) => self.sketch_card(sketch, c),
            Card::Full => self.begin_full_card(c),
            Card::Drawing(large) => self.drawing_card(large, c),
            Card::Account(form) => self.account_card(form, c),
        })
    }
}
