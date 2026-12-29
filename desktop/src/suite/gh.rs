//! What went wrong with GitHub, in plain words. Its program `gh` answers in English and with
//! hints for a terminal.
use super::blocks::told;
use crate::{
    app::Msg,
    kit::{Look, command, press_small},
    theme::Ink,
    view::El,
};
use iced::widget::{column, row};

const LOGIN: &str = "gh auth login";
const INSTALL: &str = "https://cli.github.com";

/// What can be done about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// A command for a terminal.
    Run(&'static str),
    Page(&'static str),
    /// Nobody knows, so the words of the program can be copied.
    Copy,
    None,
}

/// By which of its words a fault is known, and what to say and to do about it.
type Fault = (&'static [&'static str], &'static str, Way);
const FAULTS: [Fault; 11] = [
    (
        &[
            "gh auth login",
            "not logged in",
            "http 401",
            "bad credentials",
        ],
        "GitHub’a giriş yapılmamış.",
        Way::Run(LOGIN),
    ),
    (
        &["github cli", "gh bulunamadı", "“gh”", "`gh`"],
        "GitHub aracı (gh) kurulu değil.",
        Way::Page(INSTALL),
    ),
    (
        &["not a git repository", "git deposu değil"],
        "Bu klasör bir Git projesi değil.",
        Way::None,
    ),
    (
        &[
            "no git remotes",
            "none of the git remotes",
            "no default remote",
        ],
        "Bu proje GitHub’a bağlı değil.",
        Way::None,
    ),
    (
        &["disabled issues"],
        "Bu projede GitHub sorunları kapalı.",
        Way::None,
    ),
    (
        &["no commits between"],
        "Bu dalda gönderilecek yeni commit yok.",
        Way::None,
    ),
    (
        &["already exists"],
        "Bunun aynısı GitHub’da zaten var.",
        Way::None,
    ),
    (
        &["must first push", "aborted: you must", "no upstream"],
        "Önce bu dalı GitHub’a gönder.",
        Way::None,
    ),
    (
        &["rate limit", "http 403"],
        "GitHub şu an izin vermiyor. Biraz sonra yeniden dene.",
        Way::Copy,
    ),
    (
        &["http 404", "could not resolve to a repository"],
        "Proje GitHub’da bulunamadı veya erişimin yok.",
        Way::Copy,
    ),
    (
        &[
            "could not resolve host",
            "error connecting",
            "dial tcp",
            "timeout",
            "timed out",
            "no such host",
            "network",
        ],
        "GitHub’a ulaşılamadı. İnternet bağlantını denetle.",
        Way::None,
    ),
];

fn read(raw: &str) -> (&'static str, Way) {
    let raw = raw.to_lowercase();
    let known = |(marks, ..): &&Fault| marks.iter().any(|mark| raw.contains(mark));
    match FAULTS.iter().find(known) {
        Some((_, words, way)) => (words, *way),
        None => ("GitHub isteği tamamlanamadı.", Way::Copy),
    }
}
/// Words of ours are plain already, such as those about a lost connection.
fn ours(raw: &str) -> bool {
    raw.contains(['ı', 'ş', 'ğ', 'İ', 'Ş', 'Ğ', 'ç', 'ö', 'ü'])
}
/// The same for a short message at the edge of the window.
pub(super) fn plain(raw: &str) -> String {
    match read(raw) {
        (_, Way::Copy) if ours(raw) => raw.to_owned(),
        (words, _) => words.to_owned(),
    }
}
pub(super) fn trouble<'a>(raw: &str, again: Msg, c: Ink) -> El<'a> {
    let (words, way) = read(raw);
    let again = press_small("Yeniden dene", Look::Outline, Some(again));
    if way == Way::Copy && ours(raw) {
        return told("warn", c.red, raw, Some(again), c);
    }
    let button = |title, msg| press_small(title, Look::Outline, Some(msg));
    let more = match way {
        Way::Page(url) => Some(button("Kurulum sayfası", Msg::OpenLink(url.into()))),
        Way::Copy => Some(button("Ayrıntıyı kopyala", Msg::CopyText(raw.to_owned()))),
        Way::Run(_) | Way::None => None,
    };
    let ways = row![more, again].spacing(6);
    let card = told("warn", c.red, words, Some(ways.into()), c);
    let Way::Run(line) = way else {
        return card;
    };
    let hint = "Projenin olduğu bilgisayarda bir terminalde bunu çalıştır, sonra yeniden dene:";
    let hint = super::blocks::hint(hint, c);
    column![card, hint, command(line, false, c)]
        .spacing(10)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_gh_become_plain_ones_with_a_way_out() {
        let login = "To get started with GitHub CLI, please run: gh auth login";
        assert_eq!(read(login).1, Way::Run(LOGIN));
        assert_eq!(plain(login), "GitHub’a giriş yapılmamış.");
        let missing = "GitHub CLI (`gh`) bulunamadı veya çalıştırılamadı.";
        assert_eq!(read(missing).1, Way::Page(INSTALL));
        let remote =
            "none of the git remotes configured for this repository point to a known GitHub host";
        assert_eq!(plain(remote), "Bu proje GitHub’a bağlı değil.");
        assert_eq!(plain("strange thing"), "GitHub isteği tamamlanamadı.");
        // Ours are not taken for those of the program.
        let lost = "SSH bağlantısı kapalı. Önce yeniden bağlan.";
        assert_eq!(plain(lost), lost);
    }
}
