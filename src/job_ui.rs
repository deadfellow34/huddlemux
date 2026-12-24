use crate::{
    approval,
    chat::Chat,
    inspect::{self, Keys},
    model::{Provider, clean},
    paint::*,
    terminal::{self, Screen},
};
pub use huddlemux_core::jobs::{Jobs, cancelled};
use std::{io, thread, time::Duration};
pub trait JobUi {
    fn command(&mut self, verb: &str, arg: &str, chat: &Chat) -> Result<(), String>;
    fn list(&self) -> Result<(), String>;
    fn panel(&mut self, wait: bool, target: Option<usize>) -> io::Result<()>;
}
impl JobUi for Jobs {
    fn command(&mut self, verb: &str, arg: &str, chat: &Chat) -> Result<(), String> {
        self.poll();
        let result = match verb {
            "/run" => {
                if !enabled() {
                    return Err(
                        "/run için etkileşimli terminal ve tek seferlik onay gerekli.".into(),
                    );
                }
                let plan = huddlemux_core::jobs::Plan::new(&chat.cwd, arg)?;
                if !approval::ask("Yerel komut", &plan.detail) {
                    return Ok(());
                }
                self.run(plan)
            }
            "/agent" => {
                let (name, rest) = arg
                    .split_once(char::is_whitespace)
                    .ok_or("/agent codex|claude [--api] GÖREV")?;
                let p = Provider::parse(name)?;
                let rest = rest.trim_start();
                let prompt = rest.strip_prefix("--api ");
                if rest == "--api" {
                    return Err("API ajanı için görev yaz.".into());
                }
                self.agent(
                    chat,
                    p,
                    prompt.is_some(),
                    prompt.unwrap_or(rest).trim(),
                    false,
                )
            }
            "/stop" => {
                let at = self.index(arg)?;
                self.stop_at(at);
                crate::output(&self.jobs[at].summary())
            }
            "/wait" => {
                let target = if arg.is_empty() {
                    None
                } else {
                    Some(self.jobs[self.index(arg)?].id)
                };
                if enabled() && self.waiting(target) {
                    self.panel(true, target).map_err(|e| e.to_string())?;
                } else {
                    while self.waiting(target) {
                        thread::sleep(Duration::from_millis(35));
                        self.poll();
                    }
                }
                self.list()
            }
            "/agents" | "/output" if !arg.is_empty() => {
                let job = &self.jobs[self.index(arg)?];
                inspect::show(&job.summary(), &job.text())
            }
            "/agents" if enabled() => self.panel(false, None).map_err(|e| e.to_string()),
            "/agents" => self.list(),
            _ => Err("/agents veya /output NUMARA".into()),
        };
        result?;
        if matches!(verb, "/run" | "/agent")
            && let Some(j) = self.jobs.last()
        {
            crate::output(&format!("  {}  ·  /agents", j.summary()))?
        }
        Ok(())
    }
    fn list(&self) -> Result<(), String> {
        if self.jobs.is_empty() {
            return crate::output("Görev yok. /agent veya /run ile başlat.");
        }
        for job in &self.jobs {
            crate::output(&job.summary())?
        }
        Ok(())
    }

    fn panel(&mut self, wait: bool, target: Option<usize>) -> io::Result<()> {
        let mut screen = Screen::open()?;
        let mut input = terminal::input(false);
        let mut keys = Keys::default();
        let mut at = self
            .jobs
            .iter()
            .position(|j| Some(j.id) == target)
            .unwrap_or_else(|| self.jobs.len().saturating_sub(1));
        let (mut scroll, mut big, mut confirm) = (0usize, false, false);
        let mut last = None;
        let mut max = 0;
        loop {
            self.poll();
            if wait && !self.waiting(target) {
                return Ok(());
            }
            let size = terminal::size();
            let (w, h) = (size.0.saturating_sub(1), size.1.saturating_sub(1));
            let count = if big {
                0
            } else {
                (h / 3).max(1).min(self.jobs.len())
            };
            let page = h.saturating_sub(count + 5).max(1);
            let selected = self.jobs.get(at);
            let rev = selected.map(|j| j.output.lock().unwrap().revision);
            let elapsed = self.jobs.first().map(|j| j.started.elapsed().as_secs());
            let state = (size, at, scroll, big, confirm, rev, elapsed, self.running());
            if last != Some(state) {
                last = Some(state);
                let mut rows = vec![
                    style(
                        SKY,
                        format!(
                            "  AJANLAR   ·  {} çalışıyor  ·  {} görev",
                            self.running(),
                            self.jobs.len()
                        ),
                    ),
                    rule(w),
                ];
                let top = at.saturating_sub(count.saturating_sub(1));
                for (i, j) in self.jobs.iter().enumerate().skip(top).take(count) {
                    let line = format!(" {} {}", if i == at { "❯" } else { " " }, j.summary());
                    rows.push(if i == at {
                        style(ACTIVE, pad(&line, w))
                    } else {
                        line
                    });
                }
                if let Some(job) = selected {
                    rows.push(style(
                        GOLD,
                        if big {
                            job.summary()
                        } else {
                            format!("  {}", clean(&job.dir.to_string_lossy()))
                        },
                    ));
                    let text = job.text();
                    let lines = text.lines().collect::<Vec<_>>();
                    max = lines.len().saturating_sub(page);
                    scroll = scroll.min(max);
                    if text.is_empty() {
                        rows.push(style(DIM, "  Henüz çıktı yok."));
                    } else {
                        rows.extend(
                            lines
                                .iter()
                                .skip(max - scroll)
                                .take(page)
                                .map(|s| format!("  {s}")),
                        );
                    }
                } else {
                    rows.push("  /agent codex GÖREV   ·   /agent claude GÖREV".into());
                    rows.push("  /run PROGRAM ARGÜMANLAR".into());
                }
                rows.resize(h.saturating_sub(2), String::new());
                rows.push(rule(w));
                rows.push(if confirm {
                    style(ROSE, " Durdurmak için tekrar x · diğer tuşlar vazgeç")
                } else {
                    style(
                        DIM,
                        if big {
                            " ↑↓ kaydır  PgUp/PgDn  Enter liste  x durdur  q çık"
                        } else {
                            " ↑↓ seç  Enter büyüt  PgUp/PgDn  x durdur  q çık"
                        },
                    )
                });
                rows.truncate(size.1);
                for line in &mut rows {
                    *line = clip(line, w);
                }
                screen.paint(&rows)?;
            }
            let k = keys.next(&mut input)?;
            if k == 0 {
                continue;
            }
            let ok = confirm;
            confirm = false;
            match k {
                b'q' | 3 | 4 => return Ok(()),
                b'k' if !big => {
                    at = at.saturating_sub(1);
                    scroll = 0
                }
                b'j' if !big => {
                    at = (at + 1).min(self.jobs.len().saturating_sub(1));
                    scroll = 0
                }
                b'k' => scroll = (scroll + 1).min(max),
                b'j' => scroll = scroll.saturating_sub(1),
                b'K' => scroll = (scroll + page).min(max),
                b'J' => scroll = scroll.saturating_sub(page),
                b'g' => scroll = max,
                b'G' => scroll = 0,
                13 | 10 if selected.is_some() => big = !big,
                b'x' if selected.is_some_and(|j| j.child.is_some()) => {
                    if ok {
                        self.stop_at(at);
                    } else {
                        confirm = true;
                    }
                }
                _ => {}
            }
        }
    }
}

// Split argv locally. There is no implicit shell, globbing or variable expansion.
