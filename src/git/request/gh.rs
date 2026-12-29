//! Runs GitHub's program. It is asked for data only, gets no terminal and never a shell.
use super::super::{
    run::{self, Limit},
    write::Temp,
};
use super::{Path, PathBuf, clean};
use crate::discovery;
use std::{
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    time::Duration,
};

const TIME: Duration = Duration::from_secs(60);
pub(super) const ODD: &str = "gh beklenmedik bir yanıt verdi. Güncelle, sonra tekrar dene.";
const NAME: &str = if cfg!(windows) { "gh.exe" } else { "gh" };

/// Why GitHub did not answer, in words for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub words: String,
    /// Nobody is signed in.
    pub login: bool,
    /// The sign-in does not reach this far.
    pub(super) refused: bool,
}
impl From<String> for Trouble {
    fn from(words: String) -> Self {
        Self {
            words,
            login: false,
            refused: false,
        }
    }
}
impl From<&str> for Trouble {
    fn from(words: &str) -> Self {
        words.to_owned().into()
    }
}
impl Trouble {
    /// The words of the program choose one of our own sentences. Others are shown as they are.
    fn heard(err: &str) -> Self {
        let small = err.to_lowercase();
        let says = |all: &[&str]| all.iter().any(|part| small.contains(part));
        let login = says(&[
            "gh auth login",
            "not logged in",
            "http 401",
            "bad credentials",
        ]);
        let refused = says(&["http 403", "resource not accessible", "insufficient scopes"]);
        let words = if login {
            "gh ile GitHub’a giriş yapılmamış. Terminalde gh auth login yaz, sonra tekrar dene."
        } else if says(&["already exists"]) {
            "Bu dal için zaten açık bir pull request var. Yenile."
        } else if says(&["no commits between"]) {
            "Bu dalda, hedef dalda olmayan bir commit yok."
        } else if says(&[
            "base ref must be a branch",
            "base sha can't be blank",
            "proposed for `base",
        ]) {
            "Hedef dal GitHub’da bulunamadı. Adını denetle."
        } else if says(&[
            "error connecting",
            "could not resolve host",
            "dial tcp",
            "no such host",
        ]) {
            "GitHub’a ulaşılamadı. İnternet bağlantını denetle, sonra tekrar dene."
        } else if says(&["could not resolve to a repository", "http 404"]) {
            "Depo GitHub’da bulunamadı ya da bu hesabın onu görme izni yok."
        } else if says(&["rate limit"]) {
            "GitHub şu an yeni istek almıyor. Biraz sonra tekrar dene."
        } else if refused {
            "GitHub hesabının bunun için izni yok."
        } else {
            let line = err.lines().map(|l| clean(&bare(l))).find(|l| !l.is_empty());
            let line = line.map(|l| l.chars().take(300).collect::<String>());
            return format!("GitHub isteği kabul etmedi. {}", line.unwrap_or_default())
                .trim_end()
                .to_owned()
                .into();
        };
        Self {
            words: words.into(),
            login,
            refused,
        }
    }
}

/// The program on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gh(PathBuf);
impl Gh {
    /// Looks at the places for programs, and never into the project: it could bring its own.
    pub fn find(project: &Path) -> Option<Self> {
        let dirs = discovery::dirs().into_iter().map(|(dir, _)| dir);
        #[cfg(windows)]
        let dirs = dirs.chain(
            ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
                .into_iter()
                .filter_map(std::env::var_os)
                .flat_map(|root| {
                    let root = PathBuf::from(root);
                    [root.join("GitHub CLI"), root.join("Programs/GitHub CLI")]
                }),
        );
        #[cfg(unix)]
        let dirs =
            dirs.chain(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
        let inside = |file: &Path| crate::editors::inside(file, project, None);
        let mut files = dirs
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(NAME));
        files.find(|file| file.is_file() && !inside(file)).map(Self)
    }
    /// Another program that answers like it.
    pub fn at(program: PathBuf) -> Self {
        Self(program)
    }
    fn command(&self, dir: &Path) -> Command {
        let mut cmd = Command::new(&self.0);
        // Not in the project: settings of a repository can name programs to run.
        crate::system::background(&mut cmd)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for name in [
            "GH_REPO",
            "GH_HOST",
            "GH_DEBUG",
            "DEBUG",
            "GH_FORCE_TTY",
            "GIT_DIR",
        ] {
            cmd.env_remove(name);
        }
        for (name, value) in [
            ("GH_PROMPT_DISABLED", "1"),
            ("GH_NO_UPDATE_NOTIFIER", "1"),
            ("GH_NO_EXTENSION_UPDATE_NOTIFIER", "1"),
            ("GH_SPINNER_DISABLED", "1"),
            ("GH_TELEMETRY", "false"),
            ("DO_NOT_TRACK", "1"),
            ("GH_PAGER", ""),
            ("NO_COLOR", "1"),
            ("CLICOLOR", "0"),
        ] {
            cmd.env(name, value);
        }
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        cmd
    }
    /// Without an input the program finds none and waits for nobody.
    pub(super) fn tell(
        &self,
        args: &[&str],
        input: Vec<u8>,
        cancel: &AtomicBool,
    ) -> std::result::Result<String, Trouble> {
        if !self.0.is_file() {
            return Err("gh artık yerinde değil. Yeniden kur, sonra tekrar dene.".into());
        }
        let room = Temp::new()?;
        let folder = room.file("bos");
        std::fs::create_dir(&folder).map_err(|e| format!("Geçici klasör açılamadı. {e}"))?;
        let limit = Limit {
            time: TIME,
            cancel,
            hooks: false,
        };
        let answer = run::gather_within(self.command(&folder).args(args), input, limit);
        let answer = answer.map_err(|why| match why.as_str() {
            run::LATE => "GitHub zamanında yanıt vermedi. Biraz sonra tekrar dene.".into(),
            "İptal edildi." => "GitHub’a sorma durduruldu.".into(),
            _ => "gh başlatılamadı. Yeniden kur, sonra tekrar dene.".to_owned(),
        })?;
        match answer.code {
            _ if answer.cut => Err(ODD.into()),
            Some(0) => Ok(String::from_utf8_lossy(&answer.out).into_owned()),
            _ => Err(Trouble::heard(&answer.err)),
        }
    }
    pub(super) fn ask(
        &self,
        args: &[&str],
        cancel: &AtomicBool,
    ) -> std::result::Result<String, Trouble> {
        self.tell(args, vec![], cancel)
    }
    pub(super) fn signed_in(
        &self,
        host: &str,
        cancel: &AtomicBool,
    ) -> std::result::Result<(), Trouble> {
        self.ask(&["auth", "status", "--hostname", host], cancel)
            .map(|_| ())
    }
}

/// `owner/name` as GitHub allows it, so that it cannot be taken for something else.
pub(super) fn plain(name: &str) -> bool {
    let part = |part: &str| {
        let fine = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.');
        !matches!(part, "" | "." | "..") && !part.starts_with('-') && part.bytes().all(fine)
    };
    name.split_once('/')
        .is_some_and(|(owner, name)| part(owner) && part(name))
}
/// The full id of a commit.
pub(super) fn id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}
/// Without the codes that colour a line in a terminal.
pub(super) fn bare(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some((before, after)) = rest.split_once("\u{1b}[") {
        out.push_str(before);
        let end = after.find(|c: char| c.is_ascii_alphabetic());
        rest = end.map_or("", |end| &after[end + 1..])
    }
    out.push_str(rest);
    out
}
