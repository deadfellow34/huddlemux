//! A second assistant looks at what the first one has done: on the subscription of the user,
//! or through its API where its program is not there.
use crate::{
    app::App,
    probes::State,
    touched::Touched,
    view::{PRICE, short_name},
};
use huddlemux_core::connection::Connection;

/// What the menu says above the questions that go to an API.
pub(super) const KEY: &str = "Bunlar için API anahtarı gerekir.";

pub(crate) struct Second {
    /// The command that asks for it.
    pub line: String,
    pub title: &'static str,
    pub hint: String,
}
impl App {
    pub(crate) fn second_opinion(&self, files: Option<&Touched>) -> Second {
        let (who, whom) = match self.current().chat.connection {
            Connection::Codex => (Connection::Claude, "Claude’dan"),
            _ => (Connection::Codex, "Codex’ten"),
        };
        let key = who.provider().bin();
        if self.lacks(who) {
            return Second {
                line: format!("/review {key} --turn"),
                title: "İkinci görüş al (ücretli)",
                hint: format!(
                    "{} programı kurulu değil, bu yüzden API’si kullanılır. {KEY} {PRICE}",
                    short_name(who)
                ),
            };
        }
        // One file is looked at alone. Several are among all that waits for a commit.
        let one = files.and_then(|t| t.only(&self.current().chat.cwd));
        let (line, scope) = match one {
            Some(path) => (format!("/review {key} --all {path}"), "bu dosyaya bakar"),
            None => (
                format!("/review {key} --all"),
                "commit edilmemiş değişikliklere bakar",
            ),
        };
        Second {
            line,
            title: "İkinci görüş al",
            hint: format!("{whom}, aboneliğinle; {scope}"),
        }
    }
    /// The program of this assistant is known to be missing where the chat works.
    fn lacks(&self, who: Connection) -> bool {
        if self.current().ssh.is_none() {
            return self.diagnostics.state(who, &self.current().chat.cwd) == State::Missing;
        }
        let known = self.ssh_link().and_then(|link| link.providers.as_array());
        let own = known.and_then(|all| all.iter().find(|p| p["bin"] == who.provider().bin()));
        own.is_some_and(|p| p["installed"] == false)
    }
}
