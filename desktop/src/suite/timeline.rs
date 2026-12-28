//! Project timeline. Commands, files and message bodies stay in the original tabs.
//! Only verification outcomes and a per-project read cursor are stored locally.
use super::{
    Act, App, Dialog, DialogKind, El, Ink, Look, Msg, Task,
    automation::{Project, Run},
    blocking, extra, glyph, press, press_small, small,
};
use crate::{touched, turn::Phase, view::cut};
use huddlemux_core::{cache, system, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, row, space},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const HISTORY: usize = 256;
const PAGE: usize = 20;

#[derive(Default)]
pub struct State {
    key: u64,
    data: Value,
    error: String,
    expanded: Option<(u64, u64)>,
    page: usize,
    failures: bool,
    sequence: u64,
}
#[derive(Debug, Clone)]
pub enum Action {
    Open,
    Mark,
    Page(usize),
    Failures,
    Toggle(u64, u64),
    Visit(u64, u64, Option<(u64, String)>),
    Loaded(u64, u64, Result<Value, String>),
}
fn msg(action: Action) -> Msg {
    Act::Timeline(action).into()
}

fn key(p: &Project) -> u64 {
    cache::hash(p.storage_key())
}

enum Change {
    Read,
    Seen(i64),
    Check(Value),
}
fn apply(data: &mut Value, change: Change) -> Result<(), String> {
    match change {
        Change::Read => {}
        Change::Seen(at) => data["seen"] = json!(at.max(data["seen"].as_i64().unwrap_or(0))),
        Change::Check(entry) => {
            if data["checks"].is_null() {
                data["checks"] = json!([])
            }
            let list = data["checks"].as_array_mut().ok_or("timeline.json")?;
            list.push(entry);
            list.drain(..list.len().saturating_sub(HISTORY));
        }
    }
    Ok(())
}
fn journal(key: u64, change: Change) -> Result<Value, String> {
    let home = system::own()?.join("timeline");
    system::private(&home).map_err(|e| e.to_string())?;
    let _lock = system::lock(&home.join("timeline.lock"), true)?;
    let path = home.join(format!("{key:016x}.json"));
    let mut data: Value = match std::fs::read(&path) {
        Ok(raw) => serde_json::from_slice(&raw).map_err(|e| e.to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => json!({}),
        Err(e) => return Err(e.to_string()),
    };
    if !data.is_object() {
        return Err("timeline.json".into());
    }
    if !matches!(change, Change::Read) {
        apply(&mut data, change)?;
        system::atomic(&path, data.to_string().as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(data)
}

/// Only record actual verification command results, never infer success from prose.
/// No agent prompts, command strings, output or file names are written here.
pub(super) fn checked(run: &Run, passed: bool, code: i32, retries: u8) -> Task<Msg> {
    if cfg!(test) || run.turn == 0 || run.project.dir.is_empty() {
        return Task::none();
    }
    let project = key(&run.project);
    let entry = json!({"at":time::now(),"agent":run.agent.provider().bin(),"passed":passed,"code":code,"retries":retries});
    blocking(
        move || journal(project, Change::Check(entry)).map(|_| ()),
        Msg::Saved,
    )
    .then(|result| match result {
        Msg::Saved(Ok(())) => Task::none(),
        error => Task::done(error),
    })
}

#[derive(Default, Debug, PartialEq)]
struct Score {
    checked: usize,
    passed: usize,
    first: usize,
}
fn scores(data: &Value) -> BTreeMap<&str, Score> {
    let mut totals = BTreeMap::<&str, Score>::new();
    for row in data["checks"].as_array().into_iter().flatten() {
        let (Some(agent), Some(ok)) = (row["agent"].as_str(), row["passed"].as_bool()) else {
            continue;
        };
        let score = totals.entry(agent).or_default();
        score.checked += 1;
        score.passed += usize::from(ok);
        score.first += usize::from(ok && row["retries"].as_u64() == Some(0));
    }
    totals
}

impl App {
    /// Journal timestamps are project-wide. Never infer a specific test or
    /// agent from the nearest snapshot, especially with overlapping turns.
    pub(super) fn range_checks(&self, from: i64, to: i64, c: Ink) -> El<'_> {
        use crate::lang::pick;
        let project = self.automation_project(self.current());
        let state = &self.extra.suite.timeline;
        if state.key != key(&project) || !state.error.is_empty() {
            return small(
                pick(
                    "Doğrulama verisi alınamadı.",
                    "Verification data unavailable.",
                ),
                c.muted,
            );
        }
        let mut total = 0;
        let mut passed = 0;
        let mut first_failure = None;
        for check in state.data["checks"].as_array().into_iter().flatten() {
            let (Some(at), Some(ok)) = (check["at"].as_i64(), check["passed"].as_bool()) else {
                continue;
            };
            if !(from..=to).contains(&at) {
                continue;
            }
            total += 1;
            if ok {
                passed += 1
            } else {
                first_failure = Some(first_failure.map_or(at, |v: i64| v.min(at)));
            }
        }
        let caption = if total == 0 {
            pick(
                "Bu aralıkta kayıtlı doğrulama yok.",
                "No recorded checks in this interval.",
            )
            .to_owned()
        } else {
            format!(
                "{} · {passed}/{total} {}",
                pick("Bu zaman aralığında", "In this interval"),
                pick("doğrulama geçti", "checks passed")
            )
        };
        let mut info = column![small(caption, c.muted)].spacing(4);
        if let Some(at) = first_failure {
            info = info.push(small(
                format!(
                    "{} · {} {}",
                    pick("İlk başarısız doğrulama", "First failed check"),
                    time::calendar(at),
                    time::clock(at)
                ),
                c.red,
            ));
        }
        let failed = self
            .tabs
            .iter()
            .filter(|t| self.automation_project(t) == project)
            .flat_map(|t| t.docs.iter().map(move |d| (t.id, d)))
            .filter_map(|(id, d)| {
                let a = d.attempt.as_ref()?;
                let at = a.ended.or(d.at).or(a.started)?;
                ((from..=to).contains(&at)
                    && a.steps.iter().any(|s| s.exit.is_some_and(|n| n != 0)))
                .then_some((at, id, d.key))
            })
            .min();
        if let Some((_, tab, doc)) = failed {
            info = info.push(press_small(
                pick(
                    "Hatalı komut içeren ilk tura git",
                    "Go to first turn with a failed command",
                ),
                Look::Outline,
                Some(msg(Action::Visit(tab, doc, None))),
            ));
        }
        info.into()
    }

    pub(super) fn timeline_act(&mut self, action: Action) -> Task<Msg> {
        let project = self.automation_project(self.current());
        let id = key(&project);
        let state = &mut self.extra.suite.timeline;
        let change = match action {
            Action::Open => {
                *state = State {
                    key: id,
                    sequence: state.sequence,
                    ..Default::default()
                };
                Change::Read
            }
            _ if state.key != id => return Task::none(),
            Action::Mark => Change::Seen(time::now()),
            Action::Loaded(k, seq, result) => {
                if k == id && seq == state.sequence {
                    match result {
                        Ok(data) => {
                            state.data = data;
                            state.error.clear()
                        }
                        Err(e) => state.error = e,
                    }
                }
                return Task::none();
            }
            Action::Visit(tab, doc, file) => {
                if !self.tabs.iter().any(|t| {
                    t.id == tab
                        && self.automation_project(t) == project
                        && t.docs.iter().any(|d| d.key == doc)
                }) {
                    return Task::none();
                }
                let close = self.update(extra::Act::Leave.into());
                let focus = self.update(Msg::Focus(tab));
                let go = match file {
                    None => crate::walk::Act::To(tab, doc).into(),
                    Some((turn, path)) => {
                        touched::Act::Show(touched::At { tab, turn }, path).into()
                    }
                };
                return Task::batch([close, focus]).chain(Task::done(go));
            }
            Action::Toggle(tab, doc) => {
                state.expanded = (state.expanded != Some((tab, doc))).then_some((tab, doc));
                return Task::none();
            }
            Action::Page(n) => {
                state.page = n;
                return Task::none();
            }
            Action::Failures => {
                state.failures = !state.failures;
                state.page = 0;
                return Task::none();
            }
        };
        if cfg!(test) || project.dir.is_empty() {
            return Task::none();
        }
        state.sequence = state.sequence.wrapping_add(1);
        let seq = state.sequence;
        blocking(
            move || journal(id, change),
            move |r| msg(Action::Loaded(id, seq, r)),
        )
    }

    pub(super) fn timeline_card(&self, c: Ink) -> El<'_> {
        let project = self.automation_project(self.current());
        let fallback = State::default();
        let state = if self.extra.suite.timeline.key == key(&project) {
            &self.extra.suite.timeline
        } else {
            &fallback
        };
        let seen = state.data["seen"].as_i64();
        let mut events = Vec::new();
        let mut files = BTreeSet::new();
        let (mut finished, mut pending) = (0, 0);
        for tab in self
            .tabs
            .iter()
            .filter(|t| self.automation_project(t) == project)
        {
            pending += tab.pending.len();
            for doc in &tab.docs {
                let Some(a) = doc.attempt.as_deref() else {
                    continue;
                };
                let at = a.ended.or(doc.at).or(a.started);
                let failed = matches!(
                    a.status,
                    Phase::Failed | Phase::Stopped | Phase::Interrupted
                );
                if a.status == Phase::Complete && (seen.is_none() || at > seen) {
                    finished += 1;
                    if let Some(t) = &a.touched {
                        files.extend(t.files.iter().map(|f| &f.path));
                    }
                }
                if !state.failures
                    || failed
                    || a.steps.iter().any(|s| s.exit.is_some_and(|e| e != 0))
                {
                    events.push((at, tab, doc, a, failed));
                }
            }
        }
        events.sort_unstable_by_key(|(at, _, d, _, _)| std::cmp::Reverse((*at, d.key)));
        let count = files.len();
        let mut body = column![
            small("Bu projede açık sohbetlerin yüklenen turları", c.muted),
            row![
                small(
                    if seen.is_some() {
                        "Son işaretten beri"
                    } else {
                        "Yüklenen geçmiş"
                    },
                    c.fg
                ),
                space().width(Fill),
                press_small("Okundu işaretle", Look::Outline, Some(msg(Action::Mark)))
            ]
            .align_y(Center),
            small(
                format!("{finished} tur tamamlandı · {count} dosya · {pending} izin bekliyor"),
                c.fg
            ),
            (!state.error.is_empty()).then(|| small(&state.error, c.red)),
        ]
        .spacing(8);
        let totals = scores(&state.data);
        if !totals.is_empty() {
            body = body.push(small(
                "Son 256 doğrulama · başarılı / çalıştırılan · tekrarsız başarı",
                c.muted,
            ));
            for (agent, tally) in totals {
                body = body.push(small(
                    format!(
                        "{agent}   {}/{}   ·   {}",
                        tally.passed, tally.checked, tally.first
                    ),
                    c.fg,
                ));
            }
            for check in state.data["checks"]
                .as_array()
                .into_iter()
                .flatten()
                .rev()
                .take(3)
            {
                if let (Some(at), Some(agent), Some(code)) = (
                    check["at"].as_i64().filter(|v| time::plausible(*v)),
                    check["agent"].as_str(),
                    check["code"].as_i64(),
                ) {
                    let when = time::told(at, time::now());
                    body = body.push(small(
                        format!("{when} · {agent} · çıkış {code}"),
                        if check["passed"] == true {
                            c.success
                        } else {
                            c.red
                        },
                    ));
                }
            }
        }
        body = body.push(
            row![
                press_small(
                    "Tüm turlar",
                    if state.failures {
                        Look::Outline
                    } else {
                        Look::Primary
                    },
                    state.failures.then(|| msg(Action::Failures))
                ),
                press_small(
                    "Hata kaydı",
                    if state.failures {
                        Look::Primary
                    } else {
                        Look::Outline
                    },
                    (!state.failures).then(|| msg(Action::Failures))
                ),
                space().width(Fill),
                press_small(
                    DialogKind::History.title(),
                    Look::Outline,
                    Some(Act::Open(DialogKind::History).into())
                )
            ]
            .spacing(5),
        );
        let pages = events.len().div_ceil(PAGE);
        let page = state.page.min(pages.saturating_sub(1));
        if pages == 0 {
            body = body.push(small("Gösterilecek tur yok.", c.muted))
        }
        let mut day = None;
        for (at, t, d, a, failed) in events.into_iter().skip(page * PAGE).take(PAGE) {
            if let Some(date) = at
                && day != Some(time::day(date))
            {
                day = Some(time::day(date));
                body = body.push(small(time::calendar(date), c.muted));
            }
            let active = state.expanded == Some((t.id, d.key));
            let when = at.map_or_else(|| "—".into(), time::clock);
            let name = a.connection.provider().bin();
            let status = match a.status {
                Phase::Complete => "Tamamlandı",
                Phase::Stopped => "Durduruldu",
                Phase::Interrupted => "Kesildi",
                Phase::Failed => "Başarısız",
                _ => a.stage(),
            };
            let color = if failed {
                c.red
            } else if at > seen {
                c.success
            } else {
                c.muted
            };
            let visit = |file| Some(msg(Action::Visit(t.id, d.key, file)));
            body = body.push(
                row![
                    press_small(
                        format!("{when} · {name} · {}", cut(&t.title, 24)),
                        if active { Look::Primary } else { Look::Outline },
                        Some(msg(Action::Toggle(t.id, d.key)))
                    ),
                    space().width(Fill),
                    small(status.to_owned(), color),
                    press_small("Tura git", Look::Outline, visit(None))
                ]
                .spacing(6)
                .align_y(Center),
            );
            if !active {
                continue;
            }
            let tokens = d
                .spent
                .as_ref()
                .map_or_else(|| "—".to_owned(), |s| s.stats.tokens.total.to_string());
            body = body.push(small(
                format!("{} · {tokens} token · {} adım", a.model, a.steps.len()),
                c.muted,
            ));
            if let Some(touched) = &a.touched {
                for file in touched.files.iter().take(12) {
                    let changes = match (file.added, file.removed) {
                        (Some(add), Some(del)) => format!(" +{add} −{del}"),
                        _ => String::new(),
                    };
                    body = body.push(press_small(
                        format!("{}{changes}", cut(&file.path, 65)),
                        Look::Outline,
                        visit(Some((a.id, file.path.clone()))),
                    ));
                }
            }
            for step in a.steps.iter().skip(a.steps.len().saturating_sub(16)) {
                let result = step
                    .exit
                    .map_or_else(|| step.status.clone(), |code| format!("çıkış {code}"));
                let color = if step.exit.is_some_and(|i| i != 0) {
                    c.red
                } else {
                    c.muted
                };
                body = body.push(small(
                    format!("{} · {} · {result}", step.name, cut(&step.detail, 68)),
                    color,
                ));
                if !step.output.is_empty() {
                    body = body.push(small(cut(&step.output, 140), c.muted))
                }
            }
        }
        if pages > 1 {
            body = body.push(
                row![
                    press_small(
                        "‹",
                        Look::Outline,
                        page.checked_sub(1).map(|i| msg(Action::Page(i)))
                    ),
                    small(format!("{} / {pages}", page + 1), c.muted),
                    press_small(
                        "›",
                        Look::Outline,
                        (page + 1 < pages).then(|| msg(Action::Page(page + 1)))
                    )
                ]
                .spacing(10)
                .align_y(Center),
            )
        }
        self.dialog(
            Dialog {
                title: super::DialogKind::Timeline.title().into(),
                sign: glyph("clock", c.fg, 18.),
                body,
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, Some(msg(Action::Open))),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 690.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_measured_results_count_and_retries_are_distinct() {
        let data = json!({"checks":[{"agent":"a","passed":false,"retries":0},{"agent":"a","passed":true,"retries":1},{"agent":"b","passed":true,"retries":0},{"agent":"a"}]});
        let totals = scores(&data);
        assert_eq!(
            totals["a"],
            Score {
                checked: 2,
                passed: 1,
                first: 0
            }
        );
        assert_eq!(
            totals["b"],
            Score {
                checked: 1,
                passed: 1,
                first: 1
            }
        );
    }
    #[test]
    fn the_log_is_bounded_and_a_late_mark_cannot_rewind_it() {
        let mut data = json!({});
        for i in 0..HISTORY + 2 {
            apply(&mut data, Change::Check(json!(i))).unwrap()
        }
        assert_eq!(data["checks"].as_array().unwrap().len(), HISTORY);
        assert_eq!(data["checks"][0], 2);
        apply(&mut data, Change::Seen(20)).unwrap();
        apply(&mut data, Change::Seen(5)).unwrap();
        assert_eq!(data["seen"], 20);
    }
}
