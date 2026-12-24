//! The words for what the core knows about programs.
use huddlemux_core::connection::{Connection, Profile};

/// How a program comes to a computer, and what signs in there.
pub(super) struct Guide {
    /// The page of its maker on how to install it.
    pub page: &'static str,
    /// Typed in a terminal.
    pub login: &'static str,
    /// What is left to do after that.
    pub then: &'static str,
}
pub(super) fn guide(conn: Connection) -> Guide {
    let (page, login, then) = match conn {
        Connection::Codex | Connection::OpenAI => (
            "https://learn.chatgpt.com/docs/codex/cli",
            "codex login",
            "",
        ),
        Connection::Claude | Connection::Anthropic => (
            "https://code.claude.com/docs/en/setup",
            "claude auth login",
            "",
        ),
        Connection::LocalAcp(Profile::Antigravity) => {
            ("https://antigravity.google/docs/cli/", "agy", "")
        }
        Connection::LocalAcp(Profile::OpenCode) => {
            ("https://opencode.ai/docs/", "opencode auth login", "")
        }
        Connection::LocalAcp(Profile::Copilot) => (
            "https://docs.github.com/en/copilot/how-tos/set-up/install-copilot-cli",
            "copilot",
            "Açılınca /login yaz.",
        ),
    };
    Guide { page, login, then }
}
/// The name of the program, without the kind of the account.
pub(super) fn title(conn: Connection) -> &'static str {
    match conn {
        Connection::Codex => "Codex",
        _ => conn.label(),
    }
}
/// The number in what a program writes about its version.
pub(super) fn number(version: &str) -> &str {
    let mut words = version.split_whitespace();
    let numeric = |word: &&str| {
        let word = word.strip_prefix('v').unwrap_or(word);
        word.starts_with(|c: char| c.is_ascii_digit())
    };
    let word = words.find(numeric).unwrap_or("");
    let word = word.strip_prefix('v').unwrap_or(word);
    word.trim_end_matches([',', ';', ')'])
}
/// Where a program was found.
pub(super) fn source(name: &str) -> &'static str {
    match name {
        "manual" => "Elle seçildi",
        "PATH" => "Sistem yolunda (PATH)",
        "registry" => "Windows’un PATH ayarında",
        "user" => "Kullanıcı klasöründe",
        "node-version" => "Node sürümünün klasöründe",
        "config" => "Ortam değişkeniyle",
        "windows" => "Windows kurulum klasöründe",
        "system" => "Sistem klasöründe",
        "npm-native" | "npm-js" => "npm paketinde",
        _ => "Bilinmiyor",
    }
}
/// What was found at a place.
pub(super) fn reason(name: &str) -> &'static str {
    match name {
        "ok" => "Uygun",
        "missing_or_not_executable" => "Yok",
        "broken_link" => "Bağlantının hedefi yok",
        "unreadable" => "Okunamadı",
        "not_local" => "Bu bilgisayarda değil",
        "project" => "Projenin içinde, güvenlik için kullanılmaz",
        "architecture_or_format" => "Bu Windows’ta çalışmaz",
        "wrapper" => "Yalnızca başlatıcı",
        _ => "Kullanılamaz",
    }
}
