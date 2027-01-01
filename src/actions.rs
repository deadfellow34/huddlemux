//! Shared project actions. Only callers can accept a pending proposal.
use crate::{
    archive::deeds::Deeds,
    chat::Chat,
    fork::{self, Fork},
    git::{self, History, Proposal, focus::Focus},
    jobs::{Jobs, KNOWS, Plan},
    model::Provider,
    stream::visible,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
mod rounds;
pub use rounds::{Outcome, Round};

pub type Shared = Arc<Mutex<Supervisor>>;

/// Newlines delimit a command. Spaces after the separator can be part of
/// the filename, including the last character of a Unix path.
pub fn submitted(line: &str) -> &str {
    let line = line.trim_start();
    if matches!(
        line.split_once(char::is_whitespace),
        Some(("/undo" | "/diff", _))
    ) {
        line.trim_end_matches(['\r', '\n'])
    } else {
        line.trim_end()
    }
}

pub fn command_parts(line: &str) -> (&str, &str) {
    let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    match word {
        "/undo" | "/diff" => (word, rest),
        _ => (word, rest.trim()),
    }
}

#[derive(Default)]
pub struct Supervisor {
    jobs: Jobs,
    selected: Option<usize>,
    revision: u64,
    history: History,
    auto: HashMap<PathBuf, u64>,
    deeds: Deeds,
}
#[derive(Clone, Debug)]
pub enum Action {
    Worktree(git::worktree::Worktree),
    /// Takes such a copy away again.
    Clear(git::copy::Removal),
    Run(Plan),
    Remote(String),
    Agent(Provider, bool, String),
    /// A question that goes to a copy of the chat.
    Aside(Provider, Fork, String),
    Patch(Proposal),
    Question(git::opinion::Question),
    Opinion(Box<git::opinion::Selection>),
    Review(Provider, Focus, String, String, String),
}
#[derive(Clone, Debug)]
pub struct Approval {
    pub action: Action,
    pub title: String,
    pub detail: String,
}
#[derive(Clone, Debug, Default)]
pub struct TaskList {
    pub revision: u64,
    pub rows: Vec<(usize, String, bool)>,
    /// The same jobs in parts, for a window. Not sent anywhere.
    pub briefs: Vec<crate::jobs::Brief>,
    pub output: String,
    pub active: usize,
    pub selected: Option<usize>,
}
#[derive(Clone, Debug, Default)]
pub struct Git {
    pub selection: Option<Box<git::opinion::Selection>>,
    pub status: String,
    pub files: Vec<String>,
    pub patch: String,
    pub report: String,
    pub findings: Vec<git::Finding>,
    pub target: Option<usize>,
    pub file: String,
    pub scope: String,
    pub hunk: usize,
    pub count: usize,
    pub auto: bool,
    /// The id of the commit that the patch is about. Its words are the report.
    pub commit: String,
    /// The patch was too long. It ends with the last whole file.
    pub cut: bool,
    /// The state of a repository on another computer.
    pub view: Option<Box<git::wire::View>>,
}
#[derive(Clone, Debug)]
pub enum ResultView {
    Tasks(TaskList),
    Git(Git),
    Confirm(Approval),
    Notice(String),
}
impl Supervisor {
    /// A task here runs with the program of this assistant.
    pub(crate) fn uses(&self, provider: crate::model::Provider) -> bool {
        let mut all = self.jobs.jobs.iter();
        all.any(|job| job.brief().works_with(provider))
    }
    // A refresh queued before an explicit selection must not switch the output back.
    pub fn refresh(&mut self) -> TaskList {
        self.list(self.selected)
    }
    fn list(&mut self, n: Option<usize>) -> TaskList {
        self.jobs.poll();
        let selected = n.or_else(|| self.jobs.jobs.last().map(|j| j.id));
        self.selected = selected;
        self.revision += 1;
        TaskList {
            revision: self.revision,
            rows: self
                .jobs
                .jobs
                .iter()
                .rev()
                .map(|j| {
                    (
                        j.id,
                        format!("{} · {}", j.summary(), j.dir.display()),
                        j.child.is_some(),
                    )
                })
                .collect(),
            briefs: self.jobs.jobs.iter().rev().map(|j| j.brief()).collect(),
            active: self.jobs.running(),
            output: self
                .jobs
                .jobs
                .iter()
                .find(|j| Some(j.id) == selected)
                .map(|j| j.text())
                .unwrap_or_default(),
            selected,
        }
    }
    /// No task runs in this folder, so it may go.
    pub fn clears(&self, dir: &std::path::Path) -> Result<(), String> {
        let here = |j: &crate::jobs::Job| j.child.is_some() && j.dir.starts_with(dir);
        if self.jobs.jobs.iter().any(here) {
            return Err("Bu kopyada bir görev çalışıyor. Önce onu durdur.".into());
        }
        Ok(())
    }
    pub fn execute(&mut self, chat: &Chat, action: Action) -> Result<ResultView, String> {
        let dir = &chat.cwd;
        match action {
            Action::Remote(_) => {
                return Err("SSH kararı yalnızca uzak bilgisayarda uygulanır.".into());
            }
            Action::Worktree(plan) => return plan.apply(dir).map(ResultView::Notice),
            Action::Clear(plan) => {
                self.clears(plan.path())?;
                return plan.apply().map(ResultView::Notice);
            }
            Action::Run(plan) => self.jobs.run(plan)?,
            Action::Agent(provider, api, prompt) => {
                self.jobs.agent(chat, provider, api, &prompt, false)?
            }
            Action::Aside(provider, from, prompt) => {
                self.jobs.aside(chat, provider, &from, &prompt)?
            }
            Action::Question(question) => {
                question.verify(chat)?;
                self.jobs
                    .agent(chat, question.provider, true, &question.prompt, false)?
            }
            Action::Opinion(choice) => {
                let prompt = choice.verified(chat)?;
                self.jobs
                    .agent(chat, choice.provider, true, &prompt, true)?
            }
            Action::Review(p, focus, scope, patch, report) => {
                let prompt = git::reviewed_prompt(dir, focus, &scope, &patch, &report)?;
                self.jobs.agent(chat, p, false, &prompt, true)?
            }
            Action::Patch(plan) => return self.history.commit(plan).map(ResultView::Notice),
        }
        Ok(ResultView::Tasks(self.list(None)))
    }
    pub fn command(&mut self, chat: &Chat, line: &str) -> Result<ResultView, String> {
        let dir = &chat.cwd;
        let (cmd, arg) = command_parts(line);
        let ask = |title: &str, detail: String, action| {
            Ok(ResultView::Confirm(Approval {
                title: title.into(),
                detail: visible(&detail),
                action,
            }))
        };
        match cmd {
            "/worktree" => {
                let plan = git::worktree::Worktree::prepare(dir, arg)?;
                ask(
                    "Yeni Git çalışma ağacı",
                    plan.detail(),
                    Action::Worktree(plan),
                )
            }
            "/run" => {
                let plan = Plan::new(dir, arg)?;
                let detail = if let Some(v) = crate::json::parse(plan.detail.as_bytes()) {
                    let args = v["argv"]
                        .items()
                        .iter()
                        .enumerate()
                        .map(|(i, a)| format!("  [{i}]  {}", a.encode()))
                        .collect::<Vec<_>>()
                        .join("\n");
                    format!(
                        "Program    {}\nDizin      {}\n\nArgümanlar\n{args}\nYazma kilitleri · {}",
                        v["program"].text(),
                        v["cwd"].text(),
                        v["writes"].encode()
                    )
                } else {
                    return Err("Komut önizlemesi geçersiz.".into());
                };
                ask("Yerel komut", detail, Action::Run(plan))
            }
            "/ask" => {
                let question = git::opinion::Question::from_jobs(chat, arg, &self.jobs)?;
                let text = format!(
                    "Bu bilgisayar · {} API · {} · Ücretlenebilir · Araçsız\n{}",
                    question.provider,
                    question.provider.key(),
                    question.prompt
                );
                ask("Yan soru", text, Action::Question(question))
            }
            "/agent" => {
                let (p, prompt) = arg
                    .split_once(' ')
                    .ok_or("/agent codex|claude [--api] GÖREV")?;
                let p = Provider::parse(p)?;
                if matches!(p, Provider::Acp(_)) {
                    return Err(
                        "Bu ACP profilinde salt okunur arka plan desteği doğrulanamadı.".into(),
                    );
                }
                let (api, prompt) = prompt
                    .strip_prefix("--api ")
                    .map_or((false, prompt), |s| (true, s));
                if prompt.is_empty() || prompt.len() > 96 * 1024 {
                    return Err("Görev 1 bayt ile 96 KiB arasında olmalı.".into());
                }
                let along = prompt.strip_prefix(KNOWS).filter(|_| !api);
                if let Some(prompt) = along.and_then(|p| p.strip_prefix(' ')) {
                    let from = fork::whole(chat, p)?;
                    let detail = format!(
                        "{p} · Bu sohbetin tamamı gider, abonelik kotandan harcanır · Yalnızca okur\n{prompt}"
                    );
                    return ask("Yan soru", detail, Action::Aside(p, from, prompt.into()));
                }
                ask(
                    "Bağımsız ajan",
                    format!(
                        "{p} · {}\n{prompt}",
                        if api {
                            "API · Ücretlenebilir"
                        } else {
                            "Abonelik · Sınırlı araçlar"
                        }
                    ),
                    Action::Agent(p, api, prompt.into()),
                )
            }
            "/output" | "/agents" | "/wait" | "/stop" => {
                let id = if arg.is_empty() {
                    None
                } else {
                    let i = self.jobs.index(arg)?;
                    Some(self.jobs.jobs[i].id)
                };
                if cmd == "/stop" {
                    let i = self.jobs.index(arg)?;
                    self.jobs.stop_at(i)
                }
                Ok(ResultView::Tasks(self.list(id)))
            }
            "/undo" | "/redo" => {
                let plan = self.history.prepare(dir, arg, cmd == "/redo")?;
                let detail = format!(
                    "Kendi değişiklikleriniz de etkilenebilir. Hazırlık alanı korunur.\n{}",
                    plan.patch()
                );
                ask(plan.label(), detail, Action::Patch(plan))
            }
            "/review" if arg.starts_with("auto ") => {
                if arg == "auto on" {
                    self.auto
                        .insert(dir.clone(), crate::cache::hash(git::diff(dir, "")?));
                } else if arg == "auto off" {
                    self.auto.remove(dir);
                } else {
                    return Err("/review auto on|off".into());
                }
                self.git(dir, "", true)
            }
            "/review" => {
                let (p, scope) = arg.split_once(' ').unwrap_or((arg, ""));
                if let Ok(p) = Provider::parse(p) {
                    let (focus, scope) = Focus::split(scope)?;
                    if scope == "--turn" || scope.starts_with("--select") {
                        let selection = git::opinion::Selection::open(chat, p, scope)?;
                        let of = scope.split(' ').nth(1).unwrap_or_default();
                        return Ok(ResultView::Git(Git {
                            selection: Some(Box::new(selection)),
                            scope: of.into(),
                            ..Default::default()
                        }));
                    }
                    let patch = git::diff(dir, scope)?;
                    if patch.is_empty() {
                        return Err("İncelenecek fark yok.".into());
                    }
                    let report = git::review(&patch);
                    let info = git::review_detail(dir, p, focus, scope, &patch, &report)?;
                    ask(
                        "Uzak kod incelemesi",
                        format!("{info}\n{patch}"),
                        Action::Review(p, focus, scope.into(), patch, report),
                    )
                } else {
                    self.git(dir, arg, true)
                }
            }
            "/git" if arg == "--all" => self.look(dir),
            "/git" | "/diff" => self.git(dir, arg, false),
            _ => Err("Bilinmeyen görev.".into()),
        }
    }
    pub fn jump(
        &self,
        dir: &Path,
        scope: &str,
        file: &str,
        line: usize,
        hunk: usize,
    ) -> Result<ResultView, String> {
        // Without a scope the file would be looked for with a blank before it.
        let scope = if scope.is_empty() { "--" } else { scope };
        let ResultView::Git(mut git) = self.git(dir, &format!("{scope} {file}"), false)? else {
            unreachable!()
        };
        if !git::inspect_patch(&git.patch)
            .1
            .iter()
            .any(|f| f.file == file && f.line == line && f.hunk == hunk)
        {
            return Err("Fark değişti. Yeniden incele.".into());
        }
        git.hunk = hunk;
        git.target = Some(line);
        Ok(ResultView::Git(git))
    }
    pub fn automatic(&mut self, dir: &Path) -> Result<Option<String>, String> {
        let Some(prev) = self.auto.get_mut(dir) else {
            return Ok(None);
        };
        let diff = git::diff(dir, "")?;
        let hash = crate::cache::hash(&diff);
        if *prev == hash {
            return Ok(None);
        }
        *prev = hash;
        Ok(Some(git::review(&diff)))
    }
    /// What a commit changed.
    pub fn show(&self, dir: &Path, id: &str) -> Result<ResultView, String> {
        let shown = git::log::show(dir, id)?;
        Ok(ResultView::Git(Git {
            commit: id.into(),
            report: shown.body,
            patch: shown.patch,
            cut: shown.cut,
            auto: self.auto.contains_key(dir),
            ..Default::default()
        }))
    }
    /// Everything the current branch changed since `base`, which `git::log::whole` told.
    pub fn since(&self, dir: &Path, base: &str) -> Result<ResultView, String> {
        let shown = git::log::show_since(dir, base)?;
        Ok(ResultView::Git(Git {
            commit: base.into(),
            patch: shown.patch,
            cut: shown.cut,
            auto: self.auto.contains_key(dir),
            ..Default::default()
        }))
    }
    /// The lines of one changed file, by its path from the root of the repository. A file
    /// without lines gets a sentence as its report.
    pub fn file(&self, dir: &Path, path: &str) -> Result<ResultView, String> {
        let status = git::status::status(dir)?;
        let change = status.changes.iter().find(|c| c.path == path);
        let text = match change {
            Some(change) => git::status::file_diff(dir, change)?,
            None => git::status::SAME.into(),
        };
        let (patch, report) = if text.starts_with("diff --git ") {
            (text, String::new())
        } else {
            (String::new(), text)
        };
        Ok(ResultView::Git(Git {
            file: path.into(),
            patch,
            report,
            auto: self.auto.contains_key(dir),
            view: Some(Box::new(git::wire::View::of(status, dir))),
            ..Default::default()
        }))
    }
    /// Adds the state of the repository to an answer that leaves this computer. `past` asks
    /// for the commits after so many newer ones. An answer without the state is still one.
    pub fn view(&self, dir: &Path, result: &mut ResultView, past: Option<u32>) {
        let ResultView::Git(git) = result else {
            return;
        };
        if git.selection.is_none() && git.view.is_none() {
            git.view = git::wire::View::read(dir, past).ok().map(Box::new)
        }
    }
    /// Adds what the chat has done itself to an answer that has the state of the repository
    /// of `dir`, or why that is not known.
    pub fn mine(&mut self, chat: &Chat, dir: &Path, result: &mut ResultView) {
        if let ResultView::Git(git) = result
            && let Some(view) = &mut git.view
        {
            let status = view.here(dir);
            view.mine = Some(status.and_then(|status| self.deeds.mine(chat, &status)))
        }
    }
    /// The repositories below the folder of a chat that is in none.
    pub fn nested(&mut self, chat: &Chat) -> Vec<git::nested::Nested> {
        self.deeds.nested(chat)
    }
    /// Everything that is not committed, for a page that shows all of it. What cannot be read
    /// must not take the rest along.
    fn look(&self, dir: &Path) -> Result<ResultView, String> {
        let status = git::status::status(dir)?;
        let (line, files) = git::files(dir).unwrap_or_default();
        let told = git::status::uncommitted(&status);
        let (patch, cut) = told.unwrap_or_else(|_| (String::new(), true));
        Ok(ResultView::Git(Git {
            status: line,
            files,
            count: patch.lines().filter(|l| l.starts_with("@@ ")).count(),
            hunk: 1,
            patch,
            cut,
            scope: "--all".into(),
            auto: self.auto.contains_key(dir),
            view: Some(Box::new(git::wire::View::whole(status, dir))),
            ..Default::default()
        }))
    }
    fn git(&self, dir: &Path, arg: &str, review: bool) -> Result<ResultView, String> {
        let (status, files) = git::files(dir)?;
        let mut data = Git {
            status,
            files,
            auto: self.auto.contains_key(dir),
            ..Default::default()
        };
        if matches!(arg, "log" | "stat" | "status") {
            data.report = git::info(dir, arg)?
        } else {
            let (mode, path) = arg.split_once(' ').unwrap_or((arg, ""));
            if matches!(mode, "--staged" | "--all" | "--branch" | "--") {
                data.scope = mode.into();
                data.file = path.into()
            } else {
                data.file = arg.into()
            }
            data.patch = git::diff(dir, arg)?;
            data.count = data.patch.lines().filter(|l| l.starts_with("@@ ")).count();
            data.hunk = 1;
            if review {
                (data.report, data.findings) = git::inspect_patch(&data.patch)
            }
        }
        Ok(ResultView::Git(data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{git::fixture::Repo, json};

    #[test]
    fn a_look_brings_all_that_somebody_would_read() {
        let r = Repo::new();
        r.write("a.txt", "bir\n2\nüç\n");
        r.write("yeni.txt", "x\n");
        r.write("rapor.pdf", "%PDF-1.4\n");
        // More than the plain list of names and the plain patch can take.
        let long = "satır\n".repeat(500_000);
        r.write("alt/b.txt", &long);
        let work = Supervisor::default();
        let Ok(ResultView::Git(git)) = work.look(&r.dir) else {
            panic!("no look")
        };
        assert!(git::diff(&r.dir, "--all").is_err() && !git.cut);
        for part in ["\n+2\n", "diff --git a/yeni.txt", "ortak-long 500000 3\n"] {
            assert!(git.patch.contains(part), "{part}");
        }
        assert!(!git.patch.contains("rapor.pdf"));
        assert_eq!((git.count, &*git.scope, git.files.len()), (2, "--all", 4));
        assert_eq!(git.view.unwrap().status.changes.len(), 4);
    }

    #[test]
    fn an_answer_for_another_computer_tells_what_the_chat_did() {
        let r = Repo::new();
        r.write("yeni.txt", "x\n");
        r.write("başka.txt", "von jemand anderem\n");
        let logs = Repo::new();
        let file = json::quote(r.dir.join("yeni.txt").to_str().unwrap());
        let call = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"t1","name":"Write","input":{{"file_path":{file}}}}}]}},"timestamp":"2026-12-20T07:40:01.250Z"}}"#
        );
        logs.write("sohbet-1.jsonl", &(call + "\n"));
        let mut chat = Chat::new(Provider::Claude, None).unwrap();
        (chat.id, chat.cwd) = (Some("sohbet-1".into()), r.dir.clone());
        let mut work = Supervisor::default();
        work.deeds
            .read(&logs.dir.join("sohbet-1.jsonl"), &chat)
            .unwrap();
        let mut told = |chat: &Chat| {
            let mut result = work.look(&r.dir).unwrap();
            work.mine(chat, &r.dir, &mut result);
            let ResultView::Git(git) = result else {
                panic!("no look")
            };
            // As the other computer reads it: without the folders of this one.
            let text = git.view.unwrap().write();
            assert!(!text.contains(r.dir.to_str().unwrap()));
            let view = json::parse(text.as_bytes()).unwrap();
            git::wire::View::parse(&view).unwrap().mine.unwrap()
        };
        assert_eq!(told(&chat).unwrap().files, ["yeni.txt"]);
        // Whoever cannot be told hears why.
        chat.id = Some("no-such-chat-anywhere".into());
        assert!(told(&chat).unwrap_err().contains("kaydı bulunamadı"));
    }

    #[test]
    fn a_finding_of_the_plain_review_leads_to_its_line() {
        let r = Repo::new();
        r.write("a.txt", "bir\niki\nüç\ndebugger;\n");
        let work = Supervisor::default();
        for scope in ["", "--", "--all"] {
            let found = work.jump(&r.dir, scope, "a.txt", 4, 1);
            let Ok(ResultView::Git(git)) = found else {
                panic!("{scope:?}: {:?}", found.err())
            };
            assert_eq!((git.target, git.file.as_str()), (Some(4), "a.txt"));
            assert!(git.patch.contains("+debugger;"));
        }
        assert!(work.jump(&r.dir, "", "a.txt", 3, 1).is_err());
    }
}
