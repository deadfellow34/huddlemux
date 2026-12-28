//! GitHub Issues and Pull Requests integration via the local `gh` CLI (works locally and over SSH).
use crate::{
    json::{self, Value, quote},
    model::clean,
    system,
};
use std::{
    path::Path,
    process::{Command, Stdio},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub labels: Vec<String>,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: u64,
    pub title: String,
    pub branch: String,
    pub state: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overview {
    pub issues: Vec<Issue>,
    pub prs: Vec<PullRequest>,
}

fn gh(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(crate::discovery::tool("gh", dir));
    system::background(&mut cmd)
        .current_dir(dir)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let out = cmd
        .output()
        .map_err(|_| "GitHub CLI (`gh`) bulunamadı veya çalıştırılamadı.".to_owned())?;
    if !out.status.success() {
        let err = clean(&String::from_utf8_lossy(&out.stderr));
        return Err(if err.is_empty() {
            "GitHub isteği başarısız oldu.".into()
        } else {
            err
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn list(dir: &Path) -> Result<Overview, String> {
    let issues_raw = gh(
        dir,
        &[
            "issue",
            "list",
            "--limit",
            "20",
            "--json",
            "number,title,state,labels,url",
        ],
    )?;
    let prs_raw = gh(
        dir,
        &[
            "pr",
            "list",
            "--limit",
            "20",
            "--json",
            "number,title,headRefName,state,url",
        ],
    )?;
    let issues = json::parse(issues_raw.as_bytes())
        .map(|v| {
            v.items()
                .iter()
                .filter_map(|x| {
                    Some(Issue {
                        number: x["number"].number()?,
                        title: clean(x["title"].text()),
                        state: clean(x["state"].text()),
                        labels: x["labels"]
                            .items()
                            .iter()
                            .take(6)
                            .map(|l| clean(l["name"].text()))
                            .filter(|s| !s.is_empty())
                            .collect(),
                        url: clean(x["url"].text()),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let prs = json::parse(prs_raw.as_bytes())
        .map(|v| {
            v.items()
                .iter()
                .filter_map(|x| {
                    Some(PullRequest {
                        number: x["number"].number()?,
                        title: clean(x["title"].text()),
                        branch: clean(x["headRefName"].text()),
                        state: clean(x["state"].text()),
                        url: clean(x["url"].text()),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(Overview { issues, prs })
}

pub fn create_pr(dir: &Path, title: &str, body: &str, draft: bool) -> Result<String, String> {
    let title = clean(title);
    if title.is_empty() {
        return Err("PR başlığı boş olamaz.".into());
    }
    let mut args = vec!["pr", "create", "--title", &title, "--body", body];
    if draft {
        args.push("--draft");
    }
    let out = gh(dir, &args)?;
    Ok(clean(out.lines().last().unwrap_or("")))
}

pub fn encode(o: &Overview) -> String {
    let issues = o
        .issues
        .iter()
        .map(|i| {
            let labels = i
                .labels
                .iter()
                .map(|l| quote(l))
                .collect::<Vec<_>>()
                .join(",");
            format!(
                r#"{{"number":{},"title":{},"state":{},"labels":[{labels}],"url":{}}}"#,
                i.number,
                quote(&i.title),
                quote(&i.state),
                quote(&i.url)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let prs = o
        .prs
        .iter()
        .map(|p| {
            format!(
                r#"{{"number":{},"title":{},"branch":{},"state":{},"url":{}}}"#,
                p.number,
                quote(&p.title),
                quote(&p.branch),
                quote(&p.state),
                quote(&p.url)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"issues":[{issues}],"prs":[{prs}]}}"#)
}

pub fn decode(v: &Value<'_>) -> Overview {
    let issues = v["issues"]
        .items()
        .iter()
        .take(50)
        .filter_map(|x| {
            Some(Issue {
                number: x["number"].number()?,
                title: clean(x["title"].text()),
                state: clean(x["state"].text()),
                labels: x["labels"]
                    .items()
                    .iter()
                    .take(6)
                    .map(|l| clean(l.text()))
                    .collect(),
                url: clean(x["url"].text()),
            })
        })
        .collect();
    let prs = v["prs"]
        .items()
        .iter()
        .take(50)
        .filter_map(|x| {
            Some(PullRequest {
                number: x["number"].number()?,
                title: clean(x["title"].text()),
                branch: clean(x["branch"].text()),
                state: clean(x["state"].text()),
                url: clean(x["url"].text()),
            })
        })
        .collect();
    Overview { issues, prs }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_github_overview() {
        let ov = Overview {
            issues: vec![Issue {
                number: 42,
                title: "Fix SSH cache".into(),
                state: "OPEN".into(),
                labels: vec!["bug".into()],
                url: "https://github.com/a/b/issues/42".into(),
            }],
            prs: vec![PullRequest {
                number: 7,
                title: "Add checkpoints".into(),
                branch: "feat/cp".into(),
                state: "OPEN".into(),
                url: "https://github.com/a/b/pull/7".into(),
            }],
        };
        let encoded = encode(&ov);
        let decoded = decode(&json::parse(encoded.as_bytes()).unwrap());
        assert_eq!(decoded, ov);
    }
}
