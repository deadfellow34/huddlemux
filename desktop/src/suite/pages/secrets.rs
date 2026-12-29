//! Passwords and keys that would go out with the next commit or with a message.
use super::prelude::*;
use crate::{
    dialog::Dialog,
    extra,
    suite::{SendRoute, pro_ui::StagedScan},
    view::glyph,
};
use huddlemux_core::git::leaks::Staged;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn secrets_page(&self, c: Ink) -> Page<'_> {
        let here = self.panel_key(&self.extra.suite.staged_request).is_some();
        let scan = || Some(Act::SecretScanStaged.into());
        let body = match &self.extra.suite.pro.staged {
            StagedScan::Failed(why) => {
                let again = press_small("Yeniden dene", Look::Outline, scan());
                let words = format!("Taranamadı. {}", crate::lang::say(why));
                column![trouble(words, Some(again), c)]
            }
            StagedScan::Seen(seen) if here => staged(seen, c),
            StagedScan::Runs(_) if here => column![waits("Değişiklikler taranıyor…", c)],
            _ => {
                let words = "Commit’e hazırlanan değişiklikler henüz taranmadı.";
                column![nothing("shield", words, None, c)]
            }
        };
        let words = "Commit’e hazırladığın satırlarda parola, API anahtarı ve özel anahtar aranır. Mesajların da göndermeden önce taranır. Hiçbir şey bilgisayardan çıkmaz.";
        let runs = here && matches!(self.extra.suite.pro.staged, StagedScan::Runs(_));
        let scan = scan().filter(|_| !runs);
        Page::new(body.push(hint(words, c))).action(press("Şimdi tara", Look::Primary, scan))
    }

    /// A message that holds something secret waits for a decision.
    pub(in crate::suite) fn held_back(&self, c: Ink) -> El<'_> {
        let p = &self.extra.suite.pro;
        // What goes into a running answer cannot be written anew.
        let redact = p.pending_send.as_ref().is_some_and(|send| {
            !matches!(
                send.route,
                SendRoute::Into(_) | SendRoute::Interrupt(Some(_))
            )
        });
        let found = p.secret_findings.iter().map(|one| {
            let first = one.line;
            let line = format!("Satır {first}");
            let words = format!("{} · {}", crate::lang::say(&line), one.snippet);
            Item::new(one.kind)
                .sign("warn", c.gold)
                .own_note(words, c)
                .view(c)
        });
        let anyway = Some(Act::SecretSendAnyway.into());
        let masked = || {
            press(
                "Maskele ve gönder",
                Look::Primary,
                Some(Act::SecretRedactAndSend.into()),
            )
        };
        let words = "Mesajında asistana gitmemesi gereken bir şey olabilir. Maskelersen bu bölümler çıkarılır.";
        self.dialog(
            Dialog {
                sign: glyph("shield", c.gold, 18.),
                title: "Mesajda gizli bilgi olabilir".into(),
                body: column![hint(words, c), rows(found, c)],
                bar: row![
                    press("Vazgeç", Look::Outline, Some(extra::Act::Leave.into())),
                    press("Yine de gönder", Look::Outline, anyway),
                    redact.then(masked)
                ],
                width: 560.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

fn staged<'a>(seen: &Staged, c: Ink) -> Column<'a, Msg> {
    let (sign, words, tone) = match (seen.leaks.len(), seen.files) {
        (0, 0) if seen.skipped == 0 => {
            let words = "Commit’e hazırlanan değişiklik yok.";
            return column![nothing("shield", words, None, c)];
        }
        (0, files) if seen.cut || seen.skipped > 0 => {
            let words = format!("Okunan {files} dosyada gizli bilgi bulunmadı.");
            ("info", words, c.muted)
        }
        (0, files) => {
            let words = format!("{files} dosyanın eklenen satırlarında gizli bilgi bulunmadı.");
            ("check", words, c.success)
        }
        (n, _) => ("warn", format!("{n} olası gizli bilgi bulundu."), c.red),
    };
    let found = seen.leaks.iter().map(|leak| {
        Item::code(format!("{}:{}", leak.file, leak.line))
            .sign("warn", c.red)
            .own_note(leak.hint.clone(), c)
            .state(leak.kind.clone(), c.muted)
            .view(c)
    });
    let found = (!seen.leaks.is_empty()).then(|| part("Bulunanlar", None, found, c));
    let skipped = (seen.skipped > 0).then(|| {
        let words = format!("{} ikili dosyanın içine bakılmadı.", seen.skipped);
        hint(words, c)
    });
    let cut = seen.cut.then(|| {
        let words = "Değişiklik çok büyük olduğu için tamamı taranmadı.";
        told("info", c.gold, words, None, c)
    });
    column![told(sign, tone, words, None, c), found, cut, skipped]
}
