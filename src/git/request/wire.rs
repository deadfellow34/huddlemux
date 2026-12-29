//! What is known about a pull request, for a window on another computer. The window sends the
//! same back when it opens one, so all of it is checked again on the way in.
use super::{Brought, Check, Goal, Known, Outcome, Request, Spot, State, Trouble, gh, page};
use crate::{
    json::{Value, quote},
    model::{clean, safe, title},
};

pub(super) const STATES: [(State, &str); 4] = [
    (State::Open, "open"),
    (State::Draft, "draft"),
    (State::Merged, "merged"),
    (State::Closed, "closed"),
];
const OUTCOMES: [(Outcome, &str); 4] = [
    (Outcome::Failed, "failed"),
    (Outcome::Running, "running"),
    (Outcome::Passed, "passed"),
    (Outcome::Skipped, "skipped"),
];
pub(super) fn word<T: PartialEq + Copy>(of: &[(T, &'static str)], what: T) -> &'static str {
    let found = of.iter().find(|(k, _)| *k == what);
    found.map_or("", |(_, word)| word)
}
pub(super) fn named<T: Copy>(of: &[(T, &str)], word: &str) -> Option<T> {
    of.iter().find(|(_, w)| *w == word).map(|(what, _)| *what)
}
/// The name of a computer with nothing else in it.
fn host(name: &str) -> bool {
    let fine = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b':');
    !name.is_empty() && name.len() <= 253 && !name.starts_with('-') && name.bytes().all(fine)
}

impl Check {
    pub fn write(&self) -> String {
        format!(
            r#"{{"name":{},"outcome":"{}","page":{},"job":{}}}"#,
            quote(&self.name),
            word(&OUTCOMES, self.outcome),
            quote(&self.page),
            self.job.unwrap_or_default()
        )
    }
    pub fn read(v: &Value) -> Option<Self> {
        let web = v["page"].text();
        Some(Self {
            name: title(v["name"].text()),
            outcome: named(&OUTCOMES, v["outcome"].text())?,
            page: if page(web) { clean(web) } else { String::new() },
            job: v["job"].number().filter(|job| *job > 0),
        })
    }
}
pub(super) fn checks(all: &[Check]) -> String {
    let all: Vec<_> = all.iter().map(Check::write).collect();
    format!("[{}]", all.join(","))
}
pub(super) fn read_checks(v: &Value) -> Vec<Check> {
    let all = v.items().iter().take(super::CHECKS);
    all.filter_map(Check::read).collect()
}
impl Request {
    fn write(&self) -> String {
        format!(
            r#"{{"number":{},"title":{},"state":"{}","base":{},"url":{},"checks":{}}}"#,
            self.number,
            quote(&self.title),
            word(&STATES, self.state),
            quote(&self.base),
            quote(&self.url),
            self.checks.as_deref().map_or("null".into(), checks)
        )
    }
    fn read(v: &Value, host: &str) -> Option<Self> {
        let url = v["url"].text();
        let inside = url.strip_prefix(&format!("https://{host}/"))?;
        (!super::odd(inside) && url.len() <= 500).then_some(())?;
        Some(Self {
            number: v["number"].number()?,
            title: title(v["title"].text()),
            state: named(&STATES, v["state"].text())?,
            base: clean(v["base"].text()),
            url: url.into(),
            checks: v["checks"].exists().then(|| read_checks(&v["checks"])),
        })
    }
}
impl Known {
    pub fn write(&self) -> String {
        let (spot, goal) = (&self.spot, &self.goal);
        format!(
            r#"{{"host":{},"home":{},"branch":{},"local":{},"unsent":{},"oid":{},"goal":{},"main":{},"open":{},"fork":{},"request":{}}}"#,
            quote(&spot.host),
            quote(&spot.home),
            quote(&spot.branch),
            quote(&spot.local),
            spot.unsent.map_or("null".into(), |n| n.to_string()),
            quote(&spot.oid),
            quote(&goal.name),
            quote(&goal.main),
            goal.open,
            goal.fork,
            self.request.as_ref().map_or("null".into(), Request::write)
        )
    }
    pub fn read(v: &Value) -> Option<Self> {
        let text = |key: &str| v[key].text().to_owned();
        let names = [v["home"].text(), v["goal"].text()];
        let sound = host(v["host"].text()) && names.into_iter().all(gh::plain);
        let request = &v["request"];
        let request = match request["number"].exists() {
            true => Some(Request::read(request, v["host"].text())?),
            false => None,
        };
        sound.then(|| Self {
            spot: Spot {
                host: text("host"),
                home: text("home"),
                branch: text("branch"),
                local: text("local"),
                unsent: v["unsent"].number(),
                oid: text("oid"),
            },
            goal: Goal {
                name: text("goal"),
                main: clean(v["main"].text()),
                open: v["open"].yes(),
                fork: v["fork"].yes(),
            },
            request,
        })
    }
}
impl Brought {
    pub fn write(&self) -> String {
        let commits: Vec<_> = self.commits.iter().map(|c| quote(c)).collect();
        format!(
            r#"{{"since":{},"commits":[{}],"total":{},"title":{},"text":{}}}"#,
            quote(&self.since),
            commits.join(","),
            self.total,
            quote(&self.title),
            quote(&self.text)
        )
    }
    pub fn read(v: &Value) -> Self {
        let commits = v["commits"].items().iter().take(50);
        Self {
            since: v["since"].text().into(),
            commits: commits.map(|c| title(c.text())).collect(),
            total: v["total"].number().unwrap_or_default(),
            title: title(v["title"].text()),
            text: safe(v["text"].text()),
        }
    }
}
impl Trouble {
    pub fn write(&self) -> String {
        format!(
            r#"{{"trouble":{},"login":{}}}"#,
            quote(&self.words),
            self.login
        )
    }
    /// None: it is something else.
    pub fn read(v: &Value) -> Option<Self> {
        let words = v["trouble"].text();
        (!words.is_empty()).then(|| Self {
            login: v["login"].yes(),
            ..clean(words).into()
        })
    }
}
