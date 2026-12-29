//! The copies on other computers: in the page with all copies, and the question before one goes.
use super::{
    all::{List, words_of},
    far::{Do, Host, Leaving},
};
use crate::{
    app::{App, Msg, blocking},
    dialog::Dialog,
    kit::{Look, badge, heading, notice, press, sheet},
    lang::text,
    reader::ground,
    theme::{Ink, weight},
    touched::read,
    view::{El, glyph, small},
};
use huddlemux_core::remote::bridge::copies::{
    FEATURE,
    told::{Row, read_rows},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{Column, column, row},
};
use serde_json::json;
use std::path::{Path, PathBuf};

/// What one connection told about its project.
#[derive(Clone, Debug)]
pub struct Heard {
    /// The connection, `computer#project`, and the name of the computer.
    by: String,
    device: String,
    /// Copies can be taken away over it.
    write: bool,
    /// The folder of the project, and its copies.
    told: Option<(PathBuf, Vec<Row>)>,
}
impl Heard {
    fn host(&self) -> &str {
        self.by.split('#').next().unwrap_or_default()
    }
    fn project(&self) -> Option<&Path> {
        self.told.as_ref().map(|(home, _)| home.as_path())
    }
}
impl List {
    /// Two connections can lead to the same project: to itself and to a copy of it.
    pub(super) fn hears(&mut self, turn: u64, heard: Heard) {
        if turn != self.tries {
            return;
        }
        self.far_asked = self.far_asked.saturating_sub(1);
        let same = |h: &Heard| h.host() == heard.host() && h.project() == heard.project();
        match self.far.iter_mut().find(|h| same(h)) {
            Some(known) if known.write || !heard.write => {}
            Some(known) => *known = heard,
            None => self.far.push(heard),
        }
    }
    pub(super) fn far_gone(&mut self, by: &str, dir: &Path) {
        let host = by.split('#').next().unwrap_or_default();
        for heard in self.far.iter_mut().filter(|h| h.host() == host) {
            if let Some((_, rows)) = &mut heard.told {
                rows.retain(|row| row.dir != dir)
            }
        }
    }
    pub(super) fn far_rows(&self) -> usize {
        let told = self.far.iter().filter_map(|h| h.told.as_ref());
        told.map(|(_, rows)| rows.len()).sum()
    }
    pub(super) fn far_bytes(&self) -> u64 {
        let told = self.far.iter().filter_map(|h| h.told.as_ref());
        told.flat_map(|(_, rows)| rows).map(|row| row.size.0).sum()
    }
}
/// The name of a folder of another computer, whose system can be a different one.
fn name(dir: &Path) -> String {
    let dir = dir.to_string_lossy();
    let dir = dir.trim_end_matches(['/', '\\']);
    dir.rsplit(['/', '\\']).next().unwrap_or(dir).to_owned()
}

impl App {
    /// Asks the connected computers for the copies of their open projects.
    pub(super) fn read_far_copies(&mut self) -> Task<Msg> {
        let list = &mut self.apart.all;
        list.far.clear();
        let turn = list.tries;
        let links = self.ssh.links.iter();
        let able = links.filter(|(_, l)| !l.pipe.closed() && l.knows(FEATURE));
        let all: Vec<_> = able
            .map(|(space, link)| {
                let (by, host) = (space.clone(), Host::of(link));
                let (device, write) = (link.profile.name.clone(), link.write);
                let ask = move || Heard {
                    told: host
                        .ask(json!({"action":"list"}))
                        .ok()
                        .and_then(|told| read(&told, read_rows)),
                    by,
                    device,
                    write,
                };
                blocking(ask, move |heard| Do::Listed(turn, heard).into())
            })
            .collect();
        self.apart.all.far_asked = all.len();
        Task::batch(all)
    }
    /// The projects of other computers that have copies, below those of this one.
    pub(super) fn far_copies(&self, c: Ink) -> Column<'_, Msg> {
        let mut page = Column::new().spacing(22);
        for heard in &self.apart.all.far {
            let Some((home, rows)) = &heard.told else {
                let words = format!("{} üzerindeki kopyalar okunamadı.", heard.device);
                page = page.push(notice("warn", c.gold, words, c));
                continue;
            };
            if rows.is_empty() {
                continue;
            }
            let cards = rows.iter().map(|row| self.far_card(heard, row, c));
            let cards: Vec<_> = cards.collect();
            let card = sheet(cards, Padding::from([12, 14]), c);
            let title = format!("{} · {}", name(home), heard.device);
            page = page.push(column![heading(title, c), card].spacing(8))
        }
        page
    }
    fn far_card<'a>(&'a self, heard: &'a Heard, copy: &'a Row, c: Ink) -> El<'a> {
        let list = &self.apart.all;
        let asked = self.apart.leaving.as_ref();
        let asked = asked.filter(|leaving| leaving.is(heard.host(), &copy.dir));
        let title = crate::fit::own(name(&copy.dir))
            .size(14.)
            .font(weight(Weight::Medium))
            .color(c.fg);
        let work = match copy.open {
            Some(0) => badge("Temiz", c.muted),
            Some(n) => badge(format!("{n} dosya commit edilmedi"), c.gold),
            None => badge("Okunamadı", c.red),
        };
        let dir = copy.dir.to_string_lossy().into_owned();
        let facts = words_of(copy.branch.as_deref(), Some(copy.size), &dir, c);
        let words = column![row![title, work].spacing(8).align_y(Center), facts].spacing(4);
        let going = list.going.as_ref() == Some(&copy.dir);
        let free = list.going.is_none() && self.apart.leaving.is_none() && heard.write;
        let clear = match going {
            true => press("Kaldırılıyor…", Look::Outline, None),
            false => {
                let msg = free.then(|| Do::Ask(heard.by.clone(), copy.dir.clone()).into());
                press("Kaldır…", Look::Remove, msg)
            }
        };
        let bar = row![words.width(Fill), clear].spacing(8).align_y(Center);
        let shut = (!heard.write)
            .then(|| small("Kaldırmak için o projenin sohbetinde yazmayı aç.", c.muted));
        let question = asked.map(|leaving| {
            let bar = row![
                press("Vazgeç", Look::Outline, Some(Do::Answer(false).into())),
                press(
                    "Kopyayı kaldır",
                    Look::Danger,
                    Some(Do::Answer(true).into())
                )
            ];
            let words = self.far_question(leaving);
            column![notice("trash", c.red, words, c), bar.spacing(8)].spacing(10)
        });
        column![bar, shut, question].spacing(12).into()
    }
    fn far_question(&self, leaving: &Leaving) -> String {
        let going = &leaving.going;
        let mut words = super::all::question(going.branch.as_deref(), &going.ignored, going.more);
        words.push_str("\nBu kopyadaki sohbetler listeden kalkar, burada açık olanlar kapanır.");
        words
    }
    /// The same question over a chat that works in the copy.
    pub(crate) fn leaving_form(&self, c: Ink) -> Option<El<'_>> {
        let leaving = self.apart.leaving.as_ref()?;
        let words = self.far_question(leaving);
        let dir = leaving.going.dir.to_string_lossy().into_owned();
        let body = Column::new()
            .push(text(words).size(13.5).line_height(1.5).color(c.fg))
            .push(small(dir, c.muted));
        let dialog = Dialog {
            sign: glyph("trash", c.red, 18.),
            title: format!("“{}” kopyası kaldırılsın mı?", name(&leaving.going.dir)),
            body,
            bar: row![
                press("Vazgeç", Look::Outline, Some(Do::Answer(false).into())),
                press(
                    "Kopyayı kaldır",
                    Look::Danger,
                    Some(Do::Answer(true).into())
                )
            ],
            width: 520.,
            leave: Do::Answer(false).into(),
        };
        Some(self.dialog(dialog, c))
    }
    /// The copy of an open chat on another computer, for its menu in the list.
    pub(crate) fn far_leaves(&self, tab: Option<&crate::app::Tab>) -> Option<Msg> {
        let space = &tab?.ssh.as_ref()?.space;
        let link = self.ssh.links.get(space)?;
        let copy = self.is_copy(&ground(space)) && link.write;
        copy.then(|| Do::Ask(space.clone(), PathBuf::from(&link.dir)).into())
    }
}
