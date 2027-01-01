use super::*;
use std::cell::RefCell;
mod accounts;
mod packing;
mod places;
mod setting;
mod sweeping;
mod vaults;

thread_local! {
    /// The folders of this test.
    pub static PLACES: RefCell<Option<Places>> = const { RefCell::new(None) };
}

/// Folders of a test, away from those of the user.
pub(crate) struct Home {
    pub dir: PathBuf,
    pub places: Places,
}
impl Home {
    /// `ready`, `there` and `back` look here for the rest of this test.
    pub fn new(name: &str) -> Self {
        let nth = crate::cache::hash((name, std::time::SystemTime::now()));
        let dir = std::env::temp_dir().join(format!("huddlemux-storage-{name}-{nth:x}"));
        fs::create_dir_all(dir.join("claude/projects")).unwrap();
        let dir = dir.canonicalize().unwrap();
        let places = Places {
            claude: dir.join("claude"),
            own: dir.join("own"),
            managed: vec![dir.join("managed.json")],
        };
        fs::create_dir_all(&places.own).unwrap();
        PLACES.with(|own| *own.borrow_mut() = Some(places.clone()));
        Self { dir, places }
    }
    pub fn project(&self, name: &str) -> PathBuf {
        let dir = self.places.projects().join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
    /// A chat that was used last so many days ago, with a sub-agent and a tool result.
    pub fn chat(&self, project: &str, nth: u32, days: u64) -> String {
        let id = id(nth);
        let dir = self.project(project);
        let row = |kind: &str, text: &str| {
            format!(
                "{{\"type\":\"{kind}\",\"sessionId\":\"{id}\",\"cwd\":\"/is/{project}\",\"timestamp\":\"2026-12-01T10:00:00.000Z\",\"message\":{{\"id\":\"m{nth}{}\",\"role\":\"{kind}\",\"model\":\"claude-opus-5-6\",\"content\":\"{text}\",\"usage\":{{\"input_tokens\":10,\"output_tokens\":5}}}}}}\n",
                text.len()
            )
        };
        let log = row("user", &format!("Kargo takibi {nth}")) + &row("assistant", "Bakıyorum.");
        put(&dir.join(format!("{id}.jsonl")), &log, days);
        let agent = row("assistant", "Alt ajanın yanıtı");
        put(
            &dir.join(format!("{id}/subagents/agent-a{nth}.jsonl")),
            &agent,
            days,
        );
        put(
            &dir.join(format!("{id}/tool-results/ç.txt")),
            &"sonuç\n".repeat(500),
            days,
        );
        id
    }
    pub fn log(&self, project: &str, id: &str) -> PathBuf {
        self.places
            .projects()
            .join(project)
            .join(format!("{id}.jsonl"))
    }
    pub fn policy(&self, change: impl FnOnce(&mut Policy)) {
        Policy::change(&self.places, |p| {
            change(p);
            // Give tiny test chats a matching quota without relaxing the
            // persisted limit checks or allocating a GiB per fixture.
            if (1..GB).contains(&p.limit) {
                fs::write(self.places.claude.join("quota-padding"), []).unwrap();
                p.limit += GB;
            }
        })
        .unwrap();
    }
    pub fn sweep(&self, keep: &[&str]) -> Result<Done, String> {
        let keep = keep.iter().map(|id| (*id).to_owned()).collect();
        sweep(&self.places, &keep, &mut |_, _| ())
    }
}
impl Drop for Home {
    fn drop(&mut self) {
        PLACES.with(|own| *own.borrow_mut() = None);
        let _ = fs::remove_dir_all(&self.dir);
    }
}
pub(crate) fn id(nth: u32) -> String {
    format!("{nth:08x}-1111-4222-8333-444455556666")
}
/// Writes a file that is so many days old.
pub(crate) fn put(path: &Path, text: &str, days: u64) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
    let at = std::time::SystemTime::now() - Duration::from_secs(days * DAY + 60);
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(at).unwrap()
}
/// Every file below a folder with its bytes.
pub(crate) fn all(dir: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut found = std::collections::BTreeMap::new();
    let mut open = vec![dir.to_owned()];
    while let Some(folder) = open.pop() {
        for item in fs::read_dir(folder).unwrap().flatten() {
            match item.file_type().unwrap().is_dir() {
                true => open.push(item.path()),
                false => {
                    let name = item.path().strip_prefix(dir).unwrap().to_owned();
                    let name = name.to_string_lossy().replace('\\', "/");
                    found.insert(name, fs::read(item.path()).unwrap_or_default());
                }
            }
        }
    }
    found
}
