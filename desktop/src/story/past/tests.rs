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

fn carried(request: &str) -> String {
    let before = [(true, "İlk soru\n@rapor"), (false, "Önceki yanıt")];
    let plan = handoff::Transfer::preview(
        Connection::Codex,
        String::new(),
        None,
        request.len(),
        before.len(),
        |i| before[i],
    );
    format!("{}{request}", plan.prefix)
}

#[test]
fn a_reopened_handoff_keeps_the_turn_and_pictures_on_the_real_question() {
    let dir = tempfile::tempdir().unwrap();
    let image = dir.path().join("eski.png");
    image::RgbImage::new(2, 2).save(&image).unwrap();
    let text = carried("Şimdi\ndevam");
    let row = serde_json::json!({
        "timestamp": "2026-12-20T07:00:00Z", "type": "event_msg",
        "payload": {"type":"user_message", "message":text, "turn_id":"new-1",
                    "local_images":[image, dir.path().join("missing.png")]}
    });
    let log = Log::new(
        "handoff",
        &[
            row.to_string(),
            r#"{"type":"event_msg","payload":{"type":"agent_message","message":"Kısmi"}}"#.into(),
            r#"{"type":"event_msg","payload":{"type":"turn_aborted"}}"#.into(),
        ],
    );
    let chat = Chat::new(Provider::Codex, None).unwrap();
    let (docs, _) = read(&log.0, &chat, None).unwrap();
    let spoken = docs.iter().map(|d| (d.user, d.raw.as_str()));
    assert_eq!(
        spoken.collect::<Vec<_>>(),
        [
            (true, "İlk soru\n@rapor"),
            (false, "Önceki yanıt"),
            (true, "Şimdi\ndevam"),
            (false, "Kısmi")
        ]
    );
    for quote in &docs[..2] {
        assert!(quote.input.is_none() && quote.attempt.is_none());
        assert!(quote.mark.is_none() && quote.at.is_none() && !quote.continued);
        assert!(quote.pictures.is_empty() && quote.unseen == 0);
    }
    let question = &docs[2];
    assert!(question.continued);
    assert_eq!(
        question.at,
        huddlemux_core::time::parse("2026-12-20T07:00:00Z")
    );
    assert_eq!(question.mark.as_ref().unwrap().at.as_deref(), Some("new-1"));
    assert_eq!((question.pictures.len(), question.unseen), (1, 1));
    assert_eq!(question.pictures[0].file.path, image);
    let attempt = docs[3].attempt.as_ref().unwrap();
    assert_eq!(question.input, Some(attempt.input));
    assert_eq!(attempt.status, Phase::Stopped);
}

#[test]
fn a_retry_adds_no_history_and_only_user_messages_are_unpacked() {
    let message = |user, text| Message {
        user,
        text,
        ..Default::default()
    };
    let incomplete = carried("");
    let echoed = carried("Oldu");
    let docs = messages(vec![
        message(true, carried("Devam")),
        message(false, echoed.clone()),
        message(true, carried("Yeniden")),
        message(true, incomplete.clone()),
    ]);
    assert_eq!(docs.len(), 6);
    assert!(docs[2].continued && !docs[4].continued);
    assert_eq!(docs[3].raw, echoed);
    assert_eq!(docs[4].raw, "Yeniden");
    assert_eq!(docs[5].raw, incomplete);
    let mut next = messages(vec![message(true, carried("Next"))]);
    reconcile(&docs, &mut next);
    assert_eq!(next.len(), 1);
    assert!(!next[0].continued && next[0].raw == "Next");
}

#[test]
fn a_chat_that_came_back_shows_the_words_of_the_user_and_the_quotes_over_them() {
    let message = |user, text: &str| Message {
        user,
        text: text.into(),
        ..Default::default()
    };
    let back = carried("Şimdi sen devam et");
    let docs = messages(vec![
        message(true, "a1"),
        message(false, "a1 yanıt"),
        message(true, &back),
        // It was sent again after an error.
        message(true, &back),
        message(false, "a2 yanıt"),
    ]);
    let shown: Vec<_> = docs.iter().map(|d| (d.quote, d.raw.as_str())).collect();
    assert_eq!(
        shown,
        [
            (false, "a1"),
            (false, "a1 yanıt"),
            (true, "İlk soru\n@rapor"),
            (true, "Önceki yanıt"),
            (false, "Şimdi sen devam et"),
            (false, "Şimdi sen devam et"),
            (false, "a2 yanıt"),
        ]
    );
    assert!(docs[4].continued && !docs[5].continued);
}

#[test]
fn acp_replay_can_split_a_handoff_and_its_request_between_chunks() {
    let (mut app, _) = App::new();
    let t = app.tab();
    let text = carried("Şimdi");
    let split = text.find("rapor").unwrap();
    t.replay(true, &text[..split]);
    t.replay(true, &text[split..]);
    t.replay(true, " devam");
    t.replay(false, "Tamam");
    assert_eq!(t.docs.len(), 4);
    assert_eq!(t.docs[0].raw, "İlk soru\n@rapor");
    assert_eq!(t.docs[1].raw, "Önceki yanıt");
    assert!(t.docs[2].continued && t.docs[2].raw == "Şimdi devam");
    assert_eq!(t.docs[3].raw, "Tamam");
}

#[test]
fn an_aborted_codex_turn_keeps_its_partial_answer_and_cannot_retry_missing_pictures() {
    let log = Log::new(
        "stopped",
        &[
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"devam"}}"#.into(),
            r#"{"type":"event_msg","payload":{"type":"agent_message","message":"kısmi"}}"#.into(),
            r#"{"type":"event_msg","payload":{"type":"turn_aborted","reason":"interrupted"}}"#
                .into(),
        ],
    );
    let chat = Chat::new(Provider::Codex, None).unwrap();
    let (docs, _) = read(&log.0, &chat, None).unwrap();
    assert_eq!(docs.len(), 2);
    let (mut app, _) = App::new();
    let t = app.tab();
    t.docs = docs;
    let a = t.docs[1].attempt.as_ref().unwrap();
    assert!(a.status == Phase::Stopped && a.end.is_some());
    assert_eq!(t.docs[1].raw, "kısmi");
    let id = a.id;
    let input = a.input;
    assert!(t.retry(id).is_none());
    t.docs[0].unseen = 1;
    assert!(t.retry(id).is_none());
    let _ = app.update(crate::app::Msg::EditAgain(input));
    assert_eq!(app.current().draft.text().trim(), "devam");
    assert!(!app.current().busy);
}

#[test]
fn a_turn_of_claude_that_was_stopped_is_shown_as_stopped() {
    let stop = "[Request interrupted by user]";
    let at = "07:00:05";
    let log = Log::new(
        "stopped",
        &[
            asks("07:00:00", "Testleri çalıştır"),
            says("07:00:03", "Başlıyorum."),
            asks(at, stop),
            asks("07:01:00", "Vazgeçtim"),
        ],
    );
    let (docs, _) = log.read(None);
    let said: Vec<_> = docs.iter().map(|d| (d.user, d.raw.as_str())).collect();
    let all = [
        (true, "Testleri çalıştır"),
        (false, "Başlıyorum."),
        (true, "Vazgeçtim"),
    ];
    assert_eq!(said, all);
    assert_eq!(docs[1].attempt.as_ref().unwrap().status, Phase::Stopped);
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
