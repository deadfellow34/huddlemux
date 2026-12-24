//! Work beside the chat: commands of the project and assistants with a task of
//! their own, in a panel below the chat. The core runs them (jobs.rs).
use crate::{
    app::{App, Doc, Msg, Page, blocking, focus},
    toast::Toast,
    work::{Action, TaskList},
};
use huddlemux_core::{
    connection::Connection,
    git::opinion::Question,
    jobs::{Brief, SHELL_SIGN, State},
};
use iced::{
    Task,
    widget::{operation, scrollable::AbsoluteOffset},
};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};
mod found;
#[cfg(test)]
mod tests;
mod view;
pub(crate) use view::in_shell;

/// The field in which a task is written, and the one for a question about an output.
pub const FIELD: &str = "task";
const QUESTION: &str = "output-question";
/// The output with the numbers of its lines.
const NUMBERED: &str = "output-lines";
/// Commands the user can keep, over all projects.
pub const KEPT: usize = 60;
/// Lines and bytes of an output that go into a message. What went wrong
/// stands at the end.
const HAND_LINES: usize = 160;
const HAND_BYTES: usize = 24 * 1024;

/// What is started from the field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Command,
    Agent(Connection),
    Tree,
}
impl Kind {
    const ALL: [Self; 4] = [
        Self::Command,
        Self::Agent(Connection::Codex),
        Self::Agent(Connection::Claude),
        Self::Tree,
    ];
    fn title(self) -> &'static str {
        match self {
            Self::Command => "Komut",
            Self::Agent(conn) => crate::view::short_name(conn),
            Self::Tree => "Ayrı kopya",
        }
    }
    fn verb(self) -> &'static str {
        match self {
            Self::Command => "Çalıştır",
            Self::Agent(_) => "Başlat",
            Self::Tree => "Oluştur",
        }
    }
    /// What the field is for, as long as it is empty. `whole` if there is room.
    fn asks(self, whole: bool) -> String {
        let (words, more) = match self {
            Self::Command => ("Bu klasörde çalışacak komut".into(), ", örneğin cargo test"),
            Self::Agent(conn) => (
                format!("{} verilecek görev", crate::view::to_name(conn)),
                ". Sohbeti görmez, dosyaları yalnızca okur",
            ),
            Self::Tree => (
                "Projenin ayrı bir kopyası için ad".into(),
                ", örneğin yeni-tasarim",
            ),
        };
        if whole { words + more } else { words }
    }
    fn order(self) -> String {
        match self {
            Self::Command => "/run".into(),
            Self::Agent(conn) => format!("/agent {}", conn.provider().bin()),
            Self::Tree => "/worktree".into(),
        }
    }
}

#[derive(Default)]
pub struct Desk {
    pub(crate) kind: Kind,
    /// Commands from the field run in a shell.
    shell: bool,
    /// What stood in the field when it was sent, until that has started.
    sent: Option<String>,
    /// The commands of the projects that were open here.
    found: HashMap<PathBuf, Vec<String>>,
    /// Commands that were agreed to. The same one in the same folder is not
    /// asked about again until Ortak closes.
    agreed: HashSet<String>,
    /// Projects whose command for new copies was agreed to, with that command.
    set_up: HashSet<(PathBuf, String)>,
    /// The finished answer of an assistant as it came and as it is read; that
    /// of a review finding by finding.
    answer: Option<(String, Vec<Doc>)>,
    /// The field for a question about the output is open.
    asking: bool,
    /// The question that was sent, until its job has started.
    asked: Option<String>,
}

#[derive(Clone, Debug)]
pub enum Act {
    Kind(Kind),
    /// Commands run in a shell from now on, or as programs.
    Shell(bool),
    Go,
    /// Runs a command of the project, or one of the list again.
    Run(String),
    Found(PathBuf, Vec<String>),
    /// Puts a command into the list of the project, or takes it out.
    Keep(String, bool),
    /// Opens the field for a question about the output, or closes it.
    Ask,
    /// Puts the output into the message.
    Hand,
    Copy,
    /// Copies a code block of the answer.
    Code(usize, usize),
    /// A new folder beside the project is ready.
    Tree(PathBuf),
    /// Back to the command that is asked about, to change it.
    Fix,
    /// Asks about the same command again, for a shell.
    InShell,
    /// Opens the page that a server of the output gives.
    Visit(String),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Self::Desk(act)
    }
}

/// The end of an output, as much as a message should carry.
fn tail(output: &str) -> &str {
    let output = output.trim_end();
    let from = output
        .rmatch_indices('\n')
        .nth(HAND_LINES - 1)
        .map_or(0, |(at, _)| at + 1);
    let from = from.max(output.len().saturating_sub(HAND_BYTES));
    let from = (from..=output.len()).find(|at| output.is_char_boundary(*at));
    &output[from.unwrap_or(output.len())..]
}
/// The last page of this computer that a server in the output names. Nothing else that a
/// program writes is worth a press.
fn page(output: &str) -> Option<String> {
    let words = output.split(|c: char| c.is_whitespace() || "\"'`<>()|".contains(c));
    let own = |word: &&str| {
        let rest = word
            .strip_prefix("http://")
            .or(word.strip_prefix("https://"));
        let hosts = ["localhost", "127.0.0.1", "0.0.0.0", "[::1]", "[::]"];
        let after = rest.and_then(|rest| hosts.iter().find_map(|h| rest.strip_prefix(h)));
        after.is_some_and(|rest| {
            // Before an "@" stands the name of a user, and the computer comes behind it.
            let place = rest.split(['/', '?', '#']).next().unwrap_or_default();
            (rest.is_empty() || rest.starts_with([':', '/'])) && !place.contains('@')
        })
    };
    let last = words.rev().find(own)?.trim_end_matches(['.', ',', ';']);
    // A browser cannot go to the address that stands for all of them.
    let last = last.replacen("//0.0.0.0", "//localhost", 1);
    Some(last.replacen("//[::]", "//localhost", 1))
}
/// The output of a job as a part of a message. The fence is longer than any in
/// the output, so the output cannot leave it.
/// How a job ended. The core gives the number of an exit code the name of a fault.
fn told(b: &Brief) -> String {
    match b.told.strip_prefix("Hata ") {
        Some(code) if code.parse::<i64>().is_ok() => format!("Hata kodu {code}"),
        _ => b.told.clone(),
    }
}
pub(crate) fn handed(b: &Brief, output: &str) -> String {
    let part = tail(output);
    let ticks = part.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(ticks.max(2) + 1);
    let head = match (b.agent(), b.state) {
        (true, _) => format!("{} şunu yazdı:", b.who),
        (_, State::Running) => format!("`{}` şu ana kadar bunu yazdı:", b.title),
        (_, State::Failed) => format!("`{}` {} ile bitti:", b.title, told(b).to_lowercase()),
        _ => format!("`{}` çıktısı:", b.title),
    };
    let cut = if part.len() < output.trim_end().len() {
        "\nÇıktının başı burada yok."
    } else {
        ""
    };
    let (head, cut) = (crate::lang::say(&head), crate::lang::say(cut));
    format!("{head}\n{fence}\n{part}\n{fence}{cut}")
}

/// The answer of a review, which is taken apart into what it found.
fn review(b: &Brief) -> bool {
    b.agent() && b.title == "Kod incelemesi" && b.state != State::Running
}
/// The findings of a review: blank lines are between them, but one inside code
/// is part of it. The file at the start of one can be opened.
fn findings(output: &str) -> impl Iterator<Item = String> {
    let mut parts = vec![String::new()];
    let mut code = false;
    for line in output.lines() {
        code ^= line.trim_start().starts_with("```");
        if line.trim().is_empty() && !code {
            parts.push(String::new());
            continue;
        }
        if let Some(part) = parts.last_mut() {
            part.push_str(line);
            part.push('\n')
        }
    }
    let parts = parts.into_iter().filter(|part| !part.is_empty());
    parts.map(|part| {
        let part = part.trim();
        let first = part.split_whitespace().next().unwrap_or_default();
        let name = first.trim_end_matches([':', ',', ';']);
        match crate::open::names_file(name) {
            true => format!("`{name}`{}", &part[name.len()..]),
            false => part.to_owned(),
        }
    })
}

impl App {
    /// The list of this computer, or of the one the chat runs on.
    pub(crate) fn task_list(&self) -> &TaskList {
        self.ssh_link().map_or(&self.list, |l| &l.list)
    }
    fn task_text(&self) -> &str {
        self.ssh_link().map_or(&self.work_input, |l| &l.input)
    }
    /// The selected job.
    fn task(&self) -> Option<&Brief> {
        let list = self.task_list();
        list.briefs.iter().find(|b| Some(b.id) == list.selected)
    }
    /// What is typed into the field runs in a shell.
    pub(crate) fn in_shell(&self) -> bool {
        self.desk.shell && self.desk.kind == Kind::Command
    }
    /// Commands can be sent to the other computer, or this is not one.
    pub(crate) fn may_work(&self) -> bool {
        self.current().ssh.is_none() || self.ssh_writable()
    }
    /// What the user kept for this project, then what its files tell.
    pub(crate) fn project_commands(&self) -> Vec<(&str, bool)> {
        let t = self.current();
        if t.ssh.is_some() {
            return Vec::new();
        }
        let dir = t.chat.cwd.to_string_lossy();
        let kept = self.prefs.commands.iter();
        let kept = kept.filter(|(of, _)| *of == dir).map(|(_, line)| &**line);
        let mut all: Vec<_> = kept.map(|line| (line, true)).collect();
        for line in self.desk.found.get(&t.chat.cwd).into_iter().flatten() {
            if all.iter().all(|(kept, _)| kept != line) {
                all.push((line, false))
            }
        }
        all
    }
    /// Looks which commands the project knows.
    fn find_commands(&self) -> Task<Msg> {
        let t = self.current();
        let dir = t.chat.cwd.clone();
        if t.ssh.is_some() || dir.as_os_str().is_empty() {
            return Task::none();
        }
        blocking(
            move || (found::look(&dir), dir),
            |(commands, dir)| Act::Found(dir, commands).into(),
        )
    }
    /// For a chat that comes into view while the panel is open, and for the page
    /// of a new one.
    pub(crate) fn commands_here(&mut self) -> Task<Msg> {
        let dir = &self.current().chat.cwd;
        let shown = self.tasks || self.starts();
        if !shown || self.desk.found.contains_key(dir) {
            return Task::none();
        }
        // Until the answer is there, nobody looks again.
        let dir = dir.clone();
        self.desk.found.insert(dir, Vec::new());
        self.find_commands()
    }
    pub(crate) fn toggle_tasks(&mut self) -> Task<Msg> {
        // Under a panel that lies over the chat nobody sees whether they are open.
        self.tasks = self.lift_panel() || !self.tasks;
        if !self.tasks {
            return focus();
        }
        Task::batch([self.find_commands(), operation::focus(FIELD)])
    }
    pub(crate) fn desk(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Kind(kind) => {
                self.desk.kind = kind;
                return operation::focus(FIELD);
            }
            Act::Shell(on) => {
                self.desk.shell = on;
                return operation::focus(FIELD);
            }
            Act::Go => {
                let text = self.task_text().trim().to_owned();
                if text.is_empty() || !self.may_work() {
                    return operation::focus(FIELD);
                }
                let shell = self.in_shell() && !text.starts_with(SHELL_SIGN);
                self.desk.sent = Some(text);
                let mut order = self.desk.kind.order();
                if shell {
                    order.push_str(&format!(" {SHELL_SIGN}"))
                }
                return self.update(Msg::RunAction(order));
            }
            Act::Run(line) => return self.update(Msg::Work(format!("/run {line}"))),
            Act::Found(dir, commands) => {
                self.desk.found.insert(dir, commands);
            }
            Act::Keep(line, keep) => return self.keep_command(line, keep),
            Act::Ask => {
                self.desk.asking = !self.desk.asking;
                return operation::focus(self.desk_field());
            }
            Act::Hand => {
                let Some(b) = self.task() else {
                    return Task::none();
                };
                let words = handed(b, &self.task_list().output);
                return self.add_to_message(&words);
            }
            Act::Copy => {
                let output = self.task_list().output.clone();
                self.mark_copied(crate::toast::Copied::Output);
                return iced::clipboard::write(output);
            }
            Act::Code(i, j) => {
                let answer = self.desk.answer.as_ref();
                let code = answer.and_then(|(_, docs)| docs.get(i)?.code(j));
                if let Some((_, code)) = code {
                    return iced::clipboard::write(code.to_owned());
                }
            }
            Act::Tree(dir) => return self.tree_ready(dir),
            Act::Fix => return self.fix_command(),
            Act::InShell => {
                let ask = self.tab().approval.take();
                if let Some(Action::Run(plan)) = ask.map(|(_, ask)| ask.action) {
                    return self.work(format!("/run {SHELL_SIGN}{}", plan.line));
                }
            }
            Act::Visit(url) => return self.update(Msg::OpenLink(url)),
        }
        Task::none()
    }
    fn keep_command(&mut self, line: String, keep: bool) -> Task<Msg> {
        let dir = self.current().chat.cwd.to_string_lossy().into_owned();
        let entry = (dir, line);
        self.prefs.commands.retain(|e| *e != entry);
        if keep {
            if self.prefs.commands.len() >= KEPT {
                self.prefs.commands.remove(0);
            }
            self.prefs.commands.push(entry)
        }
        self.save()
    }
    /// What was sent has started: the field is free again.
    /// Where the keyboard belongs in the panel.
    pub(crate) fn desk_field(&self) -> &'static str {
        if self.desk.asking { QUESTION } else { FIELD }
    }
    /// The panel stands below the chat. It gives way to a request of the assistant, but
    /// not to a question that covers the whole window anyway.
    pub(crate) fn tasks_shown(&self) -> bool {
        self.tasks && self.current().pending.is_empty()
    }
    /// It has everything below the header, and the chat is not in view.
    pub(crate) fn tasks_whole(&self) -> bool {
        self.big && self.page == Page::Chat && self.tasks_shown()
    }
    /// A question about the output as it is written. What goes along is brought into
    /// view.
    pub(crate) fn question_typed(&mut self, typed: String) -> Task<Msg> {
        if typed.len() > 3000 {
            return Task::none();
        }
        let output = self.task_list().output.clone();
        let reach = |typed: &str| Question::lines(&output, typed).ok();
        let (old, new) = (reach(&self.current().output_question), reach(&typed));
        self.tab().output_question = typed;
        let Some((_, last)) = new.filter(|_| new != old) else {
            return Task::none();
        };
        // It is counted from the end of the output.
        let below = output.trim_end().lines().count().saturating_sub(last);
        let y = (below as f32 - 1.).max(0.) * view::LINE;
        operation::scroll_to(NUMBERED, AbsoluteOffset { x: 0., y })
    }
    /// Sends it. Which lines go is said to the core: over SSH an older one does not
    /// choose them itself.
    pub(crate) fn ask_output(&mut self, job: usize, provider: &str) -> Task<Msg> {
        let typed = &self.current().output_question;
        let (_, question) = Question::ranged(typed);
        let reach = Question::lines(&self.task_list().output, typed);
        let (Ok((from, to)), false) = (reach, question.is_empty()) else {
            return Task::none();
        };
        let line = format!("/ask {provider} @output:{job}:{from}-{to} {question}");
        self.desk.asked = Some(typed.clone());
        self.work(line)
    }
    pub(crate) fn task_started(&mut self) {
        if let Some(asked) = self.desk.asked.take()
            && asked == self.current().output_question
        {
            self.desk.asking = false;
            self.tab().output_question.clear()
        }
        let Some(sent) = self.desk.sent.take() else {
            return;
        };
        let space = self.current().ssh.as_ref().map(|s| s.space.clone());
        let input = match space.and_then(|space| self.ssh.links.get_mut(&space)) {
            Some(link) => &mut link.input,
            None => &mut self.work_input,
        };
        if input.trim() == sent {
            input.clear()
        }
    }
    /// A command the user agreed to a moment ago does not ask again.
    pub(crate) fn agreed(&self, action: &Action) -> bool {
        let Action::Run(plan) = action else {
            return false;
        };
        let setup = self.sets_up(plan).map(|home| (home, plan.line.clone()));
        self.desk.agreed.contains(&plan.detail)
            || setup.is_some_and(|setup| self.desk.set_up.contains(&setup))
    }
    /// Takes note of a yes.
    pub(crate) fn agree(&mut self, action: &Action) {
        if let Action::Run(plan) = action {
            if let Some(home) = self.sets_up(plan) {
                self.desk.set_up.insert((home, plan.line.clone()));
            }
            self.desk.agreed.insert(plan.detail.clone());
        }
    }
    /// Takes the card away and puts the command back where commands are written: into
    /// the panel, or without it into the message box when nothing stands there.
    fn fix_command(&mut self) -> Task<Msg> {
        use iced::widget::text_editor::{Action as Typed, Edit};
        let Some((_, ask)) = self.tab().approval.take() else {
            return Task::none();
        };
        let Action::Run(plan) = ask.action else {
            return Task::none();
        };
        if self.tasks || !self.current().draft.is_empty() {
            self.tasks = true;
            self.desk.kind = Kind::Command;
            self.work_input = plan.line;
            return operation::focus(FIELD);
        }
        let line = std::sync::Arc::new(format!("/run {}", plan.line));
        let line = Typed::Edit(Edit::Paste(line));
        Task::batch([self.update(Msg::Edit(line)), focus()])
    }
    fn tree_ready(&mut self, dir: PathBuf) -> Task<Msg> {
        self.task_started();
        let name = dir.file_name().unwrap_or_default().to_string_lossy();
        let words = format!("{name} klasörü hazır. Sohbet orada açılırsa bu klasör değişmez.");
        self.toast(Toast::new(words).action("Orada sohbet aç", Msg::Project(Some(dir))))
    }
    /// Reads the answer of an assistant once it is complete.
    pub(crate) fn read_answer(&mut self) {
        if !self.tasks {
            return;
        }
        let Some(b) = self
            .task()
            .filter(|b| b.agent() && b.state != State::Running)
        else {
            self.desk.answer = None;
            return;
        };
        let output = &self.task_list().output;
        if self
            .desk
            .answer
            .as_ref()
            .is_some_and(|(of, _)| of == output)
        {
            return;
        }
        let review = review(b).then(|| (PathBuf::from(&b.dir), b.id));
        let docs: Vec<_> = match &review {
            Some(_) => findings(output)
                .map(|words| Doc::new(false, words))
                .collect(),
            None => vec![Doc::new(false, output.clone())],
        };
        let output = output.clone();
        if let Some((dir, job)) = review.filter(|_| self.current().ssh.is_none()) {
            let words: Vec<_> = docs.iter().map(|doc| &*doc.raw).collect();
            self.review_came(&dir, job, &words)
        }
        self.desk.answer = Some((output, docs))
    }
}
