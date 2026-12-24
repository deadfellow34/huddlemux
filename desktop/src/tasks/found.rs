//! The commands a project knows by its own files. They are only offered:
//! nothing runs before the user presses one and agrees.
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

/// Bytes read of a file, commands taken from one, and commands in all.
const BYTES: u64 = 512 * 1024;
const FROM_ONE: usize = 8;
const MOST: usize = 14;
/// Names looked at in the folder.
const NAMES: usize = 2000;
/// What people run most, in this order. The rest follows by name.
const USUAL: [&str; 11] = [
    "dev",
    "start",
    "build",
    "test",
    "check",
    "lint",
    "typecheck",
    "format",
    "run",
    "preview",
    "all",
];

fn text(path: PathBuf) -> Option<String> {
    let file = File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    file.take(BYTES).read_to_string(&mut text).ok()?;
    Some(text)
}
/// Can stand in a command without quotes.
fn plain(name: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.' | '/');
    name.len() <= 40
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(fits)
}
fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.retain(|name| plain(name));
    let place = |name: &String| USUAL.iter().position(|u| u == name).unwrap_or(USUAL.len());
    names.sort_by(|a, b| (place(a), a).cmp(&(place(b), b)));
    names.dedup();
    names.truncate(FROM_ONE);
    names
}
/// The scripts of package.json, for the program whose lock file is there.
fn scripts(dir: &Path) -> Option<Vec<String>> {
    let file: serde_json::Value = serde_json::from_str(&text(dir.join("package.json"))?).ok()?;
    let all = file["scripts"].as_object()?;
    // "prebuild" and "postbuild" run with "build".
    let beside = |name: &str| {
        let rest = name.strip_prefix("pre").or(name.strip_prefix("post"));
        rest.is_some_and(|rest| all.contains_key(rest))
    };
    let names = all.keys().filter(|name| !beside(name)).cloned().collect();
    let runner = [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
    ];
    let runner = runner.iter().find(|(lock, _)| dir.join(lock).is_file());
    let runner = runner.map_or("npm", |(_, name)| name);
    let command = |name: String| format!("{runner} run {name}");
    Some(sorted(names).into_iter().map(command).collect())
}
/// The names before a colon at the start of a line.
fn targets(file: &str) -> Vec<String> {
    let name = |line: &str| {
        let (name, rest) = line.split_once(':')?;
        // "a := b" sets a value.
        let sets = rest.starts_with('=') || name.contains('=');
        let name = name.trim_end();
        (!sets && !line.starts_with(char::is_whitespace)).then(|| name.to_owned())
    };
    sorted(file.lines().filter_map(name).collect())
}
fn made(dir: &Path) -> Vec<String> {
    let make = ["Makefile", "makefile", "GNUmakefile"];
    let make = make.iter().find_map(|name| text(dir.join(name)));
    let make = targets(&make.unwrap_or_default());
    let just = ["justfile", "Justfile", ".justfile"];
    let just = just.iter().find_map(|name| text(dir.join(name)));
    let just = targets(&just.unwrap_or_default());
    let make = make.into_iter().map(|name| format!("make {name}"));
    make.chain(just.into_iter().map(|name| format!("just {name}")))
        .collect()
}
/// The commands of a folder, those of its own scripts first.
pub fn look(dir: &Path) -> Vec<String> {
    let mut all = scripts(dir).unwrap_or_default();
    all.extend(made(dir));
    let has = |name: &str| dir.join(name).is_file();
    let mut add = |there: bool, commands: &[&str]| {
        if there {
            all.extend(commands.iter().map(|c| (*c).to_owned()))
        }
    };
    let rust = has("Cargo.toml");
    add(rust && has("src/main.rs"), &["cargo run"]);
    add(rust, &["cargo test", "cargo check", "cargo clippy"]);
    add(has("go.mod"), &["go test ./...", "go build ./..."]);
    let python = text(dir.join("pyproject.toml")).unwrap_or_default();
    add(
        has("pytest.ini") || python.contains("[tool.pytest"),
        &["pytest"],
    );
    let entries = std::fs::read_dir(dir).into_iter().flatten().take(NAMES);
    let net = entries.flatten().any(|e| {
        let ending = PathBuf::from(e.file_name());
        let ending = ending.extension().and_then(|e| e.to_str());
        matches!(ending, Some("sln" | "slnx" | "csproj" | "fsproj"))
    });
    add(net, &["dotnet build", "dotnet test"]);
    all.truncate(MOST);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[(&str, &str)]) -> Vec<String> {
        let dir = std::env::temp_dir().join(format!("ortak-found-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        for (name, words) in files {
            std::fs::write(dir.join(name), words).unwrap()
        }
        let all = look(&dir);
        std::fs::remove_dir_all(dir).unwrap();
        all
    }
    #[test]
    fn the_scripts_of_a_project_come_in_the_usual_order() {
        let package = r#"{"scripts":{"zeta":"x","prebuild":"x","build":"x","dev":"x","a b":"x","-x":"x","predict":"x","x;rm":"x"}}"#;
        let all = folder("npm", &[("package.json", package)]);
        assert_eq!(
            all,
            [
                "npm run dev",
                "npm run build",
                "npm run predict",
                "npm run zeta"
            ]
        );
        let all = folder("pnpm", &[("package.json", package), ("pnpm-lock.yaml", "")]);
        assert_eq!(all[0], "pnpm run dev");
        for broken in ["", "[]", "{\"scripts\":3}", "{\"scripts\":"] {
            assert!(folder("broken", &[("package.json", broken)]).is_empty())
        }
    }
    #[test]
    fn make_and_just_offer_their_targets_only() {
        let make = "CC := gcc\nA = b:c\n.PHONY: all\n%.o: %.c\nbuild: a.o\n\tgcc: x\ntest: build\n$(X): y\nbuild: again\n";
        let just = "set shell := [\"sh\"]\ndeploy target: build\n  echo\nfmt:\n  x\n";
        let all = folder("make", &[("Makefile", make), ("justfile", just)]);
        assert_eq!(all, ["make build", "make test", "just fmt"]);
    }
    #[test]
    fn other_languages_offer_their_usual_commands() {
        let rust = folder("rust", &[("Cargo.toml", ""), ("src/main.rs", "")]);
        assert_eq!(rust[..2], ["cargo run", "cargo test"]);
        assert!(!folder("lib", &[("Cargo.toml", "")]).contains(&"cargo run".into()));
        assert_eq!(folder("go", &[("go.mod", "")])[0], "go test ./...");
        let python = [("pyproject.toml", "[tool.pytest.ini_options]")];
        assert_eq!(folder("py", &python), ["pytest"]);
        assert_eq!(folder("net", &[("Uygulama.sln", "")])[0], "dotnet build");
        assert!(folder("empty", &[]).is_empty());
        assert!(look(Path::new("/yok/boyle/bir/klasor")).is_empty());
        let many: String = (0..40).map(|i| format!("t{i:02}:\n")).collect();
        assert_eq!(folder("many", &[("Makefile", &many)]).len(), FROM_ONE);
    }
}
