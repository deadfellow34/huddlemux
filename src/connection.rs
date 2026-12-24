//! The only valid provider/transport combinations. Order doubles as legacy shortcuts.
use crate::model::Provider;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Profile {
    Antigravity,
    OpenCode,
    Copilot,
}
impl Profile {
    pub fn bin(self) -> &'static str {
        match self {
            Self::Antigravity => "agy",
            Self::OpenCode => "opencode",
            Self::Copilot => "copilot",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Antigravity => "Google Antigravity",
            Self::OpenCode => "OpenCode",
            Self::Copilot => "GitHub Copilot CLI",
        }
    }
    pub fn args(self) -> &'static [&'static str] {
        match self {
            Self::Copilot => &["--acp", "--stdio"],
            _ => &["acp"],
        }
    }
    pub fn login(self) -> &'static str {
        match self {
            Self::Antigravity => "Terminalde agy yazıp giriş yap.",
            Self::OpenCode => "Terminalde opencode auth login yaz.",
            Self::Copilot => "Terminalde copilot aç, /login yaz.",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Connection {
    Codex,
    Claude,
    OpenAI,
    Anthropic,
    LocalAcp(Profile),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Capabilities {
    pub stream: bool,
    pub cancel: bool,
    pub tools: bool,
    pub permission: bool,
    pub diff: bool,
    pub models: bool,
    pub effort: bool,
    pub mode: bool,
    pub list: bool,
    pub load: bool,
    pub resume: bool,
    pub usage: bool,
    pub quota: bool,
    pub context: bool,
    pub close: bool,
    /// Pictures can go with a message.
    pub pictures: bool,
}
impl Connection {
    pub const ALL: &'static [Self] = &[
        Self::Codex,
        Self::Claude,
        Self::OpenAI,
        Self::Anthropic,
        Self::LocalAcp(Profile::Antigravity),
        Self::LocalAcp(Profile::OpenCode),
        Self::LocalAcp(Profile::Copilot),
    ];
    pub fn providers() -> impl Iterator<Item = Provider> {
        Self::ALL.iter().filter(|c| !c.api()).map(|c| c.provider())
    }
    pub fn resolve(provider: Provider, api: Option<bool>) -> Result<Self, String> {
        Self::ALL
            .iter()
            .copied()
            .find(|c| {
                c.provider() == provider
                    && api.is_none_or(|a| if a { c.api() } else { c.subscription() })
            })
            .ok_or_else(|| format!("{provider} bu bağlantı türünü desteklemiyor."))
    }
    pub fn slash(verb: &str, name: &str) -> Result<Self, String> {
        let c = Self::resolve(
            Provider::parse(name)?,
            match verb {
                "/api" => Some(true),
                "/sub" => Some(false),
                _ => None,
            },
        )?;
        if verb == "/acp" && c.profile().is_none() {
            return Err("ACP için agy, opencode veya copilot seç.".into());
        }
        Ok(c)
    }
    pub fn provider(self) -> Provider {
        match self {
            Self::Codex | Self::OpenAI => Provider::Codex,
            Self::Claude | Self::Anthropic => Provider::Claude,
            Self::LocalAcp(p) => Provider::Acp(p),
        }
    }
    pub fn profile(self) -> Option<Profile> {
        if let Self::LocalAcp(p) = self {
            Some(p)
        } else {
            None
        }
    }
    pub fn api(self) -> bool {
        matches!(self, Self::OpenAI | Self::Anthropic)
    }
    pub fn subscription(self) -> bool {
        matches!(self, Self::Codex | Self::Claude)
    }
    pub fn kind(self) -> &'static str {
        if self.api() {
            "API"
        } else if self.subscription() {
            "Abonelik"
        } else {
            "Yerel ACP"
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Codex => "Codex · ChatGPT",
            Self::Claude => "Claude Code",
            Self::OpenAI => "OpenAI API",
            Self::Anthropic => "Anthropic API",
            Self::LocalAcp(p) => p.label(),
        }
    }
    pub fn command(self) -> String {
        format!(
            "/{} {}",
            if self.api() {
                "api"
            } else if self.subscription() {
                "sub"
            } else {
                "acp"
            },
            self.provider().bin()
        )
    }
    pub fn known(self) -> Capabilities {
        let sub = self.subscription();
        let local = self.profile().is_some();
        Capabilities {
            stream: true,
            cancel: true,
            tools: !self.api(),
            permission: !self.api(),
            diff: self == Self::Codex,
            models: !local,
            effort: !local,
            mode: false,
            list: !local,
            load: !local,
            resume: !local,
            usage: !local,
            quota: sub,
            context: !local,
            close: false,
            pictures: sub,
        }
    }
}
impl fmt::Display for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.label())
    }
}
#[derive(Debug, Clone)]
pub enum Source {
    File(std::path::PathBuf),
    Remote(String),
}
impl Source {
    pub fn path(&self) -> Option<&std::path::Path> {
        match self {
            Self::File(p) => Some(p),
            Self::Remote(_) => None,
        }
    }
}
