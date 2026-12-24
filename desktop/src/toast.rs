//! One short message over the page: what just happened, and a way to undo it.
//! A new one replaces the old one, and it leaves by itself.
use crate::lang::text;
use crate::{
    app::{App, Msg},
    layer::focusable,
    theme::{Ink, raised, weight},
    view::{El, glyph, icon},
};
use iced::{
    Alignment::Center,
    Length::{Fill, Shrink},
    Padding, Task,
    font::Weight,
    widget::{button, container, mouse_area, row},
};
use std::time::{Duration, Instant};

/// An undo needs reading and reaching; errors need more reading, and a chat that
/// waits needs a decision.
const SHOWN: Duration = Duration::from_secs(6);
const SHOWN_LONG: Duration = Duration::from_secs(10);
const WIDTH: f32 = 460.;
/// Below this height a dialog reaches up to where the words stand.
const LOW: f32 = 700.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Done,
    Error,
    /// Another chat waits for the user.
    Waiting,
    /// Something runs out.
    Low,
    /// Goes on, and stays until it is over.
    Working,
}
#[derive(Clone, Debug)]
pub struct Toast {
    text: String,
    kind: Kind,
    action: Option<(&'static str, Box<Msg>)>,
    until: Option<Instant>,
}
impl Toast {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            kind: Kind::Done,
            action: None,
            until: None,
        }
    }
    pub fn error(text: impl Into<String>) -> Self {
        Self {
            kind: Kind::Error,
            ..Self::new(text)
        }
    }
    pub fn waiting(text: impl Into<String>) -> Self {
        Self {
            kind: Kind::Waiting,
            ..Self::new(text)
        }
    }
    pub fn low(text: impl Into<String>) -> Self {
        Self {
            kind: Kind::Low,
            ..Self::new(text)
        }
    }
    pub fn working(text: impl Into<String>) -> Self {
        Self {
            kind: Kind::Working,
            ..Self::new(text)
        }
    }
    /// Nothing is lost when another one takes its place.
    pub fn passing(&self) -> bool {
        matches!(self.kind, Kind::Waiting | Kind::Low) || self.action.is_none()
    }
    #[cfg(test)]
    pub fn words(&self) -> String {
        self.text.to_string()
    }
    pub fn action(mut self, name: &'static str, msg: Msg) -> Self {
        self.action = Some((name, Box::new(msg)));
        self
    }
    /// What its button does, for pictures.
    #[cfg(feature = "visual-test")]
    pub fn pressed(self) -> Option<Msg> {
        self.action.map(|(_, msg)| *msg)
    }
    /// Counts from now again. `None` keeps it while the pointer rests on it.
    fn rest(&mut self, held: bool) {
        let shown = match self.kind {
            Kind::Done => SHOWN,
            Kind::Error | Kind::Waiting | Kind::Low | Kind::Working => SHOWN_LONG,
        };
        self.until = (!held && self.kind != Kind::Working).then(|| Instant::now() + shown)
    }
    fn over(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| now >= until)
    }
}
/// What was copied a moment ago: its button shows a tick instead of telling it
/// in words somewhere else.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Copied {
    /// A message of a chat.
    Message(u64, usize),
    /// A code block of a message.
    Code(u64, usize, usize),
    /// The plan in a message of a chat.
    Plan(u64, usize),
    /// The output of the job in the tasks panel.
    Output,
}
/// How long the tick stays.
const TICK: Duration = Duration::from_millis(1200);

impl App {
    pub(crate) fn mark_copied(&mut self, what: Copied) {
        self.copied = Some((what, Instant::now() + TICK))
    }
    pub(crate) fn just_copied(&self, what: Copied) -> bool {
        self.copied.is_some_and(|(copied, _)| copied == what)
    }
    pub(crate) fn toast(&mut self, mut toast: Toast) -> Task<Msg> {
        toast.rest(false);
        self.toast = Some(toast);
        Task::none()
    }
    pub(crate) fn hold_toast(&mut self, held: bool) {
        if let Some(t) = &mut self.toast {
            t.rest(held)
        }
    }
    pub(crate) fn expire_toast(&mut self, now: Instant) {
        if self.toast.as_ref().is_some_and(|t| t.over(now)) {
            self.toast = None
        }
        self.copied = self.copied.filter(|(_, until)| now < *until)
    }
    pub(crate) fn toast_view(&self, c: Ink) -> Option<El<'_>> {
        let t = self.toast.as_ref()?;
        let sign = match t.kind {
            Kind::Done => glyph("check", c.success, 16.),
            Kind::Error => glyph("warn", c.red, 16.),
            Kind::Waiting => glyph("shield", c.gold, 16.),
            Kind::Low => glyph("bars", c.gold, 16.),
            Kind::Working => glyph("pull", c.muted, 16.),
        };
        // Words for more than one line leave room for the buttons.
        let line = if t.action.is_some() { 34 } else { 52 };
        let long = t.text.chars().count() > line;
        // A small file is here before anybody can read how far it is.
        let part = self.fetch_part().filter(|_| t.kind == Kind::Working);
        let words = match part.filter(|part| *part > 0) {
            Some(part) => format!("{} %{part}", t.text),
            None => t.text.clone(),
        };
        let mut body = row![
            sign,
            text(words)
                .size(13)
                .color(c.fg)
                .width(if long { Fill } else { Shrink })
                .wrapping(text::Wrapping::WordOrGlyph)
        ]
        .spacing(10)
        .align_y(Center)
        .padding(Padding::ZERO.left(14));
        if let Some((name, msg)) = &t.action {
            let face = button(text(*name).size(13).font(weight(Weight::Semibold)))
                .padding([6, 10])
                .style(|theme, status| crate::theme::control(theme, status, false))
                .on_press((**msg).clone());
            body = body.push(focusable(face.into(), (**msg).clone()))
        }
        let close = button(container(icon("close", c.muted)).center(28))
            .padding(0)
            .style(|theme, status| crate::theme::control(theme, status, false))
            .on_press(Msg::Seen);
        body = body.push(focusable(close.into(), Msg::Seen));
        let card = container(body)
            .padding([5, 5])
            .max_width(WIDTH)
            .style(move |_| raised(c.layer, c.line(), 10., true));
        let card = mouse_area(card)
            .on_enter(Msg::HoldToast(true))
            .on_exit(Msg::HoldToast(false));
        let place = self.toast_place();
        let card = self.arrives(card, -8.);
        Some(container(card).center_x(Fill).padding(place).into())
    }
    /// Below the header, in the middle of what the list leaves free. A panel that has
    /// the whole page and a dialog in a low window begin right there, so it stands
    /// above their title then.
    fn toast_place(&self) -> Padding {
        let dialog = self.sheet() || self.current().approval.is_some();
        // The sheet of a sub-agent takes all of the height, with buttons in its first line.
        let tall = self.current().aides.open.is_some();
        let above = self.tasks_whole() || self.panel_whole() || dialog && self.height < LOW || tall;
        let list = match self.list_over() {
            true => self.prefs.left,
            false => self.left_width(),
        };
        Padding::ZERO
            .top(if above { 7 } else { 58 })
            .left(list.min(self.width / 2.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Window;

    #[test]
    fn a_message_does_not_cover_the_title_of_what_stands_in_front() {
        let mut a = App::new().0;
        a.tab().chat.cwd = std::env::temp_dir();
        a.left = false;
        let _ = a.toast(Toast::new("Kopyalandı."));
        let over = |a: &App| Window::new().spot(a, "Kopyalandı.").expect("in view");
        let _ = a.update(Msg::Size(iced::Size::new(760., 520.)));
        assert!(over(&a).y > crate::header::HEADER_H, "below the header");
        let _ = a.update(crate::side::Act::Open(None).into());
        let title = Window::new().spot(&a, "Yan soru").expect("the dialog");
        assert!(over(&a).y + over(&a).height < title.y);
        let _ = a.update(crate::side::Act::Leave.into());
        // The list lies over the page here, and the words stand beside it.
        let free = over(&a).x;
        a.left = true;
        assert!((over(&a).x - free - a.prefs.left / 2.).abs() < 1.);
        a.left = false;
        (a.tasks, a.big) = (true, true);
        let field = Window::new().spot(&a, "Çalıştır").expect("the panel");
        assert!(over(&a).y + over(&a).height < field.y);
    }
    #[test]
    fn a_message_leaves_by_itself_but_not_under_the_pointer() {
        let mut t = Toast::new("Sohbet arşivlendi.");
        t.rest(false);
        let now = Instant::now();
        assert!(!t.over(now));
        assert!(t.over(now + SHOWN + Duration::from_secs(1)));
        t.rest(true);
        assert!(!t.over(now + Duration::from_secs(3600)));
        let mut e = Toast::error("Klasör bulunamadı.");
        e.rest(false);
        assert!(!e.over(now + SHOWN + Duration::from_secs(1)));
    }
    #[test]
    fn long_words_leave_room_for_the_button() {
        let (mut a, _) = App::new();
        for (words, name) in [
            ("Sohbet arşivlendi.", "Geri al"),
            (
                "Son oturumdan saklananlar okunamadı. Dosya silinmedi, kenara ayrıldı.",
                "Klasörü göster",
            ),
        ] {
            let _ = a.toast(Toast::new(words).action(name, Msg::Seen));
            let at = crate::testing::Window::new().spot(&a, name).unwrap();
            assert!(at.height < 20., "{name} stands in two lines: {at:?}");
        }
    }
}
