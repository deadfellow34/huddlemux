//! One step of a chain: who does what, when, where and up to which limit.
use super::{ghost::review_view, prelude::*};
use crate::{
    suite::automation::{ENGINES, Flow, GATES, MISSING_COST, PipeStep, Rule, SHARES},
    view::provider_name,
};
use iced::widget::column;
use std::sync::Arc;

/// The fields of a step by the number that `Flow::Text` knows them by.
const ROLE: u8 = 0;
const TASK: u8 = 1;
const MODEL: u8 = 2;
const EFFORT: u8 = 3;
const MINUTES: u8 = 4;
const DOLLARS: u8 = 5;
const TOKENS: u8 = 6;
const SETUP: u8 = 7;

fn typed<'a>(i: usize, key: u8, title: &'a str, example: &str, value: &str, c: Ink) -> El<'a> {
    let input = field(example, value).on_input(move |s| Flow::Text(i, key, s).into());
    labelled(title, input, None, c)
}

impl App {
    /// The page of the step that is changed or looked at.
    pub(super) fn flow_part(&self, c: Ink) -> Option<Page<'_>> {
        let p = &self.extra.suite.pipeline;
        if p.running {
            return None;
        }
        if let Some(page) = self.flow_changes(c) {
            return Some(page);
        }
        let i = p.flow.edit?;
        let step = p.steps.get(i)?;
        let rule = p.flow.settings.get(i).cloned().unwrap_or_default();
        let wrong = rule.bounds().err().map(|why| trouble(why, None, c));
        let limits = column![
            crate::kit::heading("Sınırlar", c),
            self.flow_limits(i, &rule, c)
        ];
        let body = column![
            self.flow_what(i, step, c),
            (i > 0).then(|| self.flow_when(i, c)),
            self.flow_where(i, step, c),
            limits.spacing(8),
            wrong
        ];
        let remove = (p.steps.len() > 1).then(|| Flow::Remove(i).into());
        let title = format!("{}. {}", i + 1, step.role);
        let page = Page::new(body).part(title, Flow::Edit(i));
        Some(page.action(press("Adımı sil", Look::Remove, remove)))
    }
    fn flow_what(&self, i: usize, step: &PipeStep, c: Ink) -> El<'_> {
        let names = ENGINES.map(|agent| provider_name(agent.provider()));
        let on = move |name: &str| {
            let agent = names.iter().position(|one| *one == name);
            Flow::Agent(i, agent.unwrap_or_default()).into()
        };
        let now = provider_name(step.conn.provider());
        let agent = pick(names.to_vec(), Some(now), on, c);
        let role = typed(i, ROLE, "Adı", "Örnek: İncele", &step.role, c);
        let example = "Örnek: Değişiklikleri incele ve hataları yaz";
        let task = typed(i, TASK, "Ne yapacak?", example, &step.instruction, c);
        let first = beside(self.tool_room(), vec![role, name("Asistan", agent, c)]);
        form([Some(first), Some(task)], c)
    }
    fn flow_limits(&self, i: usize, rule: &Rule, c: Ink) -> El<'_> {
        let room = self.tool_room();
        let one = |at, title, empty, value: &str| typed(i, at, title, empty, value, c);
        let limits = vec![
            one(MINUTES, "En çok dakika", "Sınırsız", &rule.minutes),
            one(DOLLARS, "En çok dolar", "Sınırsız", &rule.dollars),
            one(TOKENS, "En çok token", "Sınırsız", &rule.tokens),
        ];
        let usual = "Asistanın varsayılanı";
        let model = vec![
            one(MODEL, "Model", usual, &rule.model),
            one(EFFORT, "Düşünme düzeyi", usual, &rule.effort),
        ];
        let priced = huddlemux_core::hud::estimate(rule.model.trim(), Default::default()).is_some();
        let strict = (!rule.dollars.is_empty() && !priced).then(|| {
            let toggle = switch(rule.strict, Flow::Strict(i).into(), c);
            setting("Fiyat bilinmiyorsa duraklat", MISSING_COST, toggle, c)
        });
        let rows = [
            Some(beside(room, limits)),
            Some(beside(room, model)),
            strict,
        ];
        form(rows, c)
    }
    fn flow_when(&self, i: usize, c: Ink) -> El<'_> {
        let rule = self.extra.suite.pipeline.flow.settings.get(i).cloned();
        let rule = rule.unwrap_or_default();
        let together = setting(
            "Önceki adımla aynı anda",
            "İkisi de aynı girdiyle başlar.",
            switch(rule.parallel, Flow::Parallel(i).into(), c),
            c,
        );
        let at = |all: [&'static str; 3], one: &str| {
            all.iter().position(|name| *name == one).unwrap_or_default() as u8
        };
        let gate = GATES[usize::from(rule.gate.min(2))];
        let gate = pick(
            GATES.to_vec(),
            Some(gate),
            move |one: &str| Flow::Gate(i, at(GATES, one)).into(),
            c,
        );
        let share = SHARES[usize::from(rule.share.min(2))];
        let share = pick(
            SHARES.to_vec(),
            Some(share),
            move |one: &str| Flow::Share(i, at(SHARES, one)).into(),
            c,
        );
        let alone = (!rule.parallel).then(|| {
            [
                setting("Ne zaman başlasın", "", container(gate).align_right(230), c),
                setting(
                    "Önceki adımdan ne alsın",
                    "Özet en çok 2.000 karakterdir.",
                    container(share).align_right(230),
                    c,
                ),
            ]
        });
        let all = std::iter::once(together).chain(alone.into_iter().flatten());
        let limit = self.extra.suite.pipeline.flow.limit;
        let limits = [("1", 1), ("2", 2), ("3", 3), ("4", 4)]
            .map(|(title, n)| (title, n == limit, Flow::Limit(n).into()));
        let limit = rule.parallel.then(|| {
            let words = "Zincirin tamamı için geçerlidir.";
            setting("Aynı anda en çok kaç adım", words, segmented(limits, c), c)
        });
        part("Sırası", None, all.chain(limit), c)
    }
    fn flow_where(&self, i: usize, step: &PipeStep, c: Ink) -> Option<El<'_>> {
        let g = &self.extra.suite.pipeline.flow;
        let rule = g.settings.get(i).cloned().unwrap_or_default();
        let target = self.automation_project(self.current());
        if target.space.is_some() && !rule.isolated {
            return None;
        }
        let alone = setting(
            "Projenin ayrı bir kopyasında çalışsın",
            "Son commit’ten yeni bir dal ve klasör açılır, commit’lemediklerin taşınmaz. Kopya kendiliğinden birleşmez.",
            switch(rule.isolated, Flow::Isolate(i).into(), c),
            c,
        );
        let setup = rule.isolated.then(|| {
            typed(
                i,
                SETUP,
                "Kopyada önce çalışacak komut",
                "Örnek: npm ci",
                &rule.setup,
                c,
            )
        });
        let approve = (rule.isolated && !rule.setup.trim().is_empty()).then(|| {
            let on = rule.approval.as_ref() == Some(&target);
            setting(
                "Bu komutun çalışmasına izin ver",
                "Komut senin yetkilerinle çalışır ve en çok 5 dakika sürer.",
                switch(on, Flow::ApproveSetup(i).into(), c),
                c,
            )
        });
        let mine = rule.checkout.as_ref().filter(|(owner, _)| *owner == target);
        let last = (!rule.receipt.is_empty()).then(|| {
            let see = mine.map(|_| Flow::Inspect(i).into());
            let see = see.map(|see| press_small("Değişiklikler", Look::Outline, Some(see)));
            Item::new("Son kopya")
                .sign("branch", if step.failed { c.red } else { c.muted })
                .own_note(rule.receipt.clone(), c)
                .maybe(see)
                .view(c)
        });
        let all = [Some(alone), setup, approve, last].into_iter().flatten();
        Some(part("Çalışacağı yer", None, all, c))
    }
    /// What the copy of a step changed.
    fn flow_changes(&self, c: Ink) -> Option<Page<'_>> {
        let g = &self.extra.suite.pipeline.flow;
        let job = g.inspection.as_ref()?;
        let of = |rule: &crate::suite::automation::Rule| {
            let tree = rule.checkout.as_ref().map(|(_, tree)| tree);
            tree.is_some_and(|tree| Arc::ptr_eq(tree, &job.tree))
        };
        let i = g.settings.iter().position(of)?;
        let step = self.extra.suite.pipeline.steps.get(i)?;
        let title = format!("{} · {}", step.role, crate::lang::say("Değişiklikler"));
        let body = match &job.result {
            None => column![waits("Kopya okunuyor…", c)],
            Some(Err(why)) => {
                let again =
                    press_small("Yeniden dene", Look::Outline, Some(Flow::Inspect(i).into()));
                column![trouble(why.clone(), Some(again), c)]
            }
            Some(Ok(review)) => review_view(review, self.tool_room(), c),
        };
        Some(Page::new(body).part(title, Flow::Shut))
    }
}
