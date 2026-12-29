//! The first page of the tools centre: every tool with one line that says what it is for. A
//! search shows what it has found in the same rows, and "Düzenle" pins and hides tools.
mod table;
#[cfg(test)]
mod tests;

use super::{
    Act, App, DialogKind, Msg,
    blocks::nothing,
    frame::Page,
    launcher::{Change, Choices},
};
use crate::{
    dialog::BODY,
    kit::{Look, badge, keys, press, press_small, sheet, tip},
    lang::say,
    theme::{Ink, control, weight},
    view::{El, glyph},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{Column, button, column, container, row, tooltip},
};
pub(super) use table::FAMILIES;
pub(crate) use table::{Family, Place, Tool};

/// The names of the tools stand below each other, and so do the lines beside them.
const NAMES: f32 = 196.;
/// A narrower page has the line below the name.
const WIDE: f32 = 560.;

/// All of them, for the search window as well.
pub(crate) fn tools() -> impl Iterator<Item = &'static Tool> {
    FAMILIES.iter().flat_map(|family| family.tools)
}
fn fits(query: &crate::seek::Query, words: &[&str]) -> bool {
    let all = words.iter().map(|part| format!("{part} {}", say(part)));
    let all = crate::seek::plain(&all.collect::<Vec<_>>().join(" "));
    query.score(&[(&all, 1.)]).is_some()
}
/// Those whose names fit come before those that only fit by what is said about them.
pub(super) fn found(filter: &str) -> Vec<&'static Tool> {
    let query = crate::seek::Query::new(filter);
    let named = |tool: &Tool| fits(&query, &[tool.kind.title(), tool.command]);
    let told = |tool: &&Tool| {
        let own = [tool.kind.title(), tool.note, tool.command, tool.words];
        fits(&query, &own)
    };
    let mut all: Vec<_> = tools().filter(told).collect();
    all.sort_by_key(|tool| !named(tool));
    all
}
/// What moved to another part of the window is found here too.
fn places(filter: &str) -> impl Iterator<Item = Place> {
    let query = crate::seek::Query::new(filter);
    let fits = move |place: &Place| fits(&query, &place.told()[1..]);
    Place::ALL.into_iter().filter(fits)
}

pub(super) fn star<'a>(kind: DialogKind, choices: &Choices, c: Ink) -> El<'a> {
    let on = choices.favorites.iter().any(|key| key == kind.key());
    let pin: Msg = Act::Launcher(Change::Favorite(kind)).into();
    let mark = crate::lang::own(if on { "★" } else { "☆" }).size(16);
    let star = button(mark.color(if on { c.gold } else { c.muted }))
        .padding([3, 7])
        .style(|theme, status| control(theme, status, false))
        .on_press(pin.clone());
    let hint = match on {
        true => "Favorilerden çıkar",
        false => "Favorilere ekle",
    };
    let star = crate::layer::focusable(star.into(), pin);
    tip(star, hint, tooltip::Position::Top)
}

/// What the rows of the page look at.
struct Sight {
    c: Ink,
    wide: bool,
    choices: Choices,
    /// Tools are being pinned and hidden.
    manage: bool,
}
impl Sight {
    fn hidden(&self, kind: DialogKind) -> bool {
        self.choices.hidden.iter().any(|key| key == kind.key())
    }
}
/// The sign, the name and the line beside or below it.
fn face<'a>(
    icon: &str,
    name: &'static str,
    note: &'static str,
    label: Option<El<'a>>,
    faint: bool,
    sight: &Sight,
) -> El<'a> {
    let c = sight.c;
    let name = crate::fit::fit(name)
        .size(13.5)
        .font(weight(Weight::Medium))
        .color(if faint { c.muted } else { c.fg });
    let note = crate::fit::fit(note).size(12.5).color(c.muted).width(Fill);
    let sign = container(glyph(icon, c.muted, 16.)).center_x(20);
    let words: El<'a> = match sight.wide {
        true => row![container(name).width(NAMES), note, label]
            .spacing(12)
            .align_y(Center)
            .into(),
        false => {
            let head = row![name, label].spacing(8).align_y(Center);
            column![head, note].spacing(2).into()
        }
    };
    row![sign, container(words).width(Fill)]
        .spacing(10)
        .align_y(Center)
        .into()
}
fn opens<'a>(face: El<'a>, msg: Msg) -> El<'a> {
    let face = button(face)
        .width(Fill)
        .padding([7, 8])
        .style(|theme, status| control(theme, status, false))
        .on_press(msg.clone());
    crate::layer::focusable(face.into(), msg)
}
/// One tool with all that can be done with it here.
fn entry<'a>(tool: &Tool, first: bool, sight: &Sight) -> El<'a> {
    let (c, kind) = (sight.c, tool.kind);
    let hidden = sight.hidden(kind);
    let label = match hidden {
        true => Some(badge("Gizli", c.muted)),
        false => kind.asks().then(|| badge("Asistan çağırır", c.gold)),
    };
    let face = face(tool.icon, kind.title(), tool.note, label, hidden, sight);
    let open = opens(face, Act::Open(kind).into());
    let hint = format!("{} ({})", say(tool.note), tool.command);
    let open = match sight.wide {
        true => open,
        false => tip(open, hint, tooltip::Position::Bottom),
    };
    let command = (sight.wide && !sight.manage).then(|| {
        let command = crate::lang::own(tool.command).font(crate::theme::mono());
        container(command.size(11.5).color(c.muted))
    });
    let hides = sight.manage.then(|| {
        let title = if hidden { "Göster" } else { "Gizle" };
        let msg = Act::Launcher(Change::Hide(kind)).into();
        press_small(title, Look::Outline, Some(msg))
    });
    let enter = first.then(|| keys("Enter", c));
    row![
        container(open).width(Fill),
        command,
        enter,
        hides,
        star(kind, &sight.choices, c)
    ]
    .spacing(6)
    .align_y(Center)
    .into()
}
fn card<'a>(title: &'static str, rows: Vec<El<'a>>, c: Ink) -> Option<El<'a>> {
    let rows = (!rows.is_empty()).then(|| sheet(rows, Padding::from([2, 6]), c))?;
    let head = crate::kit::heading(title, c);
    Some(column![head, rows].spacing(7).into())
}

impl App {
    pub(super) fn hub_top(&self) -> Task<Msg> {
        let top = iced::widget::scrollable::RelativeOffset::START;
        iced::widget::operation::snap_to(BODY, top)
    }
    fn hub_sight(&self, c: Ink) -> Sight {
        Sight {
            c,
            wide: self.tool_room() >= WIDE,
            choices: self.launch_choices(),
            manage: self.extra.suite.launcher.manage,
        }
    }
    pub(super) fn hub_page(&self, c: Ink) -> Page<'_> {
        let sight = self.hub_sight(c);
        let family = |family: &'static Family| {
            let shown = family.tools.iter();
            let shown = shown.filter(|tool| sight.manage || !sight.hidden(tool.kind));
            let rows = shown.map(|tool| entry(tool, false, &sight));
            card(family.title, rows.collect(), c)
        };
        let all = FAMILIES.iter().filter_map(family);
        Page::new(Column::with_children(all))
    }
    /// What fits the words in the search, the hidden tools too.
    pub(super) fn hub_results(&self, c: Ink) -> Page<'_> {
        let sight = self.hub_sight(c);
        let filter = self.extra.suite.hub_filter.trim();
        let tools = found(filter).into_iter().enumerate();
        let rows: Vec<_> = tools.map(|(i, tool)| entry(tool, i == 0, &sight)).collect();
        let places = places(filter).map(|place| {
            let [icon, title, note, _] = place.told();
            opens(
                face(icon, title, note, None, false, &sight),
                Act::Go(place).into(),
            )
        });
        let places: Vec<_> = places.collect();
        if rows.is_empty() && places.is_empty() {
            let clear = Act::FilterTools(String::new()).into();
            let clear = press("Aramayı temizle", Look::Outline, Some(clear));
            let none = nothing("search", "Bu adla bir araç yok.", Some(clear), c);
            return Page::new(column![none]);
        }
        let places = (!places.is_empty())
            .then(|| card("Başka yerde", places, c))
            .flatten();
        let rows = (!rows.is_empty())
            .then(|| card("Araçlar", rows, c))
            .flatten();
        Page::new(column![rows, places])
    }
    /// Leads to the part of the window that does it.
    pub(super) fn hub_goes(&mut self, place: Place) -> Task<Msg> {
        use crate::panel::{Act as PanelAct, Tab};
        self.extra.card = None;
        self.extra.suite.hub_filter.clear();
        match place {
            Place::Files => self.panel_act(PanelAct::Show(Tab::Files)),
            Place::Terminal => self.panel_act(PanelAct::Show(Tab::Console)),
            Place::Beside => self.panel_act(PanelAct::Show(Tab::Pair)),
            // There the shortcut would lead back to the chat.
            Place::Git if self.page == crate::app::Page::Git => Task::none(),
            Place::Git => self.update(Msg::Do(crate::shortcuts::Do::Git)),
        }
    }
}
