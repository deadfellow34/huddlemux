//! What the user sent into the running answer, as a bubble of the user's own. It says below
//! whether the assistant has read it, here and nowhere else.
use super::bubble;
use crate::{
    app::App,
    composer::tint,
    follow::State,
    theme::Ink,
    view::{El, small},
};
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
    use crate::testing::Window;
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
}
