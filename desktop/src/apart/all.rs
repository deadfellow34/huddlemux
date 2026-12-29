//! The page of the settings with the copies of all projects. Git is asked when it opens, and a
//! copy goes only after a yes and the checks of `Removal`.
use super::{Act, clear::BUSY};
use crate::{
    app::{App, Msg, blocking},
    bleed::bleed,
    fit::fit,
    git::bytes,
    kit::{Look, badge, empty, heading, notice, press, sheet, tip},
    layer::focusable,
    navigation::tool,
    platform::tilde,
    sidebar::{act, order::folder_name},
    theme::{Ink, control, weight},
    view::{El, glyph, small},
};
use huddlemux_core::{
    git::copy::{self, Other, Removal},
    model::clean,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    font::Weight,
    futures::channel::mpsc::{UnboundedSender, unbounded},
    widget::{Column, button, column, container, row, tooltip::Position::Bottom},
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

/// Folders that are asked at first. More of them take long, and wait for a press.
const PROJECTS: usize = if cfg!(test) { 6 } else { 60 };
/// Projects that a line names.
const NAMES: usize = 3;

#[derive(Clone, Debug)]
pub enum Ask {
    Read,
    /// The same without a limit.
    All,
    Missed(u64, Missed),
    /// The copies of one project. The number tells the looks apart.
    Found(u64, PathBuf, Vec<Other>),
    /// Files with open changes, and bytes.
    Told(u64, PathBuf, Result<usize, String>, (u64, bool)),
    Over(u64),
    /// This copy is to go.
    Clear(PathBuf),
    Ready(PathBuf, Box<Result<Removal, String>>),
    Answer(bool),
}
impl From<Ask> for Msg {
    fn from(ask: Ask) -> Self {
        Act::All(ask).into()
    }
}
/// What a look did not bring. Without it the list would pass for complete.
#[derive(Clone, Debug, Default)]
pub struct Missed {
    /// Git gave no answer about these.
    pub(super) unread: Vec<PathBuf>,
    /// Folders that nobody asked about.
    pub(super) left: usize,
}
#[derive(Default)]
pub(crate) struct List {
    pub(super) tries: u64,
    cancel: Arc<AtomicBool>,
    looking: bool,
    pub(super) rows: Vec<Copy>,
    pub(super) missed: Missed,
    /// Waits for a yes, or says why the copy has to stay.
    asked: Option<(PathBuf, Result<Removal, String>)>,
    /// It is being taken away.
    pub(super) going: Option<PathBuf>,
    /// The same of other computers, and how many of them have not answered yet.
    pub(super) far: Vec<super::far_list::Heard>,
    pub(super) far_asked: usize,
}
impl List {
    /// Says what is not in the list, and looks there after a press.
    fn gaps<'a>(&self, c: Ink) -> Option<El<'a>> {
        let Missed { unread, left } = &self.missed;
        let mut words = Vec::new();
        if !unread.is_empty() {
            let names = unread.iter().take(NAMES).map(|dir| folder_name(dir));
            let names = names.collect::<Vec<_>>().join(", ");
            let more = match unread.len().saturating_sub(NAMES) {
                0 => String::new(),
                n => format!(" ve {n} proje daha"),
            };
            words.push(format!("Git’in okuyamadığı projeler: {names}{more}."))
        }
        if *left > 0 {
            words.push(format!(
                "{left} klasöre henüz bakılmadı, oralarda da kopya olabilir."
            ))
        }
        if words.is_empty() {
            return None;
        }
        let all = (*left > 0).then(|| press("Hepsine bak", Look::Outline, Some(Ask::All.into())));
        let line = row![notice("warn", c.gold, words.join("\n"), c), all];
        Some(line.spacing(10).align_y(Center).into())
    }
    pub(crate) fn unask(&mut self) -> bool {
        self.asked.take().is_some()
    }
    #[cfg(feature = "visual-test")]
    pub(crate) fn settled(&self) -> bool {
        !self.looking && self.far_asked == 0 && self.rows.len() + self.far_rows() > 0
    }
    #[cfg(feature = "visual-test")]
    pub(super) fn asks(&self) -> bool {
        self.asked.is_some()
    }
}
pub(crate) struct Copy {
    project: PathBuf,
    pub(super) dir: PathBuf,
    branch: Option<String>,
    open: Option<Result<usize, String>>,
    size: Option<(u64, bool)>,
}

/// Asks one project after the other, then what each copy holds.
fn look(
    (n, most): (u64, usize),
    dirs: &[PathBuf],
    cancel: &Arc<AtomicBool>,
    tell: &UnboundedSender<Ask>,
) {
    let stopped = || cancel.load(Ordering::Relaxed);
    let (mut projects, mut all) = (Vec::new(), Vec::new());
    let mut missed = Missed::default();
    let git = |dir: &&PathBuf| dir.ancestors().any(|dir| dir.join(".git").exists());
    let mut dirs = dirs.iter().filter(git);
    for dir in dirs.by_ref().take(most) {
        if stopped() {
            return;
        }
        let Ok((project, copies)) = copy::copies(dir, cancel) else {
            missed.unread.push(dir.clone());
            continue;
        };
        if projects.contains(&project) {
            continue;
        }
        projects.push(project.clone());
        if !copies.is_empty() {
            all.extend(copies.iter().map(|copy| copy.dir.clone()));
            let _ = tell.unbounded_send(Ask::Found(n, project, copies));
        }
    }
    missed.left = dirs.count();
    let _ = tell.unbounded_send(Ask::Missed(n, missed));
    for dir in all {
        if stopped() {
            return;
        }
        let (open, size) = (copy::open_work(&dir, cancel), copy::size(&dir, cancel));
        let _ = tell.unbounded_send(Ask::Told(n, dir, open, size));
    }
}

impl App {
    pub(crate) fn all_copies(&mut self, ask: Ask) -> Task<Msg> {
        let list = &mut self.apart.all;
        match ask {
            Ask::Read => return self.read_copies(PROJECTS),
            Ask::All => return self.read_copies(usize::MAX),
            Ask::Missed(n, missed) if n == list.tries => list.missed = missed,
            Ask::Found(n, project, copies) if n == list.tries => {
                let home = |copy: &Other| (copy.dir.clone(), project.clone());
                let pairs = copies.iter().map(home).collect();
                list.rows.extend(copies.into_iter().map(|copy| Copy {
                    project: project.clone(),
                    dir: copy.dir,
                    branch: copy.branch,
                    open: None,
                    size: None,
                }));
                self.learn(pairs)
            }
            Ask::Told(n, dir, open, size) if n == list.tries => {
                if let Some(row) = list.rows.iter_mut().find(|row| row.dir == dir) {
                    (row.open, row.size) = (Some(open), Some(size))
                }
            }
            Ask::Over(n) if n == list.tries => list.looking = false,
            Ask::Clear(dir) if list.going.is_none() => {
                let told = dir.clone();
                return blocking(
                    move || Removal::prepare(&dir),
                    move |removal| Ask::Ready(told.clone(), Box::new(removal)).into(),
                );
            }
            Ask::Ready(dir, removal) => {
                let busy = self.chats_in(&dir).any(|t| t.works() || t.makes());
                let removal = if busy { Err(BUSY.into()) } else { *removal };
                self.apart.all.asked = Some((dir, removal))
            }
            Ask::Answer(yes) => {
                let asked = list.asked.take().filter(|_| yes);
                if let Some((dir, Ok(removal))) = asked {
                    if self.chats_in(&dir).any(|t| t.works() || t.makes()) {
                        self.apart.all.asked = Some((dir, Err(BUSY.into())));
                        return Task::none();
                    }
                    self.apart.all.going = Some(dir);
                    return self.clear_now(removal);
                }
            }
            _ => {}
        }
        Task::none()
    }
    fn read_copies(&mut self, most: usize) -> Task<Msg> {
        let rows = self.library.rows.iter().map(|r| &r.chat.cwd);
        let open = self.tabs.iter().filter(|t| t.ssh.is_none());
        let dirs = open.map(|t| &t.chat.cwd).chain(rows);
        let known = || self.prefs.copies.iter().map(|(_, home)| home.as_path());
        let dirs = dirs.map(|dir| self.home_of(dir)).chain(known());
        let mut seen = HashSet::new();
        let dirs = dirs.filter(|dir| dir.is_absolute() && seen.insert(*dir));
        // The last used ones first, but before them those that had copies already.
        let mut homes: Vec<_> = dirs.map(Path::to_owned).collect();
        let known: HashSet<_> = known().collect();
        homes.sort_by_key(|dir| !known.contains(dir.as_path()));
        let list = &mut self.apart.all;
        list.cancel.store(true, Ordering::Relaxed);
        list.cancel = Arc::default();
        list.tries += 1;
        (list.looking, list.asked) = (true, None);
        list.rows.clear();
        list.missed = Missed::default();
        let (n, cancel) = (list.tries, list.cancel.clone());
        let (tell, heard) = unbounded();
        let far = self.read_far_copies();
        // Nothing waits for it: it only reads.
        let work = move || look((n, most), &homes, &cancel, &tell);
        let _ = thread::Builder::new().name("copies".into()).spawn(work);
        let own = Task::run(heard, Msg::from).chain(Task::done(Ask::Over(n).into()));
        Task::batch([own, far])
    }

    pub(crate) fn copies_page(&self, c: Ink) -> El<'_> {
        let list = &self.apart.all;
        let looking = list.looking || list.far_asked > 0;
        let count = list.rows.len() + list.far_rows();
        if count == 0 {
            let (title, more) = match looking {
                true => ("Kopyalar aranıyor…", ""),
                false => (
                    "Hiç kopya yok",
                    "Yeni bir sohbette, mesaj kutusunun altından “Yeni bir kopyada” seçince burada görünür.",
                ),
            };
            let none = empty("branch", title, more, None, c);
            let none = container(none).height(260);
            return column![list.gaps(c), none, self.far_copies(c)]
                .spacing(12)
                .into();
        }
        let all: u64 = list.rows.iter().filter_map(|r| r.size).map(|s| s.0).sum();
        let all = all + list.far_bytes();
        let words = match (looking, count) {
            (true, n) => format!("{n} kopya, boyutlar hesaplanıyor…"),
            (false, n) => format!("{n} kopya, toplam {}", bytes(all)),
        };
        let again = tool("refresh", "Yeniden oku", Ask::Read.into(), c);
        let head = row![small(words, c.muted), again].align_y(Center);
        let about = "Kaldırınca yalnızca klasör gider. Dal ve commit’ler projede kalır.";
        let head = column![head, small(about, c.muted)];
        let head = column![head, list.gaps(c)].spacing(12);
        let mut page = Column::new().spacing(22).push(head);
        let mut rows = list.rows.iter().peekable();
        while let Some(first) = rows.peek() {
            let project = &first.project;
            let mut cards = Vec::new();
            while let Some(copy) = rows.next_if(|copy| copy.project == *project) {
                cards.push(self.copy_card(copy, c))
            }
            let card = sheet(cards, Padding::from([12, 14]), c);
            let name = heading(folder_name(project), c);
            page = page.push(column![name, card].spacing(8))
        }
        page.push(self.far_copies(c)).into()
    }
    fn copy_card<'a>(&'a self, copy: &'a Copy, c: Ink) -> El<'a> {
        let list = &self.apart.all;
        let asked = list.asked.as_ref().filter(|(dir, _)| *dir == copy.dir);
        let going = list.going.as_ref() == Some(&copy.dir);
        let name = crate::fit::own(self.copy_name(&copy.dir))
            .size(14.)
            .font(weight(Weight::Medium))
            .color(c.fg);
        let work = match &copy.open {
            None => None,
            Some(Ok(0)) => Some(badge("Temiz", c.muted)),
            Some(Ok(n)) => Some(badge(format!("{n} dosya commit edilmedi"), c.gold)),
            Some(Err(_)) => Some(badge("Okunamadı", c.red)),
        };
        let facts = words_of(copy.branch.as_deref(), copy.size, &tilde(&copy.dir), c);
        let mut words = column![row![name, work].spacing(8).align_y(Center), facts].spacing(4);
        let rows = self.library.rows.iter().enumerate();
        let inside = rows.filter(|(_, r)| r.chat.cwd.starts_with(&copy.dir));
        let inside: Vec<_> = inside.collect();
        if let Some((i, chat)) = inside.iter().max_by_key(|(_, r)| r.last) {
            let more = match inside.len() - 1 {
                0 => String::new(),
                n => format!(" ve {n} sohbet daha"),
            };
            let title = row![
                glyph("chat", c.muted, 13.),
                fit(format!("{}{more}", chat.title)).size(12.).color(c.fg)
            ];
            let title = title.spacing(6).align_y(Center);
            let face = button(title)
                .padding([3, 6])
                .on_press(Msg::Open(*i))
                .style(|theme, status| control(theme, status, false));
            let open = tip(focusable(face.into(), Msg::Open(*i)), "Sohbeti aç", Bottom);
            words = words.push(bleed(open, 6.))
        }
        let show = act::Act::Folder(copy.dir.clone());
        let show = tool("folder", "Klasörü göster", show.into(), c);
        let clear = match (going, list.going.is_none() && asked.is_none()) {
            (true, _) => press("Kaldırılıyor…", Look::Outline, None),
            (_, free) => {
                let msg = free.then(|| Ask::Clear(copy.dir.clone()).into());
                press("Kaldır…", Look::Remove, msg)
            }
        };
        let bar = row![words.width(Fill), show, clear];
        let bar = bar.spacing(8).align_y(Center);
        let question = asked.map(|(_, removal)| clearing(removal, inside.len(), c));
        column![bar, question].spacing(12).into()
    }
}
/// The branch, the size and the folder of a copy.
pub(super) fn words_of<'a>(
    branch: Option<&str>,
    size: Option<(u64, bool)>,
    dir: &str,
    c: Ink,
) -> El<'a> {
    let branch = match branch {
        Some(branch) => format!("{} dalı", clean(branch)),
        None => "Hiçbir dalda değil".into(),
    };
    let size = match size {
        None => "…".into(),
        Some((size, true)) => bytes(size),
        Some((size, false)) => format!("{} ya da daha çok", bytes(size)),
    };
    let facts = fit(format!("{branch} · {size} · {dir}"));
    facts.size(12.).color(c.muted).width(Fill).into()
}
/// What the user is asked before a copy goes, and what goes with it.
pub(super) fn question(branch: Option<&str>, ignored: &[String], more: usize) -> String {
    let mut words = String::from("Bu kopya kaldırılsın mı? Bütün işi commit edilmiş.");
    if let Some(branch) = branch {
        words.push_str(&format!(" {} dalı projede kalır.", clean(branch)))
    }
    if !ignored.is_empty() {
        let more = match more {
            0 => String::new(),
            n => format!(" ve {n} tane daha"),
        };
        words.push_str(&format!(
            "\nGit’in yok saydığı şunlar da silinir ve geri gelmez: {}{more}.",
            ignored.join(", ")
        ))
    }
    words
}
fn clearing<'a>(removal: &Result<Removal, String>, chats: usize, c: Ink) -> El<'a> {
    let answer = |yes| Some(Ask::Answer(yes).into());
    let removal = match removal {
        Ok(removal) => removal,
        Err(why) => {
            let close = press("Tamam", Look::Outline, answer(false));
            return column![notice("warn", c.gold, why, c), close]
                .spacing(10)
                .into();
        }
    };
    let (ignored, more) = removal.ignored();
    let mut words = question(removal.branch(), ignored, more);
    if chats > 0 {
        words.push_str(&format!(
            "\nBuradaki {chats} sohbeti okuyabilirsin ama sürdüremezsin."
        ))
    }
    let bar = row![
        press("Vazgeç", Look::Outline, answer(false)),
        press("Kopyayı kaldır", Look::Danger, answer(true))
    ];
    column![notice("trash", c.red, words, c), bar.spacing(8)]
        .spacing(10)
        .into()
}
