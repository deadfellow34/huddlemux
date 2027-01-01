//! A request of an assistant on a page in a browser: all that the page shows of it, for how
//! long an answer to it counts, and what an answer may be. Both shares use this, that of the
//! window and that of the terminal.
//!
//! What is shown is one text. The page answers with the hash of the text that it has drawn, so
//! nobody can agree to something else than what was read. The name of a request belongs to one
//! device and is good for some minutes. A yes that is remembered cannot be given here.
use super::{bridge::ask, random_code};
use crate::{
    digest::{hex, sha256},
    json::{self, Value, quote},
    model::safe,
    stream::{Answer, Ask},
};
use std::time::{Duration, Instant, SystemTime};

/// So long an answer counts after its request was shown. The page gets a new name for a
/// request that still waits then.
pub const GOOD: Duration = Duration::from_secs(5 * 60);
/// What fits on a phone without a word about its length.
const LETTERS: usize = 280;
const LINES: usize = 6;

/// Where a request comes from, as the user knows the places.
#[derive(Clone, Copy, Debug, Default)]
pub struct Place<'a> {
    pub computer: &'a str,
    pub chat: &'a str,
    /// The folder of the chat. A request can name another one itself.
    pub folder: &'a str,
    /// The assistant reads words beside a no.
    pub words: bool,
    /// Whether it takes effect outside of the folder. None: nobody could look.
    pub outside: Option<bool>,
}
/// Why an answer does not count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It is for another request, for an older state of this one, or it comes too late.
    Stale,
    /// It is no answer to such a request.
    Wrong,
}
/// One request as the pages of a share show it.
pub struct Offer {
    secret: String,
    at: Instant,
    /// `Instant` stands still while a Mac or a Linux computer sleeps. The clock on the wall
    /// does not.
    wall: SystemTime,
    body: String,
    digest: String,
    careful: bool,
}
impl Offer {
    pub fn new(ask: &Ask, place: &Place<'_>) -> Result<Self, String> {
        let body = body(ask, place);
        Ok(Self {
            secret: random_code()?,
            at: Instant::now(),
            wall: SystemTime::now(),
            digest: hex(&sha256(body.as_bytes())),
            careful: careful(ask).is_some(),
            body,
        })
    }
    /// All that is shown, as one text in JSON.
    pub fn body(&self) -> &str {
        &self.body
    }
    /// Its name for one device. No other device can use it, and nobody can guess it.
    pub fn name(&self, device: &str) -> String {
        let told = format!("{}\n{device}\n{}", self.secret, self.digest);
        hex(&sha256(told.as_bytes())[..16])
    }
    pub fn fresh(&self) -> bool {
        self.at.elapsed() < GOOD && self.wall.elapsed().is_ok_and(|past| past < GOOD)
    }
    #[cfg(any(test, feature = "test-clock"))]
    #[doc(hidden)]
    pub fn age(&mut self, by: Duration) {
        if let Some(earlier) = self.at.checked_sub(by) {
            self.at = earlier;
        } else {
            // A fresh boot may not have five minutes of monotonic history.
            self.wall = self.wall.checked_sub(by).unwrap_or(SystemTime::UNIX_EPOCH);
        }
    }
    /// The answer a device gave under `name`. `ask` is what waits now.
    pub fn answer(
        &self,
        ask: &Ask,
        device: &str,
        name: &str,
        data: &[u8],
    ) -> Result<Answer, Refusal> {
        let v = json::parse(data).ok_or(Refusal::Wrong)?;
        if !self.fresh() || name != self.name(device) || v["digest"].text() != self.digest {
            return Err(Refusal::Stale);
        }
        let answer = given(&v).ok_or(Refusal::Wrong)?;
        let no = matches!(answer, Answer::Deny | Answer::DenyWith(_));
        // The page shows such a request to its end first and asks once more. Nobody can prove
        // here that it was read: this only keeps a page from forgetting to ask.
        let unread = self.careful && !v["read"].yes();
        if !no && (unread || !answerable(ask) || ask.settle(answer.clone()) != answer) {
            return Err(Refusal::Wrong);
        }
        Ok(answer)
    }
}
/// Yes, no, or the answers to questions, and never two of them at once.
fn given(v: &Value<'_>) -> Option<Answer> {
    match (&v["allow"], &v["answers"]) {
        (Value::Bool(true), Value::Null) => Some(Answer::Allow),
        (Value::Bool(false), Value::Null) => Some(match safe(v["note"].text()).trim() {
            "" => Answer::Deny,
            note => Answer::DenyWith(note.into()),
        }),
        (Value::Null, Value::Array(rows)) => {
            let word = |w: &Value<'_>| match w {
                Value::String(w) => Some(safe(w)),
                _ => None,
            };
            let row = |row: &Value<'_>| match row {
                Value::Array(row) => row.iter().map(word).collect::<Option<Vec<_>>>(),
                _ => None,
            };
            Some(Answer::Choices(
                rows.iter().map(row).collect::<Option<_>>()?,
            ))
        }
        _ => None,
    }
}
/// What must not be readable on a screen is not typed on a page either.
fn answerable(ask: &Ask) -> bool {
    ask.questions.iter().all(|q| !q.secret)
}
fn body(ask: &Ask, place: &Place<'_>) -> String {
    let once = Ask {
        session: None,
        lasting: false,
        ..ask.clone()
    };
    format!(
        r#"{{{},"known":{},"computer":{},"chat":{},"folder":{},"outside":{},"words":{},"local":{},"careful":{}}}"#,
        ask::write(&once),
        ask.known(),
        quote(place.computer),
        quote(place.chat),
        quote(place.folder),
        place.outside.map_or("null".into(), |yes| yes.to_string()),
        place.words && ask.questions.is_empty(),
        !answerable(ask),
        careful(ask).map_or("null".into(), quote),
    )
}

/// Programs and words that delete, overwrite, publish, reach other computers or take more
/// rights. This only slows the user down where it is worth it: what is not in the list is not
/// safe for that reason.
const HEAVY: &[&str] = &[
    "rm",
    "rmdir",
    "rd",
    "del",
    "erase",
    "unlink",
    "shred",
    "remove-item",
    "ri",
    "format",
    "mkfs",
    "dd",
    "fdisk",
    "diskpart",
    "diskutil",
    "truncate",
    "shutdown",
    "reboot",
    "sudo",
    "su",
    "doas",
    "runas",
    "chmod",
    "chown",
    "icacls",
    "takeown",
    "kill",
    "pkill",
    "killall",
    "taskkill",
    "stop-process",
    "reg",
    "launchctl",
    "systemctl",
    "crontab",
    "schtasks",
    "eval",
    "iex",
    "invoke-expression",
    "base64",
    "curl",
    "wget",
    "iwr",
    "invoke-webrequest",
    "ssh",
    "scp",
    "rsync",
    "nc",
    "push",
    "publish",
    "deploy",
    "drop",
    "prune",
    "clean",
    "reset",
    "uninstall",
    "--force",
    "--hard",
    "--delete",
    "--no-verify",
    "-delete",
    "-encodedcommand",
];
fn heavy(text: &str) -> bool {
    let apart = |c: char| c.is_whitespace() || ";|&()<>`$\"'{}[],=\\/".contains(c);
    let mut words = text.split(apart).map(|word| {
        let word = word.to_lowercase();
        word.strip_suffix(".exe").map(str::to_owned).unwrap_or(word)
    });
    words.any(|word| HEAVY.contains(&word.as_str()) || word.starts_with("mkfs."))
}
/// Tools whose fields are names and texts of files, patterns and addresses. "clean" in one of
/// them deletes nothing. An assistant of ACP says itself what kind a step is, so what looks
/// like a command counts there as well.
const TAME: &[&str] = &[
    "Read",
    "Grep",
    "Glob",
    "WebFetch",
    "WebSearch",
    "Edit",
    "MultiEdit",
    "Write",
    "Dosya değişikliği",
    "read",
    "search",
    "fetch",
    "edit",
    "move",
];
const COMMANDS: &[&str] = &[
    "command", "commands", "cmd", "script", "args", "argv", "code",
];
/// Looks at the words as they are meant, not as they stand in JSON. `all`: every text counts,
/// else only that of a command.
fn heavy_in(v: &Value<'_>, all: bool) -> bool {
    match v {
        Value::String(text) => all && heavy(text),
        Value::Array(list) => list.iter().any(|v| heavy_in(v, all)),
        Value::Object(fields) => fields.iter().any(|(name, v)| {
            let runs = COMMANDS.contains(&name.to_lowercase().as_str());
            heavy_in(v, all || runs)
        }),
        _ => false,
    }
}
/// Why a yes needs a second look: the whole text was scrolled through, and it was asked again.
pub fn careful(ask: &Ask) -> Option<&'static str> {
    if !ask.questions.is_empty() {
        return None;
    }
    if ask.permission() {
        if !ask.known() {
            return Some("Huddlemux bu aracı tanımıyor. Ne yapacağını okuyup anladıysan izin ver.");
        }
        let tame = TAME.contains(&ask.action.as_str());
        let harms = match json::parse(ask.detail.as_bytes()) {
            Some(v) => heavy_in(&v, !tame),
            None => !tame && heavy(&ask.detail),
        };
        if ask.action == "delete" || harms {
            return Some(
                "Bu iş silebilir, yayımlayabilir ya da başka bilgisayara ulaşabilir. Sonuna kadar oku.",
            );
        }
    }
    // Quotes and names of fields count as well: they are few.
    let long = ask.detail.chars().count() > LETTERS
        || ask.detail.matches("\\n").count() + ask.detail.lines().count() > LINES;
    long.then_some("Uzun bir istek. Sonuna kadar oku.")
}

#[cfg(test)]
mod tests;
