//! Decorative waiting words are local to the composer. They never enter a
//! provider's progress events, a saved chat or an outgoing prompt.
use std::fmt;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Style {
    #[default]
    Mixed,
    Turkish,
    English,
    Whimsy,
    Classic,
}
impl Style {
    pub const ALL: [Self; 5] = [
        Self::Mixed,
        Self::Turkish,
        Self::English,
        Self::Whimsy,
        Self::Classic,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Mixed => "mix",
            Self::Turkish => "tr",
            Self::English => "en",
            Self::Whimsy => "whimsy",
            Self::Classic => "classic",
        }
    }
    pub fn read(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.key() == value)
            .unwrap_or_default()
    }
    /// A stable choice across repaints. Use a different starting point per
    /// turn, and visit every word before repeating a single-language list.
    pub fn word(self, seed: u64, slot: u64) -> Option<String> {
        let kind = match self {
            Self::Mixed => match (slot + seed % 5) % 5 {
                0 | 2 => Self::Turkish,
                1 | 3 => Self::English,
                _ => Self::Whimsy,
            },
            fixed => fixed,
        };
        let step = (seed >> 8).wrapping_add(slot.wrapping_mul(17)) as usize;
        let (tr, en) = WORDS[step % WORDS.len()];
        Some(match kind {
            Self::Whimsy => format!(
                "{}{}…",
                HEAD[step % HEAD.len()],
                TAIL[(step / HEAD.len()) % TAIL.len()]
            ),
            Self::Turkish => format!("{tr}…"),
            Self::English => format!("{en}…"),
            Self::Classic | Self::Mixed => return None,
        })
    }
}
impl fmt::Display for Style {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Turkish => "Türkçe",
            Self::English => "English",
            Self::Mixed => "Karışık",
            Self::Whimsy => "Uydurma",
            Self::Classic => "Klasik",
        })
    }
}
const HEAD: [&str; 12] = [
    "Pik", "Mır", "Vız", "Lumi", "Fiz", "Puf", "Zıp", "Bip", "Bum", "Tık", "Kıp", "Zig",
];
const TAIL: [&str; 12] = [
    "lop", "leks", "pır", "bop", "tron", "tık", "zoo", "doodle", "ling", "mır", "fizz", "lo",
];
const WORDS: &[(&str, &str)] = &[
    ("Tartıyor", "Weighing up"),
    ("İnceliyor", "Exploring"),
    ("Yoğuruyor", "Kneading"),
    ("Demliyor", "Brewing"),
    ("Düğümleri çözüyor", "Untangling"),
    ("Harmanlıyor", "Blending"),
    ("Şekillendiriyor", "Shaping"),
    ("Düşlüyor", "Imagining"),
    ("Düzenliyor", "Arranging"),
    ("Ölçüp biçiyor", "Sizing up"),
    ("Dengeliyor", "Balancing"),
    ("Eleyip seçiyor", "Sifting"),
    ("Netleştiriyor", "Clarifying"),
    ("Toparlıyor", "Gathering"),
    ("Bağ kuruyor", "Connecting"),
    ("İnce eliyor", "Sorting"),
    ("Pişiriyor", "Cooking"),
    ("Dokuyor", "Weaving"),
    ("Süzüyor", "Filtering"),
    ("Parlatıyor", "Polishing"),
    ("Kafa yoruyor", "Pondering"),
    ("Odaklanıyor", "Focusing"),
    ("Tasarlıyor", "Sketching"),
    ("İz sürüyor", "Tracing"),
    ("Çözümlüyor", "Unpacking"),
    ("Kıyaslıyor", "Comparing"),
    ("Mayalıyor", "Fermenting"),
    ("Hesaplıyor", "Calculating"),
    ("Derliyor", "Composing"),
    ("Kurguluyor", "Formulating"),
    ("Anlamlandırıyor", "Making sense"),
    ("Yorumluyor", "Interpreting"),
    ("Kıvılcım arıyor", "Sparking"),
    ("İlmek atıyor", "Stitching"),
    ("Turluyor", "Orbiting"),
    ("Taşları diziyor", "Piecing together"),
    ("Ritim tutuyor", "Finding a rhythm"),
    ("Geziniyor", "Wandering"),
    ("Fikir arıyor", "Brainstorming"),
    ("Kalıba döküyor", "Moulding"),
    ("Fısıldıyor", "Whispering"),
    ("Kıvam arıyor", "Simmering"),
    ("Renk katıyor", "Colouring"),
    ("Karıştırıyor", "Stirring"),
    ("Katları açıyor", "Unfolding"),
    ("Dalıp gidiyor", "Reflecting"),
    ("Mırıldanıyor", "Humming"),
    ("Bulmaca çözüyor", "Puzzling"),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cycles_are_stable_and_mixed_contains_every_style() {
        for style in Style::ALL {
            assert_eq!(Style::read(style.key()), style);
            if style == Style::Classic {
                assert_eq!(style.word(10, 0), None);
                continue;
            }
            for slot in 0..250 {
                assert_ne!(style.word(1024, slot), style.word(1024, slot + 1));
            }
        }
        for style in [Style::English, Style::Turkish, Style::Whimsy] {
            assert!((0..5).any(|n| Style::Mixed.word(425, n) == style.word(425, n)));
        }
        assert_eq!(Style::read("unknown"), Style::Mixed);
    }
}
