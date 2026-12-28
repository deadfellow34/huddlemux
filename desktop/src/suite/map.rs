//! Project map. Search definitions on demand, then read only a selected file.
//! Observed changes come from the open project tabs, never a guessed assignment.
use super::{
    Act, App, Dialog, El, Ink, Look, Msg, Task, automation::Project, extra, field, glyph, press,
    press_small, small,
};
use crate::{touched, view::cut};
use huddlemux_core::{
    json as wire, ops,
    symbols::{self, SymbolHit},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, row, space},
};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const PAGE: usize = 12;
#[derive(Default)]
pub struct State {
    project: Option<Project>,
    revision: u64,
    query: String,
    index: BTreeMap<String, Vec<SymbolHit>>,
    activity: BTreeMap<String, Vec<Visit>>,
    changed: bool,
    page: usize,
    detail: Option<String>,
    source: String,
    edges: BTreeSet<String>,
    line: usize,
    error: String,
    busy: bool,
}
struct Visit {
    tab: u64,
    turn: u64,
    agent: String,
    time: i64,
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Query(String),
    Search,
    Changed,
    Page(usize),
    File(String),
    Line(usize),
    Back,
    Visit(usize),
    Indexed(u64, Result<symbols::Found, String>),
    Read(u64, Result<String, String>),
}
fn msg(a: Action) -> Msg {
    Act::Map(a).into()
}

// Keep only unambiguous candidates. Import words are hints, not resolved compiler edges.
fn links(index: &BTreeMap<String, Vec<SymbolHit>>, selected: &str, src: &str) -> BTreeSet<String> {
    let mut names = BTreeMap::new();
    for (path, hits) in index {
        let stem = Path::new(path).file_stem().and_then(|s| s.to_str());
        for name in stem.into_iter().chain(hits.iter().map(|h| h.name.as_str())) {
            let entry = names.entry(name).or_insert(Some(path));
            if *entry != Some(path) {
                *entry = None
            }
        }
    }
    let mut out = BTreeSet::new();
    for line in src.lines().map(str::trim_start) {
        let line = line.strip_prefix("pub ").unwrap_or(line);
        if ![
            "use ",
            "mod ",
            "from ",
            "import ",
            "import{",
            "#include ",
            "require(",
        ]
        .iter()
        .any(|s| line.starts_with(s))
            && !line.contains("= require(")
        {
            continue;
        }
        for word in line.split(|c: char| !c.is_alphanumeric() && c != '_') {
            if !matches!(
                word,
                "" | "self"
                    | "super"
                    | "crate"
                    | "use"
                    | "pub"
                    | "from"
                    | "import"
                    | "as"
                    | "mod"
                    | "include"
                    | "require"
            ) && let Some(Some(path)) = names.get(word)
                && path.as_str() != selected
            {
                out.insert((*path).clone());
            }
        }
    }
    out
}

impl App {
    pub(super) fn map_act(&mut self, action: Action) -> Task<Msg> {
        let project = self.automation_project(self.current());
        if matches!(action, Action::Open | Action::Search) {
            let mut activity: BTreeMap<String, Vec<Visit>> = BTreeMap::new();
            for t in self
                .tabs
                .iter()
                .filter(|t| self.automation_project(t) == project)
            {
                for d in &t.docs {
                    let Some(a) = d.attempt.as_deref() else {
                        continue;
                    };
                    if let Some(changes) = &a.touched {
                        for f in &changes.files {
                            let events = activity.entry(f.path.clone()).or_default();
                            events.push(Visit {
                                tab: t.id,
                                turn: a.id,
                                agent: a.connection.provider().bin().to_owned(),
                                time: a.ended.or(d.at).or(a.started).unwrap_or_default(),
                            });
                        }
                    }
                }
            }
            for visits in activity.values_mut() {
                visits.sort_by_key(|v| std::cmp::Reverse(v.time))
            }
            let s = &mut self.extra.suite.map;
            let revision = s.revision.wrapping_add(1);
            let query = if matches!(action, Action::Search) && s.project.as_ref() == Some(&project)
            {
                s.query.clone()
            } else {
                String::new()
            };
            *s = State {
                project: Some(project),
                revision,
                busy: true,
                query: query.clone(),
                activity,
                ..Default::default()
            };
            return self.suite_bridge_v21(
                json!({"op":"symbols","action":"search","query":query}),
                |v| {
                    let data = v.to_string();
                    let raw = wire::parse(data.as_bytes()).ok_or("Geçersiz yanıt.")?;
                    Ok(symbols::decode_symbols(&raw))
                },
                move |dir| Ok(symbols::search_symbols(&dir, &query, 2000)),
                move |r| msg(Action::Indexed(revision, r)),
            );
        }
        let s = &mut self.extra.suite.map;
        if s.project.as_ref() != Some(&project) {
            return Task::none();
        }
        match action {
            Action::Indexed(rev, res) if rev == s.revision => {
                s.busy = false;
                match res {
                    Ok(found) => {
                        if found.cut {
                            s.error = "Proje çok büyük, haritada bir kısmı var.".into()
                        }
                        for hit in found.hits {
                            s.index.entry(hit.path.clone()).or_default().push(hit);
                        }
                        for list in s.index.values_mut() {
                            list.sort_by_key(|h| h.line)
                        }
                    }
                    Err(e) => s.error = e,
                }
            }
            Action::Query(q) => {
                s.query = q;
                s.page = 0;
            }
            Action::Changed => {
                s.changed = !s.changed;
                s.page = 0;
            }
            Action::Page(n) => s.page = n,
            Action::File(path) if s.index.contains_key(&path) || s.activity.contains_key(&path) => {
                s.detail = Some(path.clone());
                s.revision = s.revision.wrapping_add(1);
                let revision = s.revision;
                s.source.clear();
                s.edges.clear();
                s.error.clear();
                s.line = 1;
                if !s.index.contains_key(&path) {
                    return Task::none();
                }
                s.busy = true;
                return self.suite_bridge_v21(
                    json!({"op":"fs","action":"read","path":path}),
                    |v| {
                        v["content"]
                            .as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| "Geçersiz yanıt.".to_owned())
                    },
                    move |dir| ops::fs_read(&dir, &path),
                    move |r| msg(Action::Read(revision, r)),
                );
            }
            Action::Read(rev, res) if rev == s.revision => {
                s.busy = false;
                match res {
                    Ok(data) => {
                        s.edges = links(&s.index, s.detail.as_deref().unwrap_or_default(), &data);
                        s.source = data;
                    }
                    Err(e) => s.error = e,
                }
            }
            Action::Line(line) => s.line = line.max(1),
            Action::Back => {
                s.revision = s.revision.wrapping_add(1);
                s.detail = None;
                s.busy = false;
                s.error.clear();
                s.source.clear();
                s.edges.clear();
            }
            Action::Visit(n) => {
                let Some(path) = s.detail.clone() else {
                    return Task::none();
                };
                let Some(v) = s.activity.get(&path).and_then(|vs| vs.get(n)) else {
                    return Task::none();
                };
                let (tab, turn) = (v.tab, v.turn);
                if self.tabs.iter().any(|t| {
                    t.id == tab
                        && self.automation_project(t) == project
                        && t.docs
                            .iter()
                            .any(|d| d.attempt.as_ref().is_some_and(|a| a.id == turn))
                }) {
                    let close = self.update(extra::Act::Leave.into());
                    let focus = self.update(Msg::Focus(tab));
                    return Task::batch([close, focus]).chain(Task::done(
                        touched::Act::Show(touched::At { tab, turn }, path).into(),
                    ));
                }
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn map_card(&self, c: Ink) -> El<'_> {
        let s = &self.extra.suite.map;
        let mut body = column![].spacing(8);
        if s.project.as_ref() != Some(&self.automation_project(self.current())) {
            body = body.push(small("Proje değişti. Haritayı yenile.", c.muted));
        } else if let Some(path) = &s.detail {
            body = body.push(
                row![
                    press_small("‹ Liste", Look::Outline, Some(msg(Action::Back))),
                    small(path, c.fg)
                ]
                .align_y(Center)
                .spacing(8),
            );
            if let Some(events) = s.activity.get(path) {
                body = body.push(small("Açık sohbetlerdeki son değişiklikler", c.muted));
                let mut actions = row![].spacing(4);
                for (n, v) in events.iter().take(6).enumerate() {
                    let when = if v.time > 0 {
                        huddlemux_core::time::clock(v.time)
                    } else {
                        "—".into()
                    };
                    actions = actions.push(press_small(
                        format!("{} · {when}", v.agent),
                        Look::Outline,
                        Some(msg(Action::Visit(n))),
                    ));
                }
                body = body.push(actions.wrap());
            }
            if !s.edges.is_empty() {
                body = body.push(small(
                    "Olası bağımlılıklar · İçeri aktarma satırlarına göre",
                    c.muted,
                ));
                for edge in s.edges.iter().take(16) {
                    body = body.push(press_small(
                        format!("→ {}", cut(edge, 75)),
                        Look::Outline,
                        Some(msg(Action::File(edge.clone()))),
                    ));
                }
            }
            if !s.source.is_empty() {
                let code = s
                    .source
                    .lines()
                    .enumerate()
                    .skip(s.line - 1)
                    .take(8)
                    .map(|(n, l)| format!("{:>4}  {}", n + 1, cut(l, 92)))
                    .collect::<Vec<_>>()
                    .join("\n");
                body = body.push(small(code, c.fg));
            }
            if let Some(hits) = s.index.get(path) {
                for h in hits.iter().take(80) {
                    body = body.push(press_small(
                        format!("L{} · {}", h.line, cut(&h.signature, 74)),
                        if s.line == h.line {
                            Look::Primary
                        } else {
                            Look::Plain
                        },
                        Some(msg(Action::Line(h.line))),
                    ));
                }
            }
        } else {
            body = body.push(
                row![
                    field("Dosya, sembol veya ajan ara…", &s.query)
                        .on_input(|q| msg(Action::Query(q)))
                        .on_submit(msg(Action::Search))
                        .width(Fill),
                    press_small(
                        "Sembol tara",
                        Look::Outline,
                        (!s.busy).then(|| msg(Action::Search))
                    ),
                    press_small(
                        "Değişenler",
                        if s.changed {
                            Look::Primary
                        } else {
                            Look::Outline
                        },
                        Some(msg(Action::Changed))
                    )
                ]
                .spacing(6)
                .align_y(Center),
            );
            body = body.push(small(
                if self.current().ssh.is_some() {
                    "SSH · En fazla 40 sembol. Daraltmak için sembol tara."
                } else {
                    "En fazla 600 kaynak dosyada 2.000 sembol ve açık sohbetlerdeki değişiklikler."
                },
                c.muted,
            ));
            let q = s.query.trim().to_lowercase();
            let contains = |x: &str| x.to_lowercase().contains(&q);
            let paths = s
                .index
                .keys()
                .chain(s.activity.keys())
                .filter(|p| {
                    let hits = s.index.get(*p);
                    let events = s.activity.get(*p);
                    (!s.changed || events.is_some())
                        && (q.is_empty()
                            || contains(p)
                            || hits.is_some_and(|hs| hs.iter().any(|h| contains(&h.name)))
                            || events.is_some_and(|vs| vs.iter().any(|v| contains(&v.agent))))
                })
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            let pages = paths.len().div_ceil(PAGE).max(1);
            let page = s.page.min(pages - 1);
            body = body.push(
                row![
                    small(format!("{} dosya", paths.len()), c.fg),
                    space().width(Fill),
                    press_small(
                        "‹",
                        Look::Plain,
                        page.checked_sub(1).map(|p| msg(Action::Page(p)))
                    ),
                    small(format!("{} / {pages}", page + 1), c.muted),
                    press_small(
                        "›",
                        Look::Plain,
                        (page + 1 < pages).then(|| msg(Action::Page(page + 1)))
                    )
                ]
                .align_y(Center)
                .spacing(6),
            );
            for p in paths.into_iter().skip(page * PAGE).take(PAGE) {
                let count = s.index.get(p).map_or(0, Vec::len);
                let last = s.activity.get(p).and_then(|v| v.first());
                body = body.push(
                    row![
                        press_small(
                            cut(p, 54),
                            Look::Outline,
                            (!s.busy).then(|| msg(Action::File(p.clone())))
                        ),
                        space().width(Fill),
                        last.map(|v| small(&v.agent, c.success)),
                        small(format!("ƒ {count}"), c.muted)
                    ]
                    .align_y(Center)
                    .spacing(6),
                );
            }
        }
        if s.busy {
            body = body.push(small("Bekleniyor…", c.muted))
        }
        if !s.error.is_empty() {
            body = body.push(small(&s.error, c.red))
        }
        self.dialog(
            Dialog {
                title: super::DialogKind::Map.title().into(),
                sign: glyph("branch", c.fg, 18.),
                body,
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, Some(msg(Action::Open))),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 740.,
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
    fn imports_match_modules_and_symbols_but_skip_ambiguous_candidates() {
        let hit = |name: &str| SymbolHit {
            name: name.into(),
            path: String::new(),
            kind: String::new(),
            line: 1,
            signature: String::new(),
        };
        let files = BTreeMap::from([
            ("main.rs".into(), vec![hit("main")]),
            ("net.rs".into(), vec![hit("Conn")]),
            ("lib/user.rs".into(), vec![hit("User")]),
            ("test/user.rs".into(), vec![]),
        ]);
        let refs = links(
            &files,
            "main.rs",
            "mod net;\nuse crate::user;\nuse crate::main;\n// use crate::User;",
        );
        assert_eq!(refs, BTreeSet::from(["net.rs".into()]));
        let refs = links(&files, "main.rs", "import { User } from './user';");
        assert_eq!(refs, BTreeSet::from(["lib/user.rs".into()]));
    }
}
