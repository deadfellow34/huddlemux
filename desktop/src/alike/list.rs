//! Which settings the two computers have in common, and which stay on each of them. Every
//! entry of desktop.json is in one of the two lists. A test fails for a new one that is in
//! neither, so somebody has to decide.
//!
//! What stays: everything secret, connections, folders, what belongs to one screen, what
//! deletes chats, and whatever lets an assistant do more by itself.
use crate::seek::plain;
use huddlemux_core::persona::CHOICES;
use serde_json::{Map, Value, json};

/// Entries that make one setting: they go together or not at all.
pub struct Part {
    pub name: &'static str,
    pub title: &'static str,
    /// "outside.key" is the entry "key" inside of "outside".
    pub keys: &'static [&'static str],
}
const fn part(name: &'static str, title: &'static str, keys: &'static [&'static str]) -> Part {
    Part { name, title, keys }
}
pub const TRAVELS: &[Part] = &[
    // How it looks.
    part(
        "colors",
        "Tema ve renkler",
        &["theme", "night", "day", "paint", "accent", "day_accent"],
    ),
    part("face", "Arayüz ve mesaj yazı tipi", &["face"]),
    part("code-face", "Kod yazı tipi", &["code_face"]),
    part(
        "scrollbars",
        "Belirgin kaydırma çubukları",
        &["bold_scrollbars"],
    ),
    part("simple", "Sade arayüz", &["simple"]),
    part("motion", "Geçişler", &["motion"]),
    part("language", "Uygulama dili", &["language"]),
    // How it reads.
    part("line-spacing", "Satır aralığı", &["line_spacing"]),
    part("density", "Mesaj yoğunluğu", &["compact"]),
    part("width", "Sohbet genişliği", &["chat_width"]),
    part("clock", "Saatleri göster", &["clock"]),
    part("gauges", "Bağlam ve kota", &["gauges"]),
    part("depth", "Ayrıntı düzeyi", &["summary", "detail"]),
    part("steps", "Araç adımlarını göster", &["steps"]),
    part("expand", "Yanıt sürerken açık tut", &["expand"]),
    part("collapse", "Yanıt bitince daralt", &["collapse"]),
    part(
        "thoughts",
        "Özeti gösterilen asistanlar",
        &["hidden_summaries"],
    ),
    part("reading", "Öneriler ve düşünceler", &["reading"]),
    part("agents", "Alt ajanları göster", &["subagents"]),
    part("waiting-words", "Bekleme sözcükleri", &["waiting_words"]),
    part("grouped", "Sohbet listesinin düzeni", &["grouped"]),
    // What it does.
    part("keys", "Kısayollar", &["keys"]),
    part("summon", "Her yerden çağır", &["outside.key"]),
    part("enter", "Enter", &["enter"]),
    part("direct", "Yanıt sürerken yazdığın mesaj", &["direct"]),
    part("limits", "Eş zamanlı alt ajan sınırı", &["agent_limits"]),
    part("usual", "Varsayılan asistan ve model", &["usual"]),
    part(
        "context-size",
        "Yeni sohbetlerde bağlam boyutu",
        &["context_sizes"],
    ),
    part("cheaper", "Hafif işte daha ucuz model öner", &["cheaper"]),
    part("cap", "Harcama sınırı", &["cap"]),
    part(
        "quota-warning",
        "Kota uyarı eşiği",
        &["low", "quota_warn_at"],
    ),
    part(
        "quota-mode",
        "Kota yenileme",
        &["auto_quota", "background_quota"],
    ),
    part("alerts", "Sistem bildirimleri", &["alerts"]),
    part("sound", "Bildirim sesi", &["outside.sound"]),
    part(
        "tray",
        "Pencere kapanınca tepside çalışmaya devam et",
        &["outside.stays"],
    ),
    part("resume", "Kaldığım yerden devam et", &["resume"]),
    part(
        "apart",
        "Yeni sohbeti projenin kopyasında başlat",
        &["apart"],
    ),
    part("checks", "Commit öncesi inceleme", &["checks"]),
    part(
        "checkpoint",
        "Mesajdan önce dosyaları sakla",
        &["auto_checkpoint"],
    ),
    part(
        "auto-update",
        "Güncellemeleri kendiliğinden denetle",
        &["auto_update"],
    ),
];
#[cfg(test)]
pub const STAYS: &[&str] = &[
    // Folders, projects and chats of this computer. The pins of the computer in the
    // middle go with its chats (local.rs).
    "project",
    "recent",
    "scope",
    "folded",
    "closed",
    "commands",
    "setup",
    "copies",
    "along",
    "nested",
    "pins",
    // One screen is not like the other.
    "zoom",
    "font",
    "split",
    "aside",
    "left",
    "right",
    "beside",
    "panel",
    "bottom",
    "details_folded",
    "git_list",
    "layout",
    // What the user has seen here.
    "read_news",
    "welcome",
    "guide",
    "old_chats",
    "outside.told",
    // The power, the memory, the programs and the locked screen of this computer.
    "awake",
    "release_idle",
    "idle_minutes",
    "editor",
    "outside.content",
    "far",
    // They let an assistant do more without a question.
    "bypass_policy",
    "begin",
];
/// The same for persona.json, besides its choices.
pub const PERSONA: [&str; 6] = ["name", "work", "about", "rules", "notes", "memory"];
/// Claude in Chrome is a right, and the browser is one of this computer.
#[cfg(test)]
pub const PERSONA_STAYS: [&str; 1] = ["chrome"];

pub const DESKTOP: &str = "desktop";
pub const PERSON: &str = "persona";
pub const PROMPT: &str = "prompt";
pub const CHAT: &str = "chat";
/// The kinds that can be taken away again. The others always say something.
pub const LOOSE: [&str; 2] = [PROMPT, CHAT];

pub fn key(kind: &str, name: &str) -> String {
    format!("{kind}/{name}")
}
/// Two names that the shelf takes for one are one here as well.
pub fn prompt_key(name: &str) -> String {
    key(PROMPT, &plain(name))
}
pub fn part_of(name: &str) -> Option<&'static Part> {
    TRAVELS.iter().find(|part| part.name == name)
}
pub fn persona_keys() -> impl Iterator<Item = &'static str> {
    CHOICES.iter().map(|choice| choice.key).chain(PERSONA)
}
/// Whether this version knows what it is. Anything else is left as it is.
pub fn ours(key: &str) -> bool {
    match key.split_once('/') {
        Some((DESKTOP, name)) => part_of(name).is_some(),
        Some((PERSON, name)) => persona_keys().any(|own| own == name),
        Some((kind, _)) => LOOSE.contains(&kind),
        None => false,
    }
}
/// The name of a setting, when its arrival is worth a word. The assistant that was used
/// last and the names of chats change all the time.
pub fn title(key: &str, value: Option<&Value>) -> Option<String> {
    let (kind, name) = key.split_once('/')?;
    match kind {
        DESKTOP if name == "usual" => None,
        DESKTOP => part_of(name).map(|part| part.title.into()),
        PERSON => Some("Kişiselleştirme".into()),
        PROMPT => {
            let own = value.and_then(|v| v["name"].as_str());
            Some(format!("/{}", own.unwrap_or(name)))
        }
        _ => None,
    }
}

fn entry<'a>(all: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    match key.split_once('.') {
        Some((outer, inner)) => all.get(outer)?.get(inner),
        None => all.get(key),
    }
}
/// What a part says in these settings.
pub fn read(part: &Part, all: &Map<String, Value>) -> Value {
    let one = |key: &&str| {
        let value = entry(all, key).cloned().unwrap_or(Value::Null);
        ((*key).to_owned(), value)
    };
    Value::Object(part.keys.iter().map(one).collect())
}
/// Puts what a part says into these settings.
pub fn write(part: &Part, value: &Value, all: &mut Map<String, Value>) {
    for key in part.keys {
        let Some(new) = value.get(*key).cloned() else {
            continue;
        };
        match key.split_once('.') {
            None => {
                all.insert((*key).into(), new);
            }
            Some((outer, inner)) => {
                let there = all.entry(outer).or_insert_with(|| json!({}));
                if !there.is_object() {
                    *there = json!({})
                }
                there[inner] = new
            }
        }
    }
}
