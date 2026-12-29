//! Rules that every assistant of the project reads, and what their files disagree about.
use super::prelude::*;
use crate::suite::intel_ui::IntelAct;
use iced::widget::column;

/// Who reads a rule, and how the core calls that.
const READERS: [(&str, &str); 4] = [
    ("Tüm asistanlar", "all"),
    ("Codex", "agents"),
    ("Claude Code", "claude"),
    ("Gemini", "gemini"),
];

fn msg(act: IntelAct) -> Msg {
    Act::Intel(act).into()
}

impl App {
    pub(in crate::suite) fn rules_page(&self, c: Ink) -> Page<'_> {
        let st = &self.extra.suite.intel;
        if let Some(review) = &st.review {
            return self.reviewed(review, c);
        }
        let chosen = |key: &str| match st.draft.rule_target.is_empty() {
            true => key == "all",
            false => st.draft.rule_target == key,
        };
        let readers = READERS.map(|(title, key)| {
            let target = IntelAct::RuleTarget(key.to_owned());
            (title, chosen(key), msg(target))
        });
        let rule = field(
            "Örnek: Paketler için her zaman pnpm kullan",
            &st.draft.rule_text,
        )
        .on_input(|s| msg(IntelAct::RuleText(s)))
        .on_submit(msg(IntelAct::RuleSave));
        let fields = [
            Some(labelled("Yeni kural", rule, None, c)),
            Some(name("Kimin için", segmented(readers, c), c)),
        ];
        let words = "Kural AGENTS.md, CLAUDE.md ve GEMINI.md dosyalarına yazılır. Kaydetmeden önce eklenecek satırları görürsün.";
        let ready = !st.busy && !st.draft.rule_text.trim().is_empty();
        let see = ready.then(|| msg(IntelAct::RuleSave));
        let body = column![form(fields, c), hint(words, c), self.rules_apart(c)];
        Page::new(body)
            .refresh(msg(IntelAct::Show(DialogKind::Rules)), st.asked > 0)
            .action(press("Kuralı incele", Look::Primary, see))
    }
    /// Where the files say different things, so that two assistants would work differently.
    fn rules_apart(&self, c: Ink) -> El<'_> {
        let st = &self.extra.suite.intel;
        if !st.wrong.is_empty() {
            let again = msg(IntelAct::Show(DialogKind::Rules));
            let again = press_small("Yeniden dene", Look::Outline, Some(again));
            return trouble(st.wrong.clone(), Some(again), c);
        }
        let seen = st.comparison.as_ref();
        let seen = seen.filter(|(project, _)| *project == self.automation_project(self.current()));
        let Some((_, value)) = seen else {
            return waits("Talimat dosyaları karşılaştırılıyor…", c);
        };
        let line = |item: &'_ serde_json::Value| {
            let title = match item["kind"].as_str()? {
                "manager" => "Farklı paket yöneticileri yazıyor",
                "test" => "Farklı test komutları yazıyor",
                "cwd" => "Farklı çalışma klasörleri yazıyor",
                _ => return None,
            };
            let sources = item["sources"].as_str().unwrap_or_default();
            let item = Item::new(title).sign("warn", c.gold);
            Some(item.own_note(sources, c).view(c))
        };
        let found = value["findings"].as_array().into_iter().flatten();
        let mut found: Vec<_> = found.filter_map(line).collect();
        if found.is_empty() {
            let words = match value["checked"].as_u64().unwrap_or(0) < 2 {
                true => "Karşılaştırılacak ikinci bir talimat dosyası yok.",
                false => "Talimat dosyaları birbiriyle uyumlu.",
            };
            found.push(Item::new(words).sign("check", c.success).view(c))
        }
        part("Dosyalar uyumlu mu?", None, found, c)
    }
}
