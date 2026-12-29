//! A long chat is summed up, and a new one begins with the summary: it is cheaper and faster
//! than to go on in the old one, which stays as it is.
use crate::lang::text;
use crate::{
    app::{App, Msg, Tab, focus},
    dialog::Dialog,
    extra::{self, Card},
    kit::{Look, press},
    theme::Ink,
    toast::Toast,
    view::{El, cut, glyph, small},
};
use iced::{
    Task,
    widget::{column, row, text_editor::Content},
};

pub(crate) const TITLE: &str = "Özetleyip yeni sohbette sürdür…";
const QUESTION: &str = "Bu sohbeti, işi yeni bir sohbette sürdürecek bir asistan için Türkçe özetle. Şu başlıkları kullan: Amaç, Alınan kararlar, Yapılanlar, Kalanlar, Dikkat edilecekler. Dosya yollarını, komutları ve kullanıcının koyduğu kuralları eksiksiz yaz. Bitmiş ayrıntıları ve ara denemeleri atla. En çok 80 satır. Yalnızca özeti yaz, hiçbir şeyi değiştirme.";

pub struct Form;
#[derive(Clone, Debug)]
pub enum Act {
    Open,
    Go,
    /// The summary of this chat.
    Done(u64, Result<String, String>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Digest(act).into()
    }
}
impl App {
    /// Why the open chat cannot be summed up.
    fn no_digest(&self) -> Option<&'static str> {
        let t = self.current();
        match () {
            _ if t.docs.is_empty() => Some("Bu sohbet henüz boş"),
            _ if t.busy || t.loading || t.waiting() => Some("Önce yanıtın bitmesini bekle"),
            _ => self.no_errand(),
        }
    }
    pub(crate) fn digest_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Open => {
                self.close_popup();
                if let Some(why) = self.no_digest() {
                    return self.toast(Toast::error(format!("{why}.")));
                }
                self.extra.card = Some(Card::Digest(Form));
                Task::none()
            }
            Act::Go => {
                self.extra.card = None;
                if let Some(why) = self.no_digest() {
                    return self.toast(Toast::error(format!("{why}.")));
                }
                let id = self.current().id;
                let ask = self.errand_about(&crate::lang::say(QUESTION), move |said| {
                    Act::Done(id, said).into()
                });
                let words = "Sohbet özetleniyor, bitince yeni sohbet açılır.";
                Task::batch([ask, self.toast(Toast::working(words)), focus()])
            }
            Act::Done(id, Err(why)) => {
                let _ = id;
                self.toast(Toast::error(format!("Sohbet özetlenemedi. {why}")))
            }
            Act::Done(id, Ok(summary)) => self.digest_begins(id, &summary),
        }
    }
    /// A new chat with the summary in its box. The user adds what comes next and sends it.
    fn digest_begins(&mut self, id: u64, summary: &str) -> Task<Msg> {
        let Some(old) = self.tabs.iter().find(|t| t.id == id) else {
            return self.toast(Toast::error("Özetlenen sohbet kapatılmış."));
        };
        let title = old.title.trim().to_owned();
        let (conn, account) = (old.chat.connection, old.chat.account);
        let new = match old.ssh.as_ref().map(|s| s.space.clone()) {
            Some(space) => self.far_chat(&space, conn),
            None => {
                let mut chat = self.fresh_chat(conn, old.chat.cwd.clone());
                (chat.model, chat.effort) = (old.chat.model.clone(), old.chat.effort.clone());
                self.serial += 1;
                let mut tab = Tab::new(self.serial, chat, "Yeni sohbet".into());
                self.begin_mode(&mut tab);
                self.tabs.push(tab);
                self.serial
            }
        };
        if let Some(t) = self.tabs.iter_mut().find(|t| t.id == new) {
            t.chat.account = account;
            let head = format!("Önceki sohbetin (“{title}”) özeti:");
            let words = format!("{}\n\n{summary}\n\n---\n\n", crate::lang::say(&head));
            t.draft = Content::with_text(&words);
            t.draft.perform(iced::widget::text_editor::Action::Move(
                iced::widget::text_editor::Motion::DocumentEnd,
            ));
            t.title = crate::lang::say(&format!("{} (devam)", cut(&title, 60))).into();
            t.named = true
        }
        self.arrange();
        // Somebody who reads or writes elsewhere is not taken away from it.
        if self.current().id != id {
            let toast = Toast::new("Sohbetin özeti hazır.").action("Aç", Msg::Focus(new));
            return self.toast(toast);
        }
        let toast = Toast::new("Özet mesaj kutusunda. Altına ne istediğini yaz ve gönder.");
        let toast = self.toast(toast.action("Eski sohbet", Msg::Focus(id)));
        Task::batch([self.update(Msg::Focus(new)), toast])
    }
    pub(crate) fn digest_card<'a>(&'a self, _: &'a Form, c: Ink) -> El<'a> {
        let words = |words| text(words).size(13.5).line_height(1.5).color(c.fg);
        self.dialog(
            Dialog {
                sign: glyph("chat", c.fg, 18.),
                title: "Özetleyip yeni sohbette sürdür".into(),
                body: column![
                    words(
                        "Asistan bu sohbeti özetler: amaç, kararlar, yapılanlar, kalanlar. Özet yeni bir sohbetin mesaj kutusuna gelir, göndermeden önce düzeltebilirsin."
                    ),
                    small(
                        "Özet için sohbet bir kez baştan okunur ve kotandan harcanır. Sonraki mesajlar daha az harcar. Eski sohbet olduğu gibi kalır.",
                        c.muted
                    )
                ],
                bar: row![
                    press("Vazgeç", Look::Outline, Some(extra::Act::Leave.into())),
                    press("Özetle", Look::Primary, Some(Act::Go.into()))
                ],
                width: 480.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Doc, testing::answers};

    #[test]
    fn a_long_chat_goes_on_in_a_new_one_here_and_over_ssh() {
        for far in [false, true] {
            let mut a = App::new().0;
            let _ = a.update(Act::Open.into());
            assert!(a.extra.card.is_none() && a.toast.is_some(), "it is empty");
            a.tab().chat.cwd = std::env::temp_dir();
            if far {
                a.ssh_saved();
                a.far("Ofis", std::env::temp_dir())
            }
            let old = a.current().id;
            a.tab().title = "Fatura".into();
            a.tab().chat.id = Some("s1".into());
            a.tab().add_doc(Doc::new(true, "Faturayı düzelt".into()));
            a.tab().add_doc(Doc::new(false, "Düzelttim.".into()));
            let _ = a.update(Act::Open.into());
            let task = a.update(Act::Go.into());
            for msg in answers(task) {
                let _ = a.update(msg);
            }
            let asked = crate::errand::ASKED.with_borrow_mut(|all| all.pop().unwrap());
            assert!(asked.1.starts_with(QUESTION));
            let t = a.current();
            assert!(t.id != old && t.ssh.is_some() == far);
            assert_eq!(t.title, "Fatura (devam)");
            let draft = t.draft.text();
            assert!(draft.contains("“Fatura”") && draft.contains("Kalanlar: test."));
            assert_eq!(a.tabs.iter().find(|t| t.id == old).unwrap().docs.len(), 2);
        }
    }
}
