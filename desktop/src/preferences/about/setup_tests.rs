use super::*;

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let name = format!("hmux-setup-{}", random_code().unwrap());
        Self(std::env::temp_dir().join(name))
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn kept(at: &Folder, version: u64) -> Setup {
    let bytes = b"MZ setup";
    keep_in(&at.0, Version::sample(version), bytes, sha256(bytes)).unwrap()
}

#[test]
fn it_lies_alone_in_a_new_folder_under_its_own_name() {
    let at = Folder::new();
    let (one, two) = (kept(&at, 99), kept(&at, 99));
    assert_ne!(one.path.parent(), two.path.parent());
    for setup in [&one, &two] {
        let name = setup.path.file_name().unwrap();
        assert_eq!(name, "Huddlemux-Setup-99.0.0-x64.exe");
        let beside = fs::read_dir(setup.path.parent().unwrap()).unwrap().count();
        assert_eq!(beside, 1);
        assert!(setup.hold().is_ok());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&at.0).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "nobody else looks into it");
    }
}
#[test]
fn a_file_that_was_changed_after_the_check_is_thrown_away() {
    let at = Folder::new();
    for change in [
        |path: &Path| fs::write(path, b"MZ other").unwrap(),
        |path: &Path| fs::write(path, b"MZ setup and more").unwrap(),
        |path: &Path| fs::remove_file(path).unwrap(),
        |path: &Path| fs::write(path.with_file_name("version.dll"), b"MZ").unwrap(),
    ] {
        let setup = kept(&at, 99);
        change(&setup.path);
        assert_eq!(setup.start().unwrap_err(), CHANGED);
        assert!(!setup.path.parent().unwrap().exists());
    }
}
#[test]
fn an_older_or_equal_version_is_never_started() {
    let at = Folder::new();
    let setup = kept(&at, 0);
    assert_eq!(setup.start().unwrap_err(), "Bu sürüm zaten kurulu.");
}
#[test]
#[cfg(windows)]
fn nobody_writes_to_it_while_it_is_held() {
    let at = Folder::new();
    let setup = kept(&at, 99);
    let held = setup.hold().unwrap();
    assert!(fs::write(&setup.path, b"MZ other").is_err());
    assert!(fs::remove_file(&setup.path).is_err());
    assert!(fs::rename(&setup.path, at.0.join("other.exe")).is_err());
    drop(held);
    assert!(fs::write(&setup.path, b"MZ other").is_ok());
}
#[test]
fn what_an_update_left_goes_later() {
    let at = Folder::new();
    let setup = kept(&at, 99);
    sweep_in(&at.0, OLD);
    assert!(
        setup.path.exists(),
        "another window may be about to start it"
    );
    let waiting = setup.clone();
    drop(setup);
    sweep_in(&at.0, Duration::ZERO);
    assert!(
        waiting.hold().is_ok(),
        "another window still offers the update"
    );
    drop(waiting);
    sweep_in(&at.0, Duration::ZERO);
    assert!(!at.0.exists());
}
#[test]
fn sweeping_old_updates_leaves_other_folders_and_their_files_alone() {
    let at = Folder::new();
    let setup = kept(&at, 99);
    let old = setup.path.clone();
    drop(setup);
    let legacy = kept(&at, 98).path.clone();
    fs::remove_file(legacy.parent().unwrap().with_extension("lock")).unwrap();
    let beside = legacy.with_file_name("notes.txt");
    fs::write(&beside, "other").unwrap();
    let other = at.0.join("backup.2026");
    fs::create_dir(&other).unwrap();
    let note = other.join("notes.txt");
    fs::write(&note, "keep").unwrap();
    let lock = at.0.join("backup.lock");
    fs::write(&lock, "separate").unwrap();
    sweep_in(&at.0, Duration::ZERO);
    assert!(!old.exists());
    assert!(!legacy.exists());
    assert_eq!(fs::read_to_string(beside).as_deref().ok(), Some("other"));
    assert_eq!(fs::read_to_string(note).as_deref().ok(), Some("keep"));
    assert_eq!(fs::read_to_string(lock).as_deref().ok(), Some("separate"));
}
#[test]
fn tests_leave_the_data_of_the_user_alone() {
    assert!(folder().unwrap().starts_with(std::env::temp_dir()));
}
