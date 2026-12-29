//! A commit message by the user's own assistant, only when asked.
//!
//! What a commit of the chosen files would change goes to Codex or Claude, through the
//! subscription the user is signed in to, and comes back as a text that the user still edits.
//! Nothing in the repository is touched, and the assistant can neither run a command nor change
//! a file. What a review by another provider may not see is not sent here either.
use super::{
    Path, PathBuf, Result,
    run::{self, Limit},
    status::{Kind, Status},
    write::Part,
};
use crate::{
    accounts::{self, Account, Shelf},
    catalog::{self, Catalog},
    chat::Chat,
    discovery,
    index::Index,
    model::Provider,
    system,
};
use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

mod answer;
mod branch;
mod cut;
mod material;
mod program;
mod prompt;
pub mod tidy;
use material::Material;
use program::{Host, prove};

/// For everything together: the look at the files, the proof of the sign-in and the answer.
const TIME: Duration = Duration::from_secs(120);
const STOPPED: &str = "Mesaj yazımı durduruldu.";
const LATE: &str =
    "Mesaj 2 dakikada hazır olmadı ve durduruldu. Biraz sonra tekrar dene ya da daha az dosya seç.";
const LATE_TEXT: &str =
    "Metin 2 dakikada hazır olmadı ve durduruldu. Biraz sonra tekrar dene ya da kendin yaz.";

/// A message for these files, from this assistant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub dir: PathBuf,
    /// Names from `status`, as for a commit.
    pub paths: Vec<String>,
    /// Those of which only some blocks go into the commit.
    pub parts: Vec<Part>,
    pub provider: Provider,
    /// Whose quota it takes.
    pub account: Account,
    /// See `model`. Without one the program takes its own.
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// One line of at most 72 characters, never empty.
    pub subject: String,
    /// Often empty.
    pub body: String,
    /// What the assistant did not get to see, in words for the user. Often empty.
    pub note: String,
    /// The state of the files it is about, see `stamp`.
    pub stamp: u64,
}
impl Suggestion {
    /// Both parts as they go into a commit.
    pub fn text(&self) -> String {
        if self.body.is_empty() {
            return self.subject.clone();
        }
        format!("{}\n\n{}", self.subject, self.body)
    }
}

/// Why there is no message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// What happened and what to do next.
    pub words: String,
    /// The assistant could not do it, but another one perhaps can. Otherwise the reason lies in
    /// the repository, or in the one who stopped it.
    pub assistant: bool,
}
impl From<String> for Failure {
    fn from(words: String) -> Self {
        Self {
            words,
            assistant: false,
        }
    }
}
fn unable(words: String) -> Failure {
    Failure {
        assistant: words != STOPPED,
        words,
    }
}

/// Blocks until the message is there, two minutes at most. Setting `cancel` ends it within
/// seconds, and so do all processes it started. No file is left behind either way.
pub fn suggest(
    request: &Request,
    cancel: &Arc<AtomicBool>,
) -> std::result::Result<Suggestion, Failure> {
    ask(request, cancel, &commit(request))
}
fn commit(request: &Request) -> impl Fn(&Patience<'_>) -> Result<Material> + '_ {
    |patience| material::collect(&request.dir, &request.paths, &request.parts, patience)
}
/// A title and a text for a pull request with everything that the branch changed since this
/// commit. The paths of the request do not matter.
pub fn introduce(
    request: &Request,
    since: &str,
    cancel: &Arc<AtomicBool>,
) -> std::result::Result<Suggestion, Failure> {
    let look = |patience: &Patience<'_>| branch::collect(&request.dir, since, patience);
    ask(request, cancel, &look).map_err(|failure| match &*failure.words {
        LATE => unable(LATE_TEXT.into()),
        _ => failure,
    })
}
type Look<'a> = &'a dyn Fn(&Patience<'_>) -> Result<Material>;
fn ask(
    request: &Request,
    cancel: &Arc<AtomicBool>,
    look: Look<'_>,
) -> std::result::Result<Suggestion, Failure> {
    let (provider, account) = (request.provider, request.account);
    if matches!(provider, Provider::Acp(_)) {
        let words = "Commit mesajını yalnızca Codex ve Claude yazabilir, çünkü diğer asistanların araçları kapatılamıyor.";
        return Err(unable(words.into()));
    }
    // Looked for from the project, so that a program that lies in it is not taken.
    let spec = discovery::resolve(provider, &request.dir).map_err(unable)?;
    let host = Host {
        provider,
        model: request.model.as_deref(),
        store: store(provider, account)?,
        room: system::own()?.join("commit-message"),
        start: &|room| {
            let mut cmd = spec.command(room)?;
            accounts::enter(&mut cmd, provider, account)?;
            Ok(cmd)
        },
        prove: &|room, patience| prove(&spec, (provider, account), room, patience),
    };
    write(look, &host, &Patience::new(cancel, TIME))
}
fn store(provider: Provider, account: Account) -> Result<String> {
    Ok(match provider {
        Provider::Codex => catalog::login_store(&signed(provider, account)?),
        _ => String::new(),
    })
}
/// The folder in which this account is signed in.
fn signed(provider: Provider, account: Account) -> Result<PathBuf> {
    match account.usual() {
        true => Ok(Index::new()?.home(provider).to_owned()),
        false => Shelf::here()?.checked(provider, account),
    }
}
fn write(
    look: Look<'_>,
    host: &Host<'_>,
    patience: &Patience<'_>,
) -> std::result::Result<Suggestion, Failure> {
    let material = run::bound(patience.until, patience.cancel, || look(patience));
    // Git only knows that it was stopped, and not why.
    let material = material.map_err(|e| patience.check().err().unwrap_or(e))?;
    let (question, mark) = prompt::write(&material);
    let message = host
        .ask(
            (question, &mark),
            program::SCHEMA,
            &answer::message,
            patience,
        )
        .map_err(unable)?;
    Ok(Suggestion {
        subject: message.subject,
        body: message.body,
        note: material.note,
        stamp: material.stamp,
    })
}

/// The model to ask for. A small one is enough here, but a model that the account does not
/// have only fails, so for Codex it has to be on the list that the account reported. It is
/// always asked with low effort.
pub fn model(catalog: &Catalog, chat: &Chat, provider: Provider) -> Option<String> {
    match provider {
        Provider::Claude => Some("haiku".into()),
        Provider::Codex => {
            let wishes = ["gpt-6-luna"].into_iter().chain(chat.model.as_deref());
            let known = |id: &&str| catalog.reported(id, "low");
            wishes.into_iter().find(known).map(Into::into)
        }
        Provider::Acp(_) => None,
    }
}

/// The last commit and these files as they are on disk, as one number. When it is another one
/// later, a message about them may no longer be right. Reads no content.
pub fn stamp(status: &Status, paths: &[String]) -> u64 {
    let wanted = paths.iter().map(String::as_str).collect::<HashSet<_>>();
    let mut hash = DefaultHasher::new();
    status.oid.hash(&mut hash);
    let mut changes: Vec<_> = status.changes.iter().collect();
    changes.retain(|c| wanted.contains(&*c.path));
    // In whatever order somebody shows them.
    changes.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    for c in changes {
        // Staging a new file changes nothing in the commit.
        let kind = match c.kind {
            Kind::Untracked => Kind::Added,
            kind => kind,
        };
        (&c.path, &c.from, kind).hash(&mut hash);
        let Ok(meta) = status.root.join(&c.path).symlink_metadata() else {
            continue;
        };
        (meta.len(), meta.modified().ok()).hash(&mut hash);
        #[cfg(unix)]
        std::os::unix::fs::PermissionsExt::mode(&meta.permissions()).hash(&mut hash);
    }
    hash.finish()
}

/// How long it may still take, and whether anybody waits for it.
struct Patience<'a> {
    cancel: &'a Arc<AtomicBool>,
    until: Instant,
}
impl<'a> Patience<'a> {
    fn new(cancel: &'a Arc<AtomicBool>, time: Duration) -> Self {
        Self {
            cancel,
            until: Instant::now() + time,
        }
    }
    /// An error is the reason to stop now.
    fn check(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        if Instant::now() >= self.until {
            return Err(LATE.into());
        }
        Ok(())
    }
    fn limit(&self) -> Limit<'a> {
        Limit {
            time: self.until.saturating_duration_since(Instant::now()),
            cancel: self.cancel,
            hooks: false,
        }
    }
}

#[cfg(test)]
mod tests;
