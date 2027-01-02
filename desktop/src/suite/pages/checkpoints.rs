//! Copies of the files as they are now, and the way back to one of them.
use super::prelude::*;
use huddlemux_core::time;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn checkpoint_page(&self, c: Ink) -> Page<'_> {
        let suite = &self.extra.suite;
        let auto = self.prefs.auto_checkpoint;
        let auto = setting(
            "Her mesajdan önce kendiliğinden al",
            "Bir yanıt dosyaları bozarsa öncesine dönersin.",
            switch(auto, Act::CpAuto(!auto).into(), c),
            c,
        );
        let label = field("İstersen bir ad ver", &suite.checkpoint_label)
            .on_input(|s| Act::CpLabel(s).into())
            .on_submit(Act::CpCapture.into());
        let list: El<'_> = if !suite.checkpoints.is_empty() {
            let all = suite.checkpoints.iter();
            part(
                "Yedekler",
                Some(count(suite.checkpoints.len(), c)),
                all.map(|point| self.checkpoint_row(point, c)),
                c,
            )
        } else if suite.checkpoint_busy {
            waits("Yedekler okunuyor…", c)
        } else {
            let words = "Henüz yedek yok. İlkini aşağıdaki düğmeyle al.";
            nothing("archive", words, None, c)
        };
        let words = "Geri almadan önce şimdiki hal de yedeklenir. Sonradan eklenen dosyalar silinmez, Git geçmişi değişmez.";
        let take = (!suite.checkpoint_busy).then(|| Act::CpCapture.into());
        let body = column![
            rows([auto], c),
            form([Some(labelled("Yeni yedeğin adı", label, None, c))], c),
            list,
            hint(words, c)
        ];
        Page::new(body)
            .refresh(Act::CpRefresh, suite.checkpoint_busy)
            .action(press("Şimdi yedekle", Look::Primary, take))
    }
    fn checkpoint_row<'a>(&self, point: &huddlemux_core::checkpoint::Checkpoint, c: Ink) -> El<'a> {
        let suite = &self.extra.suite;
        let sure = suite.checkpoint_sure.as_ref() == Some(&point.id);
        let back = (!suite.checkpoint_busy).then(|| Act::CpRestore(point.id.clone()).into());
        let (title, look) = match sure {
            true => ("Eminim, geri al", Look::Danger),
            false => ("Geri al", Look::Outline),
        };
        let ago = time::ago(time::now().saturating_sub(point.at));
        let note = match point.told_missing() {
            missing if missing.is_empty() => ago,
            missing => format!("{ago} · {missing}"),
        };
        Item::own(point.label.clone())
            .sign("archive", c.muted)
            .note(note, c)
            .act(press_small(title, look, back))
            .view(c)
    }
}
