//! Several assistants on one task: a chain of steps, the chains that were kept, and one
//! question to all of them.
use super::prelude::*;
use crate::{
    navigation::small_tool,
    suite::{
        automation::{Flow, GATES, MISSING_COST, NO_MATCHING_STAGE, PipeStep, Project},
        pro_ui::CouncilMember,
    },
    view::{provider_name, small},
};
use iced::widget::column;

/// The chains that come along, by the number of each.
const PRESETS: [&str; 3] = ["Planla, yaz, incele", "Yaz, incele", "Araştır, uygula"];
const OWN: &str = "Kendi zincirin";

impl App {
    pub(in crate::suite) fn pipeline_page(&self, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pipeline;
        let now = self.extra.suite.pro.pipe_tab;
        if now == 0
            && let Some(page) = self.flow_part(c)
        {
            return page;
        }
        let tab = |title, n| (title, now == n, Act::PipeTab(n).into());
        let tabs = [
            tab("Zincir", 0),
            tab("Kayıtlı zincirler", 1),
            tab("Hepsine sor", 2),
        ];
        let page = match now {
            1 => self.kept_chains(c),
            2 => self.council_page(c),
            _ => self.chain_page(p.running, c),
        };
        page.top(segmented(tabs, c))
    }

    fn chain_page(&self, running: bool, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pipeline;
        let g = &p.flow;
        let goal = field("Örnek: Giriş sayfasına “Beni hatırla” ekle", &p.prompt)
            .on_input_maybe((!running).then_some(|s| Act::PipePrompt(s).into()));
        let chosen = p.preset.and_then(|n| PRESETS.get(usize::from(n)));
        let on = |title: &str| {
            let at = PRESETS.iter().position(|one| *one == title);
            Act::PipePreset(at.unwrap_or_default() as u8).into()
        };
        let presets = pick(PRESETS.to_vec(), chosen.copied(), on, c);
        let presets = match chosen {
            Some(_) => presets,
            None => row![container(small(OWN, c.muted)), presets]
                .spacing(10)
                .align_y(Center)
                .into(),
        };
        let fields = [
            Some(labelled("Görev", goal, None, c)),
            (!running).then(|| name("Hazır zincir", presets, c)),
        ];
        let add = Some(Flow::Add.into());
        let add = (!running).then(|| press_small("Adım ekle", Look::Outline, add));
        let steps = p
            .steps
            .iter()
            .enumerate()
            .map(|(i, step)| self.chain_step(i, step, c));
        let words = "Her adımın yanıtı sıradaki asistana aktarılır.";
        let body = column![
            self.chain_notes(c),
            form(fields, c),
            part("Adımlar", add, steps, c),
            hint(words, c)
        ];
        let page = Page::new(body);
        if running {
            let pause = (!g.pause && !g.stop).then(|| Flow::Pause.into());
            return page
                .action(press("Adım bitince dur", Look::Raised, pause))
                .action(press("Durdur", Look::Danger, Some(Act::PipeStop.into())));
        }
        let writes = self.project_writable(&self.automation_project(self.current()));
        let start = (writes && !p.prompt.trim().is_empty()).then(|| Act::PipeStart.into());
        page.action(press(
            "Son zinciri getir",
            Look::Raised,
            Some(Flow::Load.into()),
        ))
        .action(press("Başlat", Look::Primary, start))
    }
    /// Why it does not start, or where it stopped.
    fn chain_notes(&self, c: Ink) -> Option<Column<'_, Msg>> {
        let p = &self.extra.suite.pipeline;
        let g = &p.flow;
        let mut notes: Vec<El<'_>> = Vec::new();
        if g.stop && p.running {
            notes.push(waits(crate::app::STOPPING, c))
        } else if g.pause && p.running {
            notes.push(waits("Çalışan adım bitince duracak.", c))
        }
        if g.unpriced {
            notes.push(told("info", c.gold, MISSING_COST, None, c))
        }
        if g.warning {
            let words =
                "Zincirin durumu diske kaydedilemedi. Uygulama kapanırsa kaldığı yer kaybolur.";
            notes.push(trouble(words, None, c))
        }
        if !p.running {
            notes.extend(self.chain_hindrances(c))
        }
        (!notes.is_empty()).then(|| Column::with_children(notes).spacing(8))
    }
    /// Why it would not start, and where the last one stopped.
    fn chain_hindrances(&self, c: Ink) -> Vec<El<'_>> {
        let p = &self.extra.suite.pipeline;
        let g = &p.flow;
        let target = self.automation_project(self.current());
        let closed = (!self.project_writable(&target)).then(|| {
            let words = "Projeye ulaşılamıyor veya yazma izni kapalı.";
            told("shield", c.gold, words, None, c)
        });
        let why = g.blockers.iter().map(|why| trouble(why.clone(), None, c));
        let mut notes: Vec<_> = closed.into_iter().chain(why).collect();
        let mine = |old: &Project| old.storage_key() == target.storage_key();
        let over = p.steps.iter().all(|step| step.done);
        if over || !g.project.as_ref().is_some_and(mine) {
            return notes;
        }
        let Some(first) = g.resume_stage(&p.steps) else {
            notes.push(told("info", c.gold, NO_MATCHING_STAGE, None, c));
            return notes;
        };
        let words = format!("Son zincir {}. adımda durdu.", first + 1);
        let go = (!p.prompt.trim().is_empty()).then(|| Flow::Resume.into());
        let go = press_small("Oradan devam et", Look::Outline, go);
        notes.push(told("info", c.mint, words, Some(go), c));
        notes
    }
    fn chain_step<'a>(&self, i: usize, step: &PipeStep, c: Ink) -> El<'a> {
        let p = &self.extra.suite.pipeline;
        let g = &p.flow;
        let rule = g.settings.get(i);
        let target = self.automation_project(self.current());
        let hint = |words: &'static str| Some(crate::lang::say(words).into_owned());
        let beside = rule.is_some_and(|rule| rule.parallel);
        let how = match rule {
            Some(rule) if rule.parallel => hint("önceki adımla aynı anda"),
            Some(rule) if i > 0 && rule.gate > 0 => hint(GATES[usize::from(rule.gate.min(2))]),
            _ => None,
        };
        let copy = rule.filter(|rule| rule.isolated);
        let copy = copy.and_then(|_| hint("ayrı kopyada"));
        let who = Some(provider_name(step.conn.provider()).to_owned());
        let note = [who, how, copy].into_iter().flatten().collect::<Vec<_>>();
        let prepares = g.preparing.as_ref().is_some_and(|one| one.step == i);
        let (words, tone) = if step.failed {
            ("Hata verdi", c.red)
        } else if step.done {
            ("Bitti", c.success)
        } else if prepares {
            ("Kopya hazırlanıyor", c.fg)
        } else if g.active.contains_key(&i) {
            ("Çalışıyor", c.fg)
        } else if p.running {
            ("Sırada", c.muted)
        } else if !self.provider_ready(&target, step.conn) {
            ("Asistan hazır değil", c.gold)
        } else {
            ("", c.muted)
        };
        let number = if beside {
            "+".to_owned()
        } else {
            format!("{}", i + 1)
        };
        let number = crate::lang::own(number).size(13.).color(c.muted);
        let up = i.checked_sub(1).filter(|_| !p.running);
        let up = up.map(|j| small_tool("up", "Yukarı taşı", Flow::Shift(i, j).into(), false, c));
        let chat = step
            .tab
            .map(|id| press_small("Sohbet", Look::Outline, Some(Msg::Focus(id))));
        let edit = Some(Flow::Edit(i).into());
        let edit = (!p.running).then(|| press_small("Düzenle", Look::Outline, edit));
        Item::own(crate::lang::name(&step.role))
            .lead(number.into())
            .own_note(note.join(" · "), c)
            .state(words, tone)
            .maybe(up)
            .maybe(chat)
            .maybe(edit)
            .view(c)
    }

    /// Chains with a name, on this computer.
    fn kept_chains(&self, c: Ink) -> Page<'_> {
        let (p, pro) = (&self.extra.suite.pipeline, &self.extra.suite.pro);
        let rows = pro.custom_pipes.iter().enumerate().map(|(i, chain)| {
            let who = chain.steps.iter().map(|step| agent(&step.assistant));
            let who = who.collect::<Vec<_>>().join(" → ");
            let open = (!p.running).then(|| Act::CustomOpen(i).into());
            let remove = Some(Act::CustomDelete(i).into());
            Item::own(chain.name.clone())
                .sign("swap", c.muted)
                .own_note(who, c)
                .act(press_small("Sil", Look::Remove, remove))
                .act(press_small("Aç", Look::Outline, open))
                .view(c)
        });
        let list = match pro.custom_pipes.is_empty() {
            true => {
                let words = "Henüz kayıtlı zincirin yok. “Zincir” sekmesinde adımları ayarla, sonra burada bir ad verip sakla.";
                nothing("swap", words, None, c)
            }
            false => part("Kayıtlı zincirlerin", None, rows, c),
        };
        let title = field("Örnek: Güvenlik denetimi", &pro.new_pipe_name)
            .on_input(|s| Act::CustomName(s).into())
            .on_submit(Act::CustomSave.into());
        let title = labelled("Ekrandaki zinciri bu adla sakla", title, None, c);
        let ready = !pro.new_pipe_name.trim().is_empty() && !p.steps.is_empty();
        let save = ready.then(|| Act::CustomSave.into());
        Page::new(column![list, form([Some(title)], c)]).action(press(
            "Zinciri sakla",
            Look::Primary,
            save,
        ))
    }

    /// The same question to all, and one of them reads the answers.
    fn council_member<'a>(&'a self, i: usize, member: &'a CouncilMember, c: Ink) -> El<'a> {
        let id = self.extra.suite.pro.council_id;
        let (words, tone, retry) = match self.council_result(member) {
            None => ("Yanıtlıyor", c.fg, false),
            Some(Err(_)) => ("Yanıt alınamadı", c.red, true),
            Some(Ok(_)) => ("Yanıtladı", c.success, false),
        };
        let why = self.council_result(member).and_then(Result::err);
        let retry = retry.then(|| {
            let again = (!self.council_busy()).then(|| Act::CouncilRetry(id, i).into());
            press_small("Yeniden dene", Look::Outline, again)
        });
        let chat = member.run.as_ref().ok();
        let chat = chat.map(|run| press_small("Sohbet", Look::Outline, Some(Msg::Focus(run.tab))));
        let provider = member.agent.provider();
        Item::own(provider_name(provider))
            .lead(crate::kit::mark(provider, 16., c))
            .note(why.unwrap_or_default(), c)
            .state(words, tone)
            .maybe(retry)
            .maybe(chat)
            .view(c)
    }
    fn council_page(&self, c: Ink) -> Page<'_> {
        let pro = &self.extra.suite.pro;
        let (busy, id) = (self.council_busy(), pro.council_id);
        let answered = pro.council_tabs.iter();
        let answered = answered.filter(|m| matches!(self.council_result(m), Some(Ok(_))));
        let answered = answered.count();
        let question = field(
            "Örnek: Bu proje için hangi veritabanını seçmeliyiz?",
            &pro.council_prompt,
        )
        .on_input(|s| Act::CouncilPrompt(s).into())
        .on_submit(Act::CouncilStart.into());
        let question = labelled("Soru", question, None, c);
        let members = pro.council_tabs.iter().enumerate();
        let members = members.map(|(i, member)| self.council_member(i, member, c));
        let members = (!pro.council_tabs.is_empty()).then(|| {
            let goal = crate::view::cut(&pro.council_goal, 120);
            part(goal, None, members, c)
        });
        let words = "Soru aynı anda Claude, Codex ve Antigravity’ye gider, her biri kendi sohbetinde yanıtlar. Sonra yanıtları karşılaştırıp tek özet isteyebilirsin.";
        let page = Page::new(column![form([Some(question)], c), members, hint(words, c)]);
        if busy {
            let stop = Some(Act::CouncilStop(id).into());
            return page.action(press("Durdur", Look::Danger, stop));
        }
        let partial = answered < pro.council_tabs.len();
        let title = if partial {
            "Gelenleri özetle"
        } else {
            "Yanıtları özetle"
        };
        let sum = (answered > 0).then(|| {
            let sum = Act::CouncilSynthesize(id, partial).into();
            press(title, Look::Raised, Some(sum))
        });
        let ask = (!pro.council_prompt.trim().is_empty()).then(|| Act::CouncilStart.into());
        page.maybe(sum)
            .action(press("Hepsine sor", Look::Primary, ask))
    }
}
