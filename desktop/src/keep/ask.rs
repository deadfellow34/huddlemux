//! Asks before something that runs would be stopped: when a chat that works is
//! closed, and when Ortak ends while anything goes on.
use super::Event;
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, Tab},
    dialog::Dialog,
    fit::fit,
    git::Call,
    kit::{Look, mark, press},
    palette::Move,
    sidebar::act::{Act, Which},
    theme::{Ink, surface},
    turn::Attempt,
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Rectangle, Task,
    advanced::widget::{
        Id, Operation, operate,
        operation::{Outcome, focusable},
    },
    widget::{Column, column, container, operation, row},
};
use std::time::{Duration, Instant};

const WIDTH: f32 = 460.;
/// Chats that are named. The others are only counted.
const NAMED: usize = 4;
/// The second half of a double click finds the question where it was meant for
/// something else. Nobody has read it by then.
const GLANCE: Duration = Duration::from_millis(400);
/// The cross ends Ortak when it is used again, but not by a double click or by
/// a key that is held down: it repeats itself after a while, and then often.
const SAME: Duration = Duration::from_secs(1);
const HELD: Duration = Duration::from_millis(200);

/// What the user wants to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Wish {
    Close(u64),
    /// Closes the chat and puts it into the archive.
    PutAway(u64),
    Quit,
}
impl Wish {
    pub fn chat(self) -> Option<u64> {
        match self {
            Self::Close(id) | Self::PutAway(id) => Some(id),
            Self::Quit => None,
        }
    }
    fn msg(self) -> Msg {
        match self {
            Self::Close(id) => Msg::Close(id),
            Self::PutAway(id) => {
                // The rows of the archive may have moved since the question.
                let (tab, row) = (Some(id), None);
                Act::PutAway(Which { tab, row }).into()
            }
            Self::Quit => Msg::Quit,
        }
    }
    /// The question, and the button that says what it does. `works`: something would stop.
    fn words(self, far: bool, works: bool) -> (&'static str, &'static str) {
        match self {
            Self::Close(_) if !works => ("Sohbet kapatılsın mı?", "Kapat"),
            Self::PutAway(_) if !works => ("Sohbet arşivlensin mi?", "Arşivle"),
            Self::Quit if far => ("Sunucu penceresi kapatılsın mı?", "Durdur ve kapat"),
            Self::Close(_) => ("Sohbet kapatılsın mı?", "Durdur ve kapat"),
            Self::PutAway(_) => ("Sohbet arşivlensin mi?", "Durdur ve arşivle"),
            Self::Quit => ("Huddlemux kapatılsın mı?", "Durdur ve çık"),
        }
    }
}

const LATE: &str = "Mesajın kota yenilenince gönderilmeyecek.";
const FORGOTTEN: &str = "Sohbetleri geri getirme kapalı: göndermediğin yazılar silinir.";
/// What the main button of the question about the whole window does.
const STAYS: &str = "Tepside sürdürürsen yanıtlar sürer.";

/// Gives the keyboard to the first button, wherever it was before. One question
/// can take the place of another.
#[derive(Default)]
pub(super) struct First(bool);
impl<T> Operation<T> for First {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<T>)) {
        each(self)
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn focusable::Focusable) {
        if std::mem::replace(&mut self.0, true) {
            state.unfocus()
        } else {
            state.focus()
        }
    }
}
/// The keyboard stays with whoever had it behind the question. A field there has
/// not heard that the window came to the front meanwhile, so it gets it anew.
/// When nobody had it, the message box takes it.
#[derive(Default)]
pub(super) struct Again(bool);
impl<T: 'static> Operation<T> for Again {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation<T>)) {
        each(self)
    }
    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn focusable::Focusable) {
        if state.is_focused() {
            state.focus();
            self.0 = true
        }
    }
    fn finish(&self) -> Outcome<T> {
        if self.0 {
            return Outcome::None;
        }
        Outcome::Chain(Box::new(focusable::focus(Id::new("composer"))))
    }
}

impl Tab {
    /// Closing the chat would stop something.
    pub(crate) fn works(&self) -> bool {
        // What runs in a terminal over there does not end with this window.
        let ours = |s: &crate::ssh::Target| s.terminal.is_empty() && !s.lost;
        self.ssh.as_ref().is_none_or(ours) && {
            self.busy || self.helpers() > 0 || !self.chores().is_empty()
        }
    }
    /// It would stop with Huddlemux. Many answers of another computer go on without it.
    fn ends_with_us(&self) -> bool {
        self.works() && !self.ssh.as_ref().is_some_and(crate::ssh::Target::outlives)
    }
    /// Closing it would stop something, or a message would not go out.
    pub(crate) fn needs_a_yes(&self) -> bool {
        self.works() || self.sends_later()
    }
    /// Sub-agents that go on after the answer. Without a worker nobody is left
    /// who would run them, whatever an old turn says.
    pub(crate) fn helpers(&self) -> usize {
        let runs = self.ssh.is_some() || self.worker.is_some();
        let all = self.own_chain().filter(|a| runs && !self.shows_crew(a.id));
        let live = |a: &Attempt| a.agents.iter().filter(|r| r.bound()).count();
        all.map(live).sum()
    }
    /// The folder of the chat, and those of the sub-agents that work in another worktree.
    pub(crate) fn workplaces(&self) -> impl Iterator<Item = &std::path::Path> {
        let crew = self.own_chain().flat_map(|a| &a.agents);
        let crew = crew.filter(|r| r.status.live());
        let apart = crew.filter_map(|r| r.place.as_deref());
        std::iter::once(self.chat.cwd.as_path()).chain(apart)
    }
    /// The folders in which something works that a command of the chat has started.
    pub(crate) fn places_apart(&self) -> impl Iterator<Item = &std::path::Path> {
        let turns = self.own_chain().filter(|_| self.runs_apart());
        let apart = turns.flat_map(|a| &a.agents);
        let apart = apart.filter(|r| r.outside && r.status.live());
        apart.map(|r| r.place.as_deref().unwrap_or(&self.chat.cwd))
    }
    /// What goes on in the chat, in a few words.
    fn doing(&self, c: Ink) -> (String, Color) {
        let tone = c.provider(self.chat.connection.provider());
        if let Some(words) = self.due_words().filter(|_| !self.works()) {
            return (words, c.muted);
        }
        match (self.wants(), self.busy, self.helpers()) {
            (Some(want), ..) => (want.state().into(), c.gold),
            (None, false, 0) => (crate::chores::many(self.chores().len()), tone),
            (None, false, 1) => ("Alt ajan çalışıyor".into(), tone),
            (None, false, n) => (format!("{n} alt ajan çalışıyor"), tone),
            _ => ("Çalışıyor".into(), tone),
        }
    }
}

impl App {
    /// Tasks of this computer and of the others that end with Ortak.
    fn tasks_left(&self) -> usize {
        let far = self.ssh.links.values().filter(|l| !l.pipe.closed());
        self.list.active + far.map(|l| l.list.active).sum::<usize>()
    }
    /// Work would stop with Ortak, half done.
    pub(super) fn runs(&self) -> bool {
        self.tabs.iter().any(Tab::ends_with_us)
            || self.tasks_left() > 0
            || self.git_work().next().is_some()
            || self.puts_back()
            || self.consoles_busy() > 0
            || self.versions.runs_here().is_some()
    }
    /// Something would stop with Ortak, or a message would not go out.
    pub(super) fn holds(&self) -> bool {
        let lost = (self.renewal_wanted() || self.keep.leaves) && self.loses_text();
        self.runs() || self.remote.hosted() || self.owes() || lost
    }
    /// Keep retrying failed saves, but do not promise recovery until one succeeds.
    fn drafts_kept(&self) -> bool {
        self.saves() && self.keep.trouble.is_empty()
    }
    /// Something was written that the next start would not bring back. Whoever ends the program
    /// knows that, but an update ends it as well.
    fn loses_text(&self) -> bool {
        let written = |t: &Tab| {
            !t.draft.text().trim().is_empty()
                || t.laden()
                || t.held.is_some()
                || !t.followups.queue.rows().is_empty()
        };
        !self.drafts_kept()
            && (self.tabs.iter().any(written)
                || self.keep.shelf.iter().any(|entry| !entry.words.is_empty()))
    }
    /// The setup of another version wants this window to end. It asks again while the question
    /// is open, and that is no yes: only the user can give one.
    pub(crate) fn setup_asks(&mut self) -> Task<Msg> {
        self.keep.leaves = true;
        if self.keep.wish == Some(Wish::Quit) {
            return self.come_forward();
        }
        self.update(Msg::Quit)
    }
    /// Whatever wanted the end has to ask again.
    fn stays_for_now(&mut self) {
        self.keep.leaves = false;
        self.renewal_waits()
    }
    /// An end for an update would have to ask first.
    pub(crate) fn asks_before_end(&self) -> bool {
        self.holds() || self.loses_text()
    }
    /// A message goes out by itself when its quota is renewed.
    fn owes(&self) -> bool {
        self.tabs.iter().any(Tab::sends_later)
    }
    pub(crate) fn asks_stop(&self) -> bool {
        self.keep.wish.is_some()
    }
    /// Messages that would stop something. None lets them through.
    pub(super) fn ask_first(&mut self, msg: &Msg) -> Option<Task<Msg>> {
        let wish = match msg {
            Msg::Quit => {
                // Nobody who asks twice is held up.
                let open = std::mem::take(&mut self.keep.wish);
                if open == Some(Wish::Quit) || !self.holds() {
                    return self.renewal_starts();
                }
                Wish::Quit
            }
            Msg::Close(0) => Wish::Close(self.current().id),
            Msg::Close(id) => Wish::Close(*id),
            Msg::Act(Act::PutAway(which)) if self.label_key(*which).is_some() => {
                Wish::PutAway(which.tab?)
            }
            _ => return None,
        };
        if let Some(id) = wish.chat() {
            let asks = self.tabs.iter().any(|t| t.id == id && t.needs_a_yes());
            if !asks || self.keep.sure == Some(id) {
                if matches!(wish, Wish::Close(_)) {
                    self.put_by(id)
                }
                return None;
            }
        }
        Some(self.ask(wish))
    }
    /// The window is to be closed.
    pub(super) fn leave(&mut self, now: Instant) -> Task<Msg> {
        let soon = |at: Option<Instant>, most| at.is_some_and(|at| now < at + most);
        let last = self.keep.crossed.replace(now);
        if self.asks_stop() && (soon(self.keep.asked, SAME) || soon(last, HELD)) {
            return Task::none();
        }
        // The question goes with it: this cross never meant the end.
        if self.stays(self.holds()) {
            return self.cross_stays();
        }
        self.update(Msg::Quit)
    }
    /// Nothing is stopped, and the window goes beside the clock.
    pub(super) fn stay(&mut self, now: Instant) -> Task<Msg> {
        if self.keep.asked.is_some_and(|at| now < at + GLANCE) {
            return Task::none();
        }
        self.put_away()
    }
    fn ask(&mut self, wish: Wish) -> Task<Msg> {
        self.keep.asked = Some(Instant::now());
        let recount = if wish == Wish::Quit {
            self.ssh_recount()
        } else {
            self.stays_for_now();
            Task::none()
        };
        self.keep.wish = Some(wish);
        self.hold_toast(true);
        // Someone who ends Ortak from the Dock has to see that it asks.
        let raise = match self.focused {
            true => Task::none(),
            false => self.come_forward(),
        };
        // The first button is the harmless one.
        Task::batch([recount, raise, operate(First::default())])
    }
    /// While the question is open the keys belong to it.
    pub(super) fn ask_route(&mut self, msg: &Msg) -> Option<Task<Msg>> {
        self.keep.wish?;
        Some(match msg {
            Msg::Shortcut(m) => match **m {
                Msg::Escape => self.answered(false),
                Msg::NextFocus(true) => operation::focus_previous(),
                Msg::NextFocus(false) => operation::focus_next(),
                _ => Task::none(),
            },
            Msg::TypeOn(_) | Msg::Dropped(_) | Msg::Navigate(_) | Msg::MenuEnter => Task::none(),
            Msg::Palette(Move::Step(_) | Move::Leap(_)) | Msg::Repo(Call::Next(_)) => Task::none(),
            Msg::Touched(crate::touched::Act::Next(_)) => Task::none(),
            // Whoever goes to another chat or answers one wants to stay.
            Msg::Alerted(_) | Msg::Noted(_) => {
                let _ = self.answered(false);
                return None;
            }
            _ => return None,
        })
    }
    /// Answers after a look at the question.
    #[cfg(any(test, feature = "visual-test"))]
    pub(crate) fn ask_answer(&mut self, yes: bool) {
        self.keep.asked = None;
        let _ = self.update(Event::Answer(yes).into());
    }
    /// The question has been there long enough to be read.
    #[cfg(test)]
    pub(crate) fn look_long(&mut self) {
        (self.keep.asked, self.keep.crossed) = (None, None)
    }
    #[cfg(test)]
    pub(crate) fn stay_immediately(&mut self) {
        // Layout and font loading can take longer than GLANCE on a busy host.
        let _ = self.stay(self.keep.asked.expect("open question"));
    }
    #[cfg(test)]
    pub(crate) fn stay_answer(&mut self) {
        self.keep.asked = None;
        let _ = self.update(Event::Stay.into());
    }
    /// A button of the question, or a click beside it.
    pub(super) fn clicked(&mut self, yes: bool, now: Instant) -> Task<Msg> {
        if self.keep.asked.is_some_and(|at| now < at + GLANCE) {
            return Task::none();
        }
        self.answered(yes)
    }
    pub(crate) fn answered(&mut self, yes: bool) -> Task<Msg> {
        let Some(wish) = self.keep.wish.take() else {
            return Task::none();
        };
        self.hold_toast(false);
        if !yes {
            self.stays_for_now();
            return operate(Again::default());
        }
        let Some(id) = wish.chat() else {
            self.keep.wish = Some(wish);
            return self.update(Msg::Quit);
        };
        let far = |t: &Tab| t.id == id && t.busy && t.ssh.is_some();
        if let Some(i) = self.tabs.iter().position(far) {
            // It is done when the other computer has stopped. The last wish counts.
            self.keep.ending.retain(|known| known.chat() != Some(id));
            self.keep.ending.push(wish);
            return self.stop_there(i);
        }
        self.go_through(wish)
    }
    fn go_through(&mut self, wish: Wish) -> Task<Msg> {
        self.keep.sure = wish.chat();
        let task = self.update(wish.msg());
        self.keep.sure = None;
        task
    }
    /// Ends the turn of a chat on another computer.
    pub(crate) fn stop_there(&mut self, tab: usize) -> Task<Msg> {
        // Only the chat in view can be stopped.
        let view = (self.active, self.page);
        (self.active, self.page) = (tab, Page::Chat);
        let task = self.ssh_route(&Msg::Cancel);
        (self.active, self.page) = view;
        task.unwrap_or_else(Task::none)
    }
    /// What was asked about may be over by now. Then nothing is lost, and the
    /// user gets what he wanted.
    pub(super) fn settle_wish(&mut self) -> Task<Msg> {
        let mut tasks = Vec::new();
        for wish in std::mem::take(&mut self.keep.ending) {
            match self.tabs.iter().find(|t| Some(t.id) == wish.chat()) {
                Some(t) if t.works() => self.keep.ending.push(wish),
                Some(_) => tasks.push(self.go_through(wish)),
                None => {}
            }
        }
        let Some(wish) = self.keep.wish else {
            return Task::batch(tasks);
        };
        let works = match wish.chat() {
            Some(id) => {
                let chat = self.tabs.iter().find(|t| t.id == id);
                chat.map(Tab::needs_a_yes)
            }
            None => Some(self.holds()),
        };
        match works {
            // A message that came meanwhile is still there afterwards.
            Some(true) => self.hold_toast(true),
            Some(false) => tasks.push(self.answered(true)),
            None => tasks.push(self.answered(false)),
        }
        Task::batch(tasks)
    }

    /// The question. It covers everything else.
    pub(crate) fn ask_view(&self, c: Ink) -> Option<El<'_>> {
        let wish = self.keep.wish?;
        let works = |id| self.tabs.iter().any(|t| t.id == id && t.works());
        let works = wish.chat().is_none_or(works);
        let (title, yes) = match wish.words(self.is_far(), works) {
            (title, _) if wish == Wish::Quit && !self.runs() => match self.remote.hosted() {
                true => (title, "Paylaşımı durdur ve çık"),
                false if self.is_far() => (title, "Kapat"),
                false => (title, "Çık"),
            },
            words => words,
        };
        let list = container(self.what_runs(wish, c).spacing(9))
            .padding([10, 12])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.edge, 8.));
        let words = match wish == Wish::Quit && crate::shell::HERE && self.runs() {
            true => format!("{STAYS} {}", self.what_happens(wish)),
            false => self.what_happens(wish),
        };
        let words = text(words)
            .size(13)
            .line_height(1.45)
            .color(c.muted)
            .width(Fill);
        let leave = Msg::from(Event::Answer(false));
        let stays = wish == Wish::Quit && crate::shell::HERE;
        // Where the answers can go on, that is what most people want.
        let bar = row![
            press("Vazgeç", Look::Outline, Some(leave.clone())),
            press(yes, Look::Danger, Some(Event::Answer(true).into())),
            stays.then(|| press("Tepside sürdür", Look::Primary, Some(Event::Stay.into())))
        ];
        let dialog = Dialog {
            sign: glyph("warn", c.fg, 18.),
            title: title.into(),
            body: column![list, words],
            bar,
            width: WIDTH,
            leave,
        };
        Some(self.dialog(dialog, c))
    }
    fn what_runs(&self, wish: Wish, c: Ink) -> Column<'_, Msg> {
        let mut list = Column::new();
        let stops = |t: &Tab| t.ends_with_us() || t.sends_later();
        let asked = |t: &&Tab| wish.chat().map_or_else(|| stops(t), |id| id == t.id);
        let chats: Vec<&Tab> = self.tabs.iter().filter(asked).collect();
        for t in chats.iter().take(NAMED) {
            let (state, tone) = t.doing(c);
            let provider = t.chat.connection.provider();
            list = list.push(line(
                mark(provider, 16., c),
                &t.title,
                small(state, tone),
                c,
            ))
        }
        if let Some(rest @ 1..) = chats.len().checked_sub(NAMED) {
            list = list.push(small(format!("{rest} sohbet daha var"), c.muted))
        }
        if wish != Wish::Quit {
            return list;
        }
        let jobs = self.tasks_left();
        if jobs > 0 {
            let title = match jobs {
                1 => "Arka plan görevi".into(),
                n => format!("{n} arka plan görevi"),
            };
            let sign = glyph("tasks", c.muted, 16.);
            list = list.push(line(sign, &title, small("Çalışıyor", c.muted), c))
        }
        for work in self.git_work() {
            let sign = glyph("commit", c.muted, 16.);
            list = list.push(line(sign, "Git", small(work, c.muted), c))
        }
        if self.puts_back() {
            let sign = glyph("undo", c.muted, 16.);
            list = list.push(line(sign, "Dosyalar", small("Yazılıyor", c.muted), c))
        }
        let terminals = self.consoles_busy();
        if terminals > 0 {
            let title = match terminals {
                1 => "Terminal".into(),
                n => format!("{n} terminal"),
            };
            let sign = glyph("shell", c.muted, 16.);
            list = list.push(line(sign, &title, small("Program çalışıyor", c.muted), c))
        }
        if let Some(name) = self.versions.runs_here() {
            let sign = glyph("install", c.muted, 16.);
            list = list.push(line(sign, name, small("Güncelleme sürüyor…", c.muted), c))
        }
        if self.remote.hosted() {
            let state = match self.remote.live.devices() {
                0 => "Bağlı cihaz yok".into(),
                n => format!("{n} cihaz bağlı"),
            };
            let sign = glyph("phone", c.muted, 16.);
            list = list.push(line(sign, "Paylaşım", small(state, c.muted), c))
        }
        list
    }
    fn what_happens(&self, wish: Wish) -> String {
        let Some(id) = wish.chat() else {
            let lost = if self.prefs.resume {
                super::UNSAVED
            } else {
                FORGOTTEN
            };
            if self.is_far() {
                let back = match self.drafts_kept() {
                    true => " Yazdıkların bu sunucuya yeniden bağlanınca geri gelir.",
                    false => "",
                };
                let stops = match self.runs() {
                    true => "Kapatırsan bunlar durur ve yarım kalır.",
                    false if self.owes() => LATE,
                    false => lost,
                };
                return format!("{stops}{back} Öteki Huddlemux pencereleri açık kalır.");
            }
            let back = if self.drafts_kept() {
                " Açık sohbetlerin ve yazdıkların sonraki açılışta geri gelir."
            } else {
                ""
            };
            let stops = match (self.runs(), self.remote.hosted()) {
                (false, false) if !self.owes() => lost,
                (false, false) => LATE,
                (false, _) if self.owes() => {
                    "Çıkarsan paylaşım durur, bağlı cihazların erişimi kesilir ve mesajın kota yenilenince gönderilmez."
                }
                (false, _) => "Çıkarsan paylaşım durur ve bağlı cihazların erişimi kesilir.",
                (_, false) => "Çıkarsan bunlar durur ve yarım kalır.",
                _ => {
                    "Çıkarsan bunlar durur, çalışan iş yarım kalır ve bağlı cihazların erişimi kesilir."
                }
            };
            let renews = match self.renewal_wanted() {
                true => "Güncelleme kurulacak, sonra Huddlemux yeniden açılacak. ",
                false => "",
            };
            return format!("{renews}{stops}{back}");
        };
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return String::new();
        };
        let mut words = String::from(match (t.busy, t.ssh.is_some()) {
            _ if !t.works() => LATE,
            (true, false) => "Çalışan iş durur ve yanıt yarım kalır.",
            (true, true) => "O bilgisayarda çalışan iş durur ve yanıt yarım kalır.",
            (false, _) if t.chores().is_empty() => "Alt ajanların işi yarım kalır.",
            (false, _) => "Asistanın arkada bıraktığı komutlar durur.",
        });
        let written = !t.draft.text().trim().is_empty() && !t.answering()
            || t.followups.sent().is_some()
            || t.sends_later()
            || t.laden()
            || t.ssh.is_none() && !t.followups.queue.rows().is_empty();
        if written && t.chat.id.is_some() {
            words.push_str(" Göndermediklerin, sohbeti yeniden açınca geri gelir.")
        }
        words
    }
}
fn line<'a>(sign: El<'a>, title: &str, state: El<'a>, c: Ink) -> El<'a> {
    row![sign, fit(title).width(Fill).color(c.fg), state]
        .spacing(9)
        .align_y(Center)
        .into()
}
