//! #4 GitHub Issues/PRs, #5 Split-Pane (2x1 / 2x2 across local & multi-SSH),
//! #6 Embedded Interactive Terminal (PTY + ANSI), and #7 SSH Port Tunnels.
pub mod preview;
use super::Act;
use crate::{
    app::{App, Msg, Tab},
    dialog::Dialog,
    extra,
    kit::{Look, field, mark, notice, press, press_small, scroll, segmented, switch},
    theme::{Ink, mono, surface, weight},
    toast::Toast,
    view::{El, cut, glyph, short_name, small},
};
use huddlemux_core::{
    github::Overview as GithubOverview,
    ops::{CiRun, PrComment},
    tunnel::{Tunnel, extract_ports},
    vt::VtGrid,
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Task,
    font::Weight,
    widget::{Column, column, container, rich_text, row, space, span},
};
use serde_json::json;

#[derive(Default)]
pub struct GithubState {
    /// Whose data this is.
    project: Option<super::automation::Project>,
    pub data: GithubOverview,
    pub loading: bool,
    pub error: String,
    pub pr_title: String,
    pub pr_draft: bool,
    /// 0 = Issue & PR, 1 = Actions CI (#7), 2 = PR Review Comments (#8).
    pub tab: u8,
    pub ci_runs: Vec<CiRun>,
    pub ci_log: String,
    pub pr_comments_pr: u64,
    pub pr_comments: Vec<PrComment>,
}

#[derive(Default)]
pub struct SplitState {
    /// 0 = 2x1 side-by-side, 1 = 2x2 grid (up to 4 tabs across local & multiple SSH hosts).
    pub layout: u8,
    pub slots: [u64; 4],
    pub drafts: [String; 4],
    parked: std::collections::HashMap<(usize, u64), String>,
}

impl SplitState {
    fn pick(&mut self, slot: usize, tab: u64) {
        let previous = std::mem::replace(&mut self.slots[slot], tab);
        if previous != tab {
            let draft = std::mem::take(&mut self.drafts[slot]);
            if !draft.is_empty() {
                self.parked.insert((slot, previous), draft);
            }
            self.drafts[slot] = self.parked.remove(&(slot, tab)).unwrap_or_default();
        }
    }
}

pub struct TermTab {
    pub title: String,
    pub buffer: String,
    pub grid: VtGrid,
    pub running: bool,
    /// Ends the command. Its other side waits for as long as one runs.
    stop: Option<std::sync::mpsc::Sender<()>>,
}
impl TermTab {
    fn new(n: usize) -> Self {
        Self {
            title: format!("Terminal {n}"),
            buffer: String::new(),
            grid: VtGrid::new(huddlemux_core::vt::COLUMNS, 26),
            running: false,
            stop: None,
        }
    }
}

pub struct TermState {
    project: Option<super::automation::Project>,
    /// Those of the other projects. What runs in them goes on.
    parked: std::collections::HashMap<(Option<String>, String), Parked>,
    pub tabs: Vec<TermTab>,
    pub active: usize,
    pub input: String,
    /// #13 Persistent `tmux` session mode (survives SSH disconnect / sleep).
    pub use_tmux: bool,
    /// #15 Live Web Preview probe result for `/ports`.
    preview: preview::Preview,
}

/// The terminals of a project that is not in view.
struct Parked {
    tabs: Vec<TermTab>,
    active: usize,
    input: String,
}
impl Default for Parked {
    fn default() -> Self {
        Self {
            tabs: vec![TermTab::new(1)],
            active: 0,
            input: String::new(),
        }
    }
}
impl Parked {
    /// There is something in them to come back to.
    fn used(&self) -> bool {
        let used = |t: &TermTab| t.running || !t.buffer.is_empty();
        !self.input.is_empty() || self.tabs.len() > 1 || self.tabs.iter().any(used)
    }
}
impl TermState {
    /// The terminals of a project change places with those in view.
    fn turn_to(&mut self, project: super::automation::Project) {
        use std::mem::replace;
        // Only the connection is a new one.
        if self.shows(&project) {
            self.project = Some(project);
            return;
        }
        let next = self.parked.remove(&project.storage_key());
        let next = next.unwrap_or_default();
        let left = Parked {
            tabs: replace(&mut self.tabs, next.tabs),
            active: replace(&mut self.active, next.active),
            input: replace(&mut self.input, next.input),
        };
        if let Some(previous) = self.project.replace(project)
            && left.used()
        {
            self.parked.insert(previous.storage_key(), left);
        }
    }
    fn shows(&self, project: &super::automation::Project) -> bool {
        let shown = self.project.as_ref().map(|p| p.storage_key());
        shown == Some(project.storage_key())
    }
    /// A command has ended, maybe in a project that is not in view.
    fn ended(&mut self, of: &super::automation::Project, nth: usize, res: Result<String, String>) {
        let tabs = match self.shows(of) {
            true => Some(&mut self.tabs),
            false => self.parked.get_mut(&of.storage_key()).map(|p| &mut p.tabs),
        };
        let Some(t) = tabs.and_then(|tabs| tabs.get_mut(nth)) else {
            return;
        };
        t.running = false;
        t.stop = None;
        match res {
            Ok(out) => {
                if self.use_tmux {
                    t.grid.clear();
                }
                t.grid.feed(&out);
                if !out.ends_with('\n') {
                    t.grid.feed("\r\n");
                }
            }
            Err(e) => t.grid.feed(&format!("\x1b[31m{e}\x1b[0m\r\n")),
        }
        t.buffer = t.grid.render_ansi();
    }
}

impl Default for TermState {
    fn default() -> Self {
        Self {
            project: None,
            parked: Default::default(),
            tabs: vec![TermTab::new(1)],
            active: 0,
            input: String::new(),
            use_tmux: false,
            preview: preview::Preview::default(),
        }
    }
}

/// Minimal ANSI SGR color parser so embedded PTY outputs render with real colors.
pub(super) fn ansi_spans(text: &str, c: Ink) -> Vec<iced::widget::text::Span<'static, ()>> {
    let mut out = Vec::new();
    let mut color: Option<Color> = None;
    let mut bold = false;
    let mut rest = text;
    while let Some(esc) = rest.find('\x1b') {
        let before = &rest[..esc];
        if !before.is_empty() {
            let mut sp = span::<(), _>(before.to_owned());
            if let Some(col) = color {
                sp = sp.color(col);
            }
            if bold {
                sp = sp.font(weight(Weight::Bold));
            }
            out.push(sp);
        }
        let after = &rest[esc + 1..];
        if let Some(body) = after.strip_prefix('[')
            && let Some(end) = body.find(|ch: char| ch.is_ascii_alphabetic())
        {
            if body.as_bytes()[end] == b'm' {
                for code in body[..end].split(';') {
                    match code {
                        "" | "0" => {
                            color = None;
                            bold = false;
                        }
                        "1" => bold = true,
                        "31" | "91" => color = Some(c.red),
                        "32" | "92" => color = Some(c.success),
                        "33" | "93" => color = Some(c.gold),
                        "34" | "94" | "36" | "96" => color = Some(c.copper),
                        "90" => color = Some(c.muted),
                        _ => {}
                    }
                }
            }
            rest = &body[end + 1..];
        } else {
            rest = after;
        }
    }
    if !rest.is_empty() {
        let mut sp = span::<(), _>(rest.to_owned());
        if let Some(col) = color {
            sp = sp.color(col);
        }
        if bold {
            sp = sp.font(weight(Weight::Bold));
        }
        out.push(sp);
    }
    out
}

impl App {
    // --- #4 GitHub Issues & PRs ---
    pub(super) fn github_act(&mut self, act: Act) -> Task<Msg> {
        let project = self.automation_project(self.current());
        let act = match act {
            Act::GithubFor(of, answer) if self.extra.suite.github.project.as_ref() == Some(&of) => {
                return self.github_answer(*answer);
            }
            Act::GithubFor(..) => return Task::none(),
            act => act,
        };
        if self.extra.suite.github.project.as_ref() != Some(&project) {
            self.extra.suite.github = GithubState {
                project: Some(project.clone()),
                ..GithubState::default()
            };
            // The row that was pressed belongs to the project before.
            if let Act::GithubSolve(..)
            | Act::CiFetchLog(_)
            | Act::CiFixInChat
            | Act::PrCommentFix(_) = act
            {
                return self.github_act(Act::GithubRefresh);
            }
        }
        let here = move |answer| Act::GithubFor(project.clone(), Box::new(answer)).into();
        match act {
            Act::GithubRefresh => {
                self.extra.suite.github.loading = true;
                self.extra.suite.github.error.clear();
                self.suite_bridge(
                    json!({"op":"github","action":"list"}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::github::decode(&p))
                    },
                    |dir| huddlemux_core::github::list(&dir),
                    move |res| here(Act::GithubLoaded(res)),
                )
            }
            Act::GithubSolve(num, title) => {
                self.extra.card = None;
                let (dir, far) = self.suite_target();
                let conn = self.current().chat.connection;
                let prompt = format!(
                    "GitHub Issue #{num}: {title}\n\nBu issue'yu incele, kök nedeni bul, çöz ve testleri çalıştır."
                );
                match self.begins((&dir, far.as_deref()), conn, prompt) {
                    Ok((tab, sent)) => Task::batch([sent, self.update(Msg::Focus(tab))]),
                    Err(e) => self.toast(Toast::error(e)),
                }
            }
            Act::GithubPrTitle(s) => {
                self.extra.suite.github.pr_title = s;
                Task::none()
            }
            Act::GithubPrDraft(d) => {
                self.extra.suite.github.pr_draft = d;
                Task::none()
            }
            Act::GithubCreatePr => {
                let title = self.extra.suite.github.pr_title.trim().to_owned();
                let draft = self.extra.suite.github.pr_draft;
                if title.is_empty() {
                    return self.toast(Toast::error("PR başlığı yaz."));
                }
                let t2 = title.clone();
                self.suite_bridge(
                    json!({"op":"github","action":"create_pr","title":title,"body":"","draft":draft}),
                    |v| Ok(v["url"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::github::create_pr(&dir, &t2, "", draft),
                    move |res| here(Act::GithubPrCreated(res)),
                )
            }
            Act::GithubTab(tab) => {
                self.extra.suite.github.tab = tab.min(2);
                if tab == 1 {
                    return self.github_act(Act::CiRefresh);
                }
                Task::none()
            }
            Act::CiRefresh => {
                self.extra.suite.github.loading = true;
                self.suite_bridge_v21(
                    json!({"op":"ci","action":"runs"}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::ops::decode_ci(&p))
                    },
                    |dir| huddlemux_core::ops::ci_runs(&dir),
                    move |res| here(Act::CiLoaded(res)),
                )
            }
            Act::CiFetchLog(id) => self.suite_bridge_v21(
                json!({"op":"ci","action":"log","item_id":id}),
                |v| Ok(v["log"].as_str().unwrap_or_default().to_owned()),
                move |dir| huddlemux_core::ops::ci_failed_log(&dir, id),
                move |res| here(Act::CiLogLoaded(res)),
            ),
            Act::CiFixInChat => {
                let log = self.extra.suite.github.ci_log.trim().to_owned();
                if log.is_empty() {
                    return Task::none();
                }
                self.inject_into_draft(format!(
                    "GitHub Actions CI hatasını analiz edip düzelt:\n```\n{log}\n```"
                ));
                self.extra.card = None;
                crate::app::focus()
            }
            Act::PrCommentsLoad(pr) => {
                self.extra.suite.github.tab = 2;
                self.extra.suite.github.pr_comments_pr = pr;
                self.extra.suite.github.loading = true;
                self.suite_bridge_v21(
                    json!({"op":"ci","action":"pr_comments","pr":pr}),
                    |v| {
                        let raw = v.to_string();
                        let p = huddlemux_core::json::parse(raw.as_bytes())
                            .unwrap_or(huddlemux_core::json::Value::Null);
                        Ok(huddlemux_core::ops::decode_pr_comments(&p))
                    },
                    move |dir| huddlemux_core::ops::pr_comments(&dir, pr),
                    move |res| here(Act::PrCommentsLoaded(pr, res)),
                )
            }
            Act::PrCommentFix(idx) => {
                if let Some(cm) = self.extra.suite.github.pr_comments.get(idx).cloned() {
                    let loc = if cm.line > 0 {
                        format!("{}:{}", cm.path, cm.line)
                    } else {
                        cm.path
                    };
                    self.inject_into_draft(format!(
                        "PR #{} inceleme yorumunu (`{loc}`, @{}) inceleyip gerekli düzeltmeyi yap:\n> {}",
                        self.extra.suite.github.pr_comments_pr, cm.author, cm.body
                    ));
                    self.extra.card = None;
                    return crate::app::focus();
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn github_answer(&mut self, answer: Act) -> Task<Msg> {
        match answer {
            Act::GithubLoaded(Ok(data)) => {
                self.extra.suite.github.loading = false;
                self.extra.suite.github.data = data;
                Task::none()
            }
            Act::GithubLoaded(Err(e)) => {
                self.extra.suite.github.loading = false;
                self.extra.suite.github.error = e;
                Task::none()
            }
            Act::GithubPrCreated(Ok(url)) => {
                self.extra.suite.github.pr_title.clear();
                let msg = if url.is_empty() {
                    "PR oluşturuldu.".into()
                } else {
                    format!("PR açıldı: {url}")
                };
                Task::batch([
                    self.toast(Toast::new(msg)),
                    self.suite_act(Act::GithubRefresh),
                ])
            }
            Act::GithubPrCreated(Err(e)) => self.toast(Toast::error(e)),
            Act::CiLoaded(Ok(runs)) => {
                self.extra.suite.github.loading = false;
                self.extra.suite.github.ci_runs = runs;
                Task::none()
            }
            Act::CiLoaded(Err(e)) => {
                self.extra.suite.github.loading = false;
                self.extra.suite.github.error = e;
                Task::none()
            }
            Act::CiLogLoaded(Ok(log)) => {
                self.extra.suite.github.ci_log = log;
                Task::none()
            }
            Act::CiLogLoaded(Err(e)) => self.toast(Toast::error(e)),
            // Another one was asked for meanwhile, and its answer may come first.
            Act::PrCommentsLoaded(pr, _) if pr != self.extra.suite.github.pr_comments_pr => {
                Task::none()
            }
            Act::PrCommentsLoaded(_, Ok(list)) => {
                self.extra.suite.github.loading = false;
                self.extra.suite.github.pr_comments = list;
                Task::none()
            }
            Act::PrCommentsLoaded(_, Err(e)) => {
                self.extra.suite.github.loading = false;
                self.extra.suite.github.error = e;
                Task::none()
            }
            _ => Task::none(),
        }
    }

    pub(super) fn github_card(&self, c: Ink) -> El<'_> {
        let g = &self.extra.suite.github;
        let err = (!g.error.is_empty()).then(|| notice("warn", c.red, g.error.as_str(), c));
        let nav = [
            ("Issue & PR", g.tab == 0, Act::GithubTab(0).into()),
            ("Actions CI", g.tab == 1, Act::GithubTab(1).into()),
            ("PR Yorumları", g.tab == 2, Act::GithubTab(2).into()),
        ];
        if g.tab == 1 {
            let runs = g.ci_runs.iter().map(|r| {
                let failed = r.conclusion.eq_ignore_ascii_case("failure");
                let ok = r.conclusion.eq_ignore_ascii_case("success");
                let tone = if failed {
                    c.red
                } else if ok {
                    c.success
                } else {
                    c.copper
                };
                container(
                    row![
                        crate::kit::lamp(tone),
                        container(small(
                            format!(
                                "{} · {} ({})",
                                cut(&r.name, 42),
                                r.branch,
                                if r.conclusion.is_empty() {
                                    &r.status
                                } else {
                                    &r.conclusion
                                }
                            ),
                            c.fg
                        ))
                        .width(Fill),
                        failed.then(|| press_small(
                            "Hata logu",
                            Look::Danger,
                            Some(Act::CiFetchLog(r.id).into())
                        )),
                        (!r.url.is_empty()).then(|| press_small(
                            "Aç",
                            Look::Outline,
                            Some(Msg::OpenLink(r.url.clone()))
                        ))
                    ]
                    .spacing(6)
                    .align_y(Center),
                )
                .padding([7, 10])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))
                .into()
            });
            return self.dialog(
                Dialog {
                    sign: glyph("branch", c.fg, 18.),
                    title: super::DialogKind::Github.title().into(),
                    body: column![
                        segmented(nav, c),
                        err,
                        g.loading.then(|| small("GitHub yükleniyor…", c.muted)),
                        (!g.loading && g.ci_runs.is_empty())
                            .then(|| small("CI çalıştırması bulunamadı.", c.muted)),
                        Column::with_children(runs).spacing(6),
                        (!g.ci_log.is_empty()).then(|| container(
                            column![
                                row![
                                    small("Kırılan CI hata logu", c.red),
                                    space().width(Fill),
                                    press_small(
                                        "CI hatasını sohbete aktar",
                                        Look::Primary,
                                        Some(Act::CiFixInChat.into())
                                    )
                                ]
                                .align_y(Center),
                                crate::lang::own(cut(&g.ci_log, 1600))
                                    .size(11.5)
                                    .font(mono())
                                    .color(c.fg)
                                    .width(Fill)
                            ]
                            .spacing(6)
                        )
                        .padding(10)
                        .width(Fill)
                        .style(move |_| surface(c.sunken, c.line(), 8.)))
                    ],
                    bar: row![
                        super::back_to_hub(),
                        press("Yenile", Look::Outline, Some(Act::CiRefresh.into())),
                        press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                    ],
                    width: 760.,
                    leave: extra::Act::Leave.into(),
                },
                c,
            );
        }
        if g.tab == 2 {
            let rows = g.pr_comments.iter().enumerate().map(|(i, cm)| {
                container(
                    column![
                        row![
                            small(
                                format!("@{} · {}:{}", cm.author, cm.path, cm.line),
                                c.copper
                            ),
                            space().width(Fill),
                            press_small("Çöz", Look::Primary, Some(Act::PrCommentFix(i).into()))
                        ]
                        .align_y(Center),
                        small(cut(&cm.body, 220), c.fg)
                    ]
                    .spacing(4),
                )
                .padding([8, 10])
                .width(Fill)
                .style(move |_| surface(c.sunken, c.line(), 8.))
                .into()
            });
            return self.dialog(
                Dialog {
                    sign: glyph("branch", c.fg, 18.),
                    title: "GitHub PR inceleme yorumları".into(),
                    body: column![
                        segmented(nav, c),
                        err,
                        small(
                            if g.pr_comments_pr > 0 {
                                format!("PR #{} yorumları", g.pr_comments_pr)
                            } else {
                                "Issue & PR sekmesinden bir PR’ın “Yorumlar” düğmesine bas.".into()
                            },
                            c.muted
                        ),
                        (!g.loading && g.pr_comments_pr > 0 && g.pr_comments.is_empty())
                            .then(|| small("Bu PR’da satır yorumu yok.", c.muted)),
                        Column::with_children(rows).spacing(6),
                    ],
                    bar: row![
                        super::back_to_hub(),
                        press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                    ],
                    width: 760.,
                    leave: extra::Act::Leave.into(),
                },
                c,
            );
        }
        let issues = g.data.issues.iter().take(12).map(|i| {
            let solve = press_small(
                "Çöz",
                Look::Primary,
                Some(Act::GithubSolve(i.number, i.title.clone()).into()),
            );
            let open = (!i.url.is_empty())
                .then(|| press_small("Aç", Look::Outline, Some(Msg::OpenLink(i.url.clone()))));
            container(
                row![
                    small(format!("#{}", i.number), c.copper),
                    container(small(cut(&i.title, 58), c.fg)).width(Fill),
                    open,
                    solve
                ]
                .spacing(8)
                .align_y(Center),
            )
            .padding([7, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
            .into()
        });
        let prs = g.data.prs.iter().take(10).map(|p| {
            let comments = press_small(
                "Yorumlar",
                Look::Outline,
                Some(Act::PrCommentsLoad(p.number).into()),
            );
            let open = (!p.url.is_empty())
                .then(|| press_small("Aç", Look::Outline, Some(Msg::OpenLink(p.url.clone()))));
            container(
                row![
                    small(format!("#{}", p.number), c.success),
                    container(small(format!("{} ({})", cut(&p.title, 44), p.branch), c.fg))
                        .width(Fill),
                    comments,
                    open
                ]
                .spacing(8)
                .align_y(Center),
            )
            .padding([7, 10])
            .width(Fill)
            .style(move |_| surface(c.sunken, c.line(), 8.))
            .into()
        });
        let pr_bar = row![
            field("Yeni PR başlığı…", &g.pr_title)
                .on_input(|s| Act::GithubPrTitle(s).into())
                .on_submit(Act::GithubCreatePr.into()),
            small("Taslak", c.muted),
            switch(g.pr_draft, Act::GithubPrDraft(!g.pr_draft).into(), c),
            press(
                "PR aç",
                Look::Primary,
                (!g.pr_title.trim().is_empty()).then(|| Act::GithubCreatePr.into())
            )
        ]
        .spacing(8)
        .align_y(Center);
        let no_issues =
            (!g.loading && g.data.issues.is_empty()).then(|| small("Açık issue yok.", c.muted));
        let no_prs = (!g.loading && g.data.prs.is_empty()).then(|| small("Açık PR yok.", c.muted));
        self.dialog(
            Dialog {
                sign: glyph("branch", c.fg, 18.),
                title: super::DialogKind::Github.title().into(),
                body: column![
                    segmented(nav, c),
                    err,
                    g.loading.then(|| small("GitHub yükleniyor…", c.muted)),
                    small(format!("Açık Issue'lar ({})", g.data.issues.len()), c.muted),
                    no_issues,
                    Column::with_children(issues).spacing(6),
                    small(format!("Açık PR'lar ({})", g.data.prs.len()), c.muted),
                    no_prs,
                    Column::with_children(prs).spacing(6),
                    pr_bar
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Yenile", Look::Outline, Some(Act::GithubRefresh.into())),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 760.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    // --- #5 Split-Pane (2x1 / 2x2 across local & multi-SSH hosts) ---
    pub(super) fn ensure_split_slots(&mut self) {
        let ids: Vec<u64> = self.tabs.iter().map(|t| t.id).collect();
        let split = &mut self.extra.suite.split;
        split.parked.retain(|(_, id), _| ids.contains(id));
        for (i, slot) in split.slots.into_iter().enumerate() {
            if slot == 0 || !ids.contains(&slot) {
                let tab = ids.get(i).or_else(|| ids.first()).copied().unwrap_or(0);
                split.pick(i, tab);
            }
        }
    }

    pub(super) fn split_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::SplitMode(m) => {
                self.extra.suite.split.layout = m.min(1);
                self.ensure_split_slots();
            }
            Act::SplitPick(slot, tab_id) => {
                if slot < 4 {
                    self.extra.suite.split.pick(slot, tab_id);
                }
            }
            Act::SplitDraft(slot, text) => {
                if slot < 4 {
                    self.extra.suite.split.drafts[slot] = text;
                }
            }
            Act::SplitSend(slot) => {
                if slot >= 4 {
                    return Task::none();
                }
                let tab_id = self.extra.suite.split.slots[slot];
                let text = self.extra.suite.split.drafts[slot].trim().to_owned();
                if text.is_empty() {
                    return Task::none();
                }
                return match self.suite_send(tab_id, text) {
                    Ok(sent) => {
                        self.extra.suite.split.drafts[slot].clear();
                        sent
                    }
                    Err(why) => self.toast(Toast::error(why)),
                };
            }
            _ => {}
        }
        Task::none()
    }

    fn split_pane_box<'a>(&'a self, slot: usize, c: Ink) -> El<'a> {
        let tab_id = self.extra.suite.split.slots[slot];
        let tab: Option<&Tab> = self.tabs.iter().find(|t| t.id == tab_id);
        let Some(t) = tab else {
            return container(small("Boş bölme", c.muted))
                .padding(14)
                .width(Fill)
                .height(Fill)
                .style(move |_| surface(c.sunken, c.line(), 10.))
                .into();
        };
        let host = match &t.ssh {
            Some(s) => format!("SSH · {}", cut(&s.space, 14)),
            None => "Yerel".into(),
        };
        let cycle = self.tabs.iter().position(|x| x.id == tab_id).map(|i| {
            let next = self.tabs[(i + 1) % self.tabs.len()].id;
            press_small(
                "Değiştir",
                Look::Outline,
                Some(Act::SplitPick(slot, next).into()),
            )
        });
        let focus_btn = press_small("Tam ekran", Look::Outline, Some(Msg::Focus(t.id)));
        let head = row![
            mark(t.chat.connection.provider(), 14., c),
            crate::lang::own(cut(&t.title, 20))
                .size(12.5)
                .color(c.fg)
                .font(weight(Weight::Medium)),
            small(host, c.muted),
            space().width(Fill),
            cycle,
            focus_btn
        ]
        .spacing(6)
        .align_y(Center);
        let msgs = t.docs.iter().rev().take(6).rev().map(|d| {
            let who = if d.user {
                "Sen"
            } else {
                short_name(t.chat.connection)
            };
            let tone = if d.user { c.copper } else { c.fg };
            column![
                crate::lang::text(who)
                    .size(12.5)
                    .color(tone)
                    .font(weight(Weight::Medium)),
                small(cut(&d.handed(), 280), c.fg)
            ]
            .spacing(2)
            .into()
        });
        let input = row![
            field("Mesaj yaz…", &self.extra.suite.split.drafts[slot])
                .on_input(move |s| Act::SplitDraft(slot, s).into())
                .on_submit(Act::SplitSend(slot).into()),
            press_small("Gönder", Look::Primary, Some(Act::SplitSend(slot).into()))
        ]
        .spacing(6)
        .align_y(Center);
        container(
            column![
                head,
                scroll(Column::with_children(msgs).spacing(8)).height(Fill),
                input
            ]
            .spacing(8)
            .height(Fill),
        )
        .padding(10)
        .width(Fill)
        .height(Fill)
        .style(move |_| surface(c.sunken, c.line(), 10.))
        .into()
    }

    pub(super) fn split_card(&self, c: Ink) -> El<'_> {
        let sp = &self.extra.suite.split;
        let modes = [
            ("2×1 Yan Yana", sp.layout == 0, Act::SplitMode(0).into()),
            ("2×2 Dörtlü Grid", sp.layout == 1, Act::SplitMode(1).into()),
        ];
        let grid_h = (self.height - 230.).clamp(300., 500.);
        let grid: El<'_> = if sp.layout == 0 {
            container(row![self.split_pane_box(0, c), self.split_pane_box(1, c)].spacing(10))
                .height(grid_h)
                .width(Fill)
                .into()
        } else {
            container(
                column![
                    row![self.split_pane_box(0, c), self.split_pane_box(1, c)]
                        .spacing(10)
                        .height(Fill),
                    row![self.split_pane_box(2, c), self.split_pane_box(3, c)]
                        .spacing(10)
                        .height(Fill),
                ]
                .spacing(10),
            )
            .height(grid_h)
            .width(Fill)
            .into()
        };
        self.dialog(
            Dialog {
                sign: glyph("columns", c.fg, 18.),
                title: super::DialogKind::Split.title().into(),
                body: column![
                    row![
                        small(
                            "Yerel ve farklı SSH sunucularındaki sohbetleri aynı anda yan yana yönet.",
                            c.muted
                        ),
                        space().width(Fill),
                        segmented(modes, c)
                    ]
                    .align_y(Center),
                    grid
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: (self.width - 64.).clamp(680., 1120.),
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    // --- #6 Embedded PTY Terminal ---
    fn tmux_session(&self, idx: usize) -> String {
        let scope =
            huddlemux_core::cache::hash(self.automation_project(self.current()).storage_key());
        format!("hmux_{scope:016x}_{}", idx + 1)
    }

    pub(super) fn prepare_terminal(&mut self) {
        let project = self.automation_project(self.current());
        let term = &mut self.extra.suite.term;
        if term.project.as_ref() == Some(&project) {
            return;
        }
        term.turn_to(project)
    }

    pub(super) fn term_act(&mut self, act: Act) -> Task<Msg> {
        if let Act::TermDone(origin, idx, res) = act {
            self.extra.suite.term.ended(&origin, idx, res);
            return Task::none();
        }
        let target = self.automation_project(self.current());
        let shown = self.extra.suite.term.shows(&target);
        self.prepare_terminal();
        if !shown {
            return Task::none();
        }
        match act {
            Act::TermInput(s) => self.extra.suite.term.input = s,
            Act::TermClear => {
                let idx = self.extra.suite.term.active;
                if let Some(t) = self.extra.suite.term.tabs.get_mut(idx) {
                    t.buffer.clear();
                    t.grid.clear();
                }
            }
            Act::TermNew => {
                let n = self.extra.suite.term.tabs.len() + 1;
                if n <= 6 {
                    self.extra.suite.term.tabs.push(TermTab::new(n));
                    self.extra.suite.term.active = n - 1;
                }
            }
            Act::TermStop => {
                let term = &mut self.extra.suite.term;
                if let Some(t) = term.tabs.get_mut(term.active) {
                    t.stop = None
                }
            }
            Act::TermTmux(on) => self.extra.suite.term.use_tmux = on,
            Act::TermSendKey(key) => {
                let idx = self.extra.suite.term.active;
                let sess = self.tmux_session(idx);
                let (s2, k2) = (sess.clone(), key.clone());
                return self.suite_bridge_v21(
                    json!({"op":"tmux","action":"key","session":sess,"key":key}),
                    |v| Ok(v["output"].as_str().unwrap_or_default().to_owned()),
                    move |_| huddlemux_core::vt::tmux_send_key(&s2, &k2),
                    move |res| Act::TermDone(target.clone(), idx, res).into(),
                );
            }
            Act::TermCapture => {
                let idx = self.extra.suite.term.active;
                let sess = self.tmux_session(idx);
                let s2 = sess.clone();
                return self.suite_bridge_v21(
                    json!({"op":"tmux","action":"capture","session":sess}),
                    |v| Ok(v["output"].as_str().unwrap_or_default().to_owned()),
                    move |_| huddlemux_core::vt::tmux_capture(&s2),
                    move |res| Act::TermDone(target.clone(), idx, res).into(),
                );
            }
            Act::TermSelect(i) => {
                if i < self.extra.suite.term.tabs.len() {
                    self.extra.suite.term.active = i;
                }
            }
            Act::TermRun => {
                let line = self.extra.suite.term.input.trim().to_owned();
                if line.is_empty() {
                    return Task::none();
                }
                let idx = self.extra.suite.term.active;
                let tab = self.extra.suite.term.tabs.get(idx);
                if tab.is_none_or(|t| t.running) {
                    return Task::none();
                }
                self.extra.suite.term.input.clear();
                if let Some(t) = self.extra.suite.term.tabs.get_mut(idx) {
                    t.running = true;
                    t.grid.feed(&format!("\x1b[36m$ {line}\x1b[0m\r\n"));
                    t.buffer = t.grid.render_ansi();
                }
                if self.extra.suite.term.use_tmux {
                    let sess = self.tmux_session(idx);
                    let (s2, l2) = (sess.clone(), line.clone());
                    return self.suite_bridge_v21(
                        json!({"op":"tmux","action":"run","session":sess,"command":line}),
                        |v| Ok(v["output"].as_str().unwrap_or_default().to_owned()),
                        move |dir| huddlemux_core::vt::tmux_run(&s2, &dir, &l2),
                        move |res| Act::TermDone(target.clone(), idx, res).into(),
                    );
                }
                let line_local = line.clone();
                let (goes_on, stop) = std::sync::mpsc::channel();
                self.extra.suite.term.tabs[idx].stop = Some(goes_on);
                return self.suite_check(
                    self.current(),
                    json!({"op":"verify","command":line}),
                    stop,
                    |v| Ok(v["output"].as_str().unwrap_or_default().to_owned()),
                    move |dir, stop| {
                        #[cfg(unix)]
                        {
                            if huddlemux_core::pty::available() {
                                let dir_s = dir.to_string_lossy();
                                let quoted_dir = format!("'{}'", dir_s.replace('\'', "'\\''"));
                                let cd_cmd = format!("cd {quoted_dir} && {line_local}");
                                return huddlemux_core::pty::run_in_pty(
                                    "/bin/sh",
                                    &["-c", &cd_cmd],
                                    std::time::Duration::from_secs(30),
                                );
                            }
                        }
                        use huddlemux_core::jobs::wait::{self, Cut};
                        match wait::run(&dir, &line_local, Some(&stop), wait::LONGEST) {
                            Ok(end) => Ok(end.text),
                            Err(Cut::Stopped) => Err("Durduruldu.".into()),
                            Err(Cut::Late) => {
                                Err("Komut 15 dakikada bitmedi ve durduruldu.".into())
                            }
                            Err(Cut::Failed(why)) => Err(why),
                        }
                    },
                    move |res| Act::TermDone(target.clone(), idx, res).into(),
                );
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn term_card(&self, c: Ink) -> El<'_> {
        let tm = &self.extra.suite.term;
        let compact = self.width < 920. && tm.tabs.len() > 2;
        let tabs = tm.tabs.iter().enumerate().map(|(i, t)| {
            (
                if compact {
                    t.title.strip_prefix("Terminal ").unwrap_or(&t.title)
                } else {
                    &t.title
                },
                i == tm.active,
                Act::TermSelect(i).into(),
            )
        });
        let active = tm.tabs.get(tm.active);
        let text = active.map_or("", |t| t.buffer.as_str());
        let spans = ansi_spans(
            if text.is_empty() {
                "Komut yazıp Enter'a bas. Çıktı, komut bitince görünür. Yazı bekleyen programlar için Kalıcı tmux'u aç."
            } else {
                text
            },
            c,
        );
        let screen = container(
            scroll(
                rich_text(spans)
                    .size(12.5)
                    .font(mono())
                    .line_height(1.45)
                    .color(c.fg)
                    .width(Fill),
            )
            .anchor_bottom()
            .height((self.height - if tm.use_tmux { 302. } else { 254. }).clamp(48., 360.)),
        )
        .padding(12)
        .width(Fill)
        .style(move |_| surface(c.sunken, c.line(), 8.));
        let input = row![
            field(
                "Komut yaz (ör. ls -la, git status, cargo check)…",
                &tm.input
            )
            .on_input(|s| Act::TermInput(s).into())
            .on_submit(Act::TermRun.into()),
            match active {
                Some(t) if t.running && t.stop.is_some() =>
                    press("Durdur", Look::Danger, Some(Act::TermStop.into())),
                _ => {
                    let free = active.is_some_and(|t| !t.running);
                    press("Çalıştır", Look::Primary, free.then(|| Act::TermRun.into()))
                }
            }
        ]
        .spacing(8)
        .align_y(Center);
        self.dialog(
            Dialog {
                sign: glyph("shell", c.fg, 18.),
                title: super::DialogKind::Terminal.title().into(),
                body: column![
                    row![
                        segmented(tabs, c),
                        space().width(Fill),
                        small("Kalıcı tmux", c.muted),
                        switch(tm.use_tmux, Act::TermTmux(!tm.use_tmux).into(), c),
                        if tm.tabs.len() < 6 {
                            press_small("+ Sekme", Look::Outline, Some(Act::TermNew.into()))
                        } else {
                            crate::kit::tip(
                                small("6/6", c.muted),
                                "Sekme sınırına ulaşıldı",
                                iced::widget::tooltip::Position::Top,
                            )
                        },
                        press_small("Temizle", Look::Outline, Some(Act::TermClear.into()))
                    ]
                    .spacing(6)
                    .align_y(Center),
                    tm.use_tmux.then(|| row![
                        small("Canlı TUI tuşları (btop / vim / lazygit):", c.muted),
                        space().width(Fill),
                        press_small(
                            "Ctrl+C",
                            Look::Danger,
                            Some(Act::TermSendKey("C-c".into()).into())
                        ),
                        press_small(
                            "q",
                            Look::Outline,
                            Some(Act::TermSendKey("q".into()).into())
                        ),
                        press_small(
                            "Ekranı yenile",
                            Look::Outline,
                            Some(Act::TermCapture.into())
                        ),
                    ]
                    .spacing(6)
                    .align_y(Center)),
                    screen
                ],
                bar: row![
                    input,
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 820.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }

    // --- #7 SSH Port Tunnels ---
    /// The connection to this computer was closed by the user, and its tunnels go with it.
    pub(crate) fn close_tunnels(&self, computer: &str) {
        if let Ok(mut list) = self.extra.suite.tunnels.lock() {
            list.retain(|t| t.of != computer)
        }
    }
    pub(super) fn detected_ports(&self) -> Vec<u16> {
        let mut ports = Vec::new();
        for d in self.current().docs.iter().rev().take(12) {
            for p in extract_ports(&d.handed()) {
                if !ports.contains(&p) {
                    ports.push(p);
                }
            }
        }
        ports
    }

    pub(super) fn tunnel_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::TunnelRemote(s) => self.extra.suite.tunnel_port = s,
            Act::TunnelLocal(s) => self.extra.suite.tunnel_local = s,
            Act::TunnelOpen(local_p, remote_p) => {
                let Some(link) = self.ssh_link() else {
                    return self.toast(Toast::error(
                        "Port tüneli için bir SSH sohbeti açık olmalı.",
                    ));
                };
                let p = link.profile.clone();
                let tunnels = self.extra.suite.tunnels.clone();
                let pipe = std::sync::Arc::downgrade(&link.pipe);
                // The same one again only shows its page.
                let known = tunnels.lock().ok().and_then(|mut list| {
                    let same = |t: &&mut Tunnel| {
                        (&t.of, t.local_port, t.remote_port) == (&p.id(), local_p, remote_p)
                    };
                    let known = list.iter_mut().find(same)?;
                    known.alive().then(|| known.url())
                });
                if let Some(url) = known {
                    return self.update(Msg::OpenLink(url));
                }
                let opens = move || {
                    let cmd = p.tunnel(local_p, remote_p)?;
                    let tunnel = Tunnel::open(p.id(), p.name.clone(), cmd, local_p, remote_p)?;
                    let url = tunnel.url();
                    let mut list = tunnels.lock().map_err(|e| e.to_string())?;
                    // The user may have disconnected while it was opening.
                    if pipe.upgrade().is_none_or(|p| p.closed()) {
                        return Err(super::place::CLOSED.into());
                    }
                    list.retain_mut(Tunnel::alive);
                    list.push(tunnel);
                    Ok(url)
                };
                return Task::batch([
                    self.toast(Toast::new("Tünel açılıyor…")),
                    crate::app::blocking(opens, |res| Act::TunnelOpened(res).into()),
                ]);
            }
            Act::TunnelOpened(Ok(url)) => {
                return Task::batch([
                    self.toast(Toast::new(format!("Tünel açıldı: {url}"))),
                    self.update(Msg::OpenLink(url)),
                ]);
            }
            Act::TunnelOpened(Err(e)) => return self.toast(Toast::error(e)),
            Act::TunnelClose(i) => {
                if let Ok(mut list) = self.extra.suite.tunnels.lock()
                    && i < list.len()
                {
                    list.remove(i);
                }
                return self.toast(Toast::new("SSH port tüneli kapatıldı."));
            }
            Act::PreviewProbe(port) => return self.check_preview(port),
            Act::Preview(action) => return self.preview_act(action),
            Act::PreviewSendError => {
                let p = &self.extra.suite.term.preview;
                if p.project.as_ref() != Some(&self.automation_project(self.current())) {
                    return Task::none();
                }
                let rep = p.report.trim().replace("```", "` ` `");
                if !rep.is_empty() {
                    let intro = crate::lang::say("Bu yerel web yanıtını veya hatasını incele.");
                    self.inject_into_draft(format!("{intro}\n```\n{rep}\n```"));
                    self.extra.card = None;
                    return crate::app::focus();
                }
            }
            _ => {}
        }
        Task::none()
    }

    pub(super) fn tunnel_card(&self, c: Ink) -> El<'_> {
        let detected = self.detected_ports();
        let preview = &self.extra.suite.term.preview;
        let current = preview.project.as_ref() == Some(&self.automation_project(self.current()));
        let ssh = self.current().ssh.is_some();
        let actions = |port: Option<u16>| {
            row![
                press_small(
                    "Denetle",
                    Look::Outline,
                    port.filter(|_| !preview.pending)
                        .map(|p| Act::PreviewProbe(p).into())
                ),
                press_small(
                    "Ekran boyutları",
                    Look::Outline,
                    port.map(|p| Act::Preview(preview::Action::Responsive(p)).into())
                ),
                press_small(
                    "Tarayıcıda aç",
                    Look::Outline,
                    port.map(|p| Msg::OpenLink(preview::url(p)))
                )
            ]
            .spacing(6)
            .align_y(Center)
        };
        let det_rows = detected.iter().take(8).map(|&p| {
            let choices: El<'_> = if ssh {
                press_small(
                    "Tünel aç ve önizle",
                    Look::Primary,
                    Some(Act::TunnelOpen(p, p).into()),
                )
            } else {
                actions(Some(p)).into()
            };
            row![
                small(format!("localhost:{p}"), c.fg),
                space().width(Fill),
                choices
            ]
            .align_y(Center)
            .into()
        });
        let active_rows: Vec<El<'_>> = self
            .extra
            .suite
            .tunnels
            .lock()
            .map(|list| {
                list.iter()
                    .enumerate()
                    .map(|(i, t)| {
                        column![
                            row![
                                container(small(
                                    format!(
                                        "{} · 127.0.0.1:{} → :{}",
                                        cut(&t.host_label, 42),
                                        t.local_port,
                                        t.remote_port
                                    ),
                                    c.fg
                                ))
                                .width(Fill),
                                press_small(
                                    "Kapat",
                                    Look::Danger,
                                    Some(Act::TunnelClose(i).into())
                                )
                            ]
                            .align_y(Center),
                            actions(Some(t.local_port))
                        ]
                        .spacing(4)
                        .into()
                    })
                    .collect()
            })
            .unwrap_or_default();
        let remote_n = self
            .extra
            .suite
            .tunnel_port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|n| *n > 0);
        let local_n = if ssh && self.extra.suite.tunnel_local.trim().is_empty() {
            remote_n
        } else {
            self.extra.suite.tunnel_local.trim().parse::<u16>().ok()
        }
        .filter(|n| *n >= 1024);
        let local = field("Yerel port", &self.extra.suite.tunnel_local)
            .on_input(|s| Act::TunnelLocal(s).into());
        let manual: El<'_> = if ssh {
            row![
                field("Uzak port (ör. 3000)", &self.extra.suite.tunnel_port)
                    .on_input(|s| Act::TunnelRemote(s).into()),
                local,
                press(
                    "Tünel aç",
                    Look::Primary,
                    local_n
                        .zip(remote_n)
                        .map(|(l, r)| Act::TunnelOpen(l, r).into())
                )
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        } else {
            row![local, actions(local_n)]
                .spacing(8)
                .align_y(Center)
                .into()
        };
        self.dialog(
            Dialog {
                sign: glyph("globe", c.fg, 18.),
                title: super::DialogKind::Tunnels.title().into(),
                body: column![
                    ssh.then(||small("Uzak bilgisayardaki dev sunucularını SSH -L tüneliyle yerel tarayıcıda aç.", c.muted)),
                    small("Ekran boyutları, sayfayı tarayıcıda iki genişlikte açar. Denetle, HTTP yanıtını ölçer.",c.muted),
                    manual,
                    (!detected.is_empty()).then(|| small("Sohbette algılanan portlar", c.muted)),
                    Column::with_children(det_rows).spacing(6),
                    (!active_rows.is_empty()).then(|| small("Açık tüneller", c.muted)),
                    (ssh && active_rows.is_empty())
                        .then(|| small("Açık port tüneli yok.", c.muted)),
                    Column::with_children(active_rows).spacing(6),
                    (current && preview.pending).then(||small("HTTP yanıtı bekleniyor…",c.muted)),
                    (current && !preview.report.is_empty()).then(|| container(
                        column![
                            row![
                                small("Önizleme denetim çıktısı", c.muted),
                                space().width(Fill),
                                press_small("Yenile",Look::Outline,Some(Act::PreviewProbe(preview.port).into())),
                                press_small(
                                    "Taslağa ekle",
                                    Look::Primary,
                                    Some(Act::PreviewSendError.into())
                                )
                            ]
                            .align_y(Center),
                            crate::lang::own(cut(&preview.report, 1200))
                                .size(11.5)
                                .font(mono())
                                .color(c.fg)
                                .width(Fill)
                        ]
                        .spacing(6)
                    )
                    .padding(10)
                    .width(Fill)
                    .style(move |_| surface(c.sunken, c.line(), 8.)))
                ],
                bar: row![
                    super::back_to_hub(),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 640.,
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
    fn terminal_slot_is_scoped_by_project_across_reopens() {
        let mut a = App::new().0;
        a.tab().chat.cwd = "/first/example".into();
        a.prepare_terminal();
        let _ = a.term_act(Act::TermInput("ilk komut".into()));
        let old = a.automation_project(a.current());
        let first = a.tmux_session(0);
        assert_ne!(first, a.tmux_session(1));
        a.tab().chat.cwd = "/second/example".into();
        a.prepare_terminal();
        assert!(a.extra.suite.term.input.is_empty());
        let _ = a.term_act(Act::TermDone(old, 0, Ok("önceki çıktı".into())));
        assert!(a.extra.suite.term.tabs[0].buffer.is_empty());
        assert_ne!(first, a.tmux_session(0));
        a.tab().chat.cwd = "/first/example".into();
        a.prepare_terminal();
        assert_eq!(a.extra.suite.term.input, "ilk komut");
        assert!(a.extra.suite.term.tabs[0].buffer.contains("önceki çıktı"));
        assert_eq!(first, a.tmux_session(0));
        assert!(first.len() <= 40);
    }

    #[test]
    fn terminals_stay_when_only_the_connection_is_a_new_one() {
        let mut a = App::new().0;
        a.tab().chat.cwd = "/first/example".into();
        a.prepare_terminal();
        let _ = a.term_act(Act::TermInput("taslak".into()));
        let here = a.automation_project(a.current());
        let (goes_on, _stop) = std::sync::mpsc::channel();
        let term = &mut a.extra.suite.term;
        term.tabs[0].grid.feed("eski çıktı");
        term.tabs[0].buffer = "eski çıktı".into();
        (term.tabs[0].running, term.tabs[0].stop) = (true, Some(goes_on));
        for line in [Some(1), None, Some(2)] {
            term.turn_to(here.on_line(line));
            assert_eq!(
                (term.input.as_str(), term.tabs[0].running),
                ("taslak", true)
            );
            assert!(term.tabs[0].buffer.contains("eski çıktı") && term.parked.is_empty());
        }
        // What the old connection still had to say.
        term.ended(&here.on_line(Some(1)), 0, Err("koptu".into()));
        assert!(!term.tabs[0].running && term.tabs[0].buffer.contains("koptu"));
    }

    #[test]
    fn a_command_goes_on_while_another_project_is_in_view() {
        let mut a = App::new().0;
        a.tab().chat.cwd = "/first/example".into();
        a.prepare_terminal();
        let _ = a.term_act(Act::TermNew);
        let (goes_on, stop) = std::sync::mpsc::channel();
        let t = &mut a.extra.suite.term.tabs[1];
        (t.running, t.stop) = (true, Some(goes_on));
        let old = a.automation_project(a.current());
        let ends = || stop.try_recv() == Err(std::sync::mpsc::TryRecvError::Disconnected);
        // It is looked at with the first key press, or when its page opens.
        a.tab().chat.cwd = "/second/example".into();
        let _ = a.term_act(Act::TermInput("başka".into()));
        assert_eq!(a.extra.suite.term.tabs.len(), 1);
        assert!(!ends());
        a.tab().chat.cwd = "/first/example".into();
        a.prepare_terminal();
        let term = &a.extra.suite.term;
        assert!(term.active == 1 && term.tabs[1].running && !ends());
        // Its end comes before anybody has looked at the terminals of the other project.
        a.tab().chat.cwd = "/second/example".into();
        let _ = a.term_act(Act::TermDone(old, 1, Ok("bitti".into())));
        let t = &a.extra.suite.term.tabs[1];
        assert!(!t.running && t.buffer.contains("bitti") && ends());
    }

    #[test]
    fn changing_split_target_preserves_the_original_draft_only_for_its_tab() {
        let mut s = SplitState::default();
        s.pick(0, 11);
        s.drafts[0] = "İlk sohbet".into();
        s.pick(0, 12);
        assert!(s.drafts[0].is_empty());
        s.pick(0, 11);
        assert_eq!(s.drafts[0], "İlk sohbet");
    }
}
