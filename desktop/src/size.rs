//! How much a chat keeps in mind: what can be picked for it, what was picked, and how a
//! message takes it along. The numbers and the file belong to the core (`context_size`), the
//! card stands in `size/card.rs`.
use crate::{
    app::{App, Msg, Tab, focus},
    composer::Choice,
    preferences::Set,
    seek::plain,
    ssh::Link,
    suite::DialogKind,
    toast::Toast,
    view::short_name,
};
use huddlemux_core::{
    catalog::Catalog,
    chat::Chat,
    connection::Connection,
    context_size::{self as sizes, Limits, NEXT, Order, Own, Shelf, Size},
    remote::bridge::{CONTEXT_WINDOW, WINDOW_CHOICES, size as wire},
};
use iced::Task;
use serde_json::{Value, json};

pub(crate) mod card;
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
mod settings;
#[cfg(test)]
mod tests;

/// What an older program on another computer has to be told about.
const LACKS: &str = "bağlam boyutunu değiştirmeyi bilmiyor";
const FEW: &str =
    "Uzak bilgisayardaki Huddlemux yalnızca belli boyutları biliyor. Hepsi için onu güncelle.";
const AWAY: &str = "Bağlantı kurulunca seçebilirsin.";
const NUMBER: &str = "Bunu anlayamadım. Örneğin 750K ya da 1M yaz.";
const AFTER: &str = "Yanıt bitince, sıradaki mesajla geçerli olur.";
const CREWED: &str = "Alt ajanlar bitince geçerli olur.";
/// A number has no more letters than this.
const TYPED: usize = 24;

#[derive(Clone, Debug)]
pub enum Act {
    Pick(Size),
    /// In the field for a number of one's own, and Enter there.
    Type(String),
    Enter,
    /// The smaller size may cut the conversation short, or not.
    Sure,
    Leave,
    /// New chats with this assistant begin with the size of this one.
    Usual(bool),
    Compact,
}
/// The size of one chat.
#[derive(Default)]
pub(crate) struct State {
    own: Own,
    typed: String,
    /// Waits for a yes, because the conversation is larger than this.
    asked: Option<Size>,
    /// What became of the last choice, and whether it was refused.
    said: Option<(String, bool)>,
    /// On its way to the other computer.
    sent: Option<Size>,
    /// What the last message asked for, to tell when the assistant reports something else.
    went: Option<Went>,
    /// It was said that the other computer cannot do it.
    warned: bool,
}
#[derive(Clone, Copy, Debug)]
struct Went {
    conn: Connection,
    tokens: u64,
    /// When the assistant had reported something before that message.
    before: Option<i64>,
}
impl State {
    pub(crate) fn of(picked: Option<Size>) -> Self {
        Self {
            own: Own::with(picked),
            ..Self::default()
        }
    }
    pub(crate) fn picked(&self) -> Option<Size> {
        self.own.picked
    }
    /// The card is opened. What it said the last time is over.
    pub(crate) fn opens(&mut self) {
        self.typed.clear();
        (self.asked, self.said) = (None, None)
    }
    /// The other computer took a message. It has the size that came with it.
    pub(crate) fn arrived(&mut self, space: &str, shelf: &Shelf) {
        // Another one may have been picked since.
        if let Some(sent) = self.sent.take()
            && self.own.picked == Some(sent)
        {
            // The file only repeats what the other computer knows now.
            let _ = self.own.arrived(space, shelf);
        }
    }
}

/// What can be picked in a chat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Can {
    Any(Limits),
    /// Only Codex, and a handful of values: the program over there is older.
    Few,
    /// The program over there has to be updated first.
    Behind,
    /// Nothing is known of the other computer yet.
    Away,
    /// The assistant takes no size from anybody.
    Never,
}
impl Can {
    pub(crate) fn tokens(self, size: Size) -> Option<u64> {
        match self {
            Self::Any(limits) => limits.tokens(size),
            Self::Few => few(size),
            _ => None,
        }
    }
    fn title(self, size: Size) -> String {
        match (self, size) {
            (Self::Any(limits), _) => limits.title(size),
            (Self::Few, Size::Largest | Size::Tokens(_)) => {
                few(size).map_or_else(String::new, sizes::short)
            }
            _ => Limits::unknown(None).title(size),
        }
    }
    /// What is worth a button. A size of one's own gets one as well.
    fn choices(self, now: Size) -> Vec<Size> {
        let mut all = match self {
            Self::Any(limits) => limits.choices(),
            Self::Few => {
                let few = WINDOW_CHOICES.map(Size::Tokens);
                return std::iter::once(Size::Auto).chain(few).collect();
            }
            _ => return Vec::new(),
        };
        if !all.contains(&now) {
            let after = |size: &Size| self.tokens(*size) > self.tokens(now);
            let first = all.iter().skip(1).position(after);
            all.insert(first.map_or(all.len(), |i| i + 1), now)
        }
        all
    }
    fn same(self, a: Size, b: Size) -> bool {
        a == b || self == Self::Few && few(a) == few(b)
    }
}
/// The nearest size that an older program knows.
fn few(size: Size) -> Option<u64> {
    match size {
        Size::Auto => None,
        Size::Largest => WINDOW_CHOICES.into_iter().max(),
        Size::Tokens(n) => WINDOW_CHOICES.into_iter().min_by_key(|w| w.abs_diff(n)),
    }
}
/// What another computer says about the model of a chat.
fn far(link: &Link, chat: &Chat) -> Can {
    if !link.knows(wire::FEATURE) {
        let codex = chat.connection == Connection::Codex && link.knows(CONTEXT_WINDOW);
        return if codex { Can::Few } else { Can::Behind };
    }
    let none = Vec::new();
    let all = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let bin = chat.connection.provider().bin();
    let rows = link.providers.as_array().unwrap_or(&none);
    let provider = rows.iter().find(|p| p["bin"] == bin);
    let limits = provider.and_then(|p| match &chat.model {
        Some(model) => {
            let model = all(&p["models"]).into_iter().find(|m| m["name"] == **model);
            read(chat.connection, &model?["size"])
        }
        None => read(chat.connection, &p["size"]),
    });
    // A model that is not in the list over there is known by its name at most.
    let named = || Limits::of(&Catalog::default(), chat, None);
    limits.or_else(named).map_or(Can::Never, Can::Any)
}
fn read(conn: Connection, v: &Value) -> Option<Limits> {
    let numbers: Vec<_> = v.as_array()?.iter().map_while(Value::as_u64).collect();
    let [least, auto, most, share] = numbers[..] else {
        return None;
    };
    Limits::told(conn, least, auto, most, share)
}
/// Whether a line for `/context` is complete, so that Enter takes it as it stands.
pub(crate) fn complete(line: &str) -> bool {
    let words = line.strip_prefix("/context ").map(str::trim);
    words.is_some_and(|words| !words.is_empty() && Order::read(words).is_some())
}
impl Tab {
    /// Sub-agents of the last answer still work.
    fn crewed_now(&self) -> bool {
        self.own_chain()
            .any(|a| a.agents.iter().any(|agent| agent.status.live()))
    }
    /// What the other computer keeps for this chat.
    pub(crate) fn size_told(&mut self, v: &Value, shelf: &Shelf) {
        let Some(size) = v[wire::FIELD].as_str().and_then(Size::parse) else {
            return;
        };
        let space = self.ssh.as_ref().map_or("", |s| s.space.as_str());
        let _ = self
            .size
            .own
            .follow(self.chat.connection, self.chat.id.as_deref(), space, shelf);
        self.size.own.told(Some(size))
    }
}

impl App {
    /// The rows behind `/context `, for what stands there already.
    pub(crate) fn size_rows(&self, typed: &str) -> Vec<Choice> {
        let t = self.current();
        let (can, now) = (self.can_size(t), self.size_now(t));
        let typed = plain(typed.trim());
        let row = |size: Size| {
            let word = match size {
                Size::Auto => "otomatik".into(),
                Size::Largest => "en büyük".into(),
                Size::Tokens(n) => sizes::short(n),
            };
            let note = match size {
                Size::Auto => "Asistanın kendi seçimi",
                Size::Largest => "Bu modelin sınırı, her mesaj daha çok kota harcar",
                Size::Tokens(_) => "",
            };
            Choice::new(can.title(size), Msg::Slash(format!("/context {word}")))
                .note(note)
                .on(can.same(size, now))
        };
        let all = can.choices(now).into_iter().map(row);
        all.filter(|row| {
            plain(&row.title)
                .split(" · ")
                .any(|part| part.starts_with(&typed))
        })
        .collect()
    }
    pub(crate) fn can_size(&self, t: &Tab) -> Can {
        let chat = t.next_chat();
        let link = t.ssh.as_ref().map(|ssh| self.ssh.links.get(&ssh.space));
        match link {
            _ if !chat.connection.subscription() => Can::Never,
            None => self.can_size_here(&chat, &t.state.model),
            Some(Some(link)) => far(link, &chat),
            Some(None) => Can::Away,
        }
    }
    /// The same for any chat of this computer, also one that nobody has opened. `seen`: the
    /// model that the assistant has named.
    pub(crate) fn can_size_here(&self, chat: &Chat, seen: &str) -> Can {
        let seen = Some(seen).filter(|name| !name.is_empty());
        let limits = Limits::of(&self.library.catalog, chat, seen);
        limits.map_or(Can::Never, Can::Any)
    }
    /// What the next message of a chat goes out with.
    pub(crate) fn size_now(&self, t: &Tab) -> Size {
        let new = t.chat.id.is_none() && t.chat.fork.is_none();
        let usual = self.prefs.context_sizes.get(t.chat.connection);
        t.size.own.now(new, usual)
    }
    /// What is behind `/context`.
    pub(crate) fn size_order(&mut self, words: &str) -> Task<Msg> {
        let show = |a: &mut Self| a.suite_act(crate::suite::Act::Open(DialogKind::Context));
        let refuse = |a: &mut Self, why: String| {
            // It can be corrected there.
            let line = format!("/context {words}");
            let t = a.tab();
            t.error = why;
            if t.draft.is_empty() {
                t.take_back(&line)
            }
            focus()
        };
        let (size, sure) = match Order::read(words) {
            None => return refuse(self, sizes::UNREAD.into()),
            Some(Order::Show) => return show(self),
            Some(Order::Pick { size, sure }) => (size, sure),
            Some(Order::Usual) => {
                let (t, conn) = (self.current(), self.current().chat.connection);
                let (size, can) = (self.size_now(t), self.can_size(t));
                if let Err(why) = self.may_size(can) {
                    return refuse(self, why);
                }
                let (named, name) = (can.title(size), short_name(conn));
                let words = format!("Yeni {name} sohbetleri: {named}");
                let set = self.set(Set::ContextSize(conn, size));
                return Task::batch([set, self.toast(Toast::new(words))]);
            }
        };
        match self.pick_size(size, sure) {
            Ok(Some(words)) => self.toast(Toast::new(words)),
            Ok(None) => {
                let opened = show(self);
                self.tab().size.asked = Some(size);
                opened
            }
            Err(why) => refuse(self, why),
        }
    }
    fn may_size(&self, can: Can) -> Result<(), String> {
        let name = short_name(self.current().chat.connection);
        match can {
            Can::Any(_) | Can::Few => Ok(()),
            Can::Never => Err(sizes::fixed(name)),
            Can::Away => Err(AWAY.into()),
            Can::Behind => Err(self
                .ssh_link()
                .map_or_else(|| AWAY.into(), |link| link.behind(LACKS))),
        }
    }
    /// What the user hears of it. None: the conversation is larger, so it is asked first.
    fn pick_size(&mut self, size: Size, sure: bool) -> Result<Option<String>, String> {
        let t = self.current();
        let (can, now) = (self.can_size(t), self.size_now(t));
        self.may_size(can)?;
        let (size, mut more) = settled(can, size)?;
        if !sure && !can.same(size, now) && cuts(can, size, t.state.context).is_some() {
            return Ok(None);
        }
        let when = match () {
            _ if t.busy => AFTER,
            _ if t.crewed_now() => CREWED,
            _ => NEXT,
        };
        let named = can.title(size);
        let shelf = self.sizes.clone();
        let t = self.tab();
        let space = t.ssh.as_ref().map(|s| s.space.clone()).unwrap_or_default();
        let kept = t.size.own.pick(size, t.chat.id.as_deref(), &space, &shelf);
        (t.size.asked, t.size.went) = (None, None);
        more.push(when.into());
        more.extend(kept.err());
        let more = more.join(" ");
        Ok(Some(format!("Bağlam boyutu: {named}. {more}")))
    }
    pub(crate) fn size_act(&mut self, id: u64, act: Act) -> Task<Msg> {
        if self.current().id != id {
            return Task::none();
        }
        let conn = self.current().chat.connection;
        match act {
            Act::Pick(size) => self.pick_in_card(size, false),
            Act::Enter => match Size::read(&self.current().size.typed) {
                Some(size) => self.pick_in_card(size, false),
                None => self.tab().size.said = Some((NUMBER.into(), true)),
            },
            Act::Sure => {
                if let Some(size) = self.current().size.asked {
                    self.pick_in_card(size, true)
                }
            }
            Act::Leave => self.tab().size.asked = None,
            Act::Type(words) => {
                let size = &mut self.tab().size;
                size.typed = words
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(TYPED)
                    .collect();
                size.said = None
            }
            Act::Usual(on) => {
                let now = self.size_now(self.current());
                let size = if on { now } else { Size::Auto };
                // This chat keeps what it shows, also when only the default gave it that.
                self.tab().size.own.begins(now);
                return self.set(Set::ContextSize(conn, size));
            }
            Act::Compact => {
                self.extra.card = None;
                return self.update(crate::details::Act::Compact.into());
            }
        }
        Task::none()
    }
    fn pick_in_card(&mut self, size: Size, sure: bool) {
        let said = match self.pick_size(size, sure) {
            Ok(None) => {
                let can = self.can_size(self.current());
                let size = settled(can, size).map_or(size, |(size, _)| size);
                let t = self.tab();
                (t.size.asked, t.size.said) = (Some(size), None);
                return;
            }
            Ok(Some(words)) => (words, false),
            Err(why) => (why, true),
        };
        let size = &mut self.tab().size;
        if !said.1 {
            size.typed.clear()
        }
        (size.asked, size.said) = (None, Some(said))
    }
    /// A chat got its name or became another one: its size goes with it.
    pub(crate) fn sizes_follow(&mut self) -> Task<Msg> {
        let mut failed = None;
        for t in &mut self.tabs {
            let space = t.ssh.as_ref().map_or("", |s| s.space.as_str());
            let (conn, id) = (t.chat.connection, t.chat.id.as_deref());
            let followed = t.size.own.follow(conn, id, space, &self.sizes);
            failed = followed.err().or(failed)
        }
        failed.map_or_else(Task::none, |why| self.toast(Toast::error(why)))
    }
    /// A message is about to go out. The chat keeps what it begins with, and its program
    /// hears the number.
    pub(crate) fn size_goes(&mut self) {
        let t = self.current();
        let (can, now) = (self.can_size(t), self.size_now(t));
        let window = match can {
            Can::Any(limits) if t.ssh.is_none() => limits.program(now),
            _ => None,
        };
        let conn = t.chat.connection;
        let before = t.state.measured;
        let tokens = can.tokens(now).filter(|_| now != Size::Auto);
        let went = tokens.map(|tokens| Went {
            conn,
            tokens,
            before,
        });
        let t = self.tab();
        // Only a chat that has not begun gets one that way.
        t.size.own.begins(now);
        (t.chat.requested_window, t.size.went) = (window, went)
    }
    /// The same for a chat on another computer. `sends`: it is a message.
    pub(crate) fn size_goes_far(&mut self, req: &mut Value, sends: bool) {
        if sends {
            self.size_goes()
        }
        let t = self.current();
        let (can, now) = (self.can_size(t), self.size_now(t));
        let waits = t.size.own.waiting();
        match can {
            Can::Any(_) => {
                if let Some(size) = waits {
                    req[wire::FIELD] = json!(size.word())
                }
                self.tab().size.sent = waits
            }
            Can::Few => {
                if let Some(n) = few(now) {
                    req[CONTEXT_WINDOW] = json!(n)
                }
            }
            _ => (),
        }
        // The message goes out all the same, only not with that size.
        if !sends || now == Size::Auto || self.current().size.warned {
            return;
        }
        let exact = few(now).map(Size::Tokens) == Some(now);
        let words = match can {
            Can::Few if !exact => FEW.into(),
            Can::Behind => self.may_size(can).err().unwrap_or_default(),
            _ => return,
        };
        self.tab().size.warned = true;
        let _ = self.toast(Toast::note(words));
    }
}
/// The size that a chat really gets for a choice, and why it is another one.
fn settled(can: Can, size: Size) -> Result<(Size, Vec<String>), &'static str> {
    let limits = match can {
        Can::Any(limits) => limits,
        Can::Few => {
            let near = few(size).map_or(Size::Auto, Size::Tokens);
            let other = near != size;
            return Ok((near, other.then(|| FEW.to_owned()).into_iter().collect()));
        }
        _ => return Ok((size, Vec::new())),
    };
    Ok(match limits.fit(size)? {
        (Some(n), Some(bound)) => (Size::Tokens(n), vec![bound.words(n)]),
        _ => (size, Vec::new()),
    })
}
/// The next message would first make a summary: what is in the chat, and its new size.
fn cuts(can: Can, size: Size, used: Option<u64>) -> Option<(u64, u64)> {
    match can {
        Can::Any(limits) => sizes::cuts(&limits, size, used),
        // These numbers go to the program as they are, and it keeps a part for itself.
        Can::Few => {
            let limits = Limits::unknown(None);
            let usable = few(size)? / 100 * 95;
            sizes::cuts(&limits, Size::Tokens(usable), used)
        }
        _ => None,
    }
}
