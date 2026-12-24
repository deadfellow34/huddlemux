//! Local checks run automatically when enabled. Sending a patch requires a fresh confirmation.
use crate::{
    chat::Chat,
    git::{self, focus::Focus},
    inspect,
    jobs::{JobUi, Jobs},
    model::Provider,
    output, paint, transcript,
};
use std::path::PathBuf;

#[derive(Default)]
pub struct Work {
    pub jobs: Jobs,
    history: git::History,
    auto: Option<Automatic>,
}

struct Automatic {
    dir: PathBuf,
    previous: u64,
    provider: Option<Provider>,
}
impl Work {
    pub fn review_due(&self, chat: &Chat) -> bool {
        self.auto.as_ref().is_some_and(|a| a.dir == chat.cwd) && self.jobs.has_changes(&chat.cwd)
    }
    pub fn after(&mut self, chat: &Chat, turn: bool) {
        self.jobs.poll();
        let local = self.jobs.changed(&chat.cwd);
        if !(turn || local) {
            return;
        }
        let Some(auto) = self.auto.as_mut().filter(|a| a.dir == chat.cwd) else {
            return;
        };
        let patch = match git::diff(&chat.cwd, "") {
            Ok(diff) => diff,
            Err(e) => {
                transcript::warning(&format!("Otomatik inceleme başarısız. {e}"));
                return;
            }
        };
        let fingerprint = crate::cache::hash(&patch);
        let changed = auto.previous != fingerprint;
        auto.previous = fingerprint;
        if changed && !patch.is_empty() {
            let report = git::review(&patch);
            let _ = output(&report);
            if let Some(provider) = auto.provider
                && let Err(e) = self.model_review(chat, (provider, Focus::All), "", &patch, &report)
            {
                transcript::warning(&e);
            }
        }
    }
    pub fn command(&mut self, line: &str, chat: &Chat) -> Option<Result<(), String>> {
        let (verb, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let arg = rest.trim();
        Some(match verb {
            "/agents" | "/agent" | "/run" | "/stop" | "/wait" | "/output" => {
                self.jobs.command(verb, arg, chat)
            }
            "/worktree" => {
                let prepare = git::worktree::Worktree::prepare(&chat.cwd, arg);
                prepare.and_then(|plan| {
                    if paint::enabled()
                        && crate::approval::ask(
                            "Yeni Git çalışma ağacı",
                            &crate::json::quote(&plan.detail()),
                        )
                    {
                        output(&plan.apply(&chat.cwd)?)
                    } else {
                        Err("Çalışma ağacı oluşturulmadı.".into())
                    }
                })
            }
            "/git" => git::info(&chat.cwd, arg).and_then(|s| inspect::show("GIT", &s)),
            "/diff" => git::diff(&chat.cwd, arg).and_then(|s| inspect::show("DOSYA FARKI", &s)),
            "/ask" => {
                if !paint::enabled() {
                    return Some(Err("Etkileşimli onay gerekli.".into()));
                }
                self.question(chat, arg)
            }
            "/review" => self.review(chat, arg),
            "/undo" | "/redo" => self
                .history
                .action(&chat.cwd, arg, verb == "/redo", crate::approval::ask)
                .and_then(|s| output(&s)),
            _ => return None,
        })
    }
    fn review(&mut self, chat: &Chat, arg: &str) -> Result<(), String> {
        match arg {
            "auto on" | "auto codex" | "auto claude" => {
                let provider = Provider::parse(arg.strip_prefix("auto ").unwrap_or("")).ok();
                if provider.is_some() && !paint::enabled() {
                    return Err("Ajan incelemesi için etkileşimli terminal gerekli.".into());
                }
                let diff = git::diff(&chat.cwd, "")?;
                self.auto = Some(Automatic {
                    dir: chat.cwd.clone(),
                    previous: crate::cache::hash(&diff),
                    provider,
                });
                if let Some(p) = provider {
                    output(&format!(
                        "Değişen her fark için {p} incelemesinden önce onay sorulacak."
                    ))?;
                }

                output(
                    "Otomatik yerel inceleme açık. Yeni değişiklikler bu klasörde kontrol edilecek.",
                )?;
                return output(&git::review(&diff));
            }
            "auto off" => {
                self.auto = None;
                return output("Otomatik inceleme kapalı.");
            }
            "auto" => {
                return output(if self.auto.as_ref().is_some_and(|a| a.dir == chat.cwd) {
                    "Otomatik inceleme açık."
                } else {
                    "Otomatik inceleme kapalı. /review auto on"
                });
            }
            _ => {}
        }
        let (first, rest) = arg.split_once(' ').unwrap_or((arg, ""));
        let provider = Provider::parse(first).ok();
        let scope = if provider.is_some() { rest.trim() } else { arg };
        let (focus, scope) = match provider {
            Some(_) => Focus::split(scope)?,
            None => (Focus::All, scope),
        };
        if let Some(p) = provider
            && (scope == "--turn" || scope.starts_with("--select"))
        {
            return self.opinion(chat, p, scope);
        }
        let patch = git::diff(&chat.cwd, scope)?;
        if patch.is_empty() {
            return output("İncelenecek fark yok. /review --staged ile hazırlık alanını seç.");
        }
        let report = git::review(&patch);
        let Some(provider) = provider else {
            return inspect::show("YEREL İNCELEME", &report);
        };
        self.model_review(chat, (provider, focus), scope, &patch, &report)
    }
    fn question(&mut self, chat: &Chat, arg: &str) -> Result<(), String> {
        let q = git::opinion::Question::from_jobs(chat, arg, &self.jobs)?;
        let detail = crate::json::quote(&format!(
            "Bu bilgisayar · {} API · {} · Ücretlenebilir · Araçsız\n{}",
            q.provider,
            q.provider.key(),
            q.prompt
        ));
        if crate::approval::ask("Yan soru", &detail) {
            q.verify(chat)?;
            self.jobs.agent(chat, q.provider, true, &q.prompt, false)?;
            output("Yan soru başlatıldı. /agents ile izle.")?;
        }
        Ok(())
    }
    fn opinion(&mut self, chat: &Chat, p: Provider, scope: &str) -> Result<(), String> {
        if !paint::enabled() {
            return Err("Etkileşimli satır seçimi gerekli.".into());
        }
        let mut selection = git::opinion::Selection::open(chat, p, scope)?;
        output(
            "Abonelikte ek dosya erişimi engellenemiyor. Yalnızca doğrudan API ile ayrı ücretli inceleme yapılabilir.",
        )?;
        if selection.skipped > 0 {
            output(&format!(
                "{} dosyanın satırları seçilemez: yeni, taşınan, silinen, ikili veya gizli.",
                selection.skipped
            ))?
        }
        for (i, row) in selection.lines.iter().enumerate() {
            output(&format!(
                "{}  {}",
                i + 1,
                huddlemux_core::stream::visible(&row.label())
            ))?
        }
        loop {
            output(
                "Satır veya aralık ve isteğe bağlı not yaz (2-3 Sınır doğru mu?). Önizleme için boş Enter, iptal için /q.",
            )?;
            let typed = transcript::typed("")?;
            let Some(s) = typed.filter(|line| line.trim() != "/q") else {
                return Ok(());
            };
            if s.trim().is_empty() {
                break;
            }
            let (range, note) = s.trim().split_once(' ').unwrap_or((s.trim(), ""));
            let (a, b) = range.split_once('-').unwrap_or((range, range));
            let start = a.parse::<usize>().unwrap_or_default();
            let end = b.parse::<usize>().unwrap_or_default();
            if start == 0 || end < start || end > selection.lines.len() || note.len() > 512 {
                continue;
            }
            for n in start..=end {
                selection.notes.insert(n - 1, note.into());
            }
        }
        let preview = selection.preview()?;
        output(&preview)?;
        let detail = crate::json::quote(&format!(
            "{} · Yukarıdaki {} satırı gönder",
            selection.title(),
            selection.notes.len()
        ));
        if crate::approval::ask("İkinci görüş", &detail) {
            self.jobs
                .agent(chat, p, true, &selection.verified(chat)?, true)?;
            output("İkinci görüş başlatıldı. /agents ile izle.")?;
        }
        Ok(())
    }
    fn model_review(
        &mut self,
        chat: &Chat,
        (provider, focus): (Provider, Focus),
        scope: &str,
        patch: &str,
        report: &str,
    ) -> Result<(), String> {
        if !paint::enabled() {
            return Err("Modele fark göndermek için etkileşimli onay gerekli.".into());
        }
        output(&huddlemux_core::stream::visible(patch))?;
        let detail = git::review_detail(&chat.cwd, provider, focus, scope, patch, report)?;
        if !crate::approval::ask("Kod incelemesi", &detail) {
            return Ok(());
        }
        let prompt = git::reviewed_prompt(&chat.cwd, focus, scope, patch, report)?;
        self.jobs.agent(chat, provider, false, &prompt, true)?;
        if let Some(j) = self.jobs.jobs.last() {
            output(&format!("  {}  ·  /agents", j.summary()))?
        }
        Ok(())
    }
}
