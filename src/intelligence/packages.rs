//! The packages that the files of a project name: only what stands in their lists of
//! dependencies, not their version, their scripts or their settings.
use crate::json::{self, Value};

#[derive(Debug, PartialEq)]
pub(super) struct Package {
    pub name: String,
    /// What the file says of it: a version, a place.
    pub says: String,
    /// It only takes the place of one that is needed anyway.
    pub instead: bool,
}
fn package(name: &str, says: &str) -> Package {
    Package {
        name: name.to_lowercase(),
        says: says.to_owned(),
        instead: false,
    }
}

/// None when the file cannot be read, which is not the same as no packages.
pub(super) fn named(file: &str, text: &str) -> Option<Vec<Package>> {
    let text = text.trim_start_matches('\u{feff}');
    Some(match file {
        "package.json" => return node(text),
        "Cargo.toml" => cargo(text),
        "pyproject.toml" => pyproject(text),
        "go.mod" => go(text),
        _ => lines(text)
            .map(|line| package(&python_requirement(line), line))
            .filter(|p| !p.name.is_empty())
            .collect(),
    })
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    let lines = text.lines().map(str::trim);
    lines.filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with("//"))
}

fn node(text: &str) -> Option<Vec<Package>> {
    if text.trim().is_empty() {
        return Some(Vec::new());
    }
    let all = json::parse(text.as_bytes())?;
    let mut out = Vec::new();
    for (table, instead) in [
        ("dependencies", false),
        ("devDependencies", false),
        ("peerDependencies", false),
        ("optionalDependencies", false),
        ("resolutions", true),
        ("overrides", true),
    ] {
        let Value::Object(rows) = &all[table] else {
            continue;
        };
        out.extend(rows.iter().map(|(name, version)| Package {
            instead,
            ..package(name, &format!("\"{name}\": \"{}\"", version.text()))
        }));
    }
    Some(out)
}

/// What the lines under a `[head]` are about.
#[derive(PartialEq)]
enum Table {
    Other,
    Packages,
    /// `[dependencies.serde]`: every line is about this one.
    One,
    Instead,
}
fn table(head: &str, out: &mut Vec<Package>) -> Table {
    let head = head.trim();
    if head.ends_with("dependencies") || head == "dependency-groups" {
        Table::Packages
    } else if let Some((_, name)) = head.rsplit_once("dependencies.") {
        let name = name.trim_matches(['"', '\'']);
        out.push(package(name, head));
        Table::One
    } else if head.starts_with("patch.") || matches!(head, "replace" | "tool.uv.sources") {
        Table::Instead
    } else {
        Table::Other
    }
}
/// The text between the brackets of `[head]`.
fn head(line: &str) -> Option<&str> {
    let line = line.strip_prefix('[')?;
    Some(line.rsplit_once(']').map_or(line, |(head, _)| head))
}
/// `serde.workspace = true` and `"serde" = "1"` are about `serde`.
fn key(line: &str) -> Option<&str> {
    let key = line.split_once('=')?.0.trim();
    let key = match key.starts_with(['"', '\'']) {
        true => key.trim_matches(['"', '\'']),
        false => key.split('.').next()?.trim(),
    };
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    (!key.is_empty() && key.chars().all(fits)).then_some(key)
}
/// A line of a table that names one package a line.
fn row(at: &Table, line: &str, out: &mut Vec<Package>) {
    match (at, key(line)) {
        (Table::One, _) => {
            if let Some(one) = out.last_mut() {
                one.says.push('\n');
                one.says.push_str(line)
            }
        }
        (Table::Packages | Table::Instead, Some(name)) => out.push(Package {
            instead: *at == Table::Instead,
            ..package(name, line)
        }),
        _ => {}
    }
}

fn cargo(text: &str) -> Vec<Package> {
    let (mut at, mut out) = (Table::Other, Vec::new());
    for line in lines(text) {
        match head(line) {
            Some(head) => at = table(head, &mut out),
            None => row(&at, line, &mut out),
        }
    }
    out
}

/// The tables of Poetry name one package a line. All others have lists of `"name>=1"`.
fn pyproject(text: &str) -> Vec<Package> {
    let (mut at, mut under, mut out) = (Table::Other, "", Vec::new());
    // A list that goes on over several lines, and whether it is one of packages.
    let mut list = None;
    for line in lines(text) {
        let items = if list.is_some() {
            line
        } else if let Some(head) = head(line) {
            under = head.trim();
            at = table(under, &mut out);
            continue;
        } else {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let name = name.trim().trim_matches(['"', '\'']);
            let poetry = under.starts_with("tool.poetry.");
            let Some(items) = value.trim().strip_prefix('[') else {
                // This one is the language itself.
                if !(poetry && name == "python") {
                    row(&at, line, &mut out)
                }
                continue;
            };
            let named = at == Table::Packages && poetry;
            if named {
                row(&at, line, &mut out)
            }
            let requires = under == "build-system" && name == "requires";
            let packages = at == Table::Packages || name.ends_with("dependencies") || requires;
            list = Some(packages && !named);
            items
        };
        let (items, closed) = quoted(items);
        if list == Some(true) {
            let items = items.iter().map(|item| (python_requirement(item), item));
            let items = items.filter(|(name, _)| !name.is_empty());
            out.extend(items.map(|(name, item)| package(&name, item)))
        }
        if closed {
            list = None
        }
    }
    out
}
/// The texts in quotes of one line of a list, and whether the list ends there. What stands in
/// braces is no package: `{include-group = "test"}`.
fn quoted(line: &str) -> (Vec<&str>, bool) {
    let (mut found, mut open, mut depth) = (Vec::new(), None, 0);
    for (at, c) in line.char_indices() {
        match (open, c) {
            (Some((mark, from)), _) if c == mark => {
                if depth == 0 {
                    found.push(&line[from..at])
                }
                open = None
            }
            (Some(_), _) => {}
            (None, '"' | '\'') => open = Some((c, at + 1)),
            (None, '{') => depth += 1,
            (None, '}') => depth -= 1,
            (None, ']') if depth == 0 => return (found, true),
            (None, '#') => break,
            _ => {}
        }
    }
    (found, false)
}
/// `requests[socks]>=2.31 ; python_version > "3"` is about `requests`.
fn python_requirement(line: &str) -> String {
    let named = |c: &char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let name: String = line.chars().take_while(named).collect();
    // Lines such as `-r other.txt` are options.
    let begins = name.starts_with(|c: char| c.is_ascii_alphanumeric());
    if begins {
        name.to_lowercase()
    } else {
        String::new()
    }
}

/// `require github.com/a/b v1.2.0 // indirect`, or the same without the word in a block.
fn go(text: &str) -> Vec<Package> {
    let (mut block, mut out) = (None, Vec::new());
    for line in lines(text) {
        if let Some(word) = line.strip_suffix('(') {
            block = Some(word.trim() == "require");
            continue;
        }
        if line == ")" {
            block = None;
            continue;
        }
        let module = match block {
            Some(required) => required.then_some(line),
            None => line.strip_prefix("require "),
        };
        let mut words = module.unwrap_or_default().split_whitespace();
        if let (Some(module), Some(version)) = (words.next(), words.next())
            && version.starts_with('v')
            && module.contains('.')
        {
            out.push(package(module, version))
        }
    }
    out
}
