//! The next commit takes the place of the last one. The box shows the message
//! that it has, and one press ends it all.
use super::{Call, Repo, run::What, there::is_far};
use crate::{
    app::{App, Msg, blocking},
    kit::tick,
    navigation::{choice, tool},
    theme::{Ink, surface},
    view::{El, glyph, small},
};
use huddlemux_core::git::write::Commit;
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    widget::{container, operation, row, space, text_editor::Content},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub(crate) const TITLE: &str = "Son commit’i düzelt";

pub struct Amend {
    /// The commit that goes. With another one on top there is nothing to mend.
    pub oid: String,
    /// Its message.
    pub old: String,
    /// What stood in the field before.
    typed: String,
}

impl Repo {
    /// Why the last commit has to stay, as far as the list tells.
    pub(crate) fn mends_not(&self) -> Option<&'static str> {
        let status = self.status.as_ref()?;
        let sent = status.upstream.is_some() && !status.gone && status.ahead == 0;
        if status.oid.is_empty() {
            Some("Bu dalda henüz commit yok")
        } else if self.halted() {
            Some("Önce yarım kalan işlemi bitir")
        } else if sent {
            Some("Son commit zaten gönderilmiş")
        } else {
            None
        }
    }
    /// The field gets back what stood in it, unless that was nothing and
    /// somebody has written since.
    pub(super) fn mend_no_more(&mut self) {
        let Some(amend) = self.amend.take() else {
            return;
        };
        let same = self.message.text().trim() == amend.old.trim();
        if same || !amend.typed.trim().is_empty() {
            self.message = Content::with_text(&amend.typed)
        }
    }
    /// It is done. What was written before is for the next one.
    pub(super) fn mended(&mut self) {
        let typed = self.amend.take().map(|a| a.typed).unwrap_or_default();
        if self.message.text().trim().is_empty() {
            self.message = Content::with_text(&typed)
        }
    }
    /// Another commit came on top. A look that another one follows may be too old to tell.
    pub(super) fn mend_check(&mut self) {
        let status = self.status.as_ref().filter(|_| !self.again);
        let other = status.zip(self.amend.as_ref());
        if other.is_some_and(|(status, amend)| amend.oid != status.oid) {
            self.mend_no_more()
        }
    }
    /// What the button does then.
    pub(super) fn mending(&self) -> (String, &'static str) {
        let then = if self.sends() { " ve gönder" } else { "" };
        let brief = match then {
            "" => TITLE,
            _ => "Son commit’i düzelt ve gönder",
        };
        let words = match self.chosen().count() {
            0 => format!("Son commit’in mesajını düzelt{then}"),
            n => format!("Son commit’i {n} dosyayla düzelt{then}"),
        };
        (words, brief)
    }
}
impl App {
    /// Turns it on or off.
    pub(super) fn amend(&mut self, dir: PathBuf) -> Task<Msg> {
        let Some(repo) = self.at_hand(&dir).filter(|r| r.run.is_none()) else {
            return Task::none();
        };
        if repo.amend.is_some() {
            repo.mend_no_more();
            return Task::none();
        }
        let at = dir.clone();
        let told = move |last| Call::Mended(at.clone(), last).into();
        if !is_far(&dir) {
            return blocking(move || Commit::last(&dir), told);
        }
        let wire = match self.wire(&dir, true) {
            Ok(wire) => wire,
            Err(why) => return self.refuse(&dir, What::Commit, why),
        };
        let look = move || {
            let last = wire.ask(json!({"what":"last"}))?;
            let v: Value = serde_json::from_str(&last).unwrap_or_default();
            let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
            Ok((text("oid"), text("message")))
        };
        blocking(look, told)
    }
    pub(super) fn mended(
        &mut self,
        dir: &Path,
        last: Result<(String, String), String>,
    ) -> Task<Msg> {
        let Some(repo) = self.at(dir) else {
            return Task::none();
        };
        match last {
            Err(why) => {
                repo.say(What::Commit, Err(why.into()));
                Task::none()
            }
            Ok(_) if repo.run.is_some() || repo.amend.is_some() => Task::none(),
            Ok((oid, old)) => {
                let typed = repo.message.text();
                repo.message = Content::with_text(&old);
                repo.branch = None;
                repo.desk.clear();
                repo.pane = super::Pane::Changes;
                // The list is older than this commit.
                let behind = repo.status.as_ref().is_some_and(|s| s.oid != oid);
                repo.amend = Some(Amend { oid, old, typed });
                let field = operation::focus(super::save::MESSAGE);
                match behind {
                    true => Task::batch([field, self.look_anew(dir)]),
                    false => field,
                }
            }
        }
    }
}
/// The row for it in the menu beside the button.
pub(super) fn mend_row<'a>(repo: &Repo, c: Ink) -> El<'a> {
    match repo.mends_not() {
        Some(why) => choice(tick(None, true, c), TITLE, why, None, None, c),
        None => super::view::switch(TITLE, repo.amend.is_some(), Call::Amend.into(), c),
    }
}
/// The box says all the time what it is about.
pub(super) fn mend_note<'a>(c: Ink) -> El<'a> {
    let row = row![
        glyph("rename", c.muted, 14.),
        small("Son commit düzeltiliyor", c.fg),
        space().width(Fill),
        tool("close", "Düzeltme, yeni commit yap", Call::Amend.into(), c)
    ];
    container(row.spacing(7).align_y(Center))
        .padding(Padding::ZERO.left(9))
        .style(move |_| surface(c.sunken, c.edge, 7.))
        .into()
}
