//! An account goes: what signs in goes with it, and its chats only when the user says so.
use super::*;
use crate::storage::tests::all;
const CLAUDE: Provider = Provider::Claude;
const ID: &str = "0000000c-1111-4222-8333-444455556666";

fn put(path: PathBuf, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap()
}
/// An account with a sign-in, a chat, and a link to the ordinary folder.
fn used(name: &str) -> (Place, Account) {
    let place = Place::new(name);
    put(
        place.home(CLAUDE, Account::default()).join("agents/a.md"),
        "ajan",
    );
    let id = place.add(CLAUDE, "İş");
    place.shelf.take(CLAUDE, id).unwrap();
    let home = place.home(CLAUDE, id);
    put(home.join(".credentials.json"), "gizli");
    put(home.join(".claude.json"), "{}");
    let log = "{\"type\":\"user\"}\n";
    put(home.join(format!("projects/-is/{ID}.jsonl")), log);
    put(
        place.shelf.own.join(format!("quota/claude-{id}.json")),
        "{}",
    );
    (place, id)
}
fn remove(place: &Place, id: Account, keep: bool) {
    // Without the program nobody has signed out, and the user is told so.
    let told = place.shelf.remove(CLAUDE, id, keep).unwrap();
    assert!(told.unwrap().contains("çıkış yapamadı"));
    let usual = all(&place.home(CLAUDE, Account::default()));
    assert_eq!(usual.keys().collect::<Vec<_>>(), ["agents/a.md"]);
}

#[test]
fn the_chats_of_an_account_stay_when_it_goes() {
    let (place, id) = used("closes");
    let holds = place.shelf.holds(CLAUDE, id);
    assert_eq!((holds.chats, holds.bytes), (1, 16));
    remove(&place, id, true);
    let left = all(&place.home(CLAUDE, id));
    let log = format!("projects/-is/{ID}.jsonl");
    assert_eq!(left.keys().collect::<Vec<_>>(), [&log]);
    assert_eq!(all(&place.shelf.dir(CLAUDE, id)).len(), 2);
    // Nobody can choose it, but the lists still find its chats and know its name.
    assert_eq!(place.shelf.list().unwrap(), []);
    assert_eq!(place.shelf.name(CLAUDE, id).as_deref(), Some("İş"));
    assert_eq!(place.shelf.homes(CLAUDE).len(), 1);
    let (used, told) = place.shelf.usable(CLAUDE, id);
    assert!(used.usual() && told.unwrap().starts_with(CLOSED));
    let mut cmd = std::process::Command::new("x");
    assert_eq!(place.shelf.enter(&mut cmd, CLAUDE, id), Err(CLOSED.into()));
    // One of its chats still can go on elsewhere, and its name is free again.
    assert!(carry(CLAUDE, ID, id, Account::default()).unwrap().is_some());
    place.add(CLAUDE, "İş");
}
#[test]
fn keeping_chats_never_depends_on_recognizing_their_filenames() {
    let place = Place::new("unrecognized");
    for (provider, file) in [
        (CLAUDE, "projects/-is/new-format.jsonl"),
        (Provider::Codex, "session_index.jsonl"),
    ] {
        let id = place.add(provider, "İş");
        let home = place.home(provider, id);
        put(home.join(file), "history");
        put(home.join("auth.json"), "discard");
        assert_eq!(place.shelf.holds(provider, id).chats, 0);
        place.shelf.remove(provider, id, true).unwrap();
        assert_eq!(fs::read_to_string(home.join(file)).unwrap(), "history");
        assert!(!home.join("auth.json").exists());
        assert!(place.shelf.entry(provider, id).unwrap().closed());
    }
}

#[test]
fn a_stale_window_cannot_reopen_or_erase_an_account_that_only_keeps_chats() {
    let (place, id) = used("stale");
    remove(&place, id, true);
    let home = place.home(CLAUDE, id);
    let before = all(&home);
    assert!(place.shelf.rename(CLAUDE, id, "Yeni").is_err());
    assert!(place.shelf.remove(CLAUDE, id, false).is_err());
    assert!(place.shelf.list().unwrap().is_empty());
    assert_eq!(all(&home), before);
}
#[test]
fn an_account_goes_with_everything_when_the_user_wants_that() {
    let (place, id) = used("erases");
    put(
        place.shelf.own.join(format!("old-chats-{id}/packs/x.json")),
        "{}",
    );
    put(place.shelf.own.join(format!("storage-{id}.json")), "{}");
    put(place.shelf.own.join("storage.json"), "{}");
    put(place.shelf.root().join(".gone-0/kalan"), "x");
    remove(&place, id, false);
    let left = all(&place.shelf.own);
    let left: Vec<_> = left
        .keys()
        .filter(|name| !name.starts_with("locks/"))
        .collect();
    assert_eq!(left, ["storage.json"]);
    assert_eq!(place.shelf.name(CLAUDE, id), None);
}
#[test]
fn an_account_with_an_open_chat_stays_as_it_is() {
    let (place, id) = used("open");
    let before = all(&place.shelf.dir(CLAUDE, id));
    let connection = crate::connection::Connection::Claude;
    let _held = system::session_lock_in(&place.shelf.own, connection, ID).unwrap();
    assert!(place.shelf.remove(CLAUDE, id, false).is_err());
    assert_eq!(all(&place.shelf.dir(CLAUDE, id)), before);
}
#[test]
fn the_ordinary_account_cannot_be_taken_away() {
    let (place, _) = used("usual");
    let usual = Account::default();
    assert!(place.shelf.remove(CLAUDE, usual, false).is_err());
    assert!(place.shelf.rename(CLAUDE, usual, "Ev").is_err());
    assert!(place.shelf.signing(CLAUDE, usual, Way::Out).is_err());
}
#[cfg(unix)]
#[test]
fn the_assistant_itself_signs_out_of_its_own_folder_only() {
    let (place, id) = used("signs");
    let home = place.home(CLAUDE, id);
    let told = place.stand_in(0);
    place.shelf.sign_out(CLAUDE, id).unwrap();
    assert_eq!(place.shelf.remove(CLAUDE, id, true), Ok(None));
    let codex = place.add(Provider::Codex, "İş");
    place.shelf.sign_out(Provider::Codex, codex).unwrap();
    let told = fs::read_to_string(told).unwrap();
    let mut told = told.lines().map(|line| line.split('|').collect::<Vec<_>>());
    for _ in 0..2 {
        let line = told.next().unwrap();
        assert_eq!(
            (line[0], line[1]),
            ("auth logout", &*home.to_string_lossy())
        );
    }
    let line = told.next().unwrap();
    let home = place.home(Provider::Codex, codex);
    assert_eq!((line[0], line[2]), ("logout", &*home.to_string_lossy()));
    // One that fails says so.
    place.stand_in(1);
    assert!(place.shelf.sign_out(Provider::Codex, codex).is_err());
}
#[cfg(unix)]
#[test]
fn a_line_for_a_terminal_names_the_folder_of_the_account() {
    let shelf = Shelf::at("/tmp/ali'nin yeri".into(), None, None);
    let id = Account::parse("00000000000000aa").unwrap();
    let line = shelf.line(CLAUDE, id, words(CLAUDE, Way::In)).unwrap();
    let asks = line.replace(" claude auth login", " printenv CLAUDE_CONFIG_DIR");
    assert_ne!(asks, line);
    let told = std::process::Command::new("/bin/sh")
        .args(["-c", &asks])
        .output()
        .unwrap();
    let home = shelf.home(CLAUDE, id).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&told.stdout).trim_end(),
        home.to_str().unwrap()
    );
    // The ordinary one is what the program takes by itself.
    let usual = shelf.line(
        Provider::Codex,
        Account::USUAL,
        words(Provider::Codex, Way::In),
    );
    assert_eq!(usual.as_deref(), Some("codex login"));
}
#[test]
fn an_account_of_codex_keeps_its_archived_chats_and_waits_for_the_open_ones() {
    let place = Place::new("codex-leaves");
    let codex = Provider::Codex;
    let id = place.add(codex, "İş");
    let home = place.home(codex, id);
    let name = format!("rollout-2026-12-28T10-00-00-{ID}.jsonl");
    put(home.join("archived_sessions").join(&name), "{}\n");
    assert_eq!(place.shelf.holds(codex, id).chats, 1);
    put(home.join("sessions/2026/12/28").join(&name), "{}\n");
    let connection = crate::connection::Connection::Codex;
    let held = system::session_lock_in(&place.shelf.own, connection, ID).unwrap();
    assert!(place.shelf.remove(codex, id, true).is_err());
    drop(held);
    place.shelf.remove(codex, id, true).unwrap();
    assert!(home.join("archived_sessions").join(&name).is_file());
}
