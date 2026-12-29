//! The last errors in a log of the project or of a container.
use super::prelude::*;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn logs_page(&self, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pro;
        let kinds = [
            ("Dosya", !p.log_docker, Act::LogDocker(false).into()),
            (
                "Docker konteyneri",
                p.log_docker,
                Act::LogDocker(true).into(),
            ),
        ];
        let (title, example) = match p.log_docker {
            true => ("Konteynerin adı", "Örnek: web-1"),
            false => ("Proje klasöründeki günlük dosyası", "Örnek: logs/app.log"),
        };
        let source = field(example, &p.log_source)
            .on_input(|s| Act::LogSource(s).into())
            .on_submit(Act::LogScan.into());
        let fields = [
            Some(name("Nerede aransın", segmented(kinds, c), c)),
            Some(labelled(title, source, None, c)),
        ];
        let answer = if !p.wrong.is_empty() {
            trouble(p.wrong.clone(), None, c)
        } else if p.log_busy {
            waits("Günlük okunuyor…", c)
        } else if p.log_clean {
            let words = "Hata bulunamadı. Günlüğün yalnızca son bölümüne bakıldı.";
            told("check", c.success, words, None, c)
        } else if p.log_output.is_empty() {
            let words = "Bir günlük seç. İçindeki son hatalar burada görünür, tek tıkla mesajına ekleyebilirsin.";
            nothing("bug", words, None, c)
        } else {
            let title = crate::kit::heading("Bulunan hatalar", c);
            let found = output(p.log_output.clone(), self.tool_height() * 0.7, c);
            column![title, found].spacing(8).into()
        };
        let ready = !p.log_busy && !p.log_source.trim().is_empty();
        let found = !p.log_output.is_empty();
        let scan = ready.then(|| Act::LogScan.into());
        let look = if found { Look::Raised } else { Look::Primary };
        let send = || {
            press(
                "Mesaja ekle",
                Look::Primary,
                Some(Act::LogSendToChat.into()),
            )
        };
        Page::new(column![form(fields, c), answer])
            .action(press("Hataları bul", look, scan))
            .maybe(found.then(send))
    }
}
