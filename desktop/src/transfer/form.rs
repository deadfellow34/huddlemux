//! The form before a chat goes on with another assistant: the messages it gets to
//! read, and the exact text that is added.
use super::{Act, Change};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    kit::{Look, ink, mark, notice, press, press_as, scroll_beside, segmented, tick},
    probes::State,
    theme::{Ink, control, surface, weight},
    view::{El, PRICE, short_name, small, to_name},
};
use huddlemux_core::handoff::Excerpt;
use iced::{
    Alignment::Center,
    Length::Fill,
    font::Weight,
    widget::{Column, button, column, container, row, space},
};

/// Most letters shown of one message. They fill about two lines.
const SHOWN: usize = 170;
/// Height of the form without its list, and of what it says only sometimes.
const AROUND: f32 = 322.;
const LINE: f32 = 32.;
const NOTICE: f32 = 58.;

/// A message on two lines, without its line breaks.
fn shortened(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.char_indices().nth(SHOWN) {
        Some((end, _)) => format!("{}…", words[..end].trim_end()),
        None => words,
    }
}
/// Why some messages are not in the list.
fn missing(change: &Change) -> Option<String> {
    let unfit = format!("{} mesaj sınıra sığmadı.", change.unfit);
    let guarded = format!(
        "{} mesaj parola veya adres içerebilir, listeye alınmadı.",
        change.plan.guarded
    );
    match (change.unfit > 0, change.plan.guarded > 0) {
        (false, false) => None,
        (true, false) => Some(unfit),
        (false, true) => Some(guarded),
        (true, true) => Some(format!("{unfit} {guarded}")),
    }
}

impl App {
    pub(crate) fn transfer_form(&self, c: Ink) -> Option<El<'_>> {
        let t = self.current();
        let change = t.transfer.as_ref()?;
        let (plan, to) = (&change.plan, change.plan.to);
        let act = |act| Msg::Transfer(t.id, act);
        let far = self.ssh_link().map(|link| link.profile.name.as_str());

        let goes =
            "Seçtiğin mesajlar ilk mesajına eklenir, sen gönderene kadar hiçbir şey paylaşılmaz.";
        let what = match &change.dir {
            Some(_) if t.free() => {
                format!("Sohbet, seçtiğin projede yeni bir sohbet olarak sürer. {goes}")
            }
            None if change.start.is_some() => {
                let who = short_name(to);
                format!("{who} bu sohbeti tam bu noktadan sürdüremiyor. {goes}")
            }
            Some(_) => {
                format!("Bu sohbetin klasörü artık yok, yerine yeni bir sohbet açılır. {goes}")
            }
            None => format!("{} bu konuşmayı bilmiyor. {goes}", short_name(to)),
        };
        let what = text(what).size(13.5).line_height(1.5).color(c.fg);
        let warning = if to.api() {
            Some(PRICE.into())
        } else if far.is_none() && self.diagnostics.state(to, &t.chat.cwd) == State::Missing {
            Some(format!(
                "{} bu bilgisayarda bulunamadı. Önce Ayarlar → Bağlantılar sayfasından ekle.",
                to.label()
            ))
        } else {
            None
        };
        let missing = missing(change);
        let place = match (&change.dir, far) {
            (Some(dir), _) => format!("{} klasöründe, ", crate::platform::tilde(dir)),
            (_, Some(name)) => format!("{name} bilgisayarında, "),
            _ => String::new(),
        };
        let model = match plan.model.as_str() {
            _ if change.start.is_some() => "aynı modelle".into(),
            "" => "varsayılan modelle".into(),
            name => format!("{} modeliyle", crate::titles::model(name)),
        };
        let facts = match change.begins_instead() {
            true => format!("Sohbet {place}{model} burada yeniden başlar."),
            false => format!("Yeni sohbet {place}{model} açılır. Bu sohbet listede kalır."),
        };

        let used = AROUND
            + if warning.is_some() { NOTICE } else { 0. }
            + if missing.is_some() { LINE } else { 0. };
        let room = (self.height - used).clamp(96., 320.);
        let messages = (!plan.excerpts.is_empty()).then(|| {
            let views = [
                ("Mesajlar", !change.exact, act(Act::Exact(false))),
                ("Eklenecek metin", change.exact, act(Act::Exact(true))),
            ];
            let all = plan.count == plan.excerpts.len();
            let title = if all {
                "Seçimi kaldır"
            } else {
                "Hepsini seç"
            };
            let count = format!("{} / {} seçili", plan.count, plan.excerpts.len());
            let head = row![
                segmented(views, c),
                space().width(Fill),
                small(count, c.muted),
                press(title, Look::Outline, Some(act(Act::All(!all))))
            ];
            let list: El = if change.exact {
                let words = if plan.count == 0 {
                    "Hiç mesaj seçili değil. Yalnızca kendi mesajın gider."
                } else {
                    plan.prefix.trim_end()
                };
                // Exactly what is sent, so it does not look like prose.
                let words = iced_selection::text(words)
                    .size(12.5)
                    .line_height(1.5)
                    .font(crate::theme::mono())
                    .wrapping(text::Wrapping::WordOrGlyph);
                container(words.style(ink(c.fg)).width(Fill))
                    .padding([6, 8])
                    .into()
            } else {
                let rows = plan.excerpts.iter().enumerate();
                Column::with_children(rows.map(|(i, e)| self.excerpt(e, act(Act::Toggle(i)), c)))
                    .into()
            };
            let list = container(scroll_beside(list, 4.).height(room))
                .padding(5)
                .style(move |_| surface(c.sunken, c.edge, 10.));
            column![head.spacing(10).align_y(Center), list].spacing(10)
        });
        let none = plan
            .excerpts
            .is_empty()
            .then(|| small("Bu sohbette aktarılabilecek mesaj yok.", c.muted));
        let verb = match (&change.dir, &change.start) {
            (Some(_), _) => "sürdür",
            (_, Some(_)) => "aç",
            _ => "geç",
        };
        let go = |with| Some(act(Act::Go(with)));
        let with = (!plan.excerpts.is_empty()).then(|| {
            let go = go(true).filter(|_| plan.count > 0);
            // As wide as for all of them, so the others stay where they are.
            let widest = with_messages(plan.excerpts.len(), verb);
            press_as(with_messages(plan.count, verb), &widest, Look::Primary, go)
        });
        let without = if with.is_some() {
            Look::Outline
        } else {
            Look::Primary
        };
        let title = match &change.dir {
            Some(_) => "Proje klasöründe sürdür".into(),
            None if change.start.is_some() => crate::branch::HERE.into(),
            None => format!("{} geç", to_name(to)),
        };
        let dialog = Dialog {
            sign: mark(to.provider(), 18., c),
            title,
            body: column![
                what,
                messages,
                none,
                missing.map(|words| small(words, c.muted)),
                warning.map(|words| notice("warn", c.gold, words, c)),
                small(facts, c.muted)
            ],
            bar: row![
                press("Vazgeç", Look::Outline, Some(Msg::Escape)),
                press(format!("Mesajsız {verb}"), without, go(false)),
                with
            ],
            width: 640.,
            leave: Msg::Escape,
        };
        Some(self.dialog(dialog, c))
    }
    fn excerpt<'a>(&'a self, e: &'a Excerpt, msg: Msg, c: Ink) -> El<'a> {
        let who = if huddlemux_core::chat::recap(&e.text) {
            "Özet"
        } else if e.user {
            "Sen"
        } else {
            short_name(self.current().chat.connection)
        };
        let who = text(who).size(12.5).font(weight(Weight::Medium));
        let shade = if e.selected { c.fg } else { c.muted };
        let words = crate::lang::own(shortened(&e.text));
        let line = row![
            container(tick(e.selected.then_some("check"), true, c)).padding([1, 0]),
            container(who.color(c.muted)).width(76),
            words.size(13).line_height(1.4).color(shade).width(Fill)
        ];
        let face = button(line.spacing(9))
            .padding([7, 8])
            .width(Fill)
            .on_press(msg.clone())
            .style(|theme, status| control(theme, status, false));
        crate::layer::focusable(face.into(), msg)
    }
}
fn with_messages(count: usize, go: &str) -> String {
    match count {
        0 => format!("Mesajlarla {go}"),
        n => format!("{n} mesajla {go}"),
    }
}
