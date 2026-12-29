//! The question before a chat goes back to a message, and the line over the box after it.
use super::{Act, Open, To};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    branch::told,
    dialog::Dialog,
    fit::fit,
    kit::{Look, notice, press},
    theme::Ink,
    touched::{Shown, staying},
    view::{El, cut, glyph, small},
};
use iced::widget::{Column, row};

const STAYS: &str = "Sohbet, bu mesajı yazmadan önceki yerinden yeni bir sohbette sürer ve mesajın kutuya gelir. Eski sohbet olduğu gibi kalır.";
const QUOTED: &str =
    "Asistan tam bu noktaya dönemiyor, önceki mesajlar yeni sohbete alıntı olarak eklenir.";
const NOT: &str = "Commit’ler, dallar, proje klasörünün dışındaki dosyalar ve çalıştırılmış komutların sonuçları geri alınmaz. Önce anlık görüntü alınır, dönüşü sonra geri alabilirsin.";
const SAME: &str = "Dosyalar zaten o andaki halinde.";
const NONE: &str = "Bu mesajdan sonra değişen dosya yok.";
const AGAIN: &str = "Dosyalar dönüşten önceki haline gelir ve eski sohbet açılır.";
/// Room that the words take over and under the list.
const ROOM: f32 = 190.;

fn words<'a>(words: impl Into<String>, c: Ink) -> El<'a> {
    let words = text(words.into()).size(13).line_height(1.45);
    words.color(c.muted).into()
}
impl To {
    /// Answers that nobody can take back.
    fn lacks(&self) -> Option<String> {
        let count = self.later.missing;
        let why = self.later.why.as_deref().unwrap_or_default();
        let words = format!(
            "{count} yanıtın değişiklik kaydı yok. Değiştirdikleri dosyalar olduğu gibi kalır. {why}"
        );
        (count > 0).then(|| words.trim_end().to_owned())
    }
}
impl Open {
    fn shown(&self) -> Option<&Shown> {
        Some(&self.plan.as_ref()?.as_ref().ok()?.shown)
    }
}
impl App {
    pub(crate) fn return_form(&self, c: Ink) -> Option<El<'_>> {
        let open = self.asked_return()?;
        let body = self.return_body(open, c);
        let leave = || Msg::from(Act::Leave);
        let rest = !open.looks && !open.runs;
        let go = |files| rest.then(|| Act::Go(files).into());
        let some = open.shown().is_some_and(|plan| plan.count > 0);
        let not = press("Vazgeç", Look::Outline, (!open.runs).then(leave));
        // Without files there is nothing to choose.
        let alone = match open.plan {
            None => "Buraya dön",
            Some(_) => "Yalnız sohbet",
        };
        let (title, bar) = match &open.to {
            Some(_) if some || open.looks => (
                "Bu mesaja dönülsün mü?",
                row![
                    not,
                    press("Yalnız sohbet", Look::Outline, go(false)),
                    press("Buraya dön", Look::Danger, go(true))
                ],
            ),
            Some(_) => (
                "Bu mesaja dönülsün mü?",
                row![not, press(alone, Look::Primary, go(false))],
            ),
            None if some || open.looks => (
                "Dönüş geri alınsın mı?",
                row![not, press("Geri al", Look::Danger, go(true))],
            ),
            None => (
                "Dönüş geri alınamıyor",
                row![press("Kapat", Look::Primary, Some(leave()))],
            ),
        };
        let dialog = Dialog {
            sign: glyph("undo", c.fg, 18.),
            title: title.into(),
            body,
            bar,
            width: 580.,
            leave: leave(),
        };
        Some(self.dialog(dialog, c))
    }
    fn return_body<'a>(&'a self, open: &'a Open, c: Ink) -> Column<'a, Msg> {
        let mut body = Column::new();
        match &open.to {
            Some(to) => {
                let first = to.text.trim().lines().next().unwrap_or_default();
                let quote = fit(format!("“{}”", cut(first, 90))).size(13.).color(c.fg);
                body = body.push(quote).push(words(STAYS, c));
                if !to.knows && !open.looks {
                    body = body.push(words(QUOTED, c))
                }
            }
            None => body = body.push(words(AGAIN, c)),
        }
        body = match &open.plan {
            _ if open.looks => body.push(small("Değişen dosyalara bakılıyor…", c.muted)),
            Some(Err(why)) => body.push(notice("warn", c.gold, why, c)),
            Some(Ok(plan)) if plan.shown.count == 0 && plan.shown.stay == 0 => {
                body.push(words(SAME, c))
            }
            Some(Ok(plan)) => {
                let stay = staying(&plan.shown);
                let stay = stay.map(|words| text(words).size(13).line_height(1.45).color(c.gold));
                body.push(stay)
                    .push(self.plan_list(&plan.shown, false, ROOM, c))
            }
            None if open.to.as_ref().is_some_and(|to| to.later.missing == 0) => {
                body.push(words(NONE, c))
            }
            None => body,
        };
        let lacks = open.to.as_ref().and_then(To::lacks);
        body = body.push(lacks.map(|why| text(why).size(13).line_height(1.45).color(c.gold)));
        if open.runs {
            return body.push(small("Dosyalar yazılıyor…", c.muted));
        }
        let some = open.shown().is_some_and(|plan| plan.count > 0);
        body.push((some && open.to.is_some()).then(|| words(NOT, c)))
    }
    /// Above the message box of the chat that came of a return, until its first message.
    pub(crate) fn returned_line(&self, c: Ink) -> Option<El<'static>> {
        let one = self.return_of(self.current().id)?;
        let mut words = format!("{} dosya bu mesajdan önceki haline döndü.", one.count);
        if one.stay > 0 {
            words += &format!(" {} dosya aynı kaldı.", one.stay)
        }
        let back = one.turn.kept.then(|| {
            let act = (!self.returned.writes()).then(|| Act::Again(one.tab).into());
            press("Dönüşü geri al", Look::Outline, act)
        });
        Some(told("undo", words, back, c))
    }
}
