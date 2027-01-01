use super::*;
use crate::{
    app::Popup,
    testing::{WINDOW, Window, run},
    turn::Attempt,
};
use huddlemux_core::{connection::Connection, stream::Tool};
use std::{
    fs,
    sync::atomic::{AtomicU32, Ordering::Relaxed},
};

/// 20 December 2026, 10:40 in Turkey.
const MORNING: i64 = 1_797_752_400;
const DAY: i64 = 86_400;

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let count = NEXT.fetch_add(1, Relaxed);
        let name = format!("ortak-export-{}-{count}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir_all(&dir).unwrap();
        Self(dir.canonicalize().unwrap())
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn said(user: bool, text: &str, at: i64) -> Doc {
    Doc::from_message(Message {
        user,
        text: text.into(),
        at: Some(at),
        ..Default::default()
    })
}
fn turn(status: Phase) -> Option<Box<Attempt>> {
    let model = String::new();
    let mut a = Attempt::queued(1, 1, Connection::Claude, model, None, None);
    a.status = status;
    Some(Box::new(a))
}
fn app(docs: Vec<Doc>) -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    let t = a.tab();
    t.chat = Chat::at(Connection::Claude, "/gizli-yol/kargo-takip".into(), None).unwrap();
    t.title = "Önbellek ekle".into();
    t.state.model = "claude-opus-5-6".into();
    docs.into_iter().for_each(|d| t.add_doc(d));
    a
}

#[test]
fn a_chat_reads_like_a_chat_in_its_file() {
    let _clock = time::pin(|_| time::ISTANBUL);
    let mut a = app(vec![
        said(true, "Önbellek nasıl eklenir?", MORNING),
        said(false, "Önce dosyalara bakıyorum.", MORNING + 20),
        said(false, "Şöyle:\n\n- `src/onbellek.rs`\n", MORNING + 60),
        said(true, "Teşekkürler", MORNING + DAY),
    ]);
    a.tab().docs[3].unseen = 2;
    let expected = "\
# Önbellek ekle

- Proje: kargo-takip
- Asistan: Claude, Opus 5.6
- Tarih: 20 Aralık 2026 – 21 Aralık 2026

---

**Sen**, 20 Aralık 2026 10:40

Önbellek nasıl eklenir?

**Claude**, 10:40

Önce dosyalara bakıyorum.

Şöyle:

- `src/onbellek.rs`

---

**Sen**, 21 Aralık 2026 10:40

_2 görsel eklendi._

Teşekkürler
";
    assert_eq!(a.to_file().text().unwrap(), expected);
}

#[test]
fn the_work_behind_an_answer_stays_here() {
    let mut answer = said(false, "Hazır.", MORNING + 60);
    answer.attempt = turn(Phase::Complete);
    let work = answer.attempt.as_mut().unwrap();
    work.summary = "GIZLI düşünce".into();
    work.step(&Tool {
        id: "1".into(),
        kind: "Bash".into(),
        detail: "GIZLI komut".into(),
        input: "GIZLI girdi".into(),
        output: "GIZLI çıktı".into(),
        status: "completed".into(),
        ..Default::default()
    });
    answer.propose("# Plan\n\n1. Dosyayı yaz.");
    let text = app(vec![said(true, "Başla", MORNING), answer])
        .to_file()
        .text();
    let text = text.unwrap();
    assert!(
        !text.contains("GIZLI") && !text.contains("gizli-yol"),
        "{text}"
    );
    assert!(
        text.contains("Hazır.\n\n# Plan\n\n1. Dosyayı yaz.\n"),
        "{text}"
    );
}

#[test]
fn an_answer_that_is_not_whole_says_so() {
    for (status, note) in [
        (Phase::Complete, None),
        (Phase::Stopped, Some("Yanıt durduruldu.")),
        (Phase::Failed, Some("Yanıt tamamlanamadı.")),
        (Phase::Interrupted, Some("Yanıt tamamlanamadı.")),
        (Phase::Running, Some("Dosya kaydedilirken yanıt sürüyordu.")),
    ] {
        let mut answer = said(false, "Şu ana kadar", MORNING + 60);
        answer.attempt = turn(status);
        let a = app(vec![said(true, "Başla", MORNING), answer]);
        let end = note.map_or(String::new(), |note| format!("\n_{note}_\n"));
        let text = a.to_file().text().unwrap();
        assert!(text.ends_with(&format!("Şu ana kadar\n{end}")), "{text}");
    }
}

#[test]
fn a_message_does_not_take_in_the_next_one() {
    for (text, end) in [
        ("düz", ""),
        ("```rust\nfn a() {}\n```", ""),
        ("```rust\nfn a() {}", "\n```"),
        ("````\n```\niç\n```", "\n````"),
        ("~~~\n```\n~~~", ""),
        // Code within a line, and code of a list, open no block.
        ("```bir``` iki", ""),
        ("- a\n\n    ```\n    b", ""),
        // What follows the signs makes it a line of the block.
        ("```\na\n``` b", "\n```"),
    ] {
        assert_eq!(closed(text), format!("{text}{end}"), "{text}");
    }
}

/// The window reads a long log piece by piece. The file holds all of it.
#[test]
fn messages_that_were_not_loaded_come_from_the_log() {
    const COUNT: usize = 70;
    let place = Folder::new();
    let log = place.0.join("kayit.jsonl");
    let long = "x".repeat(40 * 1024);
    let lines: Vec<_> = (0..COUNT)
        .map(|i| {
            let kind = if i % 2 == 0 { "user" } else { "agent" };
            format!(
                r#"{{"timestamp":"2026-12-20T07:{:02}:00.000Z","type":"event_msg","payload":{{"type":"{kind}_message","message":"no-{i}- {long}"}}}}"#,
                i % 60
            )
        })
        .collect();
    fs::write(&log, lines.join("\n") + "\n").unwrap();
    let mut a = app(Vec::new());
    let t = a.tab();
    t.chat = Chat::at(Connection::Codex, place.0.clone(), None).unwrap();
    t.chat.source = Some(log.clone());
    let task = App::load_history(a.tab(), true);
    run(&mut a, task, |m| matches!(m, Msg::Loaded(..)));
    let shown = a.current().docs.len();
    assert!(
        a.current().end.is_some() && (1..COUNT).contains(&shown),
        "{shown}"
    );
    let file = place.0.join("sohbet.md");
    let kept = a.to_file().write(file.clone()).unwrap();
    assert_eq!((&kept.path, kept.cut), (&file, false));
    let text = fs::read_to_string(&file).unwrap();
    let places: Vec<_> = (0..COUNT)
        .map(|i| {
            let word = format!("no-{i}- ");
            assert_eq!(text.matches(&word).count(), 1, "{word}");
            text.find(&word).unwrap()
        })
        .collect();
    assert!(places.is_sorted());
    // The log is gone: nothing is written, and no half of a file is left.
    fs::remove_file(&log).unwrap();
    fs::remove_file(&file).unwrap();
    assert!(a.to_file().write(file.clone()).is_err() && !file.exists());
}

#[test]
fn exporting_after_search_includes_skipped_pages_in_place() {
    let place = Folder::new();
    let path = place.0.join("log.jsonl");
    let row = r#"{"timestamp":"2026-12-20T07:00:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"middle message"}}"#;
    fs::write(&path, row).unwrap();
    let mut a = app(vec![
        said(true, "first message", MORNING),
        said(true, "last message", MORNING),
    ]);
    let t = a.tab();
    t.chat = Chat::at(Connection::Codex, place.0.clone(), None).unwrap();
    t.chat.source = Some(path);
    t.skipped_pages
        .insert(t.docs[1].key, vec![row.len() as u64]);
    let all = a.to_file().all().unwrap();
    assert_eq!(
        all.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
        ["first message", "middle message", "last message"]
    );
}

#[test]
fn exporting_a_handoff_credits_each_assistant() {
    let mut former = said(false, "Codex reply", MORNING);
    former.attempt = turn(Phase::Complete);
    former.attempt.as_mut().unwrap().connection = Connection::Codex;
    let text = app(vec![former, said(false, "Claude reply", MORNING)])
        .to_file()
        .text()
        .unwrap();
    assert!(text.contains("**Codex**"), "{text}");
    assert!(text.contains("**Claude**"), "{text}");
}

#[test]
fn a_chat_of_another_computer_tells_that_its_beginning_is_missing() {
    let mut a = app(Vec::new());
    a.far("Ofis", "/srv/kargo-takip".into());
    a.tab().add_doc(said(true, "Uzaktan", MORNING));
    assert!(!a.to_file().text().unwrap().contains("yüklenmediği"));
    a.tab().end = Some(4096);
    let sheet = a.to_file();
    assert!(sheet.cut && sheet.older.is_none());
    let text = sheet.text().unwrap();
    assert!(text.contains("_Daha eski mesajlar yüklenmediği için bu dosyada yok._"));
}

#[test]
fn the_menu_of_a_chat_offers_it_and_the_window_tells_how_it_went() {
    let mut a = app(vec![said(true, "Başla", MORNING)]);
    let mut w = Window::new();
    let _ = a.update(Msg::Popup(Some(Popup::Chat)));
    let msgs = w.clicked(&a, TITLE);
    assert!(matches!(msgs[..], [Msg::Export(Act::Save)]), "{msgs:?}");
    let _ = a.update(Act::Save.into());
    assert!(a.popup.is_none());
    for (cut, words) in [
        (false, "Sohbet kaydedildi: önbellek.md"),
        (true, "Sohbetin yüklenen bölümü kaydedildi: önbellek.md"),
    ] {
        let path = PathBuf::from("/masa/önbellek.md");
        let _ = a.update(Act::Saved(Some(Ok(Kept { path, cut }))).into());
        assert!(w.texts(&a).contains(&words.to_owned()), "{:?}", w.texts(&a));
        let msgs = w.clicked(&a, "Klasörü göster");
        let shows = |m: &Msg| match m {
            Msg::Act(act::Act::Folder(dir)) => dir == Path::new("/masa"),
            _ => false,
        };
        assert!(msgs.iter().any(shows), "{msgs:?}");
    }
    let _ = a.update(Act::Saved(Some(Err("yer yok".into()))).into());
    assert!(
        w.texts(&a)
            .contains(&"Sohbet kaydedilemedi: yer yok".to_owned())
    );
}

#[test]
fn a_file_is_called_like_its_chat() {
    for (title, name) in [
        ("Önbellek ekle", "önbellek-ekle.md"),
        ("../../etc: \"şifre\"", "etc-şifre.md"),
        ("…", "sohbet.md"),
    ] {
        assert_eq!(file_name(title, "sohbet"), name);
    }
}

#[cfg(unix)]
#[test]
fn audit_export_when_storage_runs_out() {
    if std::env::var_os("HMUX_AUDIT_FILE_LIMIT").is_none() {
        // Limit the child alone. The harness writes its report to a pipe.
        let child = std::process::Command::new("/bin/sh")
            .args(["-c", r#"trap '' XFSZ && ulimit -f 2 && exec "$1" --exact export::tests::audit_export_when_storage_runs_out"#, "export-test"])
            .arg(std::env::current_exe().unwrap())
            .env("HMUX_AUDIT_FILE_LIMIT","1")
            .output().unwrap();
        assert!(
            child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "{child:?}"
        );
        return;
    }
    let folder = Folder::new();
    let file = folder.0.join("existing.md");
    fs::write(&file, "earlier text").unwrap();
    let a = app(vec![said(true, &"a".repeat(8192), MORNING)]);
    assert!(a.to_file().write(file.clone()).is_err());
    let left = fs::read(file).unwrap();
    assert!(
        left == b"earlier text",
        "old bytes=12; remaining bytes={}",
        left.len()
    );
}
