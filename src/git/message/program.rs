//! One run of `codex exec` or `claude --print`: a question goes in, an answer comes out, and
//! nothing else can happen.
use super::super::{
    run::{self, Chunk, End, Tail},
    write::Temp,
};
use super::answer::{self, Report, Take};
use super::{Path, PathBuf, Patience, Result};
use crate::{
    accounts::Account,
    chat::Chat,
    connection::Connection,
    discovery::LaunchSpec,
    failure::{Failure, Kind},
    foreign::AS_WRITTEN,
    hud::Hud,
    model::Provider,
    stream::Sink,
    subscription::{Pipe, signed_in},
    system,
};
use std::{
    fs,
    io::Read,
    process::{Command, Stdio},
};

/// No message needs more than this.
const OUTPUT: usize = 1024 * 1024;
pub(super) const SCHEMA: &str = r#"{"type":"object","properties":{"subject":{"type":"string"},"body":{"type":"string"}},"required":["subject","body"],"additionalProperties":false}"#;
/// Commands, the web and the user's own additions are off. The sandbox alone is not enough: it
/// keeps a command from writing, but not from reading every file of the user.
const CODEX: &[&str] = &[
    "exec",
    "--ephemeral",
    "--skip-git-repo-check",
    "--ignore-user-config",
    "--ignore-rules",
    "--no-subagents",
    "--sandbox",
    "read-only",
    "--color",
    "never",
    "-c",
    r#"model_reasoning_effort="low""#,
    "-c",
    r#"web_search="disabled""#,
    "-c",
    "features.shell_tool=false",
    "-c",
    "features.view_image=false",
    "-c",
    "features.apps=false",
    "-c",
    "features.plugins=false",
    "-c",
    "features.hooks=false",
];
const CLAUDE: &[&str] = &[
    "--print",
    "--output-format",
    "json",
    "--effort",
    "low",
    "--safe-mode",
    "--tools",
    "",
    "--disable-slash-commands",
    "--strict-mcp-config",
    "--permission-mode",
    "dontAsk",
    "--no-session-persistence",
    "--setting-sources",
    "user",
    "--settings",
    r#"{"disableAllHooks":true,"permissions":{"deny":["Read(//**)"]}}"#,
];

/// Why there is no message, as far as anybody can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Trouble {
    Login,
    Quota,
    Busy,
    Offline,
    /// The program does not know an option.
    Old,
    Unstarted,
    Endless,
    /// It answered, but not with a message.
    Unclear,
    /// Holds the exit code, unless a signal ended it.
    Closed(Option<i32>),
}
/// What the programs say about their troubles, in lower case. This only chooses one of our own
/// sentences. Their words can repeat what was sent and never reach the user.
const SIGNS: [(&str, Trouble); 18] = [
    ("unexpected argument", Trouble::Old),
    ("unknown option", Trouble::Old),
    ("unknown configuration field", Trouble::Old),
    ("not logged in", Trouble::Login),
    ("run /login", Trouble::Login),
    ("log in again", Trouble::Login),
    ("sign in again", Trouble::Login),
    ("unauthorized", Trouble::Login),
    ("usage limit", Trouble::Quota),
    ("hit your limit", Trouble::Quota),
    ("insufficient_quota", Trouble::Quota),
    ("rate limit", Trouble::Busy),
    ("too many requests", Trouble::Busy),
    ("overloaded", Trouble::Busy),
    // Behind the rate limit, which is reached too: "5-hour limit reached".
    ("limit reached", Trouble::Quota),
    ("error sending request", Trouble::Offline),
    ("connection error", Trouble::Offline),
    ("stream disconnected", Trouble::Offline),
];
impl Trouble {
    fn read(words: &str, code: Option<i32>) -> Self {
        let words = words.to_lowercase();
        let sign = SIGNS.iter().find(|(sign, _)| words.contains(sign));
        sign.map_or(Self::Closed(code), |(_, trouble)| *trouble)
    }
    fn of(failure: &Failure, words: &str, code: Option<i32>) -> Self {
        match failure.kind {
            Kind::Login => Self::Login,
            Kind::Quota => Self::Quota,
            Kind::Limit => Self::Busy,
            _ => Self::read(words, code),
        }
    }
    /// What happened and what to do next.
    pub fn words(self, p: Provider) -> String {
        match self {
            Self::Login if p == Provider::Codex => "Codex’te ChatGPT oturumu doğrulanamadı. Terminalde codex login çalıştır, sonra tekrar dene.".into(),
            Self::Login => "Claude aboneliği doğrulanamadı. Terminalde claude aç ve /login yaz, sonra tekrar dene.".into(),
            Self::Quota => format!("{p} kotan doldu. Yenilenince tekrar dene ya da mesajı kendin yaz."),
            Self::Busy => format!("{p} şu an yeni istek almıyor. Biraz sonra tekrar dene."),
            Self::Offline => format!("{p} sunucusuna ulaşılamadı. İnternet bağlantını kontrol et, sonra tekrar dene."),
            Self::Old => format!("{p} programı bu isteği tanımıyor. Programı güncelle, sonra tekrar dene."),
            Self::Unstarted => format!("{p} başlatılamadı. Bağlantılar sayfasında programı denetle, sonra tekrar dene."),
            Self::Endless => format!("{p} yazmayı bırakmadığı için durduruldu. Tekrar dene ya da mesajı kendin yaz."),
            Self::Unclear => format!("{p} kullanılabilir bir mesaj vermedi. Tekrar dene ya da mesajı kendin yaz."),
            Self::Closed(code) => {
                let code = code.filter(|n| *n != 0);
                let code = code.map_or_else(String::new, |n| format!(" (çıkış kodu {n})"));
                format!("{p} mesajı yazamadan kapandı{code}. Tekrar dene. Sürerse Bağlantılar sayfasında programı denetle.")
            }
        }
    }
}

/// The program of an assistant and the place it runs in.
pub(super) struct Host<'a> {
    pub provider: Provider,
    pub model: Option<&'a str>,
    /// Where Codex keeps its sign-in, when the user chose that.
    pub store: String,
    /// Always the same empty folder: no settings and no instructions of a project are near it,
    /// and Claude Code remembers every folder it ever ran in.
    pub room: PathBuf,
    /// The bare program, ready to run in that folder.
    pub start: &'a dyn Fn(&Path) -> Result<Command>,
    /// Makes sure that a subscription pays for it.
    pub prove: &'a dyn Fn(&Path, &Patience<'_>) -> Result<()>,
}
impl Host<'_> {
    /// `mark` stands around the material of the question. The answer is an object of this
    /// `shape`, and `read` takes out of it what is wanted.
    pub fn ask<T>(
        &self,
        (question, mark): (String, &str),
        shape: &str,
        read: Take<'_, T>,
        patience: &Patience<'_>,
    ) -> Result<T> {
        system::private(&self.room).map_err(|e| {
            format!("Huddlemux’un kendi klasörü açılamadı. Diskte yer olduğunu kontrol et. {e}")
        })?;
        patience.check()?;
        (self.prove)(&self.room, patience)?;
        patience.check()?;
        // Only Codex works with files. They go away with their folder, however this ends.
        let temp = match self.provider {
            Provider::Codex => Some(Temp::new()?),
            _ => None,
        };
        let mut cmd = (self.start)(&self.room)?;
        let file = self.arguments(&mut cmd, temp.as_ref(), shape)?;
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let (mut out, mut err) = (Vec::new(), Tail::default());
        let limit = patience.limit();
        let end = run::run(&mut cmd, question.into_bytes(), limit, &mut |chunk| {
            match chunk {
                Chunk::Out(bytes) => out.extend_from_slice(bytes),
                Chunk::Err(bytes) => err.push(bytes),
                Chunk::Tick => {}
            }
            out.len() <= OUTPUT
        });
        let trouble = match end {
            Err(_) => Trouble::Unstarted,
            Ok(End::Enough) => Trouble::Endless,
            Ok(End::Cancelled) => return Err(super::STOPPED.into()),
            Ok(End::Late) => return Err(super::LATE.into()),
            Ok(End::Done(code)) => {
                // Codex repeats the question there before it says anything of its own.
                let err = err.text();
                let err = err.rsplit(mark).next().unwrap_or_default();
                let out = String::from_utf8_lossy(&out);
                match self.answer(&out, file.as_deref(), err, code, read) {
                    Ok(message) => return Ok(message),
                    Err(trouble) => trouble,
                }
            }
        };
        Err(trouble.words(self.provider))
    }
    /// Returns the file that Codex writes its answer to.
    fn arguments(
        &self,
        cmd: &mut Command,
        temp: Option<&Temp>,
        shape: &str,
    ) -> Result<Option<PathBuf>> {
        let model = self.model.iter().flat_map(|m| ["--model", m]);
        let Some(temp) = temp else {
            // A patch can hold any name, also `@~/.ssh/config`. The rule against reading in the
            // settings above says it once more.
            cmd.args(CLAUDE).args(["--json-schema", shape]).args(model);
            cmd.env(AS_WRITTEN.0, AS_WRITTEN.1);
            return Ok(None);
        };
        let place = |name: &str, text: &str| -> Result<PathBuf> {
            let path = temp.file(name);
            let error = |e| format!("Geçici dosya yazılamadı. Diskte yer olduğunu kontrol et. {e}");
            fs::write(&path, text).map_err(error)?;
            // On macOS the folder for such files lies behind a link, and Codex opens none. The
            // resolved form of Windows is not understood everywhere.
            if cfg!(windows) {
                return Ok(path);
            }
            path.canonicalize().map_err(error)
        };
        cmd.args(CODEX).args(model);
        if !self.store.is_empty() {
            let store = format!("cli_auth_credentials_store=\"{}\"", self.store);
            cmd.args(["-c", &store]);
        }
        let file = place("answer.json", "")?;
        cmd.arg("--output-schema")
            .arg(place("schema.json", shape)?)
            .arg("--output-last-message")
            .arg(&file)
            .arg("-");
        Ok(Some(file))
    }
    fn answer<T>(
        &self,
        out: &str,
        file: Option<&Path>,
        err: &str,
        code: Option<i32>,
        read: Take<'_, T>,
    ) -> std::result::Result<T, Trouble> {
        let done = code == Some(0);
        if self.provider == Provider::Claude {
            match answer::report(out, read) {
                Some(Report::Written(message)) if done => return Ok(message),
                Some(Report::Failed(why, words)) => {
                    return Err(Trouble::of(&why, &format!("{words}\n{err}"), code));
                }
                _ => {}
            }
        }
        if !done {
            // Here Codex only repeats the words of the model, and those prove nothing.
            let out = if file.is_some() { "" } else { out };
            return Err(Trouble::read(&format!("{err}\n{out}"), code));
        }
        // In the file the answer stands alone, on the screen perhaps in company.
        let alone = file.and_then(|file| answer::find(&written(file), read));
        alone
            .or_else(|| answer::find(out, read))
            .ok_or(Trouble::Unclear)
    }
}
fn written(file: &Path) -> String {
    let mut bytes = Vec::new();
    // A missing file is an empty one: the answer can still be on the screen.
    if let Ok(file) = fs::File::open(file) {
        let _ = file.take(OUTPUT as u64).read_to_end(&mut bytes);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Lets the proof of a sign-in end as soon as nobody waits for it any more.
struct Waiting<'a> {
    hud: Hud,
    patience: &'a Patience<'a>,
}
impl Sink for Waiting<'_> {
    fn state(&mut self) -> &mut Hud {
        &mut self.hud
    }
    fn push(&mut self, _: &str) {}
    fn cancelled(&self) -> bool {
        self.patience.check().is_err()
    }
}
/// The same handshake as before a chat, in the folder of the run.
pub(super) fn prove(
    spec: &LaunchSpec,
    (provider, account): (Provider, Account),
    room: &Path,
    patience: &Patience<'_>,
) -> Result<()> {
    let connection = Connection::resolve(provider, Some(false))?;
    let mut chat = Chat::at(connection, room.into(), None)?;
    (chat.background, chat.account) = (true, account);
    let pipe = Pipe::start(spec.clone(), &chat, true, &[]);
    let pipe = pipe.map_err(|_| Trouble::Unstarted.words(provider))?;
    let mut waiting = Waiting {
        hud: Hud::new(&chat, &Default::default()),
        patience,
    };
    signed_in(pipe, &chat, Some(&mut waiting)).map_err(|_| {
        let over = patience.check().err();
        over.unwrap_or_else(|| Trouble::Login.words(provider))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_trouble_has_its_sentence_and_nothing_of_the_program() {
        for (words, code, want) in [
            (
                "ERROR: You've hit your usage limit. GIZLI",
                Some(1),
                Trouble::Quota,
            ),
            (
                "error: unexpected argument '--no-subagents' found",
                Some(2),
                Trouble::Old,
            ),
            ("Not logged in · Please run /login", Some(1), Trouble::Login),
            (
                "stream error: 401 Unauthorized GIZLI",
                Some(1),
                Trouble::Login,
            ),
            ("API Error: Connection error.", Some(1), Trouble::Offline),
            ("Weekly limit reached", Some(1), Trouble::Quota),
            ("Rate limit reached", Some(1), Trouble::Busy),
            ("GIZLI bir şey", Some(3), Trouble::Closed(Some(3))),
            ("", None, Trouble::Closed(None)),
        ] {
            let trouble = Trouble::read(words, code);
            assert_eq!(trouble, want, "{words}");
            for p in Provider::ALL {
                let text = trouble.words(p);
                assert!(text.starts_with(&p.to_string()) && !text.contains("GIZLI"));
            }
        }
        let text = Trouble::Closed(Some(3)).words(Provider::Codex);
        assert!(text.contains("(çıkış kodu 3)"), "{text}");
    }

    #[test]
    fn what_claude_code_reports_counts_before_its_words() {
        let failure = |kind| Failure::of(kind);
        let of = |kind, words| Trouble::of(&failure(kind), words, Some(1));
        assert_eq!(of(Kind::Quota, "Not logged in"), Trouble::Quota);
        assert_eq!(of(Kind::Limit, ""), Trouble::Busy);
        assert_eq!(of(Kind::Unknown, "Not logged in"), Trouble::Login);
    }
}
