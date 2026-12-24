//! Codex: AGENTS.md, `config.toml` and the folders beside it, and the skills in `.agents`.
use super::*;
use toml::Plain;

pub(super) fn read(places: &Places, found: &mut Found) {
    let computer = Path::new("/etc/codex");
    if cfg!(unix) {
        config(found, Origin::Computer, computer);
        found.skills(Origin::Computer, &computer.join("skills"));
    }
    let home = &places.codex;
    words(found, Origin::User, home);
    config(found, Origin::User, home);
    folder(found, Origin::User, home);
    found.skills(Origin::Assistant, &home.join("skills").join(".system"));
    for (name, path) in found.files(&home.join("prompts"), "md", "/") {
        found.described(
            Kind::Commands,
            Origin::User,
            &path,
            &format!("/prompts:{name}"),
        )
    }
    if let Some(home) = &places.home {
        found.skills(Origin::User, &home.join(".agents").join("skills"))
    }
    for (dir, origin) in places.folders(false) {
        words(found, origin, dir);
        found.skills(origin, &dir.join(".agents").join("skills"));
        let own = dir.join(".codex");
        // The folder of the user can be the one of the project too.
        if own != *home {
            config(found, origin, &own);
            folder(found, origin, &own)
        }
    }
}
/// Of the two files in a folder only the first one that is there counts.
fn words(found: &mut Found, origin: Origin, dir: &Path) {
    let mut names = ["AGENTS.override.md", "AGENTS.md"].iter();
    names.any(|name| found.instructions(origin, &dir.join(name)));
}
fn folder(found: &mut Found, origin: Origin, dir: &Path) {
    found.skills(origin, &dir.join("skills"));
    for (name, path) in found.files(&dir.join("agents"), "toml", "/") {
        agent(found, origin, &path, &name)
    }
    for (_, path) in found.files(&dir.join("rules"), "rules", "/") {
        let Some(text) = found.text(Kind::Rules, origin, &path, SETTINGS) else {
            continue;
        };
        for rule in rules::allowed(&text) {
            found.rule(origin, &path, &rule)
        }
    }
}
fn agent(found: &mut Found, origin: Origin, path: &Path, name: &str) {
    if !found.first(Kind::Agents, path) {
        return;
    }
    let Some(text) = found.text(Kind::Agents, origin, path, SETTINGS) else {
        return;
    };
    let Some(all) = toml::read(&text) else {
        return found.bad(Kind::Agents, origin, path, TOML);
    };
    let of = |key: &str| {
        all.iter().find_map(|(at, value)| match value {
            Plain::Text(text) if at.len() == 1 && at[0] == key => Some(text.as_str()),
            _ => None,
        })
    };
    let about = shown::words(of("description").unwrap_or_default(), ABOUT);
    found.told(
        Kind::Agents,
        origin,
        path,
        of("name").unwrap_or(name),
        about,
    );
}
/// Servers, sub-agents and plugins are tables with a name in the settings.
fn config(found: &mut Found, origin: Origin, dir: &Path) {
    let path = &dir.join("config.toml");
    let Some(text) = found.text(Kind::Servers, origin, path, SETTINGS) else {
        return;
    };
    let Some(all) = toml::read(&text) else {
        return found.bad(Kind::Servers, origin, path, TOML);
    };
    let named = |table: &str| {
        let mut names: Vec<&str> = Vec::new();
        for (at, _) in &all {
            if names.len() <= ROWS
                && at.len() > 2
                && at[0] == table
                && !names.contains(&at[1].as_str())
            {
                names.push(&at[1])
            }
        }
        names
    };
    let value = |table: &str, name: &str, key: &str| {
        let mut all = all.iter();
        let at =
            all.find(|(at, _)| at.len() == 3 && at[0] == table && at[1] == name && at[2] == key);
        at.map(|(_, value)| value)
    };
    let text = |table: &str, name: &str, key: &str| match value(table, name, key) {
        Some(Plain::Text(text)) => text.as_str(),
        _ => "",
    };
    let off = |table: &str, name: &str| value(table, name, "enabled") == Some(&Plain::Flag(false));
    let table = "mcp_servers";
    for name in named(table) {
        let way = (text(table, name, "command"), text(table, name, "url"));
        found.server(origin, path, name, way, off(table, name))
    }
    for name in named("agents") {
        let about = shown::words(text("agents", name, "description"), ABOUT);
        found.told(Kind::Agents, origin, path, name, about);
    }
    for name in named("plugins") {
        found.plugin(origin, path, name, off("plugins", name))
    }
}
