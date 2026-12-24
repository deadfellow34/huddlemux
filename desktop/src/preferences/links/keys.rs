//! The keys of the direct connections: whether they are there, and the way to one.
//! Ortak reads them from its environment and never stores or shows them.
use super::{Row, unfolding};
use crate::{
    app::{App, Msg},
    kit::{Act, Look, command, copied, heading, press, sheet, steps},
    theme::Ink,
    view::{El, small},
};
use huddlemux_core::connection::Connection;
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    widget::{Column, column, container, row},
};

/// How a variable comes into the environment of Ortak.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum System {
    Mac,
    Windows,
    Linux,
}
const HERE: System = if cfg!(windows) {
    System::Windows
} else if cfg!(target_os = "macos") {
    System::Mac
} else {
    System::Linux
};
const NOTE: &str = "Huddlemux anahtarları ortam değişkenlerinden okur, kaydetmez. API kullanımı ayrıca ücretlendirilir.";
/// The page of its maker on which one makes a key.
pub(super) fn page(conn: Connection) -> &'static str {
    match conn {
        Connection::Anthropic => "https://platform.claude.com/keys/api-keys",
        _ => "https://platform.openai.com/api-keys",
    }
}
/// Asks for the key without showing it and starts Ortak with it. The key is then
/// neither in a file nor among the last commands.
pub(super) fn started(system: System, name: &str) -> String {
    let start = match system {
        System::Mac => r#"open -a "Huddlemux Desktop""#,
        _ => "~/.local/bin/huddlemux-desktop",
    };
    format!("read -rs {name}; export {name}; {start}")
}
fn has(name: &str) -> bool {
    std::env::var_os(name).is_some_and(|key| !key.is_empty())
}

impl App {
    /// The keys, below the programs.
    pub(super) fn keys(&self, c: Ink) -> El<'_> {
        let rows = [Connection::OpenAI, Connection::Anthropic].map(|conn| self.key(conn, HERE, c));
        column![
            heading("API anahtarları", c),
            container(small(NOTE, c.muted)).max_width(640),
            sheet(rows, Padding::ZERO, c)
        ]
        .spacing(8)
        .into()
    }
    pub(super) fn key(&self, conn: Connection, system: System, c: Ink) -> El<'_> {
        let provider = conn.provider();
        let name = provider.key();
        let set = has(name);
        let open = self.diagnostics.detail == Some(conn);
        let words = if set {
            format!("{name} tanımlı, geçerli olup olmadığı ilk mesajda anlaşılır")
        } else {
            format!("{name} tanımlı değil")
        };
        let page = || {
            press(
                "Anahtar sayfası",
                Look::Outline,
                Some(Msg::OpenLink(page(conn).into())),
            )
        };
        let next = match (set, open) {
            (true, _) => Some(press("Sohbet aç", Look::Outline, Some(Msg::New(conn)))),
            (false, false) => Some(page()),
            // It is the first of the steps now.
            (false, true) => None,
        };
        let row = Row {
            conn,
            title: provider.api_name(),
            known: set,
            words: Column::new().push(small(words, c.muted)),
            next,
        };
        unfolding(row, open, c, || {
            if set {
                let words = "Yeni bir anahtar, Huddlemux’u kapatıp açınca geçerli olur.";
                row![container(small(words, c.muted)).width(Fill), page()]
                    .spacing(12)
                    .align_y(Center)
                    .into()
            } else {
                way(conn, system, page(), c)
            }
        })
    }
}
/// The steps to a key.
fn way<'a>(conn: Connection, system: System, page: El<'a>, c: Ink) -> El<'a> {
    let name = conn.provider().key();
    let first = (
        "Asistanın sayfasında bir anahtar oluştur.",
        Act::Beside(page),
    );
    if system == System::Windows {
        let name = copied(name, "Adı kopyala", false, c);
        let window = press(
            "Ortam değişkenlerini aç",
            Look::Outline,
            Some(Msg::Variables),
        );
        let both = row![name, window].spacing(8).align_y(Center);
        let list = steps(
            [
                first,
                (
                    "Bu adla yeni bir kullanıcı değişkeni ekle, değerine anahtarı yapıştır.",
                    Act::Below(both.into()),
                ),
                ("Huddlemux’u kapatıp yeniden aç.", Act::None),
            ],
            c,
        );
        // Claude Code prefers a key to the subscription, and that costs.
        let more = (conn == Connection::Anthropic).then(|| {
            let words = "Bu değişken tanımlıyken terminalde açtığın Claude Code da aboneliğin yerine bu anahtarı kullanabilir.";
            small(words, c.fg)
        });
        return column![list, more].spacing(12).into();
    }
    let list = steps(
        [
            first,
            (
                "Huddlemux’u kapat ve terminalde bu satırı çalıştır.",
                Act::Below(command(started(system, name), false, c)),
            ),
            (
                "Anahtarı yapıştırıp Enter’a bas. Yazdığın görünmez, Huddlemux anahtarla açılır.",
                Act::None,
            ),
        ],
        c,
    );
    let words =
        "Anahtar yalnızca bu açılışta geçerlidir, bir dosyaya veya komut geçmişine yazılmaz.";
    column![list, small(words, c.muted)].spacing(12).into()
}
