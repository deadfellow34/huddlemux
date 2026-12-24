//! The answer to a typed command: a patch, what a review found, or lines to
//! pick for a second opinion. A chat on another computer has its whole page
//! made of these answers.
use super::{
    Call, Side,
    check::finding,
    picker::picker,
    sheet::{HEAD, LINES, LIST, brief, hollow, mini, pages, quotes, quoting, title, to},
};
use crate::lang::text;
use crate::{
    app::{App, Msg, Page, Tab},
    diff,
    kit::scroll,
    navigation::tool,
    theme::Ink,
    view::{El, icon, line, provider_name, small},
    work::{Git, ResultView},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    widget::{Column, column, container, row},
};
use std::path::{Path, PathBuf};

/// What a scope of a typed command compares.
const SCOPES: [(&str, &str); 5] = [
    ("--", "Çalışma klasörü"),
    ("--staged", "Hazırlananlar"),
    ("--all", "Son commit’e göre"),
    ("--branch", "Tüm dal"),
    ("log", "Geçmiş"),
];

/// The word for a scope. Hosts up to 0.9.3 need one for the plain changes too.
fn scope(chosen: &str) -> &str {
    if chosen.is_empty() { "--" } else { chosen }
}

/// What the answer to a command is about.
#[derive(Clone, Debug, PartialEq)]
pub enum Of {
    /// Nothing of Git.
    Chat,
    /// The repository in this folder. The page can be about another one since.
    Here(PathBuf),
    /// One on another computer.
    Far,
}
impl Of {
    pub(crate) fn here(git: bool, dir: &Path) -> Self {
        match git {
            true => Self::Here(dir.to_owned()),
            false => Self::Chat,
        }
    }
    /// The repository that a question is about.
    pub(crate) fn about(self, t: &Tab) -> Option<PathBuf> {
        match self {
            Self::Chat => None,
            Self::Here(dir) => Some(dir),
            Self::Far => t.ssh.as_ref()?.sent["repo"].as_str().map(PathBuf::from),
        }
    }
}
/// The page does not show this answer itself.
pub(crate) fn asks(result: &Result<Box<ResultView>, String>) -> bool {
    matches!(
        result.as_deref(),
        Ok(ResultView::Confirm(_) | ResultView::Tasks(_))
    )
}
impl Tab {
    /// Takes the answer to a typed Git command.
    pub(crate) fn answer(&mut self, git: Git) {
        self.patch = diff::read(&git.patch).0;
        // Its lines are not the ones that somebody wrote about.
        self.noting.take_if(|noting| noting.picks);
        self.git = git
    }
}
impl App {
    /// A file of the repository on the page as an assistant finds it from the project.
    pub(super) fn in_project(&self, path: &str) -> String {
        let repo = self.shown_repo();
        repo.map_or_else(|| path.to_owned(), |repo| repo.called(path))
    }
    /// Takes an answer about the repository in this folder, whichever the page is about now.
    pub(crate) fn git_answered(
        &mut self,
        id: u64,
        dir: PathBuf,
        result: Result<Box<ResultView>, String>,
    ) -> Task<Msg> {
        let there = |t: &Tab| t.id == id && t.git_dir().unwrap_or_default() == dir;
        let front = there(self.current());
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == id) else {
            return Task::none();
        };
        let words = match result.map(|v| *v) {
            Ok(ResultView::Git(git)) => {
                let choosing = git.selection.is_some();
                let whole = git.scope == "--branch";
                t.answer(git);
                // The chat keeps one answer. The page of another repository has none now.
                for (at, repo) in &mut self.repos {
                    if *at != dir {
                        repo.forget(&Side::Report(id))
                    }
                }
                let repo = self.repos.entry(dir.clone()).or_default();
                let unread = choosing && repo.turns_to_lines(whole);
                repo.turn(Side::Report(id));
                if !front {
                    return Task::none();
                }
                self.page = Page::Git;
                let read = if unread {
                    self.read_since(dir.clone())
                } else {
                    Task::none()
                };
                return Task::batch([read, self.look_at(dir, false), self.reveal_report()]);
            }
            Ok(ResultView::Notice(words)) => Ok(words),
            Ok(_) => return Task::none(),
            Err(e) => Err(e),
        };
        // A failure is read on the page, where the way out of it is as well.
        if words.is_err() && front && self.page == Page::Chat && !self.git_seen() {
            self.page = Page::Git
        }
        self.git(Call::Said(dir, words))
    }
    /// Shows a new answer from its start, or at the line it is about.
    pub(crate) fn reveal_report(&self) -> Task<Msg> {
        let t = self.current();
        match (&t.patch[..], t.git.target) {
            ([file], Some(line)) if file.find(line as u32).is_some() => super::reveal::to_mark(),
            _ => to(0.),
        }
    }
    /// `room` is the width of the side.
    pub(super) fn report(&self, room: f32, c: Ink) -> El<'_> {
        let t = self.current();
        let g = &t.git;
        let wide = self.git_wide();
        let mut bar = row![].spacing(8).align_y(Center).height(HEAD);
        if !wide {
            bar = bar.push(tool("back", "Listeye dön (Esc)", Call::Close.into(), c))
        }
        let mut end = 14.;
        let notes = self.notes_way(c).filter(|_| g.selection.is_none());
        bar = if let Some(s) = &g.selection {
            let words = format!("{} için satır seç", provider_name(s.provider));
            bar.push(icon("ask", c.muted)).push(title(words, c))
        } else if let ([file], false) = (&t.patch[..], g.file.is_empty()) {
            let msg = Call::Quote(0).into();
            bar.push(container(diff::name(&file.path, c)).width(Fill).clip(true))
                .push(diff::counts(file.added, file.removed, c))
                .push(quotes(file, msg, c))
        } else if g.report.is_empty() {
            let scope = SCOPES.iter().find(|(key, _)| *key == g.scope);
            let words = scope.map_or("Çalışma klasörü", |(_, words)| words);
            bar.push(icon("diff", c.muted)).push(title(words, c))
        } else if g.patch.is_empty() {
            bar.push(icon("shell", c.muted))
                .push(title("Git çıktısı", c))
        } else {
            bar.push(icon("shield", c.muted))
                .push(title("Yerel denetim", c))
        };
        if g.selection.is_none() {
            let cards = t.patch.len() > 1 || g.file.is_empty() || !g.report.is_empty();
            bar = bar.push(self.wraps(&t.patch, (room, cards), c))
        }
        bar = bar.push(notes);
        if wide {
            let close = tool("close", "Kapat", Call::Close.into(), c);
            bar = bar.push(close);
            end = 6.
        }
        let start = if wide { 14. } else { 6. };
        let head = container(bar).padding(Padding::ZERO.left(start).right(end));
        column![head, line(c), self.report_body(room, c)].into()
    }
    fn report_body(&self, room: f32, c: Ink) -> El<'_> {
        let t = self.current();
        let g = &t.git;
        if let Some(s) = &g.selection {
            return picker(s, (t.noting.as_ref(), &self.prefs), room, c);
        }
        // A review with a patch lists what it found above the lines.
        let reviewed = !g.report.is_empty() && !g.patch.is_empty();
        let board = self.board(c);
        let notes = |file: &diff::File, page: &diff::Page| {
            Some(board.between(&self.in_project(&file.path), page, room))
        };
        if let ([file], false, false) = (&t.patch[..], g.file.is_empty(), reviewed) {
            let undoes =
                matches!(g.scope.as_str(), "" | "--") && file.change == diff::Change::Edited;
            let tools = |block: usize| -> El<'_> {
                let undo = undoes.then(|| {
                    let msg = Msg::Work(format!("/undo -h {} {}", block + 1, g.file));
                    mini("undo", "Bu bloğu geri al", msg, c)
                });
                row![quoting(Call::Quote(block), c), undo].into()
            };
            let look = diff::Look {
                notes: Some(&notes),
                wrap: t.wrap,
                shown: LINES * 4,
                mark: g.target.map(|n| n as u32),
                tools: Some(&tools),
                ..diff::Look::new(room)
            };
            let split = self.splits(&t.patch, room);
            return pages(file, look.split(split), None, c);
        }
        let mut page = Column::new().spacing(10).width(Fill);
        if reviewed {
            let count = g.findings.len();
            let words = match count {
                0 => "Eklenen satırlarda sorun bulunmadı.".to_owned(),
                n => format!("Eklenen satırlarda {n} sorun bulundu."),
            };
            let words = match g.scope.as_str() {
                "--staged" | "--branch" => words,
                _ => words + " Git’in izlemediği yeni dosyalara bakılmadı.",
            };
            let mut list = column![container(small(words, c.muted)).padding([0, 8])].spacing(2);
            for f in &g.findings {
                let msg = Msg::Jump(scope(&g.scope).into(), f.file.clone(), f.line, f.hunk);
                list = list.push(finding(f, msg, c))
            }
            page = page.push(list)
        } else if !g.report.is_empty() {
            let print = iced_selection::text(crate::lang::say(&g.report))
                .size(12.5)
                .line_height(1.5)
                .font(crate::theme::mono())
                .style(crate::kit::ink(c.fg))
                .wrapping(text::Wrapping::WordOrGlyph);
            page = page.push(print)
        } else if t.patch.is_empty() {
            return match (g.files.is_empty(), g.scope.as_str()) {
                (true, _) => hollow("check", "Dosyalar son commit ile aynı.", "", c),
                (_, "--staged") => hollow("diff", "Hazırlanan değişiklik yok.", "", c),
                _ => hollow(
                    "diff",
                    "Bir dosya seç.",
                    "Yeni dosyalar yalnızca seçilince görünür.",
                    c,
                ),
            };
        }
        let look = brief(room, t.wrap);
        let notes = |file: &diff::File, page: &diff::Page| {
            Some(board.between(&self.in_project(&file.path), page, look.room))
        };
        let look = diff::Look {
            notes: Some(&notes),
            ..look
        };
        let look = look.split(self.splits(&t.patch, look.room));
        let cards = diff::cards_in(&t.patch, look, false, c);
        scroll(page.push(cards).padding([12, 14]))
            .id(LIST)
            .width(Fill)
            .height(Fill)
            .into()
    }
}
