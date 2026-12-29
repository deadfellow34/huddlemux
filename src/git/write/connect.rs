//! Ties a repository to a remote one that is there already.
use super::super::remotes::Remotes;
use super::super::run::{self, Limit, Place};
use super::super::status::{Head, head, tip};
use super::sync::{Outcome, SIGN_IN, cause, fetch, online};
use super::{Done, Failure, Job, Path, Phase, READING, Result, Step};
use std::{sync::atomic::AtomicBool, time::Duration};

/// Git gives this name to the place that a repository was cloned from.
const NAME: &str = "origin";
/// Longer than any address that a site gives out.
const LONG: usize = 2000;
const FORM: &str =
    "Adres https:// ya da ssh:// ile başlamalı veya git@sunucu:yol biçiminde olmalı.";
const LOGIN: &str =
    "Adreste parola ya da erişim anahtarı var, depo ayarlarında açıkça dururdu. Adresi onsuz yaz.";
pub(super) const ASKS: &str = "Uzak depo giriş istiyor, ama bu bilgisayarda kayıtlı bir giriş yok. Terminalde bir kez git ls-remote ADRES çalıştırıp giriş yap, sonra tekrar bağla.";

/// What somebody typed or pasted as an address, in the form that Git gets. Only forms that lead
/// to another computer are taken: others can start a program or name an option.
pub fn address(typed: &str) -> Result<String> {
    let text = typed.trim();
    let odd = |c: char| c.is_whitespace() || c.is_control();
    if text.is_empty() || text.len() > LONG || text.contains(odd) {
        return Err(FORM.into());
    }
    if let Some((scheme, rest)) = text.split_once("://") {
        let web = scheme.eq_ignore_ascii_case("https");
        let (host, folder) = rest.split_once('/').unwrap_or((rest, ""));
        let whole = named(host) && !folder.trim_matches('/').is_empty();
        if !whole || !web && !scheme.eq_ignore_ascii_case("ssh") {
            return Err(FORM.into());
        }
        if host.rsplit_once('@').is_some_and(|(user, _)| secret(user)) {
            return Err(LOGIN.into());
        }
        return Ok(text.into());
    }
    let Some((host, folder)) = text.split_once(':') else {
        // Copied without its beginning, such as `github.com/ali/proje`.
        let (host, folder) = text.split_once('/').unwrap_or((text, ""));
        return if named(host) && host.contains('.') && !folder.is_empty() {
            Ok(format!("https://{text}"))
        } else {
            Err(FORM.into())
        };
    };
    // The short form of ssh. One letter is a drive of Windows, and two colons start a helper.
    if named(host) && host.len() > 1 && !folder.is_empty() && !folder.starts_with(':') {
        return Ok(text.into());
    }
    Err(FORM.into())
}
/// A host, maybe with a login before it and a port behind it.
fn named(host: &str) -> bool {
    let name = host.rsplit_once('@').map_or(host, |(_, name)| name);
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']');
    let bare = |name: &str| !name.is_empty() && !name.starts_with(['-', '.']);
    bare(host) && bare(name) && name.chars().all(plain)
}
/// A login that is more than a name. No site has names as long as its keys are.
fn secret(user: &str) -> bool {
    user.contains(':') || user.len() > 39
}

/// Asks the other side first, and only then notes its address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Connect {
    place: Place,
    address: String,
}
impl Connect {
    pub fn prepare(dir: &Path, typed: &str) -> Result<Self> {
        let address = address(typed)?;
        let place = Place::find(dir)?;
        if !Remotes::read(&place.root)?.names().is_empty() {
            return Err("Bu deponun ayarlarında bir uzak depo zaten var. Listeyi yenile, birden çoksa terminalde git config remote.pushDefault AD ile birini seç.".into());
        }
        Ok(Self { place, address })
    }
    pub fn run(self, report: &mut dyn FnMut(Step), cancel: &AtomicBool) -> Outcome {
        let mut job = Job::new(report, cancel, READING);
        let root = &self.place.root;
        self.answers(cancel)?;
        run::text(root, &["remote", "add", "--", NAME, &self.address])?;
        job.say(Phase::Fetch);
        let fetched = fetch(&mut job, root, NAME).map_err(|e| Failure {
            message: format!(
                "Uzak depo bağlandı, ama yenilikleri alınamadı. {}",
                e.message
            ),
            ..e
        })?;
        self.follow()?;
        Ok(Done::new("Uzak depo bağlandı.", fetched.output))
    }
    fn answers(&self, cancel: &AtomicBool) -> std::result::Result<(), Failure> {
        let mut git = online(&self.place.root)?;
        git.args(["ls-remote", "--heads", "--", &self.address]);
        let limit = Limit {
            time: Duration::from_secs(60),
            cancel,
            hooks: true,
        };
        let answer = run::gather_within(&mut git, vec![], limit)?;
        if answer.code == Some(0) {
            return Ok(());
        }
        let message = match cause(&answer.err, false) {
            Some(SIGN_IN) => ASKS.into(),
            Some(why) => why.into(),
            None => run::explain(&answer.err),
        };
        Err(Failure {
            message,
            output: answer.err,
        })
    }
    /// The branch follows the one that has its name there. A folder without a commit does so as
    /// well: then everything there can be pulled.
    fn follow(&self) -> Result<()> {
        let root = &self.place.root;
        let (Head::Branch(branch) | Head::Unborn(branch), _) = head(root)? else {
            return Ok(());
        };
        if tip(root, &format!("refs/remotes/{NAME}/{branch}"))?.is_none() {
            return Ok(());
        }
        let there = format!("refs/heads/{branch}");
        for (key, value) in [("remote", NAME), ("merge", &there)] {
            let key = format!("branch.{branch}.{key}");
            run::text(root, &["config", "--local", "--", &key, value])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::fixture::Repo;
    use super::super::super::status::status;
    use super::*;

    #[test]
    fn only_an_address_of_another_computer_is_taken() {
        for good in [
            "https://github.com/ali/proje.git",
            "HTTPS://github.com/ali/proje",
            "https://ali@bitbucket.org/ekip/proje.git",
            "https://git.sirket.test:8443/grüp/proje",
            "ssh://git@ssh.github.com:443/ali/proje.git",
            "ssh://git@[::1]:22/srv/proje.git",
            "git@github.com:ali/proje.git",
            "is-hesabi:ali/proje.git",
        ] {
            assert_eq!(address(&format!(" {good}\n")).as_deref(), Ok(good));
        }
        assert_eq!(
            address("github.com/ali/proje").as_deref(),
            Ok("https://github.com/ali/proje")
        );
        for bad in [
            "",
            "origin",
            "-oProxyCommand=x:y",
            "--upload-pack=x",
            "ext::sh -c id",
            "ext::sh",
            "ssh://-oProxyCommand=x/y",
            "ssh://git@-x/y",
            "git@-x:y",
            "http://github.com/ali/proje",
            "file:///srv/proje.git",
            "/srv/proje.git",
            "../proje.git",
            "./a:b",
            r"C:\kod\proje",
            "C:/kod/proje.git",
            "https://github.com",
            "https://github.com/",
            "https:///ali/proje",
            "https://github.com/ali proje",
            "git@github.com:",
            "https://github.com/a\u{1b}[2J",
        ] {
            assert_eq!(address(bad), Err(FORM.into()), "{bad}");
        }
        for login in [
            "https://ali:parola@github.com/ali/proje",
            "https://ghp_0123456789012345678901234567890123456789@github.com/ali/proje",
        ] {
            assert_eq!(address(login), Err(LOGIN.into()), "{login}");
        }
    }

    fn connect(r: &Repo, there: &Path) -> Outcome {
        let plan = Connect {
            place: Place::find(&r.dir).unwrap(),
            address: there.to_str().unwrap().into(),
        };
        plan.run(&mut |_| {}, &AtomicBool::new(false))
    }
    fn elsewhere(r: &Repo) -> std::path::PathBuf {
        let there = r.beside("uzak.git");
        let path = there.to_str().unwrap();
        r.git(&["init", "-q", "--bare", "--template=", "-b", "main", path]);
        there
    }

    #[test]
    fn an_empty_repository_is_tied_and_nothing_is_sent() {
        let r = Repo::new();
        let there = elsewhere(&r);
        connect(&r, &there).unwrap();
        let s = status(&r.dir).unwrap();
        assert_eq!(s.remote.as_deref(), Some("origin"));
        assert_eq!((s.upstream, s.ahead), (None, 1));
        let refs = ["--git-dir", there.to_str().unwrap(), "for-each-ref"];
        assert_eq!(r.git(&refs), "");
        // A second one is not added.
        let again = Connect::prepare(&r.dir, "https://ornek.test/a/b").unwrap_err();
        assert!(again.contains("zaten var"), "{again}");
    }

    #[test]
    fn a_branch_that_is_there_already_is_followed() {
        let r = Repo::new();
        let there = elsewhere(&r);
        r.git(&["push", "-q", there.to_str().unwrap(), "main"]);
        r.commit("iki");
        connect(&r, &there).unwrap();
        let s = status(&r.dir).unwrap();
        assert_eq!(s.upstream.as_deref(), Some("origin/main"));
        assert_eq!((s.ahead, s.behind), (1, 0));
        // An empty folder gets what is there with its first pull.
        let new = Repo::empty();
        connect(&new, &there).unwrap();
        let s = status(&new.dir).unwrap();
        assert_eq!(
            (s.oid.as_str(), s.upstream.as_deref()),
            ("", Some("origin/main"))
        );
        let pull = super::super::Pull::prepare(&new.dir).unwrap();
        pull.run(&mut |_| {}, &AtomicBool::new(false)).unwrap();
        assert!(new.path("a.txt").is_file());
    }

    #[test]
    fn an_address_that_does_not_answer_is_not_noted() {
        let r = Repo::new();
        let failure = connect(&r, &r.beside("yok.git")).unwrap_err();
        assert!(failure.message.contains("bulunamadı"), "{failure:?}");
        assert_eq!(status(&r.dir).unwrap().remote, None);
        assert_eq!(r.git(&["remote"]), "");
        let stop = Connect {
            place: Place::find(&r.dir).unwrap(),
            address: elsewhere(&r).to_str().unwrap().into(),
        };
        assert!(stop.run(&mut |_| {}, &AtomicBool::new(true)).is_err());
        assert_eq!(r.git(&["remote"]), "");
    }
}
