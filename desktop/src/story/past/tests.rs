use super::*;
use crate::{app::App, story::Kind, turn::Phase};
use huddlemux_core::{json::quote, model::Provider};
use std::path::PathBuf;

struct Log(PathBuf);
impl Drop for Log {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
impl Log {
    fn new(name: &str, rows: &[String]) -> Self {
        let name = format!("ortak-past-{name}-{}.jsonl", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, rows.join("\n") + "\n").unwrap();
        Self(path)
    }
    fn read(&self, end: Option<u64>) -> (Vec<Doc>, Option<u64>) {
        let chat = Chat::new(Provider::Claude, None).unwrap();
        read(&self.0, &chat, end).unwrap()
    }
}
fn asks(at: &str, text: &str) -> String {
    format!(r#"{{"timestamp":"2026-12-20T{at}Z","type":"user","message":{{"content":"{text}"}}}}"#)
}
fn says(at: &str, text: &str) -> String {
    format!(
        r#"{{"timestamp":"2026-12-20T{at}Z","type":"assistant","message":{{"content":[{{"type":"text","text":"{text}"}}]}}}}"#
    )
}
fn runs(at: &str, id: &str, command: &str) -> String {
    format!(
        r#"{{"timestamp":"2026-12-20T{at}Z","type":"assistant","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"Bash","input":{{"command":"{command}"}}}}]}}}}"#
    )
}
fn result(at: &str, id: &str, output: &str) -> String {
    format!(
        r#"{{"timestamp":"2026-12-20T{at}Z","type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","content":"{output}"}}]}}}}"#
    )
}

#[test]
fn a_closed_chat_shows_the_steps_of_its_turns() {
    let log = Log::new(
        "steps",
        &[
            asks("07:00:00", "Testleri çalıştır"),
            says("07:00:05", "Bakıyorum."),
            runs("07:00:06", "t1", "cargo test"),
            result("07:01:06", "t1", "12 passed"),
            says("07:02:00", "Hepsi geçti."),
            asks("08:00:00", "Teşekkürler"),
            says("08:00:02", "Rica ederim."),
        ],
    );
    let (docs, older) = log.read(None);
    assert_eq!((docs.len(), older), (4, None));
    let d = &docs[1];
    assert_eq!(d.raw, "Bakıyorum.\n\nHepsi geçti.");
    let answers = d.pieces.iter().filter(|p| p.kind == Kind::Answer);
    assert_eq!(answers.map(|p| p.after).collect::<Vec<_>>(), [0, 1]);
    let turn = d.attempt.as_ref().unwrap();
    assert_eq!((turn.status, turn.steps.len()), (Phase::Complete, 1));
    let step = &turn.steps[0];
    assert_eq!((&*step.status, &*step.output), ("Tamamlandı", "12 passed"));
    // The times are those of the log, however long ago it was.
    assert_eq!(
        (turn.seconds(), turn.ended),
        (120, turn.started.map(|t| t + 120))
    );
    assert_eq!(
        crate::clock::turn_footer(turn).unwrap().split(" · ").next(),
        Some("2dk sürdü")
    );
    assert!(turn.past() && docs[0].input == Some(turn.id));
    // Of the last turn nothing is known but what was said.
    assert!(docs[3].attempt.is_none() && docs[3].raw == "Rica ederim.");
}

#[test]
fn a_turn_that_is_longer_than_a_page_is_read_as_one() {
    let mut rows = vec![asks("07:00:00", "Eski"), says("07:00:01", "Eski yanıt")];
    rows.push(asks("07:10:00", "Uzun iş"));
    for n in 0..5 {
        rows.push(runs("07:11:00", &format!("t{n}"), "cargo build"));
        rows.push(result(
            "07:11:01",
            &format!("t{n}"),
            &"satır ".repeat(60_000),
        ));
        rows.push(says("07:11:02", &format!("Adım {n} bitti.")))
    }
    let log = Log::new("long", &rows);
    let (docs, older) = log.read(None);
    let texts = docs
        .iter()
        .map(|d| (d.user, d.raw.lines().next().unwrap_or("")));
    let texts: Vec<_> = texts.collect();
    assert_eq!(
        texts[texts.len() - 2..],
        [(true, "Uzun iş"), (false, "Adım 0 bitti.")]
    );
    assert_eq!(
        docs.last().unwrap().attempt.as_ref().unwrap().steps.len(),
        5
    );
    // Nothing is lost and nothing comes twice.
    let mut all = texts.len();
    let mut end = older;
    while let Some(at) = end {
        let (docs, next) = log.read(Some(at));
        all += docs.len();
        end = next
    }
    assert_eq!(all, 4);
}

#[test]
fn the_window_draws_old_turns_folded_and_opens_them() {
    let log = Log::new(
        "window",
        &[
            asks("07:00:00", "Testleri çalıştır"),
            says("07:00:05", "Önce bakıyorum."),
            runs("07:00:06", "t1", "cargo test --locked"),
            result("07:01:06", "t1", "12 passed"),
            says("07:02:00", "Hepsi geçti."),
        ],
    );
    let (mut a, _) = App::new();
    a.tab().chat = Chat::new(Provider::Claude, None).unwrap();
    a.tab().put_before(log.read(None).0);
    let mut w = crate::testing::Window::new();
    let has = |texts: &[String], what: &str| texts.iter().any(|t| t.contains(what));
    let texts = w.texts(&a);
    assert!(has(&texts, "Claude 1 komut çalıştırdı"), "{texts:?}");
    assert_eq!(a.shown_text(1), "Hepsi geçti.");
    assert!(!has(&texts, "cargo test --locked"));
    assert!(!a.current().fresh && !a.current().unread);
    let id = a.current().docs[1].attempt.as_ref().unwrap().id;
    let _ = a.update(crate::app::Msg::Expand(id, true));
    let texts = w.texts(&a);
    assert!(has(&texts, "cargo test --locked"), "{texts:?}");
}

#[test]
fn the_pictures_of_old_messages_stand_over_them_again() {
    let file = std::env::temp_dir().join(format!("ortak-past-{}.png", std::process::id()));
    let picture = image::RgbImage::from_pixel(90, 60, image::Rgb([200, 40, 40]));
    picture.save(&file).unwrap();
    let asks = |text: &str, files: &[&Path]| {
        let files = files.iter().map(|f| quote(f.to_str().unwrap()));
        let files = files.collect::<Vec<_>>().join(",");
        format!(
            r#"{{"type":"event_msg","payload":{{"type":"user_message","message":"{text}","local_images":[{files}]}}}}"#
        )
    };
    let gone = Path::new("/yok/ortak/a.png");
    let log = Log::new(
        "pictures",
        &[asks("Bu ne?", &[&file, gone]), asks("Ya bu?", &[gone])],
    );
    let chat = Chat::new(Provider::Codex, None).unwrap();
    let docs = read(&log.0, &chat, None).unwrap().0;
    let shown = docs.iter().map(|d| (d.pictures.len(), d.unseen));
    assert_eq!(shown.collect::<Vec<_>>(), [(1, 1), (0, 1)]);
    let (mut a, _) = App::new();
    a.tab().put_before(docs);
    let looks = a.current().read_pictures();
    crate::testing::run(&mut a, looks, |_| true);
    assert!(a.current().docs[0].pictures[0].drawn());
    let texts = crate::testing::Window::new().texts(&a);
    let has = |what: &str| texts.iter().any(|t| t == what);
    assert!(has("1 görselin dosyası artık yok") && has("Bir görselle gönderildi"));
    // The same message can go out again with it.
    assert_eq!(a.current().docs[0].message().pictures[0].file.path, file);
    std::fs::remove_file(&file).unwrap();
}

#[test]
fn an_answer_with_steps_tells_where_a_copy_can_end() {
    let named = |row: String, id: &str| row.replacen('{', &format!(r#"{{"uuid":"{id}","#), 1);
    let log = Log::new(
        "marks",
        &[
            named(asks("07:00:00", "Testleri çalıştır"), "q1"),
            named(says("07:00:05", "Bakıyorum."), "a1"),
            named(runs("07:00:06", "t1", "cargo test"), "a2"),
            named(result("07:01:06", "t1", "12 passed"), "r1"),
            named(says("07:02:00", "Hepsi geçti."), "a3"),
            named(asks("08:00:00", "Bir daha"), "q2"),
            named(runs("08:00:06", "t2", "cargo test"), "a4"),
        ],
    );
    let (docs, _) = log.read(None);
    let places = docs.iter().map(|d| d.mark.as_ref()?.at.as_deref());
    // A turn that ended with a step has no answer after which another could begin.
    let places: Vec<_> = places.collect();
    assert_eq!(places, [Some("q1"), Some("a3"), Some("q2"), None]);
}
