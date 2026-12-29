//! How much of the work behind an answer shows: one choice, in the settings and at
//! the message box. An older Ortak had two for it, a switch and a level "low".
use super::{Reading, Set};
use crate::platform::Prefs;
use huddlemux_core::progress::Detail;

/// What the choice is called, wherever it can be made.
pub const NAME: &str = "Ayrıntı düzeyi";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Depth {
    Off,
    Medium,
    High,
    Full,
}
impl Depth {
    pub const ALL: [Self; 4] = [Self::Off, Self::Medium, Self::High, Self::Full];

    pub fn of(p: &Prefs) -> Self {
        match p.detail {
            _ if !p.summary => Self::Off,
            Detail::Full => Self::Full,
            Detail::High => Self::High,
            _ => Self::Medium,
        }
    }
    /// The level a command names.
    pub fn named(level: Detail) -> Self {
        match level {
            Detail::Low => Self::Off,
            Detail::Medium => Self::Medium,
            Detail::High => Self::High,
            Detail::Full => Self::Full,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Off => "Kapalı",
            Self::Medium => "Orta",
            Self::High => "Yüksek",
            Self::Full => "Tam",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            Self::Off => "Yalnızca durum, süre ve izin istekleri görünür.",
            Self::Medium => "Düşünme özeti, plan ve adımlar da görünür.",
            Self::High => "Modelin tam adı, adımların saati ve değişen satırlar da görünür.",
            Self::Full => "Komutlar ve çıktıları da açık durur. Gizli bilgiler görünebilir.",
        }
    }
    /// What makes it so. Off remembers the level for the next time, but never "low":
    /// that also takes the numbers out of the line over the message box.
    pub fn set(self, p: &Prefs) -> Set {
        let level = match self {
            Self::Full => Detail::Full,
            Self::High => Detail::High,
            Self::Off if p.detail > Detail::Medium => p.detail,
            _ => Detail::Medium,
        };
        let mut all = vec![Set::Summary(self != Self::Off), Set::Detail(level)];
        // Without the steps and the thoughts there would be nothing to show in full.
        if self == Self::Full {
            let thoughts = true;
            all.push(Set::Steps(true));
            all.push(Set::Reading(Reading {
                thoughts,
                ..p.reading
            }))
        }
        Set::Several(all)
    }
}
