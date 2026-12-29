//! The one window of all tools: the search on top, the tools in a column at the left, the
//! chosen one beside it with a scroll area of its own, and one footer. Its size follows the
//! window of the app alone, so another tool changes nothing but the page.
use super::{
    Act, DialogKind,
    hub::{self, FAMILIES, Family, Tool},
    launcher::{Change, Choices},
};
use crate::{
    app::{App, Msg},
    dialog::BODY,
    extra,
    kit::{Look, field, more_below, press, press_small, scroll, scroll_beside, searching},
    layer::focusable,
    navigation::small_tool,
    theme::{Ink, control, raised, surface, weight},
    view::{El, glyph, line, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Size, Task,
    font::Weight,
    widget::{Column, Row, button, column, container, opaque, row, space, stack},
};

pub(super) const FILTER: &str = "suite-tools-filter";
const COLUMN: &str = "suite-column";
/// Width of the column with the tools.
const SIDE: f32 = 224.;
const HEAD: f32 = 56.;
const FOOT: f32 = 56.;
/// Between the edge of the page and what stands on it.
const PAD: f32 = 20.;
/// What the scroller of the page takes.
const LANE: f32 = 14.;
/// Air around the window of the tools.
const AROUND: f32 = 24.;
/// A narrower window has no room for the column.
const NARROW: f32 = 680.;
/// Every line of the column is so high, so the place of each can be told.
const LINE: f32 = 30.;

/// The families of the column that are open.
#[derive(Default)]
pub(super) struct State {
    open: Vec<&'static str>,
}

/// What a tool shows inside the window.
pub(crate) struct Page<'a> {
    body: Column<'a, Msg>,
    /// Tabs or a filter that stay in view while the page scrolls.
    top: Option<El<'a>>,
    refresh: Option<Option<Msg>>,
    /// The page of one thing of the tool: what it is called and the way back.
    part: Option<(String, Msg)>,
    bar: Vec<El<'a>>,
}
impl<'a> Page<'a> {
    pub fn new(body: Column<'a, Msg>) -> Self {
        Self {
            body,
            top: None,
            refresh: None,
            part: None,
            bar: Vec::new(),
        }
    }
    pub fn top(mut self, top: impl Into<El<'a>>) -> Self {
        self.top = Some(top.into());
        self
    }
    /// The button that asks anew. It rests while an answer is on its way.
    pub fn refresh(mut self, msg: impl Into<Msg>, busy: bool) -> Self {
        self.refresh = Some((!busy).then(|| msg.into()));
        self
    }
    pub fn part(mut self, title: impl Into<String>, back: impl Into<Msg>) -> Self {
        self.part = Some((title.into(), back.into()));
        self
    }
    /// One more button in the footer. The main one comes last.
    pub fn action(mut self, button: El<'a>) -> Self {
        self.bar.push(button);
        self
    }
    pub fn maybe(self, button: Option<El<'a>>) -> Self {
        match button {
            Some(button) => self.action(button),
            None => self,
        }
    }
}

/// The size of the window of the tools in a window of the app.
fn size(app: Size) -> Size {
    let side = |part: f32, from: f32, to: f32, room: f32| {
        part.clamp(from, to).min(room - 2. * AROUND).max(1.)
    };
    Size::new(
        side(app.width * 0.5, 960., 1240., app.width),
        side(app.height * 0.68, 640., 880., app.height),
    )
}
/// Whether a tool works in the project of the chat, so that the footer names it.
fn local(kind: DialogKind) -> bool {
    use DialogKind::*;
    !matches!(
        kind,
        Hub | Guide | Inbox | Resources | Tags | Fleet | Webhook | Backup | Clipboard
    )
}
fn family_of(kind: DialogKind) -> Option<&'static Family> {
    let holds = |family: &&Family| family.tools.iter().any(|tool| tool.kind == kind);
    FAMILIES.iter().find(holds)
}
fn pinned(choices: &Choices) -> Vec<&'static Tool> {
    let of = |key: &String| hub::tools().find(|tool| tool.kind.key() == key);
    choices.favorites.iter().filter_map(of).collect()
}

impl App {
    fn tool_size(&self) -> Size {
        size(Size::new(self.width, self.height))
    }
    fn tool_narrow(&self) -> bool {
        self.tool_size().width < NARROW
    }
    /// The width that the content of a page has.
    pub(super) fn tool_room(&self) -> f32 {
        let side = if self.tool_narrow() { 0. } else { SIDE + 1. };
        self.tool_size().width - side - 2. * PAD - LANE
    }
    /// The height of the part of a page that scrolls, for a list that fills it.
    pub(super) fn tool_height(&self) -> f32 {
        self.tool_size().height - HEAD - FOOT - 62. - 2. * PAD
    }

    /// A tool is shown: the column shows where it stands. A line that is in view stays there.
    pub(super) fn tool_shown(&mut self, kind: DialogKind) -> Task<Msg> {
        // A window that opens anew starts at its top, where the tool may be out of view.
        if !matches!(self.extra.card, Some(extra::Card::Suite(_))) {
            self.extra.suite.frame.open.clear()
        }
        self.extra.card = Some(extra::Card::Suite(kind));
        let top = iced::widget::scrollable::RelativeOffset::START;
        let top = iced::widget::operation::snap_to(BODY, top);
        let choices = self.launch_choices();
        let pins = pinned(&choices);
        let open = &mut self.extra.suite.frame.open;
        let Some(family) = family_of(kind) else {
            return top;
        };
        if open.contains(&family.title) || pins.iter().any(|tool| tool.kind == kind) {
            return top;
        }
        *open = vec![family.title];
        let families = FAMILIES.iter().take_while(|f| f.title != family.title);
        let tools = family.tools.iter().take_while(|tool| tool.kind != kind);
        let above = usize::from(!pins.is_empty()) + pins.len();
        let lines = 2 + above + families.count() + tools.count();
        let (at, room) = (lines as f32 * LINE, self.tool_size().height - HEAD - FOOT);
        let to = iced::widget::scrollable::AbsoluteOffset {
            x: 0.,
            // The end of the column lies below the button that leads further.
            y: if at + 3. * LINE > room {
                at - room / 2.
            } else {
                0.
            },
        };
        Task::batch([top, iced::widget::operation::scroll_to(COLUMN, to)])
    }
    pub(super) fn tool_fold(&mut self, title: &'static str) {
        let open = &mut self.extra.suite.frame.open;
        match open.iter().position(|one| *one == title) {
            Some(at) => drop(open.remove(at)),
            None => open.push(title),
        }
    }

    pub(super) fn tool_window<'a>(&'a self, kind: DialogKind, page: Page<'a>, c: Ink) -> El<'a> {
        let (size, narrow) = (self.tool_size(), self.tool_narrow());
        let searching = !self.extra.suite.hub_filter.trim().is_empty();
        let Page {
            body,
            top,
            refresh,
            part,
            bar,
        } = page;
        let head = match part {
            Some((title, back)) => part_head(title, back, c),
            None => self.page_head(kind, refresh, searching, c),
        };
        let top = top.map(|top| container(top).padding(Padding::from([0., PAD]).bottom(12.)));
        let body = container(body.spacing(16)).padding(Padding::from([4., PAD]).bottom(PAD));
        let body = scroll_beside(body, 0.).width(Fill).height(Fill);
        let body = more_below(body, BODY, PAD, c.bg, c);
        let page = container(column![head, top, body])
            .width(Fill)
            .height(Fill)
            .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.));
        let side = (!narrow).then(|| self.tool_column(kind, searching, c));
        let edge = (!narrow).then(|| upright(c));
        let card = column![
            self.tool_top(narrow, c),
            line(c),
            row![side, edge, page].height(Fill),
            line(c),
            self.tool_foot(kind, bar, c)
        ];
        let card = container(card)
            .width(size.width)
            .height(size.height)
            .style(move |_| raised(c.panel, c.rim(), 14., true));
        let veil = crate::motion::Veil(c.panel, 14.);
        let card = self.arrives(opaque(card), 16., veil);
        let leave = extra::Act::Leave.into();
        opaque(stack![self.scrim(leave, true), container(card).center(Fill)].width(Fill))
    }
    /// The name of the window, the search and the way out.
    fn tool_top(&self, narrow: bool, c: Ink) -> El<'_> {
        let filter = &self.extra.suite.hub_filter;
        let mut input = field("Araç adı veya komut ara…", filter)
            .id(FILTER)
            .on_input(|s| Act::FilterTools(s).into());
        if let Some(first) = hub::found(filter.trim()).first()
            && !filter.trim().is_empty()
        {
            input = input.on_submit(Act::Open(first.kind).into())
        }
        let clear = (!filter.is_empty()).then(|| {
            let none = Act::FilterTools(String::new()).into();
            small_tool("close", "Aramayı temizle", none, false, c)
        });
        let title = crate::lang::text(super::HUB_TITLE)
            .size(15)
            .font(weight(Weight::Semibold))
            .color(c.fg)
            .wrapping(iced::widget::text::Wrapping::None);
        let title = row![glyph("tools", c.fg, 17.), title]
            .spacing(10)
            .align_y(Center);
        let title = match narrow {
            true => container(title),
            false => container(title).width(SIDE - 16. + 1.),
        };
        let manage = self.extra.suite.launcher.manage;
        let (edit, look) = match manage {
            true => ("Bitti", Look::Primary),
            false => ("Düzenle", Look::Raised),
        };
        let manage = press_small(edit, look, Some(Act::Launcher(Change::Manage).into()));
        let leave = small_tool("close", "Kapat", extra::Act::Leave.into(), false, c);
        let search = container(searching(input, c)).width(Fill).max_width(460);
        let search = row![search, clear].spacing(8).align_y(Center).width(Fill);
        let gap = narrow.then(|| space::horizontal().width(4));
        row![title, gap, search, manage, leave]
            .spacing(8)
            .align_y(Center)
            .height(HEAD)
            .padding(Padding::from([0, 16]).right(12))
            .into()
    }
    /// The name of a tool and what it is for.
    fn page_head<'a>(
        &self,
        kind: DialogKind,
        refresh: Option<Option<Msg>>,
        searching: bool,
        c: Ink,
    ) -> El<'a> {
        let tool = hub::tools().find(|tool| tool.kind == kind && !searching);
        let (icon, title, note) = match tool {
            Some(tool) => (tool.icon, kind.title(), tool.note),
            None if searching && hub::found(self.extra.suite.hub_filter.trim()).is_empty() => {
                ("search", "Bulunan araçlar", "Başka bir sözcük dene.")
            }
            None if searching => ("search", "Bulunan araçlar", "Enter ilkini açar."),
            None => (
                "tools",
                "Tüm araçlar",
                "Bir araç seç. Yıldızladıkların solda en üstte durur.",
            ),
        };
        let sign = container(glyph(icon, c.mint, 17.))
            .center(34)
            .style(move |_| surface(c.layer, c.edge, 9.));
        let title = crate::fit::fit(title)
            .size(16.)
            .font(weight(Weight::Semibold))
            .color(c.fg)
            .width(Fill);
        let note = crate::fit::fit(note).size(12.5).color(c.muted).width(Fill);
        let back = (self.tool_narrow() && kind != DialogKind::Hub && !searching).then(|| {
            let hub = Act::Open(DialogKind::Hub).into();
            small_tool("back", "Tüm araçlar", hub, false, c)
        });
        let refresh = refresh.filter(|_| !searching).map(|msg| match msg {
            Some(msg) => small_tool("refresh", "Yenile", msg, false, c),
            None => container(glyph("refresh", c.strong, 15.)).center(26).into(),
        });
        let star = tool.map(|_| hub::star(kind, &self.launch_choices(), c));
        let words = column![title, note].spacing(1).width(Fill);
        let head = row![back, sign, words, refresh, star];
        head_line(head)
    }
    fn tool_foot<'a>(&self, kind: DialogKind, bar: Vec<El<'a>>, c: Ink) -> El<'a> {
        let place = local(kind).then(|| crate::fit::raw(self.tool_place()));
        let place = place.map(|place| place.size(12.5).color(c.muted).width(Fill));
        let place: El<'a> = match place {
            Some(place) => row![glyph("folder", c.muted, 14.), place]
                .spacing(8)
                .align_y(Center)
                .width(Fill)
                .into(),
            None => space::horizontal().into(),
        };
        let close = press("Kapat", Look::Raised, Some(extra::Act::Leave.into()));
        let bar = Row::with_children(bar).push(close).spacing(8);
        row![place, bar.align_y(Center)]
            .spacing(16)
            .align_y(Center)
            .height(FOOT)
            .padding([0, 16])
            .into()
    }
    /// The project that the tools work in, and its computer.
    fn tool_place(&self) -> String {
        let target = self.automation_project(self.current());
        let dir = std::path::Path::new(&target.dir);
        let name = match target.dir.is_empty() {
            true => crate::lang::say("Proje açık değil").into_owned(),
            false => crate::sidebar::order::folder_name(dir),
        };
        let far = target.space.as_ref().and_then(|s| self.ssh.links.get(s));
        match (&target.space, far) {
            (None, _) => name,
            (Some(_), Some(link)) => format!("{name} · {}", link.profile.name),
            (Some(_), None) => format!("{name} · SSH"),
        }
    }

    fn tool_column(&self, kind: DialogKind, searching: bool, c: Ink) -> El<'_> {
        let choices = self.launch_choices();
        let shown = (!searching).then_some(kind);
        let hidden = |tool: &&Tool| !choices.hidden.iter().any(|key| key == tool.kind.key());
        let of = |tool: &'static Tool, deep: bool| {
            let on = shown == Some(tool.kind);
            let open = Act::Open(tool.kind).into();
            entry(tool.icon, tool.kind.title(), open, on, deep, c)
        };
        let home = Act::Open(DialogKind::Hub).into();
        let home = entry(
            "list",
            "Tüm araçlar",
            home,
            shown == Some(DialogKind::Hub),
            false,
            c,
        );
        let mut list = column![home];
        let pins = pinned(&choices);
        if !pins.is_empty() {
            let title = small("Favoriler", c.muted);
            let title = container(title).padding([0, 10]).center_y(LINE);
            list = list.push(title);
            list = list.extend(pins.iter().map(|tool| of(tool, false)))
        }
        list = list.push(container(line(c)).padding([0, 8]).center_y(LINE / 2.));
        for family in &FAMILIES {
            let mut tools = family.tools.iter().filter(hidden).peekable();
            if tools.peek().is_none() {
                continue;
            }
            let open = self.extra.suite.frame.open.contains(&family.title);
            list = list.push(fold(family, open, c));
            if open {
                list = list.extend(tools.map(|tool| of(tool, true)))
            }
        }
        let list = container(list).padding(Padding::from([10, 8]).right(14));
        let list = scroll(list).width(SIDE).height(Fill);
        more_below(list, COLUMN, 0., c.panel, c)
    }
}

fn upright<'a>(c: Ink) -> El<'a> {
    let edge = container(space()).width(1).height(Fill);
    edge.style(move |_| surface(c.edge, Color::TRANSPARENT, 0.))
        .into()
}
fn head_line<'a>(head: Row<'a, Msg>) -> El<'a> {
    head.spacing(10)
        .align_y(Center)
        .height(62)
        .padding(Padding::from([0., PAD]).right(14.))
        .into()
}
fn part_head<'a>(title: String, back: Msg, c: Ink) -> El<'a> {
    let title = crate::fit::fit(title)
        .size(16.)
        .font(weight(Weight::Semibold))
        .color(c.fg)
        .width(Fill);
    head_line(row![small_tool("back", "Geri", back, false, c), title])
}
/// A line of the column that opens a page. A `deep` one belongs to the family above it.
fn entry<'a>(icon: &str, title: &'static str, msg: Msg, on: bool, deep: bool, c: Ink) -> El<'a> {
    let tone = if on { c.mint } else { c.fg };
    let sign = (!deep).then(|| glyph(icon, if on { c.mint } else { c.muted }, 15.));
    let face = crate::fit::fit(title).size(13.).color(tone).width(Fill);
    let face = row![sign, face].spacing(9).align_y(Center).height(Fill);
    let left = if deep { 34. } else { 10. };
    let face = button(face)
        .width(Fill)
        .height(LINE)
        .padding(Padding::from([0., 8.]).left(left))
        .style(move |theme, status| control(theme, status, on))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
/// The line over the tools of a family.
fn fold<'a>(family: &'static Family, open: bool, c: Ink) -> El<'a> {
    let msg: Msg = Act::Fold(family.title).into();
    let name = crate::fit::fit(family.title)
        .size(13.)
        .font(weight(Weight::Medium))
        .color(c.fg)
        .width(Fill);
    let sign = glyph(if open { "down" } else { "next" }, c.muted, 12.);
    let face = row![glyph(family.icon, c.muted, 15.), name, sign]
        .spacing(9)
        .align_y(Center)
        .height(Fill);
    let face = button(face)
        .width(Fill)
        .height(LINE)
        .padding([0, 10])
        .style(|theme, status| control(theme, status, false))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
