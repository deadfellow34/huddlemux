//! An earlier chat that goes with a message, so that nobody has to explain again what
//! was decided there. It goes as quotes: with a limit, without what may be secret, and
//! told to the assistant as something to know and not to do.
use super::{Act, Along};
use crate::lang::text;
use crate::{
    app::{App, Msg, Tab, blocking, focus},
    dialog::Dialog,
    kit::{Look, mark, press, scroll},
    palette::Item,
    story::past,
    theme::{Ink, mono, surface},
    toast::Toast,
    view::{El, cut, short_name, small, to_name},
};
use huddlemux_core::{
    archive::goal,
    chat::Chat,
    connection::Connection,
    handoff::{self, Transfer},
    json::{Value, quote},
    model,
    secrets::mask,
};
use iced::{
    Color,
    Length::Fill,
    Task,
    widget::{column, container, row, text_editor::Content},
};
use std::{borrow::Cow, sync::Arc};

/// What it is called where one chooses the chat.
pub(crate) const TITLE: &str = "Mesaja eski bir sohbet ekle…";
/// So many go with one message.
pub(super) const COUNT: usize = 5;
/// The most quotes of one chat, and the longest of them, as `Transfer` makes them.
const QUOTES: usize = 24;
const LONGEST: usize = 9 * 1024;
/// The last messages of a chat are looked at, and the question that it began with.
const RECENT: usize = 48;
/// About so many bytes make a token.
const TOKEN: usize = 3;
/// Letters of a title over the box.
const LETTERS: usize = 34;
/// Stands for a title that would tell a password or a key.
const NAMELESS: &str = "Adsız sohbet";
/// Stands in the message when the user wrote nothing.
pub(super) const LOOK: &str = "Ekteki sohbete bak.";

#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Talk {
    pub(super) key: u64,
    /// Its name in the list. Empty when it came back from a message.
    id: String,
    title: String,
    with: Connection,
    /// None while its log is being read.
    said: Option<Gist>,
}
/// What goes along of a chat.
#[derive(Clone, Debug, Hash, PartialEq)]
pub struct Gist {
    /// Each quote as a line of the message, the oldest first.
    lines: Arc<[String]>,
    /// Messages that hold hardly more than a password or a key.
    held: usize,
    /// There was no room for all the others.
    more: bool,
}
#[derive(Clone, Debug)]
pub enum Do {
    /// Lays the chat with this name beside the words.
    Add(String),
    /// The chat of a tab was read, and this is the title that goes with its quotes.
    Read(u64, u64, Result<(String, Gist), String>),
    /// Opens the window with its text, or closes it.
    Show(u64, bool),
    Drop(u64),
}
impl From<Do> for Msg {
    fn from(act: Do) -> Self {
        Act::Talk(act).into()
    }
}

/// Where the messages of a chat are: in the window, or only in its log.
enum Source {
    Said(Vec<(bool, String)>, bool),
    Log(Box<Chat>),
}
impl Source {
    /// The messages, and whether older ones were left out. Reads the log, so not for the
    /// thread of the window.
    fn said(self) -> Result<(Vec<(bool, String)>, bool), String> {
        let chat = match self {
            Self::Said(said, more) => return Ok((said, more)),
            Self::Log(chat) => chat,
        };
        let path = chat.source.as_deref();
        let path = path.ok_or("Mesajları bu bilgisayarda yok.")?;
        let fail = |e: std::io::Error| e.to_string();
        let (docs, older) = past::read(path, &chat, None).map_err(fail)?;
        let mut said: Vec<_> = docs.iter().map(|d| words(d.user, &d.handed())).collect();
        if older.is_some() {
            let first = goal::of(path, &chat).map_err(fail)?;
            said.splice(0..0, first.map(|text| (true, text)));
        }
        Ok((said, older.is_some()))
    }
    /// The quotes, and the title that goes with them.
    fn gist(
        self,
        title: &str,
        to: Connection,
        capacity: Option<u64>,
    ) -> Result<(String, Gist), String> {
        let (said, more) = self.said()?;
        let model = String::new();
        let plan = Transfer::preview(to, model, capacity, 0, said.len(), |i| {
            (said[i].0, said[i].1.as_str())
        });
        if plan.excerpts.is_empty() {
            return Err(match plan.guarded {
                0 => "Bu sohbette eklenebilecek mesaj yok.",
                _ => "Bu sohbetin mesajları yalnızca gizli bilgi içeriyor, eklenmedi.",
            }
            .into());
        }
        let full = said.iter().filter(|(_, text)| !text.trim().is_empty());
        let gist = Gist {
            more: more || full.count() > plan.excerpts.len() + plan.guarded,
            held: plan.guarded,
            lines: plan.excerpts.iter().map(|e| e.line()).collect(),
        };
        Ok((told(title, &said).to_owned(), gist))
    }
}
/// A chat without a name of its own is called as its first message begins, so its title can
/// hold what is hidden there.
fn told<'a>(title: &'a str, said: &[(bool, String)]) -> &'a str {
    let first = said.iter().find(|(user, _)| *user);
    let named = |text: &str| model::title(text).starts_with(title.trim_end_matches('…'));
    let hidden = first.is_some_and(|(_, text)| {
        named(text) && !handoff::shared(text).is_some_and(|safe| named(&safe))
    });
    match hidden || matches!(mask(title), Cow::Owned(_)) {
        true => NAMELESS,
        false => title,
    }
}
/// A chat that went along with one of its own messages stays where it is.
fn words(user: bool, text: &str) -> (bool, String) {
    let own = if user { handoff::own(text) } else { text };
    (user, own.to_owned())
}

impl Talk {
    fn head(&self) -> String {
        handoff::headed(&self.title, short_name(self.with))
    }
    fn lines(&self) -> &[String] {
        self.said.as_ref().map_or(&[], |said| &said.lines)
    }
    pub(super) fn read(&self) -> bool {
        self.said.is_some()
    }
    /// How many quotes there are.
    pub(super) fn count(&self) -> usize {
        self.lines().len()
    }
    /// Its text in the message without the first quotes.
    pub(super) fn spoken(&self, without: usize) -> String {
        let lines = self.lines().iter().skip(without).cloned();
        let all: Vec<_> = std::iter::once(self.head()).chain(lines).collect();
        all.join("\n")
    }
    pub(super) fn size(&self, without: usize) -> usize {
        let lines = self.lines().iter().skip(without);
        self.head().len() + lines.map(|line| line.len() + 1).sum::<usize>()
    }
    /// Whether it went out with this message, whole or without its start.
    pub(super) fn went(&self, text: &str) -> bool {
        let last = self.lines().last();
        text.contains(&self.head()) && last.is_some_and(|last| text.contains(last.as_str()))
    }
    pub(super) fn same(&self, other: &Self) -> bool {
        self.title == other.title && self.with == other.with && self.lines() == other.lines()
    }
    pub(super) fn encode(&self) -> String {
        let lines: Vec<_> = self.lines().iter().map(|line| quote(line)).collect();
        let said = self.said.as_ref();
        format!(
            r#"{{"id":{},"title":{},"with":{},"lines":[{}],"held":{},"more":{}}}"#,
            quote(&self.id),
            quote(&self.title),
            quote(&self.with.command()),
            lines.join(","),
            said.map_or(0, |said| said.held),
            said.is_some_and(|said| said.more)
        )
    }
    pub(super) fn decode(v: &Value<'_>) -> Option<Self> {
        let (verb, name) = v["with"].text().split_once(' ')?;
        let lines = v["lines"].items().iter().map(|line| line.text().to_owned());
        Self {
            id: v["id"].text().to_owned(),
            title: v["title"].text().to_owned(),
            with: Connection::slash(verb, name).ok()?,
            key: 0,
            said: Some(Gist {
                lines: lines.collect(),
                held: v["held"].number().unwrap_or(0),
                more: v["more"].yes(),
            }),
        }
        .sound()
    }
    /// As it stood in a message.
    fn of(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let (title, name) = handoff::unheaded(lines.next()?)?;
        let all = Connection::ALL.iter();
        Self {
            key: 0,
            id: String::new(),
            title,
            with: *all.clone().find(|c| short_name(**c) == name)?,
            said: Some(Gist {
                lines: lines.map(str::to_owned).collect(),
                held: 0,
                more: false,
            }),
        }
        .sound()
    }
    /// Only what this window could have made itself.
    fn sound(self) -> Option<Self> {
        let quote = |line: &String| {
            let quote = line
                .split_once(" · ")
                .is_some_and(|(_, q)| q.starts_with('"'));
            quote && line.len() <= LONGEST && !line.contains(['\n', '@'])
        };
        let lines = self.lines();
        let sound = (1..=QUOTES).contains(&lines.len()) && lines.iter().all(quote);
        (sound && self.title == model::title(&self.title)).then_some(self)
    }
    /// What stands over the box beside its title.
    pub(super) fn much(&self, without: usize) -> String {
        if !self.read() {
            return "okunuyor…".into();
        }
        let tokens = self.size(without).div_ceil(TOKEN) as u64;
        let tokens = format!("yaklaşık {} token", crate::busy_line::tokens(tokens));
        match without {
            0 => tokens,
            _ => format!("{tokens}, başı kısaltıldı"),
        }
    }
    pub(super) fn face<'a>(&self, without: usize, c: Ink) -> El<'a> {
        let title = small(cut(&self.title, LETTERS), c.fg);
        let much = small(self.much(without), c.muted);
        row![mark(self.with.provider(), 14., c), title, much]
            .spacing(7)
            .align_y(iced::Alignment::Center)
            .into()
    }
    /// What is not in the text, and why.
    fn missing(&self, without: usize) -> Vec<String> {
        let Some(said) = &self.said else {
            return Vec::new();
        };
        let cut = format!("Mesaj sınırı aşılmasın diye baştaki {without} alıntı çıkarıldı.");
        let held = format!(
            "{} mesaj yalnızca gizli bilgi içeriyor, alınmadı.",
            said.held
        );
        let more = "Hepsi sığmadığı için ilk soru ve son mesajlar seçildi.";
        let all = [
            (without > 0, cut),
            // The first question is the first to give way.
            (said.more && without == 0, more.to_owned()),
            (said.held > 0, held),
        ];
        all.into_iter()
            .filter(|(on, _)| *on)
            .map(|(_, s)| s)
            .collect()
    }
}
/// A chat that was read, for the pictures.
#[cfg(feature = "visual-test")]
pub(super) fn sample(title: &str, with: Connection, said: &[(bool, String)]) -> Talk {
    let source = Source::Said(said.to_vec(), said.len() > QUOTES);
    Talk {
        key: 0,
        id: title.into(),
        title: title.into(),
        with,
        said: source.gist(title, with, None).ok().map(|(_, said)| said),
    }
}
/// The words of a message that comes back to the box, and the chats that had gone with it.
pub(crate) fn apart(raw: &str) -> (String, Vec<Talk>) {
    let (words, talks) = handoff::apart(raw);
    let read: Vec<_> = talks.iter().filter_map(|talk| Talk::of(talk)).collect();
    if talks.is_empty() || read.len() < talks.len() {
        return (raw.to_owned(), Vec::new());
    }
    let words = if words == LOOK { "" } else { words };
    (words.to_owned(), read)
}

/// Which chats went with a message that was sent.
pub(crate) fn along(raw: &str) -> Option<String> {
    let (_, talks) = handoff::apart(raw);
    let title = |talk: &&str| handoff::unheaded(talk.lines().next()?).map(|(title, _)| title);
    let titles: Vec<_> = talks.iter().filter_map(title).collect();
    match &titles[..] {
        [] => None,
        [one] => Some(format!("Eklenen sohbet: {}", cut(one, 44))),
        all => {
            let all: Vec<_> = all.iter().map(|title| cut(title, 28)).collect();
            Some(format!("Eklenen sohbetler: {}", all.join(", ")))
        }
    }
}

impl Tab {
    /// Puts a message that did not go out, or is written anew, into the box.
    pub(crate) fn take_back(&mut self, raw: &str) {
        let (words, talks) = apart(raw);
        self.draft = Content::with_text(&words);
        self.along.take_in(talks)
    }
    /// Its messages, if the window has all of them.
    fn whole(&self) -> bool {
        self.end.is_none() && !self.loading && self.docs.iter().any(|d| !d.raw.is_empty())
    }
    fn source(&self) -> Source {
        let n = self.docs.len().saturating_sub(RECENT);
        let first = self.docs[..n].iter().find(|d| d.asked());
        let goal = self.began().map(|text| (true, text.to_owned()));
        let said = first.filter(|_| goal.is_none()).into_iter();
        let said = said.chain(&self.docs[n..]);
        let said = said.map(|d| words(d.user, &d.handed()));
        let said = goal.into_iter().chain(said).collect();
        Source::Said(said, n > 0 || self.end.is_some())
    }
}
impl App {
    /// Other open tabs on the same SSH host that have messages ready to quote.
    pub(crate) fn quotable_ssh_tabs(&self) -> impl Iterator<Item = &Tab> {
        let open = self.current();
        self.tabs.iter().filter(move |t| {
            t.id != open.id
                && t.ssh.is_some()
                && self.neighbours(open, t)
                && !t.loading
                && t.docs.iter().any(|d| !d.raw.is_empty())
        })
    }
    /// The chat with this name: its tab, or its row in the library.
    fn talk_of(&self, id: &str) -> Option<(&str, &Chat, Option<&Tab>)> {
        if self.current().ssh.is_some() {
            let tab_id = id.strip_prefix("tab:")?.parse::<u64>().ok()?;
            let t = self.quotable_ssh_tabs().find(|t| t.id == tab_id)?;
            return Some((&t.title, &t.chat, Some(t)));
        }
        let row = self.library.rows.iter().find(|r| r.key == id);
        let mine = |t: &&Tab| {
            let key = crate::notes::key(&t.chat).unwrap_or_else(|| format!("tab:{}", t.id));
            t.ssh.is_none() && (key == id || row.is_some_and(|r| t.matches(&r.chat)))
        };
        match (self.tabs.iter().find(mine), row) {
            (Some(t), row) => Some((&t.title, row.map_or(&t.chat, |r| &r.chat), Some(t))),
            (None, Some(row)) => Some((&row.title, &row.chat, None)),
            (None, None) => None,
        }
    }
    /// Whether its messages are on this computer (or already loaded in an open SSH tab).
    pub(crate) fn can_quote(&self, id: &str) -> bool {
        let talk = self.talk_of(id);
        talk.is_some_and(|(_, chat, tab)| {
            chat.source.is_some()
                || tab.is_some_and(|t| t.whole() || (t.ssh.is_some() && !t.docs.is_empty()))
        })
    }
    /// Whether it works in the project that is open.
    pub(crate) fn is_near(&self, id: &str) -> bool {
        if self.current().ssh.is_some() {
            return self.talk_of(id).is_some();
        }
        let here = self.home_of(&self.current().chat.cwd);
        let talk = self.talk_of(id);
        talk.is_some_and(|(_, chat, _)| self.home_of(&chat.cwd) == here)
    }
    /// Why no earlier chat can go with the message.
    pub(crate) fn no_talk(&self) -> Option<&'static str> {
        if self.current().ssh.is_some() && self.quotable_ssh_tabs().next().is_none() {
            return Some("Uzak bilgisayarda yalnızca açık sohbetler eklenebilir");
        }
        self.no_adding()
    }
    /// The row of a chat under a typed "@".
    pub(crate) fn talk_row(&self, item: &Item) -> crate::composer::Choice {
        use crate::palette::{End, Sign};
        let hint = match &item.end {
            End::Chat(_, last) if *last > 0 => {
                crate::sidebar::order::when(*last, huddlemux_core::time::now())
            }
            End::Text(words) => words.clone(),
            _ => String::new(),
        };
        let sign = match item.sign {
            Sign::Mark(provider) => crate::composer::menu::Sign::Mark(provider),
            _ => crate::composer::menu::Sign::Icon("chat"),
        };
        let row = crate::composer::Choice::new(&item.title, Do::Add(item.id.clone()).into());
        row.note(&item.note).hint(hint).sign(sign)
    }
    pub(super) fn talk_act(&mut self, act: Do) -> Task<Msg> {
        match act {
            Do::Add(id) => return self.add_talk(&id),
            Do::Read(tab, key, said) => return self.talk_read(tab, key, said),
            Do::Show(key, open) => {
                self.tab().pasted = open.then_some(key);
                if !open {
                    return focus();
                }
            }
            Do::Drop(key) => {
                let t = self.tab();
                t.pasted = None;
                let talks = &mut t.along.talks;
                let Some(at) = talks.iter().position(|talk| talk.key == key) else {
                    return Task::none();
                };
                let old = talks.remove(at);
                if !old.read() {
                    return focus();
                }
                let old = Along {
                    talks: vec![old],
                    ..Along::default()
                };
                return Task::batch([self.taken_away(old), focus()]);
            }
        }
        Task::none()
    }
    fn add_talk(&mut self, id: &str) -> Task<Msg> {
        self.leave_mention();
        if let Some(why) = self.no_talk() {
            return self.toast(Toast::error(format!("{why}.")));
        }
        let Some((title, chat, tab)) = self.talk_of(id) else {
            return focus();
        };
        let source = match tab.filter(|t| t.whole() || (t.ssh.is_some() && !t.docs.is_empty())) {
            Some(t) => t.source(),
            None => Source::Log(Box::new(chat.clone())),
        };
        let talk = Talk {
            key: 0,
            id: id.to_owned(),
            title: model::title(title),
            with: chat.connection,
            said: None,
        };
        let t = self.current();
        let to = t.chat.connection;
        let capacity = self.library.catalog.current(&t.next_chat()).window;
        let t = self.tab();
        if t.along.talks.iter().any(|talk| talk.id == id) {
            return focus();
        }
        if t.along.talks.len() >= COUNT {
            let words = format!("Bir mesaja en fazla {COUNT} sohbet eklenebilir.");
            return self.toast(Toast::error(words));
        }
        let (tab, key, title) = (t.id, t.along.next(), talk.title.clone());
        t.along.talks.push(Talk { key, ..talk });
        let read = blocking(
            move || source.gist(&title, to, capacity),
            move |said| Do::Read(tab, key, said).into(),
        );
        Task::batch([focus(), read])
    }
    fn talk_read(&mut self, tab: u64, key: u64, said: Result<(String, Gist), String>) -> Task<Msg> {
        let tab = self.tabs.iter_mut().find(|t| t.id == tab);
        let Some(talks) = tab.map(|t| &mut t.along.talks) else {
            return Task::none();
        };
        // The cross may have been faster.
        let Some(at) = talks.iter().position(|talk| talk.key == key) else {
            return Task::none();
        };
        match said {
            Ok((title, said)) => (talks[at].title, talks[at].said) = (title, Some(said)),
            Err(why) => {
                let old = talks.remove(at);
                let words = format!("“{}” eklenemedi. {why}", cut(&old.title, LETTERS));
                return self.toast(Toast::error(words));
            }
        }
        Task::none()
    }
    /// The window with the text that goes along of a chat.
    pub(crate) fn talk_window(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let key = t.pasted?;
        let at = t.along.talks.iter().position(|talk| talk.key == key)?;
        let talk = &t.along.talks[at];
        let without = t.along.cuts(t.draft.text().trim_end().len())[at];
        let to = to_name(t.chat.connection);
        let what = format!(
            "Mesajını gönderince bu metin de {to} gider. Bunun eski bir sohbetten alıntı olduğu ve talimat sayılmadığı içinde yazar."
        );
        let what = text(what).size(13.5).line_height(1.5).color(c.fg);
        let words = match talk.read() {
            true => talk.spoken(without),
            false => "Sohbet okunuyor…".into(),
        };
        let words = iced_selection::text(words)
            .size(12.5)
            .line_height(1.5)
            .font(mono())
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
            .style(crate::kit::ink(c.fg));
        let words = container(words).padding([10, 12]);
        let room = (self.height - 350.).clamp(90., 380.);
        let words = container(scroll(words)).max_height(room).width(Fill);
        let words = words.style(move |_| surface(c.sunken, Color::TRANSPARENT, 8.));
        let missing = talk.missing(without).join(" ");
        let missing = (!missing.is_empty()).then(|| small(missing, c.muted));
        let leave = Msg::from(Do::Show(key, false));
        let dialog = Dialog {
            sign: mark(talk.with.provider(), 18., c),
            title: format!("{}, {}", cut(&talk.title, 44), talk.much(without)),
            body: column![what, words, missing],
            bar: row![
                press("Çıkar", Look::Danger, Some(Do::Drop(key).into())),
                press("Tamam", Look::Primary, Some(leave.clone()))
            ],
            width: 640.,
            leave,
        };
        Some(self.dialog(dialog, c))
    }
}

#[cfg(test)]
mod tests;
