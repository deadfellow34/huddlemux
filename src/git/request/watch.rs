//! What stands between a pull request and its merge: the checks of its newest commit, the
//! reviews, the remarks that nobody has settled, and what the repository allows. All of it
//! comes with one question, so the checks are those of the commit that is told with them.
use super::{
    Check, Known, State, Trouble, check,
    gh::{self, Gh},
    wire::{self, checks, named, word},
};
use crate::{
    json::{self, Value, quote},
    model::{clean, safe},
};
use std::sync::atomic::AtomicBool;

const QUESTION: &str = "query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed viewerPermission pullRequest(number:$number){number state isDraft mergeable mergeStateStatus reviewDecision headRefOid autoMergeRequest{mergeMethod} commits(last:1){nodes{commit{oid statusCheckRollup{contexts(first:100){pageInfo{hasNextPage} nodes{__typename ... on CheckRun{name status conclusion detailsUrl checkSuite{workflowRun{workflow{name}}}} ... on StatusContext{context state targetUrl}}}}}}} reviewThreads(last:50){nodes{isResolved isOutdated path line comments(first:1){nodes{author{login} body}}}}}}}";
/// Remarks that are told, and letters of one.
const REMARKS: usize = 20;
const REMARK: usize = 400;

/// How the commits come into the other branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Squash,
    Merge,
    Rebase,
}
const KINDS: [(Kind, &str); 3] = [
    (Kind::Squash, "squash"),
    (Kind::Merge, "merge"),
    (Kind::Rebase, "rebase"),
];
/// Whether GitHub would merge it now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Free,
    /// A rule of the branch is not met yet.
    Blocked,
    /// The other branch has moved on, and a rule wants its commits first.
    Behind,
    /// There are conflicts.
    Torn,
    Unknown,
}
const FITS: [(Fit, &str); 5] = [
    (Fit::Free, "free"),
    (Fit::Blocked, "blocked"),
    (Fit::Behind, "behind"),
    (Fit::Torn, "torn"),
    (Fit::Unknown, "unknown"),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Review {
    /// Nobody has to look at it.
    Free,
    Approved,
    Awaited,
    /// Somebody wants something changed.
    Changes,
}
const REVIEWS: [(Review, &str); 4] = [
    (Review::Free, "free"),
    (Review::Approved, "approved"),
    (Review::Awaited, "awaited"),
    (Review::Changes, "changes"),
];

/// A remark at a line that nobody has settled. Written by anybody.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub path: String,
    pub line: Option<u32>,
    pub author: String,
    pub text: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub number: u32,
    /// The newest commit, by its full id.
    pub head: String,
    pub state: State,
    pub fit: Fit,
    pub review: Review,
    pub checks: Vec<Check>,
    /// All checks are among them.
    pub whole: bool,
    pub threads: Vec<Thread>,
    /// GitHub can merge by itself here, and it was told to.
    pub queued: bool,
    /// What the repository allows. Empty when this account may not merge.
    pub kinds: Vec<Kind>,
}

/// Asks GitHub about the pull request that is known.
pub fn seen(gh: &Gh, known: &Known, cancel: &AtomicBool) -> Result<Seen, Trouble> {
    let request = known
        .request
        .as_ref()
        .ok_or("Bu dalın pull request’i yok.")?;
    let (owner, name) = known.goal.name.split_once('/').ok_or(gh::ODD)?;
    let (host, number) = (
        format!("--hostname={}", known.spot.host),
        format!("number={}", request.number),
    );
    let (query, owner, name) = (
        format!("query={QUESTION}"),
        format!("owner={owner}"),
        format!("name={name}"),
    );
    // With -f a value stays the text that it is. Only the number may not be one.
    let args = [
        "api", "graphql", &host, "-f", &query, "-f", &owner, "-f", &name, "-F", &number,
    ];
    let text = gh.ask(&args, cancel)?;
    let answer = json::parse(text.as_bytes()).ok_or(gh::ODD)?;
    read(&answer["data"]["repository"], &known.spot.host).ok_or_else(|| gh::ODD.into())
}
fn read(repo: &Value, host: &str) -> Option<Seen> {
    let v = &repo["pullRequest"];
    let head = v["headRefOid"].text();
    let commit = &v["commits"]["nodes"].items().first()?["commit"];
    // Something was sent between the two parts of the answer.
    (gh::id(head) && commit["oid"].text() == head).then_some(())?;
    let contexts = &commit["statusCheckRollup"]["contexts"];
    let nodes = contexts["nodes"].items().iter();
    let mut checks: Vec<_> = nodes.map(|v| check(v, host)).collect();
    checks.sort_by_key(|c| c.outcome as u8);
    let may = ["ADMIN", "MAINTAIN", "WRITE"].contains(&repo["viewerPermission"].text());
    let kinds = [
        (Kind::Squash, "squashMergeAllowed"),
        (Kind::Merge, "mergeCommitAllowed"),
        (Kind::Rebase, "rebaseMergeAllowed"),
    ];
    let threads = v["reviewThreads"]["nodes"].items().iter();
    let threads = threads.filter(|t| !t["isResolved"].yes() && !t["isOutdated"].yes());
    Some(Seen {
        number: v["number"].number()?,
        head: head.into(),
        state: match v["state"].text() {
            "OPEN" if v["isDraft"].yes() => State::Draft,
            "OPEN" => State::Open,
            "MERGED" => State::Merged,
            _ => State::Closed,
        },
        fit: match (v["mergeable"].text(), v["mergeStateStatus"].text()) {
            ("CONFLICTING", _) | (_, "DIRTY") => Fit::Torn,
            (_, "CLEAN" | "HAS_HOOKS" | "UNSTABLE") => Fit::Free,
            (_, "BLOCKED" | "DRAFT") => Fit::Blocked,
            (_, "BEHIND") => Fit::Behind,
            _ => Fit::Unknown,
        },
        review: match v["reviewDecision"].text() {
            "APPROVED" => Review::Approved,
            "CHANGES_REQUESTED" => Review::Changes,
            "REVIEW_REQUIRED" => Review::Awaited,
            _ => Review::Free,
        },
        checks,
        whole: !contexts["pageInfo"]["hasNextPage"].yes(),
        threads: threads.take(REMARKS).map(thread).collect(),
        queued: !v["autoMergeRequest"]["mergeMethod"].text().is_empty(),
        kinds: (kinds.into_iter())
            .filter(|(_, key)| may && repo[*key].yes())
            .map(|(kind, _)| kind)
            .collect(),
    })
}
fn thread(v: &Value) -> Thread {
    let first = v["comments"]["nodes"].items().first();
    let first = first.unwrap_or(&Value::Null);
    let text = safe(first["body"].text());
    Thread {
        path: clean(v["path"].text()),
        line: v["line"].number(),
        author: clean(first["author"]["login"].text()),
        text: text.trim().chars().take(REMARK).collect(),
    }
}

fn aim(known: &Known) -> Result<(String, String), Trouble> {
    let request = known
        .request
        .as_ref()
        .ok_or("Bu dalın pull request’i yok.")?;
    let repo = format!("--repo={}/{}", known.spot.host, known.goal.name);
    Ok((request.number.to_string(), repo))
}
/// Merges it now, as long as this is its newest commit.
pub fn combine(
    gh: &Gh,
    known: &Known,
    (kind, head): (Kind, &str),
    cancel: &AtomicBool,
) -> Result<(), Trouble> {
    if !gh::id(head) {
        return Err(gh::ODD.into());
    }
    let (number, repo) = aim(known)?;
    let (kind, head) = (
        format!("--{}", word(&KINDS, kind)),
        format!("--match-head-commit={head}"),
    );
    gh.ask(&["pr", "merge", &number, &repo, &kind, &head], cancel)
        .map(|_| ())
}
/// GitHub does not merge it by itself any more.
pub fn let_go(gh: &Gh, known: &Known, cancel: &AtomicBool) -> Result<(), Trouble> {
    let (number, repo) = aim(known)?;
    gh.ask(&["pr", "merge", &number, &repo, "--disable-auto"], cancel)
        .map(|_| ())
}
/// The end of the log of a check that failed, without what signs somebody in. Empty when
/// there is none.
pub fn log(gh: &Gh, known: &Known, one: &Check, cancel: &AtomicBool) -> String {
    let Some(job) = one.job else {
        return String::new();
    };
    let repo = format!("--repo={}/{}", known.spot.host, known.goal.name);
    let job = format!("--job={job}");
    let log = gh.ask(&["run", "view", &repo, &job, "--log-failed"], cancel);
    log.map(|log| super::tail(&log)).unwrap_or_default()
}

impl Thread {
    fn write(&self) -> String {
        format!(
            r#"{{"path":{},"line":{},"author":{},"text":{}}}"#,
            quote(&self.path),
            self.line.unwrap_or_default(),
            quote(&self.author),
            quote(&self.text)
        )
    }
    fn read(v: &Value) -> Self {
        Self {
            path: clean(v["path"].text()),
            line: v["line"].number().filter(|line| *line > 0),
            author: clean(v["author"].text()),
            text: safe(v["text"].text()).chars().take(REMARK).collect(),
        }
    }
}
impl Kind {
    pub fn name(self) -> &'static str {
        word(&KINDS, self)
    }
    pub fn read(name: &str) -> Option<Self> {
        named(&KINDS, name)
    }
}
impl Seen {
    pub fn write(&self) -> String {
        let threads: Vec<_> = self.threads.iter().map(Thread::write).collect();
        let kinds: Vec<_> = self.kinds.iter().map(|k| quote(k.name())).collect();
        format!(
            r#"{{"number":{},"head":{},"state":"{}","fit":"{}","review":"{}","checks":{},"whole":{},"threads":[{}],"queued":{},"kinds":[{}]}}"#,
            self.number,
            quote(&self.head),
            word(&wire::STATES, self.state),
            word(&FITS, self.fit),
            word(&REVIEWS, self.review),
            checks(&self.checks),
            self.whole,
            threads.join(","),
            self.queued,
            kinds.join(",")
        )
    }
    pub fn read(v: &Value) -> Option<Self> {
        let kinds = v["kinds"].items().iter().take(KINDS.len());
        let threads = v["threads"].items().iter().take(REMARKS);
        Some(Self {
            number: v["number"].number()?,
            head: Some(v["head"].text().to_owned()).filter(|id| gh::id(id))?,
            state: named(&wire::STATES, v["state"].text())?,
            fit: named(&FITS, v["fit"].text()).unwrap_or(Fit::Unknown),
            review: named(&REVIEWS, v["review"].text()).unwrap_or(Review::Awaited),
            checks: wire::read_checks(&v["checks"]),
            whole: v["whole"].yes(),
            threads: threads.map(Thread::read).collect(),
            queued: v["queued"].yes(),
            kinds: kinds.filter_map(|k| Kind::read(k.text())).collect(),
        })
    }
}
