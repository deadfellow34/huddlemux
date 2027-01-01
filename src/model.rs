use crate::accounts::Account;
use crate::connection::{Connection, Profile, Source};
use crate::{json::Value, quota::Quota};
use std::{fmt, ops::AddAssign, path::PathBuf};

#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Ord, PartialOrd)]
pub enum Provider {
    Codex,
    Claude,
    Acp(Profile),
}
impl Provider {
    pub const ALL: [Self; 2] = [Self::Codex, Self::Claude];
    pub fn parse(s: &str) -> Result<Self, String> {
        match s {
            "openai" | "codex" => Ok(Self::Codex),
            "anthropic" | "claude" => Ok(Self::Claude),
            "antigravity" => Ok(Self::Acp(Profile::Antigravity)),
            _ => Connection::providers()
                .find(|p| p.bin() == s)
                .ok_or_else(|| {
                    "Asistan olarak codex, claude, agy, opencode veya copilot seç.".into()
                }),
        }
    }
    pub fn bin(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Acp(p) => p.bin(),
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Codex => "OPENAI_API_KEY",
            Self::Claude => "ANTHROPIC_API_KEY",
            Self::Acp(_) => "",
        }
    }
    pub fn api_name(self) -> &'static str {
        match self {
            Self::Codex => "OpenAI",
            Self::Claude => "Anthropic",
            Self::Acp(_) => "",
        }
    }
}
impl fmt::Display for Provider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude",
            Self::Acp(p) => p.label(),
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tokens {
    pub input: u64, // normalized to include cache reads and writes
    pub output: u64,
    pub read: u64,
    pub write: u64,
    pub total: u64,
    /// The part of `write` that is kept for an hour, which costs more than five minutes.
    pub hour: u64,
}
impl Tokens {
    pub fn read(v: &Value<'_>, provider: Provider) -> Option<Self> {
        let mut input = v["input_tokens"].number::<u64>();
        let output = v["output_tokens"].number::<u64>();
        let total = v["total_tokens"].number::<u64>();
        let (read, write) = match provider {
            Provider::Acp(_) => return None,
            Provider::Codex => (
                v["cached_input_tokens"].number::<u64>(),
                v["cache_write_input_tokens"].number::<u64>(),
            ),
            Provider::Claude => (
                v["cache_read_input_tokens"].number(),
                v["cache_creation_input_tokens"].number(),
            ),
        };
        input.or(output).or(total).or(read).or(write)?;
        let (read, write) = (read.unwrap_or(0), write.unwrap_or(0));
        let hour = &v["cache_creation"]["ephemeral_1h_input_tokens"];
        let hour = hour
            .number::<u64>()
            .filter(|_| provider == Provider::Claude);
        if provider == Provider::Claude {
            input = Some(
                input
                    .unwrap_or(0)
                    .saturating_add(read)
                    .saturating_add(write),
            );
        }
        let input = input.unwrap_or(0);
        let output = output.unwrap_or(0);
        Some(Self {
            input,
            output,
            read,
            write,
            total: total.unwrap_or_else(|| input.saturating_add(output)),
            hour: hour.unwrap_or(0).min(write),
        })
    }
    pub fn delta(self, prev: Self) -> Self {
        Self {
            input: self.input.saturating_sub(prev.input),
            output: self.output.saturating_sub(prev.output),
            read: self.read.saturating_sub(prev.read),
            write: self.write.saturating_sub(prev.write),
            total: self.total.saturating_sub(prev.total),
            hour: self.hour.saturating_sub(prev.hour),
        }
    }
}
impl AddAssign for Tokens {
    fn add_assign(&mut self, o: Self) {
        self.input = self.input.saturating_add(o.input);
        self.output = self.output.saturating_add(o.output);
        self.read = self.read.saturating_add(o.read);
        self.write = self.write.saturating_add(o.write);
        self.total = self.total.saturating_add(o.total);
        self.hour = self.hour.saturating_add(o.hour);
    }
}

pub struct Call {
    pub at: i64,
    pub model: String,
    pub key: Option<u64>,
    pub tokens: Tokens,
}
pub struct Log {
    pub source: Source,
    pub connection: Connection,
    pub account: Account,
    /// The same chat went on in another account since.
    pub older: bool,
    pub id: String,
    pub parent: Option<String>,
    pub title: String,
    /// The first words of the user, where the title is only a short form of them.
    pub first: String,
    pub cwd: PathBuf,
    pub model: String,
    pub last: i64,
    pub calls: Vec<Call>,
    /// A quick look was enough, and only the last call is there.
    pub partial: bool,
    pub quota: Option<Quota>,
    pub skipped: usize,
    /// It was opened, and nothing was ever said in it.
    pub silent: bool,
    /// A program began it over the SDK: a script, or a window such as that of Huddlemux.
    pub program: bool,
    pub positions: [u64; 4],
}
impl Log {
    pub fn empty(provider: Provider) -> Self {
        Self {
            connection: match provider {
                Provider::Codex => Connection::Codex,
                Provider::Claude => Connection::Claude,
                Provider::Acp(p) => Connection::LocalAcp(p),
            },
            account: Account::default(),
            older: false,
            source: Source::File(PathBuf::new()),
            id: String::new(),
            parent: None,
            title: String::new(),
            first: String::new(),
            cwd: PathBuf::new(),
            model: String::new(),
            last: 0,
            calls: Vec::new(),
            partial: false,
            quota: None,
            skipped: 0,
            silent: false,
            program: false,
            positions: [0; 4],
        }
    }
    pub fn label(&self) -> &'static str {
        match (self.connection.provider(), self.connection.api()) {
            (Provider::Acp(p), _) => p.bin(),
            (Provider::Codex, false) => "Codex",
            (Provider::Claude, false) => "Claude",
            (Provider::Codex, true) => "OAI API",
            (Provider::Claude, true) => "Ant API",
        }
    }
    pub fn project(&self) -> &str {
        self.cwd.file_name().and_then(|v| v.to_str()).unwrap_or("—")
    }
}

/// Untrusted log data must never control the user's terminal.
pub fn clean(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn title(s: &str) -> String {
    let s = crate::handoff::new_message(s);
    let s = crate::handoff::own(s);
    clean(&s.chars().take(240).collect::<String>())
}
pub fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && !id.starts_with('-')
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

pub fn safe(text: &str) -> String {
    text.chars()
        .filter(|c| {
            *c == '\n'
                || *c == '\t'
                || (!c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        })
        .collect()
}
pub fn home() -> Option<std::ffi::OsString> {
    std::env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
}
