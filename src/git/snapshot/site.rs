//! Where the user's repository keeps its files and which of its settings decide how a file is
//! read. These are the only two commands that run in the user's repository. Neither reads its
//! index: with a sparse one even `git ls-files` writes objects.
use super::{Fail, Outcome, Skip, index::native, run};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

/// Extra environment for every Git command. Tests use it to stay away from the user's setup.
pub(super) type Env = Vec<(&'static str, OsString)>;

/// Settings that change how a file on disk maps to its stored form. None of them starts a
/// program or a service, so they are safe to hand to the private Git folder.
const HARMLESS: [&str; 15] = [
    "core.attributesfile",
    "core.autocrlf",
    "core.checkstat",
    "core.eol",
    "core.excludesfile",
    "core.filemode",
    "core.fscache",
    "core.ignorecase",
    "core.longpaths",
    "core.precomposeunicode",
    "core.preloadindex",
    "core.protecthfs",
    "core.protectntfs",
    "core.symlinks",
    "core.trustctime",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Settings {
    pub sha256: bool,
    /// "key=value" for `git -c`.
    pub pass: Vec<String>,
    /// Drivers that would start a program for a file.
    pub filters: Vec<String>,
}
impl Settings {
    fn parse(data: &[u8]) -> Self {
        let text = String::from_utf8_lossy(data);
        let mut found = Self {
            sha256: false,
            pass: Vec::new(),
            filters: Vec::new(),
        };
        for row in text.split_terminator('\0') {
            let (key, value) = row
                .split_once('\n')
                .map_or((row, None), |(k, v)| (k, Some(v)));
            if key == "extensions.objectformat" {
                found.sha256 = value == Some("sha256");
            } else if HARMLESS.contains(&key) {
                found
                    .pass
                    .push(value.map_or(key.into(), |v| format!("{key}={v}")));
            } else if let Some((name, "clean" | "process")) = key
                .strip_prefix("filter.")
                .and_then(|rest| rest.rsplit_once('.'))
                && value.is_some_and(|v| !v.is_empty())
                && !found.filters.iter().any(|f| f == name)
            {
                found.filters.push(name.into());
            }
        }
        found
    }
    /// The last value wins, as in Git.
    pub fn is(&self, key: &str, wanted: &[&str]) -> bool {
        self.pass
            .iter()
            .rev()
            .find_map(|row| {
                let (name, value) = row.split_once('=').unwrap_or((row, "true"));
                (name == key).then(|| value.to_ascii_lowercase())
            })
            .is_some_and(|value| wanted.contains(&value.as_str()))
    }
}

#[derive(Clone, Debug)]
pub(super) struct Site {
    /// Top of the work tree.
    pub root: PathBuf,
    /// The recorded folder below it: empty or ending in a slash.
    pub prefix: Vec<u8>,
    pub index: PathBuf,
    pub objects: PathBuf,
    pub exclude: PathBuf,
    pub attributes: PathBuf,
    pub settings: Settings,
}

/// Looks for a repository without starting Git, because most folders without one are asked
/// again and again.
pub(super) fn repository(dir: &Path) -> bool {
    dir.ancestors().any(|p| {
        let git = p.join(".git");
        git.is_file() || git.join("HEAD").symlink_metadata().is_ok()
    })
}

fn command(dir: &Path, env: &Env) -> Command {
    let mut git = super::super::command(dir);
    git.env("LC_ALL", "C")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .envs(env.iter().map(|(k, v)| (k, v)));
    git
}

impl Site {
    pub fn locate(dir: &Path, env: &Env, until: Instant) -> Outcome<Self> {
        let mut paths = command(dir, env);
        paths.args(["rev-parse", "--is-inside-work-tree", "--show-toplevel"]);
        paths.args(["--show-prefix", "--git-path", "index", "--git-path"]);
        paths.args(["objects", "--git-path", "info/exclude", "--git-path"]);
        paths.arg("info/attributes");
        let mut config = command(dir, env);
        config.args(["config", "-z", "--get-regexp"]);
        config.arg(r"^(core|extensions|filter)\.");
        let paths = run::start(paths, Vec::new(), 256 * 1024, None)?;
        let config = run::start(config, Vec::new(), 1024 * 1024, None)?;
        let paths = paths.finish(until)?;
        if paths.out.starts_with(b"false") {
            // Inside .git itself or in a repository without a work tree.
            return Err(Fail::Skip(Skip::NoRepository));
        }
        let paths = paths.data()?;
        let config = config.finish(until)?;
        let settings = match config.code {
            // Git reports "nothing found" as 1.
            Some(1) => Settings::parse(&[]),
            _ => Settings::parse(&config.data()?),
        };
        Self::parse(dir, &paths, settings).ok_or_else(|| {
            Fail::Text("Git deposunun yolları okunamadı. Klasör adını denetle.".into())
        })
    }
    fn parse(dir: &Path, data: &[u8], settings: Settings) -> Option<Self> {
        let mut rows = data.strip_suffix(b"\n")?.split(|b| *b == b'\n');
        if rows.next()? != b"true" {
            return None;
        }
        let root = native(rows.next()?)?;
        let prefix = rows.next()?.to_vec();
        // Git prints these relative to the folder it was started in.
        let mut path = || Some(dir.join(native(rows.next()?)?));
        let mut site = Self {
            root,
            prefix,
            index: path()?,
            objects: path()?,
            exclude: path()?,
            attributes: path()?,
            settings,
        };
        if !site.ignores_case() {
            // A project that was copied from another system can say otherwise. Git would then
            // keep silent about a new "A" next to its "a".
            site.settings.pass.push("core.ignorecase=false".into());
        }
        rows.next().is_none().then_some(site)
    }
}
