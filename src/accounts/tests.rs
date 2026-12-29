use super::*;
use std::cell::RefCell;
mod changes;
mod leaves;
mod places;
mod starts;
mod takes;

thread_local! {
    /// The accounts of this test.
    pub static SHELF: RefCell<Option<Shelf>> = const { RefCell::new(None) };
    /// What stands in for the assistant when it signs in or out.
    pub static PROGRAM: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Folders of a test, away from those of the user.
pub(crate) struct Place {
    pub dir: PathBuf,
    pub shelf: Shelf,
}
impl Place {
    /// `Shelf::here` finds these for the rest of the test.
    pub fn new(name: &str) -> Self {
        let nth = cache::hash((name, std::time::SystemTime::now()));
        let dir = env::temp_dir().join(format!("huddlemux-accounts-{name}-{nth:x}"));
        fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let shelf = Shelf {
            own: dir.join("own"),
            claude: Some(dir.join("claude")),
            codex: Some(dir.join("codex")),
        };
        for made in [&shelf.own, &dir.join("claude"), &dir.join("codex")] {
            system::private(made).unwrap()
        }
        SHELF.with(|own| *own.borrow_mut() = Some(shelf.clone()));
        Self { dir, shelf }
    }
    /// A program that writes down with which words it was called, and in which folder.
    #[cfg(unix)]
    pub fn stand_in(&self, ends: u8) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let (path, told) = (self.dir.join("yerine"), self.dir.join("told"));
        let line = "echo \"$*|$CLAUDE_CONFIG_DIR|$CODEX_HOME\"";
        let text = format!("#!/bin/sh\n{line} >> '{}'\nexit {ends}\n", told.display());
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
        PROGRAM.with(|own| *own.borrow_mut() = Some(path));
        told
    }
    pub fn add(&self, p: Provider, name: &str) -> Account {
        self.shelf.add(p, name).unwrap().id
    }
    pub fn home(&self, p: Provider, id: Account) -> PathBuf {
        self.shelf.home(p, id).unwrap()
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        SHELF.with(|own| *own.borrow_mut() = None);
        PROGRAM.with(|own| *own.borrow_mut() = None);
        let _ = fs::remove_dir_all(&self.dir);
    }
}
