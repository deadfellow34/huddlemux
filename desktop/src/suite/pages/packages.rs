//! New packages since the last commit, and what is odd about them.
use super::prelude::*;
use crate::suite::intel_ui::IntelAct;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn packages_page(&self, c: Ink) -> Page<'_> {
        let st = &self.extra.suite.intel;
        let again: Msg = Act::Intel(IntelAct::Show(DialogKind::Packages)).into();
        let body = match (st.dep_warnings.is_empty(), st.wrong.is_empty()) {
            _ if st.asked > 0 => waits("Paket dosyaları okunuyor…", c),
            (_, false) => {
                let again = press_small("Yeniden dene", Look::Outline, Some(again.clone()));
                trouble(st.wrong.clone(), Some(again), c)
            }
            (true, _) => {
                let words = "Son commit’ten beri yeni paket eklenmemiş.";
                nothing("check", words, None, c)
            }
            (false, _) => {
                let all = st.dep_warnings.iter().map(|one| package(one, c));
                part("Son commit’ten beri eklenenler", None, all, c)
            }
        };
        let words = "Cargo.toml, package.json, pyproject.toml, requirements.txt ve go.mod dosyalarına bakılır.";
        Page::new(column![body, hint(words, c)]).refresh(again, st.asked > 0)
    }
}

type Warning = (String, String, String, String);
fn package<'a>((file, name, severity, why): &Warning, c: Ink) -> El<'a> {
    let (sign, tone, words) = match severity.as_str() {
        "high" => ("warn", c.red, "Riskli"),
        "med" => ("info", c.gold, "Dikkat"),
        _ => ("plus", c.muted, "Yeni"),
    };
    Item::own(name.clone())
        .sign(sign, tone)
        .own_note(format!("{file} · {}", crate::lang::say(why)), c)
        .state(words, tone)
        .view(c)
}
