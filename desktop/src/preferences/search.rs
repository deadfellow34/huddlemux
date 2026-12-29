//! Search in the settings. The rows say themselves what they are (rows.rs), so the list is
//! made from the pages and no new one can be missed. The field stands over the list of the
//! pages, and what it finds takes the place of the page.
use super::{Goal, Leaf, PAGES, PREFERENCES, SCROLL_GAP, pane, title};
use crate::{
    app::{App, Msg},
    extra,
    kit::{empty, field, searching},
    layer::focusable,
    navigation::tool,
    seek::Query,
    theme::{Ink, control, weight},
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Subscription, Task,
    font::Weight,
    keyboard::{self, Key, key::Named},
    widget::{Column, button, column, container, operation, row, scrollable::AbsoluteOffset},
};
#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
mod words;
pub(super) use words::of as other_words;

const FIELD: &str = "settings-search";
const NAME: &str = "Ayarlarda ara";
/// More than these help nobody.
const MOST: usize = 30;
/// Height of a row that was found, with the gap below it.
const ROW: f32 = 56.;
const GAP: f32 = 2.;

/// A page or a row of one, and the names it is found by.
struct Entry {
    page: &'static Leaf,
    title: String,
    words: String,
    names: Vec<(String, f32)>,
}
#[derive(Default)]
pub struct Sought {
    text: String,
    /// Everything there is. It is read when the search begins.
    all: Vec<Entry>,
    /// Places in it, the best first.
    hits: Vec<usize>,
    at: usize,
}
#[derive(Clone, Debug)]
pub enum Act {
    /// The keys for a search were pressed.
    Open,
    Typed(String),
    Step(bool),
    Enter,
    Go(usize),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Sought(act).into()
    }
}
impl Sought {
    pub(crate) fn on(&self) -> bool {
        !self.text.trim().is_empty()
    }
    /// Whether there was something to leave.
    pub(crate) fn leave(&mut self) -> bool {
        !std::mem::take(self).text.is_empty()
    }
    fn find(&mut self) {
        let query = Query::new(&self.text);
        let rate = |guess: bool| {
            let one = |(at, entry): (usize, &Entry)| {
                let names = entry.names.iter().map(|(name, n)| (&**name, *n));
                let names: Vec<_> = names.collect();
                let part = match guess {
                    true => query.guess(&names),
                    false => query.score(&names),
                };
                Some((part?, at))
            };
            let mut hits: Vec<_> = self.all.iter().enumerate().filter_map(one).collect();
            hits.sort_by(|a, b| b.0.total_cmp(&a.0));
            hits
        };
        let mut hits = rate(false);
        if hits.is_empty() {
            hits = rate(true)
        }
        self.hits = hits.into_iter().take(MOST).map(|(_, at)| at).collect();
        self.at = 0
    }
}
/// The arrows go through what was found, while the field keeps the keyboard.
pub(crate) fn keys() -> Subscription<Msg> {
    iced::event::listen_with(|event, _, _| match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(key @ (Named::ArrowDown | Named::ArrowUp)),
            ..
        }) => Some(Act::Step(key == Named::ArrowDown).into()),
        _ => None,
    })
}

impl App {
    /// The pages themselves and every row on them.
    fn sought_entries(&self) -> Vec<Entry> {
        let page = |page: &'static Leaf| Entry {
            page,
            title: page.title.into(),
            words: String::new(),
            names: page.names(),
        };
        let row = |row: super::Row| Entry {
            page: row.page,
            names: row.names(),
            title: row.title,
            words: row.words,
        };
        let rows = self.setting_rows().into_iter().map(row);
        PAGES.iter().map(page).chain(rows).collect()
    }
    /// The field takes what is typed: nothing else on the page waits for a key.
    fn sought_free(&self) -> bool {
        self.settings_open()
            && self.rekey.is_none()
            && self.extra.card.is_none()
            && self.popup.is_none()
            && !self.sheet()
    }
    /// Letters that no field took lead into the search.
    pub(crate) fn sought_typed(&mut self, text: &str) -> Option<Task<Msg>> {
        let letters = !text.chars().any(char::is_control);
        let begins = self.extra.sought.on() || !text.trim().is_empty();
        if !self.sought_free() || !letters || !begins {
            return None;
        }
        let text = format!("{}{text}", self.extra.sought.text);
        let task = self.sought_act(Act::Typed(text));
        Some(Task::batch([task, to_field(false)]))
    }
    pub(crate) fn sought_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open if self.sought_free() => {
                // In a narrow window the field stands on the page of its own.
                self.settings_index |= self.width < super::NARROW;
                return to_field(true);
            }
            Act::Open => {}
            Act::Typed(text) => {
                if !self.extra.sought.on() {
                    self.extra.sought.all = self.sought_entries()
                }
                self.settings_index |= self.width < super::NARROW;
                let own = &mut self.extra.sought;
                own.text = text;
                own.find();
                return to(0.);
            }
            Act::Step(down) => {
                let own = &mut self.extra.sought;
                let last = own.hits.len().saturating_sub(1);
                own.at = match down {
                    true => (own.at + 1).min(last),
                    false => own.at.saturating_sub(1),
                };
                // Some rows above it stay in view.
                return to((own.at as f32 - 3.).max(0.) * (ROW + GAP));
            }
            Act::Enter => return self.sought_act(Act::Go(self.extra.sought.at)),
            Act::Go(at) => {
                let own = &self.extra.sought;
                let Some(entry) = own.hits.get(at).and_then(|at| own.all.get(*at)) else {
                    return Task::none();
                };
                let msg = match entry.page.tab.filter(|_| !entry.whole()) {
                    Some(tab) => Msg::Setting(Goal {
                        tab,
                        title: entry.title.clone(),
                    }),
                    None => entry.page.open(),
                };
                self.extra.sought.leave();
                return self.update(msg);
            }
        }
        Task::none()
    }
    pub(super) fn sought_field(&self, c: Ink) -> El<'_> {
        let line = field(NAME, &self.extra.sought.text)
            .id(FIELD)
            .on_input(|text| Act::Typed(text).into())
            .on_submit(Act::Enter.into());
        searching(line, c)
    }
    /// What was found, in place of a page.
    pub(super) fn sought_page(&self, c: Ink) -> El<'_> {
        let head = row![title(NAME, c), self.sought_close(c)]
            .align_y(Center)
            .spacing(4);
        let body = column![head, self.sought_list(c)].spacing(14);
        container(body)
            .padding(iced::Padding::from([16., super::INSET]).bottom(0))
            .height(Fill)
            .width(Fill)
            .into()
    }
    fn sought_close(&self, c: Ink) -> El<'_> {
        tool("close", "Ayarları kapat", Msg::SettingsDone, c)
    }
    pub(super) fn sought_list(&self, c: Ink) -> El<'_> {
        let own = &self.extra.sought;
        if own.hits.is_empty() {
            let more = "Başka bir sözcük dene. Ayarın ne yaptığını da yazabilirsin.";
            return empty("search", "Böyle bir ayar yok", more, None, c);
        }
        let one = |(n, at): (usize, &usize)| found(&own.all[*at], n, n == own.at, c);
        let list = own.hits.iter().enumerate().map(one);
        let list = Column::with_children(list).spacing(GAP);
        pane(list.padding(iced::Padding::ZERO.bottom(super::INSET)))
            .id(PREFERENCES)
            .into()
    }
}
impl Entry {
    /// It is a page, no row of one.
    fn whole(&self) -> bool {
        self.words.is_empty() && self.title == self.page.title
    }
}
fn to(y: f32) -> Task<Msg> {
    let to = AbsoluteOffset { x: 0., y };
    operation::scroll_to(PREFERENCES, to)
}
fn to_field(all: bool) -> Task<Msg> {
    let caret = match all {
        true => operation::select_all(FIELD),
        false => operation::move_cursor_to_end(FIELD),
    };
    Task::batch([operation::focus(FIELD), caret])
}
/// One that was found: what it is called, what it does and where it stands.
fn found<'a>(entry: &'a Entry, n: usize, chosen: bool, c: Ink) -> El<'a> {
    let name = crate::fit::fit(entry.title.as_str()).size(14.).color(c.fg);
    let name = name.font(weight(Weight::Medium)).width(Fill);
    let words = match entry.whole() {
        true => "Sayfayı aç",
        // The line has room for its beginning.
        false => entry.words.lines().next().unwrap_or_default(),
    };
    let words = crate::fit::fit(words).size(12.).color(c.muted).width(Fill);
    let place = (!entry.whole()).then(|| small(entry.page.title, c.muted));
    let line = row![
        glyph(entry.page.sign, c.muted, 16.),
        column![name, words].spacing(2).width(Fill),
        place
    ];
    let msg: Msg = Act::Go(n).into();
    let face = button(line.spacing(12).align_y(Center).height(Fill))
        .width(Fill)
        .height(ROW)
        .padding([0, 12])
        .style(move |theme, status| control(theme, status, chosen))
        .on_press(msg.clone());
    let face = focusable(face.into(), msg);
    container(face)
        .padding(iced::Padding::ZERO.right(SCROLL_GAP))
        .into()
}

#[cfg(test)]
mod tests;
