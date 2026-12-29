//! Ties the repository to a remote one: a question for its address.
use super::{
    Call, Repo,
    run::{Errand, What},
    there::is_far,
};
use crate::lang::text;
use crate::{
    app::{App, Msg, focus},
    bleed::bleed,
    dialog::Dialog,
    kit::{Look, field, labelled, press},
    layer,
    theme::Ink,
    view::{El, glyph, small},
};
use huddlemux_core::git::write::address;
use iced::{
    Length::Fill,
    Task,
    widget::{column, row},
};
use serde_json::json;
use std::path::PathBuf;

const ADDRESS: &str = "git-address";
const WIDTH: f32 = 520.;
/// Where somebody without a repository on the web gets one.
const FRESH: &str = "https://github.com/new";

/// What was typed. It stays for another try.
#[derive(Default)]
pub(super) struct Tie {
    pub open: bool,
    pub typed: String,
    /// Why this is no address.
    wrong: String,
}

impl App {
    /// The question for the address of a remote repository.
    pub(super) fn tie_card<'a>(&'a self, repo: &'a Repo, c: Ink) -> El<'a> {
        let tie = &repo.tie;
        let words = text("Commit’lerinin bir kopyası GitHub ya da GitLab gibi bir yerde de dursun. Orada boş bir depo aç, sonra adresini buraya yapıştır.")
            .size(13.5)
            .line_height(1.45)
            .color(c.fg)
            .width(Fill);
        let input = field("https://github.com/ad/proje.git", &tie.typed)
            .id(ADDRESS)
            .on_input(|s| Call::Address(s).into())
            .on_submit(Call::Tie(true).into());
        let wrong = Some(tie.wrong.as_str()).filter(|w| !w.is_empty());
        let fresh = Some(Msg::OpenLink(FRESH.into()));
        let fresh = press("GitHub’da boş depo aç", Look::Plain, fresh);
        let after = "Bağlanınca bir şey gönderilmez. Göndermeyi sonra ayrıca seçersin.";
        let leave = Msg::from(Call::Tie(false));
        let ready = !tie.typed.trim().is_empty();
        let tied = ready.then(|| Msg::from(Call::Tie(true)));
        let dialog = Dialog {
            sign: glyph("link", c.fg, 18.),
            title: "Uzak depo bağla".into(),
            body: column![
                words,
                labelled("Deponun adresi", input, wrong, c),
                small(after, c.muted),
                bleed(fresh, 8.)
            ],
            bar: row![
                press("Vazgeç", Look::Outline, Some(leave.clone())),
                press("Bağla", Look::Primary, tied)
            ],
            width: WIDTH,
            leave,
        };
        self.dialog(dialog, c)
    }
    /// Opens the question. What was typed before is still there.
    pub(super) fn ask_address(&mut self, dir: PathBuf) -> Task<Msg> {
        let locked = is_far(&dir).then(|| self.wire(&dir, true).err()).flatten();
        if let Some(why) = locked {
            return self.refuse(&dir, What::Tie, why);
        }
        let free = |r: &&mut Repo| r.run.is_none() && !r.tied();
        let Some(repo) = self.at_hand(&dir).filter(free) else {
            return Task::none();
        };
        repo.tie.open = true;
        layer::take(ADDRESS)
    }
    pub(super) fn address_typed(&mut self, dir: PathBuf, typed: String) {
        if let Some(repo) = self.at_hand(&dir) {
            (repo.tie.typed, repo.tie.wrong) = (typed, String::new())
        }
    }
    pub(super) fn tie_to(&mut self, dir: PathBuf, yes: bool) -> Task<Msg> {
        let Some(tie) = self.at_hand(&dir).map(|repo| &mut repo.tie) else {
            return Task::none();
        };
        if !std::mem::take(&mut tie.open) {
            return Task::none();
        }
        if !yes {
            tie.wrong.clear();
            return focus();
        }
        match address(&tie.typed) {
            Ok(address) => {
                tie.wrong.clear();
                let errand = match is_far(&dir) {
                    true => {
                        let ask = json!({"what":"tie","address":address});
                        self.sets_off_there(dir, What::Tie, ask, false)
                    }
                    false => self.set_off(dir, Errand::Tie(address), false),
                };
                Task::batch([errand, focus()])
            }
            Err(why) => {
                (tie.open, tie.wrong) = (true, why);
                layer::take(ADDRESS)
            }
        }
    }
}
impl Repo {
    /// The address that was typed did not work, and another one can be tried.
    pub(super) fn strays(&self) -> bool {
        let last = self.last.as_ref();
        last.is_some_and(|l| l.failed && l.what == What::Tie) && !self.tied()
    }
}
