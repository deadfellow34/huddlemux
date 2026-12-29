//! "Toparla": the user's own assistant puts a message that was typed in a hurry into clear
//! words. The old and the new text stand over the box until the user has chosen. Nothing is
//! sent, and the old text comes back with one click.
use super::{
    Line,
    chips::{chip, label, sign},
    queue::{drawer, small_main, small_press},
};
use crate::{
    app::{App, Msg, blocking, focus},
    extra,
    kit::{scroll, setting, switch},
    lang::{own, text},
    preferences::{Reading, Set},
    theme::{Ink, weight},
    toast::Toast,
    view::{El, glyph, small},
};
use huddlemux_core::tidy;
use iced::{
    Alignment::Center,
    Length::Fill,
    Task,
    font::Weight,
    widget::{
        column, container, row, space,
        text_editor::{Action, Content, Motion},
    },
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

/// A message with fewer words is as short as it can be.
const WORDS: usize = 6;
/// A chat that is not as wide shows only the new text: the old one stands in the box below.
const BOTH: f32 = 560.;
pub(super) const NAME: &str = "Toparla";
/// Both are no wider than the name, so nothing else in the line moves.
const RUNS: &str = "Sürüyor";
const STOPS: &str = "Mesajın toparlanıyor. Durdurmak için bas.";
const BACK: &str = "Geri al";
/// Most names that a line tells of.
const TOLD: usize = 6;

/// Ends the work when it goes.
pub struct Wait {
    n: u64,
    stop: Arc<AtomicBool>,
    /// For the one that works on another computer.
    _line: mpsc::Sender<()>,
}
impl Drop for Wait {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed)
    }
}
/// What goes on with the message of one chat.
pub enum Desk {
    Runs(Wait),
    Shows {
        old: String,
        new: String,
        /// Names that the new text does not have any more.
        lost: Vec<String>,
    },
    /// The new text was taken, and the old one is kept.
    Taken {
        old: String,
        new: String,
    },
}
#[derive(Clone, Debug)]
pub enum Act {
    Go,
    Stop,
    /// For this chat and this try. It holds what was asked about and what came of it.
    Told(u64, u64, String, Result<String, String>),
    Take,
    Leave,
    Back,
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Tidy(act).into()
    }
}
#[cfg(test)]
thread_local! {
    /// What the next one brings. Tests start no assistant.
    pub static BRINGS: std::cell::Cell<Option<Result<&'static str, &'static str>>> = const { std::cell::Cell::new(None) };
}

impl App {
    fn tidy_desk(&self) -> Option<&Desk> {
        self.extra.tidy.get(&self.current().id)
    }
    /// The new text stands in the box as it came.
    fn tidied(&self) -> bool {
        matches!(self.tidy_desk(), Some(Desk::Taken { new, .. }) if self.current().draft.text() == *new)
    }
    /// Whether the message in the box has enough words for it.
    fn untidy(&self) -> bool {
        let mut left = WORDS;
        // A long text is not read to its end.
        let enough = self.current().draft.lines().any(|line| {
            left -= line.text.split_whitespace().take(left).count();
            left == 0
        });
        enough && self.drafted() == Line::Message
    }
    /// The button stands in the box.
    pub(super) fn tidies(&self) -> bool {
        let free = self.boxed().is_none() && !self.only_read() && !self.current().makes();
        self.prefs.reading.tidy
            && free
            && (matches!(self.tidy_desk(), Some(Desk::Runs(_))) || self.untidy() || self.tidied())
    }
    /// The words on it, and its hint.
    fn tidy_face(&self) -> (&'static str, &'static str, String, Act) {
        let who = tidy::runner(self.current().chat.connection.provider());
        match self.tidy_desk() {
            Some(Desk::Runs(_)) => ("stop", RUNS, STOPS.into(), Act::Stop),
            _ if self.tidied() => {
                let hint = "Toparlanmadan önceki mesajını geri getirir";
                ("undo", BACK, hint.into(), Act::Back)
            }
            _ => {
                let hint = format!(
                    "Mesajını açık bir isteğe çevirir. Göndermez, önce sana gösterir.\n{who} kotandan az miktarda harcar."
                );
                ("spark", NAME, hint, Act::Go)
            }
        }
    }
    pub(super) fn tidy_chip(&self, worded: bool, c: Ink) -> Option<El<'_>> {
        if !self.tidies() {
            return None;
        }
        let (icon, word, hint, act) = self.tidy_face();
        let hint = match worded {
            true => hint,
            false => format!("{}\n{}", crate::lang::say(word), crate::lang::say(&hint)),
        };
        let face = row![sign(icon, c.muted), worded.then(|| label(word, c.fg))];
        Some(chip(face, act.into(), false, hint))
    }
    /// Why the computer of the chat cannot do it.
    fn no_tidy(&self) -> Option<&'static str> {
        self.current().ssh.as_ref()?;
        match self.ssh_link().filter(|l| !l.pipe.closed()) {
            None => Some("Önce bağlan"),
            Some(l) if !l.write => Some("Önce mesaj kutusunun üstünden yazmayı aç"),
            Some(l) if !l.knows(tidy::FEATURE) => {
                Some("Uzak bilgisayardaki Huddlemux bunu bilmiyor, orada güncelle")
            }
            Some(_) => None,
        }
    }
    pub(crate) fn tidy_act(&mut self, act: Act) -> Task<Msg> {
        let id = self.current().id;
        match act {
            Act::Go => return self.tidy_goes(),
            Act::Stop | Act::Leave => _ = self.extra.tidy.remove(&id),
            Act::Told(id, n, asked, told) => return self.tidy_told((id, n), &asked, told),
            Act::Take => {
                if let Some(Desk::Shows { new, .. }) = self.extra.tidy.remove(&id) {
                    let old = self.write_anew(&new);
                    self.extra.tidy.insert(id, Desk::Taken { old, new });
                }
            }
            Act::Back => {
                if let Some(Desk::Taken { old, .. }) = self.extra.tidy.remove(&id) {
                    self.write_anew(&old);
                }
            }
        }
        focus()
    }
    /// Puts another text into the box and gives back what stood there.
    fn write_anew(&mut self, words: &str) -> String {
        self.mention = None;
        let mut draft = Content::with_text(words);
        draft.perform(Action::Move(Motion::DocumentEnd));
        std::mem::replace(&mut self.tab().draft, draft).text()
    }
    fn tidy_goes(&mut self) -> Task<Msg> {
        if let Some(why) = self.no_tidy() {
            return self.toast(Toast::new(format!("{}.", crate::lang::say(why))));
        }
        let (id, asked) = (self.current().id, self.current().draft.text());
        if !tidy::fits(&asked) {
            let most = tidy::MOST / 1024;
            return self.toast(Toast::new(format!(
                "Bu mesaj toparlamak için çok uzun, en fazla {most} KB olabilir."
            )));
        }
        self.extra.tries += 1;
        let n = self.extra.tries;
        let (line, stopped) = mpsc::channel();
        let stop = Arc::<AtomicBool>::default();
        let wait = Wait {
            n,
            stop: stop.clone(),
            _line: line,
        };
        self.extra.tidy.insert(id, Desk::Runs(wait));
        let words = asked.clone();
        let done = move |told| Act::Told(id, n, asked.clone(), told).into();
        #[cfg(test)]
        if let Some(told) = BRINGS.take() {
            return Task::done(done(told.map(str::to_owned).map_err(str::to_owned)));
        }
        if self.current().ssh.is_some() {
            return self.far_tidy(id, words, stopped, done);
        }
        let (chat, catalog) = (self.current().chat.clone(), self.library.catalog.clone());
        blocking(move || tidy::tidy(&words, &chat, &catalog, &stop), done)
    }
    fn tidy_told(
        &mut self,
        (id, n): (u64, u64),
        asked: &str,
        told: Result<String, String>,
    ) -> Task<Msg> {
        // It was stopped, or the message is gone.
        if !matches!(self.extra.tidy.get(&id), Some(Desk::Runs(wait)) if wait.n == n) {
            return Task::none();
        }
        self.extra.tidy.remove(&id);
        let Some(t) = self.tabs.iter().find(|t| t.id == id) else {
            return Task::none();
        };
        let new = match told {
            Ok(new) => new,
            Err(why) => return self.toast(Toast::error(why)),
        };
        if new.trim() == asked.trim() {
            return self.toast(Toast::new("Mesajın zaten açık, değişecek bir şey yok."));
        }
        // What was typed meanwhile is not in the new text, so it is told as well.
        let old = t.draft.text();
        let lost = tidy::lost(&old, &new);
        self.extra.tidy.insert(id, Desk::Shows { old, new, lost });
        Task::none()
    }
    /// The message that it was about is gone from the box.
    pub(crate) fn tidy_follows(&mut self) {
        if self.current().draft.is_empty() && !self.extra.tidy.is_empty() {
            let id = self.current().id;
            self.extra.tidy.remove(&id);
        }
    }
    /// Escape leaves the text as it was.
    pub(crate) fn tidy_leaves(&mut self) -> bool {
        let shown = matches!(self.tidy_desk(), Some(Desk::Shows { .. }));
        let id = self.current().id;
        shown && self.extra.tidy.remove(&id).is_some()
    }
    pub(super) fn tidy_card(&self, c: Ink) -> Option<El<'_>> {
        let Some(Desk::Shows { old, new, lost }) = self.tidy_desk() else {
            return None;
        };
        let head = row![
            glyph("spark", c.muted, 14.),
            text("Mesajının toparlanmış hâli")
                .size(13)
                .font(weight(Weight::Medium))
                .color(c.fg)
                .width(Fill),
            small_press("Kalsın", Act::Leave.into()),
            small_main("Kullan", Act::Take.into())
        ];
        let most = (self.height / 4.).max(72.);
        let page = move |words: &str, ink| -> El<'_> {
            let words = own(words.to_owned()).size(13).line_height(1.45).color(ink);
            let words = words.width(Fill).wrapping(text::Wrapping::WordOrGlyph);
            let inner =
                container(words).padding(iced::Padding::ZERO.right(crate::kit::SCROLL_LANE));
            container(scroll(inner).width(Fill)).max_height(most).into()
        };
        let part = |title, words, ink| -> El<'_> {
            column![small(title, c.muted), page(words, ink)]
                .spacing(3)
                .width(Fill)
                .into()
        };
        let texts: El<'_> = match self.chat_width() >= BOTH {
            true => row![
                part("Senin yazdığın", old, c.muted),
                part("Yeni hâli", new, c.fg)
            ]
            .spacing(16)
            .into(),
            false => page(new, c.fg),
        };
        let missing = (!lost.is_empty()).then(|| {
            let names: Vec<_> = lost
                .iter()
                .take(TOLD)
                .map(|w| crate::view::cut(w, 60))
                .collect();
            let more = if lost.len() > TOLD { "…" } else { "" };
            let head = crate::lang::say("Yeni metinde yok:");
            own(format!("{head} {}{more}", names.join(", ")))
                .size(12.5)
                .color(c.gold)
                .wrapping(text::Wrapping::WordOrGlyph)
        });
        let body = column![head.spacing(8).align_y(Center), missing, texts].spacing(6);
        Some(drawer(body.push(space().height(2)).padding([4, 6]), c))
    }
    pub(super) fn tidy_setting(&self, c: Ink) -> El<'_> {
        let p = self.prefs.reading;
        let next = Reading { tidy: !p.tidy, ..p };
        setting(
            "Mesaj kutusunda Toparla düğmesi",
            "Aceleyle yazdığın mesajı açık bir isteğe çevirir, göndermez. Yalnızca basınca çalışır ve kotandan az miktarda harcar.",
            switch(p.tidy, Set::Reading(next).into(), c),
            c,
        )
    }
    pub(super) fn next_setting(&self, c: Ink) -> El<'_> {
        let p = self.prefs.reading;
        let next = Reading { next: !p.next, ..p };
        setting(
            "Sonraki mesajı öner",
            "Yanıttan sonra boş kutuda soluk bir öneri durur, Tab ile alırsın. Yalnızca Claude Code önerir ve kotandan çok az harcar. Açık sohbette asistan yeniden başlayınca değişir.",
            switch(p.next, Set::Reading(next).into(), c),
            c,
        )
    }
}

#[cfg(feature = "visual-test")]
pub(crate) mod scenes;
#[cfg(test)]
mod tests;
