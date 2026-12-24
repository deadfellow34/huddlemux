//! Structured, display-safe outcomes. Provider messages, requests and stderr never enter this type.
use crate::json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Model,
    Login,
    Missing,
    Limit,
    Quota,
    Length,
    Cancelled,
    Interrupted,
    Refused,
    /// Nothing was heard for too long, and Ortak gave up.
    Silent,
    /// The program of the assistant ended before its answer did.
    Closed,
    /// What came was not in the language of the protocol.
    Garbled,
    Unknown,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: Kind,
    pub code: &'static str,
    pub retry_after: Option<u64>,
    /// The number the provider gave its error. Its words stay out.
    pub number: Option<i64>,
}
impl Failure {
    pub fn of(kind: Kind) -> Self {
        use Kind::*;
        Self {
            kind,
            retry_after: None,
            number: None,
            code: match kind {
                Model => "model_access",
                Login => "login_required",
                Missing => "program_missing",
                Limit => "rate_limit",
                Quota => "quota",
                Length => "length",
                Cancelled => "cancelled",
                Interrupted => "interrupted",
                Refused => "refused",
                Silent => "no_sign",
                Closed => "program_closed",
                Garbled => "bad_reply",
                Unknown => "request_failed",
            },
        }
    }
    /// The failure behind a code that came over SSH. A code of a newer host is unknown.
    pub fn from_code(code: &str) -> Self {
        use Kind::*;
        [
            Model,
            Login,
            Missing,
            Limit,
            Quota,
            Length,
            Cancelled,
            Interrupted,
            Refused,
            Silent,
            Closed,
            Garbled,
        ]
        .into_iter()
        .map(Self::of)
        .find(|f| f.code == code)
        .unwrap_or_else(|| Self::of(Unknown))
    }
    /// What the own words of Ortak say about the end of a turn. None for all other words:
    /// they can hold text of a provider.
    pub fn told(why: &str) -> Option<Self> {
        use crate::{acp, patience, subscription};
        let kind = match why {
            patience::SILENT => Kind::Silent,
            acp::EOF | subscription::CLOSED | subscription::ENDED => Kind::Closed,
            acp::BAD => Kind::Garbled,
            _ => return None,
        };
        Some(Self::of(kind))
    }
    pub fn provider(v: &Value<'_>) -> Self {
        use Kind::*;
        let mut failure = Self::of(Unknown);
        for field in [
            &v["code"],
            &v["type"],
            &v["data"]["code"],
            &v["codexErrorInfo"],
            &v["error"],
            &v["subtype"],
            &v["reason"],
        ] {
            let kind = match field.text() {
                "model_access_denied"
                | "model_not_allowed"
                | "model_not_supported_for_account"
                | "model_unauthorized"
                | "model_not_available_for_account" => Model,
                "insufficient_quota"
                | "usageLimitExceeded"
                | "billing_error"
                | "billing_hard_limit_reached"
                | "error_max_budget_usd" => Quota,
                "invalid_api_key"
                | "authentication_error"
                | "unauthorized"
                | "unauthorizedError"
                | "authentication_failed"
                | "not_logged_in" => Login,
                "rate_limit_error" | "rate_limit_exceeded" | "rate_limit" | "overloaded_error" => {
                    Limit
                }
                "contextWindowExceeded"
                | "context_length_exceeded"
                | "max_output_tokens"
                | "max_tokens"
                | "max_turn_requests"
                | "error_max_turns" => Length,
                "refusal" | "content_filter" | "permission_error" | "sandboxError" => Refused,
                "cancelled" | "interrupted" => Cancelled,
                _ => continue,
            };
            failure = Self::of(kind);
            break;
        }
        if failure.kind == Unknown {
            failure = Self::of(match v["code"].number::<i32>() {
                Some(-32000 | 401) => Login,
                Some(429) => Limit,
                Some(403) => Refused,
                _ => Unknown,
            })
        }
        failure.number = v["code"].number();
        failure.retry_after = v["retry_after"]
            .number::<u64>()
            .or_else(|| v["data"]["retry_after"].number());
        failure
    }
    pub fn message(&self) -> &'static str {
        use Kind::*;
        match self.kind {
            Model => "Bu hesap seçtiğin modeli kullanamıyor.",
            Login => "Oturumunu veya API anahtarını kontrol et.",
            Missing => "Program bu bilgisayarda bulunamadı.",
            Limit => "İstek sınırına ulaşıldı.",
            Quota => "Bu hesabın kotası doldu.",
            Length => "İçerik sınırına ulaşıldı.",
            Cancelled => "Durduruldu",
            Interrupted => "Bağlantı kesildi. Şu ana kadarki yanıt korundu.",
            Refused => "Asistan isteği reddetti.",
            Silent => "Asistandan uzun süre ses çıkmadı, Huddlemux beklemeyi bıraktı.",
            Closed => "Asistanın programı yanıtı bitirmeden kapandı.",
            Garbled => "Asistanın programından anlaşılmayan bir yanıt geldi.",
            Unknown => "Yanıt alınamadı. Tekrar göndermeden önce durumu kontrol et.",
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_code_and_the_own_words_find_their_failure() {
        for kind in [Kind::Silent, Kind::Closed, Kind::Garbled, Kind::Login] {
            assert_eq!(Failure::from_code(Failure::of(kind).code).kind, kind)
        }
        assert_eq!(Failure::from_code("yarının_kodu").kind, Kind::Unknown);
        let kind = |why: &str| Failure::told(why).map(|f| f.kind);
        assert_eq!(kind(crate::patience::SILENT), Some(Kind::Silent));
        assert_eq!(kind(crate::subscription::ENDED), Some(Kind::Closed));
        assert_eq!(kind("İstek reddedildi. SECRET"), None);
        let raw = crate::json::parse(br#"{"code":-32603,"message":"SECRET"}"#).unwrap();
        let f = Failure::provider(&raw);
        assert_eq!((f.kind, f.number), (Kind::Unknown, Some(-32603)));
    }
    #[test]
    fn only_explicit_evidence_proves_model_access() {
        for (raw, kind) in [
            (
                r#"{"message":"model_access_denied SECRET","code":403}"#,
                Kind::Refused,
            ),
            (r#"{"code":"model_not_found"}"#, Kind::Unknown),
            (r#"{"data":{"code":"model_access_denied"}}"#, Kind::Model),
            (r#"{"code":429,"retry_after":45}"#, Kind::Limit),
        ] {
            let f = Failure::provider(&crate::json::parse(raw.as_bytes()).unwrap());
            assert_eq!(f.kind, kind);
            assert!(!format!("{f:?}").contains("SECRET"));
        }
    }
}
