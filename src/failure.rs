//! Structured, display-safe outcomes. Provider messages, requests and stderr never enter this type.
use crate::{
    json::Value,
    stream::{Event, Sink},
    subscription::{WORDS, shown},
};

mod why;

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
    Timeout,
    /// The program of the assistant ended before its answer did.
    Closed,
    /// What came was not in the language of the protocol.
    Garbled,
    /// The servers of the provider are overloaded or broken.
    Busy,
    /// The program of the assistant did not reach its servers.
    Offline,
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
/// "You've hit your weekly limit", "5-hour limit reached" and the like. A server that is
/// busy speaks of limits too, but says "rate limit" or "not your usage limit".
pub fn says_full(words: &str) -> bool {
    let words = words.to_lowercase();
    let own = words
        .split_once("hit your ")
        .is_some_and(|(_, rest)| rest.contains("limit"));
    let reached = words.contains("limit reached") && !words.contains("rate limit");
    let credits = ["out of extra usage", "out of usage credits"];
    own || reached || credits.iter().any(|spent| words.contains(spent))
}
/// What the status of a request over HTTP says for sure.
pub(crate) fn status(code: i64) -> Kind {
    match code {
        401 => Kind::Login,
        429 => Kind::Limit,
        500..=599 => Kind::Busy,
        _ => Kind::Unknown,
    }
}
/// Codex names a connection that failed, with the status in it if there was an answer:
/// `{"httpConnectionFailed":{"httpStatusCode":401}}`.
fn connection(info: &Value<'_>) -> Option<(Kind, Option<i64>)> {
    let told = [
        "httpConnectionFailed",
        "responseStreamConnectionFailed",
        "responseStreamDisconnected",
        "responseTooManyFailedAttempts",
    ];
    let told = told.iter().map(|name| &info[*name]).find(|v| v.exists())?;
    let code = told["httpStatusCode"].number();
    Some((code.map_or(Kind::Offline, status), code))
}
/// Tells that a turn failed. `words` is what the assistant said about that. It goes along only
/// where nothing better is known.
pub(crate) fn tell(failure: Failure, words: &str, out: &mut dyn Sink) {
    let unknown = failure.kind == Kind::Unknown;
    out.event(Event::Failure(failure));
    let words = shown(words, WORDS);
    if unknown && !words.is_empty() {
        out.event(Event::Reason(words))
    }
}
/// The words of an error that came in JSON. Some agents say more beside the message.
pub(crate) fn words(error: &Value<'_>) -> String {
    let data = &error["data"];
    let parts = [&error["message"], &data["message"], &data["details"], data];
    let mut said: Vec<&str> = Vec::new();
    for part in parts.map(|part| part.text().trim()) {
        if !part.is_empty() && !said.contains(&part) {
            said.push(part)
        }
    }
    said.join(" · ")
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
                Timeout => "connection_timeout",
                Closed => "program_closed",
                Garbled => "bad_reply",
                Busy => "server_busy",
                Offline => "no_connection",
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
            Timeout,
            Closed,
            Garbled,
            Busy,
            Offline,
        ]
        .into_iter()
        .map(Self::of)
        .find(|f| f.code == code)
        .or_else(|| Self::stopped_code(code))
        .unwrap_or_else(|| Self::of(Unknown))
    }
    /// What the own words of Ortak say about the end of a turn. None for all other words:
    /// they can hold text of a provider.
    /// The assistant was never asked: it is not there, or nobody is logged in.
    pub fn unasked(&self) -> bool {
        matches!(self.kind, Kind::Missing | Kind::Login)
    }
    pub fn told(why: &str) -> Option<Self> {
        use crate::{acp, patience, subscription};
        let kind = match why {
            patience::SILENT => Kind::Silent,
            acp::TIMEOUT | subscription::TIMEOUT => Kind::Timeout,
            acp::EOF | subscription::CLOSED | subscription::ENDED => Kind::Closed,
            acp::BAD => Kind::Garbled,
            subscription::UNPROVEN | subscription::SIGNED_OUT => Kind::Login,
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
                | "model_not_available_for_account"
                | "modelNotFound" => Model,
                "insufficient_quota"
                | "usageLimitExceeded"
                | "billing_error"
                | "billing_hard_limit_reached"
                | "apiKeySpendLimitExceeded"
                | "projectSpendLimitExceeded"
                | "organizationSpendLimitExceeded"
                | "gatewaySpendLimitExceeded"
                | "error_max_budget_usd" => Quota,
                "invalid_api_key"
                | "authentication_error"
                | "unauthorized"
                | "unauthorizedError"
                | "authentication_failed"
                | "not_logged_in" => Login,
                "rate_limit_error" | "rate_limit_exceeded" | "rate_limit" | "rateLimitExceeded" => {
                    Limit
                }
                "overloaded_error"
                | "serverOverloaded"
                | "internalServerError"
                | "flexUnavailable"
                | "policyCapacityUnavailable" => Busy,
                "contextWindowExceeded"
                | "context_length_exceeded"
                | "sessionBudgetExceeded"
                | "max_output_tokens"
                | "max_tokens"
                | "max_turn_requests"
                | "error_max_turns" => Length,
                "refusal"
                | "content_filter"
                | "permission_error"
                | "sandboxError"
                | "cyberPolicy"
                | "bioPolicy"
                | "misalignmentPolicyViolation"
                | "tooManyDenials"
                | "inferenceHookDenied" => Refused,
                "cancelled" | "interrupted" => Cancelled,
                _ => continue,
            };
            failure = Self::named(field.text()).unwrap_or_else(|| Self::of(kind));
            break;
        }
        if failure.kind == Unknown {
            failure = Self::of(match v["code"].number::<i32>() {
                Some(-32603) if v["message"].text() == "workspace routing discovery timed out" => {
                    Timeout
                }
                Some(-32000 | 401) => Login,
                Some(429) => Limit,
                Some(403) => Refused,
                _ => Unknown,
            })
        }
        failure.number = v["code"].number();
        if let Some((kind, status)) = connection(&v["codexErrorInfo"]) {
            failure = Self {
                number: status,
                ..Self::of(kind)
            }
        }
        failure.retry_after = v["retry_after"]
            .number::<u64>()
            .or_else(|| v["data"]["retry_after"].number());
        failure
    }
    /// An error of an ACP agent. The protocol has no code for a used-up quota, so Antigravity
    /// says it in the words of the error only. An answer never comes in here.
    pub fn agent(v: &Value<'_>) -> Self {
        let failure = Self::provider(v);
        let data = &v["data"];
        let words = [v, data].map(|v| [&v["message"], &v["details"], &v["error"]]);
        let mut words = words.into_iter().flatten().chain([data]).map(Value::text);
        let full = |words: &str| {
            let words = words.to_ascii_lowercase();
            words.contains("quota") || words.contains("resource_exhausted")
        };
        if failure.kind == Kind::Unknown && words.any(full) {
            return Self::of(Kind::Quota);
        }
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
            Refused => self.why().unwrap_or("Asistan isteği reddetti."),
            Silent => "Asistandan uzun süre ses çıkmadı, Huddlemux beklemeyi bıraktı.",
            Timeout => "Asistan bağlantısı zaman aşımına uğradı.",
            Closed => "Asistanın programı yanıtı bitirmeden kapandı.",
            Garbled => "Asistanın programından anlaşılmayan bir yanıt geldi.",
            Busy => "Asistanın sunucusu şu an yanıt veremiyor.",
            Offline => "Asistan kendi sunucusuna bağlanamadı.",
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
    fn codex_says_what_went_wrong_with_the_connection() {
        // As `codex app-server` 0.179 ends a turn.
        for (info, kind, number) in [
            (
                r#"{"httpConnectionFailed":{"httpStatusCode":401}}"#,
                Kind::Login,
                Some(401),
            ),
            (
                r#"{"httpConnectionFailed":{"httpStatusCode":503}}"#,
                Kind::Busy,
                Some(503),
            ),
            (
                r#"{"httpConnectionFailed":{"httpStatusCode":403}}"#,
                Kind::Unknown,
                Some(403),
            ),
            (
                r#"{"responseTooManyFailedAttempts":{"httpStatusCode":429}}"#,
                Kind::Limit,
                Some(429),
            ),
            (
                r#"{"responseStreamDisconnected":{"httpStatusCode":null}}"#,
                Kind::Offline,
                None,
            ),
            (
                r#"{"activeTurnNotSteerable":{"turnKind":"review"}}"#,
                Kind::Unknown,
                None,
            ),
            (r#""serverOverloaded""#, Kind::Busy, None),
            (r#""usageLimitExceeded""#, Kind::Quota, None),
            (r#""contextWindowExceeded""#, Kind::Length, None),
            (r#""sessionBudgetExceeded""#, Kind::Length, None),
            (r#""modelNotFound""#, Kind::Model, None),
            (r#""cyberPolicy""#, Kind::Refused, None),
            (r#""other""#, Kind::Unknown, None),
        ] {
            let raw = format!(r#"{{"message":"unexpected status","codexErrorInfo":{info}}}"#);
            let f = Failure::provider(&crate::json::parse(raw.as_bytes()).unwrap());
            assert_eq!((f.kind, f.number), (kind, number), "{info}");
            assert_eq!(Failure::from_code(f.code).kind, kind, "{info}");
        }
    }
    #[test]
    fn a_used_up_quota_of_an_agent_stands_in_the_words_of_its_error() {
        for (raw, kind) in [
            (
                r#"{"code":-32603,"message":"Internal error","data":{"details":"Individual quota reached. Resets in 2h"}}"#,
                Kind::Quota,
            ),
            (
                r#"{"code":-32603,"message":"You have exhausted your quota on this model."}"#,
                Kind::Quota,
            ),
            (
                r#"{"code":-32603,"message":"model not found"}"#,
                Kind::Unknown,
            ),
            (
                r#"{"code":-32000,"message":"Authentication required"}"#,
                Kind::Login,
            ),
        ] {
            let f = Failure::agent(&crate::json::parse(raw.as_bytes()).unwrap());
            assert_eq!(f.kind, kind, "{raw}");
        }
    }
    #[test]
    fn a_missing_sign_in_is_known_by_the_own_words() {
        for why in [
            crate::subscription::UNPROVEN,
            crate::subscription::SIGNED_OUT,
        ] {
            let failure = Failure::told(why).unwrap();
            assert!(failure.kind == Kind::Login && failure.unasked());
        }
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

    #[test]
    fn setup_timeouts_survive_ssh_without_exposing_provider_text() {
        let raw = crate::json::parse(br#"{"code":-32603,"message":"workspace routing discovery timed out","data":{"detail":"SECRET"}}"#).unwrap();
        let failure = Failure::provider(&raw);
        assert_eq!(failure.code, "connection_timeout");
        assert_eq!(failure.number, Some(-32603));
        assert!(!failure.message().contains("SECRET"));
        for timeout in [
            "Zaman aşımı. Programı ve bağlantıyı denetle.",
            "Abonelik bağlantısı zaman aşımına uğradı.",
        ] {
            assert_eq!(
                Failure::told(timeout).unwrap().kind,
                Failure::from_code("connection_timeout").kind
            );
        }
    }
}
