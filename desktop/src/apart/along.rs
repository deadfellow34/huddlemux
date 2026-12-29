//! Local files that a new copy gets, such as `.env`: the ones that the project names, or those
//! that the user ticked in the form for new copies.
use super::Act;
use crate::lang::text;
use crate::{
    apart::setup::{KEPT, Set},
    app::{App, Msg, blocking},
    composer::menu::{Choice, Sign},
    fit::fit,
    git::view::switch,
    kit::scroll,
    reader::space_of,
    theme::{Ink, surface, weight},
    view::{El, glyph, small},
};
use huddlemux_core::{
    git::copy::{self, Local},
    json::{Value, quote},
    model::clean,
};
use iced::{
    Length::{Fill, Shrink},
    Task,
    font::Weight,
    widget::{Column, column, container, row},
};
use std::path::{Path, PathBuf};

/// Names that a sentence takes, and that a project can keep.
const NAMES: usize = 3;
const MOST: usize = 40;

/// ".env, alt/.env ve 2 dosya daha".
pub(crate) fn names(all: &[String]) -> String {
    let first: Vec<_> = all.iter().take(NAMES).map(|name| clean(name)).collect();
    match all.len() - first.len() {
        0 => first.join(", "),
        n => format!("{} ve {n} dosya daha", first.join(", ")),
    }
}
/// As the settings keep them: the folder and then the names.
pub(crate) fn read(v: &Value<'_>) -> Vec<(PathBuf, Vec<String>)> {
    let one = |v: &Value<'_>| {
        let mut all = v.items().iter().map(|v| v.text().to_owned());
        let dir = PathBuf::from(all.next()?);
        let names: Vec<_> = all.filter(|name| !name.is_empty()).take(MOST).collect();
        let known = dir.is_absolute() || space_of(&dir).is_some();
        (known && !names.is_empty()).then_some((dir, names))
    };
    v.items().iter().filter_map(one).take(KEPT).collect()
}
pub(crate) fn write(all: &[(PathBuf, Vec<String>)]) -> String {
    let one = |(dir, names): &(PathBuf, Vec<String>)| {
        let names = names.iter().map(|name| quote(name));
        let all = std::iter::once(quote(&dir.to_string_lossy())).chain(names);
        format!("[{}]", all.collect::<Vec<_>>().join(","))
    };
    format!("[{}]", all.iter().map(one).collect::<Vec<_>>().join(","))
}

impl App {
    /// What the user ticked for the project of this folder.
    pub(super) fn picked(&self, dir: &Path) -> &[String] {
        let home = self.home_of(dir);
        let mut all = self.prefs.along.iter();
        all.find(|(of, _)| of == home)
            .map_or(&[], |(_, names)| names)
    }
    pub(super) fn keep_along(&mut self, home: &Path, names: Vec<String>) {
        let all = &mut self.prefs.along;
        all.retain(|(of, _)| of != home);
        if !names.is_empty() {
            all.push((home.to_owned(), names));
            let more = all.len().saturating_sub(KEPT);
            all.drain(..more);
        }
    }
    /// Looks which files there are. Only their names are read.
    pub(super) fn read_locals(&self, dir: &Path) -> Task<Msg> {
        let (dir, told) = (dir.to_owned(), dir.to_owned());
        blocking(
            // Without an answer the menu only lacks a row.
            move || copy::local(&dir).unwrap_or_default(),
            move |local| Act::Locals(told.clone(), local).into(),
        )
    }
    fn locals(&self, dir: &Path) -> Option<&Local> {
        let found = self.apart.locals.get(dir)?;
        (found.listed || !found.files.is_empty()).then_some(found)
    }
    /// The files that a copy made now would get.
    fn comes(&self, dir: &Path) -> Vec<String> {
        let Some(found) = self.locals(dir) else {
            return vec![];
        };
        let picked = self.picked(dir);
        let mut files = found.files.clone();
        files.retain(|name| found.listed || picked.contains(name));
        files
    }
    /// The row of the menu, when there is something to tell.
    pub(super) fn local_row(&self, dir: &Path) -> Option<Choice> {
        let found = self.locals(dir)?;
        let comes = self.comes(dir);
        let about = match (found.listed, comes.is_empty()) {
            (_, false) => format!("Yeni kopyaya gelir: {}", names(&comes)),
            (true, true) => ".worktreeinclude dosyasına uyan yerel dosya yok.".into(),
            (false, true) => format!("Yeni kopyaya gelmez: {}", names(&found.files)),
        };
        let note = match comes.len() {
            0 => String::new(),
            n => format!("{n} dosya"),
        };
        let row = Choice::new("Yerel dosyalar…", Set::Open.into());
        Some(row.note(note).about(about).sign(Sign::Icon("file")))
    }
    /// The part of the form about them.
    pub(super) fn local_files(&self, dir: &Path, picked: &[String], c: Ink) -> Option<El<'_>> {
        let found = self.locals(dir)?;
        let head = text("Birlikte gelecek yerel dosyalar")
            .size(12)
            .font(weight(Weight::Medium))
            .color(c.muted);
        let words = match found.listed {
            true => {
                "Projenin .worktreeinclude dosyası seçiyor. Yalnızca Git’in yok saydıkları gelir."
            }
            false => {
                "Git bu dosyaları yok sayıyor. Şifre ya da anahtar içerebilirler, işaretlediklerin bu bilgisayardaki yeni kopyaya da konur."
            }
        };
        let mut rows = Column::new().spacing(if found.listed { 6 } else { 0 });
        for name in &found.files {
            let title = clean(name);
            rows = rows.push(match found.listed {
                true => {
                    let name = fit(title).size(13.).color(c.fg).width(Fill);
                    El::from(row![glyph("file", c.muted, 14.), name].spacing(8))
                }
                false => {
                    let on = picked.contains(name);
                    switch(title, on, Set::Pick(name.clone()).into(), c)
                }
            })
        }
        if found.files.is_empty() {
            rows = rows.push(small("Şu an uyan bir dosya yok.", c.muted))
        }
        if found.left > 0 {
            let words = format!(
                "{} dosya gelmez: çok büyük ya da çok fazla, ya da bir bağlantı.",
                found.left
            );
            rows = rows.push(small(words, c.gold))
        }
        let inset = if found.listed { [10, 12] } else { [4, 4] };
        let rows = scroll(container(rows).padding(inset).width(Fill)).height(Shrink);
        let rows = container(rows)
            .max_height(170)
            .width(Fill)
            .style(move |_| surface(c.sunken, c.edge, 8.));
        Some(column![head, rows, small(words, c.muted)].spacing(6).into())
    }
}
