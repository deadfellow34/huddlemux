//! An allow rule holds in the folder of the chat. In any other one the same words do something
//! else: `git status` starts what the settings of the repository there name.
use super::{Rules, Verdict};
use crate::{
    connection::Connection,
    json::{self, Value},
    stream::Ask,
};
use std::path::{Component, Path};

/// Where an assistant says that a command runs. Claude Code does not say it.
const NAMES: [&str; 3] = ["cwd", "Cwd", "workdir"];

impl Rules {
    /// What the rules of a chat in this folder say to a request.
    pub fn check_in(&self, dir: &Path, connection: Connection, ask: &Ask) -> Verdict {
        match self.check_ask(connection, ask) {
            Verdict::Allow if !stays(dir, &ask.detail) => Verdict::Ask,
            verdict => verdict,
        }
    }
}

/// Whether a card names no other folder than this one. The card is an object, or a text with
/// an object in one of its lines.
fn stays(dir: &Path, card: &str) -> bool {
    let here = |v: &Value<'_>| {
        let Value::Object(fields) = v else {
            return true;
        };
        let places = fields.iter().filter(|(k, _)| NAMES.contains(&k.as_ref()));
        places.into_iter().all(|(_, place)| match place {
            Value::Null => true,
            Value::String(place) => place.is_empty() || same(dir, place),
            _ => false,
        })
    };
    match json::parse(card.as_bytes()) {
        Some(whole) => here(&whole),
        None => {
            let lines = card.lines().filter_map(|l| json::parse(l.as_bytes()));
            lines.into_iter().all(|v| here(&v))
        }
    }
}
/// Whether both are one folder, however it is written. One below it can be a repository of
/// somebody else, so it is another one.
fn same(dir: &Path, place: &str) -> bool {
    let place = dir.join(place);
    let (Ok(there), Ok(here)) = (place.canonicalize(), dir.canonicalize()) else {
        return false;
    };
    // A link could lead elsewhere a moment later. Those right below the root, as `/tmp` of
    // macOS, belong to the system.
    let own = |up: &Path| dir.starts_with(up) || up.parent().is_none_or(|p| p.parent().is_none());
    there == here
        && !place.components().any(|c| c == Component::ParentDir)
        && place.ancestors().all(|up| own(up) || !up.is_symlink())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{connection::Connection::Codex, json::quote};
    use std::{fs, path::PathBuf};

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("huddlemux-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("proje/alt")).unwrap();
        fs::create_dir_all(dir.join("baska")).unwrap();
        dir
    }
    /// A request of Codex as it sends it, in this folder.
    fn check(dir: &Path, place: &str) -> Verdict {
        let rules = Rules {
            allow: vec!["git status".into()],
            deny: vec!["--porcelain".into()],
        };
        let raw = format!(
            r#"{{"kind":"command","threadId":"a","turnId":"b","itemId":"c","startedAtMs":1,"environmentId":"local","reason":"Durum","command":"/bin/zsh -lc 'git status'"{place},"commandActions":[{{"type":"unknown","command":"git status"}}],"proposedExecpolicyAmendment":["git","status"],"availableDecisions":["accept","cancel"]}}"#
        );
        rules.check_in(dir, Codex, &Ask::new("Komut", &raw))
    }

    #[test]
    fn an_allowed_command_of_codex_runs_only_in_the_folder_of_the_chat() {
        let top = folder("rule-folder");
        let dir = top.join("proje");
        let at = |place: &Path| {
            check(
                &dir,
                &format!(r#","cwd":{}"#, quote(place.to_str().unwrap())),
            )
        };
        let real = dir.canonicalize().unwrap();
        for place in [&dir, &dir.join(""), &dir.join("."), &real] {
            assert_eq!(at(place), Verdict::Allow, "{}", place.display());
        }
        for place in ["", r#","cwd":null"#, r#","cwd":"""#, r#","cwd":".""#] {
            assert_eq!(check(&dir, place), Verdict::Allow, "{place}");
        }
        for place in [
            &top.join("baska"),
            &top,
            // It can be a repository of its own.
            &dir.join("alt"),
            &dir.join("alt/.."),
            &dir.join("yok"),
        ] {
            assert_eq!(at(place), Verdict::Ask, "{}", place.display());
        }
        for place in [r#","cwd":["/x"]"#, r#","cwd":7"#, r#","cwd":"alt""#] {
            assert_eq!(check(&dir, place), Verdict::Ask, "{place}");
        }
        fs::remove_dir_all(top).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn a_link_to_the_folder_counts_only_when_nobody_can_turn_it() {
        let top = folder("rule-link");
        let (dir, link) = (top.join("proje"), top.join("baska/yol"));
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(!same(&dir, link.to_str().unwrap()));
        // The chat itself was opened there.
        assert!(same(&link, link.to_str().unwrap()));
        assert!(same(&link, dir.canonicalize().unwrap().to_str().unwrap()));
        fs::remove_dir_all(top).unwrap();
        if cfg!(target_os = "macos") {
            let dir = Path::new("/private/tmp");
            assert!(
                same(dir, "/tmp") && same(dir, "/tmp/") && same(Path::new("/tmp"), "/private/tmp")
            );
        }
    }
    /// Antigravity CLI names it in the input, which is one line of its card.
    #[test]
    fn the_folder_is_found_in_the_card_of_every_assistant() {
        let top = folder("rule-card");
        let dir = top.join("proje");
        let card = |place: &Path| {
            let place = quote(place.to_str().unwrap());
            format!("git status\n\n{{\"CommandLine\":\"git status\",\"Cwd\":{place}}}\n")
        };
        assert!(stays(&dir, &card(&dir)));
        assert!(!stays(&dir, &card(&top.join("baska"))));
        assert!(!stays(&dir, &card(&dir.join("alt"))));
        assert!(stays(
            &dir,
            "git status\n\n{\"CommandLine\":\"git status\"}\n"
        ));
        assert!(stays(
            &dir,
            r#"{"command":"git status","description":"Durum"}"#
        ));
        fs::remove_dir_all(top).unwrap();
    }
}
