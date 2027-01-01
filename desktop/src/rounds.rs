//! Work that goes on by itself. After each answer a command is run, or another assistant
//! reads the changes, and what came of it is the next message. It ends when the command
//! succeeds or nothing changes any more, after so many rounds, or when the user says so.
use crate::lang::text;
use crate::{
    app::{App, Msg, Tab, blocking, focus},
    composer::queue::{drawer, small_press},
    dialog::Dialog,
    fit,
    kit::{Look, field, press, segmented, stepper},
    tasks::handed,
    theme::Ink,
    toast::Toast,
    turn::Phase,
    view::{El, glyph, short_name, small},
    worker::{Command, Message},
};
use huddlemux_core::{
    actions::{Outcome, Round},
    connection::Connection,
    jobs::State,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{column, container, operation, row},
};
use serde_json::json;

#[cfg(test)]
mod tests;

pub(crate) const TITLE: &str = "Kendi kendine sürdür…";
const FIELD: &str = "rounds-command";
const BROKE_OFF: &str = "Yanıt yarıda kaldı, durdu.";
/// So many rounds can be asked for.
const MOST: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Until a command succeeds.
    Goal,
    /// Until another assistant has nothing more that is mended.
    Review(Connection),
}
/// What is being chosen.
pub struct Form {
    kind: Kind,
    command: String,
    most: u8,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    /// For the end of the answer.
    Waits,
    Begins,
    Looks(usize),
    Reads,
    /// Its message waits until the chat can take one.
    Sends,
}
#[derive(Clone, Debug)]
pub struct Rounds {
    kind: Kind,
    command: String,
    most: u8,
    /// Messages that were sent for it.
    round: u8,
    stage: Stage,
    /// The last turn that is known to be over.
    turn: u64,
    /// The changes that the reviewer saw last.
    seal: Option<u64>,
    /// The next message.
    next: String,
    serial: u64,
}
#[derive(Clone, Debug)]
pub enum Act {
    Open,
    Kind(Kind),
    Command(String),
    Most(u8),
    Start,
    Leave,
    Stop(u64),
    Begun(u64, u64, Result<Round, String>),
    Read(u64, u64, Result<Option<Outcome>, String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Rounds(act)
    }
}

impl Rounds {
    /// The message after a command that failed, or with what the reviewer has found.
    fn words(&self, end: &Outcome) -> String {
        let words = handed(&end.brief, &end.output);
        let next = match self.kind {
            Kind::Goal => {
                "Nedenini bul ve düzelt. Komutu geçirmek için testi silme, atlama ya da gevşetme."
            }
            Kind::Review(_) => {
                "Bu bir incelemenin sonucu. Bulguları koda bakarak doğrula, haklı olanları düzelt. Düzeltilecek bir şey yoksa dosyalara dokunma ve bunu yaz."
            }
        };
        format!("{words}\n\n{}", crate::lang::say(next))
    }
    fn name(&self) -> String {
        match self.kind {
            Kind::Goal => format!("“{}” geçene kadar", self.command),
            Kind::Review(conn) => {
                format!("{} inceliyor, bulunanlar düzeltiliyor", short_name(conn))
            }
        }
    }
}
impl App {
    /// Why the open chat cannot go on by itself.
    pub(crate) fn no_rounds(&self) -> Option<&'static str> {
        let t = self.current();
        if t.ssh.is_none() && (t.chat.cwd.as_os_str().is_empty() || t.free()) {
            return Some("Önce klasör aç");
        }
        if t.docs.is_empty() {
            return Some("Önce ne yapılacağını yaz");
        }
        t.ssh.as_ref().and_then(|_| self.no_far_rounds())
    }
    pub(crate) fn rounds_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open => {
                self.close_popup();
                if let Some(why) = self.no_rounds() {
                    return self.toast(Toast::error(format!("{why}.")));
                }
                let known = self.project_commands();
                let command = known.first().map_or("", |(line, _)| line).to_owned();
                self.rounds = Some(Form {
                    kind: Kind::Goal,
                    command,
                    most: 5,
                });
                return operation::focus(FIELD);
            }
            Act::Leave => {
                self.rounds = None;
                return focus();
            }
            Act::Kind(kind) => {
                if let Some(f) = &mut self.rounds {
                    f.kind = kind
                }
            }
            Act::Command(line) => {
                if let Some(f) = &mut self.rounds {
                    f.command = line
                }
            }
            Act::Most(n) => {
                if let Some(f) = &mut self.rounds {
                    f.most = n.clamp(1, MOST)
                }
            }
            Act::Start => {
                let ready = |f: &mut Form| f.kind != Kind::Goal || !f.command.trim().is_empty();
                let Some(f) = self.rounds.take_if(ready) else {
                    return operation::focus(FIELD);
                };
                self.serial += 1;
                let serial = self.serial;
                let t = self.tab();
                let works = t.busy || t.helpers() > 0;
                let runs = works || t.runs_there();
                t.rounds = Some(Rounds {
                    kind: f.kind,
                    command: f.command.trim().to_owned(),
                    most: f.most,
                    round: 0,
                    stage: Stage::Waits,
                    turn: t.turn - u64::from(works).min(t.turn),
                    seal: None,
                    next: String::new(),
                    serial,
                });
                // Something is done already, so the look at it comes first.
                let id = t.id;
                let look = match runs {
                    true => Task::none(),
                    false => self.round_looks(id),
                };
                return Task::batch([look, focus()]);
            }
            Act::Stop(id) => return self.round_ends(id, None),
            Act::Begun(id, serial, begun) => {
                let Some(r) = self.rounds_of(id, serial) else {
                    // Nobody wants to know any more.
                    if let Ok(Round::Begun(job, _)) = begun {
                        return self.stop_job(id, job);
                    }
                    return Task::none();
                };
                match begun {
                    Ok(Round::Begun(job, seal)) => {
                        (r.stage, r.seal) = (Stage::Looks(job), Some(seal));
                        if self.is_there(id) {
                            return Task::batch([
                                self.far_tasks(id),
                                self.far_reads(id, serial, job),
                            ]);
                        }
                        let work = self.work.clone();
                        return blocking(
                            move || work.lock().expect("supervisor").refresh(),
                            Msg::Updated,
                        );
                    }
                    Ok(Round::Same) => {
                        let words = match r.round {
                            0 => "İncelenecek değişiklik yok.",
                            _ => "Bitti: düzeltilecek yeni bir şey kalmadı.",
                        };
                        return self.round_ends(id, Some(words.into()));
                    }
                    Err(why) => return self.round_ends(id, Some(why)),
                }
            }
            Act::Read(id, serial, end) => {
                let there = self.is_there(id);
                let Some(r) = self.rounds_of(id, serial) else {
                    return Task::none();
                };
                if let (Ok(None), Stage::Looks(job), true) = (&end, r.stage, there) {
                    return self.far_reads(id, serial, job);
                }
                r.stage = Stage::Reads;
                let end = match end {
                    Ok(Some(end)) => end,
                    Ok(None) => {
                        return self.round_ends(id, Some("Görevin sonucu okunamadı.".into()));
                    }
                    Err(why) => return self.round_ends(id, Some(why)),
                };
                let done = match (r.kind, end.brief.state) {
                    (_, State::Stopped) => Some("Durduruldu.".to_owned()),
                    (Kind::Goal, State::Done) => Some(format!("Bitti: “{}” geçti.", r.command)),
                    (Kind::Review(_), State::Done) if !end.output.trim().is_empty() => None,
                    (Kind::Review(_), _) => Some("İnceleme tamamlanamadı.".into()),
                    _ => None,
                };
                let done = done.or_else(|| {
                    let words = format!("{} turda bitmedi, durdu.", r.most);
                    (r.round >= r.most).then_some(words)
                });
                if let Some(words) = done {
                    return self.round_ends(id, Some(words));
                }
                if self.spent_out(id) {
                    return self.round_ends(id, Some("Harcama sınırında durdu.".into()));
                }
                if let Some(r) = self.rounds_of(id, serial) {
                    (r.stage, r.next) = (Stage::Sends, r.words(&end))
                }
                return self.round_sends(id);
            }
        }
        Task::none()
    }
    fn rounds_of(&mut self, id: u64, serial: u64) -> Option<&mut Rounds> {
        let t = self.tabs.iter_mut().find(|t| t.id == id)?;
        t.rounds.as_mut().filter(|r| r.serial == serial)
    }
    /// It is a chat of another computer.
    fn is_there(&self, id: u64) -> bool {
        self.tabs.iter().any(|t| t.id == id && t.ssh.is_some())
    }
    fn far_reads(&self, id: u64, serial: u64, job: usize) -> Task<Msg> {
        self.far_outcome(id, job, move |end| Act::Read(id, serial, end).into())
    }
    pub(crate) fn stop_job(&self, id: u64, job: usize) -> Task<Msg> {
        if self.is_there(id) {
            return self.far_stop(id, job);
        }
        // Somebody who has Git at work can hold the jobs for a while, and the window does not
        // wait for that.
        let work = self.work.clone();
        let stops = move || {
            if let Ok(mut work) = work.lock() {
                work.stop(job)
            }
        };
        Task::future(async move { tokio::task::spawn_blocking(stops).await }).discard()
    }
    /// Begins to look at what the last answer has done.
    fn round_looks(&mut self, id: u64) -> Task<Msg> {
        let work = self.work.clone();
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let (chat, turn) = (t.chat.clone(), t.turn);
        let Some(r) = &mut t.rounds else {
            return Task::none();
        };
        (r.stage, r.turn) = (Stage::Begins, turn);
        let (kind, line, seal, serial) = (r.kind, r.command.clone(), r.seal, r.serial);
        if self.is_there(id) {
            let ask = match kind {
                Kind::Goal => json!({"action":"run","line":line}),
                Kind::Review(to) => {
                    json!({"action":"review","to":to.provider().bin(),"seen":seal})
                }
            };
            return self.round_look(id, ask, move |begun| Act::Begun(id, serial, begun).into());
        }
        blocking(
            move || {
                let mut work = work.lock().map_err(|_| "Görevler kilitli.")?;
                match kind {
                    Kind::Goal => work.round_run(&chat, &line),
                    Kind::Review(to) => work.round_review(&chat, to.provider(), seal),
                }
            },
            move |begun| Act::Begun(id, serial, begun).into(),
        )
    }
    fn round_sends(&mut self, id: u64) -> Task<Msg> {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            return Task::none();
        };
        let t = &self.tabs[i];
        // Somebody has written meanwhile, or the assistant goes on by itself.
        if t.occupied() || t.ssh.as_ref().is_some_and(|s| s.asks()) {
            return Task::none();
        }
        let since = t.rounds.as_ref().map_or(t.turn, |r| r.turn);
        if t.turn > since && !t.answered_well() {
            return self.round_ends(id, Some(BROKE_OFF.into()));
        }
        let open = std::mem::replace(&mut self.active, i);
        self.behind = i != open;
        let t = self.tab();
        let before = t.turn;
        let text = t.rounds.as_mut().map(|r| std::mem::take(&mut r.next));
        let text = text.unwrap_or_default();
        let message = Message {
            text,
            pictures: Vec::new(),
        };
        // What the user writes meanwhile stays in the box.
        let sent = self.keeping_box(|app| app.dispatch(Command::Send(message), None));
        let t = self.tab();
        let went = t.turn > before;
        if let Some(r) = &mut t.rounds {
            (r.stage, r.turn) = (Stage::Waits, before);
            r.round += 1
        }
        self.active = open;
        self.behind = false;
        match went {
            true => sent,
            false => {
                let words = "Mesaj gönderilemedi, durdu.".to_owned();
                Task::batch([sent, self.round_ends(id, Some(words))])
            }
        }
    }
    /// It is over. `words` say why, unless the user has ended it.
    fn round_ends(&mut self, id: u64, words: Option<String>) -> Task<Msg> {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let Some(r) = t.rounds.take() else {
            return Task::none();
        };
        let title = crate::view::cut(&t.title, 40);
        let stopped = match r.stage {
            Stage::Looks(job) => self.stop_job(id, job),
            _ => Task::none(),
        };
        match words {
            Some(words) => {
                let words = Toast::new(format!("“{title}” · {words}"));
                Task::batch([stopped, self.toast(words)])
            }
            None => stopped,
        }
    }
    /// After every message: an answer or a job may be over.
    pub(crate) fn rounds_follow(&mut self) -> Task<Msg> {
        let mut tasks = Vec::new();
        let ids = self.tabs.iter().filter(|t| t.rounds.is_some());
        let ids: Vec<_> = ids.map(|t| t.id).collect();
        for id in ids {
            let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
                continue;
            };
            let Some(r) = &t.rounds else { continue };
            match r.stage {
                Stage::Waits if t.answer_over(r.turn) => {
                    if !t.answered_well() {
                        tasks.push(self.round_ends(id, Some(BROKE_OFF.into())))
                    } else if t.followups.queue.rows().is_empty() && t.helpers() == 0 {
                        // What its sub-agents still work on is not done yet.
                        tasks.push(self.round_looks(id))
                    }
                }
                Stage::Sends => tasks.push(self.round_sends(id)),
                Stage::Looks(job) if t.ssh.is_none() => {
                    let brief = self.list.briefs.iter().find(|b| b.id == job);
                    if brief.is_some_and(|b| b.state != State::Running) {
                        let (work, serial) = (self.work.clone(), r.serial);
                        if let Some(r) = self.rounds_of(id, serial) {
                            r.stage = Stage::Reads
                        }
                        tasks.push(blocking(
                            move || work.lock().map_err(|_| "Görevler kilitli.")?.outcome(job),
                            move |end| Act::Read(id, serial, end).into(),
                        ))
                    }
                }
                _ => {}
            }
        }
        Task::batch(tasks)
    }
    /// The line over the message box.
    pub(crate) fn rounds_line(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let r = t.rounds.as_ref()?;
        let state = match (r.stage, r.kind) {
            (Stage::Waits, _) => "yanıt bekleniyor",
            (_, Kind::Goal) => "deneniyor",
            (_, Kind::Review(_)) => "inceleniyor",
        };
        let state = format!("Tur {}/{} · {state}", r.round, r.most);
        let line = row![
            glyph("refresh", c.muted, 14.),
            fit::own(r.name()).size(13.).color(c.fg).width(Fill),
            small(state, c.muted),
            small_press("Durdur", Act::Stop(t.id).into())
        ];
        let line = line.spacing(8).align_y(Center).padding([3, 6]);
        Some(drawer(line, c))
    }
    pub(crate) fn rounds_form(&self, c: Ink) -> Option<El<'_>> {
        let f = self.rounds.as_ref()?;
        let goal = f.kind == Kind::Goal;
        let other = match self.current().chat.connection {
            Connection::Codex => Connection::Claude,
            _ => Connection::Codex,
        };
        let kinds = [
            ("Komut geçene kadar", goal, Act::Kind(Kind::Goal).into()),
            (
                "Başka asistan incelesin",
                !goal,
                Act::Kind(Kind::Review(other)).into(),
            ),
        ];
        let what = match f.kind {
            Kind::Goal => {
                let line = field("Örneğin cargo test", &f.command)
                    .id(FIELD)
                    .on_input(|s| Act::Command(s).into())
                    .on_submit(Act::Start.into());
                let about = "Her yanıttan sonra bu komut proje klasöründe sormadan çalışır. Hata verirse çıktısı asistana gider ve düzeltmesi istenir.";
                column![line, small(about, c.muted)].spacing(10)
            }
            Kind::Review(to) => {
                let whom = [Connection::Codex, Connection::Claude];
                let whom = whom.map(|conn| {
                    let msg = Act::Kind(Kind::Review(conn)).into();
                    (short_name(conn), conn == to, msg)
                });
                let about = "Her yanıttan sonra commit’lenmemiş bütün değişiklikler bu asistana gider, bulduklarını sohbetin asistanı düzeltir. İkisi de kotandan harcar. İnceleyen dosyaları yalnızca okur.";
                column![segmented(whom, c), small(about, c.muted)].spacing(10)
            }
        };
        let less = (f.most > 1).then(|| Act::Most(f.most - 1).into());
        let more = (f.most < MOST).then(|| Act::Most(f.most + 1).into());
        let most = row![
            container(text("En çok kaç tur").size(13.5).color(c.fg)).width(Fill),
            stepper(f.most.to_string(), less, more, c)
        ];
        let ready = !goal || !f.command.trim().is_empty();
        let ends = "Asistan izin isterse yine sana sorulur. Mesaj kutusunun üstünden istediğin an durdurursun.";
        let dialog = Dialog {
            sign: glyph("refresh", c.fg, 18.),
            title: "Kendi kendine sürdür".into(),
            body: column![
                segmented(kinds, c),
                what,
                most.align_y(Center),
                small(ends, c.muted)
            ],
            bar: row![
                press("Vazgeç", Look::Outline, Some(Act::Leave.into())),
                press("Başlat", Look::Primary, ready.then(|| Act::Start.into()))
            ],
            width: 520.,
            leave: Act::Leave.into(),
        };
        Some(self.dialog(dialog, c))
    }
}
impl Tab {
    /// The answer after this turn has come to its end, whatever that was.
    fn answer_over(&self, turn: u64) -> bool {
        self.turn > turn && !self.busy && !self.runs_there() && !self.waiting() && !self.loading
    }
    /// The last answer did not break off. The queue takes its own mark away at once, and
    /// sub-agents may still work long after that.
    fn answered_well(&self) -> bool {
        let last = self.docs.iter().rev().find_map(|d| d.attempt.as_ref());
        self.followups.ready || last.is_some_and(|a| a.status == Phase::Complete)
    }
}
