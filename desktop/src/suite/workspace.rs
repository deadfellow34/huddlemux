//! Issues, pull requests and CI of GitHub, and the tunnels to ports of the other computer.
pub mod preview;
use super::{Act, gh, pages::github};
use crate::{
    app::{App, Msg},
    toast::Toast,
};
use huddlemux_core::{
    github::Overview as GithubOverview,
    ops::{CiRun, PrComment},
    tunnel::{Tunnel, extract_ports},
};
use iced::Task;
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
    /// One of the numbers in `pages::github`.
    pub tab: u8,
    pub ci_runs: Vec<CiRun>,
    /// The run whose output is on its way.
    pub ci_asked: u64,
    pub ci_log: String,
    pub pr_comments_pr: u64,
    pub pr_comments: Vec<PrComment>,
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
                    return self.toast(Toast::error("Çekme isteğine bir başlık yaz."));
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
                let g = &mut self.extra.suite.github;
                g.tab = tab.min(github::PULLS);
                g.ci_log.clear();
                if tab == github::RUNS {
                    return self.github_act(Act::CiRefresh);
                }
                // What went wrong belongs to the page before.
                match std::mem::take(&mut g.error).is_empty() {
                    true => Task::none(),
                    false => self.github_act(Act::GithubRefresh),
                }
            }
            Act::CiRefresh => {
                self.extra.suite.github.loading = true;
                self.extra.suite.github.error.clear();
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
            Act::CiFetchLog(id) => {
                self.extra.suite.github.ci_asked = id;
                self.suite_bridge_v21(
                    json!({"op":"ci","action":"log","item_id":id}),
                    |v| Ok(v["log"].as_str().unwrap_or_default().to_owned()),
                    move |dir| huddlemux_core::ops::ci_failed_log(&dir, id),
                    move |res| here(Act::CiLogLoaded(res)),
                )
            }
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
                let g = &mut self.extra.suite.github;
                (g.tab, g.pr_comments_pr, g.loading) = (github::REMARKS, pr, true);
                g.pr_comments.clear();
                g.error.clear();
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
                    "Çekme isteği açıldı.".into()
                } else {
                    format!("Çekme isteği açıldı: {url}")
                };
                Task::batch([
                    self.toast(Toast::new(msg)),
                    self.suite_act(Act::GithubRefresh),
                ])
            }
            Act::GithubPrCreated(Err(e)) => self.toast(Toast::error(gh::plain(&e))),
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
            Act::CiLogLoaded(res) => {
                let g = &mut self.extra.suite.github;
                g.ci_asked = 0;
                match res {
                    Ok(log) if log.trim().is_empty() => {
                        self.toast(Toast::new("GitHub bu çalıştırma için çıktı vermedi."))
                    }
                    Ok(log) => {
                        g.ci_log = log;
                        self.hub_top()
                    }
                    Err(e) => self.toast(Toast::error(gh::plain(&e))),
                }
            }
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
                    // Some servers listen only on the newer one of its two addresses.
                    let cmd = p.tunnel(local_p, "localhost", remote_p)?;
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
                let p = &self.extra.suite.preview;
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
}
