//! After how many days Claude Code deletes a chat: what its settings say, and the one key
//! that is written there, only when the user has chosen it. All the rest of that file stays
//! letter by letter as it is.
use crate::{
    json::{self, Value},
    system,
};
use std::{
    fs, io,
    ops::Range,
    path::{Path, PathBuf},
};

pub const KEY: &str = "cleanupPeriodDays";
/// What counts without a word of the user.
pub const USUAL: u32 = 30;
/// A hundred years. Claude Code has no word for never, and takes no 0.
pub const NEVER: u32 = 36_500;
/// More days than this can only be meant as never.
pub const MOST: u32 = 3_650;
const LARGE: u64 = 8 * 1024 * 1024;
const BOM: &str = "\u{feff}";

pub(super) const BROKEN: &str = "Claude’un ayar dosyası bozuk, bu yüzden dokunulmadı. Claude bu durumda sohbet de silmiyor. Dosyayı düzeltip yeniden dene.";
pub(super) const MANAGED: &str =
    "Bu bilgisayarda süreyi kuruluşun yönetim ayarı belirliyor, buradan değiştirilemez.";

/// Who has said for how long chats are kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Usual,
    User,
    /// Whoever manages the computer. That counts more than the user.
    Managed,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Period {
    pub days: u32,
    pub source: Source,
    /// The file of the user cannot be read. Claude Code deletes nothing then.
    pub broken: bool,
}
impl Period {
    pub fn never(&self) -> bool {
        self.days > MOST
    }
    /// The days after which a chat goes. None when none does.
    pub fn ends(&self) -> Option<u32> {
        (!self.never() && !self.broken).then_some(self.days)
    }
}

/// The files of whoever manages the computer, the strongest first.
pub fn managed(claude: &Path) -> Vec<PathBuf> {
    let computer = Path::new(if cfg!(windows) {
        "C:\\Program Files\\ClaudeCode"
    } else if cfg!(target_os = "macos") {
        "/Library/Application Support/ClaudeCode"
    } else {
        "/etc/claude-code"
    });
    let parts = fs::read_dir(computer.join("managed-settings.d"));
    let parts = parts.into_iter().flatten().flatten().map(|i| i.path());
    let mut parts: Vec<_> = parts
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    parts.sort();
    let mut all = vec![claude.join("remote-settings.json")];
    // A later part counts more than an earlier one, and each more than the file itself.
    all.extend(parts.into_iter().rev());
    all.push(computer.join("managed-settings.json"));
    all
}
fn text(path: &Path) -> io::Result<Option<String>> {
    let meta = match fs::metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound && !path.is_symlink() => return Ok(None),
        meta => meta?,
    };
    if !meta.is_file() || meta.len() > LARGE {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::read_to_string(path).map(Some)
}
fn object(text: &str) -> Option<Value<'_>> {
    let text = text.strip_prefix(BOM).unwrap_or(text);
    json::parse(text.as_bytes()).filter(|v| matches!(v, Value::Object(_)))
}
fn days(v: &Value<'_>) -> Option<u32> {
    let days = v[KEY].number::<f64>().filter(|n| *n >= 1.)?;
    Some(days.min(f64::from(NEVER)) as u32)
}
pub fn read(claude: &Path, managed: &[PathBuf]) -> Period {
    let forced = managed.iter().find_map(|path| {
        let text = text(path).ok()??;
        days(&object(&text)?)
    });
    if let Some(days) = forced {
        return Period {
            days,
            source: Source::Managed,
            broken: false,
        };
    }
    let usual = |broken| Period {
        days: USUAL,
        source: Source::Usual,
        broken,
    };
    let text = match text(&claude.join("settings.json")) {
        Ok(None) => return usual(false),
        Ok(Some(text)) => text,
        Err(_) => return usual(true),
    };
    if text.trim().is_empty() {
        return usual(false);
    }
    let Some(v) = object(&text) else {
        return usual(true);
    };
    match days(&v) {
        Some(days) => Period {
            days,
            source: Source::User,
            broken: false,
        },
        // Claude Code takes neither 0 nor a word, and then it does not delete.
        None => usual(v[KEY].exists()),
    }
}
/// Writes the days into the settings of the user, or takes them out again.
pub fn write(claude: &Path, managed: &[PathBuf], days: Option<u32>) -> Result<(), String> {
    if days.is_some_and(|n| n == 0 || n > NEVER) {
        return Err("Gün sayısı 1 ile 3650 arasında olmalı.".into());
    }
    if read(claude, managed).source == Source::Managed {
        return Err(MANAGED.into());
    }
    if !claude.is_dir() {
        return Err("Claude Code bu bilgisayarda henüz kullanılmamış.".into());
    }
    let file = claude.join("settings.json");
    let unread = |_| "Claude’un ayar dosyası okunamadı, bu yüzden dokunulmadı.".to_owned();
    let old = text(&file).map_err(unread)?;
    let before = old.as_deref().unwrap_or_default();
    let new = changed(before, days).ok_or(BROKEN)?;
    if new == before {
        return Ok(());
    }
    // Claude Code may write it in the meantime, so it is compared at the last moment.
    let same = || text(&file).is_ok_and(|now| now == old);
    let done = system::overwrite_if(&file, new.as_bytes(), &same);
    done.map_err(|e| match e.kind() {
        std::io::ErrorKind::ResourceBusy => "Claude’un ayarları bu sırada değişti. Yeniden dene.",
        _ => "Claude’un ayar dosyasına yazılamadı. Dosyanın izinlerini denetle.",
    })
    .map_err(str::to_owned)
}
/// The text with the key, without it, or as it was. None where it is no settings file.
fn changed(old: &str, days: Option<u32>) -> Option<String> {
    let (bom, body) = match old.strip_prefix(BOM) {
        Some(body) => (BOM, body),
        None => ("", old),
    };
    if body.trim().is_empty() {
        return Some(days.map_or_else(
            || old.to_owned(),
            |n| format!("{bom}{{\n  \"{KEY}\": {n}\n}}\n"),
        ));
    }
    let known = object(body)?;
    let mut new = body.to_owned();
    match days {
        Some(n) => put(&mut new, n)?,
        None => drop_all(&mut new)?,
    }
    // Nothing else may have changed, whatever the file looks like.
    let same = |v: &Value<'_>| match v {
        Value::Object(all) => {
            let rest = all.iter().filter(|(key, _)| key != KEY);
            let rest = rest.map(|(key, v)| (key.to_string(), v.encode()));
            Some(rest.collect::<Vec<_>>())
        }
        _ => None,
    };
    let told = object(&new)?;
    let right = same(&told) == same(&known) && told[KEY].number() == days;
    right.then(|| format!("{bom}{new}"))
}
fn put(text: &mut String, days: u32) -> Option<()> {
    let all = members(text)?;
    if let Some(own) = all.iter().rev().find(|m| m.key == KEY) {
        text.replace_range(own.value.clone(), &days.to_string());
        return Some(());
    }
    let open = text.find('{')? + 1;
    let (at, word) = match (all.first(), all.last()) {
        (Some(first), Some(last)) => {
            // In a line of its own, if the others are.
            let blank = &text[open..first.start];
            (last.value.end, format!(",{blank}\"{KEY}\": {days}"))
        }
        _ => {
            let end = open + text[open..].find('}')?;
            text.replace_range(open..end, "");
            (open, format!("\n  \"{KEY}\": {days}\n"))
        }
    };
    text.insert_str(at, &word);
    Some(())
}
fn drop_all(text: &mut String) -> Option<()> {
    loop {
        let all = members(text)?;
        let Some(i) = all.iter().position(|m| m.key == KEY) else {
            return Some(());
        };
        let range = match (i, all.get(i + 1)) {
            (_, Some(next)) => all[i].start..next.start,
            (0, None) => text.find('{')? + 1..all[i].value.end,
            (_, None) => all[i - 1].value.end..all[i].value.end,
        };
        text.replace_range(range, "")
    }
}

/// An entry of the outer object, by where it stands.
struct Member {
    key: String,
    start: usize,
    value: Range<usize>,
}
/// The entries of a text that `json::parse` has taken.
fn members(text: &str) -> Option<Vec<Member>> {
    let bytes = text.as_bytes();
    let blank = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1
        }
        at
    };
    let mut all = Vec::new();
    let mut at = blank(text.find('{')? + 1);
    while bytes.get(at) == Some(&b'"') {
        let start = at;
        let end = string(bytes, at)?;
        let key = json::parse(&bytes[start..end])?.text().to_owned();
        let from = blank(blank(end) + 1);
        let to = value(bytes, from)?;
        all.push(Member {
            key,
            start,
            value: from..to,
        });
        at = blank(to);
        if bytes.get(at) == Some(&b',') {
            at = blank(at + 1)
        }
    }
    (bytes.get(at) == Some(&b'}')).then_some(all)
}
/// The place after a string that begins here.
fn string(bytes: &[u8], mut at: usize) -> Option<usize> {
    at += 1;
    loop {
        match bytes.get(at)? {
            b'"' => return Some(at + 1),
            b'\\' => at += 2,
            _ => at += 1,
        }
    }
}
fn value(bytes: &[u8], from: usize) -> Option<usize> {
    let (mut at, mut deep, mut end) = (from, 0usize, from);
    loop {
        match bytes.get(at)? {
            b'"' => {
                at = string(bytes, at)?;
                end = at;
                continue;
            }
            b'{' | b'[' => deep += 1,
            b'}' | b']' if deep > 0 => deep -= 1,
            b'}' | b']' => return Some(end),
            b',' if deep == 0 => return Some(end),
            b if b.is_ascii_whitespace() => {
                at += 1;
                continue;
            }
            _ => {}
        }
        at += 1;
        end = at
    }
}
