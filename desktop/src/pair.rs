//! A second chat in the panel beside the open one: to read along, to write to, and to
//! change places with. The same question can go to two assistants that way.
use crate::{
    app::{App, Doc, Msg, Tab},
    composer::tint,
    fit,
    follow::Action as Queue,
    kit::{Look, bare_field, mark, press, scroll},
    layer::focusable,
    navigation::{small_tool, tool},
    open::Open,
    panel,
    prose::{Page, Place},
    sidebar::act::Which,
    ssh::entered::LATER,
    story::{Kind, bubble, first_block},
    theme::{Ink, control, surface, weight},
    toast::Toast,
    view::{El, cut, line, short_name, small, to_name},
};
use huddlemux_core::{chat::Chat, connection::Connection, mode::Mode, model::Provider};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{Column, button, column, container, row, text_editor::Content},
};
use std::time::{Duration, Instant};

#[cfg(test)]
mod tests;

pub(crate) const TITLE: &str = "Yanda aç";
/// So many messages are drawn. The rest is in the chat itself.
const SHOWN: usize = 40;
/// So long a chat of another computer may take to open.
const PATIENCE: Duration = Duration::from_secs(20);

/// The chat in the panel, and the one that was open last: they may change places.
#[derive(Default)]
pub struct Pair {
    other: Option<u64>,
    main: Option<u64>,
    words: String,
    /// The chat that stays open while this session is fetched from another computer.
    awaits: Option<(u64, String, Instant)>,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// Puts this chat of the list into the panel.
    Open(Which),
    /// The same for one of another computer: what opens it, and its session.
    Far(Box<Msg>, String),
    Choose(u64),
    /// Back to the list of open chats.
    Another,
    /// Both change places.
    Swap,
    Text(String),
    Send,
    Code(usize, usize),
    Link(Open),
    /// The question goes to another assistant too.
    Ask,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Pair(act)
    }
}

impl App {
    /// The other chats of the same computer.
    fn others(&self) -> impl Iterator<Item = &Tab> {
        let open = self.current();
        let there = self.tabs.iter().filter(|t| t.id != open.id);
        there.filter(|t| self.neighbours(open, t))
    }
    /// Those with something to read.
    fn pairs(&self) -> impl Iterator<Item = &Tab> {
        self.others()
            .filter(|t| !t.docs.is_empty() || t.busy || t.loading)
    }
    pub(crate) fn can_pair(&self) -> bool {
        self.other().is_some() || self.pairs().next().is_some()
    }
    pub(crate) fn other(&self) -> Option<&Tab> {
        let id = self.pair.other?;
        self.others().find(|t| t.id == id)
    }
    /// After every message: the chat in the panel was closed, or it was opened.
    pub(crate) fn pair_follows(&mut self) -> Task<Msg> {
        if self.behind {
            return Task::none();
        }
        if let Some((was, session, since)) = &self.pair.awaits {
            let (was, t) = (*was, self.current());
            let there = t.id != was && t.chat.id.as_ref() == Some(session);
            if there || since.elapsed() > PATIENCE {
                self.pair.awaits = None;
                if there && self.tabs.iter().any(|t| t.id == was) {
                    let id = self.current().id;
                    let back = self.update(Msg::Focus(was));
                    return Task::batch([back, self.pair_with(id)]);
                }
            }
        }
        let now = self.current().id;
        let before = self.pair.main.replace(now).filter(|id| *id != now);
        if self.pair.other == Some(now) {
            self.pair.other = before
        }
        if self.pair.other.is_some() && self.other().is_none() {
            self.pair.other = None
        }
        if self.panel_shows(panel::Tab::Pair)
            && let Some(id) = self.pair.other
            && let Some(t) = self.tabs.iter_mut().find(|t| t.id == id)
        {
            // It is being read.
            (t.unread, t.fresh) = (false, false)
        }
        Task::none()
    }
    pub(crate) fn pair_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open(which) => return self.pair_opens(which),
            Act::Far(open, session) => {
                self.close_popup();
                self.pair.awaits = Some((self.current().id, session, Instant::now()));
                return self.update(*open);
            }
            Act::Choose(id) => return self.pair_with(id),
            Act::Another => self.pair.other = None,
            Act::Swap => {
                if let Some(id) = self.pair.other {
                    return self.update(Msg::Focus(id));
                }
            }
            Act::Text(words) => self.pair.words = words,
            Act::Send => {
                let words = self.pair.words.trim().to_owned();
                let Some(id) = self.other().map(|t| t.id).filter(|_| !words.is_empty()) else {
                    return Task::none();
                };
                let (went, task) = self.send_in(id, &words);
                if went {
                    self.pair.words.clear()
                }
                return task;
            }
            Act::Code(i, j) => {
                let code = self.other().and_then(|t| t.docs.get(i)?.code(j));
                let code = code.map(|(_, code)| code.to_owned());
                return code.map_or(Task::none(), |code| self.update(Msg::CopyText(code)));
            }
            Act::Link(what) => {
                // The name of a file means one in the project of that chat.
                let web = matches!(&what, Open::Link(url) if url.contains("://") && !url.starts_with("file://"));
                let swap = match web {
                    true => Task::none(),
                    false => self.pair_act(Act::Swap),
                };
                return Task::batch([swap, self.update(what.into())]);
            }
            Act::Ask => return self.ask_both(),
        }
        Task::none()
    }
    fn pair_with(&mut self, id: u64) -> Task<Msg> {
        if id == self.current().id {
            let words = "Bu sohbet zaten açık. Yanına başka bir sohbet seç.";
            return self.toast(Toast::new(words));
        }
        self.pair.other = Some(id);
        self.pair.main = Some(self.current().id);
        self.update(panel::Act::Show(panel::Tab::Pair).into())
    }
    fn pair_opens(&mut self, which: Which) -> Task<Msg> {
        self.close_popup();
        if let Some(id) = which.tab {
            return self.pair_with(id);
        }
        let Some(i) = which.row else {
            return Task::none();
        };
        let was = self.current().id;
        let opened = self.update(Msg::Open(i));
        let id = self.current().id;
        // It has a window of its own, or it took the place of an empty chat.
        if id == was || !self.tabs.iter().any(|t| t.id == was) {
            return opened;
        }
        let back = self.update(Msg::Focus(was));
        Task::batch([opened, back, self.pair_with(id)])
    }
    /// Sends a message in a chat that is not the open one, as if it had been written there.
    /// False when it did not go out; the chat says why.
    fn send_in(&mut self, id: u64, words: &str) -> (bool, Task<Msg>) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return (false, Task::none());
        };
        let open = std::mem::replace(&mut self.active, i);
        self.behind = true;
        let mut went = false;
        let task = self.keeping_box(|app| {
            // It would ask for the same message again after it has gone.
            if app.current().error == LATER {
                app.tab().error.clear()
            }
            if app.sends_soon() {
                // An Enter waits only for words in the box of its chat. These stay here.
                app.tab().error = LATER.into();
                return Task::none();
            }
            let before = app.current().followups.pending.is_some();
            app.tab().draft = Content::with_text(words);
            let task = app.update(Msg::Send);
            // What went out, or waits for its turn, is no longer in the box. A message that
            // was on its way before says nothing about this one.
            let t = app.current();
            let adds = matches!(t.followups.pending, Some(Queue::Add | Queue::AddLive));
            went = t.draft.text().trim().is_empty() || adds && !before;
            if adds && !before {
                app.tab().followups.beside = true
            }
            task
        });
        self.active = open;
        self.behind = false;
        (went, task)
    }
    /// The first message of a new chat behind the open one. What does not go out stays in its
    /// box.
    fn send_first(
        &mut self,
        id: u64,
        words: &str,
        pictures: Vec<crate::pictures::Shot>,
    ) -> (bool, Task<Msg>) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return (false, Task::none());
        };
        let open = std::mem::replace(&mut self.active, i);
        self.behind = true;
        let t = self.tab();
        t.draft = Content::with_text(words);
        t.pictures = pictures;
        let task = self.update(Msg::Send);
        let t = self.current();
        // Files are on their way, or a copy of the project is being made for it.
        let went = t.turn > 0 || t.brings() || t.makes();
        self.active = open;
        self.behind = false;
        (went, task)
    }
    /// Who else could answer: the other one of the two, or whoever is installed.
    pub(crate) fn rival(&self) -> Connection {
        use huddlemux_core::connection::Profile::*;
        let own = self.current().chat.connection;
        let acp = [Antigravity, OpenCode, Copilot].map(Connection::LocalAcp);
        let all = [Connection::Claude, Connection::Codex].into_iter();
        let mut all = all.chain(acp).filter(|c| *c != own);
        let usual = match own {
            Connection::Claude => Connection::Codex,
            _ => Connection::Claude,
        };
        let there = self.current().ssh.is_some();
        all.find(|c| match there {
            true => self.ssh_installed(*c),
            false => self.diagnostics.installed(*c),
        })
        .unwrap_or(usual)
    }
    pub(crate) fn rival_title(&self) -> String {
        let to = self.rival();
        let to = to_name(to);
        match to.ends_with('a') {
            true => format!("Aynı soruyu {to} da sor"),
            false => format!("Aynı soruyu {to} de sor"),
        }
    }
    /// Why the question cannot go to another assistant.
    pub(crate) fn no_rival(&self) -> Option<&'static str> {
        let t = self.current();
        let far = t.ssh.is_some();
        Some(if far && !self.ssh_link().is_some_and(|l| l.write) {
            "Önce mesaj kutusunun üstünden yazmayı aç"
        } else if far && !self.ssh_installed(self.rival()) {
            "Uzak bilgisayarda başka asistan kurulu değil"
        } else if !far && t.chat.cwd.as_os_str().is_empty() {
            "Önce klasör aç"
        } else if t.draft.text().trim().is_empty() && !t.docs.iter().any(|d| d.user) {
            "Önce sorunu yaz"
        } else {
            return None;
        })
    }
    /// The question for both, and whether this chat has it still to get.
    fn for_both(&self) -> (String, Vec<crate::pictures::Shot>, bool) {
        let t = self.current();
        let draft = t.draft.text().trim().to_owned();
        let last = t.docs.iter().rev().find(|d| d.user);
        match last.filter(|_| draft.is_empty()) {
            Some(d) => (d.raw.clone(), crate::pictures::again(&d.pictures), false),
            None => (draft, crate::pictures::again(&t.pictures), true),
        }
    }
    fn rival_chat(&self, to: Connection) -> Chat {
        let mut chat = self.fresh_chat(to, self.current().chat.cwd.clone());
        if matches!(to, Connection::Claude | Connection::Codex) {
            // Two of them work in one folder, so this one asks before it changes a file.
            chat.mode = Mode::Ask
        }
        chat
    }
    /// What stands in the box goes to both. With an empty box it is the last question, which
    /// this chat has had already.
    fn ask_both(&mut self) -> Task<Msg> {
        self.close_popup();
        self.menu = None;
        if let Some(why) = self.no_rival() {
            return self.toast(Toast::error(format!("{why}.")));
        }
        let to = self.rival();
        let (words, pictures, new) = self.for_both();
        let mut tasks = Vec::new();
        if new && self.asks_before() {
            return Task::none();
        }
        if new {
            tasks.push(self.update(Msg::Send));
            if !self.current().draft.text().trim().is_empty() {
                // It stays in the box, and the chat says why.
                return Task::batch(tasks);
            }
        }
        let id = match self.current().ssh.as_ref().map(|s| s.space.clone()) {
            Some(space) => {
                let id = self.far_chat(&space, to);
                self.far_names();
                if let Some(t) = self.tabs.iter_mut().find(|t| {
                    t.id == id
                        && t.governed()
                        && huddlemux_core::mode::offered(to).contains(&Mode::Ask)
                }) {
                    // As here, this one asks before it changes a file.
                    t.rights.mode = Mode::Ask
                }
                id
            }
            None => {
                let chat = self.rival_chat(to);
                let title = cut(words.lines().next().unwrap_or(""), 60);
                self.serial += 1;
                self.tabs.push(Tab::new(self.serial, chat, title));
                self.serial
            }
        };
        let (went, sent) = self.send_first(id, &words, pictures);
        tasks.push(sent);
        self.arrange();
        if !went {
            let why = self.tabs.iter().find(|t| t.id == id);
            let why = why.map_or(String::new(), |t| t.error.clone());
            tasks.push(self.update(Msg::Focus(id)));
            let words = format!("{} soruyu alamadı. {why}", short_name(to));
            tasks.push(self.toast(Toast::error(words.trim().to_owned())));
            return Task::batch(tasks);
        }
        tasks.push(self.pair_with(id));
        Task::batch(tasks)
    }

    /// What the panel shows.
    pub(crate) fn pair_tab(&self, width: f32, c: Ink) -> El<'_> {
        match self.other() {
            Some(t) => self.pair_page(t, width, c),
            None => self.pair_list(c),
        }
    }
    fn pair_list(&self, c: Ink) -> El<'_> {
        let mut rows = Column::new().spacing(2);
        for t in self.pairs() {
            let msg = Msg::from(Act::Choose(t.id));
            let sign = mark(t.chat.connection.provider(), 15., c);
            let name = fit::own(&t.title).size(13.5).width(Fill);
            let state = t.standing(c).map(|s| small(s.words, s.tone));
            let face = row![sign, name, state].spacing(9).align_y(Center);
            let face = button(face)
                .width(Fill)
                .padding([8, 10])
                .style(|t, s| control(t, s, false))
                .on_press(msg.clone());
            rows = rows.push(focusable(face.into(), msg))
        }
        let words = "Yanda duracak sohbeti seç. Listede olmayan bir sohbet için soldaki listede sağ tıkla ve “Yanda aç” de.";
        let page = column![small(words, c.muted), rows].spacing(12);
        scroll(container(page).padding(16)).height(Fill).into()
    }
    fn pair_page<'a>(&'a self, t: &'a Tab, width: f32, c: Ink) -> El<'a> {
        let conn = t.chat.connection;
        let state = t.standing(c).map(|s| small(s.words, s.tone));
        let name = fit::own(&t.title).size(13.5).font(weight(Weight::Medium));
        let head = row![
            mark(conn.provider(), 15., c),
            name.width(Fill),
            state,
            small_tool(
                "columns",
                crate::compare::TITLE,
                crate::compare::Act::Open.into(),
                false,
                c
            ),
            small_tool("swap", "Yer değiştir", Act::Swap.into(), false, c),
            small_tool("list", "Başka sohbet seç", Act::Another.into(), false, c),
        ];
        let head = container(head.spacing(8).align_y(Center)).padding([7, 14]);
        let room = (width - 36.).max(1.);
        let first = t.docs.len().saturating_sub(SHOWN);
        let mut page = Column::new().spacing(18).width(Fill);
        if first > 0 {
            let words = format!("Önceki {first} mesaj sohbetin kendisinde");
            page = page.push(small(words, c.muted))
        }
        for (i, d) in t.docs.iter().enumerate().skip(first) {
            page = page.push(self.pair_doc((conn.provider(), i), d, room, c))
        }
        if t.docs.is_empty() {
            let words = match t.loading {
                true => "Yükleniyor…",
                false => "Bu sohbet henüz boş.",
            };
            page = page.push(small(words, c.muted))
        }
        let page = container(page).padding([14, 18]);
        // A link is one of that chat, not of the open one.
        let page = El::from(page).map(|msg| match msg {
            Msg::Editor(what) => Act::Link(what).into(),
            msg => msg,
        });
        let list = scroll(page).anchor_bottom().height(Fill);
        column![head, line(c), list, line(c), self.pair_foot(t, c)].into()
    }
    fn pair_foot<'a>(&'a self, t: &'a Tab, c: Ink) -> El<'a> {
        let there = |words: String, tone| {
            let go = press("Bu sohbete geç", Look::Outline, Some(Act::Swap.into()));
            row![container(small(words, tone)).width(Fill), go]
                .spacing(10)
                .align_y(Center)
        };
        let foot: El = if t.awaits_user() {
            there("Senden yanıt bekliyor".into(), c.gold).into()
        } else {
            let wrong = (!t.error.is_empty()).then(|| there(t.error.clone(), c.red));
            let hint = match t.busy {
                true => "Yanıt bitince gönderilir…".to_owned(),
                false => format!("{} yaz…", to_name(t.chat.connection)),
            };
            let field = bare_field(&hint, &self.pair.words)
                .padding([8, 4])
                .on_input(|s| Act::Text(s).into())
                .on_submit(Act::Send.into());
            let send = tool("up", "Gönder (Enter)", Act::Send.into(), c);
            let bar = container(row![field, send].spacing(6).align_y(Center))
                .padding(Padding::from([2, 6]).left(10))
                .style(move |_| surface(c.sunken, c.edge, 12.));
            column![wrong, bar].spacing(8).into()
        };
        container(foot).padding([10, 14]).into()
    }
    /// A message as it is read, without the tools of the chat itself.
    fn pair_doc<'a>(
        &'a self,
        (tone, i): (Provider, usize),
        d: &'a Doc,
        room: f32,
        c: Ink,
    ) -> El<'a> {
        let font = self.prefs.font as f32;
        if d.recap {
            return small("Konuşmanın öncesi özetlendi", c.muted);
        }
        if d.user {
            let words = tint::words(&d.raw, font, c.provider(tone), &[], c);
            return container(bubble(words, room, c)).align_right(Fill).into();
        }
        let mut page = Column::new().spacing(10).width(Fill);
        if let Some(a) = &d.attempt {
            let steps = (!a.steps.is_empty()).then(|| format!("{} adım", a.steps.len()));
            let words = match (steps, a.end.is_none()) {
                (Some(steps), true) => Some(format!("Çalışıyor, {steps}")),
                (None, true) => Some("Çalışıyor…".into()),
                (steps, false) => steps,
            };
            page = page.push(words.map(|words| small(words, c.muted)))
        }
        let said = |p: &&crate::story::Piece| {
            matches!(p.kind, Kind::Answer | Kind::Remark | Kind::Proposal)
        };
        for (n, piece) in d.pieces.iter().enumerate().filter(|(_, p)| said(p)) {
            let ink = match piece.kind {
                Kind::Remark => c.quiet(),
                _ => c,
            };
            let words = Page::new(ink, font, room, Place::Pair(i), d);
            page = page.push(words.begin(first_block(n)).view(piece.items(&d.raw)))
        }
        let failed = d.attempt.as_ref().is_some_and(|a| a.failure.is_some());
        page.push(failed.then(|| small("Yanıt tamamlanamadı", c.red)))
            .into()
    }
}
