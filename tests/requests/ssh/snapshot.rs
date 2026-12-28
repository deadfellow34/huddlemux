//! The snapshot before a message. In a large project it takes minutes, and only the message that
//! it was taken for waits for it.
use super::beside::{ASKED, BEGUN, play, repository, text, until};
use super::*;

const HELLO: &str = r#","features":["asks","own-turns-v1"]"#;
const CAPTURE: &str = r#","action":"capture","label":"Sepet","background":true"#;

/// A project in which Git needs as long for a snapshot as there is no file `go`.
fn large(f: &Fixture) {
    let dir = f.0.join("proje");
    let git = repository(&dir);
    let filter = f.0.join("bin/slow-filter");
    let wait = r#"case "$GIT_INDEX_FILE" in *checkpoints*) n=0; while [ ! -e ../go ]; do sleep 0.1; n=$((n+1)); [ $n = 150 ] && exit 1; done;; esac; cat"#;
    fs::write(&filter, format!("#!/bin/sh\n{wait}\n")).unwrap();
    fs::set_permissions(&filter, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    git(&["config", "filter.slow.clean", filter.to_str().unwrap()]);
    fs::write(dir.join(".gitattributes"), "*.big filter=slow\n").unwrap();
    fs::write(dir.join("video.big"), "ham").unwrap();
}
impl Client {
    fn captures(&mut self) -> String {
        self.call("checkpoint", CAPTURE, |v| {
            ok(v);
            let key = v["data"]["check"].text();
            assert!(!key.is_empty(), "{}", v.encode());
            format!(r#","check":"{key}""#)
        })
    }
    /// The answer as far as it is there, and whether it still runs.
    fn answer_so_far(&mut self) -> (String, bool) {
        self.poll(|v| {
            let reply = &v["reply"];
            (reply["delta"].text().to_owned(), reply["active"].yes())
        })
    }
}

#[test]
fn only_the_message_waits_for_the_snapshot_that_was_asked_for_before_it() {
    let id = format!(r#","persistent":true,"delivery_id":"{:032x}""#, 1);
    for more in ["", &id] {
        let f = play(&[&[BEGUN, &text("Başladı"), ASKED]]);
        large(&f);
        let mut c = Client::open(&f, HELLO);
        let check = c.captures();
        c.ask("claude", more);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            // Nothing of the answer may get into the snapshot.
            assert_eq!(c.answer_so_far(), (String::new(), true), "{more}");
            c.call("verify_poll", &check, |v| {
                assert!(v["data"]["pending"].yes(), "{}", v.encode())
            });
            thread::sleep(Duration::from_millis(100))
        }
        fs::write(f.0.join("go"), "").unwrap();
        let start = Instant::now();
        while c.answer_so_far() != ("Başladı".into(), false) {
            assert!(start.elapsed() < LIMIT, "{more}");
            thread::sleep(Duration::from_millis(20))
        }
        c.call("verify_poll", &check, |v| {
            assert!(v.encode().contains("Sepet"), "{}", v.encode())
        });
    }
}

#[test]
fn a_message_that_waits_for_its_snapshot_can_be_stopped() {
    let f = play(&[&[BEGUN, &text("Başladı"), &until("never"), ASKED]]);
    large(&f);
    let mut c = Client::open(&f, HELLO);
    let check = c.captures();
    c.ask("claude", "");
    c.call("cancel", r#","revision":1"#, ok);
    let start = Instant::now();
    while c.answer_so_far().1 {
        assert!(start.elapsed() < Duration::from_secs(5));
        thread::sleep(Duration::from_millis(20))
    }
    assert_eq!(c.answer_so_far().0, "", "it did not go out");
    c.call("verify_poll", &check, |v| {
        assert!(v["data"]["pending"].yes())
    });
    fs::write(f.0.join("go"), "").unwrap();
}

#[test]
fn a_restore_during_a_snapshot_is_refused_at_once_and_holds_up_no_chat() {
    let f = play(&[]);
    large(&f);
    let go = f.0.join("go");
    let note = f.0.join("proje/not.txt");
    fs::write(&go, "").unwrap();
    fs::write(&note, "eski").unwrap();
    let mut c = Client::open(&f, HELLO);
    let taken = |c: &mut Client, check: &str| {
        let start = Instant::now();
        loop {
            let id = c.call("verify_poll", check, |v| {
                ok(v);
                let first = v["data"]["items"].items().first();
                first.map(|cp| cp["id"].text().to_owned())
            });
            if let Some(id) = id {
                return id;
            }
            assert!(start.elapsed() < LIMIT);
            thread::sleep(Duration::from_millis(20))
        }
    };
    let check = c.captures();
    let id = taken(&mut c, &check);
    fs::remove_file(&go).unwrap();
    fs::write(&note, "yeni").unwrap();
    let check = c.captures();
    let restore = format!(r#","action":"restore","item_id":"{id}""#);
    let start = Instant::now();
    let why = |v: &Value<'_>| v["error"].text().to_owned();
    let refused = c.call("checkpoint", &restore, why);
    assert!(start.elapsed() < Duration::from_secs(5), "all chats wait");
    assert_eq!(refused, huddlemux_core::checkpoint::COMING);
    fs::write(&go, "").unwrap();
    taken(&mut c, &check);
    assert_eq!(c.call("checkpoint", &restore, why), "");
    assert_eq!(fs::read_to_string(&note).unwrap(), "eski");
}
