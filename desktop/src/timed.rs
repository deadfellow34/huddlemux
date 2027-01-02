//! Messages that go out by themselves at a time of the day, each into a new chat. Only while
//! Ortak is open: nothing is installed that would wake it.
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking, focus},
    dialog::Dialog,
    kit::{self, Look, notice, press, segmented, switch},
    navigation::tool,
    platform::keeps,
    theme::Ink,
    toast::Toast,
    view::{El, cut, glyph, short_name, small},
};
pub(crate) use file::minutes;
use file::{ALL_DAYS, Edit, KEPT, Reach, Timed};
use huddlemux_core::{
    connection::Connection,
    remote::bridge::keeper::{ONCE, Order},
    time,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{
        Column, button, column, container, operation, row,
        text_editor::{Action, Content},
    },
};
use when::How;

mod file;
mod left;
pub(crate) mod past;
#[cfg(test)]
mod tests;
mod there;
mod when;

pub(crate) const TITLE: &str = "Zamanlanmış işler…";
const FIELD: &str = "timed-text";

#[derive(Default)]
pub struct Timetable {
    all: Vec<Timed>,
    ticket: u64,
    /// Why the file could not be read, as it was said last.
    unread: String,
    pub open: Option<Window>,
    past: past::Past,
    there: there::There,
    sure: Option<left::Sure>,
    /// A form that was left while its job was being saved.
    parting: Option<Form>,
}
pub enum Window {
    List(Option<String>),
    Form(Box<Form>),
    /// What went out, with the entry that is unfolded.
    Past(Option<u64>, Option<String>),
}
#[derive(Clone, Debug)]
pub struct Form {
    first: Option<left::First>,
    old: Option<u64>,
    original: Option<Box<Timed>>,
    /// Revision and enabled state as shown when the remote editor opened.
    remote: Option<(u64, bool)>,
    saving: Option<u64>,
    dir: String,
    far: Option<(String, String)>,
    connection: Connection,
    text: Content,
    at: String,
    how: How,
    days: u8,
    /// The other computer sends it by itself, and then it may change files.
    there: bool,
    edits: bool,
    wrong: Option<String>,
}
#[derive(Clone, Debug)]
pub enum Act {
    Open,
    New,
    Change(u64),
    Text(Action),
    At(String),
    How(How),
    Day(u8),
    To(Connection),
    Keep,
    On(u64, bool),
    Drop(u64),
    /// What stands in the file now, and the job that stood at this place.
    Dropped(usize, Result<(Vec<Timed>, Vec<Timed>), String>),
    Bring(usize, Box<Timed>),
    /// Opens a form again that was left by mistake.
    Again(std::sync::Arc<std::sync::Mutex<Form>>),
    Back,
    Leave,
    /// What stands in the file now, and what goes out.
    Read(Result<(Vec<Timed>, Vec<Timed>), String>),
    Saved(u64, Result<Vec<Timed>, String>),
    Past,
    PastRead(Result<crate::stored::Both, String>),
    /// Unfolds what one has answered, or folds it.
    Show(u64),
    PastGo(u64),
    Clear,
    Cleared(Result<crate::stored::Both, String>),
    PastBack(Vec<serde_json::Value>),
    There(there::To),
    Where(bool),
    Edits(bool),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Timed(act)
    }
}
impl App {
    /// Changes the file, or only the list of a run that must not write.
    fn timed_edit(&mut self, edit: Edit) -> Task<Msg> {
        self.timed_edit_then(edit, Act::Read)
    }
    fn timed_edit_then(
        &mut self,
        edit: Edit,
        done: impl Fn(Result<file::Kept, String>) -> Act + Send + 'static,
    ) -> Task<Msg> {
        if !keeps() {
            let due = file::change(&mut self.timed.all, &edit);
            let all = self.timed.all.clone();
            return self.timed_act(done(Ok((all, due))));
        }
        blocking(
            move || Ok(file::store(&edit)?.unwrap_or_default()),
            move |read| done(read).into(),
        )
    }
    /// Every minute.
    pub(crate) fn timed_look(&mut self) -> Task<Msg> {
        let reach = Reach {
            here: !self.is_far(),
            far: self.far_open(),
        };
        self.timed_edit(Edit::Take(time::now(), reach))
    }
    pub(crate) fn timed_act(&mut self, act: Act) -> Task<Msg> {
        if !act.keeps_question() {
            self.timed.sure = None
        }
        match act {
            Act::Open => {
                self.close_popup();
                self.timed.open = Some(Window::List(None));
                return Task::batch([self.there_look(), self.timed_edit(Edit::Look)]);
            }
            Act::New => {
                let t = self.current();
                let own = t.chat.connection;
                let place = self.far_place();
                let (dir, far) = match place {
                    Some((space, dir, name)) => (dir, Some((space, name))),
                    None => {
                        let home = self.home_of(&t.chat.cwd);
                        (home.to_string_lossy().into_owned(), None)
                    }
                };
                let form = Form {
                    first: None,
                    old: None,
                    original: None,
                    remote: None,
                    saving: None,
                    dir,
                    far,
                    connection: Some(own)
                        .filter(|c| file::sends(*c))
                        .unwrap_or(file::WHOM[0]),
                    text: Content::with_text(t.draft.text().trim_end()),
                    at: "09:00".into(),
                    how: How::Daily,
                    days: ALL_DAYS,
                    there: self.sends_there(),
                    edits: false,
                    wrong: None,
                };
                self.timed.open = Some(form.opens());
                return operation::focus(FIELD);
            }
            Act::Change(id) => {
                if let Some(old) = self.timed.all.iter().find(|t| t.id == id) {
                    let form = Form {
                        first: None,
                        old: Some(id),
                        original: Some(Box::new(old.clone())),
                        remote: None,
                        saving: None,
                        dir: old.dir.clone(),
                        far: old.far.clone(),
                        connection: old.connection,
                        text: Content::with_text(&old.text),
                        at: old.clock(),
                        how: How::of(old.days, old.once),
                        days: old.days,
                        there: false,
                        edits: false,
                        wrong: None,
                    };
                    self.timed.open = Some(form.opens())
                }
                return operation::focus(FIELD);
            }
            Act::Text(action) => self.timed_form(|f| f.text.perform(action)),
            Act::At(at) => self.timed_form(|f| f.at = at),
            Act::How(how) => self.timed_form(|f| f.repeats(how)),
            Act::Day(bit) => self.timed_form(|f| f.days ^= bit),
            Act::To(conn) => self.timed_form(|f| f.connection = conn),
            Act::Keep => return self.timed_keep(),
            Act::On(id, on) => return self.timed_edit(Edit::On(id, on, time::now())),
            Act::Drop(id) => return self.timed_drop(id),
            Act::Dropped(place, Ok(all)) => return self.timed_dropped(place, all),
            Act::Dropped(_, Err(why)) => return self.timed_act(Act::Read(Err(why))),
            Act::Bring(place, order) => return self.timed_edit(Edit::Bring(place, *order)),
            Act::Again(form) => return self.timed_again(&form),
            Act::Back => return self.timed_leaves(Some(Window::List(None))),
            Act::Leave => {
                self.timed.open = None;
                return focus();
            }
            Act::Past => return self.past_open(),
            Act::PastRead(Ok((all, _))) => self.timed.past.all = all,
            Act::PastRead(Err(why)) => {
                if let Some(Window::Past(_, wrong)) = &mut self.timed.open {
                    *wrong = Some(why)
                }
            }
            Act::Show(id) => {
                if let Some(Window::Past(open, _)) = &mut self.timed.open {
                    *open = (*open != Some(id)).then_some(id)
                }
            }
            Act::PastGo(id) => return self.past_go(id),
            Act::Clear => return self.past_clear(),
            Act::Cleared(Ok(both)) => return self.past_cleared(both),
            Act::Cleared(Err(why)) => return self.timed_act(Act::PastRead(Err(why))),
            Act::PastBack(gone) => return self.past_back(gone),
            Act::There(to) => return self.there_act(to),
            Act::Where(there) => self.timed_form(|f| {
                if f.old.is_none() {
                    f.there = there
                }
            }),
            Act::Edits(edits) => self.timed_form(|f| f.edits = edits),
            Act::Saved(ticket, result) => {
                let wrong = result.as_ref().err().map(String::as_str);
                if let Some(told) = self.timed_saved(ticket, wrong) {
                    return told;
                }
                return self.timed_act(Act::Read(result.map(|all| (all, Vec::new()))));
            }
            Act::Read(Err(why)) => {
                if let Some(Window::List(wrong)) = &mut self.timed.open {
                    *wrong = Some(why)
                } else if self.timed.unread != why {
                    // It is looked at every minute, and once is enough.
                    self.timed.unread.clone_from(&why);
                    let title = "Zamanlanmış işler gönderilemiyor.";
                    return self.toast(crate::toast::Toast::error(format!("{title} {why}")));
                }
            }
            Act::Read(Ok((all, due))) => {
                self.timed.all = all;
                self.timed.unread.clear();
                let sent: Vec<_> = due.into_iter().map(|t| self.timed_goes(t)).collect();
                return Task::batch(sent);
            }
        }
        Task::none()
    }
    fn timed_form(&mut self, change: impl FnOnce(&mut Form)) {
        if let Some(Window::Form(f)) = &mut self.timed.open
            && f.saving.is_none()
        {
            f.wrong = None;
            change(f)
        }
    }
    fn timed_keep(&mut self) -> Task<Msg> {
        let full = self.timed.all.len() >= KEPT;
        let destination = self.far_place().filter(|_| self.sends_there());
        let shut = !self.ssh_link().is_some_and(|l| l.write);
        let older = !self.ssh_link().is_some_and(|l| l.knows(ONCE));
        let versioned = self.versioned_orders();
        let Some(Window::Form(f)) = &mut self.timed.open else {
            return Task::none();
        };
        if f.saving.is_some() {
            return Task::none();
        }
        let words = f.text.text().trim().to_owned();
        let at = minutes(&f.at);
        let wrong = if words.is_empty() {
            Some("Ne yapılacağını yaz.".to_owned())
        } else if words.len() > crate::composer::MOST {
            Some("Mesaj sınırı 96 KiB.".into())
        } else if at.is_none() {
            Some("Saati 09:30 gibi yaz.".into())
        } else if f.days == 0 && f.how != How::Once {
            Some("En az bir gün seç.".into())
        } else if f.far.is_none() && !std::path::Path::new(&f.dir).is_dir() {
            Some("Önce bir projede sohbet aç, iş o klasörde çalışır.".into())
        } else if f.there && shut {
            Some("Önce mesaj kutusunun üstünden yazmayı aç.".into())
        } else if f.there
            && !destination.as_ref().is_some_and(|(space, dir, _)| {
                f.far.as_ref().is_some_and(|(key, _)| key == space) && &f.dir == dir
            })
        {
            Some("Proje değişti. Yeniden bağlan.".into())
        } else if f.there && older && f.how == How::Once {
            Some("“Bir kez” için önce uzak bilgisayardaki Huddlemux’u güncelle.".into())
        } else if f.there && f.old.is_some() && !versioned {
            Some(there::UPDATE.into())
        } else if full && f.old.is_none() && !f.there {
            Some(format!("En çok {KEPT} iş tutulur."))
        } else {
            None
        };
        if wrong.is_some() {
            f.wrong = wrong;
            return Task::none();
        }
        let again = f.runs_again();
        if f.there {
            let (revision, on) = f.remote.unwrap_or((0, true));
            let order = Order {
                // The keeper updates matching IDs. Zero asks it to allocate one.
                id: f.old.unwrap_or(0),
                revision,
                provider: f.connection.provider().bin().into(),
                text: words,
                edits: f.edits,
                at: at.unwrap_or(0),
                days: f.days,
                once: f.how == How::Once,
                on: on || again,
                ..Order::default()
            };
            self.timed.ticket += 1;
            let ticket = self.timed.ticket;
            f.saving = Some(ticket);
            return self.there_keep(&order, Some(ticket));
        }
        let now = time::now();
        let original = f.original.clone();
        let mut order = Timed {
            id: f.old.unwrap_or_else(|| now.unsigned_abs()),
            dir: f.dir.clone(),
            far: f.far.clone(),
            connection: f.connection,
            text: words,
            at: at.unwrap_or(0),
            days: f.days,
            once: f.how == How::Once,
            on: again || original.as_ref().is_none_or(|old| old.on),
            last: 0,
        };
        order.begin(now);
        let edit = match original {
            None => Edit::Add(order),
            Some(before) => Edit::Put(before, order),
        };
        if !keeps() {
            self.timed.open = Some(Window::List(None));
            return self.timed_edit(edit);
        }
        self.timed.ticket += 1;
        let ticket = self.timed.ticket;
        f.saving = Some(ticket);
        blocking(
            move || file::store(&edit).map(|saved| saved.unwrap_or_default().0),
            move |saved| Act::Saved(ticket, saved).into(),
        )
    }
    /// Sends one in a new chat behind the open one, as the user would have done it.
    fn timed_goes(&mut self, order: Timed) -> Task<Msg> {
        let title = cut(order.text.lines().next().unwrap_or(""), 40);
        let space = order.far.as_ref().map(|(space, _)| space.as_str());
        let went = self.begins((&order.dir, space), order.connection, order.text.clone());
        let (sent, begun, toast) = match went {
            Err(why) => {
                let words = format!("“{title}” başlatılamadı. {why}");
                (Task::none(), Err(why), Toast::error(words))
            }
            Ok((tab, sent)) => {
                let words = format!("Zamanı geldi: “{title}” başladı.");
                (sent, Ok(tab), Toast::new(words))
            }
        };
        let kept = self.past_adds(&order, begun);
        Task::batch([sent, kept, self.toast(toast)])
    }
    pub(crate) fn timed_window(&self, c: Ink) -> Option<El<'_>> {
        Some(match self.timed.open.as_ref()? {
            Window::List(wrong) => self.timed_list(wrong.as_deref(), c),
            Window::Form(form) => self.timed_page(form, c),
            Window::Past(open, wrong) => self.past_page(*open, wrong.as_deref(), c),
        })
    }
    fn timed_list(&self, wrong: Option<&str>, c: Ink) -> El<'_> {
        let rows = self.timed.all.iter().map(|t| {
            let title = t.text.lines().next().unwrap_or("");
            let place = t
                .dir
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next();
            let place = place.unwrap_or(&t.dir);
            let there = t.far.as_ref().map(|(_, name)| format!(" · {name}"));
            let there = there.unwrap_or_default();
            let about = format!(
                "{} · {} · {place}{there}",
                when::here(t),
                short_name(t.connection)
            );
            let words = column![
                crate::fit::own(title.to_owned())
                    .size(13.5)
                    .color(c.fg)
                    .width(Fill),
                small(about, c.muted)
            ];
            let face = button(words.spacing(3))
                .width(Fill)
                .padding([6, 8])
                .style(|theme, status| crate::theme::control(theme, status, false))
                .on_press(Act::Change(t.id).into());
            row![
                face,
                switch(t.on, Act::On(t.id, !t.on).into(), c),
                tool("close", "Sil", Act::Drop(t.id).into(), c)
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        });
        let there = self.there_rows(c);
        let none = (self.timed.all.is_empty() && there.is_empty()).then(|| {
            let words = "Henüz iş yok. Örneğin her sabah testleri çalıştırtabilirsin.";
            small(words, c.muted)
        });
        let about = "Zamanı gelince projede yeni bir sohbet açılır ve mesaj gönderilir. Huddlemux açık olmalı, SSH’taki işlerde o bilgisayara bağlı ve yazma açık olmalı; “uzakta kendisi çalışır” yazanlar bağlantı istemez. Değilse en çok bir saat bekler, sonrası o gün atlanır.";
        self.dialog(
            Dialog {
                sign: glyph("clock", c.fg, 18.),
                title: "Zamanlanmış işler".into(),
                body: column![
                    none,
                    Column::with_children(there.into_iter().chain(rows)).spacing(4),
                    wrong.map(|why| notice("warn", c.gold, why, c)),
                    small(about, c.muted)
                ],
                bar: row![
                    press("Geçmiş", Look::Outline, Some(Act::Past.into())),
                    press("Kapat", Look::Outline, Some(Act::Leave.into())),
                    press("Yeni iş", Look::Primary, Some(Act::New.into()))
                ],
                width: 560.,
                leave: Act::Leave.into(),
            },
            c,
        )
    }
    fn timed_page<'a>(&'a self, f: &'a Form, c: Ink) -> El<'a> {
        let words = kit::writing(&f.text, FIELD, c)
            .placeholder(crate::lang::say(
                "Ne yapılsın? Örneğin: testleri çalıştır, sonucu özetle.",
            ))
            .height(96)
            .key_binding(left::binding)
            .on_action(|a| Act::Text(a).into());
        let whom = file::WHOM.map(|conn| {
            let msg = Act::To(conn).into();
            (short_name(conn), conn == f.connection, msg)
        });
        let place = match &f.far {
            Some((_, name)) => format!("Klasör: {} · {name}", f.dir),
            None => format!("Klasör: {}", f.dir),
        };
        let about = "Yeni sohbette seçtiğin model, çaba ve izinler geçerli. Asistan izin isterse iş seni bekler.";
        self.dialog(
            Dialog {
                sign: glyph("clock", c.fg, 18.),
                title: match f.old {
                    Some(_) => "İşi değiştir".into(),
                    None => "Yeni iş".into(),
                },
                body: column![
                    words,
                    f.when(c),
                    row![
                        container(text("Asistan").size(13.5).color(c.fg)).width(Fill),
                        segmented(whom, c)
                    ]
                    .align_y(Center),
                    self.there_choice(f, c),
                    small(place, c.muted),
                    small(about, c.muted),
                    f.wrong
                        .as_ref()
                        .map(|why| notice("warn", c.gold, why.as_str(), c))
                ],
                bar: row![
                    press("Geri", Look::Outline, Some(Act::Back.into())),
                    press(
                        "Kaydet",
                        Look::Primary,
                        f.saving.is_none().then(|| Act::Keep.into())
                    )
                ],
                width: 560.,
                leave: Act::Back.into(),
            },
            c,
        )
    }
}
