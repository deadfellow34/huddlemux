//! What was decided in the project.
use super::prelude::*;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn decisions_page(&self, c: Ink) -> Page<'_> {
        let suite = &self.extra.suite;
        let ready = suite.decision_input.trim().len() >= 6;
        let new = field(
            "Örnek: Veritabanı olarak SQLite kullanılacak",
            &suite.decision_input,
        )
        .on_input(|s| Act::DecInput(s).into())
        .on_submit(Act::DecAdd.into());
        let auto = suite.auto_decisions;
        let auto = setting(
            "Yanıtlardaki kararları kendiliğinden topla",
            "Asistanın “Karar:” ile başlayan satırları buraya eklenir.",
            switch(auto, Act::DecAuto(!auto).into(), c),
            c,
        );
        let all = &suite.decisions.items;
        let list = match all.is_empty() {
            true => nothing("list", "Bu projede henüz kayıtlı karar yok.", None, c),
            false => {
                let rows = all.iter().rev().map(|one| {
                    let (add, drop) = (Act::DecInject(one.id), Act::DecRemove(one.id));
                    Item::text(one.text.clone())
                        .act(press_small("Mesaja ekle", Look::Outline, Some(add.into())))
                        .act(press_small("Sil", Look::Remove, Some(drop.into())))
                        .view(c)
                });
                part("Kararlar", Some(count(all.len(), c)), rows, c)
            }
        };
        let add = ready.then(|| Act::DecAdd.into());
        Page::new(column![
            form([Some(labelled("Yeni karar", new, None, c))], c),
            list,
            rows([auto], c)
        ])
        .refresh(Act::DecRefresh, false)
        .action(press("Kararı ekle", Look::Primary, add))
    }
}
