//! Only portable fields cross profiles. A preview binds confirmation to the
//! exact file contents and destination state the user reviewed.
use super::{Path, PathBuf, Value, fs, json, quote, system};
use std::io;

const FILES: &[&str] = &[
    "desktop.json",
    "desktop-shelf.json",
    "command-rules.json",
    "pipelines.json",
    "tags.json",
    "persona.json",
];
/// What a window holds while it changes one of these files.
const LOCKS: [&str; 6] = [
    "command-rules",
    "desktop-settings",
    "desktop-shelf",
    "pipelines",
    "restore",
    "tags",
];
const INVALID: &str = "Geçersiz veya eksik yedek.";
const STALE: &str = "Ayarlar değişti. Geri yüklemeden önce yeniden incele.";

fn read(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.len() <= 32 * 1024 * 1024 => {
            fs::read(path).map(Some).map_err(|e| e.to_string())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => Err(format!("{} okunamadı.", path.display())),
    }
}
fn fields(name: &str) -> &'static [&'static str] {
    match name {
        "desktop.json" => &[
            "theme",
            "night",
            "day",
            "paint",
            "zoom",
            "font",
            "line_spacing",
            "compact",
            "simple",
            "layout",
            "chat_width",
            "language",
            "face",
            "code_face",
            "accent",
            "day_accent",
            "bold_scrollbars",
            "keys",
            "motion",
        ],
        "desktop-shelf.json" => &["prompts"],
        "command-rules.json" => &["allow", "deny"],
        "pipelines.json" => &["items"],
        "tags.json" => &["chat_tags", "workspaces"],
        _ => &[
            "name", "work", "about", "rules", "notes", "memory", "tone", "length", "language",
            "format", "code", "detail", "style",
        ],
    }
}
fn valid_field(file: &str, key: &str, value: &Value<'_>) -> bool {
    fn strings(value: &Value<'_>) -> bool {
        matches!(value,Value::Array(v) if v.iter().all(|s|matches!(s, Value::String(_))))
    }
    match (file, key) {
        // One that is not in force after that must not get lost without a word.
        ("command-rules.json", "deny") => crate::rules::Rules::denied(value).is_some(),
        ("command-rules.json", _) | ("persona.json", "notes") => strings(value),
        ("desktop-shelf.json", "prompts") => {
            matches!(value,Value::Array(rows) if rows.iter().all(|p| !p["name"].text().trim().is_empty() && matches!(p["text"],Value::String(_))))
        }
        ("pipelines.json", "items") => matches!(value,Value::Array(rows) if rows.iter().all(|p|
            !p["name"].text().trim().is_empty() && !p["steps"].items().is_empty() && p["steps"].items().iter().all(|s|
            !s["role"].text().trim().is_empty() && !s["assistant"].text().trim().is_empty() && matches!(s["instruction"],Value::String(_))))),
        ("tags.json", _) => {
            matches!(value,Value::Object(map) if map.iter().all(|(_,v)| strings(v)))
        }
        ("persona.json", "memory") => {
            matches!(value,Value::Object(choices) if choices.iter().all(|(k,v)|matches!(k.as_ref(),"claude"|"codex")&&matches!(v.text(),"on"|"off")))
        }
        ("persona.json", _) => matches!(value, Value::String(_)),
        ("desktop.json", "keys") => {
            matches!(value,Value::Array(pairs) if pairs.iter().all(|p| strings(p) && p.items().len()==2))
        }
        ("desktop.json", "paint") => {
            matches!(value,Value::Array(themes) if themes.len()==2 && themes.iter().all(|p| strings(p) && p.items().len()==3 && p.items().iter().all(|v| v.text().is_empty() || v.text().len()==6 && v.text().bytes().all(|b|b.is_ascii_hexdigit()))))
        }
        ("desktop.json", "language" | "layout" | "face" | "code_face") => {
            matches!(value, Value::String(_))
        }
        ("desktop.json", "simple" | "compact" | "motion" | "bold_scrollbars") => {
            matches!(value, Value::Bool(_))
        }
        ("desktop.json", _) => value.number::<u16>().is_some(),
        _ => !matches!(value, Value::Null),
    }
}
fn portable(name: &str, bytes: &[u8], current: Option<&[u8]>) -> Result<String, String> {
    let Some(Value::Object(input)) = json::parse(bytes) else {
        return Err(INVALID.into());
    };
    let mut merged = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (key, val) in &input {
        if !fields(name).contains(&key.as_ref())
            && !(name == "persona.json"
                && crate::persona::CHOICES
                    .iter()
                    .any(|v| v.key == key.as_ref()))
        {
            continue;
        }
        if !seen.insert(key.as_ref()) {
            return Err(INVALID.into());
        }
        if !valid_field(name, key, val) {
            return Err(INVALID.into());
        }
        merged.push(format!("{}:{}", quote(key), val.encode()));
    }
    if matches!(name, "command-rules.json" | "tags.json")
        && fields(name).iter().any(|field| !seen.contains(field))
    {
        return Err(format!("{INVALID} {name}"));
    }
    if merged.is_empty() && name != "persona.json" {
        return Err(format!("{INVALID} {name}"));
    }
    if let Some(old) = current {
        let Some(Value::Object(existing)) = json::parse(old) else {
            return Err(format!("{name} okunamadı."));
        };
        for (key, value) in existing {
            // Whether Claude Code gets the browser is for this computer alone to say.
            if !seen.contains(key.as_ref())
                && (matches!(name, "desktop.json" | "desktop-shelf.json")
                    || (name, key.as_ref()) == ("persona.json", "chrome")
                    || !fields(name).contains(&key.as_ref()) && name != "persona.json")
            {
                merged.push(format!("{}:{}", quote(&key), value.encode()))
            }
        }
    }
    Ok(format!("{{{}}}", merged.join(",")))
}

pub(super) fn collect(
    base: &Path,
    dest: &Path,
) -> Result<(Vec<String>, Vec<&'static str>), String> {
    let mut entries = Vec::new();
    let mut missing = Vec::new();
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let same_dir = base.exists()
        && parent.canonicalize().map_err(|e| e.to_string())?
            == base.canonicalize().map_err(|e| e.to_string())?;
    for &name in FILES {
        if same_dir
            && dest
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(name))
        {
            return Err(INVALID.into());
        }
        let path = base.join(name);
        if path == dest
            || (path.exists()
                && dest.exists()
                && path.canonicalize().ok() == dest.canonicalize().ok())
        {
            return Err(INVALID.into());
        }
        if let Some(data) = read(&path)? {
            entries.push(format!(
                "{}:{}",
                quote(name),
                quote(&portable(name, &data, None)?)
            ));
        } else {
            missing.push(name);
        }
    }
    if entries.is_empty() || entries.iter().map(String::len).sum::<usize>() > 31 * 1024 * 1024 {
        return Err(INVALID.into());
    }
    Ok((entries, missing))
}

#[derive(Clone)]
struct Change {
    name: &'static str,
    before: Option<Vec<u8>>,
    after: String,
}
#[derive(Clone)]
pub struct RestorePlan {
    base: PathBuf,
    changes: Vec<Change>,
}
impl std::fmt::Debug for RestorePlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RestorePlan")
            .field("files", &self.summary())
            .finish()
    }
}
impl RestorePlan {
    pub fn summary(&self) -> String {
        FILES
            .iter()
            .map(|name| {
                let flag = match self.changes.iter().find(|c| c.name == *name) {
                    Some(c) if c.before.is_some() => "↻",
                    Some(_) => "+",
                    None => "—",
                };
                format!("{flag} {name}")
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub fn apply(&self) -> Result<usize, String> {
        self.write_with(system::atomic)
    }
    fn write_with(&self, write: impl Fn(&Path, &[u8]) -> io::Result<()>) -> Result<usize, String> {
        system::private(&self.base).map_err(|e| e.to_string())?;
        let locks = self.base.join("locks");
        system::private(&locks).map_err(|e| e.to_string())?;
        let _guards = LOCKS
            .map(|n| system::lock(&locks.join(format!("{n}.lock")), false))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| STALE.to_owned())?;
        for (index, c) in self.changes.iter().enumerate() {
            let path = self.base.join(c.name);
            let result = read(&path).and_then(|old| {
                if old != c.before {
                    return Err(STALE.into());
                }
                write(&path, c.after.as_bytes()).map_err(|e| format!("{} · {e}", c.name))
            });
            if let Err(mut error) = result {
                for prev in self.changes[..index].iter().rev() {
                    let target = self.base.join(prev.name);
                    if fs::read(&target).ok().as_deref() != Some(prev.after.as_bytes())
                        || match &prev.before {
                            Some(bytes) => system::atomic(&target, bytes),
                            None => fs::remove_file(&target),
                        }
                        .is_err()
                    {
                        error.push_str(&format!(" · {} geri alınamadı.", prev.name));
                    }
                }
                return Err(error);
            }
        }
        Ok(self.changes.len())
    }
}
pub fn preview_bundle(password: &str, src: &Path) -> Result<RestorePlan, String> {
    preview_in(&system::own()?, password, src)
}
pub(super) fn preview_in(base: &Path, password: &str, src: &Path) -> Result<RestorePlan, String> {
    let blob = read(src)?.ok_or(INVALID)?;
    if blob.len() < 56 || &blob[..8] != b"HMUXB001" {
        return Err(INVALID.into());
    }
    let salt = blob[8..24].try_into().map_err(|_| INVALID)?;
    let plain = super::open(password.as_bytes(), &salt, &blob[24..])
        .ok_or("Parola yanlış veya yedek dosyası bozulmuş.")?;
    let v = json::parse(&plain).ok_or(INVALID)?;
    let Value::Object(files) = &v["files"] else {
        return Err(INVALID.into());
    };
    if v["v"].number::<u8>() != Some(1) || files.is_empty() {
        return Err(INVALID.into());
    }
    let mut changes = Vec::<Change>::new();
    for (raw, val) in files {
        let key = match raw.as_ref() {
            "desktop-prefs.json" => "desktop.json",
            "desktop-prompts.json" => "desktop-shelf.json",
            "rules.json" => "command-rules.json",
            k => k,
        };
        let name = *FILES.iter().find(|&&f| f == key).ok_or(INVALID)?;
        if changes.iter().any(|c| c.name == name) {
            return Err(INVALID.into());
        }
        let before = read(&base.join(name))?;
        let after = portable(name, val.text().as_bytes(), before.as_deref())?;
        changes.push(Change {
            name,
            before,
            after,
        });
    }
    Ok(RestorePlan {
        base: base.to_owned(),
        changes,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_and_malformed_fields_never_replace_settings() {
        assert!(
            portable(
                "persona.json",
                br#"{"memory":{"claude":"on","codex":"off"}}"#,
                None
            )
            .is_ok()
        );
        for (name, data) in [
            ("persona.json", r#"{"memory":{"claude":true}}"#),
            ("desktop.json", r#"{"keys":[null]}"#),
            ("command-rules.json", r#"{"allow":[]}"#),
            ("command-rules.json", r#"{"allow":[],"deny":[false]}"#),
            ("desktop-shelf.json", r#"{"prompts":[null]}"#),
            ("pipelines.json", r#"{"items":[{"name":"a","steps":[{}]}]}"#),
            ("tags.json", r#"{"chat_tags":{"a":[null]},"workspaces":{}}"#),
        ] {
            assert!(portable(name, data.as_bytes(), None).is_err())
        }
    }
    #[test]
    fn a_backup_with_a_blocked_command_that_cannot_be_kept_is_refused() {
        let come = |deny: &str| {
            let text = format!(r#"{{"allow":[],"deny":["sudo",{deny}]}}"#);
            portable("command-rules.json", text.as_bytes(), None)
        };
        assert!(come("\"rm -rf\"").is_ok() && come("\"\"").is_ok());
        let long = format!("\"{}\"", "x".repeat(128 * 200));
        let many = vec!["\"rm\""; 128].join(",");
        for lost in ["1", r#""rm \u0001""#, &long, &many] {
            assert!(come(lost).is_err(), "{lost}");
        }
    }
    #[test]
    fn the_choice_about_the_browser_neither_comes_nor_goes_with_a_file() {
        let come = br#"{"tone":"plain","chrome":"on"}"#;
        let kept = |old: Option<&[u8]>| portable("persona.json", come, old).unwrap();
        assert_eq!(kept(None), r#"{"tone":"plain"}"#);
        let own = br#"{"tone":"candid","chrome":"off"}"#;
        assert_eq!(kept(Some(own)), r#"{"tone":"plain","chrome":"off"}"#);
    }
    #[test]
    fn nothing_is_restored_while_a_window_changes_one_of_the_files() {
        let base = std::env::temp_dir().join(format!("hm-held-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let plan = RestorePlan {
            base: base.clone(),
            changes: vec![Change {
                name: "tags.json",
                before: None,
                after: "{}".into(),
            }],
        };
        for name in ["command-rules", "pipelines", "tags"] {
            let held = system::hold(&base, name).unwrap();
            assert_eq!(plan.apply(), Err(STALE.into()), "{name}");
            assert!(!base.join("tags.json").exists());
            drop(held)
        }
        assert_eq!(plan.apply(), Ok(1));
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn second_write_failure_rolls_back_first_and_rejects_stale_plan() {
        let base = std::env::temp_dir().join(format!("hm-restore-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let first = base.join("desktop.json");
        fs::write(&first, "old").unwrap();
        let plan = RestorePlan {
            base: base.clone(),
            changes: vec![
                Change {
                    name: "desktop.json",
                    before: Some(b"old".to_vec()),
                    after: "new".into(),
                },
                Change {
                    name: "tags.json",
                    before: None,
                    after: "{}".into(),
                },
            ],
        };
        assert!(
            plan.write_with(|p, b| if p == first {
                system::atomic(p, b)
            } else {
                Err(io::Error::other("full"))
            })
            .is_err()
        );
        assert_eq!(fs::read(&first).unwrap(), b"old");
        fs::write(&first, "other").unwrap();
        assert!(plan.apply().is_err());
        assert_eq!(fs::read(&first).unwrap(), b"other");
        fs::remove_dir_all(base).unwrap();
    }
}
