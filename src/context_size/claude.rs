//! What Claude Code does by itself, as its documentation says it: models of today have a
//! window of 1M and are summarised near 400K, older ones have 200K.
use crate::json::Value;

pub(super) const LEAST: u64 = 100_000;
/// It makes the summary so much before the chosen size: near 367K of 400K, near 967K of 1M.
pub(super) const FREE: u64 = 33_000;
const MILLION: u64 = 1_000_000;
const USUAL: u64 = 400_000;
const OLD: u64 = 200_000;

/// What the user has set in Claude Code. It is only read, never written.
#[derive(Clone, Debug, Default)]
pub(crate) struct Settings {
    /// For every model, and then for single ones.
    all: Option<u64>,
    models: Vec<(String, u64)>,
    /// The windows of 1M are turned off.
    small: bool,
}
/// The size of a setting. Claude Code takes a smaller one as the smallest.
fn size(v: &Value<'_>) -> Option<u64> {
    let n = v.number::<u64>()?;
    (n > 0).then(|| n.max(LEAST))
}
impl Settings {
    pub fn read(settings: &Value<'_>) -> Self {
        let models = match &settings["modelSettings"] {
            Value::Object(rows) => rows
                .iter()
                .take(64)
                .filter_map(|(id, v)| Some((id.to_string(), size(&v["autoCompactWindow"])?)))
                .collect(),
            _ => Vec::new(),
        };
        Self {
            all: size(&settings["autoCompactWindow"]),
            models,
            small: false,
        }
    }
    /// What stands in the environment that Claude Code gets from Huddlemux.
    pub fn with_env(mut self, get: impl Fn(&str) -> Option<String>) -> Self {
        let set = get(super::CLAUDE_WINDOW).and_then(|s| super::read::size(&s));
        if let Some(super::Size::Tokens(n)) = set {
            (self.all, self.models) = (Some(n.max(LEAST)), Vec::new())
        }
        let off = get("CLAUDE_CODE_DISABLE_1M_CONTEXT");
        self.small = off.is_some_and(|s| matches!(s.trim(), "1" | "true"));
        self
    }
    /// What a chat with this model takes by itself, and at most.
    pub(super) fn limits(&self, model: &str) -> (u64, u64) {
        let (plain, long) = match model.strip_suffix("[1m]") {
            Some(plain) => (plain, true),
            None => (model, false),
        };
        let native = native(plain);
        let most = match (native, long) {
            _ if self.small => OLD,
            (true, _) | (_, true) => MILLION,
            _ => OLD,
        };
        let own = self.models.iter().find(|(id, _)| id == plain);
        let set = own.map(|(_, n)| *n).or(self.all);
        // An old model with the long window uses all of it.
        let usual = if native { USUAL } else { most };
        (set.unwrap_or(usual).min(most), most)
    }
}
/// Whether a model has 1M without being asked for it. The names of families always mean
/// their newest model, and Claude Code takes one that it does not know for a new one.
fn native(model: &str) -> bool {
    let name = model.strip_prefix("claude-").unwrap_or(model);
    let mut parts = name.split('-');
    let family = parts.next().unwrap_or_default();
    let mut number = || parts.next().and_then(|s| s.parse::<u32>().ok());
    // "claude-3-5-sonnet" names its number first.
    if family.parse::<u32>().is_ok() {
        return false;
    }
    let Some(major) = number() else {
        return true;
    };
    // A date is no minor version: "claude-sonnet-4-20250514".
    let version = (major, number().filter(|n| *n < 100).unwrap_or(0));
    match family {
        "opus" => version >= (4, 7),
        "sonnet" => version >= (5, 0),
        "haiku" => version >= (5, 5),
        _ => true,
    }
}
