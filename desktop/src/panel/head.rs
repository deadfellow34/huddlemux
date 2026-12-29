//! The head of the panel. The tabs that everybody needs stand there with their names, as many
//! as there is room for. All others have a menu, each with its sign and its name, and the
//! cross at the end is always there.
use super::{Act, ROOMY, Tab};
use crate::{
    app::{App, Msg, Popup},
    fit,
    header::HEADER_H,
    kit::tip,
    lang::text,
    layer::focusable,
    navigation::{entry, toggle, tool},
    shortcuts::Do,
    theme::{Ink, control, face, surface, weight},
    view::{El, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, container, row, space, tooltip},
};

/// So many tabs stand in the head with their names: the first ones of the order.
const NAMED: usize = 3;
/// Room at each side of a name, between two of them, and a button with a sign.
const SIDE: f32 = 8.;
const APART: f32 = 2.;
const SIGN: f32 = 34.;
/// Before the first tab and behind the cross.
const EDGES: [f32; 2] = [6., 8.];
const SIZE: f32 = 13.;
pub(crate) const MENU_W: f32 = 230.;

impl Tab {
    /// In the menu, beside its name.
    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::Details => "info",
            Self::Changes => "diff",
            Self::Files => "file",
            Self::Pair => "aside",
            Self::Console => "shell",
            Self::Team => "person",
            Self::Preview => "globe",
        }
    }
}
impl App {
    /// The tabs that can be opened now, in the order that the layout gives them. The first
    /// ones have a name in the head, and so has the open one. What has no room there stands in
    /// the menu.
    pub(super) fn head_tabs(&self, width: f32) -> (Vec<Tab>, Vec<Tab>) {
        let order = self.panel_tools();
        let on = self.panel_tab();
        let here = |tab: &Tab| self.has_tab(*tab) && self.names_tab(*tab);
        let mut named: Vec<Tab> = order[..NAMED].iter().copied().filter(here).collect();
        if !named.contains(&on) {
            named.push(on)
        }
        let all: Vec<Tab> = order.into_iter().filter(here).collect();
        // The menu and the cross, the whole page, and the way to the list of chats.
        let list = self.panel_whole() && self.left_width() == 0.;
        let signs = 2 + u8::from(on.wide()) + u8::from(list);
        let signs = f32::from(signs);
        let room = width - EDGES[0] - EDGES[1] - signs * (SIGN + APART);
        let wide = |tab: &Tab| self.tab_width(*tab, width >= ROOMY) + APART;
        while named.iter().map(wide).sum::<f32>() > room {
            let Some(last) = named.iter().rposition(|tab| *tab != on) else {
                break;
            };
            named.remove(last);
        }
        let rest = all.into_iter().filter(|tab| !named.contains(tab)).collect();
        (named, rest)
    }
    fn tab_count(&self, tab: Tab, roomy: bool) -> Option<String> {
        let count = match tab {
            Tab::Changes if roomy => self.changes_known(),
            _ => 0,
        };
        (count > 0).then(|| count.min(999).to_string())
    }
    fn tab_width(&self, tab: Tab, roomy: bool) -> f32 {
        let words = fit::measure(tab.title(), SIZE, weight(Weight::Semibold));
        let count = self.tab_count(tab, roomy);
        let count = count.map_or(0., |n| 7. + 12. + fit::measure(&n, 12., face()));
        words + count + 2. * SIDE
    }
    pub(super) fn panel_head(&self, width: f32, whole: bool, c: Ink) -> El<'_> {
        let mut bar = row![].spacing(APART).align_y(Center).height(HEADER_H);
        if whole && self.left_width() == 0. {
            let hint = Do::Sidebar.hint("Sohbetleri göster");
            bar = bar.push(tool("panel", hint, Msg::ToggleLeft, c))
        }
        let (named, rest) = self.head_tabs(width);
        for tab in named {
            bar = bar.push(self.tab_button(tab, width >= ROOMY, c))
        }
        bar = bar.push(space().width(Fill));
        if !rest.is_empty() {
            let open = self.popup == Some(Popup::Tabs);
            let msg = Msg::Popup((!open).then_some(Popup::Tabs));
            bar = bar.push(toggle("more", "Öbür bölümler", msg, open, c))
        }
        if self.panel_tab().wide() {
            let (sign, hint) = match whole {
                true => ("shrink", "Sohbetin yanına al (Esc)"),
                false => ("expand", "Bütün sayfaya aç"),
            };
            bar = bar.push(tool(sign, hint, Act::Whole.into(), c))
        }
        let close = self.panel_tab().hint("Paneli kapat");
        let bar = bar.push(tool("close", close, Msg::ToggleRight, c));
        container(bar)
            .padding(Padding::ZERO.left(EDGES[0]).right(EDGES[1]))
            .into()
    }
    fn tab_button(&self, tab: Tab, roomy: bool, c: Ink) -> El<'_> {
        let on = self.panel_tab() == tab;
        let words = text(tab.title())
            .size(SIZE)
            .font(weight(if on { Weight::Semibold } else { Weight::Medium }))
            .color(if on { c.fg } else { c.muted })
            .wrapping(text::Wrapping::None);
        let count = self.tab_count(tab, roomy).map(|count| {
            container(small(count, c.muted))
                .padding([0, 6])
                .style(move |_| surface(c.active, Color::TRANSPARENT, 7.))
        });
        let msg = Msg::from(Act::Show(tab));
        let face = button(row![words, count].spacing(7).align_y(Center).height(Fill))
            .height(30)
            .padding([0., SIDE])
            .style(move |t, s| control(t, s, on))
            .on_press(msg.clone());
        let hint = tab.hint(tab.title());
        tip(focusable(face.into(), msg), hint, tooltip::Position::Bottom)
    }
    /// The tabs that have no name in the head.
    pub(crate) fn tabs_menu(&self, c: Ink) -> Column<'_, Msg> {
        let (_, rest) = self.head_tabs(self.panel_room());
        let on = self.panel_tab();
        let rows = rest.into_iter().map(|tab| {
            let msg = Act::Show(tab).into();
            entry(tab.icon(), tab.title(), msg, tab == on, c)
        });
        Column::with_children(rows).spacing(2)
    }
}
