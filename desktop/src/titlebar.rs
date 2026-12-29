//! The bar on top of the window, in the colours of the page: the list, the way back to the
//! last chats, the menus and the buttons of the window. On Windows it stands in place of the
//! bar of the system; elsewhere the window keeps the one it has.
use crate::lang::text;
use crate::{
    app::{App, Msg},
    beside::find,
    extra,
    fit::fit,
    keep::Event as Keep,
    kit::tip,
    layer::{background, focusable},
    navigation::{SMALL, card, small_tool},
    palette::{End, Go, Item, Move, Sign},
    shortcuts::{Do, spelled},
    theme::{Ink, control, surface},
    view::{El, cut, glyph, line, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Rectangle, Size, Task,
    mouse::Interaction,
    widget::{Column, button, column, container, mouse_area, opaque, row, space, stack, tooltip},
    window::{self, Direction},
};
#[cfg(test)]
mod tests;

/// Its height with the line under it.
const HIGH: f32 = 36.;
/// A button of the window, as wide as those of the system.
const WIDE: f32 = 46.;
/// The strip at the edges of the window that changes its size, and its corners.
const EDGE: f32 = 5.;
const CORNER: f32 = 12.;
/// The red of the system behind the cross.
const CROSS: Color = Color::from_rgb8(0xc4, 0x2b, 0x1c);
const MENU_W: f32 = 360.;
const ROW: f32 = 32.;
/// Chats that the way back knows.
const KEPT: usize = 50;

/// Whether the window of this system leaves its bar to Huddlemux.
pub(crate) fn wanted() -> bool {
    #[cfg(feature = "visual-test")]
    return std::env::var_os("HUDDLEMUX_BAR").is_some() || std::env::var_os("ORTAK_BAR").is_some();
    #[cfg(not(feature = "visual-test"))]
    cfg!(windows)
}
/// The least size of a window whose page needs this much.
pub(crate) fn least(page: Size) -> Size {
    let bar = if wanted() { HIGH } else { 0. };
    Size::new(page.width, page.height + bar)
}

/// What a menu has: the names of commands, in groups.
type Groups = &'static [&'static [&'static str]];
const MENUS: [(&str, Groups); 4] = [
    (
        "Dosya",
        &[
            &["Yeni sohbet", "Projede yeni sohbet…"],
            &[
                "Klasör aç…",
                "Projeden dosya aç",
                "Proje klasörünü göster",
                crate::terminal::HERE,
            ],
            &["Bilgisayar değiştir…", crate::export::TITLE],
            &["Ayarlar"],
            &["Pencereyi tepsiye gönder", "Huddlemux’tan çık"],
        ],
    ),
    (
        "Düzenle",
        &[
            &["Bu sohbette ara", "Tüm sohbetlerde ara…"],
            &[
                "Son yanıtı kopyala",
                "Seçili yazıyı mesaja alıntıla",
                "Son mesajı düzenle ve yeniden gönder",
                "Kayıtlı istemler",
            ],
            &["Yeniden adlandır", "Sohbeti arşivle"],
        ],
    ),
    (
        "Görünüm",
        &[
            &[
                "Sohbet listesini aç veya kapat",
                "Ayrıntıları aç veya kapat",
                "Görevleri aç veya kapat",
                crate::console::ORDER,
            ],
            &[
                "Git değişiklikleri",
                crate::board::TITLE,
                crate::suite::HUB_TITLE,
            ],
            &[
                "Mesaj yazısını büyüt",
                "Mesaj yazısını küçült",
                "Mesaj yazısını sıfırla",
            ],
            &["Tema değiştir…", crate::mini::TITLE],
        ],
    ),
    (
        "Yardım",
        &[
            &[crate::suite::guide::TITLE, "Yenilikler"],
            &["Komutlar", "Klavye kısayolları"],
            &["Pencere düzeni", "Yarım kalanlar", "Sürüm ve bağlantı"],
            &["Bağlantılar", "Kullanım"],
            &["Hakkında"],
        ],
    ),
];

#[derive(Default)]
pub struct Bar {
    /// This window has it.
    pub on: bool,
    open: Option<usize>,
    /// Where the name of the open menu ends, so that the menu stands below it.
    at: Option<Rectangle>,
    /// The window fills the screen.
    full: bool,
    trail: Trail,
}
/// The chats in the order they were open, and the one of them that is.
#[derive(Default)]
struct Trail {
    seen: Vec<u64>,
    at: usize,
}
impl Trail {
    fn sees(&mut self, chat: u64) {
        if self.seen.get(self.at) == Some(&chat) {
            return;
        }
        self.seen.truncate(self.at + 1);
        self.seen.push(chat);
        let old = self.seen.len().saturating_sub(KEPT);
        self.seen.drain(..old);
        self.at = self.seen.len() - 1
    }
    /// The place of the next chat this way that is still there.
    fn next(&self, back: bool, there: impl Fn(u64) -> bool) -> Option<usize> {
        let here = self.seen.get(self.at);
        let fits = |i: &usize| Some(&self.seen[*i]) != here && there(self.seen[*i]);
        match back {
            true => (0..self.at).rev().find(fits),
            false => (self.at + 1..self.seen.len()).find(fits),
        }
    }
}
#[derive(Clone, Debug)]
pub enum Act {
    /// Opens a menu, or closes the open one.
    Open(usize),
    /// The pointer came over the name of a menu while one is open.
    Over(usize),
    At(Option<Rectangle>),
    Shut,
    /// Closes the menu and does this.
    Run(Box<Msg>),
    /// The chat that was open before, or the one after it.
    Go(bool),
    Drag,
    Resize(Direction),
    /// Fills the screen, or gives the size back.
    Fill,
    Filled(bool),
    Least,
    /// The menu of the system.
    System,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Bar(act).into()
    }
}
fn name(n: usize) -> iced::advanced::widget::Id {
    const NAMES: [&str; 4] = ["bar-file", "bar-edit", "bar-view", "bar-help"];
    iced::advanced::widget::Id::new(NAMES[n])
}
fn with(act: fn(window::Id) -> Task<Msg>) -> Task<Msg> {
    window::oldest().and_then(act)
}

impl App {
    /// The part of the window that belongs to the bar. The page begins below it.
    pub(crate) fn bar_height(&self) -> f32 {
        if self.extra.bar.on { HIGH } else { 0. }
    }
    pub(crate) fn window_size(&self) -> Size {
        Size::new(self.width, self.height + self.bar_height())
    }
    /// A part of the window as the page sees it.
    pub(crate) fn in_page(&self, part: Rectangle) -> Rectangle {
        Rectangle {
            y: part.y - self.bar_height(),
            ..part
        }
    }
    /// Something in front keeps the page as it is, so the menus rest.
    fn bar_rests(&self) -> bool {
        let t = self.current();
        let asks = t.approval.is_some() && t.pending.is_empty();
        self.arriving() || self.settings_open() || self.sheet() || asks || self.asks_stop()
    }
    /// The chat that was open before this one, or after it.
    fn on_trail(&self, back: bool) -> Option<usize> {
        let there = |id| self.tabs.iter().any(|t| t.id == id);
        self.extra.bar.trail.next(back, there)
    }
    /// After every step.
    pub(crate) fn trail_follows(&mut self) {
        let here = self.current().id;
        self.extra.bar.trail.sees(here)
    }
    /// False when no menu was open.
    pub(crate) fn bar_shuts(&mut self) -> bool {
        self.extra.bar.open.take().is_some()
    }
    #[cfg(test)]
    fn bar_open(&self) -> bool {
        self.extra.bar.open.is_some()
    }
    /// Asks whether the window fills the screen now.
    pub(crate) fn bar_looks(&self) -> Task<Msg> {
        match self.extra.bar.on {
            true => with(|id| window::is_maximized(id).map(|on| Act::Filled(on).into())),
            false => Task::none(),
        }
    }
    pub(crate) fn bar_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open(_) | Act::Over(_) if self.bar_rests() => {}
            Act::Open(n) if self.extra.bar.open == Some(n) => {
                self.bar_shuts();
            }
            Act::Over(n) if self.extra.bar.open.is_none_or(|open| open == n) => {}
            Act::Open(n) | Act::Over(n) => {
                self.close_popup();
                (self.menu, self.projects) = (None, false);
                (self.extra.bar.open, self.extra.bar.at) = (Some(n), None);
                return find(name(n)).map(|at| Act::At(at).into());
            }
            Act::At(at) => self.extra.bar.at = at,
            Act::Shut => {
                self.bar_shuts();
                return crate::app::focus();
            }
            Act::Run(msg) => {
                self.bar_shuts();
                return self.update(*msg);
            }
            Act::Go(_) if self.bar_rests() || self.is_mini() => {}
            Act::Go(back) => {
                if let Some(at) = self.on_trail(back) {
                    self.bar_shuts();
                    self.extra.bar.trail.at = at;
                    return self.update(Msg::Focus(self.extra.bar.trail.seen[at]));
                }
            }
            Act::Drag => {
                self.bar_shuts();
                return with(window::drag);
            }
            Act::Resize(way) => {
                return window::oldest().and_then(move |id| window::drag_resize(id, way));
            }
            Act::Fill => return with(window::toggle_maximize),
            Act::Filled(on) => self.extra.bar.full = on,
            Act::Least => return with(|id| window::minimize(id, true)),
            Act::System => {
                self.bar_shuts();
                return with(window::show_system_menu);
            }
        }
        Task::none()
    }

    /// The page with the bar over it.
    pub(crate) fn barred<'a>(&'a self, page: El<'a>, c: Ink) -> El<'a> {
        let bar = &self.extra.bar;
        if !bar.on {
            return page;
        }
        let open = bar.open;
        let below = stack![background(page, open.is_some(), false)];
        let below = below.push(open.map(|n| self.bar_menu(n, c)));
        let whole = column![self.bar_line(c), below];
        stack![whole].push((!bar.full).then(edges)).into()
    }
    /// The small window has no bar. Its own head moves it.
    pub(crate) fn dragged<'a>(&self, head: impl Into<El<'a>>) -> El<'a> {
        match self.extra.bar.on {
            true => mouse_area(head).on_press(Act::Drag.into()).into(),
            false => head.into(),
        }
    }
    fn bar_line(&self, c: Ink) -> El<'_> {
        let rests = self.bar_rests();
        let mut left = row![].spacing(2).align_y(Center);
        if !self.arriving() {
            let hint = Do::Sidebar.hint("Sohbet listesi");
            let list = match rests {
                true => still("panel", c),
                false => small_tool(
                    "panel",
                    hint,
                    Act::Run(Msg::ToggleLeft.into()).into(),
                    false,
                    c,
                ),
            };
            left = left.push(list);
            for (back, sign, hint) in [
                (true, "back", "Önceki açık sohbete dön"),
                (false, "next", "Sonraki sohbete geç"),
            ] {
                let there = !rests && self.on_trail(back).is_some();
                left = left.push(match there {
                    true => small_tool(sign, hint, Act::Go(back).into(), false, c),
                    false => still(sign, c),
                })
            }
            left = left.push(space().width(4));
            for n in 0..MENUS.len() {
                left = left.push(self.bar_name(n, rests, c))
            }
        }
        let place = self.there().map(|there| {
            let name = crate::fit::raw(cut(&there.name, 40)).size(12.5);
            row![glyph("server", c.muted, 13.), name.color(c.muted)]
                .spacing(6)
                .align_y(Center)
        });
        let grip = mouse_area(container(place).center(Fill))
            .on_press(Act::Drag.into())
            .on_double_click(Act::Fill.into())
            .on_right_press(Act::System.into());
        let full = self.extra.bar.full;
        let (sign, hint) = match full {
            true => ("windows", "Önceki boyut"),
            false => ("square", "Ekranı kapla"),
        };
        let bell = match rests {
            true => still("bell", c),
            false => self.bell(SMALL, c),
        };
        let right = row![
            container(bell)
                .center_y(HIGH - 1.)
                .padding(Padding::ZERO.right(6)),
            self.bar_button(
                "minus",
                "Simge durumuna küçült",
                Act::Least.into(),
                false,
                c
            ),
            self.bar_button(sign, hint, Act::Fill.into(), false, c),
            self.bar_button("close", "Kapat", Keep::Cross.into(), true, c),
        ];
        let bar = row![container(left).padding(Padding::ZERO.left(8)), grip, right];
        let bar = container(bar.align_y(Center).height(HIGH - 1.))
            .width(Fill)
            .style(move |_| surface(c.panel, Color::TRANSPARENT, 0.).color(c.fg));
        column![bar, line(c)].into()
    }
    fn bar_name(&self, n: usize, rests: bool, c: Ink) -> El<'_> {
        let open = self.extra.bar.open == Some(n);
        let ink = if rests { c.strong } else { c.fg };
        let words = text(MENUS[n].0).size(13).color(ink);
        let face = button(container(words).center_y(SMALL))
            .padding([0, 9])
            .on_press_maybe((!rests).then(|| Act::Open(n).into()))
            .style(move |t, s| control(t, s, open));
        let face = mouse_area(face).on_enter(Act::Over(n).into());
        container(face).id(name(n)).into()
    }
    fn bar_button(&self, sign: &str, hint: &'static str, msg: Msg, cross: bool, c: Ink) -> El<'_> {
        let ink = if self.focused { c.fg } else { c.muted };
        let face = button(container(glyph(sign, ink, 13.)).center(Fill))
            .width(WIDE)
            .height(HIGH - 1.)
            .padding(0)
            .on_press(msg)
            .style(move |_, status| {
                let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let fill = match (hot, cross) {
                    (false, _) => Color::TRANSPARENT,
                    (_, true) => CROSS,
                    _ => c.active,
                };
                button::Style {
                    background: Some(fill.into()),
                    ..Default::default()
                }
            });
        tip(face, hint, tooltip::Position::Bottom)
    }
    /// The open menu, below its name.
    fn bar_menu(&self, n: usize, c: Ink) -> El<'_> {
        let away = opaque(mouse_area(space().width(Fill).height(Fill)).on_press(Act::Shut.into()));
        let Some(at) = self.extra.bar.at else {
            return away;
        };
        let all = self.bar_items();
        let mut rows = Column::new().spacing(2);
        for (i, group) in MENUS[n].1.iter().enumerate() {
            if i > 0 {
                rows = rows.push(container(line(c)).padding([4, 8]))
            }
            let found = |title: &&str| all.iter().find(|item| item.title == **title);
            rows = group
                .iter()
                .filter_map(found)
                .fold(rows, |rows, item| rows.push(menu_row(item, c)))
        }
        let rows = crate::kit::scroll(rows);
        let room = container(card(rows, MENU_W, c)).max_height((self.height - 16.).max(80.));
        let left = at.x.min(self.width - MENU_W - 8.).max(8.);
        let menu = container(room).padding(Padding::ZERO.left(left).top(2));
        stack![away, menu].into()
    }
}
/// A button that does nothing now.
fn still<'a>(sign: &str, c: Ink) -> El<'a> {
    container(glyph(sign, c.strong, 15.)).center(SMALL).into()
}
/// A command in a menu. One that cannot be given now is quiet and says why.
fn menu_row<'a>(item: &Item, c: Ink) -> El<'a> {
    let sign = match item.sign {
        Sign::Icon(name) => name,
        _ => "dot",
    };
    let (msg, why) = match &item.go {
        Go::Say(msg) | Go::Stay(msg) => (Some(msg.clone()), None),
        Go::Into(level) | Go::With(level) => {
            let msg = Move::Open(*level, String::new()).into();
            (Some(Box::new(msg)), None)
        }
        Go::Not(why) => (None, Some(*why)),
    };
    let msg = msg.map(|msg| Msg::from(Act::Run(msg)));
    let ink = if msg.is_some() { c.fg } else { c.strong };
    let keys = match (&item.end, why) {
        (_, Some(why)) => Some(small(why, c.strong)),
        (End::Keys(keys), _) => Some(small(spelled(keys), c.muted)),
        _ => None,
    };
    let row = row![
        glyph(sign, if msg.is_some() { c.muted } else { c.strong }, 15.),
        fit(item.title.clone()).size(13.5).color(ink).width(Fill),
        keys
    ];
    let row = row.spacing(10).align_y(Center).height(Fill);
    let face = button(row)
        .width(Fill)
        .height(ROW)
        .padding([0, 10])
        .style(|t, s| control(t, s, false))
        .on_press_maybe(msg.clone());
    match msg {
        Some(msg) => focusable(face.into(), msg),
        None => face.into(),
    }
}
/// Thin strips that change the size of the window, over everything else.
fn edges<'a>() -> El<'a> {
    let part = |wide, high, way, shape| {
        let strip = container(space()).width(wide).height(high);
        mouse_area(strip)
            .on_press(Act::Resize(way).into())
            .interaction(shape)
    };
    let (along, up) = (
        Interaction::ResizingHorizontally,
        Interaction::ResizingVertically,
    );
    let (down, rise) = (
        Interaction::ResizingDiagonallyDown,
        Interaction::ResizingDiagonallyUp,
    );
    let (thin, end) = (iced::Length::Fixed(EDGE), iced::Length::Fixed(CORNER));
    column![
        row![
            part(end, thin, Direction::NorthWest, down),
            part(Fill, thin, Direction::North, up),
            part(end, thin, Direction::NorthEast, rise),
        ],
        row![
            part(thin, Fill, Direction::West, along),
            space().width(Fill).height(Fill),
            part(thin, Fill, Direction::East, along),
        ]
        .height(Fill),
        row![
            part(end, thin, Direction::SouthWest, rise),
            part(Fill, thin, Direction::South, up),
            part(end, thin, Direction::SouthEast, down),
        ],
    ]
    .into()
}
