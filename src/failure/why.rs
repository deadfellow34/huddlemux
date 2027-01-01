//! What the safety check of a provider took a refused request for. Only the name of the
//! category is read. The words of the provider stay out, like everywhere in a failure.
use super::{Failure, Kind};

/// A category: its names at the providers, its code and what it says. The code also goes over SSH.
struct Why {
    names: &'static [&'static str],
    code: &'static str,
    says: &'static str,
}
const KNOWN: [Why; 5] = [
    Why {
        names: &["cyber", "cyberPolicy"],
        code: "refused_cyber",
        says: "Güvenlik denetimi isteği siber güvenlik konusu sayıp durdurdu.",
    },
    Why {
        names: &["bio", "bioPolicy"],
        code: "refused_bio",
        says: "Güvenlik denetimi isteği riskli biyoloji konusu sayıp durdurdu.",
    },
    Why {
        names: &["reasoning_extraction"],
        code: "refused_reasoning",
        says: "Güvenlik denetimi, istek modelin iç düşünmesini istiyor sanıp durdurdu.",
    },
    Why {
        names: &["frontier_llm"],
        code: "refused_frontier",
        says: "Güvenlik denetimi isteği yapay zekâ modeli geliştirme konusu sayıp durdurdu.",
    },
    Why {
        names: &["misalignmentPolicyViolation"],
        code: "refused_conduct",
        says: "Güvenlik denetimi, asistanın yapacağını kurallara aykırı bulup durdurdu.",
    },
];
/// The check has stopped it, but its category is missing or new.
const UNNAMED: Why = Why {
    names: &[],
    code: "refused_safety",
    says: "Güvenlik denetimi isteği durdurdu, hangi kurala takıldığını bildirmedi.",
};
/// Not the message was stopped but the work on it: Codex decides about each step by itself in
/// the mode “Otomatik”, and ends the turn when it has turned down too many of them.
const REVIEW: Why = Why {
    names: &["tooManyDenials"],
    code: "review_ended",
    says: "Otomatik denetim art arda birçok adımı reddedip turu bitirdi.",
};

fn safety() -> impl Iterator<Item = &'static Why> {
    KNOWN.iter().chain([&UNNAMED])
}
fn all() -> impl Iterator<Item = &'static Why> {
    safety().chain([&REVIEW])
}
impl Failure {
    fn stopped(why: &Why) -> Self {
        Self {
            code: why.code,
            ..Self::of(Kind::Refused)
        }
    }
    /// The safety check refused the request and gave this category, or an empty one.
    pub fn refused(category: &str) -> Self {
        Self::stopped(Self::category(category).unwrap_or(&UNNAMED))
    }
    /// The assistant ended the turn because its own review turned down too many steps.
    pub fn reviewed(&self) -> bool {
        self.code == REVIEW.code
    }
    fn category(name: &str) -> Option<&'static Why> {
        all().find(|why| why.names.contains(&name))
    }
    /// The refusal behind an error that names its category by itself, as those of Codex do.
    pub(super) fn named(name: &str) -> Option<Self> {
        Self::category(name).map(Self::stopped)
    }
    pub(super) fn stopped_code(code: &str) -> Option<Self> {
        all().find(|why| why.code == code).map(Self::stopped)
    }
    /// What the safety check took the request for, if it was the one that refused it.
    pub fn safety(&self) -> Option<&'static str> {
        safety()
            .find(|why| why.code == self.code)
            .map(|why| why.says)
    }
    /// What the message says about a refusal, if more is known than that there was one.
    pub(super) fn why(&self) -> Option<&'static str> {
        all().find(|why| why.code == self.code).map(|why| why.says)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_category_keeps_its_reason_over_ssh() {
        for why in all() {
            let far = Failure::from_code(why.code);
            assert_eq!((far.kind, far.code), (Kind::Refused, why.code));
            assert_eq!(far.message(), why.says);
        }
    }
    #[test]
    fn a_new_category_is_no_plain_refusal_and_none_of_its_words_get_in() {
        for name in ["", "yarının SECRET konusu"] {
            let f = Failure::refused(name);
            assert_eq!(f.code, "refused_safety");
            assert!(!format!("{f:?}").contains("SECRET"));
        }
        assert_eq!(Failure::of(Kind::Refused).safety(), None);
    }
    #[test]
    fn a_review_that_ends_a_turn_is_no_safety_check_of_the_message() {
        let raw = r#"{"message":"SECRET","codexErrorInfo":"tooManyDenials"}"#;
        let f = Failure::provider(&crate::json::parse(raw.as_bytes()).unwrap());
        assert_eq!((f.kind, f.code), (Kind::Refused, "review_ended"));
        assert_eq!(Failure::from_code(f.code), f);
        assert!(f.message().starts_with("Otomatik denetim"));
        assert_eq!(f.safety(), None);
        assert!(!Failure::refused("cyber").reviewed() && f.reviewed());
    }
    #[test]
    fn codex_names_the_category_in_its_error() {
        for (info, code) in [
            ("cyberPolicy", "refused_cyber"),
            ("bioPolicy", "refused_bio"),
            ("misalignmentPolicyViolation", "refused_conduct"),
            ("sandboxError", "refused"),
        ] {
            let raw = format!(r#"{{"message":"SECRET","codexErrorInfo":"{info}"}}"#);
            let f = Failure::provider(&crate::json::parse(raw.as_bytes()).unwrap());
            assert_eq!((f.kind, f.code), (Kind::Refused, code), "{info}");
        }
    }
}
