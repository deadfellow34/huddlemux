//! Commands in the folder of the project, typed and read beside the chat. They run on the
//! computer of the chat. It is no terminal: every line is a command of its own, and one that
//! waits for keys gets none.
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    extra,
    kit::{Look, field, press, scroll},
    navigation::{small_copying, small_tool, tool},
    theme::{Ink, mono, surface},
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::{actions::Round, jobs::State};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Task,
    widget::{Column, column, container, operation, row},
};
use serde_json::json;
use std::{collections::HashMap, time::Duration};

mod keys;

pub(crate) const TITLE: &str = "Komut satırı";
pub(crate) const ORDER: &str = "Komut satırını aç";
/// Runs a line where it has keys and a screen.
const THERE: &str = "Terminalde çalıştır";
const FIELD: &str = "console-line";
const LIST: &str = "console-list";
/// So many commands of a chat are kept, and so much of what each has printed.
const KEPT: usize = 40;
const TOLD: usize = 64 * 1024;

#[derive(Default)]
pub struct Console {
    line: String,
    ran: Vec<Ran>,
    /// Which of the earlier lines stands in the field, from the newest on.
    back: Option<usize>,
}
/// By the chat.
pub type Consoles = HashMap<u64, Console>;
struct Ran {
    n: u64,
    line: String,
    output: String,
    job: Option<usize>,
    /// None while it runs.
    end: Option<Result<State, String>>,
    /// It runs in a terminal, and nothing more is heard of it.
    away: bool,
}
/// What is known of a job: what it has printed, and its end.
pub type News = (String, Option<State>);
#[derive(Clone, Debug)]
pub enum Act {
    Line(String),
    /// An earlier line, or a later one.
    Back(bool),
    Go,
    Begun(u64, u64, Result<usize, String>),
    Told(u64, u64, Result<News, String>),
    Stop(u64),
    /// A line once more, in a terminal.
    Again(u64),
    /// Whether the terminal has opened.
    Away(u64, u64, Result<(), String>),
    Clear,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Console(act).into()
    }
}
/// The end of a long text, from a whole line on.
fn tail(text: &str) -> &str {
    let Some(mut from) = text.len().checked_sub(TOLD) else {
        return text;
    };
    while !text.is_char_boundary(from) {
        from += 1
    }
    let text = &text[from..];
    text.split_once('\n').map_or(text, |(_, rest)| rest)
}

impl App {
    fn console(&self) -> Option<&Console> {
        self.extra.consoles.get(&self.current().id)
    }
    /// Two lines for the pictures: one that is in a terminal, and one that needs it.
    #[cfg(feature = "visual-test")]
    pub(crate) fn console_shown(&mut self) {
        let id = self.current().id;
        let ran = |n, line: &str, output: &str, end, away| Ran {
            n,
            line: line.into(),
            output: output.into(),
            job: None,
            end: Some(Ok(end)),
            away,
        };
        let asks = "sudo: a terminal is required to read the password; either use the -S option to read from standard input or configure an askpass helper";
        let own = self.extra.consoles.entry(id).or_default();
        own.ran = vec![
            ran(1, "ls", "README.md\nsrc\ntests\n", State::Done, false),
            ran(2, "btop", "", State::Done, true),
            ran(3, "sudo ls /var/root", asks, State::Failed, false),
        ]
    }
    /// Why no command can be run in this chat.
    fn no_console(&self) -> Option<&'static str> {
        self.current().ssh.as_ref()?;
        self.no_far_run()
    }
    pub(crate) fn console_act(&mut self, act: Act) -> Task<Msg> {
        let id = self.current().id;
        match act {
            Act::Line(line) => {
                let own = self.extra.consoles.entry(id).or_default();
                (own.line, own.back) = (line, None)
            }
            Act::Back(earlier) => {
                let own = self.extra.consoles.entry(id).or_default();
                let at = match (own.back, earlier) {
                    (None, true) => Some(0),
                    (None, false) => None,
                    (Some(n), true) => Some(n + 1),
                    (Some(n), false) => n.checked_sub(1),
                };
                let line = at.map(|n| own.ran.iter().rev().nth(n).map(|r| r.line.clone()));
                match line {
                    Some(Some(line)) => (own.line, own.back) = (line, at),
                    None => (own.line, own.back) = Default::default(),
                    Some(None) => {}
                }
            }
            Act::Go => {
                let Some(own) = self.extra.consoles.get(&id) else {
                    return Task::none();
                };
                let line = own.line.trim().to_owned();
                if line.is_empty() {
                    return Task::none();
                }
                if let Some(why) = self.no_console() {
                    return self.toast(Toast::error(format!("{why}.")));
                }
                self.serial += 1;
                let n = self.serial;
                let away = keys::wanted(&line) && self.no_terminal().is_none();
                let own = self.extra.consoles.entry(id).or_default();
                (own.line, own.back) = Default::default();
                own.ran.push(Ran {
                    n,
                    line: line.clone(),
                    output: String::new(),
                    job: None,
                    end: None,
                    away,
                });
                let old = own.ran.len().saturating_sub(KEPT);
                own.ran.drain(..old);
                let runs = match away {
                    true => self.console_leaves(id, n, line),
                    false => self.console_runs(id, n, line),
                };
                return Task::batch([runs, operation::snap_to_end(LIST)]);
            }
            Act::Again(n) => {
                if let Some(why) = self.no_console().or(self.no_terminal()) {
                    return self.toast(Toast::error(format!("{why}.")));
                }
                let Some(ran) = self.ran(id, n).filter(|ran| ran.end.is_some()) else {
                    return Task::none();
                };
                // What it has printed without a terminal is of no use any more.
                let line = ran.line.clone();
                (ran.output, ran.job, ran.end, ran.away) = (String::new(), None, None, true);
                return self.console_leaves(id, n, line);
            }
            Act::Away(id, n, opened) => {
                if let Some(ran) = self.ran(id, n) {
                    ran.end = Some(opened.map(|()| State::Done))
                }
            }
            Act::Begun(id, n, begun) => {
                let Some(ran) = self.ran(id, n) else {
                    return begun.map_or_else(|_| Task::none(), |job| self.stop_job(id, job));
                };
                match begun {
                    Ok(job) => ran.job = Some(job),
                    Err(why) => ran.end = Some(Err(why)),
                }
                return self.console_looks(id, n);
            }
            Act::Told(id, n, told) => {
                let Some(ran) = self.ran(id, n) else {
                    return Task::none();
                };
                let grew = match told {
                    Ok((output, end)) => {
                        let grew = output != ran.output;
                        ran.output = output;
                        ran.end = end.map(Ok);
                        grew || ran.end.is_some()
                    }
                    Err(why) => {
                        ran.end = Some(Err(why));
                        true
                    }
                };
                let down = match grew && self.current().id == id {
                    true => operation::snap_to_end(LIST),
                    false => Task::none(),
                };
                return Task::batch([down, self.console_looks(id, n)]);
            }
            Act::Stop(n) => {
                let job = self.ran(id, n).and_then(|ran| ran.job);
                return job.map_or_else(Task::none, |job| self.stop_job(id, job));
            }
            Act::Clear => {
                if let Some(own) = self.extra.consoles.get_mut(&id) {
                    own.ran.retain(|ran| ran.end.is_none())
                }
                return operation::focus(FIELD);
            }
        }
        Task::none()
    }
    fn ran(&mut self, id: u64, n: u64) -> Option<&mut Ran> {
        let own = self.extra.consoles.get_mut(&id)?;
        own.ran.iter_mut().find(|ran| ran.n == n)
    }
    /// The line goes to a terminal on the computer of the chat.
    fn console_leaves(&self, id: u64, n: u64, line: String) -> Task<Msg> {
        self.terminal_runs(line, move |opened| Act::Away(id, n, opened).into())
    }
    /// The user has typed the line, so the shell reads it.
    fn console_runs(&mut self, id: u64, n: u64, line: String) -> Task<Msg> {
        let line = format!("!{line}");
        if self.current().ssh.is_some() {
            let ask = json!({"action":"run","line":line});
            return self.round_look(id, ask, move |begun| {
                Act::Begun(id, n, begun.and_then(job_of)).into()
            });
        }
        let (work, chat) = (self.work.clone(), self.current().chat.clone());
        blocking(
            move || {
                let mut work = work.lock().map_err(|_| "Görevler kilitli.")?;
                work.round_run(&chat, &line).and_then(job_of)
            },
            move |begun| Act::Begun(id, n, begun).into(),
        )
    }
    /// Asks after a while what it has printed, as long as it runs.
    fn console_looks(&mut self, id: u64, n: u64) -> Task<Msg> {
        let there = self.tabs.iter().any(|t| t.id == id && t.ssh.is_some());
        let job = self.ran(id, n).filter(|ran| ran.end.is_none());
        let Some(job) = job.and_then(|ran| ran.job) else {
            return Task::none();
        };
        let done = move |told| Act::Told(id, n, told).into();
        if there {
            return self.far_printed(id, job, done);
        }
        let work = self.work.clone();
        blocking(
            move || {
                std::thread::sleep(Duration::from_millis(if cfg!(test) { 20 } else { 400 }));
                let mut work = work.lock().map_err(|_| "Görevler kilitli.")?;
                Ok(match work.outcome(job)? {
                    Some(end) => (tail(&end.output).to_owned(), Some(end.brief.state)),
                    None => (tail(&work.printed(job)?).to_owned(), None),
                })
            },
            done,
        )
    }
    pub(crate) fn console_tab(&self, c: Ink) -> El<'_> {
        let own = self.console();
        let far = self.far_place();
        let place = match &far {
            Some((_, dir, name)) => format!("{name} · {dir}"),
            None => self.current().chat.cwd.display().to_string(),
        };
        let clear = own.is_some_and(|own| own.ran.iter().any(|ran| ran.end.is_some()));
        let clear = clear.then(|| tool("trash", "Biten komutları temizle", Act::Clear.into(), c));
        let head = row![
            glyph(if far.is_some() { "globe" } else { "folder" }, c.muted, 14.),
            container(small(place, c.muted)).width(Fill),
            self.shell_here(c),
            clear
        ];
        let there = self.no_terminal().is_none();
        let rows = own.into_iter().flat_map(|own| &own.ran);
        let rows = Column::with_children(rows.map(|ran| ran_view(ran, there, c))).spacing(14);
        let none = own.is_none_or(|own| own.ran.is_empty()).then(|| {
            let keys = match there {
                true => "btop ve vim gibi tuş bekleyen programlar ayrı bir terminal penceresinde açılır.",
                false => "Tuş bekleyen programlar (vim, parola sorusu) burada çalışmaz.",
            };
            let words = "Komutlar projenin klasöründe çalışır, her satır ayrı bir komuttur. Başka klasör için “cd alt && ls” gibi yaz.";
            column![small(words, c.muted), small(keys, c.muted)].spacing(6)
        });
        let line = field(
            "Komut yaz, Enter ile çalıştır",
            own.map_or("", |own| &own.line),
        )
        .id(FIELD)
        .font(mono())
        .on_input(|s| Act::Line(s).into())
        .on_submit(Act::Go.into());
        let foot = row![
            line,
            tool("up", "Önceki komut", Act::Back(true).into(), c),
            tool("down", "Sonraki komut", Act::Back(false).into(), c)
        ];
        let why = self
            .no_console()
            .map(|why| small(format!("{why}."), c.gold));
        column![
            container(head.spacing(8).align_y(Center)).padding([8, 14]),
            scroll(container(column![none, rows]).padding([4, 14]))
                .id(LIST)
                .height(Fill),
            container(column![why, foot.spacing(4).align_y(Center)].spacing(6)).padding(12)
        ]
        .into()
    }
}
fn job_of(round: Round) -> Result<usize, String> {
    match round {
        Round::Begun(job, _) => Ok(job),
        Round::Same => Err("Komut başlatılamadı.".into()),
    }
}
/// `there`: whether this computer can open a terminal for the chat.
fn ran_view(ran: &Ran, there: bool, c: Ink) -> El<'_> {
    let (words, tone) = match &ran.end {
        None if ran.away => ("Terminal açılıyor", c.muted),
        Some(Ok(_)) if ran.away => ("Terminalde açıldı", c.muted),
        None => ("Çalışıyor", c.muted),
        Some(Ok(State::Done)) => ("Bitti", c.success),
        Some(Ok(State::Stopped)) => ("Durduruldu", c.muted),
        Some(Ok(_)) => ("Hata", c.red),
        Some(Err(why)) => (why.as_str(), c.red),
    };
    let stop = (ran.end.is_none() && ran.job.is_some())
        .then(|| tool("stop", "Durdur", Act::Stop(ran.n).into(), c));
    let copy = (!ran.output.is_empty()).then(|| {
        small_copying(
            "Çıktıyı kopyala",
            Msg::CopyText(ran.output.clone()),
            false,
            c,
        )
    });
    let again = Msg::from(Act::Again(ran.n));
    let done = there && ran.end.is_some();
    let missed = done && !ran.away && keys::missed(&ran.output);
    let there = (done && !missed).then(|| small_tool("external", THERE, again.clone(), false, c));
    let missed = missed.then(|| {
        let words = small("Bu program gerçek bir terminal istiyor.", c.gold);
        let words = container(words).width(Fill);
        row![words, press(THERE, Look::Outline, Some(again))]
            .spacing(8)
            .align_y(Center)
    });
    let line = crate::lang::own(&ran.line)
        .size(13)
        .font(mono())
        .color(c.fg)
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph);
    let head = row![
        glyph("shell", c.muted, 14.),
        line,
        small(words, tone),
        there,
        copy,
        stop
    ];
    let output = ran.output.trim_end();
    let output = (!output.is_empty()).then(|| {
        let output = crate::lang::own(output)
            .size(12.5)
            .line_height(1.45)
            .font(mono())
            .color(c.fg)
            .width(Fill)
            .wrapping(text::Wrapping::WordOrGlyph);
        container(output)
            .padding([8, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, Color::TRANSPARENT, 8.))
    });
    column![head.spacing(8).align_y(Center), output, missed]
        .spacing(6)
        .into()
}

#[cfg(all(test, unix))]
mod tests;
