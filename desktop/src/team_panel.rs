//! GitHub Issue and local/SSH project messages. Drafts and replies stay in their own room.
use crate::{
    app::{App, Msg, blocking},
    kit::{Look, badge, empty, field, press, press_small, scroll, tip},
    lang::text,
    navigation::tool,
    panel::Act as PanelAct,
    theme::{Ink, mono, surface, weight},
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{Column, Row, column, container, row, space, tooltip},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};

const REFRESH: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Token(String);
impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

#[derive(Clone, Debug)]
pub enum TeamAct {
    Refresh(bool),
    Older,
    MoreFiles,
    Loaded(u64, Result<Value, String>),
    Draft(String),
    Send(bool),
    ToggleLogin,
    TokenInput(Token),
    LoginSubmit,
    Confirm,
    Cancel,
}

impl From<TeamAct> for Msg {
    fn from(act: TeamAct) -> Self {
        Self::Team(act)
    }
}

#[derive(Clone, Debug, Default)]
pub struct CommitRow {
    pub hash: String,
    pub author: String,
    pub ago: String,
    pub subject: String,
}

#[derive(Clone, Debug, Default)]
pub struct ChatRow {
    pub id: String,
    pub author: String,
    pub at: i64,
    pub text: String,
    pub git_meta: String,
    pub mine: bool,
}

#[derive(Default)]
pub struct TeamState {
    active: Option<Scope>,
    rooms: HashMap<Scope, Room>,
    serial: u64,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Scope {
    dir: PathBuf,
    ssh: Option<String>,
}

enum Operation {
    Older,
    Refresh,
    Send(String),
    Login,
}

#[derive(Default)]
struct Room {
    pending: Option<(u64, Operation)>,
    generation: Option<u64>,
    checked_at: Option<Instant>,
    checked: bool,
    visibility: String,
    summary: String,
    preview: Option<bool>,
    pub loaded: bool,
    pub logged_in: bool,
    pub user: String,
    pub repo: String,
    pub branch: String,
    pub mode: String,
    pub channel_issue: Option<u64>,
    pub collaborators: Vec<String>,
    pub commits: Vec<CommitRow>,
    pub changed_files: Vec<String>,
    changed_total: usize,
    shown: usize,
    before: String,
    pub messages: Vec<ChatRow>,
    pub draft: String,
    pub show_login: bool,
    pub token_input: String,
    pub error: String,
}

impl Room {
    fn apply(&mut self, v: &Value, older: bool) {
        let same = self.loaded
            && v["mode"] == self.mode
            && v["user"] == self.user
            && v["repo"].as_str().unwrap_or_default() == self.repo
            && v["channel_issue"].as_u64() == self.channel_issue
            && v["visibility"].as_str().unwrap_or_default() == self.visibility;
        if older && !same {
            self.error = "Ekip kanalı değişti. Mesajları yenile.".into();
            return;
        }
        let mut previous = std::mem::take(&mut self.messages);
        self.loaded = true;
        self.checked = v["team_version"].as_u64() == Some(2);
        self.visibility = v["visibility"].as_str().unwrap_or_default().to_owned();
        self.summary = v["summary"].as_str().unwrap_or_default().to_owned();
        self.error.clear();
        self.logged_in = v["logged_in"] == true;
        self.user = v["user"].as_str().unwrap_or_default().to_owned();
        self.repo = v["repo"].as_str().unwrap_or_default().to_owned();
        self.branch = v["branch"].as_str().unwrap_or_default().to_owned();
        self.mode = v["mode"].as_str().unwrap_or("local").to_owned();
        self.channel_issue = v["channel_issue"].as_u64();
        self.collaborators = v["collaborators"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        if v["accounts_verified"] != true || self.mode != "github" || !self.logged_in {
            self.collaborators.clear();
        }
        self.changed_files = v["changed_files"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        self.changed_total = v["changed_total"]
            .as_u64()
            .map_or(self.changed_files.len(), |n| n as usize);
        if !same {
            self.shown = 20;
        }
        self.commits = v["commits"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|c| CommitRow {
                        hash: c["hash"].as_str().unwrap_or_default().to_owned(),
                        author: c["author"].as_str().unwrap_or_default().to_owned(),
                        ago: c["ago"].as_str().unwrap_or_default().to_owned(),
                        subject: c["subject"].as_str().unwrap_or_default().to_owned(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.messages = v["messages"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|m| ChatRow {
                        id: m["id"].as_str().unwrap_or_default().to_owned(),
                        author: m["author"].as_str().unwrap_or_default().to_owned(),
                        at: m["at"].as_i64().unwrap_or(0),
                        text: m["text"].as_str().unwrap_or_default().to_owned(),
                        git_meta: m["git_meta"].as_str().unwrap_or_default().to_owned(),
                        mine: m["mine"] == true,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let before = v["before"].as_str().unwrap_or_default().to_owned();
        if older {
            self.messages.append(&mut previous);
            self.before = before;
        } else if same
            && self.messages.first().is_some_and(|m| !m.id.is_empty())
            && let Some(i) = previous.iter().position(|m| m.id == self.messages[0].id)
            && i > 0
        {
            previous.truncate(i);
            previous.append(&mut self.messages);
            self.messages = previous;
        } else {
            self.before = before;
        }
        let mut seen = std::collections::HashSet::new();
        self.messages
            .retain(|m| m.id.is_empty() || seen.insert(m.id.clone()));
    }
    fn can_send(&self, writable: bool, git: bool) -> bool {
        writable
            && self.checked
            && self.loaded
            && self.pending.is_none()
            && if git {
                !self.summary.is_empty()
            } else {
                !self.draft.trim().is_empty()
            }
    }
    fn request(&self, git: bool) -> Value {
        json!({
            "op": "team", "action": "send_checked", "text": self.draft.trim(), "git": git,
            "target": {"mode":self.mode, "repo":self.repo, "user":self.user,
                "visibility":self.visibility, "issue":self.channel_issue, "summary":self.summary}
        })
    }
    fn begin(&mut self, id: u64, op: Operation) {
        self.pending = Some((id, op));
        self.preview = None;
        self.error.clear();
        self.checked_at = Some(Instant::now());
    }
    fn leave(&mut self) {
        self.show_login = false;
        self.token_input.clear();
        self.preview = None;
    }
    fn audience(&self, remote: bool) -> &'static str {
        if !self.loaded {
            return "";
        }
        if !self.checked {
            return "Mesaj göndermek için uzak Huddlemux sürümünü güncelle.";
        }
        match (self.mode.as_str(), self.visibility.as_str(), remote) {
            ("github", "PUBLIC", _) => {
                "Herkese açık GitHub Issue. Mesajları ve ekleri herkes görebilir."
            }
            ("github", "INTERNAL", _) => {
                "Dahili GitHub Issue. Kuruluştaki depo okuyucuları görebilir."
            }
            ("github", _, _) => "Özel GitHub Issue. Depoya okuma erişimi olan herkes görebilir.",
            (_, _, true) => "Bu SSH hesabının proje dosyasına kaydedilir. GitHub’a gönderilmez.",
            _ => "Yalnızca bu bilgisayardaki proje kaydına yazılır. GitHub’a gönderilmez.",
        }
    }
}

fn profile<'a>(name: &str, verified: bool, c: Ink) -> El<'a> {
    if verified
        && !name.is_empty()
        && name.len() <= 39
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        press_small(
            format!("@{name}"),
            Look::Plain,
            Some(Msg::OpenLink(format!("https://github.com/{name}"))),
        )
    } else {
        badge(name, c.muted)
    }
}

impl App {
    fn team_scope(&self) -> Scope {
        let tab = self.current();
        Scope {
            dir: tab.chat.cwd.clone(),
            ssh: tab.ssh.as_ref().map(|s| s.space.clone()),
        }
    }
    fn team_writable(&self) -> bool {
        if self.current().ssh.is_some() {
            self.ssh_link().is_some_and(|l| l.write && !l.pipe.closed())
        } else {
            !self.is_far()
        }
    }
    // panel_follows runs on idle clock messages too. Refresh only the foreground room
    // and never fetch Git refs or interrupt a confirmation during a passive refresh.
    pub(crate) fn team_follows(&mut self, shown: bool) -> Task<Msg> {
        let shown = shown && self.page == crate::app::Page::Chat;
        let key = shown.then(|| self.team_scope());
        let changed = self.team.active != key;
        if changed {
            if let Some(room) = self
                .team
                .active
                .as_ref()
                .and_then(|k| self.team.rooms.get_mut(k))
            {
                room.leave();
            }
            self.team.active.clone_from(&key);
            self.team
                .rooms
                .retain(|_, r| !r.draft.is_empty() || r.pending.is_some());
        }
        let Some(key) = key else { return Task::none() };
        let generation = self.ssh_link().map(|l| l.generation);
        let room = self.team.rooms.entry(key).or_default();
        if room.generation != generation {
            *room = Room {
                generation,
                draft: std::mem::take(&mut room.draft),
                ..Room::default()
            };
        }
        let due = room.checked_at.is_none_or(|at| at.elapsed() >= REFRESH);
        if room.pending.is_none()
            && room.preview.is_none()
            && !room.show_login
            && (changed || due && self.focused && !self.settings_open())
        {
            return self.team_act(TeamAct::Refresh(false));
        }
        Task::none()
    }

    fn team_reply(&mut self, id: u64, reply: Result<Value, String>) -> Task<Msg> {
        let Some((key, room)) = self
            .team
            .rooms
            .iter_mut()
            .find(|(_, room)| room.pending.as_ref().is_some_and(|(n, _)| *n == id))
        else {
            return Task::none();
        };
        let active = self.team.active.as_ref() == Some(key);
        let Some((_, op)) = room.pending.take() else {
            return Task::none();
        };
        room.checked_at = Some(Instant::now());
        let mut notice = None;
        match (op, reply) {
            (_, Err(error)) => {
                room.error = error;
                return Task::none();
            }
            (kind @ (Operation::Refresh | Operation::Older), Ok(v)) => {
                if v["messages"].is_array() && v["mode"].is_string() {
                    room.apply(&v, matches!(kind, Operation::Older));
                } else {
                    room.error = "Ekip bilgileri okunamadı.".into();
                }
                return Task::none();
            }
            (Operation::Send(sent), Ok(v)) => {
                if !v["sent"].as_bool().unwrap_or(false) {
                    room.error = "Gönderim doğrulanamadı. Mesajları yenile.".into();
                    return Task::none();
                }
                if room.draft == sent {
                    room.draft.clear();
                }
            }
            (Operation::Login, Ok(v)) => {
                notice = v.as_str().map(str::to_owned);
            }
        }
        if active {
            let action = self.team_act(TeamAct::Refresh(false));
            if let Some(msg) = notice {
                return Task::batch([self.toast(Toast::new(msg)), action]);
            }
            return action;
        }
        Task::none()
    }

    pub(crate) fn team_act(&mut self, act: TeamAct) -> Task<Msg> {
        if let TeamAct::Loaded(seq, res) = act {
            return self.team_reply(seq, res);
        }
        let key = self.team_scope();
        let generation = self.ssh_link().map(|l| l.generation);
        let writable = self.team_writable();
        let local = !self.is_far() && key.ssh.is_none();
        if self.team.active.as_ref() != Some(&key) {
            return Task::none();
        }
        let Some(room) = self.team.rooms.get_mut(&key) else {
            return Task::none();
        };
        if room.generation != generation {
            return Task::none();
        }
        self.team.serial += 1;
        let id = self.team.serial;
        let map = move |res| TeamAct::Loaded(id, res).into();
        match act {
            TeamAct::Refresh(fetch) if room.pending.is_none() => {
                let action = if fetch && writable { "fetch" } else { "status" };
                room.begin(id, Operation::Refresh);
                self.team_call(json!({"op":"team","action":action}), map)
            }
            TeamAct::Older if room.pending.is_none() && !room.before.is_empty() => {
                let request = json!({"op":"team", "action":"status", "before":room.before});
                room.begin(id, Operation::Older);
                self.team_call(request, map)
            }
            TeamAct::MoreFiles => {
                room.shown = room.shown.saturating_add(20);
                Task::none()
            }
            TeamAct::Draft(s) => {
                room.draft = s;
                room.preview = None;
                Task::none()
            }
            TeamAct::Send(git) if room.can_send(writable, git) => {
                if room.draft.trim().chars().count() > 2000 {
                    room.error = "Ekip mesajı en fazla 2000 karakter olabilir.".into();
                    return Task::none();
                }
                room.preview = Some(git);
                Task::none()
            }
            TeamAct::Cancel => {
                room.preview = None;
                Task::none()
            }
            TeamAct::Confirm => {
                let Some(git) = room.preview else {
                    return Task::none();
                };
                if !room.can_send(writable, git) {
                    return Task::none();
                }
                let req = room.request(git);
                room.begin(id, Operation::Send(room.draft.clone()));
                self.team_call(req, map)
            }
            TeamAct::ToggleLogin if local => {
                room.show_login = !room.show_login;
                room.token_input.clear();
                room.preview = None;
                Task::none()
            }
            TeamAct::TokenInput(Token(t)) if local && room.show_login => {
                room.token_input = t;
                Task::none()
            }
            TeamAct::LoginSubmit if local && room.show_login && room.pending.is_none() => {
                let tok = std::mem::take(&mut room.token_input);
                if tok.trim().is_empty() {
                    return Task::none();
                }
                room.show_login = false;
                room.begin(id, Operation::Login);
                // A credential is never serialized or passed to the SSH bridge.
                blocking(
                    move || {
                        huddlemux_core::team::github_login_token(&key.dir, &tok).map(Value::String)
                    },
                    map,
                )
            }
            _ => Task::none(),
        }
    }

    fn team_call<F>(&self, mut req: Value, map: F) -> Task<Msg>
    where
        F: Fn(Result<Value, String>) -> Msg + Send + 'static,
    {
        if self.current().ssh.is_some() {
            let Some(link) = self.ssh_link().filter(|l| !l.pipe.closed()) else {
                return Task::done(map(Err("SSH bağlantısı kapalı.".into())));
            };
            if req["action"] != "status" && !link.write {
                return Task::done(map(
                    Err("Salt okunur bağlantıda bu işlem yapılamaz.".into()),
                ));
            }
            let pipe = link.pipe.clone();
            req["project"] = json!(link.root);
            return blocking(
                move || {
                    use crate::remote::Channel;
                    pipe.exchange(req).map(|(_, v)| v)
                },
                map,
            );
        }
        let dir: PathBuf = self.current().chat.cwd.clone();
        blocking(
            move || {
                if !dir.is_dir() {
                    return Err("Önce bir proje klasörü aç.".into());
                }
                let raw = req.to_string();
                let v = huddlemux_core::json::parse(raw.as_bytes()).ok_or("Geçersiz istek.")?;
                let out = huddlemux_core::team::bridge_dispatch(&dir, &v, true)?;
                serde_json::from_str(&out).map_err(|e| e.to_string())
            },
            map,
        )
    }

    pub(crate) fn team_tab(&self, c: Ink) -> El<'_> {
        let Some(st) = self.team.rooms.get(&self.team_scope()) else {
            return empty("chat", "Ekip kanalı yükleniyor…", "", None, c);
        };
        let writable = self.team_writable();
        let remote = self.current().ssh.is_some();
        let machine = self
            .ssh_link()
            .map(|l| format!("SSH · {}", l.profile.id()))
            .unwrap_or_else(|| {
                if remote {
                    "SSH".into()
                } else {
                    "Bu bilgisayar".into()
                }
            });
        let github = st.mode == "github";
        let idle = st.pending.is_none();

        // Keep local, SSH and GitHub destinations distinct.
        let auth_badge = if !st.loaded {
            badge("Yükleniyor…", c.muted)
        } else if github && st.logged_in {
            profile(&st.user, true, c)
        } else if st.repo.is_empty() {
            badge("GitHub deposu bağlı değil", c.muted)
        } else {
            badge("GitHub kanalı çevrimdışı", c.gold)
        };
        let mode_badge = if github {
            badge(
                st.channel_issue.map_or_else(
                    || "Yeni GitHub Issue".into(),
                    |num| format!("GitHub Issue #{num}"),
                ),
                c.copper,
            )
        } else {
            badge(machine.clone(), c.muted)
        };
        let repo_label = if st.repo.is_empty() {
            self.project_name(self.current())
        } else {
            st.repo.clone()
        };
        let login_btn =
            (!remote && !st.logged_in && !self.is_far() && st.loaded && !st.repo.is_empty()).then(
                || {
                    press_small(
                        "GitHub girişi",
                        Look::Primary,
                        Some(TeamAct::ToggleLogin.into()),
                    )
                },
            );
        let header_top = row![
            glyph("person", c.copper, 15.),
            text(if repo_label.is_empty() {
                "Ekip çalışma alanı".to_owned()
            } else {
                repo_label
            })
            .size(13.5)
            .font(weight(Weight::Semibold))
            .color(c.fg),
            space().width(Fill),
            login_btn,
            tool(
                "refresh",
                "Mesajları yenile",
                TeamAct::Refresh(false).into(),
                c
            ),
        ]
        .spacing(6)
        .align_y(Center);

        let collab_chips: Vec<El<'_>> = st
            .collaborators
            .iter()
            .take(6)
            .map(|name| profile(name, true, c))
            .collect();
        let meta_row = Row::with_children(
            vec![
                Some(auth_badge),
                Some(mode_badge),
                (!st.branch.is_empty()).then(|| badge(st.branch.clone(), c.muted)),
            ]
            .into_iter()
            .flatten()
            .chain(collab_chips)
            .collect::<Vec<_>>(),
        )
        .spacing(5)
        .wrap()
        .vertical_spacing(4);

        let mut top_col = column![header_top, meta_row].spacing(8);
        if github {
            top_col = top_col.push(small(machine, c.muted));
        }
        if !writable {
            top_col = top_col.push(small(
                "Salt okunur. Göndermek için SSH yazma iznini aç.",
                c.gold,
            ));
        }
        if st.loaded && !st.logged_in && !st.repo.is_empty() {
            top_col = top_col.push(small(
                if remote {
                    "GitHub’a erişilemiyor. SSH makinesinde gh auth login ile giriş yapıp yenile."
                } else {
                    "GitHub’a erişilemiyor. Yerel kayıt gösteriliyor."
                },
                c.gold,
            ));
        }
        if st.show_login && !remote {
            let tok_input = field("GitHub Personal Access Token (ghp_…)", &st.token_input)
                .secure(true)
                .on_input(|s| TeamAct::TokenInput(Token(s)).into())
                .on_submit(TeamAct::LoginSubmit.into());
            let save_btn = press_small(
                "Bağla",
                Look::Primary,
                (idle && !st.token_input.trim().is_empty()).then(|| TeamAct::LoginSubmit.into()),
            );
            top_col = top_col.push(
                column![
                    small(
                        "Anahtar bu bilgisayarda GitHub CLI ile oturum açmak için kullanılır.",
                        c.muted
                    ),
                    row![tok_input, save_btn].spacing(6).align_y(Center),
                ]
                .spacing(5),
            );
        }
        if !st.error.is_empty() {
            top_col = top_col.push(small(&st.error, c.red));
        }
        let header_card = container(top_col)
            .padding([10, 12])
            .width(Fill)
            .style(move |_| surface(c.layer, c.line(), 10.));

        // Messages are visible to everyone who can read the destination.
        let now = time::now();
        let chat_list: El<'_> = if !idle && !st.loaded {
            container(empty("chat", "Ekip kanalı yükleniyor…", "", None, c))
                .height(140)
                .into()
        } else if st.messages.is_empty() {
            container(empty("chat", "Henüz ekip mesajı yok", "", None, c))
                .height(140)
                .into()
        } else {
            let mut col = Column::new().spacing(8).width(Fill);
            if !st.before.is_empty() {
                col = col.push(press_small(
                    "Önceki mesajları yükle",
                    Look::Outline,
                    idle.then(|| TeamAct::Older.into()),
                ));
            }
            for m in &st.messages {
                let age = if m.at > 0 {
                    let diff = (now - m.at).max(0) as u64;
                    if diff < 60 {
                        "şimdi".to_owned()
                    } else {
                        time::elapsed(diff)
                    }
                } else {
                    String::new()
                };
                let head = row![
                    profile(&m.author, github && st.logged_in, c),
                    space().width(Fill),
                    small(age, c.muted),
                ]
                .align_y(Center);
                let mut bubble_col = column![
                    head,
                    iced_selection::text(&m.text)
                        .size(13)
                        .style(crate::kit::ink(c.fg)),
                ]
                .spacing(4);
                if !m.git_meta.is_empty() {
                    bubble_col = bubble_col.push(
                        container(
                            iced_selection::text(&m.git_meta)
                                .size(11)
                                .font(mono())
                                .style(crate::kit::ink(c.muted)),
                        )
                        .padding([2, 6])
                        .style(move |_| surface(c.sunken, c.edge, 5.)),
                    );
                }
                let mine = m.mine;
                let bubble = container(bubble_col)
                    .padding([8, 10])
                    .width(Fill)
                    .style(move |_| {
                        if mine {
                            surface(c.copper.scale_alpha(0.11), c.copper.scale_alpha(0.35), 9.)
                        } else {
                            surface(c.layer, c.line(), 9.)
                        }
                    });
                col = col.push(bubble);
            }
            scroll(col).anchor_bottom().height(240).into()
        };

        let msg_input = field(
            if github {
                "GitHub Issue yorumu yaz…"
            } else {
                "Projeye not yaz…"
            },
            &st.draft,
        )
        .on_input(|s| TeamAct::Draft(s).into())
        .on_submit(TeamAct::Send(false).into());
        let send_btn = press(
            "Önizle",
            Look::Primary,
            st.can_send(writable, false)
                .then(|| TeamAct::Send(false).into()),
        );
        let share_git = tip(
            press_small(
                "Git özeti paylaş",
                Look::Outline,
                st.can_send(writable, true)
                    .then(|| TeamAct::Send(true).into()),
            ),
            "Aktif dalını ve değişen dosya özetini ekip sohbetine gönder",
            tooltip::Position::Top,
        );
        let warning = small(
            st.audience(remote),
            if !st.checked || st.visibility == "PUBLIC" {
                c.gold
            } else {
                c.muted
            },
        );
        let confirm = st.preview.map(|git| {
            let preview = if st.draft.trim().is_empty() {
                "Git durumumu paylaştım"
            } else {
                st.draft.trim()
            };
            column![
                (github && st.channel_issue.is_none())
                    .then(|| small("Gönderince yeni bir GitHub Issue açılır.", c.gold)),
                iced_selection::text(preview)
                    .size(13)
                    .style(crate::kit::ink(c.fg)),
                git.then(|| small(&st.summary, c.muted)),
                row![
                    press_small("Vazgeç", Look::Outline, Some(TeamAct::Cancel.into())),
                    press_small(
                        if github {
                            "GitHub’da paylaş"
                        } else {
                            "Kaydet"
                        },
                        Look::Primary,
                        st.can_send(writable, git).then(|| TeamAct::Confirm.into())
                    ),
                ]
                .spacing(8)
            ]
            .spacing(6)
        });
        let chat_card = container(
            column![
                row![
                    text(if github {
                        "Ekip sohbeti"
                    } else {
                        "Proje notları"
                    })
                    .size(12.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg),
                    space().width(Fill),
                    share_git,
                ]
                .align_y(Center),
                warning,
                chat_list,
                row![msg_input, send_btn].spacing(6).align_y(Center),
                confirm,
            ]
            .spacing(8),
        )
        .padding([10, 12])
        .width(Fill)
        .style(move |_| surface(c.sunken, c.line(), 10.));

        // Fetching from the remote is explicit, separate from refreshing messages.
        let mut git_col = Column::new().spacing(6).width(Fill);
        git_col = git_col.push(
            row![
                glyph("git", c.copper, 14.),
                text("Son Git hareketleri")
                    .size(12.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg),
                space().width(Fill),
                press_small(
                    "Farkları aç",
                    Look::Outline,
                    Some(PanelAct::Show(crate::panel::Tab::Changes).into()),
                ),
            ]
            .spacing(6)
            .align_y(Center),
        );
        if !st.changed_files.is_empty() {
            let shown = st.shown.min(st.changed_files.len());
            let total = st.changed_total;
            let summary = if crate::lang::english() {
                format!("{total} files · {shown} shown")
            } else {
                format!("{total} dosya · {shown} gösteriliyor")
            };
            git_col = git_col.push(small(summary, c.gold));
            for path in st.changed_files.iter().take(shown) {
                git_col = git_col.push(small(path, c.muted));
            }
            if shown < st.changed_files.len() {
                git_col = git_col.push(press_small(
                    "Daha fazla dosya",
                    Look::Outline,
                    Some(TeamAct::MoreFiles.into()),
                ));
            }
        }
        if writable && !st.branch.is_empty() {
            git_col = git_col.push(press_small(
                "Git fetch ve mesajları yenile",
                Look::Outline,
                idle.then(|| TeamAct::Refresh(true).into()),
            ));
        }
        if st.commits.is_empty() {
            git_col = git_col.push(small("Commit geçmişi bulunamadı.", c.muted));
        } else {
            for commit in st.commits.iter().take(8) {
                let row_el = container(
                    column![
                        row![
                            iced_selection::text(&commit.hash)
                                .size(11.5)
                                .font(mono())
                                .style(crate::kit::ink(c.copper)),
                            text(&commit.author)
                                .size(11.5)
                                .font(weight(Weight::Medium))
                                .color(c.fg),
                            space().width(Fill),
                            small(&commit.ago, c.muted),
                        ]
                        .spacing(6)
                        .align_y(Center),
                        small(&commit.subject, c.muted),
                    ]
                    .spacing(2),
                )
                .padding([6, 8])
                .width(Fill)
                .style(move |_| surface(c.layer, c.line(), 7.));
                git_col = git_col.push(row_el);
            }
        }
        let git_card = container(git_col)
            .padding([10, 12])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 10.));

        let body = column![header_card, chat_card, git_card]
            .spacing(12)
            .padding(Padding::from([12, 12]));
        scroll(body).height(Fill).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    #[test]
    fn older_and_live_pages_merge_by_id_without_losing_the_cursor() {
        let mut room = Room::default();
        let page = |before: &str, ids: &[&str]| {
            json!({"mode":"local","user":"a","before":before,
            "messages":ids.iter().map(|id|json!({"id":id})).collect::<Vec<_>>()})
        };
        room.apply(&page("c", &["b", "c"]), false);
        room.apply(&page("a", &["a", "b"]), true);
        room.apply(&page("d", &["c", "d"]), false);
        assert_eq!(room.before, "a");
        assert_eq!(
            room.messages
                .iter()
                .map(|m| m.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c", "d"]
        );
    }

    fn status(user: &str) -> Value {
        json!({"team_version":2, "mode":"local", "messages":[], "user":user,"summary":"main"})
    }
    fn room(a: &App) -> &Room {
        &a.team.rooms[&a.team_scope()]
    }
    fn finish(a: &mut App, reply: Result<Value, String>) {
        let id = room(a).pending.as_ref().unwrap().0;
        let _ = a.team_act(TeamAct::Loaded(id, reply));
    }
    fn activate(a: &mut App, dir: &str) {
        a.tab().chat.cwd = dir.into();
        let _ = a.team_follows(true);
    }
    fn draft(a: &mut App, text: &str) {
        let _ = a.team_act(TeamAct::Draft(text.into()));
    }

    #[test]
    fn late_results_and_drafts_are_scoped_to_projects() {
        let mut a = App::new().0;
        activate(&mut a, "/one/repo");
        let first = room(&a).pending.as_ref().unwrap().0;
        draft(&mut a, "one");
        activate(&mut a, "/two/repo");
        assert_eq!(room(&a).draft, "");
        draft(&mut a, "two");
        finish(&mut a, Ok(status("second")));
        let _ = a.team_act(TeamAct::Loaded(first, Ok(status("first"))));
        assert_eq!(room(&a).user, "second");
        assert_eq!(room(&a).draft, "two");
        activate(&mut a, "/one/repo");
        assert_eq!(room(&a).draft, "one");
        assert_eq!(room(&a).user, "first");
    }

    #[test]
    fn sending_requires_confirmation_and_an_explicit_receipt() {
        let mut a = App::new().0;
        activate(&mut a, "/one/repo");
        finish(&mut a, Ok(status("me")));
        draft(&mut a, "pending");
        let _ = a.team_act(TeamAct::Send(true));
        assert_eq!(room(&a).preview, Some(true));
        assert!(room(&a).pending.is_none());
        let req = room(&a).request(true);
        assert_eq!(req["target"]["summary"], "main");
        let _ = a.team_act(TeamAct::Confirm);
        finish(&mut a, Ok(status("me")));
        assert_eq!(room(&a).draft, "pending");
        assert!(!room(&a).error.is_empty());

        for reply in [Err("no".to_owned()), Ok(json!({"sent":true}))] {
            let _ = a.team_act(TeamAct::Send(false));
            let _ = a.team_act(TeamAct::Confirm);
            if reply.is_ok() {
                draft(&mut a, "new")
            }
            finish(&mut a, reply);
            assert!(!room(&a).draft.is_empty());
        }
        assert_eq!(room(&a).draft, "new");
        finish(&mut a, Ok(status("me")));
        let _ = a.team_act(TeamAct::Send(false));
        let _ = a.team_act(TeamAct::Confirm);
        finish(&mut a, Ok(json!({"sent":true})));
        assert!(room(&a).draft.is_empty());
    }

    #[test]
    fn ssh_never_sends_a_login_token_or_posts_in_read_only_mode() {
        let mut a = App::new().0;
        a.far("Ofis", "/one/repo".into());
        let asked = a.far_tells_back(|_| status("ssh"));
        a.ssh.links.values_mut().for_each(|l| l.write = false);
        let task = a.update(PanelAct::Show(crate::panel::Tab::Team).into());
        testing::run(&mut a, task, |m| matches!(m, Msg::Team(_)));
        let token = TeamAct::TokenInput(Token("private credential".into()));
        assert!(!format!("{token:?}").contains("private credential"));
        for act in [
            TeamAct::ToggleLogin,
            token,
            TeamAct::LoginSubmit,
            TeamAct::Draft("abc".into()),
            TeamAct::Send(false),
            TeamAct::Confirm,
            TeamAct::Refresh(true),
        ] {
            let task = a.team_act(act);
            testing::run(&mut a, task, |m| matches!(m, Msg::Team(_)));
        }
        let calls = asked.lock().unwrap();
        assert!(!calls.is_empty());
        assert!(
            calls
                .iter()
                .all(|v| v["action"] == "status" && v.get("token").is_none())
        );
        assert_eq!(room(&a).draft, "abc");
        assert!(room(&a).token_input.is_empty());
        assert!(room(&a).preview.is_none());
        assert!(room(&a).audience(true).contains("SSH"));
    }

    #[test]
    fn old_bridges_are_read_only_and_polling_cannot_override_a_preview() {
        let mut a = App::new().0;
        activate(&mut a, "/one/repo");
        let mut old = status("old");
        old["team_version"] = Value::Null;
        finish(&mut a, Ok(old));
        draft(&mut a, "abc");
        assert!(!room(&a).can_send(true, false));
        let _ = a.team_act(TeamAct::Refresh(false));
        finish(&mut a, Ok(status("new")));
        let _ = a.team_act(TeamAct::Send(true));
        let key = a.team_scope();
        a.team.rooms.get_mut(&key).unwrap().checked_at = None;
        let _ = a.team_follows(true);
        assert!(room(&a).pending.is_none());
        let _ = a.team_act(TeamAct::Cancel);
        let _ = a.team_follows(true);
        assert!(room(&a).pending.is_some());
    }
}
