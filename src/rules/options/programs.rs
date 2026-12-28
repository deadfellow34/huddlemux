//! Programs that only look at something or run the code of the project, and the options with
//! which they write a file, start a program or take another folder or other settings. One that is
//! not here has no such option that is known, or does more anyway.
pub(super) struct Risk {
    /// The program, or what it is told to do.
    pub names: &'static [&'static str],
    /// The risky ones of one letter. They can stand together with others: `-nO`.
    letters: &'static str,
    /// Behind these the rest of the word is a value.
    valued: &'static str,
    /// Risky words in small letters. Those with `--` may be shortened, as Git and the GNU
    /// programs allow it, and `--fix` stands for `--fix-only` as well. Those with `-` are whole
    /// ones and count with two of them too, as for Go. With a `/` at the end only a path as its
    /// value is risky, and `@` is a file with more options.
    pub words: &'static [&'static str],
}
const fn risk(
    names: &'static [&'static str],
    letters: &'static str,
    valued: &'static str,
    words: &'static [&'static str],
) -> Risk {
    Risk {
        names,
        letters,
        valued,
        words,
    }
}
#[rustfmt::skip]
pub(super) const PROGRAMS: &[Risk] = &[
    risk(&["find", "gfind"], "", "", &[
        "-exec", "-execdir", "-ok", "-okdir", "-delete", "-fprint", "-fprint0", "-fprintf", "-fls",
    ]),
    risk(&["fd", "fdfind"], "xX", "cdeEjotS", &["--exec", "--exec-batch"]),
    risk(&["rg"], "", "", &["--pre", "--hostname-bin"]),
    risk(&["bat", "batcat", "delta", "ag", "ack"], "", "", &["--pager"]),
    // The keys can name a program that reads the file first.
    risk(&["less", "more", "zless"], "oOk", "bDhjpPtTxyz", &[
        "--log-file", "--lesskey-file", "--lesskey-src", "--lesskey-content",
    ]),
    risk(&["man"], "BCHP", "mMsS", &["--pager", "--html", "--config-file"]),
    risk(&["sort", "gsort"], "o", "kStT", &["--output", "--compress-program"]),
    risk(&["shuf", "gshuf"], "o", "in", &["--output"]),
    risk(&["sdiff"], "o", "Iw", &["--output", "--diff-program"]),
    risk(&["tree"], "o", "HILPT", &[]),
    risk(&["base64", "gbase64"], "o", "biw", &["--output"]),
    risk(&["iconv"], "o", "ft", &["--output"]),
    risk(&["xmllint"], "", "", &["-o", "-output"]),
    risk(&["openssl"], "", "", &[
        "-out", "-keyout", "-writerand", "-sess_out", "-keylogfile", "-engine", "-provider",
        "-provider-path",
    ]),
    risk(&["file"], "C", "eFfmP", &["--compile"]),
    risk(&["date", "gdate"], "s", "dfIrvz", &["--set"]),
    risk(&["yq"], "is", "Iop", &["--inplace", "--in-place", "--split-exp"]),
    risk(&["tar", "gtar", "bsdtar"], "IF", "bCfgKLNTVX", &[
        "--to-command", "--checkpoint-action", "--use-compress-program", "--info-script",
        "--new-volume-script", "--rmt-command", "--rsh-command", "--index-file", "--volno-file",
    ]),
    risk(&["awk", "gawk", "mawk", "nawk"], "dEfilopW", "Fv", &[
        "--file", "--exec", "--include", "--load", "--dump-variables", "--pretty-print",
        "--profile",
    ]),
    // What looks at code changes it with these.
    risk(&["prettier"], "w", "", &[
        "--write", "--cache-location", "-config", "-plugin", "-plugin-search-dir",
    ]),
    risk(&["eslint", "stylelint", "biome", "oxlint", "ruff", "flake8", "pylint"],
        "cow", "Eefijnrs", &[
        "--fix", "--write", "--apply", "--add-noqa", "--init", "--output", "--output-file",
        "--cache-location", "--cache-file", "-config", "-config-path", "-config-basedir",
        "-append-config", "-rcfile", "-init-hook", "-load-plugins", "-plugin", "-rulesdir",
        "-resolve-plugins-relative-to", "-parser/", "-custom-syntax", "-custom-formatter",
        "-f/", "-format/", "-formatter/",
    ]),
    risk(&["clippy"], "", "", &["--fix"]),
    // `--noEmit false` takes back what the rule says.
    risk(&["tsc", "vue-tsc"], "", "", &[
        "-outdir", "-outfile", "-out", "-declarationdir", "-tsbuildinfofile", "-generatetrace",
        "-generatecpuprofile", "-init", "false", "null", "@",
    ]),
    risk(&["go"], "C", "", &[
        "--c", "-vettool", "-toolexec", "-exec", "-fix", "-w", "-overlay", "-modfile", "-extld",
    ]),
    risk(&["gofmt", "goimports", "gofumpt"], "", "", &["-w", "-cpuprofile"]),
    // Its settings can name a program for signing in, and another server gets the token.
    risk(&["kubectl"], "s", "cfLlnopv", &[
        "-kubeconfig", "-cache-dir", "-profile", "-profile-output", "-server", "-context",
        "-cluster", "-user", "-username", "-password", "-token", "-insecure-skip-tls-verify",
        "-certificate-authority", "-client-certificate", "-client-key", "-tls-server-name",
    ]),
    risk(&["pip", "pip3"], "", "", &["--log", "--local-log", "--python"]),
    // From here on they run the code of the project.
    risk(&["cargo"], "CZ", "Fjp", &[
        "-config", "-manifest-path", "-lockfile-path", "-target-dir", "-artifact-dir", "-out-dir",
    ]),
    risk(&["npm", "npx", "pnpm", "pnpx", "yarn"], "C", "", &[
        "--prefix", "--script-shell", "--userconfig", "--globalconfig", "--node-options",
        "--node-gyp", "--shell", "-config", "-dir", "-cwd", "-use-yarnrc",
    ]),
    risk(&["bun", "bunx"], "cr", "t", &[
        "-config", "-cwd", "-preload", "-require", "-import", "-env-file",
    ]),
    risk(&["pytest", "py.test"], "co", "kmnprW", &[
        "-config-file", "-rootdir", "-confcutdir", "-override-ini", "-basetemp", "-cov-config",
    ]),
    risk(&["make", "gmake"], "CEfI", "jlOoW", &[
        "--file", "--makefile", "--directory", "--include-dir", "--eval",
    ]),
    risk(&["jest"], "c", "tw", &[
        "-config", "-rootdir", "-roots", "-projects", "-preset", "-filter", "-setupfiles",
        "-setupfilesafterenv", "-globalsetup", "-globalteardown", "-testrunner", "-runner",
        "-testsequencer", "-testresultsprocessor", "-resolver", "-transform", "-modulepaths",
        "-modulenamemapper", "-snapshotserializers", "-prettierpath", "-env/",
        "-testenvironment/", "-reporters/",
    ]),
    risk(&["vitest"], "cr", "tw", &[
        "-config", "-root", "-dir", "-workspace", "-globalsetup", "-setupfiles", "-runner",
        "-execargv", "-pooloptions/", "-pool/", "-environment/", "-reporter/",
    ]),
    risk(&["gradle", "gradlew"], "bcgIp", "DPTx", &[
        "--project-dir", "--build-file", "--settings-file", "--init-script",
        "--gradle-user-home", "--include-build", "-dorg.gradle.java.home",
        "-dorg.gradle.jvmargs",
    ]),
    risk(&["mvn", "mvnw"], "", "", &[
        "-f", "-file", "-s", "-settings", "-gs", "-global-settings", "-t", "-toolchains", "-gt",
        "-global-toolchains", "-l", "-log-file", "-djvm", "-dargline", "-dexec.executable",
        "-dmaven.ext.class.path", "-dmaven.repo.local",
    ]),
    risk(&["dotnet"], "", "", &[
        "-s", "-settings", "-a", "-test-adapter-path", "-configfile", "-project", "-diag",
        "-additionalprobingpath", "-depsfile", "-runtimeconfig", "-p/", "-property/", "@",
    ]),
    risk(&["swift"], "C", "", &[
        "-package-path", "-chdir", "-scratch-path", "-build-path", "-config-path", "-cache-path",
        "-security-path", "-pkg-config-path", "-toolchain", "-sdk", "-destination", "-swift-sdk",
        "-swift-sdks-path", "-xswiftc", "-xcc", "-xcxx", "-xlinker", "-disable-sandbox",
    ]),
];
/// So many files may stand behind these. One more is written, or changes the computer.
pub(super) const FILES: [(&str, usize); 5] = [
    ("uniq", 1),
    ("xxd", 1),
    ("json.tool", 1),
    ("ifconfig", 1),
    ("hostname", 0),
];
/// With these `gh api` sends something. Without them it only reads.
pub(super) const API: Risk = risk(
    &["api"],
    "fFX",
    "Hpqt",
    &["--field", "--raw-field", "--method", "--input"],
);
/// For all that Git is told to do but `PLAIN`.
#[rustfmt::skip]
pub(super) const GIT: Risk = risk(&["git"], "", "", &[
    "--output", "--output-directory", "--ext-diff", "--textconv", "--upload-pack",
    "--receive-pack", "--exec",
]);
#[rustfmt::skip]
pub(super) const TASKS: [Risk; 8] = [
    risk(&["grep"], "O", "ABCefm", &["--open-files-in-pager"]),
    risk(&["clone", "init"], "cu", "bjo", &["--config", "--template"]),
    risk(&["rebase"], "x", "CsX", &[]),
    risk(&["difftool"], "x", "t", &["--extcmd"]),
    risk(&["archive"], "o", "", &[]),
    risk(&["format-patch"], "o", "v", &[]),
    risk(&["submodule"], "", "", &["foreach"]),
    risk(&["bisect"], "", "", &["run"]),
];
/// What a rule for all of Git means besides `PLAIN`. Anything else can be a name that stands in
/// its settings, or starts a program that they name.
#[rustfmt::skip]
pub(super) const KNOWN: &[&str] = &[
    "am", "apply", "archive", "bisect", "blame", "bundle", "cat-file", "check-ignore",
    "cherry", "cherry-pick", "clean", "clone", "count-objects", "describe", "diff", "diff-tree",
    "fetch", "for-each-ref", "format-patch", "fsck", "gc", "grep", "help", "init", "log",
    "ls-files", "ls-remote", "ls-tree", "merge", "merge-base", "name-rev", "notes", "prune",
    "pull", "push", "range-diff", "rebase", "reflog", "remote", "reset", "rev-list", "rev-parse",
    "revert", "shortlog", "show", "show-branch", "show-ref", "sparse-checkout", "stage", "stash",
    "submodule", "symbolic-ref", "tag", "update-index", "update-ref", "var", "verify-commit",
    "version", "whatchanged", "worktree",
];
/// `git config` with one of these only reads.
#[rustfmt::skip]
pub(super) const READS: &[&str] = &[
    "--get", "--get-all", "--get-regexp", "--list", "-l", "get", "list",
];
/// Git knows no option for these that writes a file of its own or starts a program. So the
/// message of a commit can say what it wants.
pub(super) const PLAIN: [&str; 9] = [
    "add", "branch", "checkout", "commit", "mv", "restore", "rm", "status", "switch",
];
/// Options of Git itself that lead to no other repository, setting or program.
pub(super) const HARMLESS: [&str; 5] = [
    "--no-pager",
    "-P",
    "--no-optional-locks",
    "--literal-pathspecs",
    "--version",
];

/// Whole options, and not the beginning of `--textconv`, `--cache-file` and `--node-options`.
const WHOLE: [&str; 4] = ["", "text", "cache", "no"];
/// These begin like a risky one and only look.
const LOOKS: [&str; 6] = [
    "pre-glob",
    "fix-dry-run",
    "output-format",
    "output-indicator-new",
    "output-indicator-old",
    "output-indicator-context",
];

impl Risk {
    /// Whether this word makes the program do more. The next one can be its value.
    pub fn has(&self, word: &str, next: &str) -> bool {
        let ends: &[char] = &['=', ':', '/'];
        let option = word.starts_with('-');
        let at = word.find(ends).filter(|_| option).unwrap_or(word.len());
        let (name, value) = word.split_at(at);
        let value = if value.is_empty() { next } else { &value[1..] };
        // `-T` of Maven is another option than `-t`.
        let name = match name.len() {
            2 => name.to_owned(),
            _ => name.to_lowercase(),
        };
        let named = |risky: &&str| match (risky.strip_prefix("--"), name.strip_prefix("--")) {
            (Some(risky), Some(name)) => {
                let longer = || {
                    name.strip_prefix(risky)
                        .is_some_and(|more| more.starts_with('-'))
                };
                !WHOLE.contains(&name) && risky.starts_with(name)
                    || longer() && !LOOKS.contains(&name)
            }
            (None, _) if *risky == "@" => word.starts_with('@'),
            (None, _) => whole(risky, &name, value),
            _ => false,
        };
        // An option for another program stands in the value: `-ldflags=-extld=x`.
        let inner = word.split_once('=').map(|(_, inner)| inner);
        let inner = inner.filter(|inner| option && inner.starts_with('-'));
        self.words.iter().any(named)
            || self.lettered(word)
            || inner.is_some_and(|inner| self.has(inner, next))
    }
    /// Other signs than letters can be options too, as `~` is for `less`.
    fn lettered(&self, word: &str) -> bool {
        let all = word.split('=').next().unwrap_or_default();
        let all = all.strip_prefix('-').filter(|all| !all.starts_with('-'));
        let mut all = all.unwrap_or_default().chars();
        all.by_ref()
            .take_while(|c| !self.valued.contains(*c))
            .any(|c| self.letters.contains(c))
    }
}
/// `--root-dir` and `--rootDir` are the same, and `--config.x` sets one part of `--config`.
fn whole(risky: &str, name: &str, value: &str) -> bool {
    let (risky, path) = match risky.strip_suffix('/') {
        Some(risky) => (risky, true),
        None => (risky, false),
    };
    let bare = |name: &str| name.trim_start_matches('-').replace('-', "");
    let same = match (risky.strip_prefix('-'), name.strip_prefix('-')) {
        (Some(_), Some(_)) => {
            let (risky, name) = (bare(risky), bare(name));
            let part = || {
                name.strip_prefix(&risky)
                    .is_some_and(|more| more.starts_with('.'))
            };
            name == risky || part()
        }
        _ => risky == name,
    };
    same && (!path || value.contains(['/', ':']))
}
