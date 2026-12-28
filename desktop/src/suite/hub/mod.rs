//! The tools centre: what is pinned, then one row for each family of tools. A search and
//! "Düzenle" show the tools one by one.
mod table;
#[cfg(test)]
mod tests;

use super::{
    Act, App, Card, DialogKind, Msg,
    launcher::{Change, Choices},
};
use crate::{
    dialog::{BODY, Dialog},
    extra,
    kit::{self, Look, badge, field, heading, press, press_small, searching, sheet, tip},
    lang::say,
    theme::{Ink, surface, weight},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::{Fill, Fixed},
    Padding, Task,
    font::Weight,
    widget::{Column, Row, button, column, container, row, tooltip},
};
pub(crate) use table::Tool;
use table::{FAMILIES, Family};

/// The dialog has a margin outside and one inside on each side.
const AROUND: f32 = 2. * (24. + 18.);
/// The names of the families stand below each other from this width on.
const NAMES: f32 = 178.;
const WIDE: f32 = 520.;

/// What all rows of the list look at.
struct Sight {
    c: Ink,
    room: f32,
    choices: Choices,
    /// Tools are being pinned and hidden.
    manage: bool,
}
impl Sight {
    fn pinned(&self, kind: DialogKind) -> Option<usize> {
        self.choices.favorites.iter().position(|s| s == kind.key())
    }
    fn hidden(&self, kind: DialogKind) -> bool {
        self.choices.hidden.iter().any(|s| s == kind.key())
    }
}

/// All of them, for the search window as well.
pub(crate) fn tools() -> impl Iterator<Item = &'static Tool> {
    FAMILIES.iter().flat_map(|family| family.tools)
}
fn found(filter: &str) -> Vec<&'static Tool> {
    let query = crate::seek::Query::new(filter);
    let fits = |tool: &&Tool| {
        let (title, note) = (tool.kind.title(), tool.note);
        let names = format!("{title} {note} {} {}", say(title), say(note));
        let all = crate::seek::plain(&format!("{names} {} {}", tool.command, tool.words));
        query.score(&[(&all, 1.)]).is_some()
    };
    tools().filter(fits).collect()
}

fn section<'a>(head: &'static str, rows: Vec<El<'a>>, c: Ink) -> Option<El<'a>> {
    let count = small(rows.len().to_string(), c.muted);
    let head = row![heading(head, c), count].spacing(8).align_y(Center);
    let rows = (!rows.is_empty()).then(|| sheet(rows, Padding::from([5, 8]), c))?;
    Some(column![head, rows].spacing(7).into())
}

/// What a tool is for. Its command stands apart when there is room.
fn words<'a>(tool: &Tool, sight: &Sight) -> El<'a> {
    let (c, hidden) = (sight.c, sight.hidden(tool.kind));
    let name = crate::lang::text(tool.kind.title())
        .size(14)
        .color(if hidden { c.muted } else { c.fg })
        .font(weight(Weight::Semibold));
    let labels = row![
        name,
        tool.kind.asks().then(|| badge("Ajan çağrısı", c.gold)),
        (hidden && !sight.manage).then(|| badge("Gizli", c.muted)),
    ]
    .spacing(6)
    .align_y(Center)
    .wrap();
    let apart = sight.room >= if sight.manage { 700. } else { 620. };
    let note = match apart {
        true => say(tool.note).into_owned(),
        false => format!("{} ({})", say(tool.note), tool.command),
    };
    let note = crate::view::small_style(crate::lang::own(note)).color(c.muted);
    let command = apart.then(|| {
        let command = crate::lang::own(tool.command.to_owned())
            .font(crate::theme::mono())
            .size(12)
            .color(c.muted);
        container(command)
            .padding([3, 7])
            .style(move |_| surface(c.sunken, c.edge, 6.))
    });
    let words = column![labels, note].spacing(3).width(Fill);
    row![words, command].spacing(10).align_y(Center).into()
}
fn star<'a>(kind: DialogKind, sight: &Sight) -> El<'a> {
    let (c, place) = (sight.c, sight.pinned(kind));
    let on = place.is_some();
    let pin: Msg = Act::Launcher(Change::Favorite(kind)).into();
    let mark = place.map_or_else(|| "☆".to_owned(), |n| format!("★ {}", n + 1));
    let mark = crate::lang::own(mark).size(16);
    let star = button(mark.color(if on { c.gold } else { c.muted }))
        .padding([6, 10])
        .style(move |theme, status| crate::theme::control(theme, status, on))
        .on_press(pin.clone());
    let hint = match on {
        true => "Sabitlemeyi kaldır",
        false => "Sabitle",
    };
    let star = crate::layer::focusable(star.into(), pin);
    tip(star, hint, tooltip::Position::Top)
}
/// One tool with all that can be done with it here.
fn card<'a>(tool: &Tool, sight: &Sight) -> El<'a> {
    let (c, kind) = (sight.c, tool.kind);
    let tone = match sight.pinned(kind) {
        Some(_) => c.gold,
        None => c.mint,
    };
    let sign = container(glyph(tool.icon, tone, 16.))
        .center(30)
        .style(move |_| surface(tone.scale_alpha(0.09), iced::Color::TRANSPARENT, 8.));
    let face = row![sign, words(tool, sight)].spacing(10).align_y(Center);
    // The Open button is the keyboard target for the whole description.
    let face = button(face)
        .width(Fill)
        .padding([6, 7])
        .style(|theme, status| crate::theme::control(theme, status, false))
        .on_press(Act::Open(kind).into());
    let hide = match sight.hidden(kind) {
        true => "Göster",
        false => "Gizle",
    };
    let hides = Act::Launcher(Change::Hide(kind)).into();
    let actions = row![
        sight
            .manage
            .then(|| press(hide, Look::Outline, Some(hides))),
        star(kind, sight),
        press("Aç", Look::Outline, Some(Act::Open(kind).into()))
    ]
    .spacing(4)
    .align_y(Center);
    match sight.room < if sight.manage { 556. } else { 426. } {
        true => column![face, container(actions).align_right(Fill)]
            .spacing(3)
            .into(),
        false => row![face, actions].spacing(6).align_y(Center).into(),
    }
}
/// A family with a button for each of its tools.
fn family<'a>(family: &'static Family, sight: &Sight) -> Option<El<'a>> {
    let c = sight.c;
    let shown = family.tools.iter().filter(|tool| !sight.hidden(tool.kind));
    let opens = |tool: &'static Tool| {
        let open = Some(Act::Open(tool.kind).into());
        let button = press_small(tool.kind.title(), Look::Outline, open);
        let note = format!("{} ({})", say(tool.note), tool.command);
        tip(button, note, tooltip::Position::Top)
    };
    let buttons: Vec<El<'a>> = shown.map(opens).collect();
    if buttons.is_empty() {
        return None;
    }
    let buttons = Row::with_children(buttons).spacing(6).width(Fill);
    let buttons = buttons.wrap().vertical_spacing(6);
    let name = crate::lang::text(family.title)
        .size(14)
        .color(c.fg)
        .font(weight(Weight::Semibold));
    let head = row![glyph(family.icon, c.mint, 16.), name].spacing(10);
    let head = head.align_y(Center);
    let face: El<'a> = match sight.room >= WIDE {
        true => row![head.width(Fixed(NAMES)), buttons]
            .spacing(8)
            .align_y(Center)
            .into(),
        false => column![head, buttons].spacing(7).into(),
    };
    Some(container(face).padding([5, 6]).width(Fill).into())
}

impl App {
    pub(super) fn hub_top(&self) -> Task<Msg> {
        if !matches!(self.extra.card, Some(Card::Suite(DialogKind::Hub))) {
            return Task::none();
        }
        let top = iced::widget::scrollable::RelativeOffset::START;
        iced::widget::operation::snap_to(BODY, top)
    }
    /// The families, or the tools of each of them while they are being pinned and hidden.
    fn hub_families<'a>(&self, sight: &Sight) -> Vec<El<'a>> {
        let c = sight.c;
        if sight.manage {
            let all = |family: &'static Family| {
                let rows = family.tools.iter().map(|tool| card(tool, sight));
                section(family.title, rows.collect(), c)
            };
            return FAMILIES.iter().filter_map(all).collect();
        }
        let pinned = sight.choices.favorites.iter();
        let pinned = pinned.filter_map(|key| tools().find(|tool| tool.kind.key() == key));
        let pinned = pinned.map(|tool| card(tool, sight)).collect();
        let rows: Vec<_> = FAMILIES.iter().filter_map(|f| family(f, sight)).collect();
        let rows = (!rows.is_empty()).then(|| sheet(rows, Padding::from([5, 8]), c));
        section("Favoriler · /tools 1, /tools 2…", pinned, c)
            .into_iter()
            .chain(rows)
            .collect()
    }
    fn hub_search(&self, only: Option<DialogKind>, sight: &Sight) -> El<'_> {
        let (c, filter) = (sight.c, &self.extra.suite.hub_filter);
        let mut input = field("Araç adı veya komut ara…", filter)
            .id("suite-tools-filter")
            .on_input(|s| Act::FilterTools(s).into());
        if let Some(kind) = only {
            input = input.on_submit(Act::Open(kind).into())
        }
        let clear = (!filter.is_empty()).then(|| {
            let none = Act::FilterTools(String::new()).into();
            crate::navigation::small_tool("close", "Aramayı temizle", none, false, c)
        });
        let (edit, look) = match sight.manage {
            true => ("Bitti", Look::Primary),
            false => ("Düzenle", Look::Outline),
        };
        let manage = Act::Launcher(Change::Manage).into();
        row![
            container(searching(input, c)).width(Fill),
            clear,
            (only.is_some() && sight.room >= 440.).then(|| kit::keys("Enter", c)),
            press_small(edit, look, Some(manage))
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    }
    pub(super) fn hub_card(&self, c: Ink) -> El<'_> {
        let sight = Sight {
            c,
            room: self.width - AROUND,
            choices: self.launch_choices(),
            manage: self.extra.suite.launcher.manage,
        };
        let filter = self.extra.suite.hub_filter.trim();
        let (only, rows) = if filter.is_empty() {
            (None, self.hub_families(&sight))
        } else {
            // A search looks at the hidden ones too.
            let found = found(filter);
            let only = match found.as_slice() {
                [one] => Some(one.kind),
                _ => None,
            };
            let rows = found.iter().map(|tool| card(tool, &sight)).collect();
            (
                only,
                section("Bulunan araçlar", rows, c).into_iter().collect(),
            )
        };
        let none = rows.is_empty();
        let none = none.then(|| small("Eşleşen araç bulunamadı.", c.muted));
        let leave: Msg = extra::Act::Leave.into();
        self.dialog_with_toolbar(
            Dialog {
                sign: glyph("tools", c.fg, 18.),
                title: DialogKind::Hub.title().into(),
                body: Column::new().push(none).extend(rows),
                bar: row![press("Kapat", Look::Outline, Some(leave.clone()))],
                width: 800.,
                leave,
            },
            Some(self.hub_search(only, &sight)),
            c,
        )
    }
    /// The tools that do something similar, over the dialog of one of them. `title` is the one
    /// of the dialog: a question that a tool asks has another.
    pub(crate) fn tool_family<'a>(&self, title: &str, c: Ink) -> Option<El<'a>> {
        let Some(Card::Suite(shown)) = self.extra.card else {
            return None;
        };
        // A message waits for the answer to what was found in it.
        if title != shown.title() || self.extra.suite.pro.pending_send.is_some() {
            return None;
        }
        let of = |family: &&Family| family.tools.iter().any(|tool| tool.kind == shown);
        let family = FAMILIES.iter().find(of)?;
        let choices = self.launch_choices();
        let hidden = |tool: &&Tool| choices.hidden.iter().any(|s| s == tool.kind.key());
        let tab = |tool: &Tool| {
            let (kind, on) = (tool.kind, tool.kind == shown);
            let open: Msg = Act::Open(kind).into();
            let name = crate::lang::text(kind.title()).size(12.5);
            let name = name.font(weight(Weight::Medium));
            // The one in view would only be loaded anew.
            if on {
                let shown = container(name.color(c.mint)).padding([4, 9]);
                return El::from(shown.style(move |_| surface(c.active, c.edge, 8.)));
            }
            let tab = button(name)
                .padding([4, 9])
                .style(move |theme, status| crate::theme::control(theme, status, false));
            crate::layer::focusable(tab.on_press(open.clone()).into(), open)
        };
        let others = family.tools.iter();
        let others = others.filter(|tool| tool.kind == shown || !hidden(tool));
        let tabs: Vec<El<'a>> = others.map(tab).collect();
        let tabs = (tabs.len() > 1).then(|| Row::with_children(tabs).spacing(4))?;
        Some(tabs.wrap().vertical_spacing(4).into())
    }
}
