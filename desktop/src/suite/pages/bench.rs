//! How long the checks took, and which of two commands is faster.
use super::prelude::*;
use crate::suite::intel_ui::IntelAct;
use huddlemux_core::intelligence::bench;
use iced::widget::column;

fn msg(act: IntelAct) -> Msg {
    Act::Intel(act).into()
}
fn seconds(ms: u64) -> String {
    let told = format!("{:.2} sn", ms as f64 / 1000.);
    match crate::lang::english() {
        true => told.replace("sn", "s"),
        false => told.replace('.', ","),
    }
}

impl App {
    pub(in crate::suite) fn bench_page(&self, c: Ink) -> Page<'_> {
        let st = &self.extra.suite.intel;
        let command = |title, example: &str, value: &str, on: fn(String) -> IntelAct| {
            let input = field(example, value).on_input(move |s| msg(on(s)));
            labelled(title, input, None, c)
        };
        let both = vec![
            command(
                "Birinci komut",
                "Örnek: npm test",
                &st.bench_a,
                IntelAct::BenchA,
            ),
            command(
                "İkinci komut",
                "Örnek: npx vitest run",
                &st.bench_b,
                IntelAct::BenchB,
            ),
        ];
        let words = format!(
            "İki komut proje klasöründe sırayla {} kez çalışır.",
            bench::ROUNDS
        );
        let mut body = column![form(
            [Some(beside(self.tool_room(), both)), Some(hint(words, c))],
            c
        )];
        if !st.wrong.is_empty() {
            body = body.push(trouble(st.wrong.clone(), None, c))
        }
        if st.busy {
            body = body.push(waits("Komutlar çalışıyor…", c))
        } else if !st.bench.is_null() {
            body = body.push(self.race(c))
        }
        let ready = !st.busy
            && ![&st.bench_a, &st.bench_b]
                .iter()
                .any(|s| s.trim().is_empty());
        let race = ready.then(|| msg(IntelAct::BenchRun));
        Page::new(body.push(self.bench_runs(c)))
            .refresh(msg(IntelAct::Show(DialogKind::Bench)), st.asked > 0)
            .action(press("Karşılaştır", Look::Primary, race))
    }
    fn race(&self, c: Ink) -> El<'_> {
        let st = &self.extra.suite.intel;
        let took = |side: &str| st.bench[side]["avg_ms"].as_u64().unwrap_or(0);
        let well = |side: &str| st.bench[side]["ok"] == true;
        let faster =
            |one: &str, other: &str| well(one) && (!well(other) || took(one) < took(other));
        let line = |side: &str, other: &str, command: &str| {
            let (sign, tone) = match (well(side), faster(side, other)) {
                (false, _) => ("close", c.red),
                (_, true) => ("check", c.success),
                _ => ("clock", c.muted),
            };
            let words = match well(side) {
                true => seconds(took(side)),
                false => crate::lang::say("Hata verdi").into_owned(),
            };
            let item = Item::code(command.to_owned()).sign(sign, tone);
            let end = crate::lang::own(words).size(13.5).color(tone);
            item.end(end).view(c)
        };
        let same = match st.bench["same_output"] == true {
            true => "İki komut da aynı çıktıyı verdi.",
            false => "Komutların çıktıları farklı.",
        };
        let lines = [line("a", "b", &st.bench_a), line("b", "a", &st.bench_b)];
        column![part("Ortalama süre", None, lines, c), hint(same, c)]
            .spacing(8)
            .into()
    }
    /// The runs of the tool that works until the test passes.
    fn bench_runs(&self, c: Ink) -> El<'_> {
        let st = &self.extra.suite.intel;
        if st.build_samples.is_empty() {
            let words = "“Testi geçene kadar düzelt” aracının çalıştırdığı komutların süreleri burada birikir.";
            return hint(words, c);
        }
        let slower = (!st.build_note.is_empty())
            .then(|| told("warn", c.gold, st.build_note.clone(), None, c));
        let all = st.build_samples.iter().take(8).map(|(command, ms, ok)| {
            let (sign, tone) = if *ok {
                ("check", c.success)
            } else {
                ("close", c.red)
            };
            let end = crate::lang::own(seconds(*ms)).size(13).color(c.muted);
            Item::code(command.clone())
                .sign(sign, tone)
                .end(end)
                .view(c)
        });
        column![slower, part("Son test süreleri", None, all, c)]
            .spacing(10)
            .into()
    }
}
