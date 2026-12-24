//! The last seven days: what was used, by which chats, and what was committed.
use crate::{
    allowance::Dashboard,
    git,
    index::{Filter, Index},
    json::{self, Value, quote},
    model::clean,
    time,
};
use std::path::Path;

/// The word in the answer to hello, and that of the request.
pub const FEATURE: &str = "week";
const DAYS: u32 = 7;
/// So many commits are named. All of them are counted, up to a limit of Git.
const NAMED: usize = 30;

#[derive(Clone, Debug, Default)]
pub struct Week {
    pub used: Dashboard,
    /// What the seven days before have cost.
    pub before: f64,
    /// The newest first.
    pub commits: Vec<String>,
    pub count: usize,
}
/// `dir` is the project whose commits count. With `all` the chats of every folder do.
pub fn week(dir: &Path, all: bool) -> Result<Week, String> {
    let mut index = Index::new()?;
    index.refresh();
    let filter = Filter {
        dir: dir.canonicalize().unwrap_or_else(|_| dir.to_owned()),
        all,
        ..Filter::default()
    };
    let now = time::now();
    let used = Dashboard::read(&index, &filter, DAYS);
    let both = index.snapshot(&filter, 2 * DAYS, now).total.usd;
    let commits = git::since(dir, time::since(now, DAYS)).unwrap_or_default();
    Ok(Week {
        before: (both - used.cost).max(0.),
        used,
        count: commits.len(),
        commits: commits.into_iter().take(NAMED).collect(),
    })
}
impl Week {
    pub fn encode(&self) -> String {
        let commits: Vec<_> = self.commits.iter().map(|c| quote(c)).collect();
        format!(
            r#"{{"used":{},"before":{:.6},"commits":[{}],"count":{}}}"#,
            self.used.encode(),
            self.before,
            commits.join(","),
            self.count
        )
    }
    /// `used` is the report in its own words, `rest` everything.
    pub fn decode(used: &str, rest: &str) -> Option<Self> {
        let v = json::parse(rest.as_bytes())?;
        let commits = v["commits"].items().iter().take(NAMED);
        Some(Self {
            used: Dashboard::decode(used.as_bytes())?,
            before: v["before"].number::<f64>().filter(|n| *n >= 0.)?,
            commits: commits.map(|c: &Value<'_>| clean(c.text())).collect(),
            count: v["count"].number()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_week_survives_the_way() {
        let week = Week {
            used: Dashboard {
                at: 9,
                cost: 1.5,
                ..Dashboard::default()
            },
            before: 3.25,
            commits: vec!["feat: \"pano\"".into()],
            count: 40,
        };
        let told = week.encode();
        let same = Week::decode(&week.used.encode(), &told).unwrap();
        assert_eq!(same.encode(), told)
    }
}
