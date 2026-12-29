//! Issues, pull requests and the runs of CI of the project.
use super::prelude::*;
use crate::suite::gh;
use huddlemux_core::{github::PullRequest, ops::CiRun};
use iced::widget::column;

/// So many of each are shown. The rest stands on the page of GitHub.
const SHOWN: usize = 30;
const LOG: usize = 6000;

pub(in crate::suite) const ISSUES: u8 = 0;
pub(in crate::suite) const RUNS: u8 = 1;
/// The remarks on one pull request, which has a way back to all of them.
pub(in crate::suite) const REMARKS: u8 = 2;
pub(in crate::suite) const PULLS: u8 = 3;

impl App {
    pub(in crate::suite) fn github_page(&self, c: Ink) -> Page<'_> {
        let g = &self.extra.suite.github;
        if g.tab == REMARKS {
            return self.github_remarks(c);
        }
        if g.tab == RUNS && !g.ci_log.is_empty() {
            return self.github_log(c);
        }
        let tab = |title, n| (title, g.tab == n, Act::GithubTab(n).into());
        let tabs = segmented(
            [
                tab("Sorunlar", ISSUES),
                tab("Çekme istekleri", PULLS),
                tab("CI", RUNS),
            ],
            c,
        );
        let again = || match g.tab {
            RUNS => Act::CiRefresh,
            _ => Act::GithubRefresh,
        };
        let page = |body| Page::new(body).top(tabs).refresh(again(), g.loading);
        if !g.error.is_empty() {
            return page(column![gh::trouble(&g.error, again().into(), c)]);
        }
        let list = match g.tab {
            RUNS => runs(&g.ci_runs, g.ci_asked, c),
            PULLS => pulls(&g.data.prs, c),
            _ => self.github_issues(c),
        };
        let empty = match g.tab {
            RUNS => "Bu projede henüz CI çalıştırması yok.",
            PULLS => "Açık çekme isteği yok.",
            _ => "Açık sorun yok.",
        };
        let list = match list {
            Some(list) => list,
            None if g.loading => waits("GitHub’dan okunuyor…", c),
            None => nothing("branch", empty, None, c),
        };
        match g.tab {
            PULLS => {
                let ready = !g.pr_title.trim().is_empty();
                let open = ready.then(|| Act::GithubCreatePr.into());
                page(column![list, self.github_new(c)]).action(press(
                    "Çekme isteği aç",
                    Look::Primary,
                    open,
                ))
            }
            _ => page(column![list]),
        }
    }
    fn github_issues(&self, c: Ink) -> Option<El<'_>> {
        let all = &self.extra.suite.github.data.issues;
        let rows = all.iter().take(SHOWN).map(|issue| {
            let solve = Act::GithubSolve(issue.number, issue.title.clone()).into();
            Item::own(issue.title.clone())
                .own_note(numbered(issue.number, &issue.labels.join(", ")), c)
                .maybe(browser(&issue.url, c))
                .act(press_small("Çözdür", Look::Outline, Some(solve)))
                .view(c)
        });
        let more = hint(
            "“Çözdür” yeni bir sohbet açar ve sorunu bu sohbetin asistanına verir.",
            c,
        );
        let list = part("Açık sorunlar", Some(count(all.len(), c)), rows, c);
        (!all.is_empty()).then(|| column![list, more].spacing(10).into())
    }
    /// The form for a new pull request.
    fn github_new(&self, c: Ink) -> El<'_> {
        let g = &self.extra.suite.github;
        let title = field("Bu daldaki değişiklik ne yapıyor?", &g.pr_title)
            .on_input(|s| Act::GithubPrTitle(s).into())
            .on_submit(Act::GithubCreatePr.into());
        let draft = setting(
            "Taslak olarak aç",
            "Hazır olduğunu GitHub’da sonra söylersin.",
            switch(g.pr_draft, Act::GithubPrDraft(!g.pr_draft).into(), c),
            c,
        );
        let fields = [
            Some(labelled("Yeni çekme isteğinin başlığı", title, None, c)),
            Some(draft),
        ];
        form(fields, c)
    }
    fn github_remarks(&self, c: Ink) -> Page<'_> {
        let g = &self.extra.suite.github;
        let title = match g.pr_comments_pr {
            0 => crate::lang::say("İnceleme yorumları").into_owned(),
            n => format!("#{n} · {}", crate::lang::say("İnceleme yorumları")),
        };
        let page = |body| Page::new(body).part(title, Act::GithubTab(PULLS));
        if !g.error.is_empty() {
            let again = Act::PrCommentsLoad(g.pr_comments_pr).into();
            return page(column![gh::trouble(&g.error, again, c)]);
        }
        if g.loading {
            return page(column![waits("Yorumlar okunuyor…", c)]);
        }
        if g.pr_comments.is_empty() {
            let words = "Bu çekme isteğinde satırlara yazılmış yorum yok.";
            return page(column![nothing("chat", words, None, c)]);
        }
        let all = g.pr_comments.iter().enumerate().map(|(i, one)| {
            let place = match one.line {
                0 => one.path.clone(),
                line => format!("{}:{line}", one.path),
            };
            let fix = Some(Act::PrCommentFix(i).into());
            Item::text(crate::view::cut(&one.body, 600))
                .own_note(format!("@{} · {place}", one.author), c)
                .act(press_small("Mesaja ekle", Look::Outline, fix))
                .view(c)
        });
        page(column![rows(all, c)])
    }
    fn github_log(&self, c: Ink) -> Page<'_> {
        let log = &self.extra.suite.github.ci_log;
        // The error stands at the end of it.
        let skip = log.chars().count().saturating_sub(LOG);
        let end: String = log.chars().skip(skip).collect();
        let fix = Some(Act::CiFixInChat.into());
        Page::new(column![output(end, self.tool_height(), c)])
            .part("CI hatasının çıktısı", Act::GithubTab(RUNS))
            .action(press("Mesaja ekle", Look::Primary, fix))
    }
}

fn numbered(number: u64, more: &str) -> String {
    match more.is_empty() {
        true => format!("#{number}"),
        false => format!("#{number} · {more}"),
    }
}
fn browser<'a>(url: &str, c: Ink) -> Option<El<'a>> {
    let open = || Msg::OpenLink(url.to_owned());
    (!url.is_empty())
        .then(|| crate::navigation::small_tool("external", "Tarayıcıda aç", open(), false, c))
}
fn pulls<'a>(all: &[PullRequest], c: Ink) -> Option<El<'a>> {
    let rows = all.iter().take(SHOWN).map(|pull| {
        let read = Act::PrCommentsLoad(pull.number).into();
        Item::own(pull.title.clone())
            .own_note(numbered(pull.number, &pull.branch), c)
            .maybe(browser(&pull.url, c))
            .act(press_small("Yorumlar", Look::Outline, Some(read)))
            .view(c)
    });
    let count = Some(count(all.len(), c));
    (!all.is_empty()).then(|| part("Açık çekme istekleri", count, rows, c))
}
/// How a run ended, in our words.
fn end(run: &CiRun, c: Ink) -> (&'static str, &'static str, iced::Color) {
    let word = match run.conclusion.is_empty() {
        true => &run.status,
        false => &run.conclusion,
    };
    match word.to_ascii_lowercase().as_str() {
        "success" => ("check", "Başarılı", c.success),
        "failure" | "startup_failure" => ("close", "Başarısız", c.red),
        "timed_out" => ("clock", "Süresi doldu", c.red),
        "cancelled" => ("stop", "İptal edildi", c.muted),
        "skipped" | "neutral" | "stale" => ("minus", "Atlandı", c.muted),
        "action_required" | "waiting" => ("clock", "Onay bekliyor", c.gold),
        "in_progress" => ("clock", "Çalışıyor", c.fg),
        _ => ("clock", "Sırada", c.muted),
    }
}
fn runs<'a>(all: &[CiRun], asked: u64, c: Ink) -> Option<El<'a>> {
    let rows = all.iter().take(SHOWN).map(|run| {
        let (sign, words, tone) = end(run, c);
        let why = (tone == c.red).then(|| {
            let read = (asked != run.id).then(|| Act::CiFetchLog(run.id).into());
            press_small("Hatayı göster", Look::Outline, read)
        });
        Item::own(run.name.clone())
            .sign(sign, tone)
            .own_note(run.branch.clone(), c)
            .state(words, tone)
            .maybe(browser(&run.url, c))
            .maybe(why)
            .view(c)
    });
    (!all.is_empty()).then(|| part("Son çalıştırmalar", Some(count(all.len(), c)), rows, c))
}
