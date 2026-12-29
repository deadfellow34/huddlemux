use super::*;
use crate::json;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
};

struct Place(PathBuf, Tree, fetch::Loans);
impl Place {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let dir = dir.join(format!("ortak-tree-{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("proje")).unwrap();
        Self(dir, Tree::default(), fetch::Loans::default())
    }
    fn write(&self, name: &str, text: &[u8]) {
        let path = self.0.join("proje").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap()
    }
    fn ask(&mut self, request: &str) -> Result<String, String> {
        let v = json::parse(request.as_bytes()).unwrap();
        self.1.at_once(&v, &self.0.join("proje"), &mut self.2)
    }
    fn list(&mut self, known: &str) -> String {
        self.ask(&format!(r#"{{"action":"list","known":"{known}"}}"#))
            .unwrap()
    }
    fn read(&mut self, name: &str, known: &str) -> Result<String, String> {
        let (name, known) = (quote(name), quote(known));
        self.ask(&format!(
            r#"{{"action":"read","name":{name},"known":{known},"most":2097152}}"#
        ))
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn word(told: &str, key: &str) -> String {
    json::parse(told.as_bytes()).unwrap()[key].text().to_owned()
}

#[test]
fn a_window_gets_the_list_once_and_then_only_the_changes() {
    let mut p = Place::new();
    for n in 0..30 {
        p.write(&format!("src/dosya-{n:02}.rs"), b"x")
    }
    let all = p.list("");
    let paths = pack::unpack(&word(&all, "all")).unwrap();
    assert_eq!((paths.len(), &*paths[0]), (31, "src/"));
    let stamp = word(&all, "stamp");
    assert!(p.list(&stamp).contains(r#""same":true"#));
    p.write("yeni.txt", b"x");
    fs::remove_file(p.0.join("proje/src/dosya-00.rs")).unwrap();
    let some = p.list(&stamp);
    assert_eq!(word(&some, "came"), "0 yeni.txt");
    assert_eq!(word(&some, "went"), "0 src/dosya-00.rs");
    // Another connection knows nothing of the list that the window has.
    p.1 = Tree::default();
    assert!(p.list(&stamp).contains(r#""all":"#));
}
#[test]
fn a_file_comes_once_and_a_long_one_in_pieces() {
    let mut p = Place::new();
    p.write("src/a.rs", "fn a() {} // ğ".as_bytes());
    let told = p.read("src/a.rs", "").unwrap();
    let bytes = super::super::files::decode(&word(&told, "data")).unwrap();
    assert_eq!(bytes, "fn a() {} // ğ".as_bytes());
    let stamp = word(&told, "stamp");
    assert_eq!(p.read("src/a.rs", &stamp).unwrap(), r#"{"same":true}"#);
    p.write("uzun.txt", &vec![b'x'; 300 * 1024]);
    let told = p.read("uzun.txt", "").unwrap();
    assert!(!told.contains("data"));
    let piece = format!(r#"{{"file":"{}","at":0,"most":9}}"#, word(&told, "file"));
    let v = json::parse(piece.as_bytes()).unwrap();
    let piece = p.2.request(&v, &p.0, &|| None).unwrap();
    assert_eq!(
        super::super::files::decode(&word(&piece, "data")).unwrap(),
        b"xxxxxxxxx"
    );
    // Too long to be shown, so nothing of it comes.
    p.write("dev.log", &vec![b'x'; 2_097_153]);
    let told = p.read("dev.log", "").unwrap();
    assert!(!told.contains("data") && !told.contains("file") && told.contains("2097153"));
}
#[test]
fn nothing_outside_of_the_project_and_no_keys_are_read() {
    let mut p = Place::new();
    fs::write(p.0.join("gizli.txt"), "gizli").unwrap();
    p.write(".ssh/id_ed25519", b"anahtar");
    p.write(".npmrc", b"token");
    let whole = p.0.join("gizli.txt").display().to_string();
    for name in [
        "../gizli.txt",
        "src/../../gizli.txt",
        &whole,
        "",
        "yok.txt",
        "a\nb",
    ] {
        assert!(p.read(name, "").is_err(), "{name}")
    }
    for name in [".ssh/id_ed25519", ".npmrc"] {
        let why = p.read(name, "").unwrap_err();
        assert!(why.contains("anahtarların"), "{why}")
    }
    assert!(p.read(".ssh", "").is_err());
}
#[cfg(unix)]
#[test]
fn a_link_does_not_lead_out_of_the_project() {
    use std::os::unix::fs::symlink;
    let mut p = Place::new();
    let root = p.0.join("proje");
    fs::write(p.0.join("gizli.txt"), "gizli").unwrap();
    p.write("a.txt", b"a");
    symlink("a.txt", root.join("yakın")).unwrap();
    symlink("..", root.join("dış")).unwrap();
    symlink("../gizli.txt", root.join("uzak")).unwrap();
    symlink("../yok.txt", root.join("kopuk")).unwrap();
    assert!(p.read("yakın", "").is_ok());
    for name in ["dış/gizli.txt", "uzak", "kopuk", "dış"] {
        let why = p.read(name, "").unwrap_err();
        assert!(why.contains("dışına"), "{name}: {why}")
    }
    // What is behind a link to a folder is not in the list either.
    assert!(!p.list("").contains("gizli"));
}
