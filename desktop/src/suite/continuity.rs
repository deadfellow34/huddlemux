//! Explicit project-local hand-offs. Never replay a queue, prompt or permission.
use super::{
    Act, App, Dialog, El, Ink, Look, Msg, Tab, Task, blocking, extra, glyph, press, press_small,
    small,
};
use crate::{pictures, ssh};
use huddlemux_core::{
    chat::Chat,
    json as wire,
    picture::{self, Picture},
    remote::bridge::{continuity, files},
    system, time,
};
use iced::widget::{
    column, row,
    text_editor::{Content, Cursor, Position},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

const LIMIT: &str = "En çok 24 sekme ve 568 KB kodlanmış veri kaydedilebilir.";
const FAILED: &str = "Çalışma alanı okunamadı.";
#[derive(Default)]
pub struct State {
    project: String,
    photos: bool,
    choices: Vec<Choice>,
    report: Vec<Outcome>,
    pending: bool,
    epoch: u64,
    versions: Value,
    remove: String,
    error: String,
}
struct Choice {
    id: u64,
    edit: bool,
    title: String,
    selected: bool,
    bytes: usize,
    images: Vec<(Picture, usize, bool)>,
}
impl Choice {
    fn new(tab: &Tab, edit: bool) -> Self {
        let (mut data, pictures) = capture(tab, edit, true);
        data["images"] = json!([]);
        let images = pictures
            .into_iter()
            .map(|picture| {
                let bytes = picture
                    .path
                    .metadata()
                    .ok()
                    .map_or(continuity::LIMIT + 1, |m| {
                        (m.len() as usize)
                            .div_ceil(3)
                            .saturating_mul(4)
                            .saturating_add(2)
                    });
                (picture, bytes, false)
            })
            .collect();
        Self {
            id: tab.id,
            edit,
            title: tab.title.clone(),
            selected: true,
            bytes: data.to_string().len(),
            images,
        }
    }
    fn selected_entry(&self, tab: &Tab) -> Result<(Value, Vec<Picture>), String> {
        let (data, current) = capture(tab, self.edit, true);
        let mut selected = Vec::new();
        for (i, (picture, _, on)) in self.images.iter().enumerate() {
            if !on {
                continue;
            }
            if picture.selection().is_none() || current.get(i) != Some(picture) {
                return Err(FAILED.into());
            }
            picture.verify_selection(&picture.path.metadata().map_err(|e| e.to_string())?)?;
            selected.push(picture.clone());
        }
        Ok((data, selected))
    }
    fn size(&self) -> usize {
        let mut count = 0usize;
        let mut size = self.bytes;
        for (_, bytes, selected) in &self.images {
            if *selected {
                size = size.saturating_add(*bytes).saturating_add(count.min(1));
                count += 1;
            }
        }
        size
    }
}
struct Outcome {
    name: String,
    status: &'static str,
    recovery: String,
    opened: bool,
}
type ImageSet = Vec<Vec<u8>>;
type WorkspaceResult = Result<(Value, Vec<ImageSet>), String>;
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Photos,
    Select(usize, Option<usize>),
    Recover(usize),
    Save,
    Load(String, bool),
    Remove(String),
    Done(String, u64, bool, WorkspaceResult),
}
fn msg(a: Action) -> Msg {
    Act::Continuity(a).into()
}
fn capture(t: &Tab, editing: bool, photos: bool) -> (Value, Vec<Picture>) {
    let (text, shots) = if let Some((_, edit)) = t.followups.editing.as_ref().filter(|_| editing) {
        (edit, &t.followups.edit_pictures)
    } else {
        (&t.draft, &t.pictures)
    };
    let pos = text.cursor().position;
    let images = if photos {
        shots
            .iter()
            .filter(|shot| pictures::named(&shot.file.path))
            .map(|shot| {
                let file = &shot.file;
                // Older drafts can lack a stamp. Pin them at the first preview.
                if file.selection().is_none()
                    && let Ok(meta) = file.path.metadata()
                    && meta.is_file()
                {
                    return Picture::document(file.path.clone(), &meta);
                }
                file.clone()
            })
            .collect()
    } else {
        vec![]
    };
    (
        json!({"provider":t.chat.connection.provider().bin(),"api":t.chat.connection.api(),"session":t.chat.id,"text":text.text(),
            "line":pos.line,"column":pos.column,"scroll":t.scroll,"follow":t.follow,
            "edit":editing,"running":t.busy,"pending":!t.pending.is_empty()}),
        images,
    )
}
fn pack(entries: Vec<(Value, Vec<Picture>)>) -> Result<Value, String> {
    if entries.len() > 24 {
        return Err(LIMIT.into());
    }
    let mut budget = continuity::LIMIT;
    let mut tabs = Vec::new();
    for (mut tab, pictures) in entries {
        let mut images = Vec::new();
        for picture in pictures {
            let mut data = Vec::new();
            if picture.selection().is_none() || !picture.path.is_file() {
                return Err(FAILED.into());
            }
            let file = fs::File::open(&picture.path).map_err(|e| e.to_string())?;
            picture.verify_selection(&file.metadata().map_err(|e| e.to_string())?)?;
            (&file)
                .take(budget as u64 + 1)
                .read_to_end(&mut data)
                .map_err(|e| e.to_string())?;
            picture.verify_selection(&file.metadata().map_err(|e| e.to_string())?)?;
            if data.len() > budget {
                return Err(LIMIT.into());
            }
            picture::ending(&data).ok_or(FAILED)?;
            let encoded = files::encode(&data);
            budget = budget.checked_sub(encoded.len()).ok_or(LIMIT)?;
            images.push(encoded);
        }
        tab["images"] = json!(images);
        tabs.push(tab);
    }
    let data = json!(tabs);
    if data.to_string().len() > continuity::LIMIT {
        return Err(LIMIT.into());
    }
    Ok(data)
}

// The background response can be stale. It must not create any files.
fn unpack(v: &Value, full: bool) -> Result<Vec<ImageSet>, String> {
    let Some(tabs) = v["tabs"].as_array() else {
        return Ok(Vec::new());
    };
    if tabs.len() > 24 || v["tabs"].to_string().len() > continuity::LIMIT {
        return Err(LIMIT.into());
    }
    let mut result = Vec::new();
    for t in tabs {
        let mut paths = Vec::new();
        if full && let Some(images) = t["images"].as_array() {
            if images.len() > picture::MOST {
                return Err(LIMIT.into());
            }
            for data in images {
                let bytes = files::decode(data.as_str().ok_or(FAILED)?).ok_or(FAILED)?;
                picture::ending(&bytes).ok_or(FAILED)?;
                paths.push(bytes);
            }
        }
        result.push(paths);
    }
    Ok(result)
}
// Only called for a live, accepted draft after validating the entire response.
// The hash locates a candidate, but only byte equality permits reuse. A failed
// batch removes only files it created, while holding the same lock as readers.
fn keep_images(dir: &Path, images: ImageSet) -> Result<Vec<PathBuf>, String> {
    if dir.is_symlink() || dir.join("lock").is_symlink() {
        return Err(FAILED.into());
    }
    system::private(dir).map_err(|e| e.to_string())?;
    let _lock = system::lock(&dir.join("lock"), false)?;
    let mut created = Vec::new();
    let result = images
        .into_iter()
        .map(|bytes| {
            let ext = picture::ending(&bytes).ok_or(FAILED)?;
            let path = dir.join(format!(
                "{:016x}.{ext}",
                huddlemux_core::cache::hash(&bytes)
            ));
            match path.symlink_metadata() {
                Ok(meta) => {
                    if !meta.is_file()
                        || meta.len() != bytes.len() as u64
                        || fs::read(&path).map_err(|e| e.to_string())? != bytes
                    {
                        return Err(FAILED.to_string());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let mut options = fs::OpenOptions::new();
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        options.mode(0o600);
                    }
                    let mut file = options
                        .create_new(true)
                        .write(true)
                        .open(&path)
                        .map_err(|e| e.to_string())?;
                    created.push(path.clone());
                    file.write_all(&bytes).map_err(|e| e.to_string())?;
                }
                Err(e) => return Err(e.to_string()),
            }
            Ok(path)
        })
        .collect::<Result<Vec<_>, String>>();
    if result.is_err() {
        for path in created {
            let _ = fs::remove_file(path);
        }
    }
    result
}
impl App {
    fn continuation_key(&self) -> String {
        format!(
            "{}:{}",
            self.profile_key(),
            self.ssh_link().map_or(0, |l| l.generation)
        )
    }
    fn continuity_problem(&self) -> Option<&'static str> {
        let s = self.current().ssh.as_ref()?;
        match self.ssh_link() {
            Some(l) if !s.lost && !l.pipe.closed() => {
                if !l.knows(continuity::FEATURE) {
                    Some("Uzak CLI bu özelliği desteklemiyor.")
                } else if !l.write {
                    Some("Devam etmek için sohbette Yazmayı aç düğmesini kullan.")
                } else if !self.may_work() {
                    Some("Bu SSH sohbeti şu anda yazmaya uygun değil.")
                } else {
                    None
                }
            }
            _ => Some("SSH bağlantısı kapalı. Önce yeniden bağlan."),
        }
    }
    pub(super) fn continuity_act(&mut self, a: Action) -> Task<Msg> {
        let key = self.continuation_key();
        let problem = self.continuity_problem();
        if matches!(a, Action::Open) {
            let dir = &self.current().chat.cwd;
            let space = self.current().ssh.as_ref().map(|s| &s.space);
            let mut choices = Vec::new();
            for tab in self.tabs.iter().filter(|t| {
                t.ssh.as_ref().map(|s| &s.space) == space && (space.is_some() || &t.chat.cwd == dir)
            }) {
                choices.push(Choice::new(tab, false));
                if tab.followups.editing.is_some() {
                    choices.push(Choice::new(tab, true));
                }
            }
            let s = &mut self.extra.suite.continuity;
            *s = State {
                project: key.clone(),
                choices,
                epoch: s.epoch,
                ..Default::default()
            };
        }
        let s = &mut self.extra.suite.continuity;
        if s.project != key {
            return Task::none();
        }
        if problem.is_some() {
            s.pending = false;
            s.error.clear();
            return Task::none();
        }
        if let Action::Done(origin, epoch, full, res) = a {
            if epoch != s.epoch || origin != key {
                return Task::none();
            }
            s.pending = false;
            return match res {
                Ok((data, paths)) if data["tabs"].is_array() => {
                    self.restore_workspace(data, paths, full)
                }
                Ok((data, _)) => {
                    s.versions = data;
                    Task::none()
                }
                Err(e) => {
                    s.error = e;
                    Task::none()
                }
            };
        }
        if s.pending {
            return Task::none();
        }
        let mut full = false;
        let mut req = match a {
            Action::Open => json!({"action":"list"}),
            Action::Photos => {
                s.photos = !s.photos;
                for tab in &mut s.choices {
                    for image in &mut tab.images {
                        image.2 = s.photos;
                    }
                }
                return Task::none();
            }
            Action::Select(i, image) => {
                if let Some(choice) = s.choices.get_mut(i) {
                    if let Some(j) = image {
                        if let Some(entry) = choice.images.get_mut(j) {
                            entry.2 = !entry.2;
                        }
                    } else {
                        choice.selected = !choice.selected;
                    }
                }
                return Task::none();
            }
            Action::Recover(i) => {
                if let Some(row) = s.report.get(i).filter(|r| !r.recovery.is_empty()) {
                    return iced::clipboard::write(row.recovery.clone());
                }
                return Task::none();
            }
            Action::Save => json!({"action":"save"}),
            Action::Load(id, all) => {
                full = all;
                json!({"action":"get","item_id":id})
            }
            Action::Remove(id) if s.remove == id => {
                json!({"action":"delete","item_id":id,"confirmed":true})
            }
            Action::Remove(id) => {
                s.remove = id;
                return Task::none();
            }
            Action::Done(..) => unreachable!(),
        };
        s.remove.clear();
        s.pending = true;
        s.error.clear();
        s.epoch = s.epoch.wrapping_add(1);
        let epoch = s.epoch;
        let mut entries = Vec::new();
        if req["action"] == "save" {
            for choice in s.choices.iter().filter(|c| c.selected) {
                let Some(tab) = self
                    .tabs
                    .iter()
                    .find(|t| t.id == choice.id && (!choice.edit || t.followups.editing.is_some()))
                else {
                    s.pending = false;
                    s.error = FAILED.into();
                    return Task::none();
                };
                match choice.selected_entry(tab) {
                    Ok(entry) => entries.push(entry),
                    Err(why) => {
                        s.pending = false;
                        s.error = why;
                        return Task::none();
                    }
                }
            }
        }
        let dir = self.current().chat.cwd.clone();
        let remote = self.ssh_link().map(|l| (l.pipe.clone(), l.root.clone()));
        req["op"] = json!(continuity::FEATURE);
        blocking(
            move || {
                if req["action"] == "save" {
                    req["tabs"] = pack(entries)?;
                    let host = std::env::var("COMPUTERNAME")
                        .or_else(|_| std::env::var("HOSTNAME"))
                        .ok()
                        .or_else(|| {
                            let out = std::process::Command::new("hostname").output().ok()?;
                            out.status
                                .success()
                                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
                        })
                        .unwrap_or_else(|| std::env::consts::OS.to_owned());
                    req["device"] = json!(
                        host.split('.')
                            .next()
                            .unwrap_or_default()
                            .chars()
                            .take(48)
                            .collect::<String>()
                    );
                }
                let result = if let Some((pipe, root)) = remote {
                    req["project"] = json!(root);
                    pipe.suite_request(req)?.1
                } else {
                    let raw = req.to_string();
                    let v = wire::parse(raw.as_bytes()).ok_or(FAILED)?;
                    serde_json::from_str(&continuity::handle(&dir, &v)?)
                        .map_err(|e| e.to_string())?
                };
                let photos = unpack(&result, full)?;
                Ok((result, photos))
            },
            move |r| msg(Action::Done(key.clone(), epoch, full, r)),
        )
    }
    fn restore_workspace(&mut self, data: Value, paths: Vec<ImageSet>, full: bool) -> Task<Msg> {
        let dir = self.current().chat.cwd.clone();
        let space = self.current().ssh.as_ref().map(|s| s.space.clone());
        let mut report = Vec::new();
        let mut jobs = vec![self.update(extra::Act::Leave.into())];
        for (item, photos) in data["tabs"].as_array().into_iter().flatten().zip(paths) {
            let draft = item["text"].as_str().unwrap_or("");
            report.push(Outcome {
                name: format!(
                    "{} · {}",
                    report.len() + 1,
                    item["provider"].as_str().unwrap_or("?")
                ),
                status: "Atlandı · desteklenmeyen sağlayıcı",
                recovery: if full { draft.into() } else { String::new() },
                opened: false,
            });
            let row = report.last_mut().unwrap();
            let Some(bin) = item["provider"].as_str() else {
                continue;
            };
            let Some(conn) = ssh::provider(bin) else {
                continue;
            };
            row.status = "Atlandı · API kullanılamıyor";
            let conn = if item["api"] == true {
                if space.is_some() {
                    continue;
                }
                let Ok(api) =
                    huddlemux_core::connection::Connection::resolve(conn.provider(), Some(true))
                else {
                    continue;
                };
                api
            } else {
                conn
            };
            let session = item["session"].as_str().filter(|s| !s.is_empty());
            row.status = "Atlandı · oturum bulunamadı";
            let has = full && (!draft.is_empty() || !photos.is_empty());
            let mut found = None;
            if let Some(session) = session {
                let same = |t: &Tab| {
                    t.chat.id.as_deref() == Some(session)
                        && t.chat.connection == conn
                        && t.ssh.as_ref().map(|s| &s.space) == space.as_ref()
                        && (space.is_some() || t.chat.cwd == dir)
                };
                found = self.tabs.iter().find(|t| same(t)).map(|t| t.id);
                if found.is_none() {
                    if let Some(link) = self.ssh_link() {
                        if let Some(k) = link
                            .rows
                            .iter()
                            .find(|r| r["session"] == session && r["provider"] == bin)
                            .and_then(|r| r["key"].as_u64())
                        {
                            jobs.push(self.ssh_event(ssh::Ui::Open(k)));
                        }
                    } else if let Some(i) = self.library.rows.iter().position(|r| {
                        r.chat.id.as_deref() == Some(session)
                            && r.chat.cwd == dir
                            && r.chat.connection == conn
                    }) {
                        jobs.push(self.update(Msg::Open(i)));
                    }
                    found = self.tabs.iter().find(|t| same(t)).map(|t| t.id);
                }
            }
            if !has && found.is_none() {
                continue;
            }
            let existing = found.and_then(|id| self.tabs.iter().find(|t| t.id == id));
            let copy = has
                && (item["edit"] == true
                    || existing.is_none_or(|t| {
                        !t.draft.is_empty() || t.laden() || t.busy || t.followups.editing.is_some()
                    }));
            let existing_missing = existing.is_none();
            row.status = "Atlandı · sekme açılamadı";
            let id = if copy {
                if let Some(host) = &space {
                    self.far_chat(host, conn)
                } else {
                    let Ok(chat) = Chat::at(conn, dir.clone(), None) else {
                        continue;
                    };
                    self.serial += 1;
                    self.tabs
                        .push(Tab::new(self.serial, chat, "Taslak kopyası".into()));
                    self.serial
                }
            } else if let Some(id) = found {
                id
            } else {
                continue;
            };
            let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
                continue;
            };
            row.opened = true;
            row.recovery.clear();
            row.status = if copy && item["edit"] == true {
                "Kopyalandı · düzenlenen mesaj"
            } else if copy && existing_missing {
                "Kopyalandı · oturum bulunamadı"
            } else if copy {
                "Kopyalandı · mevcut taslak veya görev korundu"
            } else {
                "Açıldı"
            };
            if has {
                if copy {
                    t.title = "Taslak kopyası".into()
                }
                t.draft = Content::with_text(draft);
                let line = (item["line"].as_u64().unwrap_or(0) as usize)
                    .min(draft.split('\n').count() - 1);
                let column = (item["column"].as_u64().unwrap_or(0) as usize)
                    .min(draft.split('\n').nth(line).unwrap_or("").chars().count());
                t.draft.move_to(Cursor {
                    position: Position { line, column },
                    selection: None,
                });
                if !photos.is_empty() {
                    match system::own()
                        .and_then(|dir| keep_images(&dir.join("workspace-images"), photos))
                    {
                        Ok(paths) => t.pictures = pictures::kept(paths),
                        Err(why) => {
                            t.error = why;
                            row.status = "Açıldı · görsel kaydedilemedi";
                        }
                    }
                }
            }
            if !copy && !t.busy && !t.fresh {
                t.scroll = item["scroll"].as_f64().unwrap_or(0.).clamp(0., 1e7) as f32;
                t.follow = item["follow"].as_bool().unwrap_or(true);
            }
            jobs.push(self.update(Msg::Focus(id)));
        }
        self.extra.suite.continuity.report = report;
        self.extra.card = Some(extra::Card::Suite(super::DialogKind::Continuity));
        Task::batch(jobs)
    }
    pub(super) fn continuity_card(&self, c: Ink) -> El<'_> {
        let s = &self.extra.suite.continuity;
        let problem = self.continuity_problem();
        let ready = !s.pending && s.project == self.continuation_key() && problem.is_none();
        let send = |a| ready.then(|| msg(a));
        let mut body=column![
            small("Bu projedeki sekmeleri ve taslakları proje bilgisayarında saklar. Yazma izni olan cihazlar okuyabilir. Her kayıt ayrı tutulur.",c.fg),
            small("Çakışmalar ve düzenlenen sıra mesajları ayrı taslak olur. Hiçbir mesaj gönderilmez.",c.muted),
            small(LIMIT,c.muted),
            problem.map(|reason| small(reason, c.gold)),
            self.ssh_link().is_some_and(|l| !l.pipe.closed() && !l.knows(continuity::FEATURE)).then(|| press_small("Uzak CLI sürümünü denetle", Look::Outline, Some(super::guide::Page::Health.message()))),

            s.pending.then(||small("Bekleniyor…",c.muted)),
            (!s.error.is_empty()).then(||small(&s.error,c.red))
        ].spacing(8);
        if !s.report.is_empty() {
            let opened = s.report.iter().filter(|r| r.opened).count();
            body = body.push(small(format!("{opened}/{}", s.report.len()), c.fg));
            for (i, result) in s.report.iter().enumerate() {
                body = body.push(small(
                    format!("{} · {}", result.name, crate::lang::say(result.status)),
                    if result.opened { c.fg } else { c.gold },
                ));
                if !result.recovery.is_empty() {
                    body = body.push(press_small(
                        "Taslağı kopyala",
                        Look::Outline,
                        send(Action::Recover(i)),
                    ));
                }
            }
        }
        let target = self
            .ssh_link()
            .map(|l| format!("SSH · {}", l.profile.id()))
            .unwrap_or_else(|| crate::lang::say("Bu bilgisayar").into_owned());
        let count = s.choices.iter().filter(|t| t.selected).count();
        let used = s
            .choices
            .iter()
            .filter(|t| t.selected)
            .fold(2 + count.saturating_sub(1), |n, t| {
                n.saturating_add(t.size())
            });
        let left = continuity::LIMIT as i128 - used as i128;
        let valid = (1..=24).contains(&count) && left >= 0;
        let label = crate::lang::say(if left < 0 {
            "Sınır aşımı"
        } else {
            "Kalan alan"
        });
        let kb = |bytes: usize| {
            if bytes > 0 && bytes < 11 {
                "<0.01 KB".to_owned()
            } else {
                format!("{:.2} KB", bytes as f64 / 1024.)
            }
        };
        let remaining = kb(left.unsigned_abs() as usize);
        body = body.push(small(
            format!("{target} · {count}/24 · {label} {remaining}"),
            if valid { c.fg } else { c.red },
        ));
        body = body.push(
            row![
                press_small(
                    if s.photos {
                        "Görselleri çıkar"
                    } else {
                        "Görselleri dahil et"
                    },
                    Look::Outline,
                    send(Action::Photos)
                ),
                press_small(
                    "Yeni kayıt",
                    Look::Primary,
                    send(Action::Save).filter(|_| valid)
                )
            ]
            .spacing(8),
        );
        let mark = |on: bool| if on { "✓" } else { "○" };
        for (i, tab) in s.choices.iter().enumerate() {
            let title: String = tab.title.chars().take(36).collect();
            let edit = if tab.edit {
                crate::lang::say("Düzenle")
            } else {
                "".into()
            };
            body = body.push(press_small(
                format!(
                    "{} {} · {title} {edit} · {}",
                    mark(tab.selected),
                    i + 1,
                    kb(tab.size())
                ),
                Look::Outline,
                send(Action::Select(i, None)),
            ));
            if tab.selected {
                for (j, (picture, bytes, on)) in tab.images.iter().enumerate() {
                    let name: String = picture.name().chars().take(36).collect();
                    body = body.push(press_small(
                        format!("   {} {name} · {}", mark(*on), kb(*bytes)),
                        Look::Outline,
                        send(Action::Select(i, Some(j))),
                    ));
                }
            }
        }
        for v in s.versions["versions"].as_array().into_iter().flatten() {
            let Some(id) = v["id"].as_str() else { continue };
            let short = id.chars().take(8).collect::<String>();
            if v["damaged"] == true {
                let label = if crate::lang::english() {
                    "Damaged record"
                } else {
                    "Bozuk kayıt"
                };
                body = body.push(
                    row![
                        small(format!("{label} · {short}"), c.fg),
                        press_small(
                            if s.remove == id {
                                "Silmeyi onayla"
                            } else {
                                "Sil"
                            },
                            Look::Danger,
                            send(Action::Remove(id.into()))
                        )
                    ]
                    .spacing(6),
                );
                continue;
            }
            let device = v["device"].as_str().unwrap_or_default();
            let at = v["at"].as_i64().unwrap_or(0);
            body = body
                .push(small(
                    {
                        let words = if crate::lang::english() {
                            ["tabs", "drafts", "images", "running", "pending"]
                        } else {
                            ["sekme", "taslak", "görsel", "çalışıyor", "bekliyor"]
                        };
                        let counts = ["tabs", "drafts", "photos", "running", "pending"]
                            .iter()
                            .zip(words)
                            .filter(|(k, _)| v[**k] != 0)
                            .map(|(k, w)| format!("{} {w}", v[*k]))
                            .collect::<Vec<_>>()
                            .join(" · ");
                        format!(
                            "{} · {} · {device} #{short}   {counts}",
                            time::calendar(at),
                            time::clock(at)
                        )
                    },
                    c.fg,
                ))
                .push(
                    row![
                        press_small(
                            "Burada devam et",
                            Look::Primary,
                            send(Action::Load(id.into(), true))
                        ),
                        press_small(
                            "Yalnızca sohbetler",
                            Look::Outline,
                            send(Action::Load(id.into(), false))
                        ),
                        press_small(
                            if s.remove == id {
                                "Silmeyi onayla"
                            } else {
                                "Sil"
                            },
                            Look::Danger,
                            send(Action::Remove(id.into()))
                        )
                    ]
                    .spacing(6),
                );
        }
        self.dialog(
            Dialog {
                title: super::DialogKind::Continuity.title().into(),
                sign: glyph("swap", c.fg, 18.),
                body,
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Yenile",
                        Look::Outline,
                        (!s.pending).then(|| msg(Action::Open))
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 660.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copies_reuse_verified_images_and_rollback_preserves_old_drafts() {
        let dir = std::env::temp_dir().join(format!(
            "workspace-test-{:016x}",
            huddlemux_core::cache::hash(std::time::SystemTime::now())
        ));
        let image = b"GIF89a1".to_vec();
        let other = b"GIF89a2".to_vec();
        let saved = keep_images(&dir, vec![image.clone()]).unwrap();
        assert_eq!(saved, keep_images(&dir, vec![image.clone()]).unwrap());
        assert!(keep_images(&dir, vec![image.clone(), other, vec![1]]).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2); // one image and the lock
        assert_eq!(fs::read(&saved[0]).unwrap(), image);
        fs::write(&saved[0], b"GIF89az").unwrap();
        assert!(keep_images(&dir, vec![image]).is_err());
        assert_eq!(fs::read(&saved[0]).unwrap(), b"GIF89az");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn replacing_an_image_after_preview_or_before_packing_cancels_the_save() {
        let mut app = App::new().0;
        let path = std::env::temp_dir().join(format!(
            "handoff-{}.gif",
            huddlemux_core::remote::random_code().unwrap()
        ));
        fs::write(&path, b"GIF89a1").unwrap();
        app.tab().pictures = pictures::kept(vec![path.clone()]);
        let mut legacy = Choice::new(app.current(), false);
        legacy.images[0].2 = true;
        app.tab().pictures[0].file = Picture::open(&path).unwrap();
        let mut choice = Choice::new(app.current(), false);
        choice.images[0].2 = true;
        let entry = choice.selected_entry(app.current()).unwrap();
        assert!(pack(vec![entry.clone()]).is_ok());

        fs::write(&path, b"GIF89a-replacement").unwrap();
        assert!(pack(vec![entry]).is_err());
        assert!(choice.selected_entry(app.current()).is_err());
        app.tab().pictures[0].file = Picture::kept(path.clone());
        assert!(legacy.selected_entry(app.current()).is_err());
        app.tab().pictures[0].file = Picture::open(&path).unwrap();
        assert!(choice.selected_entry(app.current()).is_err());
        choice.images[0].2 = false;
        assert!(pack(vec![choice.selected_entry(app.current()).unwrap()]).is_ok());
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn deselecting_an_oversize_image_leaves_the_exact_tab_budget() {
        let app = App::new().0;
        let mut choice = Choice::new(app.current(), false);
        choice
            .images
            .push((Picture::kept("big.png".into()), continuity::LIMIT, true));
        assert!(choice.size() > continuity::LIMIT);
        choice.images[0].2 = false;
        let packed = pack(vec![capture(app.current(), false, false)]).unwrap();
        assert_eq!(choice.size() + 2, packed.to_string().len());
    }
    #[test]
    fn unsupported_tabs_keep_a_recoverable_draft() {
        let mut app = App::new().0;
        let _ = app.restore_workspace(
            json!({"tabs":[{"provider":"unknown", "text":"save me"}]}),
            vec![vec![]],
            true,
        );
        let row = &app.extra.suite.continuity.report[0];
        assert!(!row.opened);
        assert_eq!(row.recovery, "save me");
    }
    #[test]
    fn incoming_conflict_is_a_separate_draft_and_never_sent() {
        let mut a = App::new().0;
        a.tab().chat.cwd = std::env::temp_dir();
        a.tab().chat.id = Some("example".into());
        a.tab().draft = Content::with_text("mine");
        let id = a.current().id;
        let mut entry = capture(a.current(), false, false).0;
        entry["text"] = json!("other");
        let _ = a.restore_workspace(json!({"tabs":[entry]}), vec![vec![]], true);
        assert_eq!(
            a.tabs.iter().find(|t| t.id == id).unwrap().draft.text(),
            "mine"
        );
        assert!(
            a.tabs
                .iter()
                .any(|t| t.id != id && t.draft.text() == "other" && !t.busy)
        );
    }
}
