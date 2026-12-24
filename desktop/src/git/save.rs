//! The box in which the chosen files become a commit: its message, the branch
//! it goes to, and one button that says everything it will do.
use super::{Call, Repo, branch_name, run::What, view::switch};
use crate::lang::text;
use crate::{
    app::{App, Msg, Popup},
    fit::{fit, measure},
    kit::{bare_field, scroll_beside, tick, tip},
    layer::focusable,
    navigation::{card, choice, tool},
    theme::{Ink, surface, weight},
    view::{El, glyph, icon, line, small},
};
use huddlemux_core::{git::status::Head, model::clean};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::{Fill, Shrink},
    Padding, Size,
    font::Weight,
    keyboard::{Key, key::Named},
    widget::{button, column, container, row, space, text_editor, tooltip},
};

pub(super) const MESSAGE: &str = "git-message";
/// The field for the name of a new branch.
pub const BRANCH: &str = "git-branch";
/// A commit needs a short first line: lists cut it here.
const SUBJECT: usize = 72;
/// Height of the button, and of what is around it: the edge of the card, and
/// the room between the card and the page.
const BUTTON: f32 = 34.;
const EDGE: f32 = 8.;
const AROUND: f32 = 10.;
/// What the form needs below its fields: a gap, the button and the edges.
const FOOT: f32 = 78.;
/// The arrow at the end of the button, and the room beside its words.
const ARROW: f32 = 32.;
const BESIDE: f32 = 12.;
/// Width of the menu that the arrow opens.
const MENU: f32 = 280.;

impl Repo {
    /// Sending comes after the commit. That needs a place to send it to.
    pub(super) fn sends(&self) -> bool {
        self.send && self.tied()
    }
    /// The repository is tied to a remote one.
    pub(super) fn tied(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.remote.is_some())
    }
}

/// What the button does, or what it still waits for. The second one is for a
/// button that is too narrow for the name of the branch.
fn deed(repo: &Repo) -> (String, &'static str) {
    if repo
        .run
        .as_ref()
        .is_some_and(|run| run.what == What::Commit)
    {
        return ("Commit ediliyor…".into(), "");
    }
    if let Some(why) = repo.hindrance() {
        return (why.into(), "");
    }
    if repo.amend.is_some() {
        return repo.mending();
    }
    let on = repo.status.as_ref().and_then(|s| s.branch()).map(clean);
    let new = repo.branch.as_deref().map(|name| clean(&branch_name(name)));
    match (new, on, repo.sends()) {
        (Some(name), _, false) => (
            format!("{name} dalını aç ve commit et"),
            "Yeni dalda commit et",
        ),
        (Some(name), _, true) => (
            format!("{name} dalını aç, commit et ve gönder"),
            "Yeni dalda commit et ve gönder",
        ),
        (None, Some(name), false) => (format!("{name} dalına commit et"), "Commit et"),
        (None, Some(name), true) => (
            format!("{name} dalına commit et ve gönder"),
            "Commit et ve gönder",
        ),
        (None, None, _) => ("Dal olmadan commit et".into(), "Commit et"),
    }
}

impl App {
    /// `room` is what the page leaves to it.
    pub(super) fn commit_box<'a>(&'a self, repo: &'a Repo, room: Size, c: Ink) -> El<'a> {
        let busy = repo.run.is_some();
        let ready = repo.hindrance().is_none();
        let mut message = text_editor(&repo.message)
            .id(MESSAGE)
            .placeholder(crate::lang::say("Commit mesajı"))
            .key_binding(move |event| {
                let focused = matches!(event.status, text_editor::Status::Focused { .. });
                if focused && event.key == Key::Named(Named::Enter) && event.modifiers.command() {
                    return ready.then(|| text_editor::Binding::Custom(Call::Save.into()));
                }
                text_editor::Binding::from_key_press(event)
            })
            .size(13.5)
            .line_height(1.45)
            .height(Shrink)
            .min_height(44)
            .max_height((self.height * 0.24).max(60.))
            .wrapping(text::Wrapping::WordOrGlyph)
            .padding([2, 4])
            .style(move |_, _| text_editor::Style {
                background: Color::TRANSPARENT.into(),
                border: Border::default(),
                placeholder: c.muted,
                value: c.fg,
                selection: c.mint.scale_alpha(0.24),
            });
        if !busy {
            message = message.on_action(|a| Call::Edit(a).into())
        }
        let note = |words: String, tone| {
            let words = small(words, tone);
            container(words).padding(Padding::ZERO.left(4))
        };
        let first = repo.message.line(0).map_or(0, |l| l.text.chars().count());
        let long = (first > SUBJECT).then(|| {
            let words = format!(
                "İlk satır {first} karakter, listelerde {SUBJECT} karakterden sonrası kesilir."
            );
            note(words, c.muted)
        });
        let folder = self.git_folder();
        let agent = folder.is_some_and(|dir| self.at_work(&dir)).then(|| {
            let words = "Bir yanıt sürüyor, dosyalar hâlâ değişebilir.";
            note(words.into(), c.gold)
        });
        let field = repo.branch.as_ref().map(|name| {
            let field = bare_field("adı", name)
                .id(BRANCH)
                .size(13)
                .padding([6, 2])
                .on_input(|s| Call::Name(s).into())
                .on_submit(Call::Save.into());
            let row = row![
                glyph("branch", c.muted, 14.),
                small("Yeni dal", c.muted),
                field,
                tool("close", "Yeni dal açma", Call::Aside(false).into(), c)
            ];
            container(row.spacing(6).align_y(Center))
                .padding(Padding::ZERO.left(9))
                .style(move |_| surface(c.sunken, c.edge, 7.))
        });
        let mends = repo.amend.is_some();
        let desk = (!mends).then(|| self.suggestion(repo, room.height, c));
        let mends = mends.then(|| super::amend::mend_note(c));
        let above = column![mends, message, long, desk, agent, field];
        // In a low window this part scrolls, so that the button stays whole.
        let above = container(scroll_beside(above.spacing(8), 2.));
        let above = above.max_height((room.height - FOOT).max(0.));
        let words = room.width - 2. * (AROUND + EDGE + BESIDE) - ARROW - 1.;
        let body = column![above, self.commit_button(repo, words, c)].spacing(8);
        let card = container(body)
            .padding(EDGE)
            .width(Fill)
            .style(move |_| surface(c.layer, c.edge, 12.));
        container(card).padding(AROUND).into()
    }
    /// One button that says what it will do, and an arrow with the choices
    /// for it. `room` is the width that its words have.
    fn commit_button<'a>(&'a self, repo: &'a Repo, room: f32, c: Ink) -> El<'a> {
        let ready = repo.hindrance().is_none();
        let msg = ready.then(|| Msg::from(Call::Save));
        // Both halves look alike, so they read as one button.
        let ink = if ready { c.bg } else { c.muted };
        let font = weight(Weight::Medium);
        let (whole, brief) = deed(repo);
        let narrow = !brief.is_empty() && measure(&whole, 13., font) > room;
        let title = fit(if narrow { brief } else { &whole })
            .size(13.)
            .font(font)
            .color(ink)
            .width(Shrink);
        let style = move |radius: iced::border::Radius| {
            move |_: &iced::Theme, status: button::Status| {
                let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                let fill = match (ready, hot) {
                    (true, true) => c.send.scale_alpha(0.86),
                    (true, false) => c.send,
                    (false, true) => c.strong,
                    (false, false) => c.active,
                };
                button::Style {
                    background: Some(fill.into()),
                    border: Border::default().rounded(radius),
                    ..Default::default()
                }
            }
        };
        let main = button(container(title).center_x(Fill).center_y(Fill))
            .width(Fill)
            .height(BUTTON)
            .padding([0., BESIDE])
            .style(style(iced::border::left(8)))
            .on_press_maybe(msg.clone());
        // A button that waits says for what. There is nothing to add.
        let main: El = match msg {
            Some(msg) => {
                let keys = crate::shortcuts::spelled("Mod Enter");
                let some = match repo.splits.is_empty() {
                    true => "",
                    false => ", bazılarından yalnızca seçili bloklar",
                };
                let count = format!("Seçili {} dosya{some} ({keys})", repo.chosen().count());
                let hint = match narrow {
                    true => format!("{whole}\n{count}"),
                    false => count,
                };
                tip(focusable(main.into(), msg), hint, tooltip::Position::Top)
            }
            None => main.into(),
        };
        let open = self.popup == Some(Popup::Commit);
        let more = Msg::Popup(Some(Popup::Commit));
        let sign = if open { "down" } else { "rise" };
        let free = repo.run.is_none();
        let split = button(container(glyph(sign, ink, 13.)).center(Fill))
            .width(ARROW)
            .height(BUTTON)
            .padding(0)
            .style(style(iced::border::right(8)))
            .on_press_maybe(free.then(|| more.clone()));
        let split = tip(
            focusable(split.into(), more),
            "Hangi dala, sonra ne olacak",
            tooltip::Position::Top,
        );
        row![main, split].spacing(1).into()
    }
    /// The menu over the arrow. It holds choices only: the button does the
    /// work, and says so.
    pub(crate) fn commit_menu(&self, c: Ink) -> El<'_> {
        let repo = self.repo();
        let Some((repo, status)) = repo.and_then(|r| Some((r, r.status.as_deref()?))) else {
            return space().into();
        };
        let here = match &status.head {
            Head::Branch(name) | Head::Unborn(name) => clean(name),
            Head::Detached(id) => format!("Dal olmadan ({id})"),
        };
        let fresh = repo.branch.is_some();
        let place = |name, title: String, new: bool| {
            let on = (fresh == new).then(|| glyph("check", c.fg, 15.));
            let msg = Msg::from(Call::Aside(new));
            choice(icon(name, c.muted), title, "", on, Some(msg), c)
        };
        let then = "Commit’ten sonra gönder";
        let send = if repo.tied() {
            switch(then, repo.send, Call::Onward.into(), c)
        } else {
            let tied = "Uzak depo bağlı değil.";
            choice(tick(None, true, c), then, tied, None, None, c)
        };
        let list = column![
            place("branch", here, false),
            place("plus", "Yeni dal…".into(), true),
            line(c),
            super::amend::mend_row(repo, c),
            switch(
                super::before::SWITCH,
                self.prefs.checks,
                super::before::Act::Always.into(),
                c
            ),
            send
        ];
        // Its right edge is that of the arrow.
        let (left, page) = (self.left_width(), self.width - self.left_width());
        let list_width = match self.git_wide() {
            true => super::view::list_width(page),
            false => page,
        };
        let end = left + list_width - AROUND - EDGE;
        let around = Padding::ZERO
            .left((end - MENU).max(EDGE))
            .bottom(AROUND + EDGE + BUTTON + 6.);
        container(card(list.spacing(2), MENU, c))
            .width(Fill)
            .align_bottom(Fill)
            .padding(around)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor::Content;

    #[test]
    fn the_button_says_all_of_what_it_will_do() {
        let mut r = Repo::of(&["a.txt"]);
        assert_eq!(deed(&r).0, "Önce bir mesaj yaz");
        r.message = Content::with_text("Düzelt");
        assert_eq!(deed(&r).0, "main dalına commit et");
        // There is no place to send it to.
        r.send = true;
        assert_eq!(deed(&r).0, "main dalına commit et");
        let mut status = (**r.status.as_ref().unwrap()).clone();
        status.remote = Some("origin".into());
        r.status = Some(std::sync::Arc::new(status));
        assert_eq!(deed(&r).0, "main dalına commit et ve gönder");
        r.branch = Some(String::new());
        assert_eq!(deed(&r).0, "Yeni dalın adını yaz");
        r.branch = Some("yeni iş".into());
        assert_eq!(deed(&r).0, "yeni-iş dalını aç, commit et ve gönder");
        assert_eq!(deed(&r).1, "Yeni dalda commit et ve gönder");
        r.tick_all();
        assert_eq!(deed(&r).0, "En az bir dosya seç");
    }
}
