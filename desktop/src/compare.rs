//! Two answers to one question beside each other. What only one of them says is marked, and
//! the user goes on with the better one.
use crate::lang::text;
use crate::{
    app::{App, Msg, Tab, focus},
    dialog::Dialog,
    extra::{self, Card},
    kit::{Look, mark, press},
    theme::{Ink, weight},
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::{connection::Connection, model::safe};
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    font::Weight,
    widget::{column, container, rich_text, row, span},
};
use std::collections::HashSet;

pub(crate) const TITLE: &str = "İki yanıtı karşılaştır";
/// So much of an answer is compared.
const MOST: usize = 24 * 1024;
/// A sentence with so great a part of its words in one of the other answer says the same.
const SAME: f32 = 0.6;

/// A piece of an answer, and whether the other one lacks it.
type Part = (String, bool);
struct Answer {
    tab: u64,
    who: Connection,
    parts: Vec<Part>,
}
pub struct Both(Answer, Answer);
#[derive(Clone, Copy, Debug)]
pub enum Act {
    Open,
    /// Goes on with this chat.
    Choose(u64),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Compare(act).into()
    }
}
/// Sentences and lines, with everything between them, so that they make the text again.
fn pieces(text: &str) -> Vec<&str> {
    let mut all = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, ch)) = chars.next() {
        let next = chars.peek().map(|(_, ch)| *ch);
        let ends = ch == '\n'
            || matches!(ch, '.' | '!' | '?')
                && next.is_some_and(char::is_whitespace)
                && !text[start..i].trim().bytes().all(|b| b.is_ascii_digit());
        if ends {
            let end = i + ch.len_utf8();
            all.push(&text[start..end]);
            start = end
        }
    }
    all.push(&text[start..]);
    all.retain(|piece| !piece.is_empty());
    all
}
fn words(piece: &str) -> HashSet<String> {
    let words = piece.split(|c: char| !c.is_alphanumeric());
    let words = words.filter(|w| !w.is_empty());
    words.map(huddlemux_core::archive::fold).collect()
}
fn marked(own: &str, other: &str) -> Vec<Part> {
    let others: Vec<_> = pieces(other).into_iter().map(words).collect();
    let mut parts: Vec<Part> = Vec::new();
    for piece in pieces(own) {
        let words = words(piece);
        let said = |other: &HashSet<String>| {
            let shared = words.intersection(other).count() as f32;
            shared / words.len() as f32 >= SAME
        };
        let new = !words.is_empty() && !others.iter().any(said);
        match parts.last_mut() {
            Some((text, last)) if *last == new || words.is_empty() => text.push_str(piece),
            _ => parts.push((piece.to_owned(), new)),
        }
    }
    parts
}
/// The last answer of a chat with its lines. Only of a very long one a part is left out.
pub(crate) fn answer(t: &Tab) -> Option<String> {
    let asked = t
        .docs
        .iter()
        .rposition(|d| d.user && !d.recap)
        .map_or(0, |i| i + 1);
    let said = t.docs[asked..].iter().filter(|d| !d.user);
    let said: Vec<_> = said.map(|d| d.handed().trim().to_owned()).collect();
    let said = said.into_iter().filter(|s| !s.is_empty());
    let said = safe(&said.collect::<Vec<_>>().join("\n\n"));
    (!said.is_empty()).then(|| within(&said, MOST).into_owned())
}
/// Stands where a part of an answer had to be left out.
pub(crate) fn left_out() -> &'static str {
    crate::lang::pick(
        "[… Yanıtın ortası sığmadı …]",
        "[… The middle of the answer did not fit …]",
    )
}
/// The beginning and the end of an answer that is longer than so many bytes.
pub(crate) fn within(answer: &str, most: usize) -> std::borrow::Cow<'_, str> {
    let gap = format!("\n\n{}\n\n", left_out());
    huddlemux_core::handoff::ends(answer, most, &gap)
}

impl App {
    /// Why nothing can be compared now.
    fn no_compare(&self) -> Result<Both, &'static str> {
        let one = self.current();
        let two = self.other().ok_or("Önce ikinci sohbeti yanda aç.")?;
        if one.busy || two.busy {
            return Err("Önce iki yanıtın da bitmesini bekle.");
        }
        let (Some(first), Some(second)) = (answer(one), answer(two)) else {
            return Err("İki sohbette de bir yanıt olmalı.");
        };
        let of = |t: &Tab, own, other| Answer {
            tab: t.id,
            who: t.chat.connection,
            parts: marked(own, other),
        };
        Ok(Both(of(one, &first, &second), of(two, &second, &first)))
    }
    pub(crate) fn compare_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open => {
                self.close_popup();
                match self.no_compare() {
                    Ok(both) => self.extra.card = Some(Card::Compare(both)),
                    Err(why) => return self.toast(Toast::error(why)),
                }
                Task::none()
            }
            Act::Choose(id) => {
                self.extra.card = None;
                match id == self.current().id {
                    true => focus(),
                    false => self.update(Msg::Focus(id)),
                }
            }
        }
    }
    pub(crate) fn compare_card<'a>(&'a self, both: &'a Both, c: Ink) -> El<'a> {
        let size = self.prefs.font as f32 - 1.;
        let side = |own: &'a Answer| {
            let head = row![
                mark(own.who.provider(), 16., c),
                text(crate::view::short_name(own.who))
                    .size(14)
                    .font(weight(Weight::Semibold))
                    .color(c.fg)
                    .width(Fill)
            ];
            let spans = own.parts.iter().map(|(words, new)| {
                let part = span::<(), _>(words.as_str());
                match new {
                    true => part.background(c.gold.scale_alpha(0.22)),
                    false => part,
                }
            });
            let words = rich_text(spans.collect::<Vec<_>>())
                .size(size)
                .line_height(1.55)
                .color(c.fg)
                .width(Fill)
                .wrapping(text::Wrapping::WordOrGlyph);
            let title = format!("{} devam et", with_name(own.who));
            let go = press(title, Look::Outline, Some(Act::Choose(own.tab).into()));
            column![head.spacing(8).align_y(Center), words, go]
                .spacing(12)
                .width(Fill)
        };
        let legend = row![
            container(small(" renkli ", c.fg)).style(move |_| crate::theme::surface(
                c.gold.scale_alpha(0.22),
                iced::Color::TRANSPARENT,
                4.
            )),
            small("bölümler öteki yanıtta yok.", c.muted)
        ];
        self.dialog(
            Dialog {
                sign: glyph("columns", c.fg, 18.),
                title: "İki yanıt".into(),
                body: column![
                    legend.spacing(5).align_y(Center),
                    row![side(&both.0), side(&both.1)].spacing(26)
                ],
                bar: row![press(
                    "Kapat",
                    Look::Outline,
                    Some(extra::Act::Leave.into())
                )],
                width: 1120.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}
/// "Claude ile", "Codex ile"
fn with_name(who: Connection) -> String {
    format!("{} ile", crate::view::short_name(who))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Doc, testing::Window};

    #[test]
    fn only_what_the_other_answer_lacks_is_marked() {
        let one = "Hata bağlantı havuzunda. Havuz kapanmıyor.\nTestleri de çalıştır.";
        let two = "Bağlantı havuzunda hata var. Sürümü 2.0 yap.";
        let parts = marked(one, two);
        let whole: String = parts.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(whole, one);
        assert!(parts[0].0.starts_with("Hata bağlantı") && !parts[0].1);
        assert!(parts[1].0.contains("Testleri") && parts[1].1);
        assert!(marked(one, one).iter().all(|(_, new)| !new));
        assert_eq!(
            pieces("1. Bir\nSürüm 2.0 iyi. Son"),
            ["1. Bir\n", "Sürüm 2.0 iyi.", " Son"]
        );
    }
    #[test]
    fn an_answer_is_handed_on_with_its_lines() {
        let mut a = App::new().0;
        let said = "Bitti:\n\n- `a.py`\n\n```py\nif x:\n    y()\n```\n\nKarar: pnpm kullan\nSonra dene.\u{1b}";
        a.tab().add_doc(Doc::new(true, "Yap".into()));
        a.tab().add_doc(Doc::new(false, said.into()));
        let told = answer(a.current()).unwrap();
        assert_eq!(told, said.trim_end_matches('\u{1b}'));
        // The list of decisions reads line by line.
        let mut log = huddlemux_core::profile::DecisionLog::default();
        assert_eq!(log.extract_from_reply(&told), 1);
        assert_eq!(log.items[0].text, "pnpm kullan");
    }
    #[test]
    fn the_better_answer_goes_on() {
        let mut a = App::new().0;
        let first = a.current().id;
        for (n, words) in ["Bunu yap.", "Şunu yap. Sonra dene."]
            .into_iter()
            .enumerate()
        {
            if n > 0 {
                let _ = a.update(Msg::New(Connection::Claude));
            }
            a.tab().chat.id = Some(format!("s{n}"));
            a.tab().add_doc(Doc::new(true, "Ne yapayım?".into()));
            a.tab().add_doc(Doc::new(false, words.into()))
        }
        let second = a.current().id;
        let _ = a.update(Act::Open.into());
        assert!(a.extra.card.is_none(), "nothing is beside it yet");
        let _ = a.update(crate::pair::Act::Choose(first).into());
        let _ = a.update(Act::Open.into());
        let seen = Window::new().texts(&a);
        assert!(seen.iter().any(|t| t == "Claude ile devam et"), "{seen:?}");
        assert_eq!(a.current().id, second);
        let _ = a.update(Act::Choose(first).into());
        assert!(a.extra.card.is_none() && a.current().id == first);
    }
}
