//! Where a branch pulls from, where a push goes and which web page opens a pull request.
use super::run::{self, Place, without_login};
use super::status::tip;
use super::{Path, Result};
use crate::model::clean;
use std::collections::BTreeSet;

/// The branch, remote and push settings of a repository, in the order Git reads them.
pub(super) struct Remotes(Vec<(String, String)>);
impl Remotes {
    pub fn read(root: &Path) -> Result<Self> {
        let mut rows = Vec::new();
        let args = ["config", "-z", "--get-regexp", r"^(branch|remote|push)\."];
        run::records(run::local(root).args(args), &mut |row| {
            // Another setting in another encoding is no reason to show nothing.
            if let Ok(row) = std::str::from_utf8(row) {
                let (key, value) = row.split_once('\n').unwrap_or((row, ""));
                rows.push((key.to_owned(), value.to_owned()));
            }
            rows.len() < 200_000
        })?;
        Ok(Self(rows))
    }
    fn all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> {
        let rows = self.0.iter().filter(move |(k, _)| k == key);
        rows.map(|(_, v)| v.as_str())
    }
    fn last(&self, key: &str) -> Option<&str> {
        let row = self.0.iter().rev().find(|(k, _)| k == key)?;
        Some(row.1.as_str()).filter(|v| !v.is_empty())
    }
    pub fn names(&self) -> BTreeSet<&str> {
        let names = self.0.iter().filter_map(|(key, _)| {
            let name = key.strip_prefix("remote.")?;
            name.strip_suffix(".url")
                .or_else(|| name.strip_suffix(".pushurl"))
        });
        names.collect()
    }
    /// Remote and branch of a name such as `origin/iş`. The name of a remote may have a slash.
    pub fn split<'a>(&self, name: &'a str) -> Option<(&'a str, &'a str)> {
        let names = self.names();
        name.match_indices('/')
            .map(|(i, _)| (&name[..i], &name[i + 1..]))
            .rfind(|(remote, _)| names.contains(remote))
    }
    fn fallback(&self) -> Option<&str> {
        let names = self.names();
        match names.len() {
            1 => names.into_iter().next(),
            _ => names.get("origin").copied(),
        }
    }
    /// "." stands for this repository itself and is not a remote.
    fn configured(&self, key: &str) -> Option<&str> {
        self.last(key).filter(|v| *v != ".")
    }
    /// The remote a branch follows, a name or an address.
    pub fn pull(&self, branch: &str) -> Option<&str> {
        self.configured(&format!("branch.{branch}.remote"))
            .or_else(|| self.fallback())
    }
    /// The remote a push goes to, a name or an address.
    pub fn push(&self, branch: &str) -> Option<&str> {
        self.configured(&format!("branch.{branch}.pushremote"))
            .or_else(|| self.configured("remote.pushdefault"))
            .or_else(|| self.pull(branch))
    }
    /// An option for `git rev-list` that stands for everything a remote is known to have.
    pub fn known(&self, remote: &str) -> String {
        if self.names().contains(remote) {
            format!("--remotes={remote}")
        } else {
            "--remotes".into()
        }
    }
    /// The branch a local one follows on `remote`, without `refs/heads/`.
    fn followed(&self, branch: &str, remote: &str) -> Option<&str> {
        if self.configured(&format!("branch.{branch}.remote")) != Some(remote) {
            return None;
        }
        self.last(&format!("branch.{branch}.merge"))?
            .strip_prefix("refs/heads/")
    }
    /// The local copy that `git fetch` keeps of a branch of `remote`.
    pub fn tracking(&self, remote: &str, branch: &str) -> Option<String> {
        let source = format!("refs/heads/{branch}");
        let key = format!("remote.{remote}.fetch");
        self.all(&key).find_map(|spec| {
            let (from, to) = spec.trim_start_matches('+').split_once(':')?;
            let Some((head, tail)) = from.split_once('*') else {
                return (from == source).then(|| to.to_owned());
            };
            let middle = source.strip_prefix(head)?.strip_suffix(tail)?;
            Some(to.replacen('*', middle, 1))
        })
    }
    /// The branch of a remote that a local one follows, as long as fetching keeps a copy of it.
    pub fn source(&self, branch: &str) -> Option<Target> {
        let remote = self.configured(&format!("branch.{branch}.remote"))?;
        let name = self.followed(branch, remote)?;
        Some(Target {
            remote: remote.into(),
            name: name.into(),
            tracking: Some(self.tracking(remote, name)?),
            follow: false,
        })
    }
    /// The addresses of a remote as they will be used, logins included. A push can go to
    /// several at once.
    pub fn addresses(&self, root: &Path, remote: &str, push: bool) -> Result<Vec<String>> {
        if !self.names().contains(remote) {
            return Ok(vec![remote.into()]);
        }
        let mut args = vec!["remote", "get-url"];
        if push {
            args.extend(["--push", "--all"]);
        }
        args.extend(["--", remote]);
        let text = run::text(root, &args)?;
        Ok(text.lines().map(Into::into).collect())
    }
    /// Where `git push` should send a branch.
    pub fn target(&self, place: &Place, branch: &str) -> Option<Target> {
        let remote = self.push(branch)?;
        let followed = self.followed(branch, remote);
        let chosen = matches!(self.last("push.default"), Some("upstream" | "tracking"));
        let name = match followed {
            Some(name) if name == branch || chosen => name,
            // A branch made from `origin/main` follows it, but its commits must not land there.
            Some(name) if !is_default(place, Some(remote), name) => name,
            _ => branch,
        };
        // A branch that follows one remote and is pushed to another keeps what it follows.
        let elsewhere = self
            .configured(&format!("branch.{branch}.remote"))
            .is_some_and(|r| r != remote);
        let follow = followed != Some(name) && !elsewhere && self.names().contains(remote);
        Some(Target {
            remote: remote.into(),
            name: name.into(),
            tracking: self.tracking(remote, name),
            follow,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    /// The name of a remote or, when a branch is set up that way, an address.
    pub remote: String,
    pub name: String,
    pub tracking: Option<String>,
    /// The branch does not follow this one yet and should do so after a push.
    pub follow: bool,
}
impl Target {
    /// For the eye only. The owner of a remote chooses the names of its branches.
    pub fn label(&self) -> String {
        clean(&format!("{}/{}", without_login(&self.remote), self.name))
    }
}

/// The branch that a remote names as its own default, when that was ever recorded here.
pub(super) fn default_branch(place: &Place, remote: &str) -> Option<String> {
    let prefix = format!("refs/remotes/{remote}/");
    let head = format!("{prefix}HEAD");
    // An address instead of a name is not a valid reference. It has no record either.
    let known = run::maybe(&place.root, &["symbolic-ref", "-q", "--", &head]);
    Some(known.ok()??.strip_prefix(&prefix)?.to_owned())
}
/// Without a record, main and master count as the default branch.
pub(super) fn is_default(place: &Place, remote: Option<&str>, branch: &str) -> bool {
    match remote.and_then(|remote| default_branch(place, remote)) {
        Some(name) => name == branch,
        None => matches!(branch, "main" | "master"),
    }
}

/// The main branch and its newest commit that is known here.
pub(super) struct Main {
    pub name: String,
    pub oid: String,
    /// `origin/main`, when that one is ahead of the own branch or the only one.
    pub far: Option<String>,
}
/// A branch that only lags behind the one of its remote gives way to that.
pub(super) fn main_branch(place: &Place) -> Result<Option<Main>> {
    let settings = Remotes::read(&place.root)?;
    let of = |remote: &str| Some((remote.to_owned(), default_branch(place, remote)?));
    let names = settings.names();
    let first = names.iter().find(|name| **name == "origin");
    let known = first.or(names.first()).and_then(|remote| of(remote));
    let local = |name: &str| tip(&place.root, &format!("refs/heads/{name}"));
    let Some((remote, name)) = known else {
        for name in ["main", "master"] {
            if let Some(oid) = local(name)? {
                return Ok(Some(Main {
                    name: name.into(),
                    oid,
                    far: None,
                }));
            }
        }
        return Ok(None);
    };
    let there = tip(&place.root, &format!("refs/remotes/{remote}/{name}"))?;
    let (oid, far) = match (local(&name)?, there) {
        (Some(here), Some(there)) if here != there && inside(&place.root, &here, &there)? => {
            (there, true)
        }
        (Some(here), _) => (here, false),
        (None, Some(there)) => (there, true),
        (None, None) => return Ok(None),
    };
    Ok(Some(Main {
        far: far.then(|| format!("{remote}/{name}")),
        name,
        oid,
    }))
}
/// Whether one commit is part of another one.
pub(super) fn inside(root: &Path, old: &str, new: &str) -> Result<bool> {
    // The exit code is the answer.
    let args = ["merge-base", "--is-ancestor", old, new];
    Ok(run::maybe(root, &args)?.is_some())
}

/// The host and `owner/name` of an address on GitHub.
pub(super) fn github(url: &str) -> Option<(String, String)> {
    // The page knows which addresses belong there.
    let page = page(url, "x")?;
    let page = page.strip_suffix("/compare/x?expand=1")?;
    let (host, name) = page.strip_prefix("https://")?.split_once('/')?;
    let fine = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/');
    let plain = name.bytes().all(fine) && !host.contains(':') && !name.contains("/-");
    (plain && !name.starts_with('-')).then(|| (host.into(), name.into()))
}

/// The web page that opens a pull or merge request for a branch, or None when the address
/// does not belong to GitHub, GitLab or Bitbucket.
pub(super) fn page(url: &str, branch: &str) -> Option<String> {
    let (scheme, authority, folder) = split(url.trim())?;
    let (name, site) = site(scheme, authority)?;
    let folder = folder.trim_matches('/');
    let folder = folder.strip_suffix(".git").unwrap_or(folder);
    let parts = folder.split('/').collect::<Vec<_>>();
    if parts.len() < 2 || parts.iter().any(|p| matches!(*p, "" | "." | "..")) {
        return None;
    }
    let path = parts
        .iter()
        .map(|p| encode(p, scheme != "ssh"))
        .collect::<Vec<_>>()
        .join("/");
    let branch = encode(branch, false);
    let two = parts.len() == 2;
    // Companies run their own under names like `gitlab.example.org`.
    let own = |label: &str| {
        name.strip_prefix(label).is_some_and(|rest| {
            rest == ".com" || rest.starts_with('.') && !rest.starts_with(".com.")
        })
    };
    if two && (own("github") || name.ends_with(".ghe.com")) {
        Some(format!("{site}/{path}/compare/{branch}?expand=1"))
    } else if own("gitlab") {
        Some(format!(
            "{site}/{path}/-/merge_requests/new?merge_request%5Bsource_branch%5D={branch}"
        ))
    } else if two && name == "bitbucket.org" {
        Some(format!("{site}/{path}/pull-requests/new?source={branch}"))
    } else {
        None
    }
}

/// The name of the host and the start of its web pages, without a login.
fn site(scheme: &str, authority: &str) -> Option<(String, String)> {
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let (name, port) = host.split_once(':').unwrap_or((host, ""));
    let name = name.to_ascii_lowercase();
    // These answer ssh on port 443 for networks that block port 22.
    let name = match name.as_str() {
        "ssh.github.com" | "www.github.com" => "github.com",
        "altssh.gitlab.com" => "gitlab.com",
        "altssh.bitbucket.org" => "bitbucket.org",
        other => other,
    };
    let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-');
    if name.is_empty() || !name.chars().all(valid) || !port.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // The port of an ssh address says nothing about the web page.
    let site = match scheme {
        "ssh" => format!("https://{name}"),
        _ if port.is_empty() => format!("{scheme}://{name}"),
        _ => format!("{scheme}://{name}:{port}"),
    };
    Some((name.into(), site))
}

/// Scheme, login with host and port, and folder of an https or ssh address.
fn split(url: &str) -> Option<(&'static str, &str, &str)> {
    if url.contains(['?', '#']) || url.contains(char::is_whitespace) {
        return None;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        // The short ssh form, `git@host:folder`. A slash before the colon means a local path.
        let (host, folder) = url.split_once(':')?;
        return (!host.contains('/')).then_some(("ssh", host, folder));
    };
    let scheme = match scheme.to_ascii_lowercase().as_str() {
        "https" => "https",
        "http" => "http",
        "ssh" | "git+ssh" | "ssh+git" => "ssh",
        _ => return None,
    };
    let (host, folder) = rest.split_once('/')?;
    Some((scheme, host, folder))
}

/// Percent-encoding for one part of an address. `kept` leaves codes alone that are there already.
fn encode(text: &str, kept: bool) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    for (i, b) in bytes.iter().enumerate() {
        let code = kept
            && *b == b'%'
            && bytes
                .get(i + 1..i + 3)
                .is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit));
        if code || b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(*b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_come_from_every_form_of_an_address() {
        let github = "https://github.com/ali/proje/compare/%C3%B6zellik%2F%C4%B1%C5%9F%C4%B1k%20%23%25?expand=1";
        for url in [
            "https://github.com/ali/proje.git",
            "https://github.com/ali/proje/",
            "https://ali:ghp_gizli@github.com/ali/proje.git",
            "https://x-access-token:a@b@GitHub.com/ali/proje",
            "git@github.com:ali/proje.git",
            "github.com:/ali/proje",
            "ssh://git@github.com/ali/proje.git",
            "ssh://git@ssh.github.com:443/ali/proje.git",
            "org-1@github.com:ali/proje.git",
        ] {
            assert_eq!(
                page(url, "özellik/ışık #%").as_deref(),
                Some(github),
                "{url}"
            );
        }
        assert_eq!(
            page("git@gitlab.com:grup/alt/proje.git", "a/b").unwrap(),
            "https://gitlab.com/grup/alt/proje/-/merge_requests/new?merge_request%5Bsource_branch%5D=a%2Fb"
        );
        assert_eq!(
            page(
                "https://u:t@gitlab.sirket.test:8443/gr%C3%BCp/proje.git",
                "a"
            )
            .unwrap(),
            "https://gitlab.sirket.test:8443/gr%C3%BCp/proje/-/merge_requests/new?merge_request%5Bsource_branch%5D=a"
        );
        assert_eq!(
            page("ssh://git@gitlab.sirket.test:2222/grüp/proje", "a").unwrap(),
            "https://gitlab.sirket.test/gr%C3%BCp/proje/-/merge_requests/new?merge_request%5Bsource_branch%5D=a"
        );
        assert_eq!(
            page("https://ali@bitbucket.org/ekip/proje.git", "a+b&c=d").unwrap(),
            "https://bitbucket.org/ekip/proje/pull-requests/new?source=a%2Bb%26c%3Dd"
        );
    }

    #[test]
    fn only_github_has_pull_requests_of_its_own() {
        let found = |url| github(url).map(|(host, name)| format!("{host} {name}"));
        for url in [
            "https://ali:ghp_gizli@github.com/ali/proje.git",
            "git@github.com:ali/proje.git",
            "ssh://git@ssh.github.com:443/ali/proje",
        ] {
            assert_eq!(found(url).as_deref(), Some("github.com ali/proje"), "{url}");
        }
        let own = found("git@github.sirket.test:ekip/a.b_c-d.git");
        assert_eq!(own.as_deref(), Some("github.sirket.test ekip/a.b_c-d"));
        for url in [
            "https://gitlab.com/ali/proje.git",
            "https://bitbucket.org/ali/proje",
            "https://github.com/-x/proje",
            "https://github.com/ali/-x",
            "https://github.com/ali/pro%20je",
            "https://github.com/ali",
            "/srv/github.com/ali/proje.git",
        ] {
            assert_eq!(found(url), None, "{url}");
        }
    }

    #[test]
    fn other_addresses_have_no_page() {
        for url in [
            "",
            "origin",
            "/srv/github.com/ali/proje.git",
            "../github.com/ali/proje",
            "./a:b/c",
            "C:/kod/proje.git",
            r"C:\kod\proje",
            "file:///github.com/ali/proje",
            "ext::sh -c echo% github.com/a/b",
            "https://ornek.test/ali/proje",
            "https://github.com.ornek.test/ali/proje",
            "https://ornek.test/@github.com/ali/proje",
            "https://github.com/ali",
            "https://github.com/ali/proje/fazla",
            "https://github.com/ali/../proje",
            "https://github.com//proje",
            "https://github.com/ali/proje?x=1",
            "https://git\u{131}hub.com/ali/proje",
            "https://github.com:80x/ali/proje",
        ] {
            assert_eq!(page(url, "a"), None, "{url}");
        }
    }

    fn remotes(rows: &[(&str, &str)]) -> Remotes {
        let own = |(k, v): &(&str, &str)| ((*k).to_owned(), (*v).to_owned());
        Remotes(rows.iter().map(own).collect())
    }

    #[test]
    fn a_push_follows_the_same_settings_as_git() {
        let one = remotes(&[("remote.uzak.url", "x")]);
        assert_eq!(one.push("a.b"), Some("uzak"));
        let two = [("remote.b.url", "x"), ("remote.origin.url", "x")];
        assert_eq!(remotes(&two).push("a"), Some("origin"));
        assert_eq!(remotes(&[]).push("a"), None);
        let neither = [("remote.b.url", "x"), ("remote.c.pushurl", "x")];
        assert_eq!(remotes(&neither).push("a"), None);
        let mut rows = two.to_vec();
        rows.push(("branch.a.b.remote", "b"));
        assert_eq!(remotes(&rows).push("a.b"), Some("b"));
        rows.push(("remote.pushdefault", "origin"));
        assert_eq!(remotes(&rows).push("a.b"), Some("origin"));
        assert_eq!(remotes(&rows).pull("a.b"), Some("b"));
        rows.push(("branch.a.b.pushremote", "https://ornek.test/x"));
        assert_eq!(remotes(&rows).push("a.b"), Some("https://ornek.test/x"));
        assert_eq!(
            remotes(&[("branch.a.remote", "."), ("remote.uzak.url", "x")]).push("a"),
            Some("uzak")
        );
    }

    #[test]
    fn tracking_names_follow_the_fetch_settings() {
        let r = remotes(&[
            ("remote.o.fetch", "+refs/heads/ana:refs/remotes/o/başka"),
            ("remote.o.fetch", "+refs/heads/*:refs/remotes/o/*"),
            ("remote.p.fetch", "^refs/heads/gizli"),
            ("remote.p.fetch", "refs/heads/ekip/*:refs/uzak/*"),
        ]);
        let at = |remote, branch| r.tracking(remote, branch);
        assert_eq!(at("o", "ana").as_deref(), Some("refs/remotes/o/başka"));
        assert_eq!(at("o", "a/b").as_deref(), Some("refs/remotes/o/a/b"));
        assert_eq!(at("p", "ekip/x").as_deref(), Some("refs/uzak/x"));
        assert_eq!(at("p", "x"), None);
        assert_eq!(at("https://ornek.test/x", "x"), None);
    }
}
