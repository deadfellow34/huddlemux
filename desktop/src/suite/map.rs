//! Project map. Search definitions on demand, then read only a selected file.
//! Observed changes come from the open project tabs, never a guessed assignment.
use super::{Act, App, Msg, Task, automation::Project, extra};
use crate::touched;
use huddlemux_core::{
    json as wire, ops,
    symbols::{self, SymbolHit},
};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Default)]
pub struct State {
    pub(super) project: Option<Project>,
    pub(super) revision: u64,
    pub(super) query: String,
    pub(super) index: BTreeMap<String, Vec<SymbolHit>>,
    pub(super) activity: BTreeMap<String, Vec<Visit>>,
    pub(super) changed: bool,
    /// The project is too large, so only a part of it is here.
    pub(super) cut: bool,
    pub(super) page: usize,
    pub(super) detail: Option<String>,
    pub(super) source: String,
    pub(super) edges: BTreeSet<String>,
    pub(super) line: usize,
    pub(super) error: String,
    pub(super) busy: bool,
}
pub(super) struct Visit {
    pub(super) tab: u64,
    pub(super) turn: u64,
    pub(super) agent: String,
    pub(super) time: i64,
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Query(String),
    Search,
    /// Only the files that the open chats have changed.
    Changed(bool),
    Page(usize),
    File(String),
    Line(usize),
    Back,
    Visit(usize),
    Indexed(u64, Result<symbols::Found, String>),
    Read(u64, Result<String, String>),
}
pub(super) fn msg(a: Action) -> Msg {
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
                                agent: crate::view::provider_name(a.connection.provider())
                                    .to_owned(),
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
                        s.cut = found.cut;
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
            Action::Changed(only) => {
                s.changed = only;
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
