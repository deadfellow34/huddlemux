//! The changes beside the chat: the files that are not committed, and the lines of one
//! of them. It is the state of the page, so both show the same. Commits, the history and
//! the branches stay on the page.
use super::{
    Repo, Side,
    list::{INSIDE, ROW, fold_row, rows, sum},
    order::Row,
    sheet::{HEAD, hollow},
    view::{WIDE, edge},
    width::list_width,
};
use crate::lang::text;
use crate::{
    app::{App, Msg, Page},
    details::below,
    header::HEADER_H,
    kit::{Look, empty, press},
    navigation::tool,
    panel::{Act, Tab},
    shortcuts::Do,
    theme::{Ink, surface},
    toast::Toast,
    view::{El, line, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Task,
    widget::{column, container, operation, row, scrollable},
};

pub(crate) const LIST: &str = "panel-changes";
/// The list has this part of the height above the lines of a file.
const SHARE: f32 = 0.26;
const FEWEST: f32 = 3.;
const MOST: f32 = 10.;
const READ: &str = "Değişiklikleri oku";

impl Repo {
    /// `path` begins in the project, whose folder is `dir`, or it is a whole one.
    fn changed_file(&self, path: &str, dir: &str) -> Option<String> {
        let own = below(path, dir);
        if let Some(own) = own.strip_prefix(&self.outer) {
            let whole = format!("{}{own}", self.below);
            if self.change(&whole).is_some() {
                return Some(whole);
            }
        }
        // An older Ortak on another computer does not tell where in the repository the project
        // is.
        if self.bare {
            let end = format!("/{own}");
            let mut same = self.changes().iter().filter(|c| c.path.ends_with(&end));
            let first = same.next()?;
            return same.next().is_none().then(|| first.path.clone());
        }
        // One beside the project, in the same repository.
        let root = self.status.as_ref()?.root.to_string_lossy();
        let named = below(path, &root);
        (named != own && self.change(&named).is_some()).then_some(named)
    }
}
impl Side {
    /// It is a commit, or what a branch adds up to.
    pub(super) fn committed(&self) -> bool {
        matches!(self, Self::Commit(_) | Self::Part(_))
    }
}
/// Where the list has to stand so that a row is in view. None when it is.
pub(crate) fn into_view(at: usize, offset: f32, room: f32) -> Option<f32> {
    let top = at as f32 * ROW;
    if top < offset {
        Some(top)
    } else if top + ROW > offset + room {
        Some(top + ROW - room)
    } else {
        None
    }
}

impl App {
    /// The changes are in view, on the page or beside the chat.
    pub(crate) fn git_seen(&self) -> bool {
        self.git_there() || self.beside()
    }
    pub(super) fn beside(&self) -> bool {
        self.panel_shows(Tab::Changes)
    }
    /// How many files differ, as far as that is known.
    pub(crate) fn changes_known(&self) -> usize {
        self.shown_repo().map_or(0, |repo| repo.changes().len())
    }
    /// Reads again what is in view, and does not leave the chat for that.
    pub(crate) fn changes_look(&mut self) -> Task<Msg> {
        match self.git_folder() {
            Some(_) => self.look_here(),
            None => self.far_look(),
        }
    }
    /// The changes of a chat have come into view. `asked`: somebody has opened them.
    pub(crate) fn changes_arrive(&mut self, asked: bool) -> Task<Msg> {
        self.panel.offset = 0.;
        // A folder in which nobody has worked is left alone until somebody asks.
        let worked = !self.current().docs.is_empty();
        let top = operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0., y: 0. });
        if let Some(repo) = self.shown_mut() {
            repo.lend()
        }
        let Some(dir) = self.git_folder() else {
            let look = match asked {
                true => self.far_look(),
                false => self.far_again(),
            };
            return Task::batch([top, look]);
        };
        let known = self.repos.contains_key(&dir);
        let first = match known {
            true => self.open_first(&dir, true),
            false => Task::none(),
        };
        let look = match asked || worked || known {
            true => self.look_at(dir, asked),
            false => Task::none(),
        };
        Task::batch([top, first, look])
    }
    /// The path from the root of the repository, when the file differs from the last
    /// commit. A project can have many files of one name.
    pub(crate) fn changed_file(&self, path: &str) -> Option<String> {
        self.shown_repo()?.changed_file(path, &self.chat_dir())
    }
    /// Opens the panel at a file that an assistant has written. That makes Git look again: it
    /// may not know of the file yet.
    pub(crate) fn show_changed(&mut self, path: String) -> Task<Msg> {
        let go = self.update(Act::Show(Tab::Changes).into());
        let there = self.follow_file(&path);
        let Some(path) = self.changed_file(&path) else {
            self.panel.seek = Some(path);
            return Task::batch([go, there]);
        };
        Task::batch([go, self.update(super::Call::Open(path).into())])
    }
    /// Git has told what changed: that is the file which somebody waits for, or it does not
    /// differ.
    pub(super) fn wanted(&mut self) -> Option<Result<Side, Task<Msg>>> {
        self.shown_repo()?.status.as_ref()?;
        let path = self.panel.seek.take()?;
        let side = self.changed_file(&path).map(Side::File);
        let file = crate::details::below(&path, &self.chat_dir());
        let other = self
            .current()
            .nested()
            .is_some_and(|nest| super::inside(&file, nest).is_none());
        let words = match other {
            true => "Bu dosya açık olan Git deposunda değil.",
            false => "Bu dosya son commit ile aynı.",
        };
        Some(side.ok_or_else(|| self.toast(Toast::new(words))))
    }

    /// Height of the list. It has the whole one beside the lines of a file.
    fn changes_height(&self, repo: &Repo, wide: bool) -> f32 {
        if wide {
            return self.height - HEADER_H - HEAD - 2.;
        }
        let most = (self.height * SHARE / ROW).floor().clamp(FEWEST, MOST);
        let count = repo.order.rows.len() as f32;
        // Half a row at the end says that there are more.
        if count > most {
            (most + 0.5) * ROW
        } else {
            count * ROW
        }
    }
    /// Scrolls the list beside the chat just as far as the open row needs.
    pub(super) fn reveal_beside(&mut self) -> Task<Msg> {
        let Some(repo) = self.shown_repo() else {
            return Task::none();
        };
        let Side::File(path) = &repo.side else {
            return Task::none();
        };
        let file = repo.changes().iter().position(|c| c.path == *path);
        let at = file.and_then(|file| repo.order.rows.iter().position(|r| *r == Row::File(file)));
        let room = self.changes_height(repo, self.panel_room() >= WIDE);
        let Some(y) = at.and_then(|at| into_view(at, self.panel.offset, room)) else {
            return Task::none();
        };
        self.panel.offset = y;
        operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: 0., y })
    }

    /// `room` is the width of the panel.
    pub(crate) fn changes_tab(&self, room: f32, c: Ink) -> El<'_> {
        let Some(repo) = self.shown_repo().filter(|r| r.status.is_some()) else {
            let unread = self.changes_unread(c);
            let trouble = self.repo().is_some_and(|repo| !repo.trouble.is_empty());
            let blind = trouble || !self.current().git_error.is_empty();
            // Git cannot tell what changed here, but the chat can.
            let Some(files) = self.files_part(c).filter(|_| blind) else {
                return unread;
            };
            let files = container(files).padding([14, 16]).width(Fill);
            let files = container(crate::kit::scroll(files)).max_height(self.height * 0.45);
            return column![files, line(c), unread].into();
        };
        let bar = self.changes_bar(repo, c);
        let none = repo.changes().is_empty();
        // An answer or an output of the page is read before the list.
        if none && matches!(repo.side, Side::Nothing | Side::Commit(_)) {
            let page = press(
                "Git sayfasını aç",
                Look::Outline,
                Some(Msg::Page(Page::Git)),
            );
            let more = "Dosyalar son commit ile aynı.";
            let words = empty(
                "check",
                "Commit edilecek değişiklik yok.",
                more,
                Some(page),
                c,
            );
            return column![bar, line(c), words].into();
        }
        let wide = room >= WIDE;
        let height = self.changes_height(repo, wide);
        let list = (repo.order.rows.len() > 1 || wide && !none).then(|| {
            let list = self.changes_list(repo, height, c);
            container(list).padding(Padding::ZERO.bottom(6))
        });
        if wide {
            let width = list_width(room, self.prefs.git_list);
            let left = column![bar, list];
            let side = self.git_side(repo, room - width - 1., c);
            return row![container(left).width(width), edge(c), ground(side, c)].into();
        }
        let list = list.map(|list| list.height(height + 6.));
        let side = ground(self.git_side(repo, room, c), c);
        column![bar, list, line(c), side].into()
    }
    fn changes_list<'a>(&'a self, repo: &'a Repo, height: f32, c: Ink) -> El<'a> {
        let order = &repo.order;
        let scrolled = |y, _| Act::Scrolled(y).into();
        let offset = self.panel.offset;
        rows(
            order.rows.len(),
            offset,
            height,
            LIST,
            scrolled,
            |i| match order.rows[i] {
                Row::File(at) => {
                    let start = if order.inside(at) { INSIDE } else { 0. };
                    let row = self.change_row(repo, &repo.changes()[at], true, c);
                    container(row).padding(Padding::ZERO.left(start)).into()
                }
                Row::Fold(at) => fold_row(repo, &order.folds[at], true, c),
            },
        )
    }
    /// What the files add up to, and the ways on. What went wrong on another computer
    /// stands in its place until it was read.
    fn changes_bar<'a>(&'a self, repo: &'a Repo, c: Ink) -> El<'a> {
        let t = self.current();
        let page = Do::Git.hint("Commit, geçmiş ve dallar için Git sayfası");
        let tools = row![
            tool("refresh", "Yeniden oku", Act::Look.into(), c),
            tool("branch", page, Msg::Page(Page::Git), c)
        ];
        let words: El<'_> = if t.ssh.is_some() && !t.git_error.is_empty() {
            let words = text(&t.git_error).size(13).color(c.fg).width(Fill);
            let close = tool("close", "Kapat", super::Call::Dismiss.into(), c);
            let sign = crate::view::glyph("warn", c.red, 16.);
            let row = row![sign, words, close].spacing(9).align_y(Center);
            container(row).padding(Padding::ZERO.left(8)).into()
        } else if repo.changes().is_empty() {
            let words = small("Değişiklik yok", c.muted);
            container(words)
                .padding(Padding::ZERO.left(8))
                .width(Fill)
                .into()
        } else {
            sum(repo, true, c)
        };
        let bar = row![container(words).width(Fill), tools]
            .spacing(8)
            .align_y(Center)
            .height(HEAD);
        container(bar)
            .padding(Padding::ZERO.left(8).right(10))
            .into()
    }
    /// Nothing is known about the folder yet, or Git could not read it.
    fn changes_unread(&self, c: Ink) -> El<'_> {
        let look = |title| Some(press(title, Look::Outline, Some(Act::Look.into())));
        let t = self.current();
        if let Some(page) = self.choose_page(c).filter(|_| t.ssh.is_some()) {
            return page;
        }
        let fresh = "Projede henüz commit edilmemiş ne varsa burada görünür.";
        let Some(link) = &t.ssh else {
            return match self.repo() {
                Some(repo) if repo.looking && repo.trouble.is_empty() => {
                    hollow("clock", "Depo okunuyor…", "", c)
                }
                Some(repo) if !repo.trouble.is_empty() || repo.run.is_some() => {
                    self.troubled(repo, Act::Look.into(), c)
                }
                _ => empty(
                    "diff",
                    "Değişikliklere henüz bakılmadı.",
                    fresh,
                    look(READ),
                    c,
                ),
            };
        };
        if !t.git_error.is_empty() {
            let more = self.far_blind().unwrap_or_default();
            return empty("warn", &t.git_error, more, look("Yeniden dene"), c);
        }
        if link.asks() {
            return hollow("clock", "Depo okunuyor…", "", c);
        }
        if self
            .ssh_link()
            .is_some_and(|l| !l.reads_git() && !l.pipe.closed())
        {
            let more = "Oradaki Huddlemux eski, değişiklikleri ancak yazma açıkken okuyor. Yazma açılınca asistan bu klasörde dosya değiştirebilir ve komut çalıştırabilir.";
            let open = Some(crate::ssh::message(crate::ssh::Ui::Grant(true)));
            let open = press("Yazmayı aç", Look::Outline, open);
            return empty("shield", "Yazma izni kapalı.", more, Some(open), c);
        }
        empty(
            "diff",
            "Değişikliklere henüz bakılmadı.",
            fresh,
            look(READ),
            c,
        )
    }
}
/// The lines of a file stand on the ground of the page.
fn ground<'a>(side: El<'a>, c: Ink) -> El<'a> {
    container(side)
        .width(Fill)
        .height(Fill)
        .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_moves_only_as_far_as_the_row_needs() {
        assert_eq!(into_view(0, 0., 195.), None);
        assert_eq!(into_view(5, 0., 195.), None);
        assert_eq!(into_view(6, 0., 195.), Some(15.));
        assert_eq!(into_view(2, 90., 195.), Some(60.));
    }
}
