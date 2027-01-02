//! The branches of a repository: which ones there are, going to one, and taking the commits
//! of one into the open one. A merge is told first and happens only after a yes.
use super::{BAD, STALE};
use crate::{
    git::{
        branch::{self, Branch, Switch},
        diff, top,
        write::{Commit, Merge, Source},
    },
    json::{Value, quote},
    remote::random_code,
};
use std::{path::Path, sync::atomic::AtomicBool};

/// The word in the answer to hello, and that of the request.
pub const FEATURE: &str = "branches";
/// The word that tells of the actions `commit` and `patch`.
pub const COMMITS: &str = "branch-commit";
pub const AT_WORK: &str =
    "Bu projede bir asistan ya da alt ajan çalışıyor. Bitince veya onu durdurunca tekrar dene.";
/// Most bytes of the lines that are read before a commit.
const PATCH: usize = 64 * 1024;
/// So many of the newest go into one answer.
const MOST: usize = 400;

/// What only looks needs no permission to write.
pub fn looks(action: &str) -> bool {
    matches!(action, "list" | "patch")
}
/// What puts other files in the place of those that somebody may be working on.
pub fn moves(action: &str) -> bool {
    matches!(action, "switch" | "take")
}
/// The lines of these files that a commit would take, all of them without names. The flag
/// says that there are more than fit.
pub fn patch(dir: &Path, paths: &[String]) -> Result<(String, bool), String> {
    let root = top(dir)?;
    let mut all = String::new();
    if paths.is_empty() {
        all = diff(&root, "--all")?
    }
    for path in paths {
        all += &diff(&root, &format!("--all {path}"))?;
        if all.len() > PATCH {
            break;
        }
        if !all.ends_with('\n') {
            all.push('\n')
        }
    }
    let cut = all.len() > PATCH;
    let end = (0..=all.len().min(PATCH))
        .rev()
        .find(|n| all.is_char_boundary(*n));
    all.truncate(end.unwrap_or(0));
    Ok((all, cut))
}
fn names(v: &Value<'_>) -> Vec<String> {
    let names = v["paths"].items().iter().map(|p| p.text().to_owned());
    names.filter(|p| !p.is_empty()).collect()
}
/// What runs the hooks of a project. That can take minutes, and the flag ends it.
pub(super) type Work = Box<dyn FnOnce(&AtomicBool) -> Result<String, String> + Send>;
fn notice(words: &str) -> String {
    format!(r#"{{"notice":{}}}"#, quote(words))
}
#[derive(Default)]
pub struct Roads(Option<(String, Merge)>);
impl Roads {
    /// Waits for the hooks as well.
    pub fn answer(&mut self, v: &Value<'_>, dir: &Path) -> Result<String, String> {
        if let Some(work) = self.work(v, dir)? {
            return work(&AtomicBool::new(false));
        }
        match v["action"].text() {
            "list" => {
                let (all, _) = branch::branches(dir)?;
                let rows: Vec<_> = all.iter().take(MOST).map(write).collect();
                Ok(format!(r#"{{"rows":[{}]}}"#, rows.join(",")))
            }
            "patch" => {
                let (patch, cut) = patch(dir, &names(v))?;
                Ok(format!(r#"{{"patch":{},"cut":{cut}}}"#, quote(&patch)))
            }
            "review" => {
                let plan = Commit::prepare(dir, "review", &names(v), None)?;
                let (patch, cut) = plan.review()?;
                Ok(format!(r#"{{"patch":{},"cut":{cut}}}"#, quote(&patch)))
            }
            "merge" => {
                let merge = Merge::prepare(dir, Source::Branch(v["name"].text().into()))?;
                let code = random_code()?;
                let commits: Vec<_> = merge.commits.iter().map(|c| quote(c)).collect();
                let told = format!(
                    r#"{{"from":{},"to":{},"total":{},"on":{},"commits":[{}],"code":{}}}"#,
                    quote(&merge.name),
                    quote(&merge.branch),
                    merge.total,
                    merge.moves_on(),
                    commits.join(","),
                    quote(&code)
                );
                self.0 = Some((code, merge));
                Ok(told)
            }
            _ => Err(BAD.into()),
        }
    }
    /// The part of a request that can take long, ready to run beside the others. None for one
    /// that is answered at once.
    pub(super) fn work(&mut self, v: &Value<'_>, dir: &Path) -> Result<Option<Work>, String> {
        let action = v["action"].text();
        Ok(Some(match action {
            "commit" | "reviewed" => {
                let on = v["on"].exists().then(|| v["on"].text());
                let commit = Commit::prepare(dir, v["message"].text(), &names(v), None)?.on(on)?;
                let expected = (action == "reviewed").then(|| v["review"].text().to_owned());
                Box::new(move |stop| {
                    let done = commit.run_reviewed(expected.as_deref(), &mut |_| (), stop);
                    done.map(|d| notice(&d.message)).map_err(|e| e.message)
                })
            }
            "switch" => {
                let switch = Switch::prepare(dir, v["name"].text(), v["new"].yes())?;
                // Half of the files would be old otherwise, so nobody can stop it.
                Box::new(move |_| switch.apply().map(|words| notice(&words)))
            }
            "take" => {
                let (code, merge) = self.0.take().ok_or(STALE)?;
                if code != v["code"].text() {
                    return Err(STALE.into());
                }
                Box::new(move |stop| {
                    let done = merge.run(&mut |_| (), stop);
                    done.map(|d| notice(&d.message)).map_err(|e| e.message)
                })
            }
            _ => return Ok(None),
        }))
    }
}
fn write(b: &Branch) -> String {
    format!(
        r#"{{"name":{},"remote":{},"current":{},"default":{},"followed":{},"elsewhere":{},"at":{},"subject":{}}}"#,
        quote(&b.name),
        quote(b.remote.as_deref().unwrap_or("")),
        b.current,
        b.default,
        b.followed,
        b.worktree.is_some(),
        b.at,
        quote(&b.subject)
    )
}
/// A row of the list as the other computer tells it.
pub fn read(v: &Value<'_>) -> Vec<Branch> {
    let rows = v["rows"].items().iter();
    rows.map(|v| Branch {
        name: v["name"].text().into(),
        current: v["current"].yes(),
        remote: Some(v["remote"].text().to_owned()).filter(|r| !r.is_empty()),
        upstream: None,
        // Where it is stands on the other computer. Here it matters only that it is.
        worktree: v["elsewhere"].yes().then(Default::default),
        at: v["at"].number().unwrap_or(0),
        subject: crate::model::clean(v["subject"].text()),
        default: v["default"].yes(),
        followed: v["followed"].yes(),
    })
    .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::json;
    use std::{fs, process::Command};

    #[test]
    fn a_branch_is_opened_and_another_one_is_taken_in_after_a_yes() {
        let dir = std::env::temp_dir().join(format!("ortak-roads-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git").current_dir(&dir).args(args).output();
            assert!(out.unwrap().status.success(), "{args:?}")
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "Deniz"]);
        git(&["config", "user.email", "deniz@example.com"]);
        let commit = |name: &str| {
            fs::write(dir.join(name), "x").unwrap();
            git(&["add", "."]);
            git(&["commit", "-q", "-m", name])
        };
        commit("ilk");
        let mut roads = Roads::default();
        let mut ask = |words: &str| {
            let v = json::parse(words.as_bytes()).unwrap();
            roads.answer(&v, &dir)
        };
        ask(r#"{"action":"switch","name":"iş","new":true}"#).unwrap();
        commit("yeni");
        ask(r#"{"action":"switch","name":"main"}"#).unwrap();
        assert!(!dir.join("yeni").exists());
        let told = ask(r#"{"action":"list"}"#).unwrap();
        let rows = read(&json::parse(told.as_bytes()).unwrap());
        let open: Vec<_> = rows.iter().map(|b| (&*b.name, b.current)).collect();
        assert!(open.contains(&("main", true)) && open.contains(&("iş", false)));
        let told = ask(r#"{"action":"merge","name":"refs/heads/iş"}"#).unwrap();
        assert!(!dir.join("yeni").exists(), "nobody has said yes");
        assert!(ask(r#"{"action":"take","code":"başka"}"#).is_err());
        assert!(ask(r#"{"action":"take","code":""}"#).is_err());
        let again = ask(r#"{"action":"merge","name":"refs/heads/iş"}"#).unwrap();
        assert_ne!(told, again);
        let code = json::parse(again.as_bytes()).unwrap()["code"]
            .text()
            .to_owned();
        ask(&format!(r#"{{"action":"take","code":"{code}"}}"#)).unwrap();
        assert!(dir.join("yeni").exists());
        // Only the files that were named go in.
        fs::write(dir.join("yeni"), "y").unwrap();
        fs::write(dir.join("taze"), "z").unwrap();
        let told = ask(r#"{"action":"patch","paths":["yeni","taze"]}"#).unwrap();
        assert!(told.contains("+y") && told.contains("+z"), "{told}");
        assert!(ask(r#"{"action":"commit","message":"İki","paths":[]}"#).is_err());
        assert!(ask(r#"{"action":"commit","message":" ","paths":["yeni"]}"#).is_err());
        ask(r#"{"action":"commit","message":"İki","paths":["yeni"]}"#).unwrap();
        let told = ask(r#"{"action":"patch"}"#).unwrap();
        assert!(!told.contains("+y"), "{told}");
        assert!(dir.join("taze").exists());
        fs::remove_dir_all(&dir).unwrap()
    }
}
