//! What a second opinion looks at. Without a choice it looks at everything.
use super::Result;

const NAME: &str = "--focus=";
/// What a host says that takes the choice in a command.
pub const FEATURE: &str = "review-focus";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    All,
    Bugs,
    Tests,
    Speed,
    Access,
}
impl Focus {
    pub const EACH: [Self; 5] = [
        Self::All,
        Self::Bugs,
        Self::Tests,
        Self::Speed,
        Self::Access,
    ];
    pub fn title(self) -> &'static str {
        match self {
            Self::All => "Genel",
            Self::Bugs => "Hata riski",
            Self::Tests => "Test kapsamı",
            Self::Speed => "Performans",
            Self::Access => "Erişilebilirlik",
        }
    }
    /// How it is written in a command, empty when it needs no word.
    pub fn option(self) -> &'static str {
        match self {
            Self::All => "",
            Self::Bugs => "--focus=bugs",
            Self::Tests => "--focus=tests",
            Self::Speed => "--focus=speed",
            Self::Access => "--focus=access",
        }
    }
    /// Takes the choice off the front of what is to be reviewed.
    pub fn split(scope: &str) -> Result<(Self, &str)> {
        let Some(rest) = scope.strip_prefix(NAME) else {
            return Ok((Self::All, scope));
        };
        let (name, rest) = rest.split_once(' ').unwrap_or((rest, ""));
        let named = |f: &Self| f.option().strip_prefix(NAME) == Some(name);
        let found = Self::EACH.into_iter().find(named);
        let found = found.ok_or("--focus için bugs, tests, speed veya access yaz.")?;
        let rest = rest.trim_start();
        if rest == "--turn" || rest.starts_with("--select") {
            return Err(
                "Satır seçerken ne sorulacağını kendin yazarsın, --focus olmadan dene.".into(),
            );
        }
        Ok((found, rest))
    }
    /// Whether a typed command makes a choice.
    pub fn chosen(line: &str) -> bool {
        let mut words = line.split_whitespace();
        words.next() == Some("/review") && words.nth(1).is_some_and(|w| w.starts_with(NAME))
    }
    /// What an assistant is asked to look for, in the chosen language.
    pub(super) fn asks(self) -> &'static str {
        let (turkish, english) = match self {
            Self::All => (
                "Yeni hataları, veri kaybı risklerini ve eksik testleri araştır.",
                "Look for new bugs, risks of data loss and missing tests.",
            ),
            Self::Bugs => (
                "Yalnızca hata riskine bak: yanlış sonuç, çökme, veri kaybı, yarış durumu, sınır değerleri ve güvenlik açıkları. Biçim ve adlandırma önerme.",
                "Look only at the risk of bugs: wrong results, crashes, data loss, races, boundary values and security holes. Do not suggest formatting or naming.",
            ),
            Self::Tests => (
                "Yalnızca test kapsamına bak: hangi yeni davranış ve hangi hata yolu sınanmıyor, hangi test yanlış şeyi sınıyor. Her eksik için yazılacak testi tarif et.",
                "Look only at test coverage: which new behaviour and which error path is not tested, which test checks the wrong thing. For every gap describe the test to write.",
            ),
            Self::Speed => (
                "Yalnızca performansa bak: gereksiz tekrar, veri büyüdükçe yavaşlayan iş, bellek kullanımı, arayüzü veya isteği bekleten çağrılar. Etkinin hangi veri boyutunda görüleceğini yaz.",
                "Look only at performance: needless repetition, work that slows down as data grows, memory use, calls that make the interface or a request wait. Say at which data size the effect shows.",
            ),
            Self::Access => (
                "Yalnızca erişilebilirliğe bak: klavyeyle ulaşım, odak sırası, ekran okuyucu adları, karşıtlık, yalnızca renkle verilen bilgi, küçük hedefler ve hareket.",
                "Look only at accessibility: reach by keyboard, focus order, names for screen readers, contrast, information given only by colour, small targets and motion.",
            ),
        };
        crate::lang::pick(turkish, english)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_stands_before_what_is_reviewed() {
        for (line, focus, rest) in [
            ("", Focus::All, ""),
            ("--staged a b.txt", Focus::All, "--staged a b.txt"),
            ("--focus=tests", Focus::Tests, ""),
            (
                "--focus=bugs --branch a b.txt",
                Focus::Bugs,
                "--branch a b.txt",
            ),
            // A file may have that name.
            ("-- --focus=bugs", Focus::All, "-- --focus=bugs"),
        ] {
            assert_eq!(Focus::split(line), Ok((focus, rest)), "{line}");
        }
        for wrong in ["--focus=", "--focus=style --all", "--focus=bugs --select"] {
            assert!(Focus::split(wrong).is_err(), "{wrong}");
        }
        for (line, chosen) in [
            ("/review codex --focus=tests --all", true),
            ("/review codex --all", false),
            ("/review codex -- --focus=bugs", false),
            ("/diff --all --focus=bugs", false),
        ] {
            assert_eq!(Focus::chosen(line), chosen, "{line}");
        }
        let mut asked: Vec<_> = Focus::EACH.map(Focus::asks).into();
        asked.dedup();
        assert_eq!(asked.len(), 5);
    }
}
