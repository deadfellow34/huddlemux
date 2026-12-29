//! A chat goes on in another account: nothing of it is lost, and nothing is written over.
use super::*;
use crate::{connection::Connection, storage::tests::all};
const CLAUDE: Provider = Provider::Claude;
const ID: &str = "0000000a-1111-4222-8333-444455556666";

struct Chats {
    place: Place,
    work: Account,
}
impl Chats {
    fn new(name: &str) -> Self {
        let place = Place::new(name);
        let work = place.add(CLAUDE, "İş");
        let chats = Self { place, work };
        chats.write(Account::default(), "projects/-is/ID.jsonl", "bir\niki\n");
        for (name, text) in [
            ("projects/-is/ID/subagents/agent-a.jsonl", "alt\n"),
            ("projects/-is/ID/tool-results/ç.txt", "uzun"),
            ("tasks/ID/1.json", "{}"),
            ("projects/-is/memory/MEMORY.md", "not"),
        ] {
            chats.write(Account::default(), name, text)
        }
        chats
    }
    fn file(&self, account: Account, name: &str) -> PathBuf {
        let home = self.place.home(CLAUDE, account);
        home.join(name.replace("ID", ID))
    }
    fn write(&self, account: Account, name: &str, text: &str) {
        let file = self.file(account, name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap()
    }
    fn read(&self, account: Account, name: &str) -> String {
        fs::read_to_string(self.file(account, name)).unwrap()
    }
    fn there(&self) -> Result<Option<PathBuf>, String> {
        carry(CLAUDE, ID, Account::default(), self.work)
    }
}
const LOG: &str = "projects/-is/ID.jsonl";

#[test]
fn a_chat_goes_on_in_the_other_account_with_all_that_belongs_to_it() {
    let chats = Chats::new("carry");
    let (usual, work) = (Account::default(), chats.work);
    let before = all(&chats.place.home(CLAUDE, usual));
    let log = chats.there().unwrap().unwrap();
    assert_eq!(log, chats.file(work, LOG));
    let there = all(&chats.place.home(CLAUDE, work));
    // The notes of the project are not of this chat.
    assert_eq!(there.len(), 4);
    assert!(there.iter().all(|(name, text)| before[name] == *text));
    assert_eq!(all(&chats.place.home(CLAUDE, usual)), before);
    assert!(chats.place.shelf.agreed(work, ID) && !chats.place.shelf.agreed(usual, ID));

    // It went on there, and comes back. Only what is new is added.
    chats.write(work, LOG, "bir\niki\nüç\n");
    chats.write(work, "projects/-is/ID/subagents/agent-b.jsonl", "ikinci\n");
    let back = carry(CLAUDE, ID, work, usual).unwrap().unwrap();
    assert_eq!(back, chats.file(usual, LOG));
    assert_eq!(chats.read(usual, LOG), "bir\niki\nüç\n");
    assert_eq!(
        chats.read(usual, "projects/-is/ID/subagents/agent-b.jsonl"),
        "ikinci\n"
    );
    let at = |path: &Path| path.metadata().unwrap().modified().unwrap();
    assert!(at(&back) >= at(&log));
    // Once more changes nothing.
    assert!(carry(CLAUDE, ID, work, usual).unwrap().is_some());
    assert_eq!(chats.read(usual, LOG), "bir\niki\nüç\n");
}
#[test]
fn a_chat_that_went_on_in_both_accounts_is_left_alone() {
    let chats = Chats::new("apart");
    chats.write(chats.work, LOG, "bir\nbaşka\n");
    let there = all(&chats.place.home(CLAUDE, chats.work));
    assert_eq!(chats.there().unwrap(), None);
    assert_eq!(all(&chats.place.home(CLAUDE, chats.work)), there);
    assert!(!chats.place.shelf.agreed(chats.work, ID));
    // Codex never opens a session of another account, so nothing is copied for it.
    let codex = chats.place.add(Provider::Codex, "İş");
    assert_eq!(
        carry(Provider::Codex, ID, Account::default(), codex),
        Ok(None)
    );
}
#[test]
fn nothing_is_copied_into_an_account_that_cannot_be_used() {
    let chats = Chats::new("unfit");
    fs::write(chats.place.shelf.dir(CLAUDE, chats.work).join(CARD), "{").unwrap();
    assert_eq!(chats.there(), Err(UNREADABLE.into()));
    assert!(carry(CLAUDE, ID, Account::default(), fresh()).is_err());
    assert!(carry(CLAUDE, "../../x", Account::default(), chats.work).is_err());
    assert!(all(&chats.place.home(CLAUDE, chats.work)).is_empty());
}
#[test]
fn a_chat_in_use_waits_for_whoever_has_it() {
    let chats = Chats::new("held");
    let own = &chats.place.shelf.own;
    let held = system::session_lock_in(own, Connection::Claude, ID).unwrap();
    let freed = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(250));
        drop(held)
    });
    assert!(chats.there().unwrap().is_some());
    freed.join().unwrap()
}
#[test]
fn a_program_that_only_rests_with_the_chat_is_asked_to_let_go() {
    let chats = Chats::new("asked");
    let own = chats.place.shelf.own.clone();
    let held = system::session_lock_in(&own, Connection::Claude, ID).unwrap();
    let key = crate::takeover::key(Connection::Claude, ID);
    let request = own.join("asks").join(format!("{key:016x}.ask"));
    let seen = request.clone();
    let rests = std::thread::spawn(move || {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !seen.exists() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5))
        }
        let asked = seen.exists();
        drop(held);
        asked
    });
    assert!(chats.there().unwrap().is_some());
    assert!(rests.join().unwrap() && !request.exists());
}
#[cfg(unix)]
#[test]
fn a_link_in_the_other_folder_is_not_followed() {
    use std::os::unix::fs::symlink;
    let chats = Chats::new("target");
    let elsewhere = chats.place.dir.join("başka");
    fs::create_dir_all(&elsewhere).unwrap();
    let home = chats.place.home(CLAUDE, chats.work);
    fs::create_dir_all(home.join("projects")).unwrap();
    symlink(&elsewhere, home.join("projects/-is")).unwrap();
    symlink(&elsewhere, home.join("tasks")).unwrap();
    assert!(chats.there().is_err());
    assert!(all(&elsewhere).is_empty());
}
/// Claude Code asks before it sends what another account has said. Only the user can say yes.
#[cfg(unix)]
#[test]
fn only_a_chat_that_the_user_has_moved_is_opened_with_another_sign_in() {
    use crate::{chat::Chat, discovery::LaunchSpec, fork::Fork};
    use std::os::unix::fs::PermissionsExt;
    let chats = Chats::new("agreed");
    let program = |version: &str| {
        let path = chats.place.dir.join(format!("claude-{version}"));
        fs::write(
            &path,
            format!("#!/bin/sh\necho '{version} (Claude Code)'\n"),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        LaunchSpec::given(&path)
    };
    let (new, old) = (program("2.1.341"), program("2.1.340"));
    let mut chat = Chat::at(Connection::Claude, chats.place.dir.clone(), None).unwrap();
    chat.account = chats.work;
    assert_eq!(flags(&new, &chat), None);
    chat.id = Some(ID.into());
    assert_eq!(flags(&new, &chat), None);
    chats.there().unwrap();
    assert_eq!(flags(&new, &chat), Some("--allow-account-switch"));
    assert_eq!(flags(&old, &chat), None);
    // Another account has not been agreed to.
    chat.account = Account::default();
    assert_eq!(flags(&new, &chat), None);

    // A copy of it takes the word along.
    let copy = "0000000b-1111-4222-8333-444455556666";
    (chat.account, chat.id) = (chats.work, None);
    chat.fork = Fork::new(ID, None);
    assert!(flags(&new, &chat).is_some());
    follow(&chat, copy);
    (chat.id, chat.fork) = (Some(copy.into()), None);
    assert!(flags(&new, &chat).is_some());
}
