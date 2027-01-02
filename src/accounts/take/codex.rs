//! The settings and instructions of Codex. They are copied, for Codex writes into its own
//! ones while it works, and that must not reach the ordinary folder.
use super::{
    Left, Taken,
    servers::{args, hidden, holds},
    text,
};
use crate::doctor::toml::{self, Plain};
use std::{collections::BTreeSet, fs, io, path::Path};

const FILES: [&str; 2] = ["AGENTS.md", "AGENTS.override.md"];
const MOST: usize = 100;

pub(super) fn take(
    usual: &Path,
    home: &Path,
    taken: &mut Taken,
    left: &mut Left,
) -> io::Result<()> {
    for name in FILES {
        // One that cannot be read at this moment leaves what was taken before.
        if let Ok(text) = text(&usual.join(name)) {
            taken.file(home, name, text.as_deref())?
        }
    }
    for name in rules(usual, taken) {
        let Ok(rules) = text(&usual.join(&name)) else {
            continue;
        };
        // One line less could mean something else, so such a file stays behind as a whole.
        let secret = |text: &String| text.lines().any(|line| holds(line) || listed(line));
        let bad = rules.as_ref().is_some_and(secret);
        if bad {
            left.settings.push(crate::model::title(&name))
        }
        taken.file(home, &name, rules.as_deref().filter(|_| !bad))?
    }
    let Ok(config) = text(&usual.join("config.toml")) else {
        return Ok(());
    };
    // One that makes no sense gives nothing, and what was taken before stays.
    if let Some(config) = config
        .as_deref()
        .map_or(Some(None), |text| config_of(text, left).map(Some))
    {
        taken.file(home, "config.toml", config.as_deref())?
    }
    Ok(())
}
/// Rules that are there, and those that were and have to go here as well.
fn rules(usual: &Path, taken: &Taken) -> BTreeSet<String> {
    let known = taken
        .files
        .keys()
        .filter(|name| name.starts_with("rules/"))
        .cloned();
    let items = fs::read_dir(usual.join("rules"))
        .into_iter()
        .flatten()
        .flatten();
    let there = items.take(MOST).filter_map(|item| {
        let name = item.file_name().to_str()?.to_owned();
        name.ends_with(".rules").then(|| format!("rules/{name}"))
    });
    known.chain(there).collect()
}
/// Settings that say who signs in where, or where Codex keeps things for all of its accounts.
fn signs(path: &[String]) -> bool {
    path.iter().any(|name| {
        name.starts_with("model_provider")
            || name.starts_with("forced_")
            || name.ends_with("base_url")
            || matches!(
                &**name,
                "otel" | "sqlite_home" | "log_dir" | "shell_environment_policy"
            )
    })
}
fn server(path: &[String]) -> Option<&str> {
    path.get(1)
        .filter(|_| path[0] == "mcp_servers")
        .map(String::as_str)
}
/// The same settings without what is not to go along. None when they cannot be read.
fn config_of(text: &str, left: &mut Left) -> Option<String> {
    let parts = toml::parts(text)?;
    let speaks = |(path, value): &(Vec<String>, Plain)| {
        let name = path.last().map_or("", String::as_str);
        let value = match value {
            Plain::Text(text) => text.as_str(),
            // What stands in a list is looked at with the whole line.
            _ => "",
        };
        // The name of a variable is no secret.
        let named = name.ends_with("_env_var") || path.iter().any(|p| p == "env_http_headers");
        let header = path.iter().any(|p| p == "http_headers");
        header || !named && hidden(name, value)
    };
    let bad = |part: &toml::Part| {
        part.found.iter().any(speaks)
            || holds(&text[part.at.clone()])
            || listed(&text[part.at.clone()])
    };
    let servers = parts.iter().filter(|part| bad(part));
    let servers: BTreeSet<_> = servers.filter_map(|part| server(&part.path)).collect();
    let mut out = String::new();
    for part in &parts {
        let name = server(&part.path);
        let gone = signs(&part.path) || part.found.iter().any(|(path, _)| signs(path));
        match name {
            Some(name) if servers.contains(name) => continue,
            None if gone || bad(part) => {
                let name = crate::model::title(part.path.first().map_or("", String::as_str));
                if !left.settings.contains(&name) {
                    left.settings.push(name)
                }
            }
            _ => {
                out.push_str(text[part.at.clone()].trim_end());
                out.push('\n')
            }
        }
    }
    left.servers
        .extend(servers.into_iter().map(crate::model::title));
    Some(out)
}
/// `args = ["--api-key", "x"]`
fn listed(line: &str) -> bool {
    args(line.split(['"', '\'']).skip(1).step_by(2))
}
