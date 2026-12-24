use super::*;
use crate::json;
use std::{
    fs,
    sync::atomic::{AtomicU32, Ordering},
};

struct Place(PathBuf);
impl Place {
    /// A project, and a folder beside it.
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let dir = dir.join(format!("ortak-fetch-{}-{n}", std::process::id()));
        fs::create_dir_all(dir.join("proje")).unwrap();
        Self(dir)
    }
    fn root(&self) -> PathBuf {
        self.0.join("proje")
    }
    fn write(&self, name: &str, text: &[u8]) -> String {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    }
    fn log(&self, words: &str) -> PathBuf {
        let row = format!(r#"{{"text":{}}}"#, quote(words));
        self.write("sohbet.jsonl", (row + "\n").as_bytes()).into()
    }
    fn ask(&self, loans: &mut Loans, request: &str) -> Result<String, String> {
        let log = self.0.join("sohbet.jsonl");
        let log = || Some(log.clone()).filter(|log| log.exists());
        loans.request(
            &json::parse(request.as_bytes()).unwrap(),
            &self.root(),
            &log,
        )
    }
    fn begin(&self, loans: &mut Loans, name: &str) -> Result<(String, String, u64), String> {
        let told = self.ask(loans, &format!(r#"{{"name":{}}}"#, quote(name)))?;
        let v = json::parse(told.as_bytes()).unwrap();
        let (id, path) = (v["file"].text().into(), v["path"].text().into());
        Ok((id, path, v["size"].number().unwrap()))
    }
    fn path(&self, name: &str) -> Result<String, String> {
        self.begin(&mut Loans::default(), name).map(|told| told.1)
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_file_comes_in_pieces() {
    let p = Place::new();
    p.write("proje/a.txt", b"on harf...");
    let mut loans = Loans::default();
    let (id, _, size) = p.begin(&mut loans, "a.txt").unwrap();
    assert_eq!(size, 10);
    let mut piece = |at: u64, most: usize| {
        let ask = format!(r#"{{"file":"{id}","at":{at},"most":{most}}}"#);
        p.ask(&mut loans, &ask)
    };
    assert_eq!(
        piece(0, 6).unwrap(),
        format!(r#"{{"data":"{}"}}"#, files::encode(b"on har"))
    );
    assert_eq!(
        piece(6, 6).unwrap(),
        format!(r#"{{"data":"{}"}}"#, files::encode(b"f..."))
    );
    assert!(piece(10, 6).is_err(), "it has ended");
    assert!(loans.0.is_empty());
}

#[test]
fn a_wrong_or_broken_piece_ends_it() {
    let p = Place::new();
    let path = p.write("proje/a.txt", b"on harf...");
    for (at, most) in [(3, 4), (0, 0), (0, files::PIECE + 1)] {
        let mut loans = Loans::default();
        let (id, ..) = p.begin(&mut loans, "a.txt").unwrap();
        let ask = format!(r#"{{"file":"{id}","at":{at},"most":{most}}}"#);
        assert!(
            p.ask(&mut loans, &ask).is_err() && loans.0.is_empty(),
            "{at} {most}"
        );
    }
    let mut loans = Loans::default();
    let (id, ..) = p.begin(&mut loans, "a.txt").unwrap();
    fs::write(&path, "kısa").unwrap();
    let ask = format!(r#"{{"file":"{id}","at":0,"most":100}}"#);
    assert_eq!(p.ask(&mut loans, &ask).unwrap_err(), CHANGED);
    // Whoever no longer wants it says so.
    let (id, ..) = p.begin(&mut loans, "a.txt").unwrap();
    p.ask(&mut loans, &format!(r#"{{"file":"{id}","drop":true}}"#))
        .unwrap();
    assert!(loans.0.is_empty());
}

#[test]
fn only_files_of_the_project_and_those_the_chat_named_are_given() {
    let p = Place::new();
    let own = p.write("proje/src/a.rs", b"a");
    let named = p.write("dış/rapor.md", b"r");
    let secret = p.write("dış/gizli.txt", b"g");
    p.log(&format!(
        "Rapor: {named}, gizli.txt de var. {}/yok.md",
        p.0.display()
    ));
    assert_eq!(p.path("src/a.rs"), Ok(own.clone()));
    assert_eq!(
        p.path("a.rs"),
        Ok(own.clone()),
        "the first folders are left out"
    );
    assert_eq!(p.path(&own), Ok(own.clone()));
    assert_eq!(p.path(&named), Ok(named.clone()));
    assert_eq!(p.path("rapor.md"), Ok(named));
    // Nothing is told of any other file, not even whether it is there.
    let nowhere = format!("{}/dış/olmayan.txt", p.0.display());
    for path in [
        &*secret,
        &*nowhere,
        "../dış/gizli.txt",
        "src/../../dış/gizli.txt",
        "~/x.md",
    ] {
        assert_eq!(p.path(path).unwrap_err(), OUT, "{path}");
    }
    assert!(p.path("gizli.txt").unwrap_err().contains("projede yok"));
    let gone = format!("{}/yok.md", p.0.display());
    assert!(p.path(&gone).unwrap_err().contains("bulunamadı"));
    for bad in ["", "a\nb", "//sunucu/a.md"] {
        assert!(p.path(bad).is_err(), "{bad:?}");
    }
    // A link of the project that leads out of it is not followed, and nothing is told of what
    // it leads to.
    let link = |to: &str, name: &str| {
        std::os::unix::fs::symlink(to, p.root().join(name)).unwrap();
    };
    link(&secret, "link.txt");
    link(&nowhere, "kopuk.txt");
    link(&p.0.join("dış").display().to_string(), "klasör");
    link(&own, "iç.rs");
    for name in [
        "link.txt",
        "kopuk.txt",
        "klasör/gizli.txt",
        "klasör/olmayan.txt",
    ] {
        let whole = p.root().join(name).display().to_string();
        assert_eq!(p.path(name).unwrap_err(), LEADS_OUT, "{name}");
        assert_eq!(p.path(&whole).unwrap_err(), LEADS_OUT, "{whole}");
    }
    assert_eq!(p.path("iç.rs"), Ok(own.clone()));
    for name in ["dış/gizli.txt", "dış/olmayan.txt"] {
        let up = format!("{}/../{name}", p.root().display());
        assert_eq!(p.path(&up).unwrap_err(), OUT, "{up}");
    }
    let none = p.root().join("src/olmayan.rs").display().to_string();
    assert!(p.path(&none).unwrap_err().contains("bulunamadı"));
    // Words that the assistant has read can name such a file, too.
    let key = p.write("dış/.ssh/id_deneme", b"k");
    std::os::unix::fs::symlink(&key, p.0.join("dış/not.md")).unwrap();
    let hidden = format!("{}/dış/not.md", p.0.display());
    p.log(&format!("[rapor]({key}) ve {hidden}"));
    for name in [&*key, "id_deneme", &hidden, "not.md"] {
        assert_eq!(p.path(name).unwrap_err(), PRIVATE, "{name}");
    }
    // Nor does a link of the project lead out of it because the chat has named it.
    p.write("proje/alt/oku.md", b"o");
    std::os::unix::fs::symlink(&secret, p.root().join("alt/notlar.txt")).unwrap();
    let whole = p.root().join("alt/notlar.txt").display().to_string();
    p.log(&format!("Bak: {whole}"));
    for name in [&*whole, "alt/notlar.txt", "notlar.txt"] {
        assert_eq!(p.path(name).unwrap_err(), LEADS_OUT, "{name}");
    }
    // Two of one name, and the chat has said which.
    let first = p.write("proje/bir/b.rs", b"1");
    p.write("proje/iki/b.rs", b"2");
    assert!(p.path("b.rs").unwrap_err().contains("birden çok"));
    p.log(&format!("Bak: `{first}`"));
    assert_eq!(p.path("b.rs"), Ok(first));
}

/// The project can be the whole home folder.
#[test]
fn keys_and_passwords_do_not_come_from_the_project_either() {
    let p = Place::new();
    for name in [
        ".ssh/id_deneme",
        ".SSH/config",
        ".aws/credentials",
        ".config/gcloud/adc.json",
        ".codex/auth.json",
        ".claude/.credentials.json",
        ".netrc",
        "web/.npmrc",
    ] {
        let whole = p.write(&format!("proje/{name}"), b"k");
        p.log(&whole);
        for name in [name, &whole, name.rsplit('/').next().unwrap()] {
            assert_eq!(p.path(name).unwrap_err(), PRIVATE, "{name}");
        }
    }
    for name in [
        ".claude/plans/plan.md",
        ".codex/not.md",
        "src/auth.json",
        "ssh/notlar.md",
        "x.ssh/a.md",
    ] {
        let whole = p.write(&format!("proje/{name}"), b"n");
        assert_eq!(p.path(name), Ok(whole), "{name}");
    }
}

#[test]
fn a_folder_a_pipe_and_a_large_file_do_not_come() {
    let p = Place::new();
    p.write("proje/src/a.rs", b"a");
    assert!(p.path("src").unwrap_err().contains("klasör"));
    let made = std::process::Command::new("mkfifo")
        .arg(p.root().join("boru"))
        .status();
    assert!(made.unwrap().success());
    assert!(p.path("boru").unwrap_err().contains("dosya değil"));
    // Nor does it hold up everything when it came to the place of a file just now.
    assert!(opened(&p.root().join("boru")).is_ok());
    let large = File::create(p.root().join("film.mkv")).unwrap();
    large.set_len(LARGEST + 1).unwrap();
    assert!(p.path("film.mkv").unwrap_err().contains("çok büyük"));
    large.set_len(LARGEST).unwrap();
    assert!(p.path("film.mkv").is_ok());
    // One without anything in it is there at once.
    p.write("proje/bos.txt", b"");
    let mut loans = Loans::default();
    assert_eq!(p.begin(&mut loans, "bos.txt").unwrap().2, 0);
    assert!(loans.0.is_empty());
    for _ in 0..OPEN {
        p.begin(&mut loans, "film.mkv").unwrap();
    }
    assert!(p.begin(&mut loans, "film.mkv").is_err());
}
