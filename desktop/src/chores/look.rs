//! One piece of background work as a whole: the command as it was asked for, and what it
//! prints for as long as the user looks at it. A workflow leads to the sheets of its agents
//! instead. On another computer the program there reads the output.
use super::{Act, since};
use crate::{
    aide,
    app::{App, Msg, Tab},
    dialog::Dialog,
    kit::{Look, press, scroll},
    lang::text,
    navigation::tool,
    story::hint::named,
    theme::{Ink, mono, surface},
    turn::past as number,
    view::{El, glyph, small},
};
use huddlemux_core::{
    agents::{Agent, Status},
    chores::{Chore, Log, Printed},
    remote::bridge::CHORE_LOG,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Subscription,
    futures::{Stream, stream},
    widget::{column, container, row, space},
};
use std::{
    hash::{Hash, Hasher},
    sync::Arc,
    time::{Duration, Instant},
};

/// How often the output is read.
const PULSE: Duration = Duration::from_secs(1);
/// The last words may still be on their way when a command is over.
const REST: Duration = Duration::from_millis(400);
/// How long an answer of the other computer is awaited.
const LOST: Duration = Duration::from_secs(10);
const WIDTH: f32 = 920.;

const READS: &str = "Çıktısı okunuyor…";
const SILENT: &str = "Henüz bir şey yazmadı.";
const NEVER: &str = "Hiçbir şey yazmadı.";
const UNTOLD: &str = "Asistan bu işin çıktısını bildirmiyor.";
const OLDER: &str =
    "Uzaktaki Huddlemux çıktıyı gösteremiyor. Oradaki sürümü güncelleyince burada görünür.";
const UNREAD: &str = "Çıktısı şu an okunamıyor.";
const CUT: &str = "Çıktı uzun, yalnızca sonu gösteriliyor.";

/// What is known of the output.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    /// Nobody has looked yet.
    Waits,
    Text(Printed),
    /// There is none to be read, and why.
    None(&'static str),
}
pub(crate) struct Open {
    /// Tells the news for this window from those for the one before.
    serial: u64,
    chore: Chore,
    over: bool,
    seen: Seen,
    /// When the other computer was asked last.
    asked: Option<Instant>,
    /// Its answer is still to come, and whether the command was over at the question.
    waits: Option<bool>,
    /// All that it has printed was read there.
    read: bool,
}
impl Open {
    fn new(chore: Chore) -> Self {
        Self {
            serial: number(),
            chore,
            over: false,
            seen: Seen::Waits,
            asked: None,
            waits: None,
            read: false,
        }
    }
    /// The list has changed.
    pub(super) fn follow(&mut self, rows: &[Chore]) {
        match rows.iter().find(|c| c.id == self.chore.id) {
            Some(row) => {
                // Another computer tells the command only with its output.
                let command = std::mem::take(&mut self.chore.command);
                self.chore = row.clone();
                if self.chore.command.is_empty() {
                    self.chore.command = command
                }
                // The host forgets its list for a moment when a new answer begins.
                (self.over, self.read) = (false, false)
            }
            None => self.over = true,
        }
    }
    fn hear(&mut self, seen: Seen) {
        // A file that is gone after the end takes nothing back.
        if !matches!((&self.seen, &seen), (Seen::Text(_), Seen::None(_))) {
            self.seen = seen
        }
    }
}

/// Reads the output beside the window.
struct Asked {
    tab: u64,
    serial: u64,
    log: Log,
    over: bool,
}
impl Hash for Asked {
    fn hash<H: Hasher>(&self, h: &mut H) {
        (self.tab, self.serial, self.over).hash(h)
    }
}
fn told(asked: &Arc<Asked>) -> impl Stream<Item = Msg> + use<> {
    let first = (asked.clone(), None::<Seen>);
    stream::unfold(first, |(asked, mut last)| async move {
        loop {
            match (&last, asked.over) {
                (Some(_), true) => return None,
                (None, true) => tokio::time::sleep(REST).await,
                (Some(_), false) => tokio::time::sleep(PULSE).await,
                (None, false) => (),
            }
            let log = asked.log.clone();
            let read = tokio::task::spawn_blocking(move || log.read()).await.ok()?;
            let seen = read.map_or(Seen::None(UNTOLD), Seen::Text);
            if last.as_ref() != Some(&seen) {
                last = Some(seen.clone());
                let msg = Act::Seen(asked.tab, asked.serial, Arc::new(seen)).into();
                return Some((msg, (asked, last)));
            }
        }
    })
}

impl Tab {
    /// The agents of this workflow, each with the turn it stands in.
    pub(super) fn flow(&self, chore: &Chore) -> Vec<(u64, &Agent)> {
        let turns = self.docs.iter().filter_map(|d| d.attempt.as_deref());
        let rows = turns.flat_map(|a| a.agents.iter().map(|row| (a.id, row)));
        rows.filter(|(_, row)| chore.workflow && row.flow() == chore.id)
            .collect()
    }
    /// How far its agents are, "3/9 ajan bitti, 4 çalışıyor".
    pub(super) fn flow_state(&self, chore: &Chore) -> Option<String> {
        let rows = self.flow(chore);
        let count = |live: bool| {
            let rows = rows.iter().filter(|(_, row)| match live {
                true => row.status == Status::Running,
                false => !row.status.live(),
            });
            rows.count()
        };
        let (all, works, over) = (rows.len(), count(true), count(false));
        let turns = self.docs.iter().filter_map(|d| d.attempt.as_deref());
        // A full list has left some out, and nobody can count those.
        let full = turns.map(|a| a.agents.len()).max() >= Some(huddlemux_core::agents::MAX);
        (all > 0).then(|| match full {
            true => format!("{works} ajan çalışıyor"),
            false => format!("{over}/{all} ajan bitti, {works} çalışıyor"),
        })
    }
    pub(crate) fn looks_at_chore(&self) -> bool {
        self.chores.look.is_some()
    }
    #[cfg(any(test, feature = "visual-test"))]
    pub(crate) fn chore_serial(&self) -> u64 {
        self.chores.look.as_ref().map_or(0, |open| open.serial)
    }
    /// True when a window was open.
    pub(crate) fn leaves_chore(&mut self) -> bool {
        self.chores.look.take().is_some()
    }
}

impl App {
    /// Opens the agents of a workflow, or the window of a command.
    pub(super) fn look_at_chore(&mut self, id: &str) -> iced::Task<Msg> {
        let t = self.current();
        let Some(chore) = t.chores().iter().find(|c| c.id == id).cloned() else {
            return iced::Task::none();
        };
        let rows = t.flow(&chore);
        let works = rows.iter().find(|(_, row)| row.status == Status::Running);
        if let Some(&(turn, row)) = works.or(rows.last()) {
            return self.update(aide::Act::Open(turn, row.number).into());
        }
        self.tab().chores.look = Some(Box::new(Open::new(chore)));
        iced::Task::none()
    }
    pub(super) fn chore_seen(&mut self, tab: u64, serial: u64, seen: &Seen) {
        let t = self.tabs.iter_mut().find(|t| t.id == tab);
        let open = t.and_then(|t| t.chores.look.as_mut());
        if let Some(open) = open.filter(|open| open.serial == serial) {
            open.hear(seen.clone())
        }
    }
    /// The output of the command in view, when it runs on this computer.
    pub(crate) fn chore_log(&self) -> Subscription<Msg> {
        let t = self.current();
        let open = t.chores.look.as_ref().filter(|_| t.ssh.is_none());
        let asked = open.filter(|o| o.chore.log != Log::None).map(|o| Asked {
            tab: t.id,
            serial: o.serial,
            log: o.chore.log.clone(),
            over: o.over,
        });
        asked.map_or_else(Subscription::none, |asked| {
            Subscription::run_with(Arc::new(asked), told)
        })
    }
    /// What is to be asked of the other computer: the name of the command, and for which
    /// window. `knows` is false when the program there is too old for that.
    pub(crate) fn chore_due(&mut self, knows: bool) -> Option<(u64, String)> {
        let t = self.tab();
        let gone = t.ssh.as_ref().is_some_and(|s| s.lost);
        let open = t.chores.look.as_mut()?;
        if !knows {
            open.seen = Seen::None(OLDER);
            return None;
        }
        // An answer can get lost with its connection or its turn. Then it is asked again.
        let rest = if open.waits.is_some() { LOST } else { PULSE };
        let rested = open.asked.is_none_or(|at| at.elapsed() >= rest);
        if open.read || gone || !rested {
            return None;
        }
        (open.asked, open.waits) = (Some(Instant::now()), Some(open.over));
        Some((open.serial, open.chore.id.clone()))
    }
    pub(crate) fn chore_told(
        &mut self,
        tab: u64,
        serial: u64,
        told: Result<serde_json::Value, String>,
    ) {
        let t = self.tabs.iter_mut().find(|t| t.id == tab);
        let open = t.and_then(|t| t.chores.look.as_mut());
        let Some(open) = open.filter(|open| open.serial == serial) else {
            return;
        };
        // After its end one more question is enough.
        open.read = open.waits.take() == Some(true);
        let Ok(v) = told else {
            if open.seen == Seen::Waits {
                open.seen = Seen::None(UNREAD)
            }
            return;
        };
        if let Some(command) = v["command"].as_str() {
            open.chore.command = command.to_owned()
        }
        let id = open.chore.id.clone();
        let printed = v["printed"].as_str();
        open.hear(match printed {
            Some(text) => Seen::Text(Printed {
                text: text.to_owned(),
                cut: v["cut"] == true,
            }),
            None => Seen::None(UNTOLD),
        });
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) else {
            return;
        };
        // An older Huddlemux there does not name the page with the list.
        let page = printed.and_then(huddlemux_core::chores::pages::page);
        if let Some(url) = page.filter(|_| !t.has_page(&id)) {
            t.shows_page(id, url)
        }
    }

    pub(crate) fn chore_window(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let open = t.chores.look.as_deref()?;
        let chore = &open.chore;
        let state = match open.over {
            true => small("Bitti", c.success),
            false => small(since(chore.since), c.muted),
        };
        let room = (self.height - 380.).max(120.);
        let command = (!chore.command.is_empty()).then(|| {
            let copy = tool("copy", "Komutu kopyala", Act::CopyCommand.into(), c);
            let words = scroll(code(&chore.command, c.fg));
            part("Komut", Some(copy), boxed(words, room * 0.35, c), c)
        });
        let leave = Msg::from(Act::Leave);
        let lives = !open.over && t.chores().iter().any(|row| row.id == chore.id);
        let page = t.page_of(chore).filter(|_| lives);
        let dialog = Dialog {
            sign: glyph(super::SIGN, c.muted, 18.),
            title: named(&chore.title, &self.chat_dir())
                .chars()
                .take(160)
                .collect(),
            body: column![state, command, self.printed(open, room * 0.65, c)],
            bar: row![
                page.map(|url| crate::server::button(&chore.id, url, false)),
                lives.then(|| self.end_button(chore, false)).flatten(),
                lives.then(|| self.end_question(chore, false, c)).flatten(),
                press("Kapat", Look::Primary, Some(leave.clone()))
            ],
            width: WIDTH,
            leave,
        };
        Some(self.dialog(dialog, c))
    }
    fn printed<'a>(&self, open: &'a Open, room: f32, c: Ink) -> El<'a> {
        let local = self.current().ssh.is_none();
        let note = |words: &'static str| part("Çıktı", None, small(words, c.muted), c);
        match &open.seen {
            Seen::None(why) => note(why),
            Seen::Waits if local && open.chore.log == Log::None => note(UNTOLD),
            Seen::Waits => note(READS),
            Seen::Text(told) if told.text.is_empty() => note(match open.over {
                true => NEVER,
                false => SILENT,
            }),
            Seen::Text(told) => {
                let copy = tool("copy", "Çıktıyı kopyala", Act::CopyOutput.into(), c);
                // New lines come at the end, and that stays in view.
                let words = scroll(code(&told.text, c.fg)).anchor_bottom();
                let cut = told.cut.then(|| small(CUT, c.muted));
                let body = column![cut, boxed(words, room, c)].spacing(6);
                part("Çıktı", Some(copy), body, c)
            }
        }
    }
    pub(super) fn chore_copy(&mut self, output: bool) -> iced::Task<Msg> {
        let open = self.current().chores.look.as_ref();
        let words = open.map(|open| match &open.seen {
            Seen::Text(told) if output => told.text.clone(),
            _ if output => String::new(),
            _ => open.chore.command.clone(),
        });
        match words.filter(|words| !words.is_empty()) {
            Some(words) => self.update(Msg::CopyText(words)),
            None => iced::Task::none(),
        }
    }
}
fn code(words: &str, color: Color) -> El<'_> {
    let words = iced_selection::text(words)
        .size(12.5)
        .line_height(1.5)
        .font(mono())
        .width(Fill)
        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
        .style(crate::kit::ink(color));
    container(words).padding([10, 12]).into()
}
fn boxed<'a>(words: impl Into<El<'a>>, room: f32, c: Ink) -> El<'a> {
    container(words)
        .max_height(room.max(80.))
        .width(Fill)
        .style(move |_| surface(c.sunken, Color::TRANSPARENT, 8.))
        .into()
}
fn part<'a>(title: &'a str, beside: Option<El<'a>>, body: impl Into<El<'a>>, c: Ink) -> El<'a> {
    let title = text(title).size(13.).color(c.fg);
    let head = row![title, space().width(Fill), beside].align_y(Center);
    column![head, body.into()].spacing(4).width(Fill).into()
}
/// The question for the program on the other computer.
pub(crate) fn question(name: &str) -> serde_json::Value {
    serde_json::json!({"op":CHORE_LOG,"chore":name})
}

#[cfg(test)]
mod tests;
