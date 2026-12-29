//! "Asistan sürümleri": how old the assistants are, here and on the connected computers, and
//! the press that lets one renew itself with its own command. Which programs those are and
//! what they are told is fixed in the core (renewal.rs), on both computers.
use super::{GAP, MARK, still_inset, words::title};
use crate::{
    app::{App, Msg, Tab, blocking},
    kit::{Look, copied, heading, mark_in, notice, press, sheet},
    probes::Probe,
    ssh::{Link, Pipe},
    theme::Ink,
    toast::Toast,
    view::{El, small},
};
use huddlemux_core::{
    connection::Connection,
    model::clean,
    renewal::{self, Done, Standing},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    widget::{Column, column, container, row},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

/// This computer among the others, which have the id of their profile.
const HERE: &str = "";
/// Words of a program on another computer are cut to this.
const LINES: usize = 26;
const LINE: usize = 400;
const OLD: &str = "Uzak bilgisayardaki Huddlemux bunu bilmiyor, orada güncelle";
const CLOSED: &str = "SSH bağlantısı kapalı.";
/// So long another computer may take. The update there has an end of its own before that.
const LOOK: Duration = Duration::from_secs(60);
const RENEW: Duration = Duration::from_secs(25 * 60);

#[derive(Clone, Debug)]
pub enum Act {
    Told(String, Result<Vec<Standing>, String>),
    Renew(String, Connection),
    Ended(String, Connection, Result<Done, String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        Msg::Versions(act)
    }
}
/// What is known of one computer.
#[derive(Default)]
struct Place {
    looks: bool,
    told: Vec<Standing>,
    why: Option<String>,
    /// One at a time: they can share an installer.
    runs: Option<Connection>,
    ends: HashMap<Connection, Result<Done, String>>,
}
#[derive(Default)]
pub struct Versions(HashMap<String, Place>);
impl Versions {
    /// A program of this computer is being replaced.
    pub(crate) fn runs_here(&self) -> Option<&'static str> {
        self.0.get(HERE)?.runs.map(title)
    }
    /// The same on the computer with this profile.
    pub(crate) fn runs_at(&self, id: &str) -> bool {
        self.0.get(id).is_some_and(|place| place.runs.is_some())
    }
}

/// The host's own answer, whatever it is, becomes a few numbers of three known programs.
fn told(v: &Value) -> Vec<Standing> {
    let rows = v["assistants"].as_array().map_or(&[][..], Vec::as_slice);
    let text = |v: &Value| renewal::told_version(v.as_str().unwrap_or_default());
    let known = renewal::known().map(|conn| {
        let bin = conn.provider().bin();
        let row = rows.iter().take(16).find(|r| r["bin"] == bin);
        let row = row.unwrap_or(&Value::Null);
        Standing {
            bin: bin.into(),
            installed: row["installed"] == true,
            version: text(&row["version"]),
            newer: text(&row["newer"]),
        }
    });
    known.collect()
}
fn ended(v: &Value) -> Done {
    let text = |name: &str| v[name].as_str().unwrap_or_default();
    Done {
        well: v["well"] == true,
        before: renewal::told_version(text("before")),
        after: renewal::told_version(text("after")),
        said: neat(text("said")),
    }
}
/// Plain words of a program, line by line.
fn neat(words: &str) -> String {
    let lines = words.lines().take(LINES);
    let cut = lines.map(|line| clean(&line.chars().take(LINE).collect::<String>()));
    let full = cut.filter(|line| !line.is_empty());
    full.collect::<Vec<_>>().join("\n")
}

/// Asks another computer, but not for ever: one that only says "wait" would hold the row.
fn within(pipe: Arc<Pipe>, req: Value, most: Duration) -> Result<Value, String> {
    let start = Instant::now();
    let (goes_on, stop) = mpsc::channel::<()>();
    let (done, over) = mpsc::channel::<()>();
    thread::spawn(move || {
        let _ = over.recv_timeout(most);
        drop(goes_on)
    });
    let answer = pipe.checked(req, &stop).map(|(_, v)| v);
    drop(done);
    answer.map_err(|why| match start.elapsed() < most {
        true => neat(&why),
        false => {
            "Uzak bilgisayar bunu bitirdiğini söylemedi. Biraz sonra sürümüne yeniden bak.".into()
        }
    })
}

impl App {
    /// The open connections, one for each computer. One that may change something goes first.
    fn far_places(&self) -> Vec<&Link> {
        let open = self.ssh.links.values().filter(|l| !l.pipe.closed());
        let mut all: Vec<_> = open.collect();
        let front = self.ssh_link().map(|l| l.profile.id());
        all.sort_by_cached_key(|l| {
            let id = l.profile.id();
            (front.as_ref() != Some(&id), id, !l.write, l.root.clone())
        });
        all.dedup_by_key(|l| l.profile.id());
        all
    }
    fn place_there(&self, id: &str) -> Option<&Link> {
        self.far_places().into_iter().find(|l| l.profile.id() == id)
    }
    /// Asks every computer that is connected, and this one.
    pub(crate) fn versions_look(&mut self) -> Task<Msg> {
        // Tests and pictures start no program.
        if cfg!(any(test, feature = "visual-test")) {
            return Task::none();
        }
        let far = self.far_places().into_iter().map(|l| l.profile.id());
        let all: Vec<_> = std::iter::once(HERE.to_owned()).chain(far).collect();
        Task::batch(all.into_iter().map(|id| self.version_look(id)))
    }
    fn version_look(&mut self, id: String) -> Task<Msg> {
        let link = self.place_there(&id);
        let ask = link.filter(|l| knows(l)).map(|l| {
            let req = json!({"op":renewal::FEATURE,"project":l.root,"action":"look"});
            (l.pipe.clone(), req)
        });
        if id != HERE && ask.is_none() {
            return Task::none();
        }
        let place = self.versions.0.entry(id.clone()).or_default();
        if place.looks || place.runs.is_some() {
            return Task::none();
        }
        place.looks = true;
        let dir = self.near_dir();
        let look = move || match ask {
            Some((pipe, req)) => within(pipe, req, LOOK).map(|v| told(&v)),
            None => renewal::stand(&dir),
        };
        blocking(look, move |all| Act::Told(id.clone(), all).into())
    }
    /// A chat of this window works with the program on that computer.
    fn uses(&self, id: &str, conn: Connection) -> bool {
        let there = |t: &Tab| match &t.ssh {
            None => id == HERE,
            Some(far) => {
                let link = self.ssh.links.get(&far.space);
                link.is_some_and(|l| l.profile.id() == id)
            }
        };
        let same = |t: &Tab| t.chat.connection.provider() == conn.provider();
        let works = |t: &Tab| t.busy || t.approval.is_some() || t.works();
        // Another computer looks at its tasks itself.
        let mut tasks = self.list.briefs.iter();
        id == HERE && tasks.any(|b| b.works_with(conn.provider()))
            || self.tabs.iter().any(|t| same(t) && there(t) && works(t))
    }
    /// The folder in view on this computer. No program inside of it is started.
    fn near_dir(&self) -> PathBuf {
        let near = |t: &&Tab| t.ssh.is_none();
        let t = std::iter::once(self.current()).chain(&self.tabs).find(near);
        t.map_or_else(PathBuf::new, |t| t.chat.cwd.clone())
    }
    /// A message now would start a program that is just being replaced.
    pub(crate) fn waits_for_version(&mut self) -> Option<Task<Msg>> {
        let t = self.current();
        let conn = t.chat.connection;
        let id = match &t.ssh {
            None => HERE.to_owned(),
            Some(far) => self.ssh.links.get(&far.space)?.profile.id(),
        };
        let runs = self.versions.0.get(&id)?.runs?;
        (runs.provider() == conn.provider()).then(|| {
            let words = format!(
                "{} güncelleniyor. Bitince gönder, yazdıkların kalır.",
                title(runs)
            );
            self.toast(Toast::waiting(words))
        })
    }
    pub(crate) fn versions_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Told(id, all) => {
                let place = self.versions.0.entry(id).or_default();
                place.looks = false;
                match all {
                    Ok(all) => (place.told, place.why) = (all, None),
                    Err(why) => place.why = Some(neat(&why)),
                }
                Task::none()
            }
            Act::Renew(id, conn) => self.version_renew(id, conn),
            Act::Ended(id, conn, end) => {
                let place = self.versions.0.entry(id.clone()).or_default();
                place.runs = None;
                let well = end.as_ref().is_ok_and(|done| done.well);
                place.ends.insert(conn, end);
                let look = self.version_look(id.clone());
                // What the last check has said of the old program counts no more.
                let dir = &self.current().chat.cwd;
                let checked = well && id == HERE && self.diagnostics.proof(conn, dir).is_some();
                let again = checked.then(|| self.update(Msg::Probe(conn, Probe::Check)));
                Task::batch([look, again.unwrap_or_else(Task::none)])
            }
        }
    }
    fn version_renew(&mut self, id: String, conn: Connection) -> Task<Msg> {
        if !renewal::known().any(|one| one == conn) {
            return Task::none();
        }
        let ended = |end| Act::Ended(id.clone(), conn, end).into();
        if self.uses(&id, conn) {
            return self.update(ended(Err(renewal::USED.into())));
        }
        let bin = conn.provider().bin();
        let ask = self
            .place_there(&id)
            .filter(|l| knows(l) && l.write)
            .map(|l| {
                let req =
                    json!({"op":renewal::FEATURE,"project":l.root,"action":"renew","bin":bin});
                (l.pipe.clone(), req)
            });
        if id != HERE && ask.is_none() {
            return self.update(ended(Err(CLOSED.into())));
        }
        let place = self.versions.0.entry(id.clone()).or_default();
        if place.runs.is_some() {
            return Task::none();
        }
        place.runs = Some(conn);
        place.ends.remove(&conn);
        // No assistant is touched by a test or a picture.
        if cfg!(any(test, feature = "visual-test")) {
            return Task::none();
        }
        let dir = self.near_dir();
        let renew = move || match ask {
            Some((pipe, req)) => within(pipe, req, RENEW).map(|v| self::ended(&v)),
            None => renewal::renew(bin, &dir, false),
        };
        blocking(renew, move |end| Act::Ended(id.clone(), conn, end).into())
    }

    /// One card for each computer. A chat on another one has only that in view.
    pub(crate) fn versions_view(&self, c: Ink) -> Column<'_, Msg> {
        let far = self.far_places().into_iter();
        let mut cards: Vec<_> = far.map(|l| self.versions_there(l, c)).collect();
        if self.current().ssh.is_some() {
            cards.truncate(1)
        } else {
            let title = heading("Bu bilgisayardaki asistanların sürümü", c);
            let here = column![title, self.versions_of(HERE, true, c)];
            cards.insert(0, here.spacing(8).into())
        }
        let hint = "Güncelle, programın kendi güncelleme komutunu çalıştırır. Claude Code ve Antigravity yeni bir sürüm olup olmadığını ancak o zaman söyler.";
        Column::with_children(cards)
            .push(small(hint, c.muted))
            .spacing(16)
    }
    fn versions_there(&self, link: &Link, c: Ink) -> El<'_> {
        let title = format!("{} üzerindeki asistanların sürümü", link.profile.name);
        let body = match (knows(link), link.write) {
            (true, write) => {
                let hint = "Salt okunur bağlantıda güncelleme yapılamaz.";
                let hint = (!write).then(|| small(hint, c.muted));
                column![self.versions_of(&link.profile.id(), write, c), hint].spacing(8)
            }
            (false, _) => {
                let line = container(small(OLD, c.muted)).width(Fill);
                let line = row![line, self.update_act(Some(link))].spacing(16);
                column![sheet([line.align_y(Center).into()], still_inset(), c)]
            }
        };
        column![heading(title, c), body].spacing(8).into()
    }
    /// `free`: something may be changed there.
    fn versions_of(&self, id: &str, free: bool, c: Ink) -> El<'_> {
        let nothing = Place::default();
        let place = self.versions.0.get(id);
        if let Some(why) = place.and_then(|p| p.why.clone()) {
            return notice("warn", c.red, why, c);
        }
        let place = place.unwrap_or(&nothing);
        let rows = renewal::known().map(|conn| {
            let one = place.told.iter().find(|s| s.bin == conn.provider().bin());
            let runs = place.runs == Some(conn);
            let words = match (runs, one) {
                (true, _) => "Güncelleme sürüyor…".to_owned(),
                (_, Some(one)) => stands(one, place.ends.get(&conn)),
                _ => "Sürümüne bakılıyor…".to_owned(),
            };
            let there = one.is_some_and(|one| one.installed);
            let renew = Act::Renew(id.to_owned(), conn).into();
            let button = (free && there && !runs).then(|| {
                let newer = one.is_some_and(|one| !one.newer.is_empty());
                let look = if newer { Look::Primary } else { Look::Outline };
                press("Güncelle", look, place.runs.is_none().then_some(renew))
            });
            let tone = if there {
                c.provider(conn.provider())
            } else {
                c.muted
            };
            let name = crate::lang::text(title(conn)).size(14);
            let ink = if there { c.fg } else { c.muted };
            let line = row![
                container(mark_in(conn.provider(), MARK, tone)).center_x(MARK),
                column![name.color(ink), small(words, c.muted)]
                    .spacing(2)
                    .width(Fill),
                button
            ];
            let told = place.ends.get(&conn).and_then(|end| said(end, c));
            column![line.spacing(GAP).align_y(Center), told]
                .spacing(10)
                .into()
        });
        sheet(rows.collect::<Vec<_>>(), still_inset(), c)
    }
}
fn knows(link: &Link) -> bool {
    link.features.iter().any(|f| f == renewal::FEATURE)
}
/// How a program stands, in one line.
fn stands(one: &Standing, end: Option<&Result<Done, String>>) -> String {
    let version = &one.version;
    match (one.installed, version.is_empty(), end) {
        (false, ..) => "Kurulu değil".into(),
        (_, true, _) => "Kurulu, sürümü okunamadı".into(),
        (.., Some(Ok(done))) if !done.before.is_empty() && done.before != *version => {
            format!("{} sürümünden {version} sürümüne güncellendi", done.before)
        }
        _ if !one.newer.is_empty() => format!("{version} sürümü, {} hazır", one.newer),
        (.., Some(Ok(done))) if done.well => format!("{version} sürümü, değişmedi"),
        _ => format!("{version} sürümü"),
    }
}
/// What went wrong, or why nothing has changed: the program knows it best.
fn said<'a>(end: &Result<Done, String>, c: Ink) -> Option<El<'a>> {
    let done = match end {
        Ok(done) => done,
        Err(why) => return Some(notice("warn", c.red, why.as_str(), c)),
    };
    let told = !done.said.is_empty();
    let words = told.then(|| copied(done.said.as_str(), "Çıktıyı kopyala", true, c));
    if done.well {
        return words.filter(|_| done.before == done.after);
    }
    let why = if told {
        "Güncelleme tamamlanamadı. Program şunu yazdı:"
    } else {
        "Güncelleme tamamlanamadı, program neden söylemedi."
    };
    Some(
        column![notice("warn", c.red, why, c), words]
            .spacing(8)
            .into(),
    )
}
#[cfg(feature = "visual-test")]
impl Versions {
    /// One that is up to date, one that has a newer version and one that failed.
    pub(crate) fn sample(&mut self) {
        let numbers = [("2.1.358", ""), ("0.180.0", "0.181.0"), ("1.6.5", "")];
        let place = self.0.entry(HERE.into()).or_default();
        let known = renewal::known().zip(numbers);
        let all = known.map(|(conn, (version, newer))| Standing {
            bin: conn.provider().bin().into(),
            installed: true,
            version: version.into(),
            newer: newer.into(),
        });
        place.told = all.collect();
        let failed = Done {
            said: "error: network is down".into(),
            ..Default::default()
        };
        let last = renewal::known().last();
        place.ends.extend(last.map(|conn| (conn, Ok(failed))));
    }
}

#[cfg(test)]
mod tests;
