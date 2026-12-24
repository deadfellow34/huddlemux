//! The table of shortcuts. The keys of a command can be changed there.
use super::body_width;
use crate::lang::text;
use crate::{
    app::App,
    kit::{group, keys, tip},
    navigation::small_tool,
    shortcuts::{Change, Do, GROUPS, Shortcut, spelled},
    theme::{Ink, control, surface},
    view::{El, small},
};
use iced::{
    Alignment::Center,
    Length::{Fill, FillPortion},
    Size,
    widget::{Column, button, column, container, row, tooltip},
};

/// Below this the two columns stand under each other.
const BESIDE: f32 = 700.;
/// Around the keys that can be pressed; the others stand on the same line.
const AROUND: [u16; 2] = [2, 5];

impl App {
    pub(super) fn key_table(&self, c: Ink) -> El<'_> {
        let [write, chats, window] = &GROUPS;
        let card = |(title, list): &(&'static str, &'static [Shortcut])| {
            let rows = list.iter().fold(Column::new(), |rows, one| {
                rows.push(container(self.key_row(one, c)).padding([3, 0]))
            });
            group(title, [Some(rows.into())], c)
        };
        let left = column![card(write), card(chats)].spacing(22);
        let table: El<'_> = if body_width(Size::new(self.width, self.height)) < BESIDE {
            left.push(card(window)).into()
        } else {
            row![
                left.width(FillPortion(1)),
                container(card(window)).width(FillPortion(1))
            ]
            .spacing(18)
            .into()
        };
        let words = "Değiştirmek için tuşların üstüne bas. Çerçevesiz yazılanlar sabittir.";
        column![small(words, c.muted), table].spacing(16).into()
    }
    fn key_row(&self, one: &'static Shortcut, c: Ink) -> El<'_> {
        let (title, combo) = self.prefs.taught(one);
        let waits = self.awaiting().filter(|row| one.what == Some(row.what));
        let below = waits.map(|row| match &row.no {
            Some(why) => small(why.as_str(), c.red),
            None => small("Esc’e basarsan aynı kalır.", c.muted),
        });
        let title = column![text(title).size(13).color(c.fg), below].spacing(2);
        let end = match one.what {
            Some(what) => self.key_face(what, waits.is_some(), c),
            // As high as keys with a frame.
            None => container(small(spelled(combo), c.muted))
                .padding([AROUND[0] + 1, AROUND[1]])
                .into(),
        };
        row![title.width(Fill), end]
            .spacing(12)
            .align_y(Center)
            .into()
    }
    /// The keys of a command as a button. It stays the same one while it waits, so that
    /// it keeps the focus.
    fn key_face(&self, what: Do, waits: bool, c: Ink) -> El<'_> {
        let own = self.prefs.keys.changed(what) && !waits;
        let back = own.then(|| {
            let hint = format!("Varsayılana dön ({})", spelled(what.usual()));
            small_tool("undo", hint, Change::Back(what).into(), false, c)
        });
        let (face, hint) = match waits {
            true => {
                let words = container(small("Yeni tuşlara bas", c.fg)).padding([1, 7]);
                let words = words.style(move |_| surface(c.mint.scale_alpha(0.12), c.mint, 5.));
                (words.into(), "Tuşları birlikte bas")
            }
            false => (keys(self.prefs.keys.combo(what), c), "Tuşları değiştir"),
        };
        let ask = crate::app::Msg::from(Change::Ask(what));
        let face = button(face)
            .padding(AROUND)
            .style(|t, s| control(t, s, false))
            .on_press(ask.clone());
        let face = crate::layer::focusable(face.into(), ask);
        row![back, tip(face, hint, tooltip::Position::Top)]
            .spacing(2)
            .align_y(Center)
            .into()
    }
}
