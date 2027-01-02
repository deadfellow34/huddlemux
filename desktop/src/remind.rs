//! "Show me this in two hours": a message comes back at a time. Kept in a file, so that it
//! also comes when Ortak was closed in between.
use crate::{
    app::{App, Msg, Tab, focus},
    dialog::Dialog,
    extra::{self, Card},
    find::text_of,
    kit::{Look, field, notice, press},
    navigation::tool,
    notify::{Kind, Note},
    ssh::list::{computer_of, far_name},
    stored::{self, Both},
    theme::Ink,
    timed::minutes,
    toast::Toast,
    view::{El, cut, glyph, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{Column, Row, button, column, row},
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

pub(crate) const TITLE: &str = "Hatırlatmalar…";
pub(crate) const HERE: &str = "Bana hatırlat…";
const FILE: &str = "desktop-reminders";
const KEPT: usize = 100;
/// After so many seconds a window that cannot open the chat tells of it too.
const LATE: i64 = 120;
/// A chat has so long to open before nobody looks for the message any more.
const PATIENCE: Duration = Duration::from_secs(30);
const CLOCK: &str = "remind-clock";

#[derive(Default)]
pub struct Reminders {
    all: Vec<Value>,
    /// The message that is to be shown once its chat has opened.
    seek: Option<(String, String, Instant)>,
}
/// The message that a time is chosen for, and what was typed.
#[derive(Default)]
pub struct Form {
    about: Option<Value>,
    at: String,
    wrong: Option<String>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    In(i64),
    Tomorrow,
    Monday,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// The list, for this message of the open chat or none.
    Open(Option<usize>),
    Typed(String),
    /// At the time that was typed.
    Keep,
    At(When),
    Drop(u64),
    Dropped(Result<Both, String>),
    /// Undoes that.
    Bring(Value),
    Go(u64),
    Read(Result<Both, String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Remind(act).into()
    }
}
impl When {
    const ALL: [(Self, &'static str); 5] = [
        (Self::In(30), "30 dakika sonra"),
        (Self::In(120), "2 saat sonra"),
        (Self::In(300), "5 saat sonra"),
        (Self::Tomorrow, "Yarın 09:00"),
        (Self::Monday, "Pazartesi 09:00"),
    ];
    fn at(self, now: i64) -> i64 {
        let week = (time::day(now) + 3).rem_euclid(7);
        match self {
            Self::In(minutes) => now + minutes * 60,
            Self::Tomorrow => on(now, 1, 9 * 60),
            Self::Monday => on(now, 7 - week, 9 * 60),
        }
    }
}
/// So many minutes after midnight, so many days from now.
fn on(now: i64, days: i64, at: u32) -> i64 {
    let passed = i64::from(minutes(&time::clock(now)).unwrap_or(0));
    now - now.rem_euclid(60) + (days * 24 * 60 + i64::from(at) - passed) * 60
}
/// The next time that the clock shows this.
fn next(now: i64, at: u32) -> i64 {
    let today = on(now, 0, at);
    if today > now { today } else { on(now, 1, at) }
}
fn text<'a>(v: &'a Value, name: &str) -> &'a str {
    v[name].as_str().unwrap_or("")
}
fn at(v: &Value) -> i64 {
    v["at"].as_i64().unwrap_or(0)
}
/// Its time has come, and this window is the one to say so.
fn due(v: &Value, now: i64, here: Option<&str>) -> bool {
    let late = now - at(v);
    let mine = match (text(v, "computer"), here) {
        ("", None) => true,
        (there, Some(here)) => there == here,
        _ => false,
    };
    !v["told"].as_bool().unwrap_or(false) && late >= 0 && (mine || late >= LATE)
}
fn when(at: i64, now: i64) -> String {
    let clock = time::clock(at);
    match time::day(at) - time::day(now) {
        _ if at <= now => "Zamanı geldi".into(),
        0 => format!("Bugün {clock}"),
        1 => format!("Yarın {clock}"),
        _ => format!("{} {clock}", time::calendar(at)),
    }
}

impl App {
    fn remind_edit(
        &self,
        change: impl FnOnce(&mut Vec<Value>) -> Vec<Value> + Send + 'static,
    ) -> Task<Msg> {
        let done = |read| Act::Read(read).into();
        stored::edit(FILE, &self.extra.reminders.all, change, done)
    }
    /// The computer that this window is connected to.
    fn far_computer(&self) -> Option<String> {
        let ssh = self.current().ssh.as_ref();
        ssh.map(|s| computer_of(&s.space).to_owned())
    }
    /// Every minute.
    pub(crate) fn remind_look(&self) -> Task<Msg> {
        let (now, here) = (time::now(), self.far_computer());
        self.remind_edit(move |all| {
            let due = all.iter_mut().filter(|v| due(v, now, here.as_deref()));
            let told = |v: &mut Value| {
                v["told"] = json!(true);
                v.clone()
            };
            due.map(told).collect()
        })
    }
    fn remind_about(&self, i: usize) -> Option<Value> {
        let t = self.current();
        let key = self.label_key(self.this_chat())?;
        let words = text_of(t.docs.get(i)?);
        let words = words.trim();
        Some(json!({
            "key":key,
            "title":cut(t.title.trim(), 80),
            "words":cut(words, 200),
            "computer":self.far_computer().unwrap_or_default(),
            "name":self.far_place().map(|p| p.2).unwrap_or_default(),
        }))
    }
    pub(crate) fn remind_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open(i) => {
                self.close_popup();
                let about = i.and_then(|i| self.remind_about(i));
                if i.is_some() && about.is_none() {
                    let words = "Sohbet henüz kaydedilmedi. Yanıt bitince yeniden dene.";
                    return self.toast(Toast::error(words));
                }
                self.extra.card = Some(Card::Remind(Form {
                    about,
                    ..Form::default()
                }));
                return self.remind_edit(|_| Vec::new());
            }
            Act::Typed(at) => {
                if let Some(Card::Remind(form)) = &mut self.extra.card {
                    (form.at, form.wrong) = (at, None)
                }
            }
            Act::Keep => {
                if let Some(Card::Remind(form)) = &mut self.extra.card {
                    match minutes(&form.at) {
                        Some(at) => return self.remind_at(next(time::now(), at)),
                        None => form.wrong = Some("Saati 15:30 gibi yaz.".into()),
                    }
                }
            }
            Act::At(when) => return self.remind_at(when.at(time::now())),
            Act::Drop(id) => {
                return stored::edit(
                    FILE,
                    &self.extra.reminders.all,
                    move |all| stored::take_out(all, id),
                    |read| Act::Dropped(read).into(),
                );
            }
            Act::Dropped(Ok((all, gone))) => {
                self.extra.reminders.all = all;
                if let Some(gone) = gone.into_iter().next() {
                    let toast = Toast::new("Hatırlatma silindi.");
                    return self.toast(toast.action("Geri al", Act::Bring(gone).into()));
                }
            }
            Act::Dropped(Err(why)) => return self.remind_act(Act::Read(Err(why))),
            Act::Bring(gone) => {
                return self.remind_edit(move |all| {
                    stored::put_back(all, &gone);
                    Vec::new()
                });
            }
            Act::Go(id) => return self.remind_go(id),
            Act::Read(Err(why)) => match &mut self.extra.card {
                Some(Card::Remind(form)) => form.wrong = Some(why),
                _ => return Task::none(),
            },
            Act::Read(Ok((all, due))) => {
                self.extra.reminders.all = all;
                return Task::batch(due.iter().map(|v| self.remind_tells(v)).collect::<Vec<_>>());
            }
        }
        Task::none()
    }
    fn remind_at(&mut self, at: i64) -> Task<Msg> {
        let Some(Card::Remind(form)) = &mut self.extra.card else {
            return Task::none();
        };
        if self.extra.reminders.all.len() >= KEPT {
            form.wrong = Some(format!(
                "En çok {KEPT} hatırlatma tutulur, önce eskileri sil."
            ));
            return Task::none();
        }
        let Some(mut new) = form.about.take() else {
            return Task::none();
        };
        new["at"] = json!(at);
        self.extra.card = None;
        let words = format!("Hatırlatılacak: {}.", when(at, time::now()));
        let kept = self.remind_edit(move |all| {
            new["id"] = json!(stored::number(all));
            all.push(new);
            Vec::new()
        });
        Task::batch([kept, self.toast(Toast::new(words)), focus()])
    }
    /// It stays in the list, and the chat keeps a mark, until somebody has looked.
    fn remind_tells(&mut self, v: &Value) -> Task<Msg> {
        let title = text(v, "title");
        self.notes.mark(text(v, "key"), true);
        let kept = self.save_notes();
        let open = self.tabs.iter().find(|t| self.is_key(t, text(v, "key")));
        let note = Note::new(
            open.map_or(0, |t| t.id),
            Kind::Waiting,
            "Hatırlatma",
            title.to_owned(),
        );
        self.alerts.remind(note, self.focused, self.prefs.alerts);
        let go = Act::Go(v["id"].as_u64().unwrap_or(0));
        let toast = Toast::waiting(format!("Hatırlatma: {}", cut(title, 50)));
        Task::batch([kept, self.toast(toast.action("Göster", go.into()))])
    }
    fn is_key(&self, t: &Tab, key: &str) -> bool {
        self.chat_key(t).as_deref() == Some(key)
    }
    /// What opens the chat with this key of the notes, if this window can.
    pub(crate) fn opens_key(&self, key: &str) -> Option<Msg> {
        if let Some(t) = self.tabs.iter().find(|t| self.is_key(t, key)) {
            return Some(Msg::Focus(t.id));
        }
        let row = self.library.rows.iter().position(|r| r.key == key);
        match row.filter(|_| !self.is_far()) {
            Some(i) => Some(Msg::Open(i)),
            None => self.far_opens(key),
        }
    }
    fn remind_go(&mut self, id: u64) -> Task<Msg> {
        let all = &self.extra.reminders.all;
        let Some(v) = all.iter().find(|v| v["id"].as_u64() == Some(id)).cloned() else {
            return Task::none();
        };
        let key = text(&v, "key");
        let Some(open) = self.opens_key(key) else {
            let words = match text(&v, "computer") {
                "" => "Bu sohbet artık listede yok.".to_owned(),
                _ => format!("Önce {} bilgisayarına bağlan.", far_name(text(&v, "name"))),
            };
            return self.toast(Toast::error(words));
        };
        self.extra.card = None;
        self.toast = None;
        self.notes.mark(key, false);
        let words = text(&v, "words").to_owned();
        self.extra.reminders.seek = Some((key.to_owned(), words, Instant::now()));
        let tasks = [
            self.save_notes(),
            self.remind_edit(move |all| {
                stored::take_out(all, id);
                Vec::new()
            }),
            self.update(open),
        ];
        Task::batch(tasks)
    }
    /// After every message: the chat has opened, so the message comes into view.
    pub(crate) fn remind_follows(&mut self) -> Task<Msg> {
        let Some((key, words, since)) = &self.extra.reminders.seek else {
            return Task::none();
        };
        let t = self.current();
        let there = self.is_key(t, key) && !t.loading && !t.docs.is_empty();
        if !there {
            if since.elapsed() > PATIENCE {
                self.extra.reminders.seek = None
            }
            return Task::none();
        }
        let start = words.trim_end_matches('…');
        let found = |d: &_| text_of(d).trim().starts_with(start);
        let place = t.docs.iter().rposition(found);
        self.extra.reminders.seek = None;
        match place {
            Some(i) => self.tab().show(i),
            None => self.toast(Toast::new(
                "Mesaj daha eskide, yukarı kaydırıp eskileri yükle.",
            )),
        }
    }
    pub(crate) fn remind_card<'a>(&'a self, form: &'a Form, c: Ink) -> El<'a> {
        let now = time::now();
        let mut all: Vec<_> = self.extra.reminders.all.iter().collect();
        all.sort_by_key(|v| at(v));
        let rows = all.into_iter().map(|v| {
            let id = v["id"].as_u64().unwrap_or(0);
            let there = match text(v, "name") {
                "" => String::new(),
                name => format!(" · {name}"),
            };
            let about = format!("{} · {}{there}", when(at(v), now), text(v, "title"));
            let words = text(v, "words").lines().next().unwrap_or("");
            let words = column![
                crate::fit::fit(words.to_owned())
                    .size(13.5)
                    .color(c.fg)
                    .width(Fill),
                small(about, if at(v) <= now { c.gold } else { c.muted })
            ];
            let face = button(words.spacing(3))
                .width(Fill)
                .padding([6, 8])
                .style(|theme, status| crate::theme::control(theme, status, false))
                .on_press(Act::Go(id).into());
            row![face, tool("close", "Sil", Act::Drop(id).into(), c)]
                .spacing(8)
                .align_y(Center)
                .into()
        });
        let choose = form.about.as_ref().map(|about| {
            let ways = When::ALL
                .into_iter()
                .map(|(when, words)| press(words, Look::Outline, Some(Act::At(when).into())));
            let clock = field("15:30", &form.at)
                .id(CLOCK)
                .width(84)
                .on_input(|s| Act::Typed(s).into())
                .on_submit(Act::Keep.into());
            let keep = (!form.at.trim().is_empty()).then(|| Act::Keep.into());
            let own = row![
                small("ya da saat", c.muted),
                clock,
                press("Hatırlat", Look::Primary, keep)
            ];
            let words = text(about, "words").lines().next().unwrap_or("");
            column![
                small(format!("“{}”", cut(words, 90)), c.muted),
                Row::with_children(ways)
                    .spacing(6)
                    .wrap()
                    .vertical_spacing(6),
                own.spacing(8).align_y(Center)
            ]
            .spacing(12)
        });
        let none = (self.extra.reminders.all.is_empty() && form.about.is_none()).then(|| {
            let words = "Hatırlatma yok. Bir mesajın … menüsünden “Bana hatırlat”ı seç.";
            small(words, c.muted)
        });
        let about = "Huddlemux o saatte kapalıysa açılınca hatırlatır.";
        self.dialog(
            Dialog {
                sign: glyph("bell", c.fg, 18.),
                title: match form.about {
                    Some(_) => "Bana hatırlat".into(),
                    None => "Hatırlatmalar".into(),
                },
                body: column![
                    choose,
                    none,
                    Column::with_children(rows).spacing(4),
                    form.wrong
                        .as_ref()
                        .map(|why| notice("warn", c.gold, why.as_str(), c)),
                    small(about, c.muted)
                ],
                bar: row![press(
                    "Kapat",
                    Look::Outline,
                    Some(extra::Act::Leave.into())
                )],
                width: 560.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests;
