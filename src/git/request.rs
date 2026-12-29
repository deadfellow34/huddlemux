//! Pull requests on GitHub, through GitHub's own program `gh`, which keeps the sign-in itself.
//!
//! Every function here but [`Gh::find`] and [`Spot::find`] asks the network, so each belongs
//! behind a press of the user. What GitHub answers was written by anybody and is cleaned here.
use super::{
    Path, PathBuf, Result,
    log::whole,
    remotes::{Remotes, github},
    run::{self, Place},
    status::{head, tip},
    write::{count, subjects},
};
use crate::{
    json::{self, Value},
    model::{clean, safe, title},
};
use std::sync::atomic::AtomicBool;

mod gh;
mod guard;
mod watch;
mod wire;
pub use gh::{Gh, Trouble};
pub use guard::{Agreed, Guard, News, Next, TRIES};
pub use watch::{Fit, Kind, Review, Seen, Thread, combine, let_go, log, seen};

const MOVED: &str = "Dal bu arada değişti. Yenile, sonra tekrar dene.";
const NO_BRANCH: &str = "Hiçbir dalda değilsin. Önce bir dal aç.";
/// GitHub takes no longer ones.
const TITLE: usize = 256;
const TEXT: usize = 60_000;
/// Checks that are listed.
const CHECKS: usize = 200;
/// Pull requests of one branch name. Forks can have the same.
const REQUESTS: usize = 30;
const FIELDS: &str = "number,title,state,isDraft,url,baseRefName,headRepositoryOwner";
/// Characters of a log that go into a message.
const LOG: usize = 6_000;

/// The branch as GitHub knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    host: String,
    /// `owner/name` of the repository that the branch is sent to.
    home: String,
    /// The name of the branch there, and here.
    pub branch: String,
    pub local: String,
    /// Commits that are only here. None: the branch was never sent.
    pub unsent: Option<u32>,
    oid: String,
}
impl Spot {
    /// None when the remote is not on GitHub. Asks nobody.
    pub fn find(dir: &Path) -> Result<Option<Self>> {
        let place = Place::find(dir)?;
        let root = &place.root;
        let (head, oid) = head(root)?;
        let settings = Remotes::read(root)?;
        let local = head.branch().unwrap_or_default();
        let Some(target) = settings.target(&place, local) else {
            return Ok(None);
        };
        let addresses = settings.addresses(root, &target.remote, true)?;
        let Some((host, home)) = addresses.first().and_then(|url| github(url)) else {
            return Ok(None);
        };
        if local.is_empty() || oid.is_empty() {
            return Err(NO_BRANCH.into());
        }
        let there = target.tracking.map(|name| tip(root, &name)).transpose()?;
        let unsent = match there.flatten() {
            Some(there) => Some(count(root, &oid, &there)?),
            None => None,
        };
        Ok(Some(Self {
            host,
            home,
            branch: target.name,
            local: local.into(),
            unsent,
            oid,
        }))
    }
    fn owner(&self) -> &str {
        self.home.split('/').next().unwrap_or_default()
    }
}

/// The repository that gets the pull request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Goal {
    /// `owner/name`.
    pub name: String,
    /// The branch that everything goes into there.
    pub main: String,
    /// Anybody can read it.
    pub open: bool,
    /// The user's own one is a copy of it.
    pub fork: bool,
}
/// What GitHub knows about a branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    pub spot: Spot,
    pub goal: Goal,
    /// An open one, or else the newest.
    pub request: Option<Request>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub number: u32,
    pub title: String,
    pub state: State,
    pub base: String,
    /// Its page. It lies on the host that was asked.
    pub url: String,
    /// None: they could not be read.
    pub checks: Option<Vec<Check>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Open,
    Draft,
    Merged,
    Closed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Failed,
    Running,
    Passed,
    Skipped,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub outcome: Outcome,
    /// Where its report is. Empty when nobody said so.
    pub page: String,
    /// Its number, when GitHub itself ran it and has a log.
    job: Option<u64>,
}

/// Everything that goes out, as the user has read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub title: String,
    pub text: String,
    pub base: String,
    pub draft: bool,
}

/// Asks GitHub about the open branch.
pub fn look(gh: &Gh, dir: &Path, cancel: &AtomicBool) -> std::result::Result<Known, Trouble> {
    let spot = Spot::find(dir)?.ok_or("Bu deponun uzak adresi GitHub’da değil.")?;
    gh.signed_in(&spot.host, cancel)?;
    let goal = goal(gh, &spot, cancel)?;
    let request = request(gh, &spot, &goal, cancel)?;
    Ok(Known {
        spot,
        goal,
        request,
    })
}
/// Where the pull requests of a folder are: the host, and the repository there.
pub type Home = (String, String);
/// The same of one that somebody else names. It could be any that this login can see.
pub fn home_of(known: &Known) -> Home {
    (known.spot.host.clone(), known.goal.name.clone())
}
pub fn home(gh: &Gh, dir: &Path, cancel: &AtomicBool) -> std::result::Result<Home, Trouble> {
    let spot = Spot::find(dir)?.ok_or("Bu deponun uzak adresi GitHub’da değil.")?;
    let goal = goal(gh, &spot, cancel)?;
    Ok((spot.host, goal.name))
}
/// The repository itself or, for a fork, the one it was made from.
fn goal(gh: &Gh, spot: &Spot, cancel: &AtomicBool) -> std::result::Result<Goal, Trouble> {
    let view = |name: &str| {
        let place = format!("{}/{name}", spot.host);
        let fields = "nameWithOwner,isFork,parent,isPrivate,defaultBranchRef";
        gh.ask(&["repo", "view", &place, "--json", fields], cancel)
    };
    let text = view(&spot.home)?;
    let own = json::parse(text.as_bytes()).ok_or(gh::ODD)?;
    let parent = &own["parent"];
    let above = format!(
        "{}/{}",
        parent["owner"]["login"].text(),
        parent["name"].text()
    );
    let fork = own["isFork"].yes() && gh::plain(&above);
    if !fork {
        return read_goal(&own, false).ok_or_else(|| gh::ODD.into());
    }
    let text = view(&above)?;
    let there = json::parse(text.as_bytes()).ok_or(gh::ODD)?;
    read_goal(&there, true).ok_or_else(|| gh::ODD.into())
}
fn read_goal(v: &Value<'_>, fork: bool) -> Option<Goal> {
    let name = v["nameWithOwner"].text();
    gh::plain(name).then(|| Goal {
        name: name.into(),
        main: clean(v["defaultBranchRef"]["name"].text()),
        open: !v["isPrivate"].yes(),
        fork,
    })
}
fn request(
    gh: &Gh,
    spot: &Spot,
    goal: &Goal,
    cancel: &AtomicBool,
) -> std::result::Result<Option<Request>, Trouble> {
    let repo = format!("--repo={}/{}", spot.host, goal.name);
    let branch = format!("--head={}", spot.branch);
    let limit = format!("--limit={REQUESTS}");
    let list = |fields: &str| {
        let args = [
            "pr",
            "list",
            &repo,
            &branch,
            "--state=all",
            &limit,
            "--json",
            fields,
        ];
        gh.ask(&args, cancel)
    };
    // A token can be allowed to see the pull request and not its checks.
    let text = match list(&format!("{FIELDS},statusCheckRollup")) {
        Err(why) if why.refused => list(FIELDS)?,
        text => text?,
    };
    let answer = json::parse(text.as_bytes()).ok_or(gh::ODD)?;
    let own = |v: &&Value<'_>| {
        let owner = v["headRepositoryOwner"]["login"].text();
        owner.eq_ignore_ascii_case(spot.owner())
    };
    // The newest comes first.
    let all = answer.items().iter().filter(own);
    let all: Vec<_> = all.filter_map(|v| read(v, &spot.host)).collect();
    let open = |r: &&Request| matches!(r.state, State::Open | State::Draft);
    Ok(all.iter().find(open).or(all.first()).cloned())
}
/// Not the rest of an address that somebody may open.
fn odd(address: &str) -> bool {
    let odd = |c: char| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\\' | '<');
    address.contains(odd)
}
/// A page that a browser may open.
fn page(address: &str) -> bool {
    address.starts_with("https://") && address.len() <= 500
}
fn read(v: &Value<'_>, host: &str) -> Option<Request> {
    let url = v["url"].text();
    let inside = url.strip_prefix(&format!("https://{host}/"))?;
    if odd(inside) || url.len() > 500 {
        return None;
    }
    Some(Request {
        number: v["number"].number()?,
        title: title(v["title"].text()),
        state: match v["state"].text() {
            "OPEN" if v["isDraft"].yes() => State::Draft,
            "OPEN" => State::Open,
            "MERGED" => State::Merged,
            _ => State::Closed,
        },
        base: clean(v["baseRefName"].text()),
        url: url.into(),
        checks: v["statusCheckRollup"].exists().then(|| {
            let all = v["statusCheckRollup"].items().iter().take(CHECKS);
            let mut all: Vec<_> = all.map(|v| check(v, host)).collect();
            all.sort_by_key(|c| c.outcome as u8);
            all
        }),
    })
}
fn check(v: &Value<'_>, host: &str) -> Check {
    // Older ones only have a name and a state.
    let context = v["context"].text();
    let (name, outcome, page) = if context.is_empty() {
        let outcome = match (v["status"].text(), v["conclusion"].text()) {
            ("COMPLETED", "SUCCESS") => Outcome::Passed,
            ("COMPLETED", "NEUTRAL" | "SKIPPED") => Outcome::Skipped,
            ("COMPLETED", _) => Outcome::Failed,
            _ => Outcome::Running,
        };
        // The question for a list and the one for a commit call it differently.
        let deep = v["checkSuite"]["workflowRun"]["workflow"]["name"].text();
        let flow = [v["workflowName"].text(), deep];
        let flow = flow.into_iter().find(|name| !name.is_empty());
        let (flow, name) = (flow.unwrap_or_default(), v["name"].text());
        let name = match flow {
            "" => name.to_owned(),
            flow => format!("{flow} / {name}"),
        };
        (name, outcome, v["detailsUrl"].text())
    } else {
        let outcome = match v["state"].text() {
            "SUCCESS" => Outcome::Passed,
            "PENDING" | "EXPECTED" => Outcome::Running,
            _ => Outcome::Failed,
        };
        (context.to_owned(), outcome, v["targetUrl"].text())
    };
    let job = page.strip_prefix(&format!("https://{host}/"));
    let job = job.filter(|path| path.contains("/actions/runs/"));
    let job = job.and_then(|path| path.rsplit_once("/job/")?.1.parse().ok());
    Check {
        name: title(&name),
        outcome,
        page: if self::page(page) {
            clean(page)
        } else {
            String::new()
        },
        job,
    }
}

/// Creates it, and reads it anew. Creating succeeded when only the second step fails.
pub fn create(
    gh: &Gh,
    dir: &Path,
    known: &Known,
    draft: &Draft,
    cancel: &AtomicBool,
) -> std::result::Result<Known, Trouble> {
    let (name, text, base) = (clean(&draft.title), safe(&draft.text), draft.base.trim());
    if name.is_empty() {
        return Err("Önce bir başlık yaz.".into());
    }
    if name.chars().count() > TITLE || text.chars().count() > TEXT {
        return Err("Başlık ya da metin GitHub için çok uzun. Kısalt, sonra tekrar dene.".into());
    }
    if base.is_empty() || base.starts_with('-') || clean(base) != base {
        return Err("Hedef dalın adını yaz.".into());
    }
    if Spot::find(dir)?.as_ref() != Some(&known.spot) {
        return Err(MOVED.into());
    }
    let spot = &known.spot;
    let head = match known.goal.fork {
        true => format!("--head={}:{}", spot.owner(), spot.branch),
        false => format!("--head={}", spot.branch),
    };
    let mut args = vec![
        "pr".to_owned(),
        "create".into(),
        format!("--repo={}/{}", spot.host, known.goal.name),
        format!("--title={name}"),
        "--body-file=-".into(),
        format!("--base={base}"),
        head,
    ];
    if draft.draft {
        args.push("--draft".into())
    }
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    // An empty input would be none, and then the program looks for a file.
    let text = if text.trim().is_empty() {
        "\n".into()
    } else {
        text
    };
    gh.tell(&args, text.into_bytes(), cancel)?;
    let request = request(gh, spot, &known.goal, cancel).ok().flatten();
    Ok(Known {
        request,
        ..known.clone()
    })
}

/// The branch of the pull request is the one that is open in this folder.
pub fn stands(dir: &Path, known: &Known) -> bool {
    let spot = Spot::find(dir).ok().flatten();
    spot.is_some_and(|spot| spot.local == known.spot.local && spot.branch == known.spot.branch)
}

/// A failed check in the words of a message, with the end of its log when there is one.
pub fn report(gh: Option<&Gh>, known: &Known, check: &Check, cancel: &AtomicBool) -> String {
    let number = known.request.as_ref().map_or(0, |r| r.number);
    let mut words = format!(
        "Pull request #{number} için “{}” kontrolü başarısız oldu.",
        check.name
    );
    if !check.page.is_empty() {
        words.push_str(&format!("\nSayfası: {}", check.page))
    }
    let log = gh.map(|gh| self::log(gh, known, check, cancel));
    if let Some(log) = log.filter(|log| !log.is_empty()) {
        let fence = "`".repeat(ticks(&log).max(2) + 1);
        words.push_str(&format!(
            "\n\nGünlüğünün sonu:\n{fence}text\n{log}\n{fence}"
        ))
    }
    words.push_str(
        "\n\nNedenini bul ve düzelt. Commit oluşturma, gönderme de yapma; ikisini ben yaparım.",
    );
    words
}
/// The longest row of backticks.
fn ticks(text: &str) -> usize {
    text.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}
/// The last lines, without the names of job and step and the time before each of them, and
/// without what signs somebody in.
fn tail(log: &str) -> String {
    let line = |line: &str| {
        let line = line.splitn(3, '\t').last().unwrap_or_default();
        let line = line.trim_start_matches('\u{feff}');
        let (time, rest) = line.split_once(' ').unwrap_or(("", line));
        let timed = time.ends_with('Z') && time.contains('T') && time.len() > 18;
        safe(&gh::bare(if timed { rest } else { line }))
            .trim_end()
            .to_owned()
    };
    let lines: Vec<_> = log.lines().map(line).collect();
    // A key has several lines, so more is looked at than goes on.
    let some = last(&lines, LOG * 4).join("\n");
    let safe = crate::secrets::mask(&some);
    let lines: Vec<_> = safe.lines().map(str::to_owned).collect();
    last(&lines, LOG).join("\n").trim().to_owned()
}
/// As many of the last lines as have so many letters together.
fn last(lines: &[String], mut left: usize) -> &[String] {
    let mut from = lines.len();
    while from > 0 {
        let long = lines[from - 1].chars().count() + 1;
        if long > left {
            break;
        }
        left -= long;
        from -= 1
    }
    &lines[from..]
}

/// What the branch brings to the main one, as a start for the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brought {
    /// The commit where it began, for `message::introduce`.
    pub since: String,
    /// The first lines of its commits, newest first, and how many there are.
    pub commits: Vec<String>,
    pub total: u32,
    /// The words of its only commit.
    pub title: String,
    pub text: String,
}
/// Asks nobody.
pub fn brought(dir: &Path) -> Result<Brought> {
    let whole = whole(dir)?.filter(|w| w.commits > 0);
    let whole = whole.ok_or(super::NO_BRANCH)?;
    let root = Place::find(dir)?.root;
    let commits = subjects(&root, "HEAD", &whole.base)?;
    let (mut title, mut text) = (String::new(), String::new());
    if whole.commits == 1 {
        title = commits.first().cloned().unwrap_or_default();
        let args = ["log", "-1", "--no-show-signature", "--encoding=UTF-8"];
        let args = [&args[..], &["--format=%b", "HEAD", "--"]].concat();
        text = safe(&run::text(&root, &args)?).trim().to_owned()
    } else {
        let old = commits.iter().rev().map(|c| format!("- {c}"));
        text.push_str(&old.collect::<Vec<_>>().join("\n"))
    }
    Ok(Brought {
        since: whole.base,
        total: whole.commits,
        commits,
        title,
        text,
    })
}

#[cfg(test)]
mod tests;
