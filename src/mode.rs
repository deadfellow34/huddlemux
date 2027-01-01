//! How freely an agent may work in a chat before it has to ask. The user picks it
//! for each chat, and the module of the provider puts it into the provider's words.
use crate::connection::Connection;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Nothing is said to the provider: the user's own settings there decide.
    #[default]
    Provider,
    Ask,
    Edits,
    Auto,
    Full,
}
const ALL: [Mode; 5] = [
    Mode::Provider,
    Mode::Ask,
    Mode::Edits,
    Mode::Auto,
    Mode::Full,
];
impl Mode {
    /// The key in a file. It never changes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::Ask => "ask",
            Self::Edits => "edits",
            Self::Auto => "auto",
            Self::Full => "full",
        }
    }
    /// The mode behind a key from a file. Any program can write that file, so this
    /// never gives `Auto` or `Full`. Only the user picks those, in the window. What new chats
    /// begin with is the one exception, see `composer/usual/begin.rs` there: full access from
    /// the file waits for a yes in every run.
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Provider, Self::Ask, Self::Edits]
            .into_iter()
            .find(|mode| mode.name() == name)
    }
    /// The mode behind a word of the window at the other end of an SSH connection. The user
    /// has picked it there just now, so it may be any of them.
    pub fn picked(name: &str) -> Option<Self> {
        ALL.into_iter().find(|mode| mode.name() == name)
    }
    /// Whether it can let something pass that `other` asks about. Nobody knows here what the
    /// user's own settings allow, so they count as free, and as narrow beside another mode.
    pub fn exceeds(self, other: Self) -> bool {
        let rank = |mode| match mode {
            Self::Ask => 0,
            Self::Edits => 1,
            Self::Auto => 2,
            Self::Provider | Self::Full => 3,
        };
        match (self, other) {
            (_, Self::Full) | (Self::Provider, Self::Provider) => false,
            (_, Self::Provider) => self != Self::Ask,
            _ => rank(self) > rank(other),
        }
    }
    /// One that allows no more than either of the two.
    pub fn within(self, other: Self) -> Self {
        match (self.exceeds(other), other.exceeds(self)) {
            (true, true) => Self::Ask,
            (true, false) => other,
            _ => self,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Provider => "Kendi ayarların",
            Self::Ask => "Önce sor",
            Self::Edits => "Düzenlemeler serbest",
            Self::Auto => "Otomatik",
            Self::Full => "Tam yetki",
        }
    }
    /// What happens without asking, short enough for one line of a menu. It has to be
    /// true for all assistants that have the mode.
    pub fn hint(self, connection: Connection) -> &'static str {
        use crate::connection::Profile;
        match self {
            Self::Provider if connection == Connection::LocalAcp(Profile::Antigravity) => {
                "Antigravity içindeki ayarların geçerli olur."
            }
            Self::Provider if connection.profile().is_some() => {
                "Asistanın kendi ayarları geçerli olur."
            }
            Self::Provider if connection == Connection::Claude => {
                "Claude Code içindeki ayarların geçerli olur."
            }
            Self::Provider => "Codex içindeki ayarların geçerli olur.",
            Self::Ask => "Yalnızca okur ve izinli olanları yapar, gerisini önce sorar.",
            Self::Edits => "Projede kalan değişiklik ve komutları sormayabilir, gerisini sorar.",
            Self::Auto => "Sana sormaz, riskli adımlara asistanın kendi denetimi karar verir.",
            Self::Full => "Standart araç izinlerini onaylar, proje dışı da serbesttir.",
        }
    }
}
/// In the hello of an Ortak that gives an ACP agent full access when it is asked to.
pub const AGENTS: &str = "agents-free";
/// In the hello of an Ortak that sets the own mode of an ACP agent again, and the name under
/// which a message brings it. The agent forgets it with its process.
pub const OWN: &str = "agents-own-mode";
/// The modes the user can pick for a chat on this computer. The APIs have no tools
/// to hold back. ACP agents bring a list of their own, which reaches the window with
/// `Event::Options`, and nobody can tell which of these a mode of theirs is. But they
/// ask Ortak before a step, and with full access Ortak says yes for the user.
pub fn offered(connection: Connection) -> &'static [Mode] {
    match connection {
        Connection::Codex | Connection::Claude => &ALL,
        Connection::LocalAcp(_) => &[Mode::Provider, Mode::Full],
        Connection::OpenAI | Connection::Anthropic => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_cannot_ask_for_more_than_edits() {
        for mode in ALL {
            let free = matches!(mode, Mode::Auto | Mode::Full);
            assert_eq!(Mode::parse(mode.name()), (!free).then_some(mode));
            assert_eq!(Mode::picked(mode.name()), Some(mode));
        }
        for other in [
            "",
            "Full",
            "FULL",
            " full",
            "ask ",
            "bypassPermissions",
            "5",
        ] {
            assert_eq!(Mode::parse(other), None, "{other}");
        }
        assert_eq!(Mode::default(), Mode::Provider);
    }

    #[test]
    fn the_narrower_of_two_modes_never_allows_more() {
        use Mode::*;
        for (one, two, both) in [
            (Full, Full, Full),
            (Full, Provider, Provider),
            (Full, Auto, Auto),
            (Auto, Edits, Edits),
            (Provider, Ask, Ask),
            // The user's own settings can be freer than this, or narrower.
            (Provider, Edits, Ask),
            (Provider, Auto, Ask),
        ] {
            assert_eq!((one.within(two), two.within(one)), (both, both));
        }
        for mode in ALL {
            assert!(!mode.exceeds(mode) && !mode.exceeds(Full) && !Ask.exceeds(mode));
            assert_eq!(Full.exceeds(mode), mode != Full);
        }
    }

    #[test]
    fn every_mode_has_a_key_a_name_and_one_sentence_of_its_own() {
        let keys = ALL.map(Mode::name);
        assert_eq!(keys, ["provider", "ask", "edits", "auto", "full"]);
        for connection in [Connection::Codex, Connection::Claude] {
            for (i, mode) in ALL.iter().enumerate() {
                let hint = mode.hint(connection);
                assert!(hint.ends_with('.') && hint.matches('.').count() == 1);
                assert!(!hint.contains(['-', '–', '—']), "{hint}");
                for other in &ALL[..i] {
                    assert_ne!(mode.label(), other.label());
                    assert_ne!(hint, other.hint(connection));
                }
            }
        }
    }

    #[test]
    fn an_agent_has_its_own_modes_or_full_access_and_an_api_has_none() {
        for connection in Connection::ALL {
            let modes = offered(*connection);
            assert_eq!(modes.is_empty(), connection.api());
            assert_eq!(modes == ALL, connection.subscription());
            if connection.profile().is_some() {
                assert_eq!(modes, [Mode::Provider, Mode::Full]);
                assert_ne!(modes[0].hint(*connection), modes[1].hint(*connection));
            }
        }
    }
}
