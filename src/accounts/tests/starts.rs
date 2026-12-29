use super::*;
use std::{collections::BTreeMap, ffi::OsString, process::Command};
const CLAUDE: Provider = Provider::Claude;
const CODEX: Provider = Provider::Codex;

/// What the program would be told besides what it has from us: None for taken away.
fn told(
    place: &Place,
    p: Provider,
    id: Account,
    vars: &[(&str, &str)],
) -> Result<BTreeMap<String, Option<String>>, String> {
    let mut cmd = Command::new("x");
    let vars = vars
        .iter()
        .map(|(k, v)| (OsString::from(k), OsString::from(v)));
    place.shelf.enter_from(&mut cmd, p, id, vars)?;
    let text = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
    Ok(cmd
        .get_envs()
        .map(|(k, v)| (text(k), v.map(text)))
        .collect())
}
#[test]
fn each_account_starts_in_its_own_folder_without_the_sign_in_of_another() {
    let place = Place::new("starts");
    let (a, b) = (place.add(CLAUDE, "İş"), place.add(CLAUDE, "Kişisel"));
    let c = place.add(CODEX, "İş");
    let home = |p, id| place.home(p, id).to_string_lossy().into_owned();
    let vars = [
        ("CLAUDE_CODE_OAUTH_TOKEN", "gizli"),
        ("ANTHROPIC_CUSTOM_HEADERS", "gizli"),
        ("ANTHROPIC_MODEL", "opus"),
        ("CLAUDE_CODE_USE_BEDROCK", "1"),
        ("CLAUDE_CODE_USE_POWERSHELL_TOOL", "1"),
        ("OPENAI_ORGANIZATION", "gizli"),
        ("CODEX_SQLITE_HOME", "/x"),
        ("CODEX_HOME", "/benim/codex"),
        ("PATH", "/bin"),
    ];
    for id in [a, b] {
        let told = told(&place, CLAUDE, id, &vars).unwrap();
        assert_eq!(told["CLAUDE_CONFIG_DIR"], Some(home(CLAUDE, id)));
        for gone in [
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_CUSTOM_HEADERS",
            "CLAUDE_CODE_USE_BEDROCK",
        ] {
            assert_eq!(told[gone], None);
        }
        assert_eq!(told.len(), 4, "{told:?}");
    }
    let codex = told(&place, CODEX, c, &vars).unwrap();
    assert_eq!(codex["CODEX_HOME"], Some(home(CODEX, c)));
    assert_eq!((codex.len(), &codex["OPENAI_ORGANIZATION"]), (3, &None));
    // The ordinary account starts as it always did.
    for p in WITH {
        assert!(
            told(&place, p, Account::default(), &vars)
                .unwrap()
                .is_empty()
        );
    }
}
#[test]
fn a_program_that_was_started_from_an_account_does_not_pass_it_on() {
    let place = Place::new("nested");
    let (a, b) = (place.add(CLAUDE, "İş"), place.add(CODEX, "İş"));
    let (claude, codex) = (place.home(CLAUDE, a), place.home(CODEX, b));
    let vars = [
        ("CLAUDE_CONFIG_DIR", &*claude.to_string_lossy()),
        ("CODEX_HOME", &*codex.to_string_lossy()),
    ];
    let usual = told(&place, CLAUDE, Account::default(), &vars).unwrap();
    assert_eq!((usual.len(), &usual["CLAUDE_CONFIG_DIR"]), (2, &None));
    let own = told(&place, CODEX, b, &vars).unwrap();
    assert_eq!(own["CLAUDE_CONFIG_DIR"], None);
    assert_eq!(own["CODEX_HOME"].as_deref(), codex.to_str());
}
#[test]
fn a_chat_of_a_broken_account_does_not_start_with_another_one() {
    let place = Place::new("unusable");
    let id = place.add(CLAUDE, "İş");
    fs::write(place.shelf.dir(CLAUDE, id).join(CARD), "{").unwrap();
    assert_eq!(told(&place, CLAUDE, id, &[]).unwrap_err(), UNREADABLE);
    fs::remove_dir_all(place.shelf.dir(CLAUDE, id)).unwrap();
    assert_eq!(told(&place, CLAUDE, id, &[]).unwrap_err(), GONE);
}
/// Not only the command is right: what the program sees when it runs is, too.
#[cfg(unix)]
#[test]
fn the_program_of_a_chat_sees_only_the_folder_of_its_own_account() {
    use crate::{chat::Chat, connection::Connection, discovery::LaunchSpec, subscription::Pipe};
    use std::os::unix::fs::PermissionsExt;
    let place = Place::new("sees");
    let program = place.dir.join("claude-yerine");
    let text = "#!/bin/sh\necho \"[$CLAUDE_CONFIG_DIR|$CODEX_HOME]\"\n";
    fs::write(&program, text).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
    let ids = [place.add(CLAUDE, "İş"), place.add(CLAUDE, "Kişisel")];
    for id in ids {
        let mut chat = Chat::at(Connection::Claude, place.dir.clone(), None).unwrap();
        chat.account = id;
        let pipe = Pipe::start(LaunchSpec::given(&program), &chat, true, &[]).unwrap();
        let line = pipe.lines.recv().unwrap().unwrap();
        let home = place.home(CLAUDE, id);
        let codex = env::var("CODEX_HOME").unwrap_or_default();
        let told = String::from_utf8(line).unwrap();
        assert_eq!(told.trim(), format!("[{}|{codex}]", home.display()));
    }
    // Nothing is started for an account that is gone.
    fs::remove_dir_all(place.shelf.dir(CLAUDE, ids[0])).unwrap();
    let mut chat = Chat::at(Connection::Claude, place.dir.clone(), None).unwrap();
    chat.account = ids[0];
    let started = Pipe::start(LaunchSpec::given(&program), &chat, true, &[]);
    assert_eq!(started.err().as_deref(), Some(GONE));
}
