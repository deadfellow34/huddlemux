//! What happened in the open chats of the project: the turns by day, and how the tests went.
use super::prelude::*;
use crate::{
    app::{Doc, Tab},
    suite::timeline::{Action, State, key, msg, scores},
    turn::{Attempt, Phase},
    view::cut,
};
use huddlemux_core::time;
use iced::widget::column;
use std::collections::BTreeSet;

const PAGE: usize = 20;
/// So many files and failed commands of an open turn are shown.
const FILES: usize = 12;
const FAILS: usize = 8;

struct Event<'a> {
    at: Option<i64>,
    tab: &'a Tab,
    doc: &'a Doc,
    turn: &'a Attempt,
    failed: bool,
}
/// What is in the list, and what has come since somebody looked.
#[derive(Default)]
struct Seen<'a> {
    events: Vec<Event<'a>>,
    finished: usize,
    files: BTreeSet<&'a String>,
    waits: usize,
}

impl App {
    pub(in crate::suite) fn timeline_page(&self, c: Ink) -> Page<'_> {
        let project = self.automation_project(self.current());
        let state = &self.extra.suite.timeline;
        if state.key != key(&project) {
            return Page::new(column![waits("Olaylar okunuyor…", c)]);
        }
        let seen = self.timeline_events(state);
        let filter = [
            (
                "Tüm yanıtlar",
                !state.failures,
                msg(Action::Failures(false)),
            ),
            (
                "Yalnızca hatalılar",
                state.failures,
                msg(Action::Failures(true)),
            ),
        ];
        let error = (!state.error.is_empty()).then(|| {
            let again = press_small("Yeniden dene", Look::Outline, Some(msg(Action::Open)));
            trouble("Kayıtlar okunamadı.", Some(again), c)
        });
        let pages = seen.events.len().div_ceil(PAGE);
        let page = state.page.min(pages.saturating_sub(1));
        let from = page * PAGE;
        let total = seen.events.len() as u64;
        let pager = (pages > 1).then(|| {
            let before = page.checked_sub(1).map(|n| msg(Action::Page(n)));
            let after = (page + 1 < pages).then(|| msg(Action::Page(page + 1)));
            pager(from as u64..(from + PAGE) as u64, total, before, after, c)
        });
        let list = match seen.events.is_empty() {
            true => nothing(
                "clock",
                "Açık sohbetlerde bu projeye ait yanıt yok. Bir sohbet açınca burada görünür.",
                None,
                c,
            ),
            false => days(
                &seen.events[from..seen.events.len().min(from + PAGE)],
                state,
                c,
            ),
        };
        let body = column![error, news(&seen, state, c), checks(state, c), list, pager];
        let read = (seen.finished > 0).then(|| msg(Action::Mark));
        Page::new(body)
            .top(segmented(filter, c))
            .refresh(msg(Action::Open), false)
            .action(press("Okundu işaretle", Look::Primary, read))
    }
    fn timeline_events(&self, state: &State) -> Seen<'_> {
        let project = self.automation_project(self.current());
        let since = state.data["seen"].as_i64();
        let mut seen = Seen::default();
        let tabs = self.tabs.iter();
        for tab in tabs.filter(|t| self.automation_project(t) == project) {
            seen.waits += tab.pending.len();
            for doc in &tab.docs {
                let Some(turn) = doc.attempt.as_deref() else {
                    continue;
                };
                let at = turn.ended.or(doc.at).or(turn.started);
                let failed = matches!(
                    turn.status,
                    Phase::Failed | Phase::Stopped | Phase::Interrupted
                );
                if turn.status == Phase::Complete && (since.is_none() || at > since) {
                    seen.finished += 1;
                    let touched = turn.touched.iter().flat_map(|t| &t.files);
                    seen.files.extend(touched.map(|f| &f.path))
                }
                if state.failures && !failed && !fails(turn) {
                    continue;
                }
                seen.events.push(Event {
                    at,
                    tab,
                    doc,
                    turn,
                    failed,
                })
            }
        }
        let newest = |e: &Event| std::cmp::Reverse((e.at, e.doc.key));
        seen.events.sort_unstable_by_key(newest);
        seen
    }

    /// How the tests went between two times. They are of the whole project, so none of them
    /// is given to one answer.
    pub(super) fn range_checks(&self, from: i64, to: i64, c: Ink) -> El<'_> {
        let project = self.automation_project(self.current());
        let state = &self.extra.suite.timeline;
        if state.key != key(&project) || !state.error.is_empty() {
            return hint("Test sonuçları okunamadı.", c);
        }
        let all = state.data["checks"].as_array().into_iter().flatten();
        let inside = all.filter_map(|check| {
            let at = check["at"].as_i64().filter(|at| (from..=to).contains(at))?;
            Some((at, check["passed"].as_bool()?))
        });
        let inside: Vec<_> = inside.collect();
        let failed = inside.iter().filter(|(_, ok)| !ok).map(|(at, _)| *at);
        let words = match (inside.len(), failed.clone().count()) {
            (0, _) => "Bu arada çalışan bir test kaydı yok.".to_owned(),
            (all, 0) => format!("Bu arada çalışan {all} testin hepsi geçti."),
            (all, bad) => format!("Bu arada çalışan {all} testin {bad} tanesi geçmedi."),
        };
        let item = Item::new(words).sign("check", c.muted);
        let item = match failed.min() {
            Some(at) => {
                let at = format!("{} {}", time::calendar(at), time::clock(at));
                item.note(format!("İlk hata: {at}"), c)
            }
            None => item,
        };
        let go = self.first_failure(from, to).map(|(tab, doc)| {
            let go = msg(Action::Visit(tab, doc, None));
            press_small("Hatalı yanıta git", Look::Outline, Some(go))
        });
        rows([item.maybe(go).view(c)], c)
    }
    /// The first answer between two times with a command that failed.
    fn first_failure(&self, from: i64, to: i64) -> Option<(u64, u64)> {
        let project = self.automation_project(self.current());
        let tabs = self.tabs.iter();
        let tabs = tabs.filter(|t| self.automation_project(t) == project);
        tabs.flat_map(|t| t.docs.iter().map(move |d| (t.id, d)))
            .filter_map(|(id, d)| {
                let turn = d.attempt.as_ref()?;
                let at = turn.ended.or(d.at).or(turn.started)?;
                ((from..=to).contains(&at) && fails(turn)).then_some((at, id, d.key))
            })
            .min()
            .map(|(_, tab, doc)| (tab, doc))
    }
}
fn fails(turn: &Attempt) -> bool {
    turn.steps.iter().any(|s| s.exit.is_some_and(|n| n != 0))
}
fn news<'a>(seen: &Seen, state: &State, c: Ink) -> El<'a> {
    let when = match state.data["seen"].as_i64() {
        Some(at) => format!("Son işaretinden beri ({})", time::told(at, time::now())),
        None => "Açık sohbetlerde".into(),
    };
    let words = format!(
        "{} yanıt bitti · {} dosya değişti",
        seen.finished,
        seen.files.len()
    );
    let item = Item::new(words).sign("pulse", c.mint).note(when, c);
    let item = match seen.waits {
        0 => item,
        n => item.state(format!("{n} izin bekliyor"), c.gold),
    };
    rows([item.view(c)], c)
}
/// How often the tests passed after the work of each assistant.
fn checks<'a>(state: &State, c: Ink) -> Option<El<'a>> {
    let totals = scores(&state.data);
    let rows = totals.into_iter().map(|(agent, score)| {
        let words = format!("{} / {} geçti", score.passed, score.checked);
        let tone = match score.passed == score.checked {
            true => c.success,
            false => c.fg,
        };
        Item::own(super::super::blocks::agent(agent))
            .note(format!("{} tanesi ilk denemede", score.first), c)
            .state(words, tone)
            .view(c)
    });
    let rows: Vec<_> = rows.collect();
    (!rows.is_empty()).then(|| part("Testler", None, rows, c))
}
fn days<'a>(events: &[Event<'a>], state: &State, c: Ink) -> El<'a> {
    let day = |e: &Event| e.at.map(time::day);
    let parts = events.chunk_by(|a, b| day(a) == day(b)).map(|same| {
        let title = same[0].at.map_or_else(|| "—".into(), time::calendar);
        part(title, None, same.iter().map(|e| event(e, state, c)), c)
    });
    Column::with_children(parts).spacing(14).into()
}
fn event<'a>(e: &Event<'a>, state: &State, c: Ink) -> El<'a> {
    let turn = e.turn;
    let open = state.expanded == Some((e.tab.id, e.doc.key));
    let since = state.data["seen"].as_i64();
    let (words, tone) = match turn.status {
        Phase::Complete if e.at > since => ("Yeni", c.success),
        Phase::Complete => ("Tamamlandı", c.muted),
        Phase::Stopped => ("Durduruldu", c.red),
        Phase::Interrupted => ("Kesildi", c.red),
        Phase::Failed => ("Başarısız", c.red),
        _ => (turn.stage(), c.fg),
    };
    let when = e.at.map_or_else(|| "—".into(), time::clock);
    let name = crate::view::provider_name(turn.connection.provider());
    let go = msg(Action::Visit(e.tab.id, e.doc.key, None));
    let more = msg(Action::Toggle(e.tab.id, e.doc.key));
    let title = if open { "Gizle" } else { "Ayrıntı" };
    let row = Item::own(e.tab.title.clone())
        .lead(crate::kit::lamp(if e.failed { c.red } else { tone }))
        .own_note(format!("{when} · {name}"), c)
        .state(words, tone)
        .act(press_small(title, Look::Plain, Some(more)))
        .act(press_small("Sohbete git", Look::Outline, Some(go)))
        .view(c);
    match open {
        true => column![row, details(e, c)].spacing(10).into(),
        false => row,
    }
}
fn details<'a>(e: &Event<'a>, c: Ink) -> El<'a> {
    let turn = e.turn;
    let model = format!("{} · {} adım", turn.model, turn.steps.len());
    let files = turn.touched.iter().flat_map(|t| &t.files).take(FILES);
    let files = files.map(|file| {
        let place = Some((turn.id, file.path.clone()));
        let open = msg(Action::Visit(e.tab.id, e.doc.key, place));
        let (add, gone) = (file.added.unwrap_or(0), file.removed.unwrap_or(0));
        Item::code(file.path.clone())
            .sign("file", c.muted)
            .end(crate::diff::counts(add as u32, gone as u32, c))
            .act(press_small("Farkı gör", Look::Outline, Some(open)))
            .view(c)
    });
    let failed = turn.steps.iter().filter(|s| s.exit.is_some_and(|n| n != 0));
    let failed = failed.take(FAILS).map(|step| {
        Item::code(cut(&step.detail, 160))
            .sign("close", c.red)
            .state("Hata verdi", c.red)
            .view(c)
    });
    let all = files.chain(failed);
    let inner = column![hint(model, c), Column::with_children(all).spacing(6)];
    container(inner.spacing(8))
        .padding(iced::Padding::ZERO.left(32))
        .into()
}
