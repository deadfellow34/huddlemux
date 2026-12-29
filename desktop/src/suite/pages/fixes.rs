//! Notes about errors that were solved once, to be found when they come back.
use super::prelude::*;
use crate::suite::intel_ui::IntelAct;
use iced::widget::column;

fn msg(act: IntelAct) -> Msg {
    Act::Intel(act).into()
}

impl App {
    pub(in crate::suite) fn fixes_page(&self, c: Ink) -> Page<'_> {
        let st = &self.extra.suite.intel;
        let draft = &st.draft;
        let error = field("Hata metnini veya kodunu yapıştır", &draft.error_query)
            .on_input(|s| msg(IntelAct::ErrorQuery(s)))
            .on_submit(msg(IntelAct::ErrorRecall));
        let error = crate::kit::searching(error, c);
        let find = press("Ara", Look::Outline, Some(msg(IntelAct::ErrorRecall)));
        let find = row![container(error).width(Fill), find]
            .spacing(8)
            .align_y(Center);
        let searched = !draft.error_query.trim().is_empty();
        let fix = field(
            "Örnek: Eksik özelliği Cargo.toml’a ekledim",
            &draft.error_fix_input,
        )
        .on_input(|s| msg(IntelAct::ErrorFixInput(s)));
        let fix = searched.then(|| form([Some(labelled("Bu hatayı ne çözdü?", fix, None, c))], c));
        let list = match (st.recalled_fixes.is_empty(), st.wrong.is_empty()) {
            (_, false) => {
                let again = Some(msg(IntelAct::ErrorRecall));
                let again = press_small("Yeniden dene", Look::Outline, again);
                trouble(st.wrong.clone(), Some(again), c)
            }
            (true, _) if st.asked > 0 => waits("Notlar okunuyor…", c),
            (true, _) => {
                let words = match searched {
                    true => {
                        "Bu hata için not yok. Çözünce aşağıya yaz, bir daha karşına çıkarsa burada bulursun."
                    }
                    false => {
                        "Henüz not yok. Bir hatayı çözünce hata metnini yukarıya yapıştır ve çözümünü kaydet."
                    }
                };
                nothing("bug", words, None, c)
            }
            (false, _) => {
                let all = st.recalled_fixes.iter().map(|one| known(one, c));
                let title = if searched {
                    "Bulunan notlar"
                } else {
                    "Son notlar"
                };
                part(title, None, all, c)
            }
        };
        let ready = searched && !draft.error_fix_input.trim().is_empty();
        let save = ready.then(|| msg(IntelAct::ErrorRecord));
        Page::new(column![find, list, fix]).action(press("Notu kaydet", Look::Primary, save))
    }
}

fn known<'a>((error, fix, repo): &(String, String, String), c: Ink) -> El<'a> {
    Item::text(fix.clone())
        .sign("check", c.success)
        .own_note(format!("{} · {repo}", crate::view::cut(error, 120)), c)
        .view(c)
}
