//! Another computer without a network, for tests and pictures. The requests of
//! the app take the way they take over SSH. A folder of this computer answers
//! them with the same work that a host does.
use super::*;
use huddlemux_core::actions::{Action, Git, ResultView, Supervisor};
use huddlemux_core::remote::bridge::{
    errands::{self, Errands, Tools},
    work::NESTED,
};
use std::path::{Path, PathBuf};

struct Host {
    errands: Errands,
    roads: huddlemux_core::remote::bridge::roads::Roads,
    work: Supervisor,
    loans: huddlemux_core::remote::bridge::fetch::Loans,
    tree: huddlemux_core::remote::bridge::tree::Tree,
    turns: huddlemux_core::remote::bridge::turns::Turns,
    copies: huddlemux_core::remote::bridge::copies::Copies,
    dir: PathBuf,
    /// It knows no more than 0.9.3 did.
    old: bool,
    /// Waits for a yes.
    asked: Option<(Chat, Action)>,
}
impl Host {
    fn command(&mut self, chat: &Chat, line: &str) -> Result<ResultView, String> {
        if !self.old {
            return self.work.command(chat, line);
        }
        // It sent the lines of all files that Git knew, and nothing about a new one.
        let known = |path: &str| {
            let mut git = std::process::Command::new("git");
            let git = git
                .current_dir(&self.dir)
                .args(["ls-files", "--error-unmatch", path]);
            git.output().is_ok_and(|out| out.status.success())
        };
        let new = line
            .strip_prefix("/diff --all ")
            .is_some_and(|path| !known(path));
        let line = if line == "/git --all" {
            "/diff --all"
        } else {
            line
        };
        let mut result = self.work.command(chat, line)?;
        if let ResultView::Git(git) = &mut result
            && new
        {
            git.patch.clear()
        }
        Ok(result)
    }
    /// The newest commit and the first file that changed are the work of the chat.
    fn own(&self, dir: &Path, asked: bool, result: &mut ResultView) {
        if let ResultView::Git(git) = result
            && let Some(view) = git.view.as_mut().filter(|_| asked)
        {
            let files = view.status.changes.iter().map(|c| c.path.clone());
            view.mine = Some(Ok(huddlemux_core::git::mine::Mine {
                commits: huddlemux_core::git::log::log(dir, 0, 1).unwrap_or_default(),
                files: files.take(1).collect(),
            }))
        }
    }
    fn answer(&mut self, v: &Value) -> Result<Value, String> {
        let words = |key: &str| v[key].as_str().unwrap_or_default();
        let count = |key: &str| v[key].as_u64().unwrap_or_default() as usize;
        if words("op") == huddlemux_core::remote::bridge::fetch::FEATURE {
            let v = v.to_string();
            let v = huddlemux_core::json::parse(v.as_bytes()).unwrap();
            let told = self.loans.request(&v, &self.dir, &|| None)?;
            return Ok(serde_json::from_str(&told).unwrap());
        }
        if words("op") == errands::FEATURE {
            let mut dir = self.dir.clone();
            if let Some(name) = v["repo"].as_str() {
                let none = huddlemux_core::git::status::NONE;
                dir = huddlemux_core::git::nested::place(&dir, name).ok_or(none)?
            }
            let v = v.to_string();
            let v = huddlemux_core::json::parse(v.as_bytes()).unwrap();
            let told = self.errands.answer(&v, &dir, true, false)?;
            return Ok(serde_json::from_str(&told).unwrap());
        }
        if words("op") == huddlemux_core::remote::bridge::tree::FEATURE {
            let v = v.to_string();
            let v = huddlemux_core::json::parse(v.as_bytes()).unwrap();
            let told = self.tree.at_once(&v, &self.dir, &mut self.loans)?;
            return Ok(serde_json::from_str(&told).unwrap());
        }
        if words("op") == huddlemux_core::remote::bridge::turns::FEATURE {
            let v = v.to_string();
            let v = huddlemux_core::json::parse(v.as_bytes()).unwrap();
            let told = self.turns.at_once(&v, &self.dir, true)?;
            return Ok(serde_json::from_str(&told).unwrap());
        }
        if words("op") == huddlemux_core::remote::bridge::copies::FEATURE {
            let v = v.to_string();
            let v = huddlemux_core::json::parse(v.as_bytes()).unwrap();
            let told = self.copies.at_once(&v, &self.dir, true)?;
            return Ok(serde_json::from_str(&told).unwrap());
        }
        if words("op") == huddlemux_core::remote::bridge::branch::FEATURE {
            return Ok(json!({"can":true}));
        }
        if words("op") == "grant" {
            return Ok(json!({"write":v["write"]}));
        }
        if words("op") == huddlemux_core::remote::bridge::roads::FEATURE {
            let v = v.to_string();
            let v = huddlemux_core::json::parse(v.as_bytes()).unwrap();
            let told = self.roads.answer(&v, &self.dir)?;
            return Ok(serde_json::from_str(&told).unwrap());
        }
        if words("op") == huddlemux_core::remote::bridge::rounds::FEATURE {
            let v = v.to_string();
            let v = huddlemux_core::json::parse(v.as_bytes()).unwrap();
            let told = huddlemux_core::remote::bridge::rounds::answer(
                &mut self.work,
                &v,
                &self.dir,
                None,
            )?;
            return Ok(serde_json::from_str(&told).unwrap());
        }
        if words("op") == "fs" {
            let v = v.to_string();
            let v = huddlemux_core::json::parse(v.as_bytes()).unwrap();
            let told = huddlemux_core::ops::fs_answer(&self.dir, &v)?;
            return Ok(serde_json::from_str(&told).unwrap());
        }
        if words("op") == "staged-secrets" {
            let told = huddlemux_core::git::leaks::staged(&self.dir)?.encode();
            return Ok(serde_json::from_str(&told).unwrap());
        }
        let conn = provider(words("provider")).ok_or("Asistan yok.")?;
        let project = self.dir.clone();
        let mut chat = Chat::at(conn, project.clone(), None)?;
        if words("action") == NESTED && !self.old {
            let rows = self.work.nested(&chat);
            let rows = rows.iter().map(|one| one.write());
            let rows = rows.map(|one| serde_json::from_str::<Value>(&one).unwrap());
            return Ok(json!({"type":NESTED,"rows":rows.collect::<Vec<_>>()}));
        }
        if let Some(name) = v["repo"].as_str() {
            let none = huddlemux_core::git::status::NONE;
            chat.cwd = huddlemux_core::git::nested::place(&project, name).ok_or(none)?
        }
        let dir = chat.cwd.clone();
        let mut result = match words("action") {
            "command" => self.command(&chat, words("line"))?,
            "jump" => {
                let (scope, file) = (words("scope"), words("file"));
                let (line, hunk) = (count("line"), count("hunk"));
                self.work.jump(&dir, scope, file, line, hunk)?
            }
            "resolve" => {
                let (chat, action) = self.asked.take().ok_or("Soru yok.")?;
                if v["allow"] == true {
                    self.work.execute(&chat, action)?
                } else {
                    ResultView::Notice("İzin verilmedi.".into())
                }
            }
            "file" if !self.old => self.work.file(&dir, words("path"))?,
            "show" if !self.old => self.work.show(&dir, words("commit"))?,
            "since" if !self.old => self.work.since(&dir, words("commit"))?,
            _ => return Err("Bu bilgisayar yalnızca Git sorularını yanıtlar.".into()),
        };
        if v["state"] == true && !self.old {
            let past = (words("line") == "/git log").then(|| count("skip") as u32);
            self.work.view(&dir, &mut result, past);
            self.own(&dir, v["mine"] == true, &mut result)
        }
        const TOKEN: &str = "abcdefghijklmnopqrstuvwx";
        Ok(match result {
            ResultView::Notice(words) => json!({"type":"notice","notice":words}),
            ResultView::Confirm(a) => {
                self.asked = Some((chat, a.action));
                json!({"type":"confirm","title":a.title,"detail":a.detail,"proposal":TOKEN})
            }
            ResultView::Tasks(_) => json!({"type":"tasks"}),
            ResultView::Git(Git {
                selection: Some(s), ..
            }) => {
                let line = |l: &huddlemux_core::git::opinion::Line| json!({"path":l.path,"side":l.side.to_string(),"number":l.number,"body":l.body});
                let lines: Vec<_> = s.lines.iter().map(line).collect();
                json!({"type":"git","selection":{
                    "ticket":TOKEN,"provider":s.provider.bin(),"lines":lines,"skipped":s.skipped
                }})
            }
            ResultView::Git(g) => json!({
                "type":"git","status":g.status,"files":g.files,"patch":g.patch,"report":g.report,
                "file":g.file,"scope":g.scope,"count":g.count,"hunk":g.hunk,
                "target":g.target.unwrap_or(0),"auto":g.auto,"commit":g.commit,"cut":g.cut,
                "state":g.view.map(|v| serde_json::from_str::<Value>(&v.write()).unwrap())
            }),
        })
    }
}

/// No program of the user is started. A test can lay one beside the project.
fn tools() -> Tools {
    use huddlemux_core::git::message::{Failure, Suggestion};
    let writes = |_: &_, _: Option<&str>, _: &_| {
        Ok::<_, Failure>(Suggestion {
            subject: "Uzaktan yazılan başlık".into(),
            body: String::new(),
            note: String::new(),
            stamp: 0,
        })
    };
    Tools {
        gh: |dir| {
            let program = dir.parent()?.join("gh/gh");
            program
                .exists()
                .then(|| huddlemux_core::git::request::Gh::at(program))
        },
        writer: Arc::new(writes),
        store: None,
    }
}
/// The words with which the host tells what it can do.
fn features() -> Vec<String> {
    vec![
        "modes".into(),
        errands::FEATURE.into(),
        crate::transfer::QUEUE_HANDOFF.into(),
        huddlemux_core::remote::bridge::QUEUE_STEER.into(),
        huddlemux_core::remote::bridge::QUEUE_FILES.into(),
        huddlemux_core::mode::AGENTS.into(),
        huddlemux_core::mode::OWN.into(),
        huddlemux_core::remote::bridge::OWN_TURNS.into(),
        huddlemux_core::remote::bridge::CHORE_LOG.into(),
        huddlemux_core::remote::bridge::MCP.into(),
        huddlemux_core::remote::bridge::RULES.into(),
        huddlemux_core::jobs::shells::FEATURE.into(),
        huddlemux_core::persona::FEATURE.into(),
        huddlemux_core::persona::CHROME.into(),
        huddlemux_core::remote::bridge::SUBAGENT_LIMIT.into(),
        huddlemux_core::subagents::FEATURE.into(),
        huddlemux_core::hands::FEATURE.into(),
        huddlemux_core::takeover::FEATURE.into(),
        huddlemux_core::remote::bridge::roads::FEATURE.into(),
        huddlemux_core::remote::bridge::commands::FEATURE.into(),
        huddlemux_core::remote::bridge::work::COMMITS.into(),
        huddlemux_core::remote::bridge::work::MINE.into(),
        NESTED.into(),
        huddlemux_core::remote::bridge::fetch::FEATURE.into(),
        huddlemux_core::remote::bridge::tree::FEATURE.into(),
        huddlemux_core::remote::bridge::turns::FEATURE.into(),
        huddlemux_core::remote::bridge::copies::FEATURE.into(),
        huddlemux_core::remote::bridge::rounds::FEATURE.into(),
        huddlemux_core::remote::bridge::roads::COMMITS.into(),
        huddlemux_core::remote::bridge::rounds::ASKS.into(),
        huddlemux_core::archive::author::FEATURE.into(),
        huddlemux_core::remote::bridge::keeper::FEATURE.into(),
        huddlemux_core::remote::bridge::keeper::REVISIONS.into(),
        huddlemux_core::archive::week::FEATURE.into(),
        huddlemux_core::ops::REPLACE.into(),
        huddlemux_core::git::leaks::FEATURE.into(),
        huddlemux_core::renewal::FEATURE.into(),
        "v20".into(),
    ]
}
impl Host {
    fn of(dir: PathBuf, home: &Path, old: bool) -> Self {
        let store = dir.parent().map(|above| above.join("kayıt-uzak"));
        Self {
            errands: Errands::with(Tools { store, ..tools() }),
            roads: Default::default(),
            work: Supervisor::default(),
            loans: Default::default(),
            tree: Default::default(),
            turns: huddlemux_core::remote::bridge::turns::Turns::at(home.into()),
            copies: huddlemux_core::remote::bridge::copies::Copies::at(home.into()),
            dir,
            old,
            asked: None,
        }
    }
}
/// Reaches the projects that the program in this folder has opened, without a network.
pub(crate) fn far_reach(home: PathBuf) -> crate::apart::far::Reach {
    Arc::new(move |profile, project, write, _| {
        let list = std::fs::read(home.join("ssh-projects.json")).map_err(|e| e.to_string())?;
        let list: Value = serde_json::from_slice(&list).map_err(|e| e.to_string())?;
        let root = items(&list).iter().find(|root| root["id"] == project);
        let root = root.ok_or("Proje açık değil.")?.clone();
        let mut host = Host::of(PathBuf::from(get(&root, "dir")), &home, false);
        let hello = json!({"projects":[root],"features":features()});
        let data = json!({
            "dir":root["dir"],"providers":[{"bin":"claude","installed":true}],
            "list":{"sessions":[]}
        });
        let mut profile = profile.clone();
        profile.last = project.into();
        let pipe = Pipe::to(move |v| host.answer(&v));
        Ok(joined::Reached::sample(
            &profile,
            pipe,
            (hello, data),
            write,
        ))
    })
}

/// Where the project stands is asked at any time (apart/far.rs). That is not one of the
/// questions that a test counts.
#[cfg(test)]
pub(crate) fn asks_place(v: &Value) -> bool {
    v["op"] == huddlemux_core::remote::bridge::copies::FEATURE && v["action"] == "place"
}
/// Where the program there keeps what the turns of this project have changed.
pub(crate) fn far_home(dir: &Path) -> PathBuf {
    dir.with_file_name("uzak-ev")
}
fn computer(name: &str, user: &str, host: &str, port: &str) -> Profile {
    Profile {
        name: name.into(),
        user: user.into(),
        host: host.into(),
        port: port.into(),
        last: "proje".into(),
        ..Profile::default()
    }
}
impl App {
    /// Computers that were reached before. The first is the one that `far`
    /// connects to.
    pub(crate) fn ssh_saved(&mut self) {
        self.ssh.profiles = vec![
            computer("Ofis", "deniz", "ofis", "22"),
            computer("Ev sunucusu", "deniz", "192.168.1.20", "2222"),
            computer("Yedekleme makinesi", "yedek", "depo.test-lab.ts.net", "22"),
        ]
    }
    /// This is the window of the first saved computer from now on, or no more.
    #[cfg(feature = "visual-test")]
    pub(crate) fn ssh_alone(&mut self, alone: bool) {
        let first = self.ssh.profiles[0].clone();
        self.ssh.own = alone.then(|| window::Own::sample(first));
    }
    /// The third saved computer is being connected to.
    pub(crate) fn ssh_trying(&mut self) {
        self.ssh.form = self.ssh.profiles[2].clone();
        self.ssh.testing = true
    }
    /// The Tailscale devices to choose from.
    pub(crate) fn ssh_devices(&mut self) {
        let names = ["depo", "ofis", "salon", "tasinabilir"];
        self.ssh.peers = names.map(|n| format!("{n}.test-lab.ts.net")).to_vec()
    }
    /// A computer answered: these are its projects.
    pub(crate) fn ssh_hello(&mut self) {
        self.ssh.hello = json!({
            "user":"deniz","os":"linux","version":"0.9.3","user_install":true,
            "projects":[
                {"id":"a","dir":"/home/deniz/projeler/magaza"},
                {"id":"b","dir":"/home/deniz/projeler/kargo-takip"},
                {"id":"c","dir":"/home/deniz/notlar"}
            ],
            "providers":[
                {"bin":"codex","installed":true},
                {"bin":"claude","installed":true},
                {"bin":"agy","installed":false}
            ]
        })
    }
    /// The last try ended with one of the errors of the transport.
    pub(crate) fn ssh_failed(&mut self, error: transport::Trouble) {
        let id = self.ssh.generation;
        let _ = self.ssh_event(Ui::Tested(id, Err(error.words().into())));
    }
    /// The computer that was tried does not answer.
    #[cfg(feature = "visual-test")]
    pub(crate) fn ssh_sleeps(&mut self) {
        let id = self.ssh.generation;
        let _ = self.ssh_event(Ui::Tested(id, Err(transport::asleep().into())));
    }
    /// Its project was chosen after a connection to this computer.
    #[cfg(test)]
    pub(crate) fn ssh_chosen(&mut self, profile: Profile, sessions: Value) -> Task<Msg> {
        const DIR: &str = "/home/deniz/magaza";
        self.ssh.form = profile;
        self.ssh.testing = false;
        self.ssh.hello = json!({"projects":[{"id":"proje","dir":DIR}]});
        self.ssh.candidate = Some(Pipe::to(|_| Err("Yok.".into())));
        let answer = json!({"dir":DIR,"list":{"sessions":sessions},"providers":[]});
        let turn = self.ssh.generation;
        self.update(message(Ui::Selected(turn, "proje".into(), Ok(answer))))
    }
    /// The turn of the open chat runs there, and now its end is told.
    #[cfg(test)]
    pub(crate) fn far_ends(&mut self) -> Task<Msg> {
        self.far_polled(false, json!([]))
    }
    /// It goes on, and the assistant waits for a yes.
    #[cfg(test)]
    pub(crate) fn far_asks(&mut self) -> Task<Msg> {
        let permit = json!([{"token":"a".repeat(24),"action":"Komut","detail":"cargo test"}]);
        self.far_polled(true, permit)
    }
    #[cfg(test)]
    fn far_polled(&mut self, active: bool, permits: Value) -> Task<Msg> {
        self.far_tells_of(active, json!({ "permits": permits }))
    }
    /// The next word about the turn, with these fields beside the answer.
    pub(crate) fn far_tells_of(&mut self, active: bool, mut told: Value) -> Task<Msg> {
        let t = self.tab();
        t.busy = true;
        let (id, turn) = (t.id, t.turn);
        let s = t.ssh.as_ref().unwrap();
        let (seq, revision, offset, space) = (s.seq, s.revision, s.offset, s.space.clone());
        told["reply"] = json!({
            "v":1,"writable":true,"sessions":[],"messages":[],"older":"","revision":revision,
            "active":active,"delta":"","offset":offset,"notice":""
        });
        let reply = Ui::Result(0, space, id, turn, Op::Poll, Ok((seq + 1, told)));
        self.update(message(reply))
    }
    /// The answer to a request does not get there.
    #[cfg(test)]
    pub(crate) fn far_misses_the_answer(&mut self) -> Task<Msg> {
        let t = self.current();
        let space = t.ssh.as_ref().unwrap().space.clone();
        let lost = Err("Kalıcı göreve erişilemiyor.".into());
        let reply = Ui::Result(
            0,
            space,
            t.id,
            t.turn,
            Op::Decision(t.ssh.as_ref().unwrap().serial),
            lost,
        );
        self.update(message(reply))
    }
    /// What is asked of the computer of the open chat from now on. It agrees to all.
    #[cfg(test)]
    pub(crate) fn far_hears(&mut self) -> Arc<std::sync::Mutex<Vec<Value>>> {
        self.far_tells_back(|_| json!({"revision":1,"active":true,"key":7}))
    }
    /// The same with answers of its own.
    #[cfg(test)]
    pub(crate) fn far_tells_back(
        &mut self,
        says: impl Fn(&Value) -> Value + Send + 'static,
    ) -> Arc<std::sync::Mutex<Vec<Value>>> {
        self.far_says(move |v| Ok(says(v)))
    }
    /// The same, and it can refuse.
    #[cfg(test)]
    pub(crate) fn far_says(
        &mut self,
        says: impl Fn(&Value) -> Result<Value, String> + Send + 'static,
    ) -> Arc<std::sync::Mutex<Vec<Value>>> {
        let heard = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (told, space) = (
            heard.clone(),
            self.current().ssh.as_ref().unwrap().space.clone(),
        );
        self.ssh.links.get_mut(&space).unwrap().pipe = Pipe::to(move |v| {
            if asks_place(&v) {
                return Ok(json!({}));
            }
            told.lock().unwrap().push(v.clone());
            says(&v)
        });
        heard
    }
    /// These assistants are installed on the computer of the open chat.
    #[cfg(test)]
    pub(crate) fn ssh_offers(&mut self, bins: &[&str]) {
        let space = self.current().ssh.as_ref().unwrap().space.clone();
        let bins: Vec<_> = bins
            .iter()
            .map(|bin| json!({"bin":bin,"installed":true}))
            .collect();
        self.ssh.links.get_mut(&space).unwrap().providers = json!(bins)
    }
    /// The computer of the open chat tells this about its assistants.
    #[cfg(test)]
    pub(crate) fn ssh_has(&mut self, providers: Value) {
        let space = self.current().ssh.as_ref().unwrap().space.clone();
        self.ssh.links.get_mut(&space).unwrap().providers = providers
    }
    /// Opens a chat of another computer, whose project is `dir`.
    pub(crate) fn far(&mut self, device: &str, dir: PathBuf) {
        self.far_from(device, dir, false)
    }
    /// The same, maybe with an Ortak there that is as old as 0.9.3.
    pub(crate) fn far_from(&mut self, device: &str, dir: PathBuf, old: bool) {
        let home = far_home(&dir);
        let mut host = Host::of(dir, &home, old);
        let profile = Profile {
            name: device.into(),
            host: device
                .split(' ')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase(),
            user: "deniz".into(),
            ..Default::default()
        };
        let space = format!("{}#proje", profile.id());
        let link = Link {
            asks: true,
            queue: true,
            review: true,
            focus: !old,
            steer: true,
            version: if old { "0.9.3" } else { "" }.into(),
            reached: profile.id(),
            lacks: old
                .then(|| files::lacks(&json!({"version":"0.9.3"})))
                .flatten(),
            tells: false,
            follow: follow::There::Follows,
            features: if old { Vec::new() } else { features() },
            profile,
            root: "proje".into(),
            dir: "/home/deniz/magaza".into(),
            providers: json!([{"bin":"claude","installed":true}]),
            accounts: Default::default(),
            rows: Vec::new(),
            pipe: Pipe::to(move |v| host.answer(&v)),
            generation: 0,
            line: 0,
            write_asked: false,
            write: true,
            grant_seq: 0,
            list: Default::default(),
            input: String::new(),
            last_check: Instant::now(),
        };
        self.ssh.links.insert(space.clone(), link);
        self.ssh_tab(&space, Connection::Claude, None);
        self.active = self.tabs.len() - 1
    }
}
