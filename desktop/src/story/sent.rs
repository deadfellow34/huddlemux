//! What the user sent into the running answer, as a bubble of the user's own. It says below
//! whether the assistant has read it, here and nowhere else.
use super::{Kind, Piece, bubble};
use crate::{
    app::{App, Doc},
    composer::tint,
    follow::State,
    theme::Ink,
    turn::Attempt,
    view::{El, small},
};
use huddlemux_core::{model::Provider, stream::needed};
use iced::{
    Alignment::End,
    Length::Fill,
    Padding,
    widget::{column, container},
};

/// Below one that the assistant has read.
pub(crate) const READ: &str = "Yanıt sürerken gönderildi";

/// How far a message on its way has come.
pub(crate) fn receipt(f: &State) -> String {
    let seconds = f.sent_at.map_or(0, |at| at.elapsed().as_secs());
    if f.live_upload.as_ref().is_some_and(|u| u.uploading()) {
        "Görseller yükleniyor…".to_owned()
    } else if seconds < 2 {
        "İletiliyor…".to_owned()
    } else {
        format!("İletildi, asistan henüz okumadı · {seconds} sn")
    }
}
impl Doc {
    /// What the assistant said first after such a message. It stays below it when the work of
    /// the turn is folded, or the message would look unheard.
    pub(super) fn replies(&self, n: usize) -> bool {
        // Claude Code only sums up its steps in remarks. Codex speaks in them.
        let claude = |a: &Attempt| a.connection.provider() == Provider::Claude;
        let sums = self.attempt.as_deref().is_some_and(claude);
        let speaks = |p: &Piece| match p.kind {
            Kind::Answer => true,
            Kind::Remark => !sums && !needed(&p.text) && !p.text.trim().is_empty(),
            _ => false,
        };
        let mut before = self.pieces[..n].iter().rev();
        let last = before.find(|p| p.kind == Kind::Word || speaks(p));
        speaks(&self.pieces[n]) && last.is_some_and(|p| p.kind == Kind::Word)
    }
}
impl App {
    /// A message of the user within a turn, with what is known of it below.
    pub(super) fn own_word<'a>(
        &self,
        images: Option<El<'a>>,
        words: El<'a>,
        told: String,
        c: Ink,
    ) -> El<'a> {
        let face = bubble(column![images, words].spacing(5), self.chat_width(), c);
        let told = container(small(told, c.muted)).padding(Padding::ZERO.right(12));
        let all = column![face, told].spacing(4).align_x(End);
        container(all).align_right(Fill).into()
    }
    /// The one that the assistant has not read yet.
    pub(super) fn on_its_way(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let f = &t.followups;
        let words = f.direction.as_deref()?;
        let shots = f.steered_id().map_or(&[][..], |id| f.pictures(id));
        let images = crate::pictures::line(shots, c);
        let tone = c.provider(t.chat.connection.provider());
        let words = tint::words(words, self.prefs.font as f32, tone, &[], c);
        Some(self.own_word(images, words, receipt(f), c))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Msg, story::view::Part, testing::Window, worker::Output};
    use huddlemux_core::{
        connection::{Connection, Profile},
        stream::{Event, Tool},
    };
    use std::time::{Duration, Instant};

    #[test]
    fn a_message_in_the_answer_is_told_once_and_until_it_was_read() {
        let (mut a, _) = App::new();
        let t = a.tab();
        t.turn += 1;
        t.busy = true;
        t.begin_attempt("Testleri çalıştır".into(), None);
        t.followups.can_steer = true;
        t.followups.show = true;
        t.followups.direction = Some("Kısa tut".into());
        t.followups.sent_at = Instant::now().checked_sub(Duration::from_secs(49));
        let count = |a: &App, what: &str| {
            let all = Window::new().texts(a);
            all.iter().filter(|s| s.contains(what)).count()
        };
        assert_eq!(count(&a, "Kısa tut"), 1);
        assert_eq!(count(&a, "İletildi, asistan henüz okumadı · 49 sn"), 1);
        assert_eq!(count(&a, "Sırada"), 0);
        // The assistant has read it.
        a.tab().followups.direction = None;
        a.tab().steered("Kısa tut".into());
        assert_eq!(count(&a, "Kısa tut"), 1);
        assert_eq!((count(&a, READ), count(&a, "okumadı")), (1, 0));
    }

    /// A turn of this assistant that the user wrote into, and what is shown of it. "?" is
    /// what was written, "#" a step and "." a remark.
    fn turn(connection: Connection, parts: &[&str]) -> App {
        let (mut a, _) = App::new();
        a.prefs = Default::default();
        let t = a.tab();
        t.chat.connection = connection;
        (t.turn, t.busy) = (1, true);
        t.begin_attempt("Testleri çalıştır".into(), None);
        for (n, part) in parts.iter().enumerate() {
            let step = || Tool {
                id: n.to_string(),
                kind: "Read".into(),
                status: "completed".into(),
                ..Default::default()
            };
            let event = match (part.strip_prefix('?'), part.strip_prefix('.')) {
                (Some(word), _) => {
                    t.steered(word.into());
                    continue;
                }
                (_, Some(remark)) => {
                    t.apply_output(Output::Notice(Event::Remark(String::new())));
                    Output::Notice(Event::Remark(remark.into()))
                }
                _ if *part == "#" => Output::Notice(Event::Tool(step())),
                _ => Output::Delta(format!("\n\n{part}")),
            };
            t.apply_output(event)
        }
        let chat = Box::new(t.chat.clone());
        t.apply_output(Output::Done(chat, Ok(())));
        a
    }
    fn shown(a: &App) -> Vec<String> {
        let d = a.current().docs.last().unwrap();
        let text = |part| match part {
            Part::Piece(n) => match d.pieces[n].kind {
                Kind::Answer => d.pieces[n].source(&d.raw).trim().to_owned(),
                _ => d.pieces[n].text.clone(),
            },
            Part::Steps(_) => "#".into(),
        };
        let parts = a.parts(d, d.attempt.as_ref().unwrap());
        parts.into_iter().map(text).collect()
    }
    #[test]
    fn what_was_said_to_it_stays_below_it_when_the_work_is_folded() {
        let parts = [
            "Bakıyorum.",
            "#",
            "?Diğerlerini de bul",
            "#",
            "Üç uç daha var.",
            "#",
            "Tabloyu yazıyorum.",
            "#",
            "Bitti.",
        ];
        let agy = Connection::LocalAcp(Profile::Antigravity);
        for connection in [Connection::Claude, Connection::Codex, agy] {
            let mut a = turn(connection, &parts);
            let folded = ["Diğerlerini de bul", "Üç uç daha var.", "Bitti."];
            assert_eq!(shown(&a), folded, "{connection:?}");
            let i = a.current().docs.len() - 1;
            assert_eq!(a.shown_text(i), "Üç uç daha var.\n\nBitti.");
            // A notification still tells how it ended.
            assert_eq!(a.current().docs[i].ending(), "Bitti.");
            let _ = a.update(Msg::Expand(1, true));
            assert_eq!(shown(&a).len(), parts.len());
        }
    }
    #[test]
    fn only_the_first_words_after_it_are_the_reply() {
        for (connection, parts, folded) in [
            // Two messages, one reply. The last words are shown once.
            (
                Connection::Claude,
                &["#", "?Kısa tut", "?Türkçe yaz", "#", "Tamam."][..],
                &["Kısa tut", "Türkçe yaz", "Tamam."][..],
            ),
            // Claude Code sums up steps in remarks, Codex speaks in them.
            (
                Connection::Claude,
                &["#", "?Kısa tut", ".Dosyalar okundu", "Olur.", "#", "Bitti."],
                &["Kısa tut", "Olur.", "Bitti."],
            ),
            (
                Connection::Codex,
                &["#", "?Kısa tut", ".Olur.", ".Deniyorum.", "#", "Bitti."],
                &["Kısa tut", "Olur.", "Bitti."],
            ),
            (
                Connection::Codex,
                &[".Bakıyorum.", "#", "Bitti."],
                &["Bitti."],
            ),
        ] {
            assert_eq!(shown(&turn(connection, parts)), folded, "{parts:?}");
        }
    }
}
