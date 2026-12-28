//! Interactive MCP server and Skills manager across Claude, Codex, and Antigravity.
//! Works locally and over SSH. Secrets in `env`/`headers` are never exposed on read.
use crate::{
    jobs,
    json::{self, Value, quote},
    model::{clean, home, safe_id},
    system,
};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServer {
    pub name: String,
    pub target: String,
    pub scope: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillItem {
    pub name: String,
    pub owner: String,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub servers: Vec<McpServer>,
    pub skills: Vec<SkillItem>,
}

fn home_path() -> Option<PathBuf> {
    home().map(PathBuf::from)
}

fn project_mcp_path(dir: &Path) -> PathBuf {
    dir.join(".mcp.json")
}

/// Claude Code reads which servers of a project are refused from its settings, and never from
/// `.mcp.json` itself.
const REFUSED: &str = "disabledMcpjsonServers";
/// The skills that are switched off lie beside the folder that the assistants read.
const OFF: &str = "skills-disabled";
/// Older versions only gave the folder another name, and the assistants read it all the same.
const OLD: &str = ".disabled";
const PLACES: [(&str, &str); 3] = [
    ("Ortak", ".agents"),
    ("Claude", ".claude"),
    ("Codex", ".codex"),
];

/// A JSON file of the project that somebody else writes too.
///
/// What is in it and not understood stays as it is, and a file that cannot be read is never
/// taken for an empty one.
fn read_json(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{} okunamadı. {e}", shown(path))),
    }
}
fn shown(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    clean(&name.to_string_lossy())
}
fn object<'a>(path: &Path, data: &'a Option<Vec<u8>>) -> Result<Value<'a>, String> {
    let data = data.as_deref().unwrap_or_default();
    let data = data.strip_prefix("\u{feff}".as_bytes()).unwrap_or(data);
    if data.trim_ascii().is_empty() {
        return Ok(Value::Object(Vec::new()));
    }
    match json::parse(data) {
        Some(v @ Value::Object(_)) => Ok(v),
        _ => Err(format!(
            "{} geçerli bir JSON nesnesi değil. Dosyaya dokunulmadı, önce onu düzelt.",
            shown(path)
        )),
    }
}
fn save(path: &Path, v: &Value<'_>) -> Result<(), String> {
    system::overwrite(path, v.pretty().as_bytes())
        .map_err(|e| format!("{} yazılamadı. {e}", shown(path)))
}
/// The settings of the project that Claude Code reads: what everybody gets, and what only
/// this user has.
fn settings(dir: &Path) -> [PathBuf; 2] {
    ["settings.json", "settings.local.json"].map(|name| dir.join(".claude").join(name))
}
/// Whether the settings of this file refuse the server.
fn refuses(path: &Path, name: &str) -> bool {
    let data = read_json(path).ok().flatten();
    let v = data.as_deref().and_then(json::parse);
    v.is_some_and(|v| v[REFUSED].items().iter().any(|n| n.text() == name))
}

/// Lists project MCP servers and installed skills (without exposing env secrets).
pub fn inspect(dir: &Path) -> Inventory {
    inspect_in(home_path().as_deref(), dir)
}
fn inspect_in(home: Option<&Path>, dir: &Path) -> Inventory {
    let mut inv = Inventory::default();
    let path = project_mcp_path(dir);
    let data = read_json(&path).unwrap_or_default();
    let refused = |name: &str| {
        let own = settings(dir);
        let users = home.map(|h| h.join(".claude/settings.json"));
        own.iter().chain(&users).any(|path| refuses(path, name))
    };
    if let Ok(v) = object(&path, &data)
        && let Value::Object(entries) = &v["mcpServers"]
    {
        for (name, cfg) in entries.iter().take(64) {
            let target = if !cfg["url"].text().is_empty() {
                clean(cfg["url"].text())
            } else {
                clean(cfg["command"].text())
            };
            inv.servers.push(McpServer {
                name: name.to_string(),
                target,
                scope: "proje".into(),
                enabled: !refused(name),
            });
        }
    }
    for (owner, rel) in PLACES {
        let Some(base) = home.map(|h| h.join(rel)) else {
            continue;
        };
        for (folder, enabled) in [("skills", true), (OFF, false)] {
            for raw in skills(&base.join(folder)) {
                let name = raw.strip_suffix(OLD).unwrap_or(&raw);
                let known = |s: &SkillItem| s.name == name && s.owner == owner;
                if !inv.skills.iter().any(known) {
                    inv.skills.push(SkillItem {
                        name: name.to_owned(),
                        owner: owner.into(),
                        enabled,
                    });
                }
            }
        }
    }
    inv.servers.sort_by(|a, b| a.name.cmp(&b.name));
    inv.skills.sort_by(|a, b| a.name.cmp(&b.name));
    inv
}
/// The folders of a skill folder, a real name before one of an older version.
fn skills(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<_> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() || t.is_symlink()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort_by_key(|name| (name.ends_with(OLD), name.clone()));
    names.truncate(200);
    names
}

/// Adds or updates a project MCP server in `<dir>/.mcp.json` (command or https URL).
pub fn add_server(dir: &Path, name: &str, command_or_url: &str) -> Result<Inventory, String> {
    let name = clean(name);
    let target = command_or_url.trim();
    if name.is_empty() || !safe_id(&name) || target.is_empty() {
        return Err("Geçerli bir MCP adı ve komut/URL gir.".into());
    }
    let text = |s: &str| Value::String(s.to_owned().into());
    let place = if target.starts_with("https://") || target.starts_with("http://") {
        vec![("type", text("http")), ("url", text(target))]
    } else {
        let words =
            jobs::words(target).map_err(|_| "MCP komutunu denetle: tırnaklar eşleşmeli.")?;
        let (cmd, args) = words.split_first().ok_or("Komut boş olamaz.")?;
        let args = Value::Array(args.iter().map(|a| text(a)).collect());
        vec![("command", text(cmd)), ("args", args)]
    };
    let path = project_mcp_path(dir);
    let data = read_json(&path)?;
    let mut v = object(&path, &data)?;
    let servers = v.entry("mcpServers").expect("an object");
    if !servers.exists() {
        *servers = Value::Object(Vec::new())
    }
    let server = servers
        .entry(&name)
        .ok_or(".mcp.json içindeki mcpServers bir nesne değil. Dosyaya dokunulmadı.")?;
    // What the user has given it besides, as `env`, stays with it.
    let old = match std::mem::replace(server, Value::Null) {
        Value::Object(old) => old,
        _ => Vec::new(),
    };
    let ways = ["type", "url", "command", "args"];
    let rest = old.into_iter().filter(|(k, _)| !ways.contains(&&**k));
    let place = place.into_iter().map(|(k, v)| (k.into(), v));
    *server = Value::Object(place.chain(rest).collect());
    save(&path, &v)?;
    Ok(inspect(dir))
}

/// Toggles a project MCP server for this user, in `.claude/settings.local.json`.
pub fn toggle_server(dir: &Path, name: &str, enabled: bool) -> Result<Inventory, String> {
    let path = project_mcp_path(dir);
    let data = read_json(&path)?.ok_or("Proje .mcp.json dosyası bulunamadı.")?;
    if !object(&path, &Some(data))?["mcpServers"][name].exists() {
        return Err("Bu sunucu artık .mcp.json içinde yok. Listeyi yenile.".into());
    }
    let [shared, own] = settings(dir);
    if enabled {
        let users = home_path().map(|h| h.join(".claude/settings.json"));
        let other = [Some(shared), users].into_iter().flatten();
        if let Some(other) = other.into_iter().find(|path| refuses(path, name)) {
            let path = clean(&other.to_string_lossy());
            return Err(format!(
                "{name} şu ayar dosyasında kapatılmış, orada aç: {path}"
            ));
        }
    }
    let data = read_json(&own)?;
    let mut v = object(&own, &data)?;
    let refused = v.entry(REFUSED).expect("an object");
    let mut names = match std::mem::replace(refused, Value::Null) {
        Value::Array(names) => names,
        _ => Vec::new(),
    };
    names.retain(|n| n.text() != name);
    if !enabled {
        names.push(Value::String(name.to_owned().into()))
    }
    *refused = Value::Array(names);
    let folder = own.parent().expect("the settings lie in a folder");
    fs::create_dir_all(folder).map_err(|e| format!("Ayar klasörü açılamadı. {e}"))?;
    save(&own, &v)?;
    Ok(inspect(dir))
}

/// Moves an installed skill out of the folder that the assistants read, or back into it.
pub fn toggle_skill(
    dir: &Path,
    owner: &str,
    name: &str,
    enabled: bool,
) -> Result<Inventory, String> {
    let home = home_path().ok_or("HOME bulunamadı.")?;
    move_skill(&home, owner, name, enabled)?;
    Ok(inspect(dir))
}
fn move_skill(home: &Path, owner: &str, name: &str, enabled: bool) -> Result<(), String> {
    let place = PLACES.iter().find(|(known, _)| *known == owner);
    let (_, rel) = place.ok_or("Bilinmeyen beceri klasörü.")?;
    if !safe_id(name) {
        return Err("Geçersiz beceri adı.".into());
    }
    let there = |path: &Path| fs::symlink_metadata(path).is_ok();
    let base = home.join(rel);
    let old = format!("{name}{OLD}");
    let [on, off] = ["skills", OFF].map(|folder| base.join(folder));
    let (from, to) = if enabled { (&off, &on) } else { (&on, &off) };
    let mut moves = Vec::new();
    if there(&from.join(name)) {
        moves.push((from.join(name), to.join(name)))
    }
    // Both can be there: the skill, and one that an older version called off.
    if there(&from.join(&old)) && (moves.is_empty() || !enabled) {
        let name = if moves.is_empty() { name } else { &old };
        moves.push((from.join(&old), to.join(name)))
    }
    if moves.is_empty() {
        return Err("Beceri klasörü bulunamadı. Listeyi yenile.".into());
    }
    if moves.iter().any(|(_, to)| there(to)) {
        return Err(format!(
            "{name} iki klasörde de var. Birini elle sil: skills veya {OFF}."
        ));
    }
    // A link to a skill is relative at times. At the same depth it goes on pointing there.
    for (from, to) in moves {
        let folder = to.parent().expect("it lies in a folder");
        fs::create_dir_all(folder)
            .and_then(|()| fs::rename(&from, &to))
            .map_err(|e| match enabled {
                true => format!("Beceri açılamadı: {e}"),
                false => format!("Beceri kapatılamadı: {e}"),
            })?;
    }
    Ok(())
}

pub fn encode(inv: &Inventory) -> String {
    let servers = inv
        .servers
        .iter()
        .map(|s| {
            format!(
                r#"{{"name":{},"target":{},"scope":{},"enabled":{}}}"#,
                quote(&s.name),
                quote(&s.target),
                quote(&s.scope),
                s.enabled
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    let skills = inv
        .skills
        .iter()
        .map(|s| {
            format!(
                r#"{{"name":{},"owner":{},"enabled":{}}}"#,
                quote(&s.name),
                quote(&s.owner),
                s.enabled
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"servers":[{servers}],"skills":[{skills}]}}"#)
}

pub fn decode(v: &Value<'_>) -> Inventory {
    let servers = v["servers"]
        .items()
        .iter()
        .take(100)
        .filter_map(|x| {
            let name = clean(x["name"].text());
            (!name.is_empty()).then(|| McpServer {
                name,
                target: clean(x["target"].text()),
                scope: clean(x["scope"].text()),
                enabled: x["enabled"].yes(),
            })
        })
        .collect();
    let skills = v["skills"]
        .items()
        .iter()
        .take(200)
        .filter_map(|x| {
            let name = clean(x["name"].text());
            (!name.is_empty()).then(|| SkillItem {
                name,
                owner: clean(x["owner"].text()),
                enabled: x["enabled"].yes(),
            })
        })
        .collect();
    Inventory { servers, skills }
}

#[cfg(test)]
mod tests;
