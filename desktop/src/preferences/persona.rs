//! One page for how all assistants answer: Claude Code, Codex and the agents get the same
//! words. Over SSH the choices of this window go along with every message.
use super::named;
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    extra,
    kit::{Look, field, fold, group, mark, pick, press, segmented, setting, writing},
    navigation::tool,
    remote::Channel,
    theme::Ink,
    toast::Toast,
    view::{El, small},
};
use huddlemux_core::{
    connection::Connection,
    persona::{self, ABOUT, CHOICES, CHROME, CHROME_OFF, CHROME_ON, NOTE, Persona, RULES},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{
        Column, column, container, row, space,
        text_editor::{Action, Content},
    },
};
use serde_json::{Value, json};
use std::{collections::HashMap, fmt, sync::Mutex};

const USUAL: &str = "Varsayılan";

/// An option in a menu.
#[derive(Clone, Copy, PartialEq)]
struct Entry(&'static str, &'static str);
impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.1)
    }
}
/// A choice that an assistant can also be left to make by itself.
fn three<'a>(
    title: &'static str,
    hint: &'static str,
    now: Option<bool>,
    act: impl Fn(Option<bool>) -> Act,
    c: Ink,
) -> El<'a> {
    let options = [
        (USUAL, None),
        (crate::lang::pick("Açık", "On"), Some(true)),
        ("Kapalı", Some(false)),
    ];
    let options = options.map(|(name, on)| (name, now == on, act(on).into()));
    setting(title, hint, segmented(options, c), c)
}
/// What the page knows, and what is typed there and not kept yet.
#[derive(Default)]
pub struct Own {
    pub(crate) kept: Persona,
    /// Changes that are on their way to the file.
    writing: usize,
    name: String,
    work: String,
    about: Content,
    rules: Content,
    note: String,
    shown: bool,
    /// What other computers keep.
    there: HashMap<String, Persona>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Memory {
    Claude,
    Codex,
}
#[derive(Clone, Debug)]
pub enum Act {
    Looked(Persona),
    Kept(Result<Persona, String>),
    Pick(usize, &'static str),
    Memory(Memory, Option<bool>),
    /// Whether Claude Code may use the browser of the user.
    Chrome(Option<bool>),
    Name(String),
    Work(String),
    About(Action),
    Rules(Action),
    Save,
    Undo,
    Note(String),
    Add,
    Drop(String),
    Words,
    /// Leaves the choices on the other computer, or takes its own from there.
    Share,
    Take,
    There(String, Result<Persona, String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Persona(act).into()
    }
}
/// Tests and pictures know only what they have chosen themselves.
const REAL: bool = !cfg!(any(test, feature = "visual-test"));
type Change = Box<dyn FnOnce(&mut Persona) -> Result<(), String> + Send>;
fn write(known: Persona, does: Change) -> Result<Persona, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock();
    if REAL {
        return persona::change(does);
    }
    let mut persona = known;
    does(&mut persona).map(|()| persona)
}
fn typed(content: &Content) -> String {
    content.text().trim().to_owned()
}
impl Own {
    /// What is kept, together with what is typed.
    fn whole(&self) -> Persona {
        let mut all = self.kept.clone();
        all.name = self.name.trim().into();
        all.work = self.work.trim().into();
        (all.about, all.rules) = (typed(&self.about), typed(&self.rules));
        all
    }
    /// Somebody is writing about themselves, and nothing of it is kept yet.
    pub(crate) fn written(&self) -> bool {
        self.changed()
    }
    fn changed(&self) -> bool {
        self.whole() != self.kept
    }
    fn long(&self) -> bool {
        let count = |content: &Content| typed(content).chars().count();
        count(&self.about) > ABOUT || count(&self.rules) > RULES
    }
    fn fill(&mut self) {
        self.name.clone_from(&self.kept.name);
        self.work.clone_from(&self.kept.work);
        self.about = Content::with_text(&self.kept.about);
        self.rules = Content::with_text(&self.kept.rules);
    }
    fn learn(&mut self, persona: Persona) {
        // A new value from another window can update each untouched field.
        if self.name.trim() == self.kept.name {
            self.name.clone_from(&persona.name);
        }
        if self.work.trim() == self.kept.work {
            self.work.clone_from(&persona.work);
        }
        if typed(&self.about) == self.kept.about && self.kept.about != persona.about {
            self.about = Content::with_text(&persona.about);
        }
        if typed(&self.rules) == self.kept.rules && self.kept.rules != persona.rules {
            self.rules = Content::with_text(&persona.rules);
        }
        self.kept = persona;
    }
    /// What goes along with a message to another computer.
    pub(crate) fn sent(&self) -> Option<Value> {
        let chosen = self.kept != Persona::default();
        chosen.then(|| serde_json::from_str(&self.kept.encode()).ok())?
    }
}

impl App {
    /// Reads what is kept here, and what the computer of the open chat keeps.
    pub(crate) fn persona_look(&self) -> Task<Msg> {
        let here = match REAL {
            true => blocking(persona::load, |p| Act::Looked(p).into()),
            false => Task::none(),
        };
        let there = self
            .persona_place()
            .map(|(place, _)| self.persona_ask(place, None));
        Task::batch([here].into_iter().chain(there))
    }
    /// The computer of the open chat, if its Ortak knows this, and its name.
    fn persona_place(&self) -> Option<(String, String)> {
        let (.., name) = self.far_place()?;
        let link = self.ssh_link()?;
        link.knows(persona::FEATURE)
            .then(|| (link.computer(), name))
    }
    fn persona_ask(&self, place: String, set: Option<&Persona>) -> Task<Msg> {
        let Some(pipe) = self.ssh_link().map(|link| link.road()) else {
            return Task::none();
        };
        let mut ask = json!({"op":persona::FEATURE});
        if let Some(own) = set {
            ask["set"] = serde_json::from_str(&own.encode()).unwrap_or(json!({}))
        }
        blocking(
            move || {
                pipe.exchange(ask)
                    .map(|(_, v)| Persona::read(&v.to_string()))
            },
            move |told| Act::There(place.clone(), told).into(),
        )
    }
    /// Shows a change at once and keeps it.
    fn persona_keep(
        &mut self,
        does: impl Fn(&mut Persona) -> Result<(), String> + Send + 'static,
    ) -> Task<Msg> {
        let own = &mut self.extra.persona;
        let mut now = own.kept.clone();
        if let Err(why) = does(&mut now) {
            return self.toast(Toast::error(why));
        }
        own.learn(now.clone());
        own.writing += 1;
        self.extra.alike.note();
        blocking(
            move || write(now, Box::new(does)),
            |kept| Act::Kept(kept).into(),
        )
    }
    /// Notes something from the message box.
    pub(crate) fn take_note(&mut self, note: &str) -> Task<Msg> {
        let mut trial = self.extra.persona.kept.clone();
        if let Err(why) = trial.remember(note) {
            self.tab().error = why;
            return Task::none();
        }
        let note = note.to_owned();
        let kept = self.persona_keep(move |p| p.remember(&note));
        let words = "Not alındı. Yeni sohbetlerde bütün asistanlar bilecek.";
        Task::batch([kept, self.toast(Toast::new(words))])
    }
    /// `/chrome` in the message box.
    pub(crate) fn turn_chrome(&mut self) -> Task<Msg> {
        let on = self.extra.persona.kept.chrome != Some(true);
        let t = self.current();
        let why = if t.chat.connection != Connection::Claude {
            Some(persona::CHROME_WHERE)
        } else if on && t.ssh.is_some() && !self.ssh_link().is_some_and(|l| l.knows(CHROME)) {
            Some(
                "Uzak bilgisayardaki Huddlemux Claude in Chrome’u henüz bilmiyor. Önce orayı güncelle.",
            )
        } else {
            None
        };
        if let Some(why) = why {
            self.tab().error = why.into();
            return Task::none();
        }
        let kept = self.persona_act(Act::Chrome(Some(on)));
        let words = if on { CHROME_ON } else { CHROME_OFF };
        Task::batch([kept, self.toast(Toast::new(words))])
    }
    pub(crate) fn persona_act(&mut self, act: Act) -> Task<Msg> {
        let own = &mut self.extra.persona;
        match act {
            Act::Looked(persona) => {
                if own.writing == 0 {
                    own.learn(persona)
                }
            }
            Act::Kept(kept) => {
                own.writing = own.writing.saturating_sub(1);
                match kept {
                    Ok(persona) if own.writing == 0 => own.learn(persona),
                    Ok(_) => (),
                    Err(why) => return self.toast(Toast::error(why)),
                }
            }
            Act::Pick(choice, key) => {
                return self.persona_keep(move |p| {
                    p.choose(choice, key);
                    Ok(())
                });
            }
            Act::Memory(whose, on) => {
                return self.persona_keep(move |p| {
                    match whose {
                        Memory::Claude => p.claude = on,
                        Memory::Codex => p.codex = on,
                    }
                    Ok(())
                });
            }
            Act::Chrome(on) => {
                return self.persona_keep(move |p| {
                    p.chrome = on;
                    Ok(())
                });
            }
            Act::Name(text) => own.name = text,
            Act::Work(text) => own.work = text,
            Act::About(action) => own.about.perform(action),
            Act::Rules(action) => own.rules.perform(action),
            Act::Save => {
                if own.long() || !own.changed() {
                    return Task::none();
                }
                let before = own.kept.clone();
                let all = own.whole();
                return self.persona_keep(move |p| {
                    if before.name != all.name {
                        p.name.clone_from(&all.name);
                    }
                    if before.work != all.work {
                        p.work.clone_from(&all.work);
                    }
                    if before.about != all.about {
                        p.about.clone_from(&all.about);
                    }
                    if before.rules != all.rules {
                        p.rules.clone_from(&all.rules);
                    }
                    Ok(())
                });
            }
            Act::Undo => own.fill(),
            Act::Note(text) => own.note = text.chars().take(NOTE).collect(),
            Act::Add => {
                let note = std::mem::take(&mut own.note);
                return self.persona_keep(move |p| p.remember(&note));
            }
            Act::Drop(note) => {
                return self.persona_keep(move |p| {
                    p.notes.retain(|one| *one != note);
                    Ok(())
                });
            }
            Act::Words => own.shown = !own.shown,
            Act::Share => {
                let all = own.kept.shared();
                let place = self.persona_place();
                return place
                    .map_or_else(Task::none, |(place, _)| self.persona_ask(place, Some(&all)));
            }
            Act::Take => {
                let there = self.persona_place();
                let there = there.and_then(|(place, _)| self.extra.persona.there.get(&place));
                if let Some(there) = there.cloned() {
                    return self.persona_keep(move |p| {
                        let chrome = p.chrome;
                        *p = there.clone();
                        p.chrome = chrome;
                        Ok(())
                    });
                }
            }
            Act::There(place, Ok(persona)) => {
                own.there.insert(place, persona);
            }
            Act::There(_, Err(why)) => return self.toast(Toast::error(why)),
        }
        Task::none()
    }

    pub(super) fn persona_settings(&self, c: Ink) -> El<'_> {
        let marks = [
            Connection::Claude,
            Connection::Codex,
            Connection::LocalAcp(huddlemux_core::connection::Profile::Antigravity),
        ];
        let marks = marks.map(|one| mark(one.provider(), 15., c));
        let [claude, codex, agy] = marks;
        let words = "Claude, Codex ve Antigravity aynı ayarları kullanır. Değişiklik yeni sohbetlerde geçerli olur.";
        let head = row![claude, codex, agy, small(words, c.muted)]
            .spacing(8)
            .align_y(Center);
        let style = CHOICES.iter().enumerate().map(|(at, choice)| {
            let usual = Entry("", USUAL);
            let options = choice.options.iter().map(|(key, name, _)| Entry(key, name));
            let all: Vec<_> = std::iter::once(usual).chain(options).collect();
            let now = self.extra.persona.kept.pick(at);
            let chosen = all.iter().copied().find(|entry| entry.0 == now);
            let list = pick(all, chosen, move |e: Entry| Act::Pick(at, e.0).into(), c);
            Some(setting(choice.title, choice.hint, list, c))
        });
        column![
            head,
            group("Üslup", style, c),
            self.persona_texts(c),
            group("Bellek", self.persona_memory(c).map(Some), c),
            self.persona_there(c),
            self.persona_words(c),
        ]
        .spacing(22)
        .into()
    }
    fn persona_texts(&self, c: Ink) -> El<'_> {
        let own = &self.extra.persona;
        let area = |title: &'static str,
                    hint: &'static str,
                    content,
                    id: &'static str,
                    most: usize,
                    on: fn(Action) -> Act| {
            let count = typed(content).chars().count();
            let over = count > most;
            let count = (count * 10 > most * 8).then(|| {
                small(
                    format!("{count} / {most}"),
                    if over { c.red } else { c.muted },
                )
            });
            let text = row![text(title).size(14).width(Fill), count].align_y(Center);
            let words = column![text, small(hint, c.muted)].spacing(3);
            let place = writing(content, id, c)
                .height(108)
                .on_action(move |action| on(action).into());
            named(title, hint, column![words, place].spacing(8))
        };
        let line = |title: &'static str, hint: &'static str, value, on: fn(String) -> Act| {
            let line = field("", value)
                .width(260)
                .on_input(move |text| on(text).into())
                .on_submit(Act::Save.into());
            setting(title, hint, line, c)
        };
        let rows = [
            area(
                "Özel talimatlar",
                "Her yanıtta uyulacak kurallar. Projenin kendi kuralları ve sohbette yazdıkların önce gelir.",
                &own.rules,
                "persona-rules",
                RULES,
                Act::Rules,
            ),
            line(
                "Sana nasıl seslensin",
                "Adın veya takma adın.",
                &own.name,
                Act::Name,
            ),
            line(
                "Ne iş yapıyorsun",
                "Örnekler ve açıklamalar buna göre seçilir.",
                &own.work,
                Act::Work,
            ),
            area(
                "Hakkında",
                "İlgi alanların, bildiğin diller, kullandığın araçlar.",
                &own.about,
                "persona-about",
                ABOUT,
                Act::About,
            ),
        ];
        let bar = own.changed().then(|| {
            let save = (!own.long()).then_some(Act::Save.into());
            row![
                space().width(Fill),
                press("Vazgeç", Look::Plain, Some(Act::Undo.into())),
                press("Kaydet", Look::Primary, save)
            ]
            .spacing(8)
        });
        column![group("Talimatlar ve sen", rows.map(Some), c), bar]
            .spacing(10)
            .into()
    }
    fn persona_memory(&self, c: Ink) -> [El<'_>; 3] {
        let own = &self.extra.persona;
        let title = "Hatırlanacaklar";
        let hint = "Bütün asistanların her sohbette bilmesi gerekenler. Sohbette /remember yazarak da eklersin.";
        let notes = own.kept.notes.iter().fold(Column::new(), |list, note| {
            let drop = Act::Drop(note.clone()).into();
            let words = container(crate::lang::own(note.as_str()).size(13)).width(Fill);
            let line = row![words, tool("close", "Notu sil", drop, c)];
            list.push(line.spacing(8).align_y(Center))
        });
        let ready = !own.note.trim().is_empty();
        let add = || ready.then_some(Msg::from(Act::Add));
        let line = field("Örneğin: Projelerim /srv altında", &own.note)
            .on_input(|text| Act::Note(text).into())
            .on_submit_maybe(add());
        let line = row![line, press("Ekle", Look::Outline, add())]
            .spacing(8)
            .align_y(Center);
        let words = column![text(title).size(14), small(hint, c.muted)].spacing(3);
        let notes = (!own.kept.notes.is_empty()).then_some(notes);
        let notes = named(title, hint, column![words, notes, line].spacing(8));
        let whose = |title: &'static str, hint: &'static str, whose, now: Option<bool>| {
            three(title, hint, now, move |on| Act::Memory(whose, on), c)
        };
        [
            notes,
            whose(
                "Claude belleği",
                "Claude Code’un proje başına kendi tuttuğu notlar.",
                Memory::Claude,
                own.kept.claude,
            ),
            whose(
                "Codex belleği",
                "Codex’in sohbetlerden kendi çıkardığı anılar.",
                Memory::Codex,
                own.kept.codex,
            ),
        ]
    }
    /// The browser stands with the chats: it is a right and no wish for the answers.
    pub(super) fn browser_settings(&self, c: Ink) -> El<'_> {
        let chrome = three(
            "Claude in Chrome",
            "Claude Code Chrome’da sayfa açar, okur ve tıklar. Çalıştığı bilgisayarda Chrome, Claude in Chrome eklentisi ve Claude aboneliği gerekir.",
            self.extra.persona.kept.chrome,
            Act::Chrome,
            c,
        );
        let note = "Claude, Chrome’da oturum açtığın sitelere senin hesabınla girer. Tam yetkide çoğu işlemi sormadan yapar. Sonraki mesajda geçerli olur, sohbette /chrome ile de açıp kapatırsın.";
        column![group("Tarayıcı", [Some(chrome)], c), small(note, c.muted)]
            .spacing(10)
            .into()
    }
    /// The computer of the open chat.
    fn persona_there(&self, c: Ink) -> Option<El<'_>> {
        let (.., name) = self.far_place()?;
        let row = match self.persona_place() {
            None => setting(
                name,
                "Oradaki Huddlemux kişiselleştirmeyi henüz bilmiyor. Önce orayı güncelle.",
                space(),
                c,
            ),
            Some((place, _)) => {
                let own = &self.extra.persona;
                let there = own.there.get(&place);
                let there = there.map(Persona::shared);
                let same = there == Some(own.kept.shared());
                let take = there
                    .filter(|there| !same && *there != Persona::default())
                    .map(|_| press("Oradakini al", Look::Plain, Some(Act::Take.into())));
                let next = match same {
                    true => small("Orada da aynı", c.muted),
                    false => press("Orada da sakla", Look::Outline, Some(Act::Share.into())),
                };
                let words = "Buradan yazdığın mesajlarla birlikte zaten gider. Saklarsan oradaki terminal ve telefon da bunu kullanır.";
                setting(name, words, row![take, next].spacing(8).align_y(Center), c)
            }
        };
        Some(group("Bağlı bilgisayar", [Some(row)], c))
    }
    /// Exactly what the assistants are told.
    fn persona_words(&self, c: Ink) -> Option<El<'_>> {
        let own = &self.extra.persona;
        let words = own.kept.words()?;
        let line = fold("Asistana giden metin", own.shown, Act::Words.into(), c);
        let words = own.shown.then(|| {
            let words = crate::lang::own(words).size(12).font(crate::theme::mono());
            container(words.color(c.muted))
                .padding(12)
                .width(Fill)
                .style(move |_| crate::theme::surface(c.sunken, c.edge, 8.))
        });
        Some(column![line, words].spacing(6).into())
    }
}

#[cfg(test)]
mod tests;
