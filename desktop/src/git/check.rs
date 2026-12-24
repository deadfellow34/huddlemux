//! The look through the changed lines for what does not belong into a commit.
//! A finding opens its file, and from there it goes on to the next one or
//! back to all of them.
use super::{
    Call, Pane, Repo, Side,
    sheet::{LIST, hollow},
    view::stripe,
};
use crate::{
    app::{App, Msg, blocking},
    fit::fit,
    kit::{Look, press, scroll},
    layer::focusable,
    navigation::tool,
    theme::{Ink, control, mono, weight},
    toast::Toast,
    view::{El, cut, glyph, small},
};
use huddlemux_core::{
    git::{self, Checked, Finding, status::Kind},
    model::clean,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{button, column, container, row},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

/// A row says what was found, and below that in which line.
const HIGH: f32 = 48.;
const GAP: f32 = 2.;
/// Letters of a place. Its end, the number of the line, always stays.
const PLACE: usize = 40;

fn mark(f: &Finding, c: Ink) -> (&'static str, Color) {
    match f.rank() {
        0 => ("warn", c.red),
        1 => ("warn", c.gold),
        _ => ("dot", c.muted),
    }
}
/// One line that a review points to.
pub(super) fn finding<'a>(f: &Finding, msg: Msg, c: Ink) -> El<'a> {
    let (sign, tone) = mark(f, c);
    let place = format!("{}:{}", clean(&f.file), f.line);
    let place = crate::fit::own(cut(&place, PLACE)).size(12.).color(c.muted);
    let reason = fit(f.reason)
        .size(13.)
        .font(weight(Weight::Medium))
        .color(c.fg);
    let head = row![reason, container(place).align_right(Fill)];
    let code = match f.code.as_str() {
        "" => fit("Gizli olabileceği için satır burada yazılmadı.").size(12.),
        code => crate::fit::own(code).size(12.).font(mono()),
    };
    let words = column![head.spacing(12).align_y(Center), code.color(c.muted)];
    let sign = container(glyph(sign, tone, 15.)).padding(Padding::ZERO.top(1));
    let face = container(row![sign, words.spacing(3)].spacing(10)).center_y(Fill);
    let face = button(face)
        .width(Fill)
        .height(HIGH)
        .padding([0, 10])
        .style(|t, s| control(t, s, false))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}

impl Repo {
    /// The finding that led to the open file, and its place in the list.
    pub(super) fn found(&self) -> Option<(usize, &Finding)> {
        let i = self.trail?;
        Some((i, self.findings()?.findings.get(i)?))
    }
    /// The finding after it, or the one before. After the last one comes the
    /// first. Files that are as they were have nothing to show.
    fn beside(&self, down: bool) -> Option<&Finding> {
        let (i, _) = self.found()?;
        let all = &self.findings()?.findings;
        let n = all.len();
        let step = |by: usize| (if down { i + by } else { i + n - by }) % n;
        let others = (1..n).map(|by| &all[step(by)]);
        others.into_iter().find(|f| self.leads(&f.file))
    }
    /// From a file back to what was found. Tells where it stood there.
    pub(super) fn returns(&mut self) -> Option<f32> {
        let (i, _) = self.found()?;
        self.turn(Side::Check);
        Some((i as f32 - 2.).max(0.) * (HIGH + GAP))
    }
    /// Takes a new result. Whoever walks through the old one stays where he
    /// is, if the same thing is still there.
    fn checks(&mut self, check: Arc<Checked>) -> Option<Arc<Checked>> {
        if self.checked != Pane::Whole
            && let Some(own) = self.found().map(|(_, f)| f.clone())
        {
            self.trail = check.findings.iter().position(|f| *f == own)
        }
        self.check.replace(check)
    }
}

impl App {
    /// Looks for what does not belong into a commit. `asked` shows the result
    /// in any case.
    pub(super) fn check(&mut self, dir: PathBuf, asked: bool) -> Task<Msg> {
        let repo = self.repos.entry(dir.clone()).or_default();
        let only = match &repo.side {
            Side::File(path) if asked && repo.narrowed => Some(path.clone()),
            // Looks again at what is on the page.
            Side::Check if !asked && repo.checked != Pane::Whole => {
                repo.check.as_ref().and_then(|c| c.only.clone())
            }
            _ => None,
        };
        repo.checking = true;
        if asked {
            repo.leaves_whole();
            repo.checked = Pane::Changes;
            repo.check = None;
            repo.turn(Side::Check);
        }
        let at = dir.clone();
        blocking(
            move || git::check(&dir, only.as_deref()).map(Arc::new),
            move |r| Call::Checked(at.clone(), asked, r).into(),
        )
    }
    pub(super) fn checked(
        &mut self,
        dir: &Path,
        asked: bool,
        result: Result<Arc<Checked>, String>,
    ) -> Task<Msg> {
        let open = self.git_folder().as_deref() == Some(dir);
        let seen = open && self.git_shown();
        let Some(repo) = self.repos.get_mut(dir) else {
            return Task::none();
        };
        repo.checking = false;
        let check = match result {
            Ok(check) => check,
            Err(e) if asked => return self.git(Call::Said(dir.to_owned(), Err(e))),
            Err(_) => return Task::none(),
        };
        let count = check.findings.len();
        let seen = seen && repo.side == Side::Check && repo.checked != Pane::Whole;
        let old = repo.checks(check);
        let news = old.as_ref().map(|c| &c.findings) != repo.check.as_ref().map(|c| &c.findings);
        if asked || !open || seen || !news || count == 0 {
            return Task::none();
        }
        let words = format!("Yerel denetim {count} sorun buldu.");
        self.toast(Toast::new(words).action("Göster", Call::Check.into()))
    }
    /// Opens a file at the line that a finding is about.
    pub(super) fn find_line(&mut self, path: String, line: u32) -> Task<Msg> {
        let far = self.current().ssh.is_some();
        let Some(repo) = self.shown_mut() else {
            return Task::none();
        };
        let whole = repo.checked == Pane::Whole;
        if !repo.leads(&path) {
            let words = format!("{} artık son commit ile aynı.", clean(&path));
            return self.toast(Toast::error(words));
        }
        let own = |f: &Finding| f.file == path && f.line == line as usize;
        let trail = repo.findings();
        let trail = trail.and_then(|c| c.findings.iter().position(own));
        let (pane, side) = if whole {
            (Pane::Whole, Side::Part(path))
        } else {
            (Pane::Changes, Side::File(path))
        };
        repo.pane = pane;
        let task = if far {
            self.far_show(side)
        } else {
            self.show(side)
        };
        if let Some(repo) = self.shown_mut() {
            (repo.target, repo.trail) = (Some(line), trail)
        }
        Task::batch([task, self.reveal_line()])
    }
    pub(super) fn find_next(&mut self, down: bool) -> Task<Msg> {
        let next = self.shown_repo().and_then(|repo| repo.beside(down));
        let next = next.map(|f| (f.file.clone(), f.line as u32));
        next.map_or_else(Task::none, |(path, line)| self.find_line(path, line))
    }

    /// The line over a file that a finding led to: why it is open, and the way
    /// on.
    pub(super) fn trail<'a>(&'a self, repo: &'a Repo, c: Ink) -> Option<El<'a>> {
        let (i, found) = repo.found()?;
        let all = repo.findings()?.findings.len();
        let (sign, tone) = mark(found, c);
        let words = fit(found.reason).size(13.).color(c.fg).width(Fill);
        let steps = (all > 1).then(|| {
            let turn = |sign, hint, down| tool(sign, hint, Call::Found(down).into(), c);
            row![
                small(format!("{} / {all}", i + 1), c.muted),
                turn("less", "Önceki sorun", false),
                turn("down", "Sonraki sorun", true)
            ]
            .spacing(4)
            .align_y(Center)
        });
        let back = press("Denetime dön", Look::Outline, Some(Call::Close.into()));
        let bar = row![glyph(sign, tone, 16.), words, steps, back].spacing(9);
        Some(stripe(bar, 14.))
    }
}

/// Everything that was found.
pub(super) fn page<'a>(repo: &'a Repo, c: Ink) -> El<'a> {
    let Some(check) = repo.findings() else {
        return match &repo.brought.brings {
            Some(Err(e)) if repo.checked == Pane::Whole => hollow("info", e, "", c),
            _ => hollow("clock", "Denetleniyor…", "", c),
        };
    };
    let mut left = match check.skipped {
        0 => String::new(),
        n => format!(" {n} dosya ikili ya da çok büyük olduğu için okunmadı."),
    };
    // Another computer compares only what Git knows.
    if repo.far
        && repo.checked != Pane::Whole
        && repo.changes().iter().any(|c| c.kind == Kind::Untracked)
    {
        left += " Yeni dosyalara bakılmadı."
    }
    if check.findings.is_empty() {
        let title = match check.files {
            0 => "Denetlenecek dosya yok.".to_owned(),
            n => format!("{n} dosyada sorun bulunmadı."),
        };
        let more = format!(
            "Eklenen satırlarda çakışma işareti, gizli anahtar, hata ayıklama kodu ve satır sonu boşluğu arandı.{left}"
        );
        return hollow("check", title, more, c);
    }
    let count = check.findings.len();
    let words = if check.cut {
        format!("İlk {count} sorun gösteriliyor.{left}")
    } else {
        let files = check.files;
        format!("{files} dosya okundu, {count} sorun bulundu.{left}")
    };
    let words = container(small(words, c.muted)).padding(Padding::from([4, 10]).bottom(6));
    let mut list = column![words].spacing(GAP);
    for f in &check.findings {
        let msg = Call::Find(f.file.clone(), f.line as u32).into();
        list = list.push(finding(f, msg, c))
    }
    scroll(list.padding(8).width(Fill))
        .id(LIST)
        .width(Fill)
        .height(Fill)
        .into()
}
