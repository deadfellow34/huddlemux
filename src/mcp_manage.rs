//! Interactive MCP server and Skills manager across Claude, Codex, and Antigravity.
//! Works locally and over SSH. Secrets in `env`/`headers` are never exposed on read.
use crate::{
    json::{self, Value, quote},
    model::{clean, home, safe_id},
    system,
};
use std::{
    fs,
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

/// Lists project + user MCP servers and installed skills (without exposing env secrets).
pub fn inspect(dir: &Path) -> Inventory {
    let mut inv = Inventory::default();

    // 1. Project `.mcp.json` (shared by Claude / ACP / compatible agents)
    let proj_file = project_mcp_path(dir);
    if let Ok(data) = fs::read(&proj_file)
        && let Some(v) = json::parse(&data)
    {
        let disabled: Vec<String> = v["disabledMcpServers"]
            .items()
            .iter()
            .map(|x| x.text().to_owned())
            .collect();
        if let Value::Object(entries) = &v["mcpServers"] {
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
                    enabled: !disabled.iter().any(|d| d == name.as_ref()),
                });
            }
        }
    }

    // 2. Skills in `~/.agents/skills`, `~/.claude/skills`, `~/.codex/skills`
    if let Some(h) = home_path() {
        for (owner, rel) in [
            ("Ortak", ".agents/skills"),
            ("Claude", ".claude/skills"),
            ("Codex", ".codex/skills"),
        ] {
            let folder = h.join(rel);
            let Ok(entries) = fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten().take(100) {
                let Ok(ft) = entry.file_type() else { continue };
                if !ft.is_dir() && !ft.is_symlink() {
                    continue;
                }
                let raw = entry.file_name().to_string_lossy().into_owned();
                if raw.starts_with('.') {
                    continue;
                }
                let (name, enabled) = match raw.strip_suffix(".disabled") {
                    Some(base) => (base.to_owned(), false),
                    None => (raw, true),
                };
                if inv
                    .skills
                    .iter()
                    .any(|s| s.name == name && s.owner == owner)
                {
                    continue;
                }
                inv.skills.push(SkillItem {
                    name,
                    owner: owner.into(),
                    enabled,
                });
            }
        }
    }
    inv.servers.sort_by(|a, b| a.name.cmp(&b.name));
    inv.skills.sort_by(|a, b| a.name.cmp(&b.name));
    inv
}

/// Adds or updates a project MCP server in `<dir>/.mcp.json` (command or https URL).
pub fn add_server(dir: &Path, name: &str, command_or_url: &str) -> Result<Inventory, String> {
    let name = clean(name);
    let target = command_or_url.trim();
    if name.is_empty() || !safe_id(&name) || target.is_empty() {
        return Err("Geçerli bir MCP adı ve komut/URL gir.".into());
    }
    let path = project_mcp_path(dir);
    let mut servers = Vec::<(String, String)>::new();
    let mut disabled = Vec::<String>::new();
    if let Ok(data) = fs::read(&path)
        && let Some(v) = json::parse(&data)
    {
        if let Value::Object(entries) = &v["mcpServers"] {
            for (k, val) in entries {
                if k.as_ref() != name {
                    servers.push((k.to_string(), val.encode()));
                }
            }
        }
        for d in v["disabledMcpServers"].items() {
            let s = d.text();
            if !s.is_empty() && s != name {
                disabled.push(s.to_owned());
            }
        }
    }
    let entry_json = if target.starts_with("https://") || target.starts_with("http://") {
        format!(r#"{{"type":"http","url":{}}}"#, quote(target))
    } else {
        let mut parts = target.split_whitespace();
        let cmd = parts.next().ok_or("Komut boş olamaz.")?;
        let args = parts.map(quote).collect::<Vec<_>>().join(",");
        format!(r#"{{"command":{},"args":[{args}]}}"#, quote(cmd))
    };
    servers.push((name, entry_json));
    write_mcp_file(&path, &servers, &disabled)?;
    Ok(inspect(dir))
}

/// Toggles a project MCP server on/off in `<dir>/.mcp.json` via `disabledMcpServers`.
pub fn toggle_server(dir: &Path, name: &str, enabled: bool) -> Result<Inventory, String> {
    let path = project_mcp_path(dir);
    let data = fs::read(&path).map_err(|_| "Proje .mcp.json dosyası bulunamadı.")?;
    let v = json::parse(&data).ok_or(".mcp.json okunamadı.")?;
    let mut servers = Vec::<(String, String)>::new();
    let mut disabled = Vec::<String>::new();
    if let Value::Object(entries) = &v["mcpServers"] {
        for (k, val) in entries {
            servers.push((k.to_string(), val.encode()));
        }
    }
    for d in v["disabledMcpServers"].items() {
        let s = d.text();
        if !s.is_empty() && s != name {
            disabled.push(s.to_owned());
        }
    }
    if !enabled {
        disabled.push(name.to_owned());
    }
    write_mcp_file(&path, &servers, &disabled)?;
    Ok(inspect(dir))
}

/// Toggles an installed skill folder between `<name>` and `<name>.disabled`.
pub fn toggle_skill(
    dir: &Path,
    owner: &str,
    name: &str,
    enabled: bool,
) -> Result<Inventory, String> {
    if !safe_id(name) {
        return Err("Geçersiz beceri adı.".into());
    }
    let rel = match owner {
        "Ortak" => ".agents/skills",
        "Claude" => ".claude/skills",
        "Codex" => ".codex/skills",
        _ => return Err("Bilinmeyen beceri klasörü.".into()),
    };
    let h = home_path().ok_or("HOME bulunamadı.")?;
    let base = h.join(rel);
    let active = base.join(name);
    let off = base.join(format!("{name}.disabled"));
    if enabled && off.exists() && !active.exists() {
        fs::rename(&off, &active).map_err(|e| format!("Beceri açılamadı: {e}"))?;
    } else if !enabled && active.exists() && !off.exists() {
        fs::rename(&active, &off).map_err(|e| format!("Beceri kapatılamadı: {e}"))?;
    }
    Ok(inspect(dir))
}

fn write_mcp_file(
    path: &Path,
    servers: &[(String, String)],
    disabled: &[String],
) -> Result<(), String> {
    let srv = servers
        .iter()
        .map(|(k, v)| format!("{}:{v}", quote(k)))
        .collect::<Vec<_>>()
        .join(",");
    let dis = disabled
        .iter()
        .map(|d| quote(d))
        .collect::<Vec<_>>()
        .join(",");
    let body = format!(r#"{{"mcpServers":{{{srv}}},"disabledMcpServers":[{dis}]}}"#);
    system::atomic(path, body.as_bytes()).map_err(|e| e.to_string())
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
mod tests {
    use super::*;

    #[test]
    fn adds_and_toggles_project_mcp_servers() {
        let dir = std::env::temp_dir().join(format!("huddlemux-mcp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let inv = add_server(&dir, "docs", "npx -y @mcp/docs").unwrap();
        assert_eq!(inv.servers.len(), 1);
        assert!(inv.servers[0].enabled);
        let inv = toggle_server(&dir, "docs", false).unwrap();
        assert!(!inv.servers[0].enabled);
        let inv = toggle_server(&dir, "docs", true).unwrap();
        assert!(inv.servers[0].enabled);
        let decoded = decode(&json::parse(encode(&inv).as_bytes()).unwrap());
        assert_eq!(decoded.servers, inv.servers);
        let _ = fs::remove_dir_all(&dir);
    }
}
