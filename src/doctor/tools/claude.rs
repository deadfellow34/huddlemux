//! Claude Code: CLAUDE.md and the folders beside it, settings, `.mcp.json`, and the file in
//! the home of the user that holds the servers.
use super::*;

/// The settings of whoever manages the computer.
const COMPUTER: &str = if cfg!(windows) {
    "C:\\Program Files\\ClaudeCode"
} else if cfg!(target_os = "macos") {
    "/Library/Application Support/ClaudeCode"
} else {
    "/etc/claude-code"
};

pub(super) fn read(places: &Places, found: &mut Found) {
    let computer = Path::new(COMPUTER);
    found.instructions(Origin::Computer, &computer.join("CLAUDE.md"));
    settings(
        found,
        Origin::Computer,
        &computer.join("managed-settings.json"),
    );
    found.instructions(Origin::User, &places.claude.join("CLAUDE.md"));
    folder(found, Origin::User, &places.claude);
    settings(found, Origin::User, &places.claude.join("settings.json"));
    notes(places, found);
    project_words(places, found);
    let folders = places.folders(false);
    for &(dir, origin) in &folders {
        let own = dir.join(".claude");
        // The folder of the user can be the one of the project too.
        let users = own == places.claude;
        if !users {
            folder(found, origin, &own)
        }
        // Settings count only where the chat runs.
        if origin == Origin::Project {
            if !users {
                settings(found, origin, &own.join("settings.json"))
            }
            settings(found, origin, &own.join("settings.local.json"))
        }
    }
    // Any of the settings can refuse one of these servers.
    for (dir, origin) in folders {
        shared(found, origin, &dir.join(".mcp.json"))
    }
}
/// The instructions of the project and of every folder above it. AGENTS.md counts only
/// where there is no CLAUDE.md at all.
fn project_words(places: &Places, found: &mut Found) {
    const OWN: [&str; 3] = ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"];
    const OTHER: [&str; 2] = ["AGENTS.md", ".claude/AGENTS.md"];
    let folders = places.folders(true);
    let mut any = false;
    for names in [&OWN[..], &OTHER[..]] {
        for (dir, origin) in &folders {
            for name in names {
                let path = name
                    .split('/')
                    .fold(dir.to_path_buf(), |dir, part| dir.join(part));
                // The folder of the user can be above the project, and its CLAUDE.md is no
                // instruction of the project.
                let users = path.parent() == Some(places.claude.as_path());
                if users && names[0] == OWN[0] {
                    continue;
                }
                let origin = if users { Origin::User } else { *origin };
                any |= found.instructions(origin, &path)
            }
        }
        if any {
            return;
        }
    }
}
/// Rules, skills, sub-agents and commands have the same places everywhere.
fn folder(found: &mut Found, origin: Origin, dir: &Path) {
    for (_, path) in found.files(&dir.join("rules"), "md", "/") {
        found.instructions(origin, &path);
    }
    found.skills(origin, &dir.join("skills"));
    for (name, path) in found.files(&dir.join("agents"), "md", "/") {
        found.described(Kind::Agents, origin, &path, &name)
    }
    for (name, path) in found.files(&dir.join("commands"), "md", ":") {
        found.described(Kind::Commands, origin, &path, &format!("/{name}"))
    }
}
fn settings(found: &mut Found, origin: Origin, path: &Path) {
    let Some(text) = found.text(Kind::Rules, origin, path, SETTINGS) else {
        return;
    };
    let Some(v @ Value::Object(_)) = json::parse(text.as_bytes()) else {
        return found.bad(Kind::Rules, origin, path, JSON);
    };
    for rule in v["permissions"]["allow"].items() {
        if !rule.text().trim().is_empty() {
            found.rule(origin, path, rule.text())
        }
    }
    found.refuses(&v["disabledMcpjsonServers"]);
    for (name, on) in object(&v["enabledPlugins"]) {
        found.plugin(origin, path, name, !on.yes())
    }
}
fn servers(found: &mut Found, origin: Origin, path: &Path, all: &Value<'_>, off: &[Value<'_>]) {
    for (name, server) in object(all) {
        let off = off.iter().any(|other| other.text() == name);
        found.server(origin, path, name, way(server), off)
    }
}
/// The program or the address of a server.
fn way<'a>(server: &'a Value<'_>) -> (&'a str, &'a str) {
    (server["command"].text(), server["url"].text())
}
/// The servers that everybody in the project gets.
fn shared(found: &mut Found, origin: Origin, path: &Path) {
    let Some(text) = found.text(Kind::Servers, origin, path, SETTINGS) else {
        return;
    };
    match json::parse(text.as_bytes()) {
        Some(v @ Value::Object(_)) => {
            for (name, server) in object(&v["mcpServers"]) {
                let off = found.refused.contains(&**name);
                found.server(origin, path, name, way(server), off)
            }
        }
        _ => found.bad(Kind::Servers, origin, path, JSON),
    }
}
/// The servers of the user, and those that only this user has in this project. The file
/// holds much more, and nothing else of it is looked at.
fn notes(places: &Places, found: &mut Found) {
    let beside = places.claude.join(".claude.json");
    let path = match &places.home {
        Some(home) if !beside.is_file() => home.join(".claude.json"),
        _ => beside,
    };
    let Some(text) = found.text(Kind::Servers, Origin::User, &path, NOTES) else {
        return;
    };
    let Some(v @ Value::Object(_)) = json::parse(text.as_bytes()) else {
        return found.bad(Kind::Servers, Origin::User, &path, JSON);
    };
    let folders = places.folders(false);
    let project = object(&v["projects"]).iter().rev().find(|(name, _)| {
        let mut folders = folders.iter();
        folders.any(|(dir, _)| same(name, &dir.to_string_lossy()))
    });
    let off = project.map_or(&[][..], |(_, p)| p["disabledMcpServers"].items());
    servers(found, Origin::User, &path, &v["mcpServers"], off);
    if let Some((_, project)) = project {
        found.refuses(&project["disabledMcpServers"]);
        found.refuses(&project["disabledMcpjsonServers"]);
        servers(found, Origin::Project, &path, &project["mcpServers"], off)
    }
}
/// Claude Code writes a path of Windows with either kind of stroke.
fn same(noted: &str, dir: &str) -> bool {
    if cfg!(windows) {
        noted
            .replace('\\', "/")
            .eq_ignore_ascii_case(&dir.replace('\\', "/"))
    } else {
        noted == dir
    }
}
