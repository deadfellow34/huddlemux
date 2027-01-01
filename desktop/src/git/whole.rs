//! What the branch brings since it left the main one, as one difference: the
//! list at the left has its files, and the right side shows one of them. What
//! is not committed yet is no part of it.
use super::{
    Call, Pane, Repo, Side,
    list::{ROW, file_face, git_rows, kind},
    sheet::{self, Sheet, hollow, quotes},
};
use crate::{
    app::{App, Msg, blocking},
    diff::{self, Change, File},
    fit::{fit, measure},
    theme::{Ink, face},
    view::{El, small},
};
use huddlemux_core::{
    git::{
        Checked,
        log::{self, Whole},
        status::{Head, Kind},
    },
    model::clean,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Task,
    widget::{Row, column, container, row},
};
use std::{
    path::{Path, PathBuf},
    slice,
    sync::Arc,
};

/// The size of the line that sums the branch up, and the room beside it.
const SUM: f32 = 12.5;
const SIDE: f32 = 18.;

/// The files of a branch, and what the check found in them.
#[derive(Clone, Debug)]
pub struct Brings {
    pub(super) sheet: Arc<Sheet>,
    pub(super) check: Arc<Checked>,
}
impl Brings {
    fn read(dir: &Path, base: &str) -> Result<Self, String> {
        let shown = log::show_since(dir, base)?;
        let sheet = Sheet {
            files: diff::read(&shown.patch).0,
            cut: shown.cut,
            ..Sheet::default()
        };
        for file in &sheet.files {
            file.prepare(sheet::LINES / 4)
        }
        Ok(Self::new(sheet, &shown.patch))
    }
    pub(super) fn new(sheet: Sheet, patch: &str) -> Self {
        let mut check = Checked::of(patch);
        check.cut |= sheet.cut;
        Self {
            sheet: Arc::new(sheet),
            check: Arc::new(check),
        }
    }
}
/// The commit and the number of runs at which Git was asked. An answer to an
/// older question is not taken.
pub(super) type Asked = (String, u64);
/// What is known about the branch as a whole.
#[derive(Default)]
pub(super) struct Brought {
    asked: Option<Asked>,
    pub(super) whole: Option<Whole>,
    pub(super) brings: Option<Result<Brings, String>>,
    /// What the check found, as the page shows it.
    found: Option<Arc<Checked>>,
}
impl Brought {
    /// Asks again, whatever was asked before.
    pub(super) fn forget(&mut self) {
        self.asked = None
    }
    pub(super) fn files(&self) -> &[File] {
        match &self.brings {
            Some(Ok(brings)) => &brings.sheet.files,
            _ => &[],
        }
    }
    pub(super) fn file(&self, path: &str) -> Option<&File> {
        self.files().iter().find(|f| f.path == path)
    }
    /// What the check found in all files or in one.
    fn check(&self, only: Option<&str>) -> Option<Arc<Checked>> {
        let Some(Ok(brings)) = &self.brings else {
            return None;
        };
        let Some(path) = only else {
            return Some(brings.check.clone());
        };
        let read = self.file(path).is_some_and(|f| !f.hunks.is_empty());
        let findings = brings.check.findings.iter();
        Some(Arc::new(Checked {
            only: Some(path.into()),
            findings: findings.filter(|f| f.file == path).cloned().collect(),
            files: usize::from(read),
            skipped: usize::from(!read),
            cut: false,
        }))
    }
}

impl Repo {
    /// A branch is open, and it has a commit.
    pub(super) fn named(&self) -> bool {
        let status = self.status.as_ref();
        status.is_some_and(|s| matches!(s.head, Head::Branch(_)))
    }
    /// There is a main branch, and the open one is not the same.
    pub(super) fn whole(&self) -> Option<&Whole> {
        let named = self.named() && !self.bare;
        self.brought.whole.as_ref().filter(|_| named)
    }
    /// The list with all that the branch brings is open, and there is something.
    pub(super) fn looks_at_whole(&self) -> bool {
        self.pane == Pane::Whole && self.whole().is_some_and(|w| w.commits > 0)
    }
    /// What was found, in the list that the page is about.
    pub(super) fn findings(&self) -> Option<&Checked> {
        let shown = match self.checked {
            Pane::Whole => &self.brought.found,
            _ => &self.check,
        };
        shown.as_deref()
    }
    /// A finding in this file has a row to open.
    pub(super) fn leads(&self, path: &str) -> bool {
        match self.checked {
            Pane::Whole => self.brought.file(path).is_some(),
            _ => self.change(path).is_some(),
        }
    }
    /// The list goes back to what is not committed.
    pub(super) fn leaves_whole(&mut self) {
        if self.pane == Pane::Whole {
            self.pane = Pane::Changes
        }
    }
    /// Turns to the files that the lines of a picker are from. True when they
    /// have to be read first.
    pub(super) fn turns_to_lines(&mut self, whole: bool) -> bool {
        let whole = whole && self.whole().is_some_and(|w| w.commits > 0);
        self.pane = if whole { Pane::Whole } else { Pane::Changes };
        whole && self.brought.brings.is_none()
    }
    /// The branch has nothing of its own any more, or another one is open.
    pub(super) fn ends_whole(&mut self) -> bool {
        let over = self.pane == Pane::Whole && self.whole().is_none();
        if over {
            self.leaves_whole();
            self.turn(Side::Nothing);
        }
        over
    }
    /// Takes what the branch brings. What is open stays, with its new lines.
    pub(super) fn takes_whole(&mut self, result: Result<Brings, String>) {
        self.brought.brings = Some(result);
        let gone = match &self.side {
            Side::Part(path) => {
                let file = self.brought.file(path).cloned();
                self.sheet = file.map(|file| Ok(Arc::new(Sheet::of(file))));
                self.sheet.is_none()
            }
            Side::Check if self.checked == Pane::Whole => {
                let only = self.brought.found.take().and_then(|c| c.only.clone());
                self.brought.found = self.brought.check(only.as_deref());
                false
            }
            _ => false,
        };
        if gone {
            self.turn(Side::Nothing);
        }
    }
    /// Shows what does not belong into the commits of the branch. Their lines
    /// are here, or on the way.
    pub(super) fn checks_whole(&mut self) -> Task<Msg> {
        let only = match &self.side {
            Side::Part(path) if self.narrowed => Some(path.as_str()),
            _ => None,
        };
        self.brought.found = self.brought.check(only);
        self.checked = Pane::Whole;
        self.turn(Side::Check);
        sheet::to(0.)
    }
}

impl App {
    /// Asks how the branch stands to the main one, when that may be different
    /// from what is known.
    pub(super) fn read_whole(&mut self, dir: &Path) -> Task<Msg> {
        let Some(repo) = self.repos.get_mut(dir) else {
            return Task::none();
        };
        let Some(status) = &repo.status else {
            return Task::none();
        };
        let now = (status.oid.clone(), repo.runs);
        if repo.brought.asked.as_ref() == Some(&now) {
            return Task::none();
        }
        repo.brought.asked = Some(now.clone());
        let (dir, at) = (dir.to_owned(), dir.to_owned());
        blocking(
            move || log::whole(&dir),
            // Without an answer the page only has one list less.
            move |r| Call::Whole(at.clone(), now.clone(), r.unwrap_or_default()).into(),
        )
    }
    pub(super) fn whole_came(
        &mut self,
        dir: &Path,
        asked: &Asked,
        whole: Option<Whole>,
    ) -> Task<Msg> {
        let wide = self.git_wide() && self.git_folder().as_deref() == Some(dir);
        let own = |repo: &&mut Repo| repo.brought.asked.as_ref() == Some(asked);
        let Some(repo) = self.repos.get_mut(dir).filter(own) else {
            return Task::none();
        };
        repo.brought.whole = whole;
        if repo.ends_whole() {
            repo.brought.brings = None;
            let first = repo.first().filter(|_| wide);
            return first.map_or_else(Task::none, |side| self.show(side));
        }
        if repo.pane == Pane::Whole {
            return self.read_since(dir.to_owned());
        }
        // The lines are read when somebody wants to see them.
        repo.brought.brings = None;
        Task::none()
    }
    pub(super) fn read_since(&self, dir: PathBuf) -> Task<Msg> {
        let known = |repo: &Repo| {
            let base = repo.whole()?.base.clone();
            Some((repo.brought.asked.clone()?, base))
        };
        let Some((asked, base)) = self.repos.get(&dir).and_then(known) else {
            return Task::none();
        };
        let (at, from) = (dir.clone(), base.clone());
        blocking(
            move || Brings::read(&dir, &base),
            move |r| Call::Since(at.clone(), asked.clone(), from.clone(), r).into(),
        )
    }
    pub(super) fn since_came(
        &mut self,
        dir: &Path,
        (asked, base): (&Asked, &str),
        result: Result<Brings, String>,
    ) -> Task<Msg> {
        let wide = self.git_wide() && self.git_folder().as_deref() == Some(dir);
        let own = |repo: &&mut Repo| {
            let same = repo.brought.asked.as_ref() == Some(asked);
            same && repo.whole().is_some_and(|w| w.base == base)
        };
        let Some(repo) = self.repos.get_mut(dir).filter(own) else {
            return Task::none();
        };
        repo.takes_whole(result);
        let first = repo.first().filter(|_| wide && repo.pane == Pane::Whole);
        first.map_or_else(Task::none, |side| self.show(side))
    }

    /// The list: what the branch adds up to, and its files.
    pub(super) fn brought<'a>(&'a self, repo: &'a Repo, room: f32, c: Ink) -> El<'a> {
        let foot = self.join_box(repo, c);
        let none = repo.whole().is_some_and(|w| w.commits == 0);
        let nothing = match &repo.brought.brings {
            _ if none => Some(hollow("branch", "Bu dalda henüz yeni commit yok.", "", c)),
            None => Some(hollow("clock", "Okunuyor…", "", c)),
            Some(Err(e)) => Some(hollow("info", e, "", c)),
            Some(Ok(brings)) if brings.sheet.files.is_empty() => {
                let words = "Commit’ler birbirini götürüyor: dosyalar ana daldaki gibi.";
                Some(hollow("check", "Fark yok.", words, c))
            }
            Some(Ok(_)) => None,
        };
        if let Some(nothing) = nothing {
            return column![container(nothing).height(Fill), foot].into();
        }
        let files = repo.brought.files();
        let list = git_rows(files.len(), repo.offset, self.height, |i| {
            part_row(repo, &files[i], c)
        });
        let cut = repo.brought.brings.as_ref();
        let cut = cut.is_some_and(|b| b.as_ref().is_ok_and(|b| b.sheet.cut));
        let cut = cut.then(|| {
            let words = "Fark 2 MiB sınırını aşıyor. Kalan dosyalar burada gösterilmiyor.";
            container(small(words, c.gold)).padding([6, 14])
        });
        column![summary(repo, files, room, c), list, cut, foot].into()
    }
}

/// The kind of a file in the list, as for a file that is not committed yet.
fn kind_of(file: &File) -> Kind {
    match file.change {
        Change::Edited => Kind::Modified,
        Change::Created => Kind::Added,
        Change::Deleted => Kind::Deleted,
        Change::Moved => Kind::Renamed,
    }
}
fn part_row<'a>(repo: &Repo, file: &File, c: Ink) -> El<'a> {
    let on = matches!(&repo.side, Side::Part(path) if *path == file.path);
    let counts = diff::counts(file.added, file.removed, c);
    let msg = Call::Part(file.path.clone()).into();
    file_face(
        &file.path,
        Some(kind_of(file)),
        counts,
        (on, true, true),
        msg,
        c,
    )
}
/// What the branch adds up to, as much of it as fits into `room`.
fn sums(main: &str, commits: u32, files: usize, room: f32) -> String {
    let since = format!("{main} dalından beri");
    let all = [
        format!("{since} {commits} commit, {files} dosya"),
        format!("{since} {files} dosya"),
        format!("{commits} commit, {files} dosya"),
    ];
    let fits = |words: &String| measure(words, SUM, face()) <= room;
    let found = all.iter().find(|words| fits(words));
    found.unwrap_or(&all[2]).clone()
}
fn summary<'a>(repo: &Repo, files: &[File], room: f32, c: Ink) -> El<'a> {
    let sum = |of: fn(&File) -> u32| files.iter().map(of).sum::<u32>();
    let (added, removed) = (sum(|f| f.added), sum(|f| f.removed));
    let whole = repo.whole().map(|w| (clean(&w.main), w.commits));
    let (main, commits) = whole.unwrap_or_default();
    let counts = format!("+{added} −{removed}");
    let left = room - 2. * SIDE - 10. - measure(&counts, 12., face());
    let words = sums(&main, commits, files.len(), left);
    let bar = row![
        container(fit(words).size(SUM).color(c.muted)).width(Fill),
        diff::counts(added, removed, c)
    ];
    container(bar.spacing(8).align_y(Center).height(ROW))
        .padding(Padding::ZERO.left(SIDE).right(SIDE).top(4))
        .into()
}
/// The bar over a file of the branch. Gives whether a button ends it.
pub(super) fn part_head<'a>(
    app: &'a App,
    repo: &'a Repo,
    path: &str,
    (mut bar, room): (Row<'a, Msg>, f32),
    c: Ink,
) -> (Row<'a, Msg>, bool) {
    bar = bar.push(
        container(diff::name(&clean(path), c))
            .width(Fill)
            .clip(true),
    );
    let Some(file) = repo.brought.file(path) else {
        return (bar, false);
    };
    let (words, tone): (String, Color) = match file.from.as_str() {
        "" => kind(kind_of(file), c),
        from => (format!("Eski adı {}", clean(from)), c.muted),
    };
    bar = bar
        .push(container(fit(words).size(12.).color(tone)).max_width(220))
        .push(diff::counts(file.added, file.removed, c))
        .push(app.wraps(slice::from_ref(file), (room, false), c))
        .push(quotes(file, Call::Quote(0).into(), c));
    let there = match &repo.status {
        _ if file.change == Change::Deleted => None,
        // The editor finds it from the folder of the project.
        _ if repo.far => repo.inside(path).map(Into::into),
        status => status.as_ref().map(|s| s.root.join(path)),
    };
    let there = there.map(|file: PathBuf| file.display().to_string());
    let button = there.map(|there| crate::open::file_button(&there, file.first(), c));
    let ends = button.is_some();
    (bar.push(button), ends)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sum_says_as_much_as_there_is_room_for() {
        // This test measures text before constructing a headless window.
        #[cfg(windows)]
        crate::testing::prepare_fonts();
        let told = |room| sums("main", 12, 34, room);
        assert_eq!(told(300.), "main dalından beri 12 commit, 34 dosya");
        assert_eq!(told(200.), "main dalından beri 34 dosya");
        assert_eq!(told(120.), "12 commit, 34 dosya");
        assert_eq!(told(20.), "12 commit, 34 dosya", "cut by the row itself");
    }
}
