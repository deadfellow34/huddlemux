//! Release preparation is local. Only the explicit check and publish actions contact GitHub.
use super::{
    Act, App, Dialog, El, Ink, Look, Msg, Task, blocking, extra, field, glyph, press, small,
};
use huddlemux_core::{discovery, git, model::clean, secrets, system};
use iced::widget::{column, row};
use serde_json::Value;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const MOVED: &str = "Hedef veya değişiklikler farklı. Yenile ve tekrar denetle.";
const FAILED: &str = "GitHub hedefi veya denetimleri doğrulanamadı. gh oturumunu kontrol et.";
const LOCAL: &str = "Yerel bir Git projesi aç.";
const TITLE: &str = "Sürüm yöneticisi";
const BLOCKED: &str = "Yayın için temiz çalışma alanı, yeni commit ve GitHub origin gerekir.";

#[derive(Default)]
pub struct State {
    path: PathBuf,
    data: Option<Box<Plan>>,
    busy: bool,
    epoch: u64,
    tag: String,
    confirm: String,
    passed: usize,
    result: String,
    error: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    repo: String,
    head: String,
    last: String,
    notes: String,
    changes: u64,
    ready: bool,
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Tag(String),
    Confirm(String),
    Copy(String),
    Check,
    Publish(String),
    Loaded(u64, Result<Box<Plan>, String>),
    Checked(u64, Result<(usize, String), String>),
}
fn msg(a: Action) -> Msg {
    Act::Release(a).into()
}

fn repo(url: &str) -> Option<String> {
    let name = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|s| url.strip_prefix(s))?;
    let name = name.strip_suffix(".git").unwrap_or(name);
    let (owner, project) = name.split_once('/')?;
    let valid = |s: &str| {
        !s.is_empty()
            && !matches!(s, "." | "..")
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    (valid(owner) && valid(project)).then(|| name.to_owned())
}
fn version(tag: &str) -> Option<[u32; 3]> {
    let mut fields = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let field = fields.next()?;
        *n = field.parse().ok()?;
        if field != n.to_string() {
            return None;
        }
    }
    fields.next().is_none().then_some(v)
}
fn next(tag: &str) -> String {
    let Some([x, y, z]) = version(tag) else {
        return "v0.1.0".into();
    };
    format!("v{x}.{y}.{}", z.saturating_add(1))
}

fn run(dir: &Path, tool: &str, args: &[&str]) -> Result<String, String> {
    let why = if tool == "git" { LOCAL } else { FAILED };
    let path = dir.canonicalize().map_err(|_| why)?;
    let name = format!("{tool}{}", std::env::consts::EXE_SUFFIX);
    let bin = discovery::dirs()
        .into_iter()
        .filter(|(p, _)| p.is_absolute())
        .filter_map(|(p, _)| p.join(&name).canonicalize().ok())
        .find(|p| !p.starts_with(&path) && system::valid(p))
        .ok_or(why)?;
    let mut cmd = Command::new(bin);
    system::background(&mut cmd)
        .current_dir(if tool == "git" {
            dir.to_owned()
        } else {
            system::own()?
        })
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("GH_PAGER", "")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1");
    for k in [
        "GH_HOST",
        "GH_REPO",
        "GH_DEBUG",
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
    ] {
        cmd.env_remove(k);
    }
    if tool == "git" {
        cmd.args([
            "--no-pager",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "log.showSignature=false",
        ]);
    }
    let mut child = cmd
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| why)?;
    let pipe = child.stdout.take().ok_or(why)?;
    const CAP: u64 = 8 * 1024 * 1024;
    let read = std::thread::spawn(move || {
        let mut buf = Vec::new();
        pipe.take(CAP + 1).read_to_end(&mut buf).ok()?;
        (buf.len() as u64 <= CAP).then_some(buf)
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err(why.into()),
            Ok(None) if start.elapsed().as_secs() < 40 => {
                std::thread::sleep(Duration::from_millis(40))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(why.into());
            }
        }
    }
    let bytes = read.join().ok().flatten().ok_or(why)?;
    Ok(String::from_utf8_lossy(&bytes).trim().to_owned())
}
fn plan(dir: &Path) -> Result<Box<Plan>, String> {
    let root = git::top(dir)?;
    let git = |args: &[&str]| run(&root, "git", args);
    let head = git(&["rev-parse", "--verify", "HEAD"])?;
    if head.len() != 40 || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(LOCAL.into());
    }
    let repo = git(&["remote", "get-url", "origin"])
        .ok()
        .and_then(|s| repo(&s))
        .unwrap_or_default();
    let tags = git(&["tag", "--merged", &head, "--list"])?;
    let last = tags
        .lines()
        .filter_map(|s| Some((version(s)?, s)))
        .max()
        .map(|(_, s)| s)
        .unwrap_or_default()
        .to_owned();
    let range = if last.is_empty() {
        head.clone()
    } else {
        format!("refs/tags/{last}..{head}")
    };
    let changes = git(&["rev-list", "--count", &range, "--"])?
        .parse::<u64>()
        .map_err(|_| LOCAL)?;
    let log = git(&["log", "--max-count=64", "--format=%s", &range, "--"])?;
    let notes = log
        .lines()
        .map(|line| {
            format!(
                "- {}",
                clean(&secrets::redact(line))
                    .chars()
                    .take(180)
                    .collect::<String>()
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let ready = !repo.is_empty()
        && changes > 0
        && !notes.is_empty()
        && secrets::scan(&notes).is_empty()
        && git(&[
            "status",
            "--porcelain=v1",
            "--ignore-submodules=none",
            "--untracked-files=normal",
        ])?
        .is_empty()
        && git(&["rev-parse", "HEAD"])? == head;
    Ok(Box::new(Plan {
        repo,
        head,
        last,
        changes,
        notes,
        ready,
    }))
}
fn checks(v: &Value, head: &str) -> Result<usize, String> {
    let runs = v["check_runs"].as_array().ok_or(FAILED)?;
    if runs.is_empty()
        || v["total_count"].as_u64() != Some(runs.len() as u64)
        || runs.iter().any(|r| {
            r["head_sha"] != head || r["status"] != "completed" || r["conclusion"] != "success"
        })
    {
        return Err("Eksik, bekleyen veya başarısız GitHub denetimleri var.".into());
    }
    Ok(runs.len())
}
// Creation must fail if another publisher won the race. Never update or delete
// a ref, even after a timeout. Re-read it immediately before creating the release.
fn reserve(
    base: &str,
    tag: &str,
    sha: &str,
    mut api: impl FnMut(&[&str]) -> Result<Value, String>,
) -> Result<(), String> {
    const STOP: &str = "Etiket oluşturulamadı veya hedefi doğrulanamadı. Yayın durdu. GitHub’daki etiketi kontrol et.";
    let reference = format!("refs/tags/{tag}");
    let matches = |v: &Value| {
        v["ref"] == reference && v["object"]["type"] == "commit" && v["object"]["sha"] == sha
    };
    let created = api(&[
        &format!("{base}/git/refs"),
        "--method",
        "POST",
        "-f",
        &format!("ref={reference}"),
        "-f",
        &format!("sha={sha}"),
    ])
    .map_err(|_| STOP)?;
    if !matches(&created)
        || !matches(&api(&[&format!("{base}/git/ref/tags/{tag}")]).map_err(|_| STOP)?)
    {
        return Err(STOP.into());
    }
    Ok(())
}

impl Plan {
    fn phrase(&self, tag: &str) -> String {
        format!("{} {} {}", self.repo, tag, self.head)
    }
    fn valid(&self, tag: &str) -> bool {
        self.ready
            && tag.starts_with('v')
            && version(tag).is_some_and(|n| n > version(&self.last).unwrap_or_default())
    }
    fn request(&self, dir: &Path, tag: &str, publish: bool) -> Result<(usize, String), String> {
        if !self.valid(tag) || *plan(dir)? != *self {
            return Err(MOVED.into());
        }
        let root = git::top(dir)?;
        let base = format!("repos/{}", self.repo);
        let api = |args: &[&str]| -> Result<Value, String> {
            let mut opts = vec!["api", "--hostname", "github.com"];
            opts.extend_from_slice(args);
            serde_json::from_str(&run(&root, "gh", &opts)?).map_err(|_| FAILED.into())
        };
        if api(&[&base])?["full_name"] != self.repo {
            return Err(MOVED.into());
        }
        let checks = checks(
            &api(&[&format!(
                "{base}/commits/{}/check-runs?per_page=100",
                self.head
            )])?,
            &self.head,
        )?;
        let refs = api(&[&format!("{base}/git/matching-refs/tags/{tag}")])?;
        let exact = format!("refs/tags/{tag}");
        if !refs.as_array().is_some_and(|rows| {
            rows.len() < 30
                && rows
                    .iter()
                    .all(|r| r["ref"].as_str().is_some_and(|s| s != exact))
        }) {
            return Err("Etiket kullanımda. Başka bir sürüm seç.".into());
        }
        if !publish {
            return Ok((checks, String::new()));
        }
        if *plan(dir)? != *self {
            return Err(MOVED.into());
        }
        reserve(&base, tag, &self.head, api)?;
        // Raw fields are passed as arguments, never through a shell or template.
        let out = api(&[
            &format!("{base}/releases"),
            "--method",
            "POST",
            "-f",
            &format!("tag_name={tag}"),
            "-f",
            &format!("target_commitish={}", self.head),
            "-f",
            &format!("name={tag}"),
            "-f",
            &format!("body={}", self.notes),
        ])
        .map_err(|_| "Yayın sonucu belirsiz. Tekrar denemeden önce GitHub’ı kontrol et.")?;
        let url = out["html_url"].as_str().ok_or(FAILED)?;
        Ok((checks, clean(url)))
    }
}

impl App {
    pub(super) fn release_act(&mut self, a: Action) -> Task<Msg> {
        let local = self.current().ssh.is_none();
        let writable = local && self.may_work();
        let dir = self.current().chat.cwd.clone();
        let s = &mut self.extra.suite.release;
        match a {
            Action::Loaded(n, out) if n == s.epoch => {
                s.busy = false;
                match out {
                    Ok(p) => {
                        s.tag = next(&p.last);
                        s.data = Some(p)
                    }
                    Err(e) => s.error = e,
                }
            }
            Action::Checked(n, out) if n == s.epoch => {
                s.busy = false;
                match out {
                    Ok((count, result)) => {
                        s.passed = count;
                        s.result = result
                    }
                    Err(e) => s.error = e,
                }
            }
            _ if s.busy => {}
            Action::Open => {
                *s = State {
                    epoch: s.epoch.wrapping_add(1),
                    path: dir.clone(),
                    ..State::default()
                };
                if local {
                    s.busy = true;
                    let n = s.epoch;
                    return blocking(move || plan(&dir), move |out| msg(Action::Loaded(n, out)));
                }
            }
            _ if !local || s.path != dir || !s.result.is_empty() => {}
            Action::Tag(tag) => {
                s.tag = tag;
                s.confirm.clear();
                s.passed = 0;
                s.error.clear();
            }
            Action::Confirm(text) => s.confirm = text,
            Action::Copy(text) => return iced::clipboard::write(text),
            Action::Check | Action::Publish(_) => {
                let Some(p) = s.data.clone().filter(|p| p.valid(&s.tag)) else {
                    return Task::none();
                };
                let publish = if let Action::Publish(token) = a {
                    if !writable || s.passed == 0 || token != p.phrase(&s.tag) || token != s.confirm
                    {
                        return Task::none();
                    }
                    true
                } else {
                    false
                };
                s.busy = true;
                s.error.clear();
                s.confirm.clear();
                s.passed = 0;
                s.epoch = s.epoch.wrapping_add(1);
                let n = s.epoch;
                let tag = s.tag.clone();
                return blocking(
                    move || p.request(&dir, &tag, publish),
                    move |out| msg(Action::Checked(n, out)),
                );
            }
            _ => {}
        }
        Task::none()
    }
    pub(super) fn release_card(&self, c: Ink) -> El<'_> {
        let s = &self.extra.suite.release;
        let mut body = column![].spacing(9);
        if self.current().ssh.is_some() {
            body = body.push(small(LOCAL, c.gold))
        } else if self.current().chat.cwd != s.path {
            body = body.push(small(MOVED, c.gold))
        } else if let Some(p) = &s.data {
            body = body
                .push(small(format!("{} · {}", p.repo, p.head), c.fg))
                .push(small(
                    format!(
                        "{} → HEAD · {} commit",
                        if p.last.is_empty() { "—" } else { &p.last },
                        p.changes
                    ),
                    c.muted,
                ))
                .push(field("v1.2.3", &s.tag).on_input(|s| msg(Action::Tag(s))))
                .push(small("Yayın notları · En son 64 commit başlığı", c.muted))
                .push(iced::widget::text(p.notes.as_str()).size(13).color(c.fg));
            if !s.result.is_empty() {
                body = body.push(small(&s.result, c.success))
            } else if !p.ready {
                body = body.push(small(BLOCKED, c.gold))
            } else if !p.valid(&s.tag) {
                body = body.push(small("Daha yüksek bir vX.Y.Z sürümü gir.", c.gold))
            } else if s.passed == 0 {
                body = body.push(press(
                    "GitHub denetimlerini sorgula",
                    Look::Outline,
                    (!s.busy).then(|| msg(Action::Check)),
                ));
            } else {
                let token = p.phrase(&s.tag);
                body=body.push(small(format!("GitHub · {} ✓",s.passed),c.success))
                    .push(small("Onay, GitHub’da etiket oluşturur ve ardından sürümü yayımlar. Yayın başarısız olursa etiket korunur. Onay için aşağıdaki metni gir.",c.gold))
                    .push(iced::widget::text(token.clone()).size(13))
                    .push(press("Onay metnini kopyala",Look::Plain,Some(msg(Action::Copy(token.clone())))))
                    .push(field("owner/repo vX.Y.Z SHA",&s.confirm).on_input(|s|msg(Action::Confirm(s))))
                    .push(press("GitHub’da yayımla",Look::Danger,(self.may_work()&&!s.busy&&s.confirm==token).then(||msg(Action::Publish(token)))));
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
                title: TITLE.into(),
                sign: glyph("branch", c.fg, 18.),
                body,
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Yenile",
                        Look::Outline,
                        (!s.busy).then(|| msg(Action::Open))
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 700.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn version_and_target_are_strict() {
        assert_eq!(next("v2.12.9"), "v2.12.10");
        assert!(version("v2.12.3-rc.1").is_none());
        assert!(version("v1.02.3").is_none());
        assert_eq!(
            repo("git@github.com:name/proj.git").as_deref(),
            Some("name/proj")
        );
        for bad in [
            "https://github.com/org/..",
            "https://github.com/org/repo?ref=x",
            "git@other:org/repo",
            "https://github.com/org/repo/x",
        ] {
            assert!(repo(bad).is_none())
        }
    }
    #[test]
    fn concurrent_or_moved_tag_blocks_release() {
        let mut calls = 0;
        assert!(
            reserve("repos/a/b", "v1.0.0", "abc", |args| {
                calls += 1;
                assert_eq!(args[2], "POST");
                Err("already exists".into())
            })
            .is_err()
        );
        assert_eq!(calls, 1);
        for (actual, ok) in [("abc", true), ("def", false)] {
            let mut calls = 0;
            let result = reserve("repos/a/b", "v1.0.0", "abc", |args| {
                calls += 1;
                let sha = if calls == 1 {
                    assert!(args.contains(&"sha=abc"));
                    "abc"
                } else {
                    assert_eq!(args, ["repos/a/b/git/ref/tags/v1.0.0"]);
                    actual
                };
                Ok(json!({"ref":"refs/tags/v1.0.0","object":{"type":"commit","sha":sha}}))
            });
            assert_eq!(result.is_ok(), ok);
            assert_eq!(calls, 2);
        }
    }
    #[test]
    fn partial_or_stale_checks_never_pass() {
        let mut v = json!({"total_count":1,"check_runs":[{"head_sha":"abcd","status":"completed","conclusion":"success"}]});
        assert_eq!(checks(&v, "abcd"), Ok(1));
        assert!(checks(&v, "other").is_err());
        v["total_count"] = json!(2);
        assert!(checks(&v, "abcd").is_err());
        v["total_count"] = json!(1);
        v["check_runs"][0]["conclusion"] = json!("failure");
        assert!(checks(&v, "abcd").is_err());
    }
}
