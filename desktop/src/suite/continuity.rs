//! Explicit project-local hand-offs. Never replay a queue, prompt or permission.
use super::{
    Act, App, Dialog, El, Ink, Look, Msg, Tab, Task, blocking, extra, glyph, press, press_small,
    small,
};
use crate::{pictures, ssh};
use huddlemux_core::{
    chat::Chat,
    json as wire, picture,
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
    pending: bool,
    epoch: u64,
    versions: Value,
    remove: String,
    error: String,
}
type ImageSet = Vec<Vec<u8>>;
type WorkspaceResult = Result<(Value, Vec<ImageSet>), String>;
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Photos,
    Save,
    Load(String, bool),
    Remove(String),
    Done(String, u64, bool, WorkspaceResult),
}
fn msg(a: Action) -> Msg {
    Act::Continuity(a).into()
}
fn capture(t: &Tab, editing: bool, photos: bool) -> (Value, Vec<PathBuf>) {
    let (text, shots) = if let Some((_, edit)) = t.followups.editing.as_ref().filter(|_| editing) {
        (edit, &t.followups.edit_pictures)
    } else {
        (&t.draft, &t.pictures)
    };
    let pos = text.cursor().position;
    let paths = if photos {
        pictures::paths(shots)
            .into_iter()
            .filter(|p| pictures::named(p))
            .collect()
    } else {
        vec![]
    };
    (
        json!({"provider":t.chat.connection.provider().bin(),"api":t.chat.connection.api(),"session":t.chat.id,"text":text.text(),
            "line":pos.line,"column":pos.column,"scroll":t.scroll,"follow":t.follow,
            "edit":editing,"running":t.busy,"pending":!t.pending.is_empty()}),
        paths,
    )
}
fn pack(entries: Vec<(Value, Vec<PathBuf>)>) -> Result<Value, String> {
    if entries.len() > 24 {
        return Err(LIMIT.into());
    }
    let mut budget = continuity::LIMIT;
    let mut tabs = Vec::new();
    for (mut tab, paths) in entries {
        let mut images = Vec::new();
        for path in paths {
            let mut data = Vec::new();
            let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            file.take(budget as u64 + 1)
                .read_to_end(&mut data)
                .map_err(|e| e.to_string())?;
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
    pub(super) fn continuity_act(&mut self, a: Action) -> Task<Msg> {
        let key = self.continuation_key();
        let enabled = self.may_work()
            && (self.current().ssh.is_none()
                || self
                    .ssh_link()
                    .is_some_and(|l| l.knows(continuity::FEATURE)));
        let s = &mut self.extra.suite.continuity;
        if matches!(a, Action::Open) {
            *s = State {
                project: key.clone(),
                epoch: s.epoch,
                ..Default::default()
            };
        }
        if s.project != key {
            return Task::none();
        }
        if !enabled {
            s.pending = false;
            s.error = "SSH için yazma izni ve güncel sunucu gerekir.".into();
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
        let photos = s.photos;
        let dir = self.current().chat.cwd.clone();
        let space = self.current().ssh.as_ref().map(|s| &s.space);
        let mut entries = Vec::new();
        if req["action"] == "save" {
            for tab in self
                .tabs
                .iter()
                .filter(|t| {
                    t.ssh.as_ref().map(|s| &s.space) == space
                        && (space.is_some() || t.chat.cwd == dir)
                })
                .take(25)
            {
                entries.push(capture(tab, false, photos));
                if tab.followups.editing.is_some() {
                    entries.push(capture(tab, true, photos))
                }
            }
        }
        let remote = self.ssh_link().map(|l| (l.pipe.clone(), l.root.clone()));
        req["op"] = json!(continuity::FEATURE);
        blocking(
            move || {
                if req["action"] == "save" {
                    req["tabs"] = pack(entries)?;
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
        let mut jobs = vec![self.update(extra::Act::Leave.into())];
        for (item, photos) in data["tabs"].as_array().into_iter().flatten().zip(paths) {
            let Some(bin) = item["provider"].as_str() else {
                continue;
            };
            let Some(conn) = ssh::provider(bin) else {
                continue;
            };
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
            let draft = item["text"].as_str().unwrap_or("");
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
                        Err(why) => t.error = why,
                    }
                }
            }
            if !copy && !t.busy && !t.fresh {
                t.scroll = item["scroll"].as_f64().unwrap_or(0.).clamp(0., 1e7) as f32;
                t.follow = item["follow"].as_bool().unwrap_or(true);
            }
            jobs.push(self.update(Msg::Focus(id)));
        }
        Task::batch(jobs)
    }
    pub(super) fn continuity_card(&self, c: Ink) -> El<'_> {
        let s = &self.extra.suite.continuity;
        let ready = !s.pending && s.project == self.continuation_key() && self.may_work();
        let send = |a| ready.then(|| msg(a));
        let mut body=column![
            small("Bu projedeki sekmeleri ve taslakları proje bilgisayarında saklar. Yazma izni olan cihazlar okuyabilir. Her kayıt ayrı tutulur.",c.fg),
            small("Çakışmalar ve düzenlenen sıra mesajları ayrı taslak olur. Hiçbir mesaj gönderilmez.",c.muted),
            small(LIMIT,c.muted),
            row![press_small(if s.photos{"✓ Görseller dahil"}else{"Görselleri dahil et"},Look::Outline,send(Action::Photos)),press_small("Yeni kayıt",Look::Primary,send(Action::Save))].spacing(8),
            s.pending.then(||small("Bekleniyor…",c.muted)),
            (!s.error.is_empty()).then(||small(&s.error,c.red))
        ].spacing(8);
        for v in s.versions["versions"].as_array().into_iter().flatten() {
            let Some(id) = v["id"].as_str() else { continue };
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
                        format!("{} · {}   {counts}", time::calendar(at), time::clock(at))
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
                title: "Cihazlar arası devam".into(),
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
