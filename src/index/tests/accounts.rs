//! The chats of every account stand in one list, and one that went from one to another only
//! once.
use super::*;
use crate::accounts::{Account, Shelf};

struct Two {
    home: PathBuf,
    index: Index,
    shelf: Shelf,
}
impl Two {
    fn new(name: &str) -> Self {
        let home = env::temp_dir().join(format!("hmux-{name}-{}", cache::hash(SystemTime::now())));
        fs::create_dir_all(home.join("ortak")).unwrap();
        let index = index(&home);
        let shelf = Shelf {
            own: index.own.clone(),
            claude: Some(index.claude.clone()),
            codex: Some(index.codex.clone()),
        };
        Self { home, index, shelf }
    }
    fn add(&self, p: Provider, name: &str) -> Account {
        self.shelf.add(p, name).unwrap().id
    }
    fn log(&self, account: Account, id: &str) -> PathBuf {
        let home = self.shelf.home(Provider::Claude, account).unwrap();
        home.join("projects/-proje").join(format!("{id}.jsonl"))
    }
    fn rows(&mut self) -> Vec<(String, Account, usize, usize)> {
        self.index.data.clear();
        self.index.look();
        let all = Filter {
            all: true,
            ..Filter::default()
        };
        let report = self.index.snapshot(&all, 30, time::now());
        let row = |s: &Session<'_>| (s.log.id.clone(), s.log.account, s.usage.count, s.agents);
        let mut rows: Vec<_> = report.sessions.iter().map(row).collect();
        rows.sort();
        rows
    }
}
impl Drop for Two {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.home);
    }
}
/// A line of a chat, and with an answer also what that has cost.
fn says(id: &str, nth: u32) -> String {
    format!(
        "{{\"type\":\"user\",\"sessionId\":\"{id}\",\"cwd\":\"/proje\",\"timestamp\":\"2026-12-28T07:40:0{nth}.000Z\",\"message\":{{\"role\":\"user\",\"content\":\"Kargo {id}\"}}}}\n{{\"type\":\"assistant\",\"sessionId\":\"{id}\",\"cwd\":\"/proje\",\"requestId\":\"r{id}{nth}\",\"timestamp\":\"2026-12-28T07:41:0{nth}.000Z\",\"message\":{{\"id\":\"m{id}{nth}\",\"role\":\"assistant\",\"model\":\"claude-opus-5-6\",\"content\":\"Bakıyorum\",\"usage\":{{\"input_tokens\":10,\"output_tokens\":5}}}}}}\n"
    )
}
fn put(path: &Path, text: &str, ago: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    let at = SystemTime::now() - Duration::from_secs(ago);
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(at).unwrap()
}

#[test]
fn a_chat_that_went_on_in_another_account_stands_there_only_once() {
    let mut two = Two::new("twice");
    let usual = Account::default();
    let work = two.add(Provider::Claude, "İş");
    put(&two.log(usual, "a"), &says("a", 1), 500);
    put(&two.log(work, "b"), &says("b", 1), 400);
    // The third one was carried over and has gone on there, with its sub-agent.
    put(&two.log(usual, "c"), &says("c", 1), 300);
    put(&two.log(work, "c"), &(says("c", 1) + &says("c", 2)), 200);
    for account in [usual, work] {
        let agent = two
            .log(account, "c")
            .with_extension("")
            .join("subagents/agent-x.jsonl");
        put(&agent, &says("c", 3), 250);
    }
    let row = |id: &str, account, calls, agents| (id.to_owned(), account, calls, agents);
    let rows = two.rows();
    assert_eq!(
        rows,
        [
            row("a", usual, 1, 0),
            row("b", work, 1, 0),
            row("c", work, 3, 1)
        ]
    );
    let here = |two: &Two, id: &str| {
        let found = two
            .index
            .transcript(Provider::Claude, id, Path::new("/proje"));
        found.unwrap()
    };
    assert_eq!(here(&two, "b"), two.log(work, "b"));
    assert_eq!(here(&two, "c"), two.log(work, "c"));

    // It comes back, and what was said in between is in it.
    put(
        &two.log(usual, "c"),
        &(says("c", 1) + &says("c", 2) + &says("c", 4)),
        100,
    );
    assert_eq!(two.rows()[2], row("c", usual, 4, 1));
    assert_eq!(here(&two, "c"), two.log(usual, "c"));
}
#[test]
fn the_quota_of_one_account_is_not_shown_for_another() {
    let mut two = Two::new("quotas");
    let work = two.add(Provider::Codex, "İş");
    let usual = Account::default();
    let log = |used: u32, at: &str| {
        format!(
            "{{\"timestamp\":\"{at}\",\"type\":\"session_meta\",\"payload\":{{\"id\":\"s{used}\",\"cwd\":\"/proje\"}}}}\n{{\"timestamp\":\"{at}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"rate_limits\":{{\"primary\":{{\"used_percent\":{used},\"window_minutes\":300,\"resets_at\":4000000000}}}}}}}}\n"
        )
    };
    let home = |account| {
        two.shelf
            .home(Provider::Codex, account)
            .unwrap()
            .join("sessions")
    };
    put(
        &home(usual).join("rollout-s90.jsonl"),
        &log(90, "2026-12-20T10:00:00Z"),
        50,
    );
    put(
        &home(work).join("rollout-s5.jsonl"),
        &log(5, "2026-12-21T10:00:00Z"),
        5,
    );
    two.index.look();
    let used = |account| {
        let quota = two.index.quota_of(Provider::Codex, account);
        quota.and_then(|q| q.window(300, 0)).map(|(used, _)| used)
    };
    assert_eq!((used(usual), used(work)), (Some(90.), Some(5.)));
    let all = Filter::default();
    let report = two.index.snapshot(&all, 30, time::now());
    assert_eq!(
        report.codex.and_then(|q| q.window(300, 0)).map(|w| w.0),
        Some(90.)
    );
}
