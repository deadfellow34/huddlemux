use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

struct Place(PathBuf);
impl Place {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().canonicalize().unwrap();
        let dir = dir.join(format!("ortak-named-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self, name: &str) -> String {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "x").unwrap();
        path.to_str().unwrap().to_owned()
    }
    /// A log in which these texts stand, one after the other.
    fn log(&self, name: &str, texts: &[String]) -> PathBuf {
        let rows = texts.iter().map(|text| {
            let text = quote(text);
            format!(r#"{{"type":"assistant","message":{{"content":[{{"text":{text}}}]}}}}"#) + "\n"
        });
        let log = self.0.join(name);
        fs::create_dir_all(log.parent().unwrap()).unwrap();
        fs::write(&log, rows.collect::<String>()).unwrap();
        log
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_end_of_a_path_leads_to_the_file_that_was_named_last() {
    let p = Place::new();
    let old = p.file("eski/rapor.md");
    let new = p.file("yeni klasör/rapor.md");
    let log = p.log(
        "a.jsonl",
        &[
            format!("Önce `{old}` vardı."),
            format!("cat > '{new}' <<EOF\nmetin"),
            format!("{}/silindi/rapor.md", p.0.display()),
            format!("{new}.bak ve {new}x"),
        ],
    );
    let found = |end: &str| find(&log, end).map(|p| p.to_str().unwrap().to_owned());
    assert_eq!(found("rapor.md"), Some(new.clone()), "it is there");
    assert_eq!(found("eski/rapor.md"), Some(old.clone()));
    assert_eq!(found("./rapor.md"), Some(new));
    assert_eq!(found("silindi/rapor.md"), None, "nothing is there any more");
    assert_eq!(found("por.md"), None, "that is no whole name");
    assert_eq!(found(""), None);
}

#[test]
fn only_what_was_named_is_known() {
    let p = Place::new();
    let (one, two) = (p.file("a/bir.txt"), p.file("a/iki.txt"));
    let log = p.log("a.jsonl", &[format!("path={one}:12"), "iki.txt".into()]);
    assert!(knows(&log, &one));
    assert!(!knows(&log, &two), "only its name was said");
    assert!(!knows(&log, &format!("{}/a", p.0.display())));
    assert!(!knows(&log, "/"));
    assert!(!knows(&p.0.join("yok.jsonl"), &one));
}

#[test]
fn a_sub_agent_and_codex_name_files_too() {
    let p = Place::new();
    let (one, two) = (p.file("a/bir.txt"), p.file("a/iki.txt"));
    let log = p.log("a.jsonl", &[]);
    p.log("a/subagents/agent-1.jsonl", &[format!("Yazdım: {one}")]);
    assert!(knows(&log, &one));
    let given = quote(&format!(
        r#"{{"cmd":{}}}"#,
        quote(&format!("ls\ncat {two}"))
    ));
    let row = format!(r#"{{"type":"response_item","payload":{{"arguments":{given}}}}}"#);
    let log = p.0.join("b.jsonl");
    fs::write(&log, row + "\n").unwrap();
    assert_eq!(find(&log, "iki.txt"), Some(two.into()));
}

#[test]
fn a_share_and_a_web_page_are_no_file() {
    for path in [
        "//sunucu/pay/a.md",
        r"\\sunucu\pay\a.md",
        r"/\sunucu\a.md",
        "a.md",
        "~ali/a.md",
    ] {
        assert_eq!(whole(path), None, "{path}");
    }
    let mut told = Vec::new();
    let text = "https://ornek.dev/x/a.md ofis:/x/a.md app/[id]/a.md /x/a.md~ //s/a.md \\\\s\\a.md C:\\iş\\a.md (~/a.md) x/a.md";
    paths(text, "a.md", &mut |path| told.push(path.to_owned()));
    // A longer beginning is told as well. No file has such a name.
    told.retain(|path| !path.contains(' '));
    assert_eq!(told, [r"C:\iş\a.md", "~/a.md"]);
}

#[test]
fn a_log_that_was_made_to_be_slow_ends_soon() {
    let p = Place::new();
    let one = p.file("a/bir.txt");
    let odd = "(/a.b".repeat(200_000) + "/bir.txt" + &"(/bir.txt".repeat(100_000);
    let log = p.log("a.jsonl", &[odd, format!("Bak: {one}")]);
    let begun = Instant::now();
    assert!(knows(&log, &one));
    // A line without an end is not taken into memory.
    let endless = File::create(p.0.join("b.jsonl")).unwrap();
    endless.set_len(3 << 30).unwrap();
    assert!(!knows(&p.0.join("b.jsonl"), &one));
    assert!(begun.elapsed() < PATIENCE * 3, "{:?}", begun.elapsed());
}

/// How long a real log takes: ORTAK_LOG=… ORTAK_NAME=… cargo test --release named -- --ignored
#[test]
#[ignore = "reads a log of the user"]
fn measure() {
    let var = |name| std::env::var(name).unwrap();
    let begun = std::time::Instant::now();
    let found = find(Path::new(&var("ORTAK_LOG")), &var("ORTAK_NAME"));
    println!("{found:?} {:?}", begun.elapsed());
}
