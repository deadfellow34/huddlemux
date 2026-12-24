use super::*;
use crate::work::{Action, Approval, Git, ResultView, TaskList};
use huddlemux_core::{
    git::{
        self,
        focus::{self, Focus},
    },
    jobs::Brief,
    model::{Provider, safe},
    remote::bridge::work as bridge,
};
const BLIND: &str = "Uzak bilgisayardaki Huddlemux incelemede konu seçimini bilmiyor, inceleme başlatılmadı. Orada Huddlemux’u güncelle ya da konu olarak Genel’i seç.";
const ANSWER: &str = "Önce bekleyen isteği yanıtla.";
const LATER: &str = "Önceki istek sürüyor. Bitince yeniden dene.";

/// Whether a request was made on the Git page. The host is not told.
const HERE: &str = "here";

/// Whether a host knows what `Focus` puts into a command. 0.10.0 does and does
/// not say so.
pub(super) fn focuses(hello: &Value) -> bool {
    let told = items(&hello["features"]).iter();
    told.into_iter().any(|f| f == focus::FEATURE) || hello["version"] == "0.10.0"
}
/// What a host says it can do.
pub(super) fn features(hello: &Value) -> Vec<String> {
    let words = items(&hello["features"]).iter().filter_map(Value::as_str);
    let words = words.filter(|word| word.len() <= 64);
    words.take(256).map(str::to_owned).collect()
}
impl Link {
    /// The folder of the project for the eyes. `dir` stays as the host named it.
    pub(crate) fn place(&self) -> String {
        huddlemux_core::editors::plain(&self.dir)
    }
    /// The way to it, and the name of its computer.
    pub(crate) fn road(&self) -> Arc<Pipe> {
        self.pipe.clone()
    }
    pub(crate) fn computer(&self) -> String {
        self.profile.id()
    }
    pub(crate) fn knows(&self, feature: &str) -> bool {
        self.features.iter().any(|word| word == feature)
    }
    /// Why something cannot be asked for there yet, with what to do about it.
    pub(crate) fn behind(&self, what: &str) -> String {
        let version: String = self.version.chars().take(20).collect();
        let help = install::hint();
        format!("Uzak bilgisayardaki Huddlemux ({version}) {what}. {help}")
    }
    /// Git can be read there, which an older host does only while writing is allowed.
    pub(crate) fn reads_git(&self) -> bool {
        !self.pipe.closed() && (self.write || self.knows(bridge::LOOKS))
    }
    fn takes(&self, command: &Value) -> bool {
        let word = |key: &str| command[key].as_str().unwrap_or_default();
        match bridge::looks(word("action"), word("line")) {
            true => self.reads_git(),
            false => self.write && !self.pipe.closed(),
        }
    }
}
fn data(v: &Value, k: &str) -> String {
    safe(v[k].as_str().unwrap_or(""))
}
pub(super) fn tasks(v: &Value) -> TaskList {
    let rows: Vec<_> = items(&v["rows"])
        .iter()
        .filter_map(|row| {
            Some((
                row[0].as_u64()? as usize,
                clean(row[1].as_str()?),
                row[2].as_bool()?,
            ))
        })
        .collect();
    let briefs = rows.iter();
    let briefs = briefs.map(|(id, text, running)| Brief::read(*id, text, *running));
    TaskList {
        briefs: briefs.collect(),
        revision: number(v, "revision"),
        active: number(v, "active") as usize,
        output: data(v, "output"),
        selected: v["selected"]
            .as_u64()
            .filter(|n| *n != 0)
            .map(|n| n as usize),
        rows,
    }
}
pub(super) fn view(v: &Value) -> Result<Box<ResultView>, String> {
    Ok(Box::new(match v["type"].as_str() {
        Some("git") => {
            let patch = data(v, "patch");
            let report = data(v, "report");
            let findings = if report.is_empty() {
                vec![]
            } else {
                git::inspect_patch(&patch).1
            };
            ResultView::Git(Git {
                selection: if let Some(p) = v.get("selection") {
                    let mut lines = Vec::new();
                    for line in items(&p["lines"]) {
                        let side = match line["side"].as_str() {
                            Some("+") => '+',
                            Some("-") => '-',
                            _ => return Err("Satır doğrulanamadı.".into()),
                        };
                        lines.push(git::opinion::Line {
                            path: get(line, "path"),
                            side,
                            number: number(line, "number") as usize,
                            body: data(line, "body"),
                        })
                    }
                    let mut selection = git::opinion::Selection::remote(
                        get(p, "ticket"),
                        Provider::parse(&get(p, "provider"))?,
                        lines,
                    )?;
                    // Hosts up to 0.9.3 do not tell.
                    selection.skipped = number(p, "skipped") as usize;
                    Some(Box::new(selection))
                } else {
                    None
                },
                status: data(v, "status"),
                files: items(&v["files"])
                    .iter()
                    .filter_map(Value::as_str)
                    .map(clean)
                    .collect(),
                patch,
                report,
                findings,
                scope: get(v, "scope"),
                file: get(v, "file"),
                count: number(v, "count") as usize,
                hunk: number(v, "hunk") as usize,
                target: v["target"].as_u64().filter(|&n| n > 0).map(|n| n as usize),
                auto: v["auto"] == true,
                commit: get(v, "commit"),
                cut: v["cut"] == true,
                view: huddlemux_core::json::parse(v["state"].to_string().as_bytes())
                    .and_then(|state| git::wire::View::parse(&state))
                    .map(Box::new),
            })
        }
        Some("confirm") => {
            let token = get(v, "proposal");
            let detail = data(v, "detail");
            if token.len() != 24 || detail.is_empty() || detail.len() > 96 * 1024 {
                return Err("İşlem ayrıntısı doğrulanamadı.".into());
            }
            ResultView::Confirm(Approval {
                title: format!(
                    "SSH · {}",
                    get(v, "title").replace("Yerel komut", "Uzak komut")
                ),
                detail,
                action: Action::Remote(token),
            })
        }
        Some("notice") => ResultView::Notice(get(v, "notice")),
        _ => return Err("SSH görev yanıtı doğrulanamadı.".into()),
    }))
}
/// It changes nothing over there, so the last one pressed may wait for its turn.
fn looks(command: &Value) -> bool {
    let line = command["line"].as_str().unwrap_or_default();
    let word = line.split_whitespace().next();
    let asks = |action: &str| command["action"] == action;
    let reads = matches!(word, Some("/git" | "/diff" | "/review"));
    let nested = asks(bridge::NESTED);
    asks("jump") || asks("file") || asks("show") || asks("since") || nested || reads
}
impl Target {
    /// Whether the last request was made on the Git page. Its answer does not bring
    /// anybody back who has left the page since.
    pub(crate) fn asked_on_git(&self) -> bool {
        self.sent[HERE] == true
    }
    /// Nothing comes of the last request but something to read. A review by another
    /// assistant leads to a question.
    pub(crate) fn only_looks(&self) -> bool {
        let line = self.sent["line"].as_str().unwrap_or_default();
        let mut words = line.split_whitespace();
        match (words.next(), words.next()) {
            (Some("/review"), Some(who)) if Provider::parse(who).is_ok() => false,
            (Some("/agents" | "/output"), _) => true,
            _ => looks(&self.sent),
        }
    }
    /// The last request carried something out that the user had agreed to.
    pub(crate) fn changed(&self) -> bool {
        self.sent["allow"] == true
    }
    /// The host is asked for something, or will be as soon as it has answered.
    pub(crate) fn asks(&self) -> bool {
        self.working || self.next.is_some()
    }
}
impl App {
    /// Asks for what was pressed while the last answer was on its way. The page looks by
    /// itself only when nothing was.
    pub(super) fn ssh_next(&mut self, id: u64) -> Task<Msg> {
        let t = self.tabs.iter_mut().find(|t| t.id == id);
        // What waits goes on waiting while the user is asked something.
        let next = t.and_then(|t| match t.approval {
            Some(_) => None,
            None => t.ssh.as_mut()?.next.take(),
        });
        let t = self.current();
        let takes = |command: &Value| self.ssh_link().is_some_and(|l| l.takes(command));
        match next {
            Some((command, git)) if t.id == id && t.approval.is_none() && takes(&command) => {
                self.ssh_work(command, git)
            }
            _ => match self.far_seeks(id) {
                Some(task) => task,
                None => self.far_due(id),
            },
        }
    }
    /// Carries out a typed command. One that the other computer cannot be asked for now
    /// stays in the message box.
    pub(crate) fn slash_typed(&mut self, line: &str) -> Task<Msg> {
        let t = self.tab();
        let (id, draft) = (t.id, std::mem::take(&mut t.draft));
        if let Some(link) = &mut t.ssh {
            link.typed = Some(draft);
            // Why it was not carried out the last time.
            if [ANSWER, LATER].contains(&&*t.error) {
                t.error.clear()
            }
        }
        let task = self.slash(line);
        let t = self.tabs.iter_mut().find(|t| t.id == id);
        if let Some(link) = t.and_then(|t| t.ssh.as_mut()) {
            link.typed = None
        }
        task
    }
    /// Puts a typed command back into the message box. False when it was pressed somewhere.
    fn untype(&mut self) -> bool {
        let t = self.tab();
        let typed = t.ssh.as_mut().and_then(|link| link.typed.take());
        typed.map(|draft| t.draft = draft).is_some()
    }
    /// Tells why nothing was asked, where the user is looking.
    fn work_refused(&mut self, why: &str) {
        let here = !self.untype() && self.git_seen();
        let t = self.tab();
        let place = if here { &mut t.git_error } else { &mut t.error };
        *place = why.into();
    }
    pub fn ssh_work(&mut self, mut command: Value, git: bool) -> Task<Msg> {
        if !self.ssh_link().is_some_and(|l| l.takes(&command)) {
            self.untype();
            self.tab().error="Önce mesaj kutusunun üstünden yazmayı aç. Komutlar ve değişiklikler yine ayrıca sorulur.".into();
            self.page = Page::Chat;
            return Task::none();
        }
        let tab = self.current();
        // The files can be looked at whoever works on the chat.
        let word = |key: &str| command[key].as_str().unwrap_or_default();
        let reads = bridge::looks(word("action"), word("line"));
        let own = |s: &&Target| reads || s.terminal.is_empty();
        let Some(s) = tab.ssh.as_ref().filter(own) else {
            self.untype();
            return self.ssh_unsupported();
        };
        let asked = tab.approval.is_some() || tab.waiting();
        if command[HERE].is_null() {
            command[HERE] = json!(self.git_seen())
        }
        // Which repository of the project it is about. A request that has waited may still name
        // the one from before.
        let nested = tab
            .nested()
            .filter(|_| git && command["action"] != bridge::NESTED);
        match nested.map(|name| json!(name)) {
            Some(name) => command["repo"] = name,
            None => drop(command.as_object_mut().map(|words| words.remove("repo"))),
        }
        if s.working && looks(&command) {
            self.tab().ssh.as_mut().unwrap().next = Some((command, git));
            return Task::none();
        }
        if s.working || asked {
            self.work_refused(if asked { ANSWER } else { LATER });
            return Task::none();
        }
        let (id, turn, bin) = (tab.id, tab.turn, tab.chat.connection.provider().bin());
        let sent = command.clone();
        if let Some(words) = command.as_object_mut() {
            words.remove(HERE);
        }
        // Hosts up to 0.9.3 tell names only and overlook this.
        command["state"] = json!(git);
        command["op"] = json!("work");
        command["tab"] = json!(id);
        command["turn"] = json!(turn);
        command["provider"] = json!(bin);
        let s = self.tab().ssh.as_mut().unwrap();
        (s.working, s.sent) = (true, sent);
        self.ssh_request(id, Op::Work(git), command)
    }
    pub fn ssh_command(&mut self, line: String) -> Task<Msg> {
        // A host that does not know the word would call the whole command wrong.
        if Focus::chosen(&line) && self.ssh_link().is_some_and(|l| !l.focus) {
            self.work_refused(BLIND);
            return Task::none();
        }
        let git = matches!(
            line.split_whitespace().next(),
            Some("/git" | "/diff" | "/review" | "/undo" | "/redo")
        );
        self.ssh_work(json!({"action":"command","line":line}), git)
    }
    pub fn ssh_resolve(&mut self, id: u64, key: u64, allow: bool) -> Task<Msg> {
        let t = self.tab();
        if t.id != id || t.approval.as_ref().is_none_or(|(k, _)| *k != key) {
            return Task::none();
        }
        let Some((
            _,
            Approval {
                action: Action::Remote(token),
                ..
            },
        )) = t.approval.take()
        else {
            return Task::none();
        };
        let task = self.ssh_work(
            json!({"action":"resolve","proposal":token,"allow":allow}),
            self.git_seen(),
        );
        // It could not be asked, so no answer calls what waits.
        if let Some(s) = self.tab().ssh.as_mut().filter(|s| !s.working) {
            s.next = None
        }
        task
    }
}
