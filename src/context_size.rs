//! How much of a conversation an assistant keeps in mind, as the user picks it for a chat.
//! All sizes are what a chat can really use, the number that the assistant itself reports.
use crate::{catalog::Catalog, chat::Chat, connection::Connection};
use std::process::Command;

mod claude;
mod kept;
mod own;
mod read;
#[cfg(test)]
mod tests;

pub(crate) use claude::Settings;
pub use kept::Shelf;
pub use own::Own;
pub use read::Order;

/// Claude Code reads it at its start. It counts more than the settings of the user and
/// changes none of them.
pub(crate) const CLAUDE_WINDOW: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
/// Nobody offers more. A larger number is a slip of the hand or comes from a broken partner.
const END: u64 = 100_000_000;
const SMALLEST: u64 = 1_000;
/// Codex cannot work with less: its own instructions and tools need room as well.
const CODEX_LEAST: u64 = 32_000;
/// So much of its window Codex leaves to the conversation when a model does not say it.
const CODEX_SHARE: u64 = 95;
/// Sizes that are easy to name. A model gets those that fit between its limits.
const STEPS: [u64; 5] = [128_000, 200_000, 400_000, 600_000, 800_000];

pub const UNREAD: &str =
    "Bunu anlayamadım. Örneğin /context 800k, /context en büyük ya da /context otomatik yaz.";
pub const NO_LIMIT: &str =
    "Bu modelin en büyük boyutu henüz bilinmiyor. İstediğin sayıyı yaz, örneğin 400K.";
/// One sentence about the price, and no number that nobody has measured.
pub const PRICE: &str =
    "Bağlam büyüdükçe her mesaj kotandan daha çok harcar, çünkü bütün konuşma yeniden okunur.";
pub const CREW: &str = "Alt ajanlar da bu boyutla çalışır.";
pub const NEXT: &str = "Sıradaki mesajla geçerli olur.";

/// What the user picks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Size {
    /// The assistant takes what it takes by itself, and is told nothing.
    #[default]
    Auto,
    /// The most that the model can do, whichever model that is.
    Largest,
    Tokens(u64),
}
impl Size {
    /// What somebody has typed.
    pub fn read(words: &str) -> Option<Self> {
        read::size(words)
    }
    /// How it stands in a file and between two computers.
    pub fn word(self) -> String {
        match self {
            Self::Auto => "auto".into(),
            Self::Largest => "largest".into(),
            Self::Tokens(n) => n.to_string(),
        }
    }
    /// The way back from `word`. Nothing else is taken.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "auto" => Some(Self::Auto),
            "largest" => Some(Self::Largest),
            _ if word.bytes().all(|b| b.is_ascii_digit()) => word
                .parse()
                .ok()
                .filter(|n| (SMALLEST..=END).contains(n))
                .map(Self::Tokens),
            _ => None,
        }
    }
}

/// Why a chat gets another size than the one that was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bound {
    Most,
    Least,
}
impl Bound {
    pub fn words(self, tokens: u64) -> String {
        match self {
            Self::Most => format!("Bu modelin en büyüğü {}, o seçildi.", short(tokens)),
            Self::Least => format!("En küçüğü {}, o seçildi.", short(tokens)),
        }
    }
}

/// What is known of one model. `auto`: what the assistant takes by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub least: u64,
    pub auto: Option<u64>,
    pub most: Option<u64>,
    /// How much of a hundred parts that the program is told are left for the conversation.
    share: u64,
    /// When the program makes a summary, in parts of a hundred of what it is told, and what
    /// it keeps free besides.
    full: (u64, u64),
}
impl Limits {
    /// None: the size of this chat cannot be chosen. `seen` is the model that the assistant
    /// has named, for a chat that leaves the choice to it.
    pub fn of(cat: &Catalog, chat: &Chat, seen: Option<&str>) -> Option<Self> {
        match chat.connection {
            Connection::Codex => {
                let model = cat.taken(chat);
                let share = if model.share == 0 {
                    CODEX_SHARE
                } else {
                    model.share
                };
                Some(Self::codex(model.window, model.most, share))
            }
            Connection::Claude => {
                let picked = cat.taken(chat).id;
                let named = seen.filter(|_| picked == "otomatik").unwrap_or(&picked);
                let (auto, most) = cat.compact.limits(named);
                Some(Self::claude(auto, most))
            }
            _ => None,
        }
    }
    fn codex(auto: Option<u64>, most: Option<u64>, share: u64) -> Self {
        Self {
            least: most.map_or(CODEX_LEAST, |most| most.min(CODEX_LEAST)),
            auto,
            most,
            share: share.clamp(1, 100),
            full: (90, 0),
        }
    }
    fn claude(auto: u64, most: u64) -> Self {
        Self {
            least: claude::LEAST.min(most),
            auto: Some(auto),
            most: Some(most),
            share: 100,
            full: (100, claude::FREE),
        }
    }
    /// What the chat gets for a choice. None as the number: the assistant decides.
    pub fn fit(&self, size: Size) -> Result<(Option<u64>, Option<Bound>), &'static str> {
        match size {
            Size::Auto => Ok((None, None)),
            Size::Largest => self.most.map(|n| (Some(n), None)).ok_or(NO_LIMIT),
            Size::Tokens(n) if n < self.least => Ok((Some(self.least), Some(Bound::Least))),
            Size::Tokens(n) => Ok(match self.most.filter(|most| n > *most) {
                Some(most) => (Some(most), Some(Bound::Most)),
                None => (Some(n.min(END)), None),
            }),
        }
    }
    /// The number for the program itself. None: it is told nothing.
    pub fn program(&self, size: Size) -> Option<u64> {
        let tokens = self.fit(size).ok()?.0?;
        Some(tokens.saturating_mul(100).div_ceil(self.share))
    }
    /// With so much in it a chat of this size is summarised before the next answer.
    pub fn compacts_at(&self, tokens: u64) -> u64 {
        let (part, free) = self.full;
        let told = tokens.saturating_mul(part) / self.share;
        told.saturating_sub(free)
    }
    /// How large a chat is with this choice, as far as that is known.
    pub fn tokens(&self, size: Size) -> Option<u64> {
        match size {
            Size::Auto => self.auto,
            _ => self.fit(size).ok()?.0,
        }
    }
    /// What is worth offering for this model: by itself, a few round sizes, and the most.
    pub fn choices(&self) -> Vec<Size> {
        let near = |a: u64, b: Option<u64>| b.is_some_and(|b| a.abs_diff(b) * 100 < b * 8);
        let end = self.most.or(self.auto).unwrap_or(STEPS[2] + 1);
        let fits =
            |n: &u64| *n >= self.least && *n < end && !near(*n, self.auto) && !near(*n, self.most);
        let mut steps: Vec<u64> = STEPS.into_iter().filter(fits).collect();
        if steps.len() > 3 && steps[0] == STEPS[0] {
            steps.remove(0);
        }
        let most = self.most.filter(|most| !near(*most, self.auto));
        std::iter::once(Size::Auto)
            .chain(steps.into_iter().map(Size::Tokens))
            .chain(most.map(|_| Size::Largest))
            .collect()
    }
    /// The name of a choice with the number it stands for: "Otomatik · 258K".
    pub fn title(&self, size: Size) -> String {
        let known = self.tokens(size).map(short);
        match (size, known) {
            (Size::Auto, Some(n)) => format!("Otomatik · {n}"),
            (Size::Auto, None) => "Otomatik".into(),
            (Size::Largest, Some(n)) => format!("En büyük · {n}"),
            (Size::Largest, None) => "En büyük".into(),
            (Size::Tokens(n), _) => short(n),
        }
    }
    /// For a window on another computer.
    pub(crate) fn encode(&self) -> String {
        let (auto, most) = (self.auto.unwrap_or(0), self.most.unwrap_or(0));
        format!("[{},{auto},{most},{}]", self.least, self.share)
    }
    /// What another computer says about one of its models.
    pub fn told(conn: Connection, least: u64, auto: u64, most: u64, share: u64) -> Option<Self> {
        let real = |n: u64| (SMALLEST..=END).contains(&n);
        let known = |n: u64| Some(n).filter(|n| real(*n));
        let share = Some(share).filter(|n| (1..=100).contains(n))?;
        let own = match conn {
            Connection::Codex => Self::codex(known(auto), known(most), share),
            Connection::Claude => Self::claude(known(auto)?, known(most)?),
            _ => return None,
        };
        real(least).then_some(Self { least, ..own })
    }
    /// A Codex of which nobody has said anything yet.
    pub fn unknown(auto: Option<u64>) -> Self {
        Self::codex(auto, None, CODEX_SHARE)
    }
}

/// Tells the program of a chat how much it should keep in mind. Without a choice nothing.
pub(crate) fn tell(cmd: &mut Command, chat: &Chat) {
    let Some(window) = chat.requested_window else {
        return;
    };
    match chat.connection {
        Connection::Codex => {
            cmd.arg("-c").arg(format!("model_context_window={window}"));
        }
        Connection::Claude => {
            cmd.env(CLAUDE_WINDOW, window.to_string());
        }
        _ => (),
    }
}
/// The number for the program of a chat that goes on where nobody picks sizes, as on the
/// phone: the one that it was given before.
pub(crate) fn kept_for(cat: &Catalog, chat: &Chat) -> Option<u64> {
    let size = Shelf::home().of(chat.connection, chat.id.as_deref()?, "")?;
    Limits::of(cat, chat, None)?.program(size)
}
/// The number for the program of a chat, from between two computers.
#[cfg(any(unix, test))]
pub(crate) fn exact(v: &crate::json::Value<'_>, conn: Connection) -> Option<u64> {
    let known = conn.subscription();
    v.number().filter(|n| known && (SMALLEST..=END).contains(n))
}

/// Short enough for a button: 258K, 1M, 1,5M.
pub fn short(n: u64) -> String {
    match n {
        1_000_000.. => {
            let tenths = n / 100_000;
            match tenths % 10 {
                0 => format!("{}M", tenths / 10),
                rest => format!("{},{rest}M", tenths / 10),
            }
        }
        1_000.. => format!("{}K", n / 1_000),
        _ => n.to_string(),
    }
}
/// With so much in it the chat is summarised before the next answer, and not without need.
pub fn cuts(limits: &Limits, size: Size, used: Option<u64>) -> Option<(u64, u64)> {
    let tokens = limits.tokens(size)?;
    let used = used.filter(|used| *used >= limits.compacts_at(tokens))?;
    Some((used, tokens))
}
/// Why the size of a chat with this assistant cannot be chosen.
pub fn fixed(name: &str) -> String {
    format!("{name} bağlam boyutunu kendisi belirler. Huddlemux bunu değiştiremez.")
}
/// The next message will first make a summary of the conversation.
pub fn shrinks(used: u64, tokens: u64) -> String {
    format!(
        "Bu sohbette şu an {} var. {} seçersen sıradaki mesajdan önce konuşma özetlenir.",
        short(used),
        short(tokens)
    )
}
