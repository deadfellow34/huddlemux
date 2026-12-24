//! The window of the saved prompts, and the rows that offer prompts and drafts
//! at the message box.
use super::{Act, Form, NAME, Window, file::Draft};
use crate::lang::text;
use crate::{
    app::{App, Menu, Msg},
    bleed::bleed,
    composer::{Choice, FOOT_H, menu::Sign},
    dialog::Dialog,
    fit,
    kit::{Look, field, labelled, notice, press, sheet, tip, writing},
    layer::focusable,
    navigation::small_tool,
    seek::plain,
    sidebar::order::when,
    theme::{Ink, control, mono, weight},
    view::{El, glyph, small},
};
use huddlemux_core::{model::clean, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Column, button, column, container, row, tooltip},
};

const WIDTH: f32 = 560.;
/// Height of the field for the words of a prompt.
const WORDS: f32 = 190.;

/// The first line that says something.
fn first(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty());
    clean(line.unwrap_or_default()).chars().take(200).collect()
}
fn row_of(draft: &Draft, now: i64) -> Choice {
    let shots = match draft.pictures.len() {
        0 => None,
        n => Some(format!("{n} görsel")),
    };
    let notes = (!draft.along.is_empty()).then(|| draft.along.told());
    let more: Vec<_> = shots.into_iter().chain(notes).collect();
    let shots = more.join(", ");
    let words = first(&draft.text);
    let (title, note) = match words.is_empty() {
        true => (shots, String::new()),
        false => (words, shots),
    };
    Choice::new(title, Act::Take(draft.clone()).into())
        .note(note)
        .hint(when(draft.at, now))
        .sign(Sign::Icon("archive"))
}

impl App {
    /// Prompts whose name begins with what was typed behind "/".
    pub(crate) fn prompt_rows(&self, typed: &str) -> Vec<Choice> {
        if typed.contains(char::is_whitespace) {
            return Vec::new();
        }
        let word = plain(typed.trim_start_matches('/'));
        let row = |p: &super::Prompt| {
            Choice::new(format!("/{}", p.name), Act::Write(p.name.clone()).into())
                .note(first(&p.text))
                .sign(Sign::Icon("quote"))
        };
        // Any word of the name will do.
        let fits = |name: &str| {
            let name = plain(name);
            name.starts_with(&word)
                || word.len() > 1 && name.split('-').any(|w| w.starts_with(&word))
        };
        let all = self.saved.kept.prompts.iter();
        all.filter(|p| fits(&p.name)).map(row).collect()
    }
    /// The drafts that were set aside, the last one first.
    pub(crate) fn draft_rows(&self) -> Vec<Choice> {
        let now = time::now();
        let drafts = self.saved.kept.drafts.iter().rev();
        drafts.map(|draft| row_of(draft, now)).collect()
    }
    /// Says below the message box that drafts wait, and leads to them.
    pub(crate) fn drafts_aside(&self, c: Ink) -> Option<El<'_>> {
        let count = self.saved.kept.drafts.len();
        if count == 0 {
            return None;
        }
        let open = self.menu == Some(Menu::Drafts);
        let words = small(format!("{count} taslak"), if open { c.fg } else { c.muted });
        let face = row![glyph("archive", c.muted, 13.), words];
        let msg = Msg::Menu(Menu::Drafts);
        let face = button(face.spacing(6).align_y(Center).height(Fill))
            .padding([0, 7])
            .height(FOOT_H - 4.)
            .style(move |t, s| control(t, s, open))
            .on_press(msg.clone());
        let hint = "Kenara koyduğun taslaklar";
        let face = tip(focusable(face.into(), msg), hint, tooltip::Position::Top);
        Some(bleed(face, 7.))
    }
    pub(crate) fn shelf_form(&self, c: Ink) -> Option<El<'_>> {
        match self.saved.open.as_ref()? {
            Window::List => Some(self.prompt_list(c)),
            Window::Form(form) => Some(self.prompt_form(form, c)),
        }
    }
    fn prompt_list(&self, c: Ink) -> El<'_> {
        let what =
            "Mesaj kutusunda / yazıp adını seçince metin kutuya gelir. Kendiliğinden gönderilmez.";
        let what = text(what).size(13.5).line_height(1.5).color(c.fg);
        let kept = &self.saved.kept.prompts;
        let rows = kept.iter().map(|p| {
            let name = fit::own(format!("/{}", p.name)).size(13.5).color(c.fg);
            let name = name.font(weight(Weight::Medium)).width(Fill);
            let words = fit::own(first(&p.text))
                .size(12.5)
                .color(c.muted)
                .width(Fill);
            let change = Act::Change(p.name.clone()).into();
            let drop = Act::Drop(p.name.clone()).into();
            row![
                column![name, words].spacing(3).width(Fill),
                small_tool("rename", "Düzenle", change, false, c),
                small_tool("trash", "Sil", drop, false, c)
            ]
            .spacing(6)
            .align_y(Center)
            .into()
        });
        let list: El = if kept.is_empty() {
            let words = "Henüz kayıtlı istem yok. Sık yazdığın bir metni kaydet, her sohbette elinin altında olsun.";
            text(words).size(13).line_height(1.5).color(c.muted).into()
        } else {
            sheet(rows, Padding::from([9, 12]), c)
        };
        let wrong = self.saved.wrong.as_ref();
        let wrong = wrong.map(|why| notice("warn", c.gold, why.clone(), c));
        let new = press("Yeni istem…", Look::Primary, Some(Act::New(None).into()));
        let leave = press("Kapat", Look::Outline, Some(Act::Leave.into()));
        let dialog = Dialog {
            sign: glyph("quote", c.muted, 18.),
            title: "Kayıtlı istemler".into(),
            body: Column::new().push(what).push(wrong).push(list),
            bar: row![leave, new],
            width: WIDTH,
            leave: Act::Leave.into(),
        };
        self.dialog(dialog, c)
    }
    fn prompt_form<'a>(&'a self, form: &'a Form, c: Ink) -> El<'a> {
        let name = field("kod-inceleme", &form.name)
            .id(NAME)
            .font(mono())
            .on_input(|name| Act::Name(name).into())
            .on_submit(Act::Save.into());
        let words = writing(&form.text, "prompt-text", c)
            .placeholder(crate::lang::say("Kutuya gelecek metin"))
            .height(WORDS)
            .on_action(|action| Act::Text(action).into());
        let title = |words| {
            let title = text(words).size(12).color(c.muted);
            title.font(weight(Weight::Medium))
        };
        // How it will be typed, as soon as that differs.
        let word = super::word(&form.name);
        let typed = (!word.is_empty() && word != form.name)
            .then(|| small(format!("Mesaj kutusunda /{word}"), c.muted));
        let ready = !word.is_empty() && !form.text.text().trim().is_empty();
        let save = ready.then(|| Act::Save.into());
        let leave = press("Vazgeç", Look::Outline, Some(Act::Leave.into()));
        let dialog = Dialog {
            sign: glyph("quote", c.muted, 18.),
            title: match form.old {
                Some(_) => "İstemi düzenle",
                None => "Yeni istem",
            }
            .into(),
            body: Column::new()
                .push(labelled("Ad", name, form.wrong.as_deref(), c))
                .push(typed)
                .push(column![title("Metin"), container(words)].spacing(6)),
            bar: row![leave, press("Kaydet", Look::Primary, save)],
            width: WIDTH,
            leave: Act::Leave.into(),
        };
        self.dialog(dialog, c)
    }
}
