//! How long old chats stay. The rows, and the question before anything goes, are those of
//! the page "Eski sohbetler" in the settings.
use super::{Act, frame::rows};
use crate::{
    app::{App, Msg},
    kit::{pick, setting},
    theme::Ink,
    view::{El, small},
};
use iced::{Task, widget::column};
use std::fmt;

const WHERE: &str = "Her bilgisayarın ayarı kendinde durur.";

/// A computer: its id and its name.
#[derive(Clone, PartialEq)]
struct One(String, String);
impl fmt::Display for One {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

pub(super) fn enter(a: &mut App) -> Task<Msg> {
    a.storage_look()
}
pub(super) fn view(a: &App, c: Ink) -> El<'_> {
    let all = a.storage_names();
    // One that has gone away meanwhile makes room for this computer.
    let shown = a.extra.welcome.place.as_ref();
    let shown = shown.and_then(|id| all.iter().position(|(own, _)| own == id));
    let shown = shown.unwrap_or(0);
    let one = |(id, name): &(String, String)| One(id.clone(), name.clone());
    let switch = (all.len() > 1).then(|| {
        let names: Vec<_> = all.iter().map(one).collect();
        let now = names.get(shown).cloned();
        let names = pick(names, now, |one| Act::Place(one.0).into(), c);
        rows([Some(setting("Bilgisayar", WHERE, names, c))], c)
    });
    let later = (all.len() == 1).then(|| {
        small(
            "Uzak bilgisayarların ayarı kendinde durur. Bağlandığında Ayarlar → Eski sohbetler’den seçersin.",
            c.muted,
        )
    });
    column![switch, a.storage_one(shown, c), later]
        .spacing(12)
        .into()
}
pub(super) fn said(a: &App) -> String {
    a.storage_said()
}
