//! Report concurrent ownership evidence, never infer authorship from a directory snapshot.
use super::{
    Act, App, Dialog, DialogKind, El, Ink, Look, Msg, Task, extra, glyph, press, press_small, small,
};
use crate::{diff, toast::Toast, view::cut};
use iced::{
    Alignment::Center,
    widget::{column, row},
};
use std::{
    collections::{BTreeMap, HashSet},
    time::{Duration, Instant},
};

use huddlemux_core::{system, write_targets};
use std::{path::PathBuf, sync::Arc};
type Lease = Arc<Vec<system::Lock>>;
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    tab: u64,
    turn: u64,
    dir: PathBuf,
    path: String,
}
impl Target {
    fn active(&self, t: &super::Tab) -> bool {
        t.id == self.tab
            && t.ssh.is_none()
            && t.busy
            && t.turn == self.turn
            && t.chat.cwd == self.dir
    }
}
#[derive(Default)]
pub struct State {
    held: BTreeMap<Target, Lease>,
    checked: Option<Instant>,
    warned: HashSet<(u64, u64, u64, u64)>,
    live_only: bool,
    focus_path: Option<String>,
}
#[derive(Debug, Clone)]
pub enum Action {
    Open,
    Visit(u64, u64),
    Review(super::automation::Project, u64, u64, String),
    Sandbox,
    Toggle,
    Lock(Target),
    Locked(Target, Result<Lease, String>),
    Unlock(Target),
}
fn msg(a: Action) -> Msg {
    Act::Conflicts(a).into()
}

type Span = (u32, u32);
#[derive(Default)]
struct Evidence {
    spans: Vec<Span>,
    pending: bool,
    tool: bool,
}
impl Evidence {
    fn record(&mut self, file: &diff::File, pending: bool) {
        self.pending |= pending;
        self.tool |= !pending;
        for run in file
            .hunks
            .iter()
            .filter(|h| h.numbered)
            .flat_map(|h| &h.runs)
        {
            let start = match run.kind {
                diff::Kind::Added => run.new,
                diff::Kind::Removed => run.old,
                _ => continue,
            };
            if start > 0 && run.lines > 0 && self.spans.len() < 64 {
                let span = (start, start.saturating_add(run.lines - 1));
                if !self.spans.contains(&span) {
                    self.spans.push(span);
                }
            }
        }
    }
    fn intersects(&self, other: &Self) -> Option<Span> {
        self.spans.iter().find_map(|&(a, b)| {
            other.spans.iter().find_map(|&(c, d)| {
                let (lo, hi) = (a.max(c), b.min(d));
                (lo <= hi).then_some((lo, hi))
            })
        })
    }
}
fn relative(dir: &str, path: &str) -> Option<String> {
    if path.is_empty() || path.len() > 4096 {
        return None;
    }
    let dir = dir.replace('\\', "/");
    let path = path.replace('\\', "/");
    let mut s = path
        .strip_prefix(dir.trim_end_matches('/'))
        .and_then(|p| p.strip_prefix('/'))
        .unwrap_or(&path);
    while let Some(rest) = s.strip_prefix("./") {
        s = rest
    }
    if s.starts_with('/') || s.contains(':') || s.split('/').any(|p| matches!(p, ".." | "")) {
        return None;
    }
    Some(s.to_owned())
}
struct Owner {
    tab: u64,
    doc: u64,
    turn: u64,
    label: String,
    start: Option<i64>,
    end: Option<i64>,
    active: bool,
    evidence: Evidence,
}
impl Owner {
    fn concurrent(&self, other: &Self) -> bool {
        if self.tab == other.tab {
            return false;
        }
        if self.active && other.active {
            return true;
        }
        let Some((a, b)) = self.start.zip(other.start) else {
            return false;
        };
        let end = |o: &Owner| {
            if o.active {
                i64::MAX
            } else {
                o.end.unwrap_or(i64::MIN)
            }
        };
        a < end(other) && b < end(self)
    }
}
type Groups = BTreeMap<String, Vec<Owner>>;
impl App {
    fn competing(&self, project: &super::automation::Project, live_only: bool) -> Groups {
        let mut groups = Groups::new();
        if project.dir.is_empty() {
            return groups;
        }
        for tab in self
            .tabs
            .iter()
            .filter(|t| (!live_only || t.busy) && &self.automation_project(t) == project)
        {
            for d in tab
                .docs
                .iter()
                .rev()
                .filter(|d| d.attempt.is_some())
                .take(if live_only { 1 } else { 12 })
            {
                let Some(a) = d.attempt.as_deref() else {
                    continue;
                };
                let active = tab.busy && a.id == tab.turn;
                if live_only && !active {
                    continue;
                }
                let mut evidence = BTreeMap::<String, Evidence>::new();
                let mut add = |file: &diff::File, pending| {
                    if let Some(path) = relative(&project.dir, &file.path) {
                        evidence.entry(path).or_default().record(file, pending);
                    }
                    if let Some(path) = relative(&project.dir, &file.from) {
                        let e = evidence.entry(path).or_default();
                        e.pending |= pending;
                        e.tool |= !pending;
                    }
                };
                for file in tab
                    .pending
                    .iter()
                    .filter(|r| r.turn == a.id)
                    .flat_map(|r| &r.wish.files)
                    .take(256)
                {
                    add(file, true)
                }
                for file in a
                    .steps
                    .iter()
                    .rev()
                    .take(128)
                    .flat_map(|s| &s.files)
                    .take(256)
                {
                    add(file, false)
                }
                if !live_only && let Some(t) = &a.touched {
                    for f in t.files.iter().take(256) {
                        if let Some(path) = relative(&project.dir, &f.path) {
                            evidence.entry(path).or_default();
                        }
                    }
                }
                for (path, evidence) in evidence {
                    groups.entry(path).or_default().push(Owner {
                        tab: tab.id,
                        turn: a.id,
                        doc: d.key,
                        label: format!("{} · {}", a.connection.label(), cut(&tab.title, 28)),
                        start: a.started,
                        end: a.ended,
                        active,
                        evidence,
                    });
                }
            }
        }
        groups.retain(|_, owners| owners.len() > 1);
        groups
    }
    pub(super) fn live_conflicts(&self, project: &super::automation::Project) -> Vec<String> {
        self.competing(project, true).into_keys().collect()
    }
    pub(super) fn conflicts_follow(&mut self) -> Task<Msg> {
        self.extra
            .suite
            .conflicts
            .held
            .retain(|target, _| self.tabs.iter().any(|t| target.active(t)));
        if self
            .extra
            .suite
            .conflicts
            .checked
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
        {
            return Task::none();
        }
        self.extra.suite.conflicts.checked = Some(Instant::now());
        if self.tabs.iter().filter(|t| t.busy).take(2).count() < 2 {
            self.extra.suite.conflicts.warned.clear();
            return Task::none();
        }
        let mut counts = BTreeMap::new();
        for t in self.tabs.iter().filter(|t| t.busy) {
            *counts.entry(self.automation_project(t)).or_insert(0usize) += 1;
        }
        for (project, _) in counts.into_iter().filter(|(_, n)| *n > 1) {
            for (path, owners) in self.competing(&project, true) {
                for (a, b) in pairs(&owners) {
                    if self
                        .extra
                        .suite
                        .conflicts
                        .warned
                        .insert((a.tab, a.doc, b.tab, b.doc))
                    {
                        let host = project.space.as_deref().unwrap_or("localhost");
                        let label =
                            format!("{host} · {} · {}", cut(&project.dir, 42), cut(&path, 42));
                        let review = Action::Review(project.clone(), a.tab, a.doc, path.clone());
                        return self.toast(
                            Toast::new(format!(
                                "{} · {label}",
                                crate::lang::say("İki eşzamanlı tur aynı dosyayı bildiriyor.")
                            ))
                            .action("İncele", msg(review)),
                        );
                    }
                }
            }
        }
        Task::none()
    }
    pub(super) fn conflicts_act(&mut self, action: Action) -> Task<Msg> {
        match action {
            Action::Lock(target) => {
                if self.tabs.iter().any(|t| target.active(t))
                    && !self.extra.suite.conflicts.held.contains_key(&target)
                {
                    let target2 = target.clone();
                    return super::blocking(
                        move || {
                            let mut args = vec!["--writes".into(), target2.path, "reserve".into()];
                            let paths = write_targets::parse(&target2.dir, &mut args)?;
                            write_targets::acquire(&system::own()?, &paths).map(Arc::new)
                        },
                        move |res| msg(Action::Locked(target.clone(), res)),
                    );
                }
            }
            Action::Locked(target, res) => {
                if self.tabs.iter().any(|t| target.active(t)) {
                    match res {
                        Ok(lock) => {
                            self.extra.suite.conflicts.held.insert(target, lock);
                        }
                        Err(e) => return self.toast(Toast::error(e)),
                    }
                }
            }
            Action::Unlock(target) => {
                self.extra.suite.conflicts.held.remove(&target);
            }
            Action::Open => {
                self.extra.suite.conflicts.live_only = false;
                self.extra.suite.conflicts.focus_path = None;
            }
            Action::Review(project, tab, doc, path) => {
                if !self.tabs.iter().any(|t| {
                    t.id == tab
                        && self.automation_project(t) == project
                        && t.docs.iter().any(|d| d.key == doc)
                }) {
                    return self.toast(Toast::error("Sohbet kapandı veya hedef değişti."));
                }
                let focus = self.update(Msg::Focus(tab));
                if self.current().id != tab {
                    return focus;
                }
                let open = self.suite_act(Act::Open(DialogKind::Conflicts));
                self.extra.suite.conflicts.focus_path = Some(path);
                return Task::batch([focus, open]);
            }
            Action::Toggle => self.extra.suite.conflicts.live_only ^= true,
            Action::Sandbox => return self.slash("/sandbox"),
            Action::Visit(tab, doc) => {
                let project = self.automation_project(self.current());
                if self.tabs.iter().any(|t| {
                    t.id == tab
                        && self.automation_project(t) == project
                        && t.docs.iter().any(|d| d.key == doc)
                }) {
                    return Task::batch([
                        self.update(extra::Act::Leave.into()),
                        self.update(Msg::Focus(tab)),
                    ])
                    .chain(Task::done(crate::walk::Act::To(tab, doc).into()));
                }
            }
        }
        Task::none()
    }
    pub(super) fn conflicts_card(&self, c: Ink) -> El<'_> {
        let live = self.extra.suite.conflicts.live_only;
        let groups = self.competing(&self.automation_project(self.current()), live);
        let mut groups = groups.into_iter().collect::<Vec<_>>();
        groups
            .sort_by_key(|(path, _)| Some(path) != self.extra.suite.conflicts.focus_path.as_ref());
        let mut body=column![
            small("Açık sohbet başına son 12 tur. Yama satırları farklı dosya sürümlerine ait olabilir.",c.muted),
            small("Çakışma varsa ikinci izni beklet. Yeni işleri ayrı çalışma alanında başlat.",c.muted),
            press_small(if live{"Geçmişi de göster"}else{"Yalnızca çalışanlar"},Look::Outline,Some(msg(Action::Toggle)))
        ].spacing(8);
        if self.current().ssh.is_none() {
            body=body.push(small("Kilit yalnızca hedefini bildiren yerel işleri engeller. Ajanı durdurmaz ve tur bitince kalkar.",c.muted));
            for target in self
                .extra
                .suite
                .conflicts
                .held
                .keys()
                .filter(|k| k.dir == self.current().chat.cwd)
            {
                body = body.push(
                    row![
                        small(cut(&target.path, 42), c.fg),
                        press_small(
                            "Kilidi bırak",
                            Look::Outline,
                            Some(msg(Action::Unlock(target.clone())))
                        )
                    ]
                    .spacing(8),
                );
            }
        }
        let mut total = 0;
        for (path, owners) in &groups {
            for (a, b) in pairs(owners) {
                total += 1;
                if total > 40 {
                    break;
                }
                body = body.push(small(path.clone(), c.fg));
                if let Some((lo, hi)) = a.evidence.intersects(&b.evidence) {
                    body = body.push(small(format!("Olası satır çakışması · {lo}–{hi}"), c.red))
                } else if !a.evidence.tool && !a.evidence.pending
                    || !b.evidence.tool && !b.evidence.pending
                {
                    body = body.push(small(
                        "Klasör değişikliği gözlendi. Yazarı kesin değil.",
                        c.muted,
                    ))
                } else {
                    body = body.push(small("Ortak dosya · Satır çakışması doğrulanmadı.", c.gold))
                }
                for owner in [a, b] {
                    let state = if owner.evidence.pending {
                        "İzin bekliyor"
                    } else if owner.active {
                        "Çalışıyor"
                    } else {
                        "Tamamlandı"
                    };
                    let target = Target {
                        tab: owner.tab,
                        turn: owner.turn,
                        dir: self.current().chat.cwd.clone(),
                        path: path.clone(),
                    };
                    let available = owner.active
                        && self.current().ssh.is_none()
                        && !self
                            .extra
                            .suite
                            .conflicts
                            .held
                            .keys()
                            .any(|k| k.dir == target.dir && k.path == target.path);
                    body = body.push(
                        row![
                            press_small(
                                owner.label.clone(),
                                Look::Outline,
                                Some(msg(Action::Visit(owner.tab, owner.doc)))
                            ),
                            small(state, c.muted),
                            available.then(|| press_small(
                                "Tur için kilitle",
                                Look::Outline,
                                Some(msg(Action::Lock(target)))
                            ))
                        ]
                        .spacing(8)
                        .align_y(Center),
                    );
                }
            }
            if total > 40 {
                break;
            }
        }
        if total == 0 {
            body = body.push(small(
                "Bildirilen eşzamanlı dosya değişikliği yok.",
                c.muted,
            ))
        }
        if total > 40 {
            body = body.push(small("İlk 40 eşleşme gösteriliyor.", c.muted))
        }
        self.dialog(
            Dialog {
                sign: glyph("branch", c.fg, 18.),
                title: super::DialogKind::Conflicts.title().into(),
                body,
                bar: row![
                    super::back_to_hub(),
                    press("Deneme kopyası", Look::Outline, Some(msg(Action::Sandbox))),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 640.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}
fn pairs(owners: &[Owner]) -> impl Iterator<Item = (&Owner, &Owner)> {
    owners.iter().enumerate().flat_map(|(i, a)| {
        owners[i + 1..]
            .iter()
            .filter(move |b| a.concurrent(b))
            .map(move |b| (a, b))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_scope_and_line_ranges_are_conservative() {
        assert_eq!(
            relative("/repo", "/repo/src/a.rs").as_deref(),
            Some("src/a.rs")
        );
        assert_eq!(
            relative("C:/repo", r"C:\repo\src\a.rs").as_deref(),
            Some("src/a.rs")
        );
        assert_eq!(relative("/repo", "/repo2/src/a.rs"), None);
        assert_eq!(relative("/repo", "lib/../a"), None);
        let a = Evidence {
            spans: vec![(42, 96)],
            ..Default::default()
        };
        let b = Evidence {
            spans: vec![(78, 120)],
            ..Default::default()
        };
        assert_eq!(a.intersects(&b), Some((78, 96)));
        assert_eq!(a.intersects(&Evidence::default()), None);
    }
    #[test]
    fn only_overlapping_turns_of_distinct_tabs_are_candidates() {
        let owner = |tab, start, end| Owner {
            tab,
            doc: 1,
            turn: 1,
            label: String::new(),
            start: Some(start),
            end: Some(end),
            active: false,
            evidence: Evidence::default(),
        };
        let group = [owner(1, 1, 5), owner(1, 2, 6), owner(2, 5, 7)];
        assert_eq!(pairs(&group).count(), 1);
    }
}
