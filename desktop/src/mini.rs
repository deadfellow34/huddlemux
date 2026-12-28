//! The small window: it stays over all others and shows only what runs. It is the window of
//! Ortak itself, which gets its size and its place back afterwards. A window that is
//! connected over SSH shows the work of that computer.
use crate::lang::text;
use crate::{
    app::{App, Msg, Tab},
    extra, fit,
    kit::lamp,
    navigation::tool,
    shortcuts::Do,
    theme::{Ink, weight},
    view::{El, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Point, Size, Task, Vector,
    font::Weight,
    widget::{Column, button, column, container, row},
    window,
};

pub(crate) const TITLE: &str = "Küçük pencere, hep üstte";
const WIDTH: f32 = 340.;
const HEAD: f32 = 44.;
const ROW: f32 = 52.;
const NONE: f32 = 56.;
const FOOT: f32 = 10.;
/// More rows are scrolled.
const ROWS: usize = 6;

pub struct Mini {
    /// What the window was before.
    size: Size,
    maximized: bool,
    place: Option<Point>,
    height: f32,
}
#[derive(Clone, Copy, Debug)]
pub enum Act {
    /// Small, or large again.
    Turn,
    /// The window as it is now: whether it fills the screen, and where it stands.
    Seen(bool, Option<Point>),
    /// Large again, with this chat.
    Open(u64),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Mini(act).into()
    }
}
fn state(t: &Tab, c: Ink) -> Option<(String, Color)> {
    Some(match () {
        _ if t.waiting() => ("Senden yanıt bekliyor".into(), c.gold),
        _ if t.busy => {
            let secs = t.start.map_or(0, |start| start.elapsed().as_secs());
            let took = (secs > 0).then(|| format!(" · {}", time::duration(secs as i64)));
            (format!("Çalışıyor{}", took.unwrap_or_default()), c.mint)
        }
        _ if t.runs_there() => ("Terminalde çalışıyor".into(), c.mint),
        _ if t.unread => ("Hata oldu".into(), c.red),
        _ if t.fresh => ("Yanıt hazır".into(), c.success),
        _ => return None,
    })
}

impl App {
    pub(crate) fn is_mini(&self) -> bool {
        self.extra.mini.is_some()
    }
    /// Keys that would reach the page behind the small window, where nobody sees what they
    /// do: Escape would turn down a request, and a digit would choose an answer.
    pub(crate) fn mini_keeps(&self, msg: &Msg) -> bool {
        let page = match msg {
            Msg::Shortcut(m) => !matches!(**m, Msg::Do(Do::Mini)),
            msg => matches!(msg, Msg::TypeOn(_) | Msg::Navigate(_) | Msg::MenuEnter),
        };
        page && self.is_mini()
    }
    fn mini_rows(&self) -> impl Iterator<Item = &Tab> {
        let c = self.ink();
        self.tabs.iter().filter(move |t| state(t, c).is_some())
    }
    fn mini_height(&self) -> f32 {
        let rows = self.mini_rows().count().min(ROWS);
        HEAD + FOOT + if rows == 0 { NONE } else { rows as f32 * ROW }
    }
    pub(crate) fn mini_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Turn if self.is_mini() => self.mini_ends(),
            Act::Turn => {
                self.close_popup();
                window::oldest().and_then(|id| {
                    window::is_maximized(id).then(move |maximized| {
                        window::position(id).map(move |place| Act::Seen(maximized, place).into())
                    })
                })
            }
            Act::Seen(..) if self.is_mini() => Task::none(),
            Act::Seen(maximized, place) => {
                let now = self.window_size();
                let size = match maximized {
                    true => self.keep.own_size(),
                    false => now,
                };
                let height = self.mini_height();
                self.extra.mini = Some(Mini {
                    size,
                    maximized,
                    place,
                    height,
                });
                window::oldest().and_then(move |id| {
                    // Into the corner where its buttons are.
                    let place = place.map(|at| at + Vector::new((now.width - WIDTH).max(0.), 0.));
                    let place = place.map_or_else(Task::none, |at| window::move_to(id, at));
                    let normal = match maximized {
                        true => window::maximize(id, false),
                        false => Task::none(),
                    };
                    normal
                        .chain(window::set_min_size(id, Some(Size::new(240., 90.))))
                        .chain(window::resize(id, Size::new(WIDTH, height)))
                        .chain(place)
                        .chain(window::set_level(id, window::Level::AlwaysOnTop))
                })
            }
            Act::Open(tab) => {
                let large = self.mini_ends();
                Task::batch([large, self.update(Msg::Focus(tab))])
            }
        }
    }
    /// The window as it was before.
    pub(crate) fn mini_ends(&mut self) -> Task<Msg> {
        let Some(old) = self.extra.mini.take() else {
            return Task::none();
        };
        let least = Some(crate::preferences::minimum_size(self.prefs.zoomed()));
        window::oldest().and_then(move |id| {
            let place = old.place.filter(|_| !old.maximized);
            let place = place.map_or_else(Task::none, |at| window::move_to(id, at));
            let fills = match old.maximized {
                true => window::maximize(id, true),
                false => Task::none(),
            };
            window::set_level(id, window::Level::Normal)
                .chain(window::resize(id, old.size))
                .chain(window::set_min_size(id, least))
                .chain(place)
                .chain(fills)
        })
    }
    /// After every step: a question needs the whole window, and the small one is as high as
    /// its rows.
    pub(crate) fn mini_follows(&mut self) -> Task<Msg> {
        if !self.is_mini() {
            return Task::none();
        }
        if self.asks_stop() {
            return self.mini_ends();
        }
        let height = self.mini_height();
        let Some(mini) = self.extra.mini.as_mut().filter(|m| m.height != height) else {
            return Task::none();
        };
        mini.height = height;
        window::oldest().and_then(move |id| window::resize(id, Size::new(WIDTH, height)))
    }
    pub(crate) fn mini_page(&self, c: Ink) -> El<'_> {
        let place = self.far_place().map(|(_, _, name)| format!(" · {name}"));
        let title = format!("Süren işler{}", place.unwrap_or_default());
        let title = text(title)
            .size(13.5)
            .font(weight(Weight::Semibold))
            .color(c.fg);
        let title = container(title).center_y(Fill).width(Fill);
        let head = row![
            self.dragged(title),
            tool("expand", "Pencereyi büyüt", Msg::Do(Do::Mini), c)
        ];
        let rows = self.mini_rows().filter_map(|t| {
            let (words, tone) = state(t, c)?;
            let name = match t.title.trim() {
                "" => "Yeni sohbet",
                name => name,
            };
            let words = column![
                fit::own(name.to_owned()).size(13.5).color(c.fg).width(Fill),
                small(words, c.muted)
            ];
            let face = row![lamp(tone), words.spacing(2)]
                .spacing(10)
                .align_y(Center)
                .height(Fill);
            let face = button(face)
                .width(Fill)
                .height(ROW)
                .padding([4, 8])
                .style(|theme, status| crate::theme::control(theme, status, false))
                .on_press(Act::Open(t.id).into());
            Some(El::from(face))
        });
        let rows: Vec<_> = rows.collect();
        let body: El<'_> = match rows.is_empty() {
            true => container(small("Süren iş yok.", c.muted))
                .padding([12, 8])
                .into(),
            false => crate::kit::scroll(Column::with_children(rows))
                .height(Fill)
                .into(),
        };
        let head = container(head.align_y(Center).height(HEAD)).padding([0, 8]);
        container(column![head, body])
            .padding([0, 6])
            .width(Fill)
            .height(Fill)
            .style(move |_| crate::theme::surface(c.bg, Color::TRANSPARENT, 0.))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Window;

    #[test]
    fn the_small_window_has_only_what_runs_and_opens_it() {
        for far in [false, true] {
            let mut a = App::new().0;
            if far {
                a.ssh_saved();
                a.far("Ofis", std::env::temp_dir())
            }
            a.tab().title = "Faturayı düzelt".into();
            let (width, open) = (a.width, a.current().id);
            let _ = a.update(Act::Seen(false, None).into());
            let sees =
                |a: &App, words: &str| Window::new().texts(a).iter().any(|t| t.contains(words));
            assert!(sees(&a, "Süren iş yok.") && !sees(&a, "Faturayı düzelt"));
            let low = a.extra.mini.as_ref().unwrap().height;
            a.tab().busy = true;
            let _ = a.update(Msg::Minute);
            assert!(sees(&a, "Faturayı düzelt") && sees(&a, "Çalışıyor"));
            assert_eq!(sees(&a, "Süren işler · Ofis"), far);
            // The page behind it keeps its size, and no key reaches it.
            let _ = a.update(Msg::Size(Size::new(WIDTH, low)));
            let _ = a.update(Msg::Do(Do::Settings));
            assert!(a.width == width && !a.sheet());
            let _ = a.update(Act::Open(open).into());
            assert!(!a.is_mini() && a.current().id == open)
        }
    }
    #[test]
    fn no_key_answers_a_request_behind_the_small_window() {
        use crate::worker::{Handle, Request};
        let mut a = App::new().0;
        let id = a.current().id;
        a.tab().worker = Some(Handle::idle().0);
        a.tab().busy = true;
        let request = Request::new(id, 0, 4, "Bash".into(), r#"{"command":"ls"}"#.into());
        a.tab().pending.push(request);
        let _ = a.update(Msg::Minute);
        a.tab().reply.rest();
        let _ = a.update(Act::Seen(false, None).into());
        let key = |msg: Msg| Msg::Shortcut(Box::new(msg));
        let _ = a.update(key(Msg::Escape));
        let _ = a.update(Msg::Mild(Box::new(key(Msg::Escape))));
        let _ = a.update(key(Msg::Do(Do::Allow)));
        assert!(a.is_mini() && a.current().pending.len() == 1);
        // A letter begins no message there either, and a digit chooses no answer.
        let _ = a.update(Msg::TypeOn("1".into()));
        assert!(a.current().draft.is_empty());
        // The same keys bring the whole window back, and there Escape says no.
        let _ = a.update(key(Msg::Do(Do::Mini)));
        a.tab().reply.rest();
        let _ = a.update(key(Msg::Escape));
        assert!(!a.is_mini() && a.current().pending.is_empty());
    }
    #[test]
    fn an_answer_that_nobody_sees_stays_in_the_small_window() {
        let mut a = App::new().0;
        a.focused = true;
        let _ = a.update(Act::Seen(false, None).into());
        a.tab().fresh = true;
        let _ = a.update(Msg::Minute);
        assert!(Window::new().texts(&a).iter().any(|t| t == "Yanıt hazır"));
        let _ = a.update(Act::Turn.into());
        assert!(!a.current().fresh);
    }
}
