//! Buttons and rows of the menus, and the menus that open over the page.
use crate::{
    app::{App, Msg, Popup},
    fit::fit,
    kit::tip,
    layer::focusable,
    layout::ROW,
    panel::{Act, Tab},
    shortcuts::{Do, spelled},
    theme::{Ink, control, raised, surface},
    view::{El, glyph, icon, line, small},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    widget::{Column, button, column, container, mouse_area, opaque, row, space, stack, tooltip},
};

pub(crate) const MENU_LIST: &str = "popup-actions";

pub fn tool<'a>(name: &str, hint: impl Into<String>, msg: Msg, c: Ink) -> El<'a> {
    toggle(name, hint, msg, false, c)
}
/// Search moves into the chat header when the sidebar is hidden.
pub(crate) fn search_tool<'a>(c: Ink) -> El<'a> {
    tool(
        "search",
        Do::Palette.hint("Ara ve komut çalıştır"),
        Msg::Do(Do::Palette),
        c,
    )
}
/// Height of a row with a sentence below its title.
const TALL: f32 = 48.;
/// An icon button that shows whether its panel is open.
pub fn toggle<'a>(name: &str, hint: impl Into<String>, msg: Msg, on: bool, c: Ink) -> El<'a> {
    let ink = if on { c.fg } else { c.muted };
    let b = button(container(icon(name, ink)).center(34))
        .padding(0)
        .on_press(msg.clone())
        .style(move |t, s| control(t, s, on));
    tip(focusable(b.into(), msg), hint, tooltip::Position::Bottom)
}
/// Side of a small icon button, for a line inside a card.
pub const SMALL: f32 = 26.;
/// `on`: what the button turns on is on.
pub fn small_tool<'a>(name: &str, hint: impl Into<String>, msg: Msg, on: bool, c: Ink) -> El<'a> {
    let ink = if on { c.fg } else { c.muted };
    small_face(name, ink, hint, msg, on)
}
/// The small copy button. Its sign turns into a tick for a moment.
pub fn small_copying<'a>(hint: &'static str, msg: Msg, done: bool, c: Ink) -> El<'a> {
    match done {
        true => small_face("check", c.success, "Kopyalandı", msg, false),
        false => small_tool("copy", hint, msg, false, c),
    }
}
fn small_face<'a>(name: &str, ink: Color, hint: impl Into<String>, msg: Msg, on: bool) -> El<'a> {
    let face = button(container(glyph(name, ink, 15.)).center(SMALL))
        .padding(0)
        .on_press(msg.clone())
        .style(move |t, s| control(t, s, on));
    tip(focusable(face.into(), msg), hint, tooltip::Position::Top)
}
/// The copy button. Its sign turns into a tick for a moment.
pub fn copying<'a>(hint: &'static str, msg: Msg, done: bool, c: Ink) -> El<'a> {
    if !done {
        return tool("copy", hint, msg, c);
    }
    let b = button(container(icon("check", c.success)).center(34))
        .padding(0)
        .on_press(msg.clone())
        .style(|t, s| control(t, s, false));
    tip(
        focusable(b.into(), msg),
        "Kopyalandı",
        tooltip::Position::Bottom,
    )
}
/// A row of a menu that a shortcut reaches as well.
pub fn order<'a>(name: &str, title: impl Into<String>, what: Do, msg: Msg, c: Ink) -> El<'a> {
    let keys = small(spelled(what.combo()), c.muted);
    let body = row![icon(name, c.muted), fit(title).width(Fill), keys]
        .spacing(10)
        .align_y(Center)
        .height(Fill);
    let b = button(body)
        .width(Fill)
        .height(ROW)
        .padding([0, 10])
        .style(|t, s| control(t, s, false))
        .on_press(msg.clone());
    focusable(b.into(), msg)
}
pub fn entry<'a>(name: &str, title: impl Into<String>, msg: Msg, active: bool, c: Ink) -> El<'a> {
    let b = button(
        row![icon(name, c.muted), fit(title).width(Fill)]
            .spacing(10)
            .align_y(Center)
            .height(Fill),
    )
    .width(Fill)
    .height(ROW)
    .padding([0, 10])
    .style(move |t, s| control(t, s, active))
    .on_press(msg.clone());
    focusable(b.into(), msg)
}
/// A row of a menu in its parts: a sign, a title that may have a sentence below
/// it, and what stands at its end. Without a message it cannot be chosen.
pub fn choice<'a>(
    sign: El<'a>,
    title: impl Into<String>,
    about: &str,
    end: Option<El<'a>>,
    msg: Option<Msg>,
    c: Ink,
) -> El<'a> {
    let ink = if msg.is_some() { c.fg } else { c.muted };
    // The sign belongs to the title, not to the sentence below it.
    let head = row![
        container(sign).center_x(18),
        fit(title).color(ink).width(Fill),
        end
    ];
    let about = (!about.is_empty()).then(|| {
        let words = fit(about).size(12.).color(c.muted).width(Fill);
        container(words).padding(Padding::ZERO.left(28))
    });
    let height = if about.is_some() { TALL } else { ROW };
    let body = column![head.spacing(10).align_y(Center), about].spacing(2);
    let face = button(container(body).center_y(Fill))
        .width(Fill)
        .height(height)
        .padding([0, 10])
        .style(|t, s| control(t, s, false))
        .on_press_maybe(msg.clone());
    match msg {
        Some(msg) => focusable(face.into(), msg),
        None => face.into(),
    }
}
pub fn card<'a>(content: impl Into<El<'a>>, width: f32, c: Ink) -> El<'a> {
    opaque(
        container(content)
            .padding(8)
            .width(width)
            .style(move |_| raised(c.layer, c.rim(), 16., true)),
    )
}
impl App {
    pub fn pane_width(&self) -> f32 {
        self.width - self.left_width() - self.right_width() - self.aide_dock().unwrap_or(0.)
    }
    pub fn chat_width(&self) -> f32 {
        let w = self.pane_width();
        let gutter = ((w - 600.) * 0.35).clamp(18., 56.);
        match self.prefs.chat_width {
            3 => (w - 36.).max(1.),
            _ => (w - 2. * gutter).clamp(1., self.prose_width()),
        }
    }
    /// The most that a line of words may take, by the setting for the chat.
    pub(crate) fn prose_width(&self) -> f32 {
        match self.prefs.chat_width {
            0 => 640.,
            2 => 1020.,
            3 => f32::INFINITY,
            _ => 736.,
        }
    }
    pub fn scrim(&self, action: Msg, dim: bool) -> El<'_> {
        let veil = if dim {
            self.ink().veil()
        } else {
            Color::TRANSPARENT
        };
        opaque(
            mouse_area(
                container(space())
                    .width(Fill)
                    .height(Fill)
                    .style(move |_| surface(veil, Color::TRANSPARENT, 0.)),
            )
            .on_press(action),
        )
    }
    pub fn popup_view(&self, c: Ink) -> El<'_> {
        let mut top = crate::header::HEADER_H - 4.;
        let mut left = None;
        let mut items = Column::new().spacing(2);
        let mut width = 260.;
        match self.popup {
            Some(Popup::Palette) => return self.palette_view(c),
            Some(Popup::Editors) => {
                width = crate::open::MENU_W;
                left = Some(self.width - self.right_width() - width - self.tools_width());
                items = self.editor_menu(c)
            }
            // Both open under the end of the bar over the page.
            Some(Popup::Git) => {
                width = crate::git::MENU_W;
                left = Some(self.width - 12. - width);
                items = self.git_menu(c)
            }
            Some(Popup::Review) => {
                width = crate::git::REVIEW_W;
                left = Some(self.width - self.review_end() - width);
                items = self.review_menu(c)
            }
            // This one stands over its button, at the lower edge.
            Some(Popup::Commit) => {
                return stack![self.scrim(Msg::Escape, false), self.commit_menu(c)].into();
            }
            Some(Popup::Change) => {
                return stack![self.scrim(Msg::Escape, false), self.change_menu(c)].into();
            }
            Some(Popup::Bell) => return self.bell_menu(c),
            Some(Popup::SshRuns(id)) => {
                return self.delivery_panel(id, c);
            }
            Some(Popup::SshAccess(id)) => {
                let menu = self.ssh_control_menu(id, c);
                return stack![self.scrim(Msg::Escape, false), menu].into();
            }
            Some(Popup::Chat) => {
                let t = self.current();
                if !t.pending.is_empty()
                    || t.busy && t.ssh.as_ref().is_some_and(|s| !s.lost && s.key != 0)
                {
                    let label = if t.pending.is_empty() {
                        "İzinleri yenile"
                    } else {
                        "İsteği göster"
                    };
                    items = items.push(entry("shield", label, Msg::ReviewRequests(t.id), false, c));
                }
                items = items.push(order(
                    "search",
                    "Bu sohbette ara",
                    Do::Find,
                    crate::find::Ask::Open.into(),
                    c,
                ));
                let list = crate::palette::Level::Own;
                let msg = crate::palette::Move::Open(list, String::new()).into();
                items = items.push(entry("list", crate::walk::TITLE, msg, false, c));
                let msg = crate::export::Act::Save.into();
                items = items.push(entry("file", crate::export::TITLE, msg, false, c));
                if self.current().free() {
                    let list = crate::palette::Level::Carry;
                    let msg = crate::palette::Move::Open(list, String::new()).into();
                    items = items.push(entry("folder", crate::free::CARRY, msg, false, c))
                }
                // The bar has no room for these in a narrow window.
                if self.pane_width() < crate::header::NARROW {
                    if let Some(editor) = self.editor() {
                        let title = format!("{} ile aç", editor.name);
                        let msg = crate::open::Open::Project.into();
                        items = items.push(order("external", title, Do::Open, msg, c))
                    }
                    items = items.push(order("tasks", "Görevler", Do::Tasks, Msg::Tasks, c));
                    for (sign, tab, keys) in [
                        ("aside", Tab::Details, Do::Details),
                        ("diff", Tab::Changes, Do::Changes),
                    ] {
                        let msg = Act::Show(tab).into();
                        items = items.push(order(sign, tab.title(), keys, msg, c))
                    }
                    if self.no_reader().is_none() {
                        let msg = Act::Show(Tab::Files).into();
                        items = items.push(entry("file", Tab::Files.title(), msg, false, c))
                    }
                }
                items = items
                    .push(line(c))
                    .push(self.row_menu(self.this_chat(), true, c));
            }
            Some(Popup::Tabs) => {
                width = crate::panel::head::MENU_W;
                left = Some(self.width - 8. - width);
                items = self.tabs_menu(c)
            }
            Some(Popup::Row(tab, row, y)) => {
                left = Some(self.list_width() - 54.);
                top = y as f32;
                items = self.row_menu(crate::sidebar::act::Which { tab, row }, false, c);
            }
            Some(Popup::Far(y)) => {
                left = Some(self.list_width() - 54.);
                top = y as f32;
                items = self.far_menu(c);
            }
            Some(Popup::Message(i)) => {
                let menu = self.message_menu(i, self.popup_at, c);
                return stack![self.scrim(Msg::Escape, false), menu].into();
            }
            Some(Popup::Waiting(id)) => {
                let menu = self.waiting_menu(id, self.popup_at, c);
                return stack![self.scrim(Msg::Escape, false), menu].into();
            }
            None => {
                let menu = self.places_menu(c).unwrap_or_else(|| self.project_menu(c));
                return stack![self.scrim(Msg::Escape, false), menu].into();
            }
        }
        let x = left.unwrap_or(self.width - self.right_width() - width - 18.);
        let list = crate::kit::scroll(items)
            .id(MENU_LIST)
            .height(iced::Length::Shrink);
        let items = container(list).max_height((self.height - top - 24.).max(ROW));
        let panel =
            container(self.arrives(card(items, width, c), -10., crate::motion::Veil::card(c)))
                .padding(Padding {
                    top,
                    left: x,
                    ..Default::default()
                });
        stack![self.scrim(Msg::Escape, false), panel].into()
    }
}
