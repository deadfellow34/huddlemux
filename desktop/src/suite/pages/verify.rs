//! The test after every answer. While it fails, the assistant gets the error back.
use super::prelude::*;
use crate::suite::automation::Flow;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn verify_page(&self, c: Ink) -> Page<'_> {
        let v = &self.extra.suite.verify;
        let project = self.automation_project(self.current());
        let here = v.project.as_ref() == Some(&project);
        let running = v.active.is_some();
        let on = v.enabled && here;
        let command = if here { v.command.as_str() } else { "" };
        let input = field("Örnek: npm test", command)
            .on_input_maybe((!running).then_some(|s| Act::VerifyCmd(s).into()));
        let tries = [("0", 0u8), ("1", 1), ("2", 2), ("3", 3), ("4", 4), ("5", 5)];
        let tries = tries.map(|(title, n)| {
            let chosen = v.max_retries.unwrap_or(1) == n;
            (title, chosen, Act::VerifyRetries(n).into())
        });
        let empty = command.trim().is_empty();
        let words = match empty {
            true => "Önce test komutunu yaz.",
            false => "Bu projedeki her yanıttan sonra komut çalışır.",
        };
        let settings = [
            setting(
                "Her yanıttan sonra çalıştır",
                words,
                switch(on, Act::VerifyToggle(!on).into(), c),
                c,
            ),
            setting(
                "Hata olursa en çok kaç kez düzeltsin",
                "Test geçmezse hatanın çıktısı asistana yeni bir mesaj olarak gider ve token harcar.",
                segmented(tries, c),
                c,
            ),
        ];
        let test = form([Some(labelled("Test komutu", input, None, c))], c);
        let body = column![test, rows(settings, c), self.verify_result(c)];
        let stop = (here && v.cancel.is_some())
            .then(|| press("Durdur", Look::Danger, Some(Act::VerifyStop.into())));
        let run = (!empty && !running).then(|| Act::VerifyRunNow.into());
        Page::new(body)
            .maybe(stop)
            .action(press("Şimdi çalıştır", Look::Primary, run))
    }
    /// How the last run ended, and whether the files are still those that it saw.
    fn verify_result(&self, c: Ink) -> Option<Column<'_, Msg>> {
        let v = &self.extra.suite.verify;
        let project = self.automation_project(self.current());
        let mine = v.project.as_ref() == Some(&project);
        let active = v.active.as_ref();
        if active.is_some_and(|run| mine || run.project == project) {
            return Some(column![waits("Test çalışıyor…", c)]);
        }
        let tested = v.result_for(&project)?;
        let e = &v.evidence;
        let look = e.before.is_some().then(|| {
            let look = Some(Flow::Refresh.into());
            press_small("Hâlâ geçerli mi?", Look::Outline, look)
        });
        let (sign, tone, words) = match (v.last_ok == Some(true), e.before == e.current) {
            (true, true) => ("check", c.success, "Test geçti."),
            (true, false) => (
                "info",
                c.gold,
                "Test geçmişti ama dosyalar o zamandan beri değişti. Yeniden çalıştır.",
            ),
            (false, _) => ("close", c.red, "Test geçmedi."),
        };
        // A step of a chain has tested its own copy. That says nothing about the project.
        let copy =
            (*tested != project).then(|| hint(format!("Çalıştığı kopya: {}", tested.dir), c));
        let words = match (v.last_ok == Some(true), copy.is_some()) {
            (true, true) => "Bir adımın testi kendi kopyasında geçti.",
            (false, true) => "Bir adımın testi kendi kopyasında geçmedi.",
            _ => words,
        };
        let printed = (!v.last_output.trim().is_empty() && v.last_ok != Some(true))
            .then(|| output(v.last_output.clone(), 220., c));
        Some(column![told(sign, tone, words, look, c), copy, printed].spacing(8))
    }
}
