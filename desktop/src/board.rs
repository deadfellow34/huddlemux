//! The board: what is to be done, what an assistant works on, and what is done. All windows
//! share it, and an entry belongs to a project on this computer or on another one.
use crate::lang::text;
use crate::{
    app::{App, Msg, Tab},
    dialog::Dialog,
    extra::{self, Card},
    jobs::Of,
    kit::{Look, field, lamp, notice, press, press_small, segmented},
    navigation::tool,
    stored::{self, Both},
    theme::{Ink, surface, weight},
    toast::Toast,
    view::{El, cut, glyph, short_name, small},
};
use huddlemux_core::{connection::Connection, time};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Task,
    font::Weight,
    widget::{Column, column, container, operation, row, space},
};
use serde_json::{Value, json};

pub(crate) const TITLE: &str = "İş panosu";
const FILE: &str = "desktop-board";
const FIELD: &str = "board-new";
const NAMES: [&str; 3] = ["Yapılacak", "Sürüyor", "Bitti"];
/// So many can wait or run, and so many stay when they are done.
const KEPT: usize = 200;
const DONE: usize = 100;

#[derive(Default)]
pub struct Board {
    pub(crate) all: Vec<Value>,
    /// The chats of the entries that have begun in this window.
    tabs: Vec<(u64, u64)>,
}
pub struct Form {
    typed: String,
    connection: Connection,
    /// The entries of every project.
    every: bool,
    wrong: Option<String>,
}
#[derive(Clone, Debug)]
pub enum Act {
    Open,
    Typed(String),
    Add,
    To(Connection),
    Every(bool),
    Start(u64),
    /// Into this column.
    Move(u64, u8),
    Drop(u64),
    Dropped(Result<Both, String>),
    /// Undoes that.
    Bring(Value),
    Go(u64),
    Read(Result<Both, String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Board(act).into()
    }
}
fn word<'a>(v: &'a Value, name: &str) -> &'a str {
    v[name].as_str().unwrap_or("")
}
fn number(v: &Value) -> u64 {
    v["id"].as_u64().unwrap_or(0)
}
fn state(v: &Value) -> usize {
    v["state"].as_u64().map_or(0, |n| n.min(2) as usize)
}
/// Only the newest that are done stay.
fn trim(all: &mut Vec<Value>) {
    let mut done: Vec<_> = all.iter().filter(|v| state(v) == 2).collect();
    done.sort_by_key(|v| std::cmp::Reverse(v["moved"].as_i64()));
    let old: Vec<_> = done.iter().skip(DONE).map(|v| number(v)).collect();
    all.retain(|v| !old.contains(&number(v)))
}

impl App {
    fn board_edit(
        &self,
        change: impl FnOnce(&mut Vec<Value>) -> Vec<Value> + Send + 'static,
    ) -> Task<Msg> {
        let done = |read| Act::Read(read).into();
        stored::edit(FILE, &self.extra.board.all, change, done)
    }
    fn board_change(&self, id: u64, change: impl FnOnce(&mut Value) + Send + 'static) -> Task<Msg> {
        self.board_edit(move |all| {
            if let Some(v) = all.iter_mut().find(|v| number(v) == id) {
                change(v)
            }
            trim(all);
            Vec::new()
        })
    }
    fn board_form(&mut self) -> Option<&mut Form> {
        match &mut self.extra.card {
            Some(Card::Board(form)) => Some(form),
            _ => None,
        }
    }
    /// The project of the open chat: its folder, its space over SSH and that computer.
    fn board_place(&self) -> (String, String, String) {
        match self.far_place() {
            Some((space, dir, name)) => (dir, space, name),
            None => {
                let home = self.home_of(&self.current().chat.cwd);
                (
                    home.to_string_lossy().into_owned(),
                    String::new(),
                    String::new(),
                )
            }
        }
    }
    fn board_entry(&self, id: u64) -> Option<&Value> {
        self.extra.board.all.iter().find(|v| number(v) == id)
    }
    fn board_tab(&self, v: &Value) -> Option<&Tab> {
        let begun = self
            .extra
            .board
            .tabs
            .iter()
            .find(|(id, _)| *id == number(v));
        let key = Some(word(v, "key")).filter(|key| !key.is_empty());
        self.tabs.iter().find(|t| {
            begun.is_some_and(|(_, tab)| *tab == t.id)
                || key.is_some() && self.chat_key(t).as_deref() == key
        })
    }
    /// The chat of an entry is known now.
    pub(crate) fn board_chat(&self, id: u64, key: String) -> Task<Msg> {
        self.board_change(id, move |v| v["key"] = json!(key))
    }
    pub(crate) fn read_sprint_board(
        &self,
        done: impl Fn(Result<Both, String>) -> Msg + Send + 'static,
    ) -> Task<Msg> {
        stored::edit(FILE, &self.extra.board.all, |_| Vec::new(), done)
    }
    /// Pending "Yapılacak" items for the current project (local or SSH), used by Autonomous Sprint (#3).
    pub(crate) fn board_todo_items(&self) -> Vec<(u64, String)> {
        let (dir, space_, _) = self.board_place();
        self.extra
            .board
            .all
            .iter()
            .filter(|v| {
                state(v) == 0
                    && word(v, "space") == space_
                    && (!space_.is_empty() || word(v, "dir") == dir)
            })
            .map(|v| (number(v), word(v, "text").to_owned()))
            .collect()
    }
    pub(crate) fn board_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open => {
                self.close_popup();
                let own = self.current().chat.connection;
                let agy = Connection::LocalAcp(huddlemux_core::connection::Profile::Antigravity);
                self.extra.card = Some(Card::Board(Form {
                    typed: String::new(),
                    connection: if own.subscription() || own == agy {
                        own
                    } else {
                        Connection::Codex
                    },
                    every: false,
                    wrong: None,
                }));
                let look = self.board_edit(|_| Vec::new());
                Task::batch([look, operation::focus(FIELD)])
            }
            Act::Typed(typed) => {
                if let Some(form) = self.board_form() {
                    (form.typed, form.wrong) = (typed, None)
                }
                Task::none()
            }
            Act::To(conn) => {
                if let Some(form) = self.board_form() {
                    form.connection = conn
                }
                Task::none()
            }
            Act::Every(every) => {
                if let Some(form) = self.board_form() {
                    form.every = every
                }
                Task::none()
            }
            Act::Add => self.board_add(),
            Act::Start(id) => self.board_start(id),
            Act::Move(id, to) => {
                let now = time::now();
                self.board_change(id, move |v| {
                    (v["state"], v["moved"]) = (json!(to), json!(now))
                })
            }
            Act::Drop(id) => stored::edit(
                FILE,
                &self.extra.board.all,
                move |all| stored::take_out(all, id),
                |read| Act::Dropped(read).into(),
            ),
            Act::Dropped(Ok((all, mut gone))) => {
                self.extra.board.all = all;
                let Some(gone) = gone.pop() else {
                    return Task::none();
                };
                let toast = Toast::new("İş panodan silindi.");
                self.toast(toast.action("Geri al", Act::Bring(gone).into()))
            }
            Act::Dropped(Err(why)) => self.board_act(Act::Read(Err(why))),
            Act::Bring(gone) => self.board_edit(move |all| {
                stored::put_back(all, &gone);
                Vec::new()
            }),
            Act::Go(id) => self.board_go(id),
            Act::Read(Ok((all, _))) => {
                self.extra.board.all = all;
                Task::none()
            }
            Act::Read(Err(why)) => match self.board_form() {
                Some(form) => {
                    form.wrong = Some(why);
                    Task::none()
                }
                None => self.toast(Toast::error(why)),
            },
        }
    }
    fn board_add(&mut self) -> Task<Msg> {
        let (dir, space, computer) = self.board_place();
        let open = self.extra.board.all.iter().filter(|v| state(v) < 2).count();
        let Some(form) = self.board_form() else {
            return Task::none();
        };
        let words = form.typed.trim().to_owned();
        if words.is_empty() {
            return Task::none();
        }
        if open >= KEPT {
            form.wrong = Some(format!("Panoda en çok {KEPT} açık iş durur."));
            return Task::none();
        }
        form.typed.clear();
        let now = time::now();
        let kept = self.board_edit(move |all| {
            all.push(json!({
                "id":stored::number(all),"text":words,"state":0,"dir":dir,"space":space,
                "computer":computer,"key":"","moved":now
            }));
            Vec::new()
        });
        Task::batch([kept, operation::focus(FIELD)])
    }
    fn board_start(&mut self, id: u64) -> Task<Msg> {
        let Some(v) = self.board_entry(id).cloned() else {
            return Task::none();
        };
        let Some(conn) = self.board_form().map(|form| form.connection) else {
            return Task::none();
        };
        let space = Some(word(&v, "space")).filter(|s| !s.is_empty());
        if space.is_some_and(|space| !self.far_open().iter().any(|open| open == space)) {
            let name = word(&v, "computer");
            let words = format!("Önce {name} bilgisayarına bağlan ve yazmayı aç.");
            return self.toast(Toast::error(words));
        }
        // A chat of this computer has no place in a window that works on another one.
        if space.is_none() && self.is_far() {
            let words = "Bu iş bu bilgisayarda. Onu yerel pencerede başlat.";
            return self.toast(Toast::error(words));
        }
        let text = word(&v, "text").to_owned();
        let title = cut(&text, 40);
        match self.begins((word(&v, "dir"), space), conn, text) {
            Err(why) => self.toast(Toast::error(format!("“{title}” başlatılamadı. {why}"))),
            Ok((tab, sent)) => {
                let kept = self.board_begun(id, tab);
                let toast = Toast::new(format!("“{title}” başladı."));
                Task::batch([sent, kept, self.toast(toast)])
            }
        }
    }
    /// An entry is done in this chat from now on, and no longer in that of an earlier try.
    pub(crate) fn board_begun(&mut self, id: u64, tab: u64) -> Task<Msg> {
        self.extra.board.tabs.retain(|(entry, _)| *entry != id);
        self.extra.board.tabs.push((id, tab));
        self.job(Of::Board, id, tab);
        let now = time::now();
        self.board_change(id, move |v| {
            (v["state"], v["moved"], v["key"]) = (json!(1), json!(now), json!(""))
        })
    }
    /// Whether an entry still stands on the board and nobody has begun it.
    pub(crate) fn board_waits(&self, id: u64) -> bool {
        self.board_entry(id).is_some_and(|v| state(v) == 0)
    }
    fn board_go(&mut self, id: u64) -> Task<Msg> {
        let Some(v) = self.board_entry(id) else {
            return Task::none();
        };
        let open = self.board_tab(v).map(|t| Msg::Focus(t.id));
        match open.or_else(|| self.opens_key(word(v, "key"))) {
            Some(open) => {
                self.extra.card = None;
                self.update(open)
            }
            None => {
                let words = match word(v, "computer") {
                    "" => "Bu işin sohbeti listede yok.".to_owned(),
                    name => format!("Önce {name} bilgisayarına bağlan."),
                };
                self.toast(Toast::error(words))
            }
        }
    }
    /// What the chat of an entry does now.
    fn board_news(&self, v: &Value, c: Ink) -> Option<(&'static str, Color)> {
        let t = self.board_tab(v)?;
        Some(match () {
            _ if t.awaits_user() => ("Senden yanıt bekliyor", c.gold),
            _ if t.busy => ("Çalışıyor", c.copper),
            _ if t.cancelled => ("Durduruldu", c.muted),
            _ if crate::jobs::failed(t).is_some() => ("Hata oldu", c.red),
            _ => ("Yanıt hazır", c.success),
        })
    }
    fn board_row<'a>(&'a self, v: &'a Value, every: bool, c: Ink) -> El<'a> {
        let (id, state) = (number(v), state(v));
        let place = word(v, "dir").trim_end_matches(['/', '\\']);
        let place = place.rsplit(['/', '\\']).next().unwrap_or(place);
        let place = match word(v, "computer") {
            "" => place.to_owned(),
            name => format!("{place} · {name}"),
        };
        let news = (state == 1).then(|| self.board_news(v, c)).flatten();
        let news = news.map(|(words, tone)| {
            row![lamp(tone), small(words, c.muted)]
                .spacing(6)
                .align_y(Center)
        });
        let button = |words, act: Act| press_small(words, Look::Outline, Some(act.into()));
        let chat = (state > 0).then(|| button("Sohbet", Act::Go(id)));
        let next = match state {
            0 => button("Başlat", Act::Start(id)),
            1 => button("Bitti", Act::Move(id, 2)),
            _ => button("Geri al", Act::Move(id, 0)),
        };
        let bar = row![
            next,
            chat,
            space().width(Fill),
            tool("close", "Sil", Act::Drop(id).into(), c)
        ];
        let words = crate::lang::own(word(v, "text"))
            .size(13.5)
            .color(c.fg)
            .width(Fill);
        let face = column![
            words,
            every.then(|| small(place, c.muted)),
            news,
            bar.spacing(6).align_y(Center)
        ];
        container(face.spacing(8))
            .padding([9, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 10.))
            .into()
    }
    pub(crate) fn board_card<'a>(&'a self, form: &'a Form, c: Ink) -> El<'a> {
        let (dir, space_, _) = self.board_place();
        let own = |v: &&Value| {
            form.every
                || word(v, "space") == space_ && (!space_.is_empty() || word(v, "dir") == dir)
        };
        let shown: Vec<_> = self.extra.board.all.iter().filter(own).collect();
        let columns = NAMES.iter().enumerate().map(|(i, name)| {
            let mut all: Vec<_> = shown.iter().filter(|v| state(v) == i).copied().collect();
            if i > 0 {
                all.sort_by_key(|v| std::cmp::Reverse(v["moved"].as_i64()))
            }
            let head = row![
                text(*name)
                    .size(13.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg),
                small(all.len().to_string(), c.muted)
            ];
            let none = all.is_empty().then(|| small("Boş", c.muted));
            let rows = all.into_iter().map(|v| self.board_row(v, form.every, c));
            column![
                head.spacing(8).align_y(Center),
                none,
                Column::with_children(rows).spacing(8)
            ]
            .spacing(8)
            .width(Fill)
            .into()
        });
        let columns: El<'_> = match self.width >= 760. {
            true => iced::widget::Row::with_children(columns).spacing(14).into(),
            false => Column::with_children(columns).spacing(18).into(),
        };
        let add = (!form.typed.trim().is_empty()).then(|| Act::Add.into());
        let new = field(
            "Yapılacak iş, örneğin: faturanın toplamını düzelt",
            &form.typed,
        )
        .id(FIELD)
        .on_input(|s| Act::Typed(s).into())
        .on_submit(Act::Add.into());
        let agy = Connection::LocalAcp(huddlemux_core::connection::Profile::Antigravity);
        let whom = [Connection::Codex, Connection::Claude, agy];
        let whom = whom.into_iter().map(|conn| {
            let chosen = conn == form.connection;
            (short_name(conn), chosen, Act::To(conn).into())
        });
        let scope = [
            ("Bu proje", !form.every, Act::Every(false).into()),
            ("Bütün projeler", form.every, Act::Every(true).into()),
        ];
        let tools = row![
            segmented(scope, c),
            space().width(Fill),
            small("Başlatınca", c.muted),
            segmented(whom, c)
        ];
        let wrong = form.wrong.as_ref();
        self.dialog(
            Dialog {
                sign: glyph("columns", c.fg, 18.),
                title: TITLE.into(),
                body: column![
                    row![new, press("Ekle", Look::Primary, add)]
                        .spacing(8)
                        .align_y(Center),
                    tools.spacing(8).align_y(Center),
                    wrong.map(|why| notice("warn", c.gold, why.as_str(), c)),
                    columns
                ],
                bar: row![
                    press(
                        crate::suite::DialogKind::Sprint.title(),
                        Look::Outline,
                        Some(crate::suite::Act::Open(crate::suite::DialogKind::Sprint).into())
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 980.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Window, answers};

    fn send(a: &mut App, act: Act) {
        let task = a.update(act.into());
        for msg in answers(task) {
            if matches!(msg, Msg::Extra(_)) {
                let _ = a.update(msg);
            }
        }
    }
    fn sees(a: &App, words: &str) -> bool {
        Window::new().texts(a).iter().any(|t| t.contains(words))
    }
    #[test]
    fn a_job_goes_over_the_board_here_and_over_ssh() {
        for far in [false, true] {
            let mut a = App::new().0;
            a.tab().chat.cwd = std::env::temp_dir();
            if far {
                a.ssh_saved();
                a.far("Ofis", std::env::temp_dir())
            }
            send(&mut a, Act::Open);
            send(&mut a, Act::Typed("Toplamı düzelt".into()));
            send(&mut a, Act::Add);
            send(&mut a, Act::To(Connection::Claude));
            assert!(sees(&a, "Toplamı düzelt"));
            let id = number(&a.extra.board.all[0]);
            let open = a.current().id;
            send(&mut a, Act::Start(id));
            assert_eq!(state(&a.extra.board.all[0]), 1);
            assert_eq!(a.current().id, open, "the open chat stays");
            assert!(sees(&a, "Çalışıyor"));
            let new = a.tabs.last_mut().unwrap();
            assert!(new.busy && new.ssh.is_some() == far);
            assert_eq!(new.docs[0].raw, "Toplamı düzelt");
            // The chat has a name of its own now, so that the board finds it tomorrow too.
            (new.chat.id, new.busy) = (Some("s7".into()), false);
            let new = new.id;
            for msg in answers(a.jobs_follow()) {
                let _ = a.update(msg);
            }
            assert!(word(&a.extra.board.all[0], "key").ends_with("s7"));
            assert!(a.extra.jobs.is_empty() && sees(&a, "Yanıt hazır"));
            send(&mut a, Act::Move(id, 2));
            assert_eq!(state(&a.extra.board.all[0]), 2);
            send(&mut a, Act::Go(id));
            assert!(a.extra.card.is_none() && a.current().id == new);
            a.extra
                .board
                .all
                .push(json!({"id":1,"text":"Öteki","state":0}));
            let all = a.extra.board.all.clone();
            send(&mut a, Act::Drop(id));
            assert_eq!(a.extra.board.all, all[1..]);
            for msg in answers(a.update(Msg::ToastAction)) {
                let _ = a.update(msg);
            }
            assert_eq!(a.extra.board.all, all, "back at its place");
        }
    }
    #[test]
    fn a_job_of_another_project_stands_only_under_all() {
        let mut a = App::new().0;
        a.tab().chat.cwd = std::env::temp_dir();
        send(&mut a, Act::Open);
        a.extra.board.all = vec![json!({"id":1,"text":"Uzak iş","state":0,"dir":"/srv/x",
            "space":"x#y","computer":"Ofis","moved":1})];
        assert!(!sees(&a, "Uzak iş"));
        send(&mut a, Act::Every(true));
        assert!(sees(&a, "Uzak iş") && sees(&a, "x · Ofis"));
        let tabs = a.tabs.len();
        send(&mut a, Act::Start(1));
        assert!(a.tabs.len() == tabs && a.toast.is_some(), "not connected")
    }
    #[test]
    fn old_jobs_that_are_done_go() {
        let one = |id: usize| json!({"id":id,"state":2,"moved":id});
        let mut all: Vec<_> = (1..=DONE + 5).map(one).collect();
        all.push(json!({"id":900,"state":0}));
        trim(&mut all);
        assert_eq!((all.len(), number(&all[0])), (DONE + 1, 6))
    }
}
