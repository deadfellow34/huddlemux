//! Resolve display defaults without starting a provider or reading credentials.
use crate::{chat::Chat, index::Index, json, model::Provider};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, Default, Clone)]
pub struct Choice {
    pub id: String,
    pub levels: Vec<String>,
    pub window: Option<u64>,
    /// The largest window that Codex gives a chat with this model when it is asked for one.
    pub most: Option<u64>,
    /// So many parts of a hundred of a window are left for the conversation. 0: not told.
    pub share: u64,
    pub default: String,
}
#[derive(Debug, Default, Clone)]
pub struct Catalog {
    pub acp: crate::stream::Settings,
    codex: Vec<Choice>,
    cx: (String, String),
    cl: (String, String),
    pub(crate) compact: crate::context_size::Settings,
    /// Codex and Claude settings folders the catalog was read from.
    homes: (PathBuf, PathBuf),
    /// Files read from them, with their modification times then.
    sources: Vec<(PathBuf, Option<SystemTime>)>,
}
const LEVELS: &str = "low medium high xhigh max";
/// Claude Code turns on standing workflow orchestration with the boolean
/// `ultracode` setting, at whichever effort level runs. It is no `--effort`
/// value and goes with `--settings` instead. A choice of effort holds both:
/// `high+ultracode`, or `ultracode` alone while Claude Code picks the level.
pub const ULTRACODE: &str = "ultracode";
/// The level of an effort choice, and whether ultracode goes with it.
pub fn parts(effort: &str) -> (Option<&str>, bool) {
    let (level, ultra) = match effort.strip_suffix(ULTRACODE) {
        Some("") => ("", true),
        Some(rest) if rest.ends_with('+') => (&rest[..rest.len() - 1], true),
        _ => (effort, false),
    };
    let none = matches!(level, "" | "auto") || ultra && level == ULTRACODE;
    ((!none).then_some(level), ultra)
}
/// The choice for a level with or without ultracode. None leaves both to the assistant.
pub fn join(level: Option<&str>, ultra: bool) -> Option<String> {
    match (level, ultra) {
        (Some(level), true) => Some(format!("{level}+{ULTRACODE}")),
        (None, true) => Some(ULTRACODE.into()),
        (level, false) => level.map(String::from),
    }
}
/// Normalizes an English or Turkish effort level name (case-insensitive) to its canonical key.
fn canonical_level(word: &str) -> String {
    let folded: String = word
        .trim()
        .replace(['İ', 'I'], "i")
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match folded.as_str() {
        "auto" | "otomatik" | "automatic" | "default" | "varsayilan" | "varsayılan" => {
            "auto".into()
        }
        "none" | "off" | "kapali" | "kapalı" => "none".into(),
        "minimal" | "lowest" | "en dusuk" | "en düşük" => "minimal".into(),
        "low" | "dusuk" | "düşük" => "low".into(),
        "medium" | "orta" => "medium".into(),
        "high" | "yuksek" | "yüksek" => "high".into(),
        "xhigh" | "very high" | "cok yuksek" | "çok yüksek" => "xhigh".into(),
        "max" | "highest" | "en yuksek" | "en yüksek" => "max".into(),
        "ultra" => "ultra".into(),
        "persistent" => "persistent".into(),
        "ultracode" => ULTRACODE.into(),
        _ => word.trim().to_owned(),
    }
}
/// What typed words make of the choice so far. As in Claude Code, a level leaves
/// ultracode as it was, and `ultracode` or `ultracode off` leaves the level.
/// Accepts canonical English keys as well as English and Turkish display names.
pub fn typed(words: &str, now: Option<&str>) -> Option<String> {
    let (level, ultra) = now.map_or((None, false), parts);
    let tokens: Vec<String> = words
        .split_whitespace()
        .map(|w| w.replace(['İ', 'I'], "i").to_lowercase())
        .collect();
    let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
    match refs[..] {
        [ULTRACODE] | [ULTRACODE, "on" | "acik" | "açık"] => join(level, true),
        [ULTRACODE, "off" | "kapali" | "kapalı"] => join(level, false),
        _ => {
            let trimmed = words.trim();
            let (raw_level, with) = if let Some(prefix) = trimmed
                .rsplit_once('+')
                .filter(|(_, tail)| tail.trim().eq_ignore_ascii_case(ULTRACODE))
                .map(|(head, _)| head.trim())
            {
                (canonical_level(prefix), true)
            } else {
                let norm = canonical_level(trimmed);
                if norm == ULTRACODE {
                    (String::new(), true)
                } else {
                    (norm, false)
                }
            };
            let lvl = (!matches!(raw_level.as_str(), "" | "auto")).then_some(raw_level.as_str());
            join(lvl, with || ultra)
        }
    }
}
/// Levels used for Codex subscription models when Codex has not written its
/// model cache yet, matching what that cache lists for them.
const CODEX_FALLBACK: [(&str, &str); 4] = [
    (
        "gpt-6.3-astra",
        "low medium high xhigh max ultra persistent",
    ),
    ("gpt-6.2-sol", "low medium high xhigh max ultra"),
    ("gpt-6.1-terra", "low medium high xhigh max ultra"),
    ("gpt-6-luna", LEVELS),
];
/// What Claude Code calls the newest model of a family, whichever that is.
const FAMILIES: [&str; 4] = ["opus", "sonnet", "haiku", "fable"];
/// The single models of Claude, for a chat that stays on one.
const CLAUDE: [&str; 6] = [
    "claude-haiku-5-5",
    "claude-sonnet-5-6",
    "claude-opus-5-6",
    "claude-fable-5-2",
    // The ones before them, for chats and accounts that use them.
    "claude-sonnet-5-5",
    "claude-opus-5-5",
];
/// Whether a name always means the newest model of its family.
pub fn newest(id: &str) -> bool {
    FAMILIES.contains(&id)
}
/// Whether a model that was asked for as `picked` can be the one that tells `name` as its
/// own. Claude Code takes "opus" and "claude-opus-5-6[1m]" and says "claude-opus-5-6".
pub fn means(picked: &str, name: &str) -> bool {
    let plain = |s| str::strip_suffix(s, "[1m]").unwrap_or(s);
    let (picked, name) = (plain(picked), plain(name));
    let family = || name.strip_prefix("claude-")?.strip_prefix(picked);
    picked == name || newest(picked) && family().is_some_and(|rest| rest.starts_with('-'))
}
/// Levels for a model the catalog does not list: the provider's usual set.
fn unlisted(chat: &Chat) -> String {
    match (chat.connection.provider(), chat.connection.api()) {
        (Provider::Claude, false) => format!("{LEVELS} {ULTRACODE}"),
        _ => LEVELS.into(),
    }
}
fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}
fn read(path: &Path, limit: u64) -> Option<String> {
    let mut s = String::new();
    File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_string(&mut s)
        .ok()?;
    (s.len() <= limit as usize).then_some(s)
}
fn valid(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.len() <= 100
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_:.[]".contains(&b))
}
fn setting(s: &str) -> String {
    if valid(s) { s.into() } else { String::new() }
}
fn config(text: &str, key: &str) -> String {
    for line in text
        .lines()
        .map(str::trim)
        .take_while(|s| !s.starts_with('['))
    {
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == key
        {
            let v = v.trim();
            if let Some(quote @ ('"' | '\'')) = v.chars().next()
                && let Some((value, _)) = v[1..].split_once(quote)
            {
                return setting(value);
            }
        }
    }
    String::new()
}
/// Where Codex keeps its sign-in, when the user chose that. The word is one of its settings.
pub(crate) fn login_store(codex: &Path) -> String {
    let text = read(&codex.join("config.toml"), 1024 * 1024).unwrap_or_default();
    config(&text, "cli_auth_credentials_store")
}
fn fixed(id: &str, levels: &str, window: Option<u64>) -> Choice {
    Choice {
        id: id.into(),
        levels: levels.split_whitespace().map(String::from).collect(),
        window,
        ..Choice::default()
    }
}
impl Catalog {
    pub fn load(data: &Index) -> Self {
        let own = Self::from_homes(data.home(Provider::Codex), data.home(Provider::Claude));
        own.with_env()
    }
    fn with_env(mut self) -> Self {
        self.compact = self.compact.with_env(|key| std::env::var(key).ok());
        self
    }
    pub fn from_homes(root: &Path, claude: &Path) -> Self {
        let sources = [
            root.join("config.toml"),
            claude.join("settings.json"),
            root.join("models_cache.json"),
        ]
        .map(|p| {
            let at = modified(&p);
            (p, at)
        })
        .to_vec();
        let config_txt = read(&root.join("config.toml"), 1024 * 1024).unwrap_or_default();
        let mut c = Self {
            cx: (
                config(&config_txt, "model"),
                config(&config_txt, "model_reasoning_effort"),
            ),
            homes: (root.to_owned(), claude.to_owned()),
            sources,
            ..Self::default()
        };
        if let Some(text) = read(&claude.join("settings.json"), 2 * 1024 * 1024)
            && let Some(v) = json::parse(text.as_bytes())
        {
            c.cl = (setting(v["model"].text()), setting(v["effortLevel"].text()));
            c.compact = crate::context_size::Settings::read(&v);
        }
        if let Some(text) = read(&root.join("models_cache.json"), 8 * 1024 * 1024)
            && let Some(v) = json::parse(text.as_bytes())
        {
            for m in v["models"].items() {
                let id = m["slug"].text();
                if !valid(id) || !matches!(m["visibility"].text(), "list" | "") {
                    continue;
                }
                let pct = m["effective_context_window_percent"]
                    .number::<u64>()
                    .unwrap_or(100)
                    .min(100);
                let usable = |key: &str| {
                    let n = m[key].number::<u64>()?.saturating_mul(pct) / 100;
                    (n > 0).then_some(n)
                };
                let most = usable("max_context_window");
                let window = usable("context_window").or(most);
                let levels = m["supported_reasoning_levels"]
                    .items()
                    .iter()
                    .map(|l| l["effort"].text())
                    .filter(|s| valid(s))
                    .map(String::from)
                    .collect();
                c.codex.push(Choice {
                    id: id.into(),
                    levels,
                    window,
                    most: most.or(window),
                    share: pct,
                    default: setting(m["default_reasoning_level"].text()),
                });
            }
        }
        c
    }
    /// True when a source file changed since load, for example after Codex
    /// refreshed its model cache with new models or levels.
    pub fn stale(&self) -> bool {
        self.sources.iter().any(|(path, at)| modified(path) != *at)
    }
    /// Reloads a stale catalog from the same folders, keeping the ACP
    /// settings of the session. Returns whether it reloaded.
    pub fn refresh(&mut self) -> bool {
        if !self.stale() {
            return false;
        }
        let (codex, claude) = &self.homes;
        *self = Self {
            acp: std::mem::take(&mut self.acp),
            ..Self::from_homes(codex, claude).with_env()
        };
        true
    }
    /// Whether the account itself reported this Codex model, and with this level of effort when
    /// it named any. The fixed list says nothing about an account.
    pub(crate) fn reported(&self, id: &str, level: &str) -> bool {
        let able = |m: &Choice| m.levels.is_empty() || m.levels.iter().any(|l| l == level);
        self.codex.iter().any(|m| m.id == id && able(m))
    }
    pub fn models(&self, chat: &Chat) -> Vec<Choice> {
        match (chat.connection.provider(), chat.connection.api()) {
            (Provider::Acp(_), _) => vec![],
            (Provider::Codex, false) if !self.codex.is_empty() => self.codex.clone(),
            (Provider::Codex, false) => CODEX_FALLBACK
                .map(|(m, levels)| fixed(m, levels, None))
                .to_vec(),
            (Provider::Codex, true) => vec![
                fixed("gpt-5.4-mini", "none low medium high xhigh", Some(400_000)),
                fixed("gpt-6.3-astra", LEVELS, Some(1_050_000)),
                fixed("gpt-6.2-sol", LEVELS, Some(1_050_000)),
                fixed(
                    "gpt-6.1-terra",
                    "none low medium high xhigh max",
                    Some(1_050_000),
                ),
                fixed(
                    "gpt-6-luna",
                    "none low medium high xhigh max",
                    Some(1_050_000),
                ),
            ],
            // How much a single model holds depends on the plan of the account.
            (Provider::Claude, false) => (FAMILIES.iter().chain(&CLAUDE))
                .map(|m| fixed(m, &unlisted(chat), None))
                .collect(),
            (Provider::Claude, true) => CLAUDE.map(|m| fixed(m, LEVELS, Some(1_000_000))).to_vec(),
        }
    }
    /// Apply a configured default only to models that support it.
    pub(crate) fn default_effort<'a>(&'a self, chat: &Chat, model: &'a Choice) -> &'a str {
        let configured = if chat.connection.provider() == Provider::Codex {
            &self.cx.1
        } else {
            &self.cl.1
        };
        if !chat.connection.api() && !configured.is_empty() && model.levels.contains(configured) {
            configured
        } else {
            &model.default
        }
    }
    /// The model of a chat, and what the chat was given of it.
    pub fn current(&self, chat: &Chat) -> Choice {
        let mut model = self.taken(chat);
        // Until Codex reports its window, the one that it was asked for counts.
        if chat.connection.subscription()
            && let (Provider::Codex, Some(asked)) =
                (chat.connection.provider(), chat.requested_window)
            && model.share > 0
        {
            let usable = asked.saturating_mul(model.share) / 100;
            model.window = Some(model.most.map_or(usable, |most| usable.min(most)))
        }
        model
    }
    /// The model of a chat as it is by itself.
    pub(crate) fn taken(&self, chat: &Chat) -> Choice {
        if chat.connection.profile().is_some() {
            return Choice {
                id: chat
                    .model
                    .clone()
                    .unwrap_or_else(|| "Asistan varsayılanı".into()),
                default: chat.effort.clone().unwrap_or_default(),
                ..Choice::default()
            };
        }
        let (name, _) = if chat.connection.provider() == Provider::Codex {
            &self.cx
        } else {
            &self.cl
        };
        let id = match chat.model.as_deref() {
            Some(m) => m,
            None if chat.connection.api() => crate::api::default_model(chat.connection.provider()),
            None if !name.is_empty() => name,
            _ => "otomatik",
        };
        let mut model = self
            .models(chat)
            .into_iter()
            .find(|m| m.id == id)
            .unwrap_or_else(|| fixed(id, &unlisted(chat), None));
        model.default = self.default_effort(chat, &model).to_owned();
        if let Some(effort) = &chat.effort {
            let (level, ultra) = parts(effort);
            // Ultracode alone leaves the level as it is.
            let own = parts(&model.default).0.filter(|_| ultra);
            let effort = join(level.or(own), ultra);
            model.default = effort.unwrap_or_default()
        }
        if model.default.is_empty() {
            model.default = "auto".into()
        }
        model
    }
    pub fn validate(&self, chat: &Chat) -> Result<(), String> {
        if chat.connection.profile().is_some() {
            return Ok(());
        }
        let current = self.current(chat);
        let has = |level: &str| current.levels.iter().any(|l| l == level);
        let (level, ultra) = chat.effort.as_deref().map_or((None, false), parts);
        if level.is_some_and(|l| !has(l)) || ultra && !has(ULTRACODE) {
            let both = if has(ULTRACODE) {
                "\n  Birlikte de seçilir, örneğin  high+ultracode"
            } else {
                ""
            };
            return Err(format!(
                "{} için effort seçenekleri  auto  {}{both}",
                current.id,
                current.levels.join("  ")
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::Connection;
    use std::{fs, time::Duration};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ortak-catalog-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("codex")).unwrap();
        fs::create_dir_all(dir.join("claude")).unwrap();
        dir
    }
    fn cache(dir: &Path, models: &[(&str, &str)], age: u64) {
        let list = models
            .iter()
            .map(|(id, levels)| {
                let levels = levels
                    .split_whitespace()
                    .map(|l| format!(r#"{{"effort":"{l}"}}"#))
                    .collect::<Vec<_>>()
                    .join(",");
                format!(r#"{{"slug":"{id}","visibility":"list","supported_reasoning_levels":[{levels}]}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        let path = dir.join("codex/models_cache.json");
        fs::write(&path, format!(r#"{{"models":[{list}]}}"#)).unwrap();
        // Set the time outright: two writes within a second can share one.
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000 + age);
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }
    fn chat(c: Connection, model: Option<&str>) -> Chat {
        Chat::at(c, "/".into(), model.map(String::from)).unwrap()
    }
    fn levels(cat: &Catalog, c: Connection, model: &str) -> Vec<String> {
        cat.current(&chat(c, Some(model))).levels
    }

    #[test]
    fn codex_levels_follow_the_model_cache_when_it_changes() {
        let dir = folder("cache");
        cache(
            &dir,
            &[("gpt-6.3-astra", "low medium high xhigh max ultra")],
            0,
        );
        let mut cat = Catalog::from_homes(&dir.join("codex"), &dir.join("claude"));
        assert!(!levels(&cat, Connection::Codex, "gpt-6.3-astra").contains(&"persistent".into()));
        assert!(!cat.stale());
        assert!(!cat.refresh());

        cache(
            &dir,
            &[(
                "gpt-6.3-astra",
                "low medium high xhigh max ultra persistent",
            )],
            60,
        );
        assert!(cat.stale());
        cat.acp.effort.current = "keep".into();
        assert!(cat.refresh());
        assert_eq!(cat.acp.effort.current, "keep");
        assert!(!cat.stale());
        let astra = chat(Connection::Codex, Some("gpt-6.3-astra"));
        let mut pick = astra.clone();
        pick.effort = Some("persistent".into());
        assert!(cat.validate(&pick).is_ok());
        assert!(levels(&cat, Connection::Codex, "gpt-6.3-astra").contains(&"persistent".into()));

        // A cache that goes away falls back to the fixed list, which keeps
        // the levels Codex lists for its current models.
        fs::remove_file(dir.join("codex/models_cache.json")).unwrap();
        assert!(cat.refresh());
        assert!(levels(&cat, Connection::Codex, "gpt-6.3-astra").contains(&"persistent".into()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn codex_fallback_matches_what_each_model_offers() {
        let cat = Catalog::default();
        let astra = levels(&cat, Connection::Codex, "gpt-6.3-astra");
        assert!(astra.ends_with(&["ultra".into(), "persistent".into()]));
        let sol = levels(&cat, Connection::Codex, "gpt-6.2-sol");
        assert!(sol.contains(&"ultra".into()) && !sol.contains(&"persistent".into()));
        let luna = levels(&cat, Connection::Codex, "gpt-6-luna");
        assert_eq!(luna.join(" "), LEVELS);
    }

    #[test]
    fn claude_code_offers_ultracode_but_the_api_does_not() {
        let cat = Catalog::default();
        for model in ["opus", "fable", "claude-opus-5-5[1m]"] {
            assert!(
                levels(&cat, Connection::Claude, model).contains(&ULTRACODE.into()),
                "{model}"
            );
        }
        let mut pick = chat(Connection::Claude, None);
        pick.effort = Some(ULTRACODE.into());
        assert!(cat.validate(&pick).is_ok());

        assert!(
            !levels(&cat, Connection::Anthropic, "claude-opus-5-5").contains(&ULTRACODE.into())
        );
        let mut api = chat(Connection::Anthropic, Some("claude-opus-5-5"));
        api.effort = Some(ULTRACODE.into());
        assert!(cat.validate(&api).is_err());
        assert!(!levels(&cat, Connection::Codex, "gpt-6.3-astra").contains(&ULTRACODE.into()));
    }

    #[test]
    fn ultracode_goes_with_every_level_of_claude_code() {
        let rows = [
            ("auto", None, false),
            ("high", Some("high"), false),
            ("ultracode", None, true),
            ("auto+ultracode", None, true),
            ("ultracode+ultracode", None, true),
            ("high+ultracode", Some("high"), true),
        ];
        for (effort, level, ultra) in rows {
            assert_eq!(parts(effort), (level, ultra), "{effort}");
            let again = join(level, ultra);
            assert_eq!(
                again.as_deref().map_or((None, false), parts),
                (level, ultra)
            );
        }
        let cat = Catalog::default();
        let fits = |c: Connection, effort: &str| {
            let mut chat = chat(c, None);
            chat.select(None, Some(effort.into())).unwrap();
            cat.validate(&chat)
        };
        for level in LEVELS.split(' ') {
            assert!(fits(Connection::Claude, &format!("{level}+{ULTRACODE}")).is_ok());
        }
        let no = fits(Connection::Claude, "ultra+ultracode").unwrap_err();
        assert!(no.contains("high+ultracode"), "{no}");
        for c in [Connection::Codex, Connection::Anthropic] {
            assert!(!fits(c, "high+ultracode").unwrap_err().contains('+'));
        }
    }

    #[test]
    fn typing_a_level_or_ultracode_leaves_the_other_one() {
        let both = Some("high+ultracode");
        for (words, now, then) in [
            ("ultracode", Some("high"), both),
            ("ultracode on", Some("high"), both),
            ("high", Some("ultracode"), both),
            ("high+ultracode", None, both),
            ("ultracode off", both, Some("high")),
            ("max", both, Some("max+ultracode")),
            ("auto", both, Some("ultracode")),
            ("auto", Some("high"), None),
            ("ultracode off", Some("ultracode"), None),
            ("yüksek", None, Some("high")),
            ("Yüksek", None, Some("high")),
            ("very high", None, Some("xhigh")),
            ("çok yüksek", None, Some("xhigh")),
            ("highest", None, Some("max")),
            ("en yüksek", None, Some("max")),
            ("düşük", None, Some("low")),
            ("orta", None, Some("medium")),
            ("otomatik", Some("high"), None),
            ("automatic", Some("high"), None),
            ("yüksek+ultracode", None, both),
            ("ultracode kapalı", both, Some("high")),
            ("ultracode açık", Some("high"), both),
        ] {
            assert_eq!(typed(words, now).as_deref(), then, "{words} {now:?}");
        }
    }

    #[test]
    fn ultracode_shows_the_level_of_the_settings_of_claude_code() {
        let dir = folder("ultracode");
        fs::write(
            dir.join("claude/settings.json"),
            r#"{"effortLevel":"medium"}"#,
        )
        .unwrap();
        let cat = Catalog::from_homes(&dir.join("codex"), &dir.join("claude"));
        let mut chat = chat(Connection::Claude, Some("opus"));
        let shown = |chat: &Chat| cat.current(chat).default;
        assert_eq!(shown(&chat), "medium");
        chat.effort = Some(ULTRACODE.into());
        assert_eq!(shown(&chat), "medium+ultracode");
        chat.effort = Some("max+ultracode".into());
        assert_eq!(shown(&chat), "max+ultracode");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_claude_api_offers_the_newest_models_first() {
        let cat = Catalog::default();
        let models = cat.models(&chat(Connection::Anthropic, None));
        let names: Vec<_> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            names,
            [
                "claude-haiku-5-5",
                "claude-sonnet-5-6",
                "claude-opus-5-6",
                "claude-fable-5-2",
                "claude-sonnet-5-5",
                "claude-opus-5-5",
            ]
        );
        for m in &models {
            assert_eq!(
                (m.levels.join(" ").as_str(), m.window),
                (LEVELS, Some(1_000_000))
            );
        }
    }

    #[test]
    fn claude_code_offers_the_newest_ones_and_single_models() {
        let cat = Catalog::default();
        let ids = |c| -> Vec<_> {
            let models = cat.models(&chat(c, None)).into_iter();
            models.map(|m| m.id).collect()
        };
        let (own, api) = (ids(Connection::Claude), ids(Connection::Anthropic));
        let (families, single) = own.split_at(4);
        assert!(families.iter().all(|id| newest(id)) && !single.iter().any(|id| newest(id)));
        assert_eq!(single, api);
        let offered = levels(&cat, Connection::Claude, "claude-opus-5-6");
        assert_eq!(offered.join(" "), format!("{LEVELS} {ULTRACODE}"));
    }

    #[test]
    fn a_commit_message_takes_a_small_model_that_the_account_has() {
        use crate::git::message::model;
        let dir = folder("message");
        let open = chat(Connection::Codex, Some("gpt-6.3-astra"));
        let with = |models: &[(&str, &str)]| {
            cache(&dir, models, 0);
            let cat = Catalog::from_homes(&dir.join("codex"), &dir.join("claude"));
            model(&cat, &open, Provider::Codex)
        };
        let (luna, astra) = (("gpt-6-luna", "low"), ("gpt-6.3-astra", "low"));
        assert_eq!(with(&[astra, luna]).as_deref(), Some("gpt-6-luna"));
        assert_eq!(with(&[astra]).as_deref(), Some("gpt-6.3-astra"));
        // The program knows better than a model that nobody reported.
        assert_eq!(with(&[("gpt-7", "low")]), None);
        // And than one that cannot work with the little effort that is always asked for.
        assert_eq!(with(&[("gpt-6.3-astra", "medium high")]), None);
        let cat = Catalog::default();
        assert_eq!(model(&cat, &open, Provider::Codex), None);
        let claude = model(&cat, &open, Provider::Claude);
        assert_eq!(claude.as_deref(), Some("haiku"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_top_level_defaults() {
        let input = "model = 'first' # note\n[profiles.work]\nmodel = \"other\"\nmodel_reasoning_effort = 'high'";
        assert_eq!(config(input, "model"), "first");
        assert!(config(input, "model_reasoning_effort").is_empty());
    }
}
