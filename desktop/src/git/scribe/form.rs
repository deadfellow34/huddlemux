//! What the form for a commit shows of it: below the field a quiet button, or who writes, and
//! above that what came of it.
use super::{Draft, Pen, Work};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    fit::fit,
    git::{Call, Repo},
    kit::{Look, ink, mark, mark_in, notice, press, scroll, tip},
    layer::focusable,
    theme::{Ink, control, surface, weight},
    view::{El, glyph, short_name, small, to_name},
};
use huddlemux_core::{connection::Connection, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, column, container, row, tooltip::Position::Top},
};

/// Height of the row with the buttons, so that nothing moves when the work begins or ends.
const BAR: f32 = 31.;
/// What a form with a suggestion needs besides its text and the remarks about it.
const REST: f32 = 235.;
/// Height of a remark with the gap before it.
const REMARK: f32 = 20.5;
/// The same for a failure in one line.
const FAILURE: f32 = 45.;
/// Two lines of a suggestion are always in view.
const LEAST: f32 = 38.;

impl App {
    /// None when there is nobody to ask and nothing to tell. `room` is the height that the
    /// whole form can take.
    pub(in crate::git) fn suggestion<'a>(
        &'a self,
        repo: &'a Repo,
        room: f32,
        c: Ink,
    ) -> Option<El<'a>> {
        let desk = &repo.desk;
        let failure = desk.failure.as_deref();
        let failure = failure.map(|words| notice("warn", c.red, words, c));
        let rest = REST + if failure.is_some() { FAILURE } else { 0. };
        let draft = desk.draft.as_ref().map(|draft| {
            let stale = repo.stale(draft);
            let words = remarks(draft, stale, c);
            match draft.before {
                // Below the text of the field.
                Some(_) => words.map(|w| w.padding(Padding::ZERO.left(4)).into()),
                None => {
                    // As long as there is room, the rest of the form stays in view.
                    let more = u8::from(stale) + u8::from(!draft.note.is_empty());
                    let rest = rest + f32::from(more) * REMARK;
                    let most = (room - rest).min(self.height * 0.2).max(LEAST);
                    Some(offer(draft, words, repo, most, c))
                }
            }
        });
        let bar = match &desk.work {
            Some(work) => Some(writing(work, c)),
            None => idle(self.writer(), repo, c),
        };
        let draft = draft.flatten();
        let any = failure.is_some() || draft.is_some() || bar.is_some();
        any.then(|| column![failure, draft, bar].spacing(8).into())
    }
}

/// A button that leaves the one for the commit alone in the front.
fn quiet<'a>(sign: &'static str, title: &'a str, hint: String, msg: Option<Pen>, c: Ink) -> El<'a> {
    signed(glyph(sign, c.muted, 14.), title.into(), hint, msg, c)
}
fn signed<'a>(sign: El<'a>, title: String, hint: String, msg: Option<Pen>, c: Ink) -> El<'a> {
    let msg = msg.map(|pen| Msg::from(Call::Pen(pen)));
    let tone = if msg.is_some() { c.fg } else { c.muted };
    let title = text(title)
        .size(13)
        .font(weight(Weight::Medium))
        .color(tone)
        .wrapping(text::Wrapping::None);
    let face = row![sign, title].spacing(7);
    let face = button(face.align_y(Center).height(Fill))
        .height(BAR)
        .padding([0, 8])
        .style(|t, s| control(t, s, false))
        .on_press_maybe(msg.clone());
    let face = match msg {
        Some(msg) => focusable(face.into(), msg),
        None => face.into(),
    };
    tip(face, hint, Top)
}
/// What a press sends, and to whom.
fn sends(by: Connection) -> String {
    let who = to_name(by);
    format!("Seçili farklar {who} gönderilir.\nDalın adı ve son commit başlıkları da gider.")
}
/// A press that puts another text into the field, and its hint. While Git works the text stays
/// what it is, because a commit takes it along.
fn changes(repo: &Repo, pen: Pen, does: &'static str) -> (Option<Pen>, &'static str) {
    match repo.blocked() {
        Some(why) if repo.run.is_some() => (None, why),
        _ => (Some(pen), does),
    }
}
fn idle<'a>(by: Option<Connection>, repo: &Repo, c: Ink) -> Option<El<'a>> {
    let write = by.map(|by| {
        let why = repo.blocked();
        let ask = why.is_none().then_some(Pen::Write);
        let hint = why.map_or_else(|| sends(by), Into::into);
        // Whose words they will be stands on the button.
        let title = format!("{} yazsın", short_name(by));
        let sign = mark(by.provider(), 14., c);
        signed(sign, title, hint, ask, c)
    });
    let before = repo.desk.draft.as_ref().and_then(|d| d.before.as_ref());
    let back = before.filter(|text| !text.trim().is_empty()).map(|_| {
        let does = "Bu mesajdan önce alanda duran metni geri getirir.";
        let (back, hint) = changes(repo, Pen::Back, does);
        quiet("undo", "Önceki metne dön", hint.into(), back, c)
    });
    let failed = repo.desk.failure.is_some();
    let close = failed.then(|| {
        // An offer above has a button of its own to close it.
        let hint = "Bu uyarıyı kaldırır.".into();
        quiet("close", "Uyarıyı kapat", hint, Some(Pen::Dismiss), c)
    });
    let any = write.is_some() || back.is_some() || close.is_some();
    any.then(|| {
        let bar = row![write, back, close].spacing(4).align_y(Center);
        bar.wrap().into()
    })
}
fn writing<'a>(work: &Work, c: Ink) -> El<'a> {
    let title = if work.stopping {
        "Durduruluyor…".into()
    } else {
        format!("{} yazıyor…", short_name(work.by))
    };
    let title = fit(title)
        .size(13.)
        .font(weight(Weight::Medium))
        .color(c.fg)
        .width(Fill);
    let passed = small(time::elapsed(work.since.elapsed().as_secs()), c.muted);
    let (stop, hint) = if work.stopping {
        (None, "Program kapanıyor. Bu birkaç saniye sürebilir.")
    } else {
        let stop = Call::Pen(Pen::Stop).into();
        (Some(stop), "Mesaj yazımını durdurur.")
    };
    let stop = tip(press("Durdur", Look::Outline, stop), hint, Top);
    let bar = row![mark(work.by.provider(), 15., c), title, passed, stop];
    container(bar.spacing(8).align_y(Center).height(BAR))
        .padding(Padding::ZERO.left(8))
        .into()
}

/// What the user has to know about the words, if there is something.
fn remarks<'a>(draft: &'a Draft, stale: bool, c: Ink) -> Option<Column<'a, Msg>> {
    let old = stale.then(|| small("Seçili dosyalar bu mesajdan sonra değişti.", c.gold));
    let note = (!draft.note.is_empty()).then(|| small(&draft.note, c.muted));
    let any = old.is_some() || note.is_some();
    any.then(|| column![old, note].spacing(4))
}
/// The suggestion beside a text that stays as it is.
fn offer<'a>(
    draft: &'a Draft,
    words: Option<Column<'a, Msg>>,
    repo: &Repo,
    most: f32,
    c: Ink,
) -> El<'a> {
    let does = "Alandaki metnin yerine geçer. Önceki metnine dönebilirsin.";
    let (take, hint) = changes(repo, Pen::Take, does);
    let take = take.map(|pen| Call::Pen(pen).into());
    let take = press("Kullan", Look::Outline, take);
    let away = "Öneriyi kaldırır.".into();
    let head = row![
        mark_in(draft.by.provider(), 14., c.muted),
        container(small("Öneri", c.muted)).width(Fill),
        tip(take, hint, Top),
        quiet("close", "Kapat", away, Some(Pen::Close), c)
    ];
    let body = iced_selection::text(&draft.text)
        .size(13)
        .line_height(1.45)
        .wrapping(text::Wrapping::WordOrGlyph)
        .style(ink(c.fg))
        .width(Fill);
    let body = container(scroll(container(body).padding(Padding::ZERO.right(10))));
    let card = column![
        head.spacing(6).align_y(Center),
        body.max_height(most),
        words
    ];
    container(card.spacing(8))
        .padding([9, 10])
        .width(Fill)
        .style(move |_| surface(c.sunken, c.edge, 8.))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::run::{Run, What};
    use std::sync::mpsc;

    #[test]
    fn the_hint_says_who_gets_the_changes() {
        for (by, who) in [
            (Connection::Codex, "Codex’e"),
            (Connection::Claude, "Claude’a"),
        ] {
            let first = format!("Seçili farklar {who} gönderilir.\n");
            assert!(sends(by).starts_with(&first), "{}", sends(by));
        }
    }
    #[test]
    fn a_button_that_waits_for_git_says_so() {
        let does = "Geri getirir.";
        let mut repo = Repo::default();
        let free = |repo: &Repo| changes(repo, Pen::Back, does);
        assert_eq!(free(&repo), (Some(Pen::Back), does));
        repo.run = Some(Run::new(What::Commit, false, mpsc::channel().1));
        assert_eq!(free(&repo), (None, "Önce süren Git işlemi bitmeli"));
    }
}
