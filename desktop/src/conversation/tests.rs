//! Turn grouping and the message list's Heights against the real Tab code.
//! Heights are whole pixels, so the spacer sums compare exactly.
use super::{ACTIONS_H, BACK_NAME};
use crate::{
    app::{App, Doc, History, Msg, Tab},
    clock,
    layout::{GAP, RUN_GAP},
    preferences::Set,
    story::past,
    testing::{WINDOW, Window},
    worker::{Command, Handle, Output, Wire},
};
use huddlemux_core::{
    archive::Archive,
    chat::{Chat, Message},
    model::Provider,
    time,
};
use std::ops::Range;

/// Old turns are whole here, unless a test folds them.
fn app() -> App {
    let (mut a, _) = App::new();
    a.tab().chat.cwd = "/proje".into();
    fold(&mut a, false);
    a
}
fn fold(a: &mut App, on: bool) {
    a.prefs.collapse = on;
    a.tab().fold(on)
}
fn message(user: bool, text: &str, at: Option<&str>) -> Message {
    Message {
        user,
        text: text.into(),
        at: at.map(|s| time::parse(s).unwrap()),
        ..Default::default()
    }
}
fn add(t: &mut Tab, rows: &[(bool, &str)]) {
    for &(user, text) in rows {
        t.add_doc(Doc::new(user, text.into()))
    }
}
fn gaps(t: &Tab) -> Vec<f32> {
    (0..t.docs.len()).map(|i| t.gap(i)).collect()
}
fn ends(t: &Tab) -> Vec<bool> {
    (0..t.docs.len()).map(|i| t.ends_turn(i)).collect()
}
/// Which messages are in raw view, and which have their editor built.
fn raw(a: &App) -> (Vec<bool>, Vec<bool>) {
    let docs = &a.current().docs;
    (
        docs.iter().map(|d| d.raw_view).collect(),
        docs.iter().map(|d| d.selection.is_some()).collect(),
    )
}
/// Heights entries of `range`: the space above each message plus its height.
fn entries(t: &Tab, range: Range<usize>) -> f32 {
    let drawn = range.filter(|&i| !t.hidden(i));
    drawn.map(|i| t.gap(i) + t.docs[i].height).sum()
}
/// The spacers around the drawn window are exactly what lies above and below
/// it, following the end and scrolled up, for several viewports. Returns
/// whether some window had a spacer on both sides.
fn assert_spacers(t: &mut Tab) -> bool {
    let n = t.docs.len();
    let total = entries(t, 0..n);
    let mut both = false;
    for (follow, scroll) in [(true, 0.), (false, (total / 3.).round()), (false, total)] {
        t.follow = follow;
        t.scroll = scroll;
        for viewport in [120., 340., 600.] {
            let (start, end, above, below) = t.visible(viewport);
            assert_eq!(above, entries(t, 0..start), "{follow} {scroll} {viewport}");
            assert_eq!(below, entries(t, end..n), "{follow} {scroll} {viewport}");
            both |= above > 0. && below > 0.;
        }
    }
    t.follow = true;
    t.scroll = 0.;
    both
}
fn page(t: &Tab, rows: Vec<Message>) -> Box<History> {
    Box::new(History {
        homeless: false,
        chat: t.chat.clone(),
        docs: past::Page::new(rows.into_iter().map(Doc::from_message).collect()),
        end: None,
        log: None,
    })
}

#[test]
fn a_chat_can_be_read_after_its_folder_is_gone() {
    let temp = tempfile::tempdir().unwrap();
    let log = temp.path().join("log.jsonl");
    let row = |kind: &str, text: &str| {
        format!(
            r#"{{"type":"{kind}","uuid":"{kind}","timestamp":"2026-12-01T10:00:00Z","message":{{"id":"m","role":"{kind}","content":[{{"type":"text","text":"{text}"}}]}}}}"#
        )
    };
    let rows = [row("user", "Müzik motoru"), row("assistant", "Bitti.")];
    std::fs::write(&log, rows.join("\n") + "\n").unwrap();
    let mut a = app();
    let t = a.tab();
    t.chat = huddlemux_core::chat::Chat::new(Provider::Claude, None).unwrap();
    t.chat.id = Some("saved".into());
    t.chat.source = Some(log);
    t.chat.cwd = temp.path().join("silindi");
    let task = App::load_history(a.tab(), true);
    for msg in crate::testing::answers(task) {
        let _ = a.update(msg);
    }
    let t = a.current();
    let said: Vec<_> = t.docs.iter().map(|d| d.raw.trim()).collect();
    assert_eq!(said, ["Müzik motoru", "Bitti."]);
    assert!(
        t.error.is_empty() && t.notice.contains("silindi"),
        "{}",
        t.notice
    );
}

#[test]
fn an_unanswered_archive_tail_has_a_hint_only_while_idle() {
    let mut a = app();
    let t = a.tab();
    t.chat.id = Some("saved".into());
    t.loading = true;
    t.history_gen = 1;
    let rows = page(t, vec![message(true, "Devam", None)]);
    let loaded = Msg::Loaded(t.id, t.history_gen, Ok(rows));
    let _ = a.update(loaded);
    let mut window = Window::new();
    let mut hint = |a: &App| window.texts(a).iter().any(|s| s == super::NO_REPLY);
    assert!(hint(&a));
    assert_eq!(a.current().docs.len(), 1);
    a.tab().loading = true;
    assert!(!hint(&a));
    a.tab().loading = false;
    a.tab().busy = true;
    assert!(!hint(&a));
    a.tab().busy = false;
    a.tab().followups.queue.add("Sıradaki".into(), 1).unwrap();
    assert!(!hint(&a));
    a.tab().followups = Default::default();
    add(a.tab(), &[(false, "Yanıt")]);
    assert!(!hint(&a));
}

#[test]
fn remote_history_waits_for_the_host_before_reporting_a_missing_reply() {
    let mut a = app();
    let t = a.tab();
    add(t, &[(true, "Devam")]);
    t.ssh = Some(Default::default());
    assert!(!t.missing_reply());
    let s = t.ssh.as_mut().unwrap();
    s.key = 1;
    s.starting = true;
    assert!(!t.missing_reply());
    t.ssh.as_mut().unwrap().starting = false;
    assert!(t.missing_reply());
    t.ssh.as_mut().unwrap().terminal = "terminal".into();
    assert!(!t.missing_reply());
    t.ssh.as_mut().unwrap().terminal.clear();
    t.ssh.as_mut().unwrap().lost = true;
    assert!(!t.missing_reply());
}

#[test]
fn answers_of_one_archive_turn_sit_closer_and_share_one_footer() {
    let mut a = app();
    let t = a.tab();
    add(
        t,
        &[
            (true, "Soru"),
            (false, "Bir"),
            (false, "İki"),
            (false, "Üç"),
            (true, "Yeni soru"),
            (false, "Yanıt"),
        ],
    );
    assert_eq!(gaps(t), [0., GAP, RUN_GAP, RUN_GAP, GAP, GAP]);
    assert_eq!(ends(t), [true, false, false, true, true, true]);
    assert_eq!((t.run(2), t.run(0), t.run(5)), (1..4, 0..1, 5..6));
    // Copy on the last answer takes the whole turn; a question only itself.
    assert_eq!(t.turn_text(3), "Bir\n\nİki\n\nÜç");
    assert_eq!(t.turn_text(4), "Yeni soru");
    assert_spacers(t);
    // "Ham kaynak" switches every answer of the turn, and back. The whole
    // short list is drawn, so every raw answer has its editor.
    let _ = a.update(Msg::Select(3));
    let turn = vec![false, true, true, true, false, false];
    assert_eq!(raw(&a), (turn.clone(), turn));
    let _ = a.update(Msg::Select(3));
    assert_eq!(raw(&a), (vec![false; 6], vec![false; 6]));
}

#[test]
fn raw_view_of_a_long_turn_builds_only_the_drawn_editors() {
    const VIEWPORT: f32 = 600.;
    let mut a = app();
    let id = a.current().id;
    add(a.tab(), &[(true, "Soru")]);
    for _ in 0..400 {
        add(a.tab(), &[(false, "Yanıt satırı\nikinci satır")]);
    }
    let n = a.current().docs.len();
    let _ = a.update(Msg::Viewport(id, VIEWPORT));
    let built = |a: &App| raw(a).1.iter().filter(|&&b| b).count();
    let drawn = |a: &App| {
        let (start, end, _, _) = a.current().visible(VIEWPORT);
        start..end
    };
    // The whole turn is marked, only the drawn answers get an editor.
    let _ = a.update(Msg::Select(n - 1));
    assert_eq!(a.current().run(n - 1), 1..n);
    assert!(raw(&a).0[1..].iter().all(|&r| r) && !raw(&a).0[0]);
    let window = drawn(&a);
    assert!(window.end == n && window.len() < 20, "{window:?}");
    assert_eq!(built(&a), window.len());
    // Answers that come into view on scrolling get theirs before they are
    // drawn; the question stays as it is.
    let _ = a.update(Msg::Scrolled(0., f32::MAX));
    let top = drawn(&a);
    assert_eq!(top.start, 0);
    let (marked, editors) = raw(&a);
    assert!(top.clone().all(|i| editors[i] == marked[i]), "{top:?}");
    assert_eq!(built(&a), window.len() + top.len() - 1);
    // Back to the formatted view: every editor is dropped.
    let _ = a.update(Msg::Select(n - 1));
    assert_eq!(raw(&a), (vec![false; n], vec![false; n]));
}

#[test]
fn copying_a_split_record_gives_it_back_unchanged() {
    // Over 96 KiB of lines in a code block: the archive splits the record
    // at a line end into two messages of one turn.
    let lines: String = (0..4000)
        .map(|i| format!("Satır {i:04}: yedekleme sürüyor.\n"))
        .collect();
    let text = format!("Özet:\n\n```\n{lines}```");
    let log = [
        ("user_message", "Yedeklemeyi özetle."),
        ("agent_message", &text),
    ]
    .map(|(kind, message)| {
        format!(
            r#"{{"type":"event_msg","payload":{{"type":"{kind}","message":"{}"}}}}"#,
            message.replace('\n', "\\n")
        )
    })
    .join("\n");
    let file = std::env::temp_dir().join(format!(
        "ortak-split-{}-{:?}.jsonl",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::write(&file, log).unwrap();
    let chat = Chat::new(Provider::Codex, None).unwrap();
    let (rows, _) = Archive::page(&file, &chat, "", None).unwrap();
    std::fs::remove_file(&file).unwrap();
    let mut a = app();
    let id = a.current().id;
    let t = a.tab();
    t.history_gen = 3;
    t.loading = true;
    let rows = page(t, rows);
    let _ = a.update(Msg::Loaded(id, 3, Ok(rows)));
    let t = a.current();
    assert_eq!(t.docs.len(), 3);
    assert!(t.docs[1].raw.ends_with('\n'));
    assert_eq!(
        (gaps(t), ends(t)),
        (vec![0., GAP, RUN_GAP], vec![true, false, true])
    );
    assert_eq!(t.turn_text(2), text);
    // Separate records still get a blank line between them.
    let mut b = app();
    add(b.tab(), &[(false, "Bir"), (false, "İki")]);
    assert_eq!(b.current().turn_text(1), "Bir\n\nİki");
}

#[test]
fn live_attempts_and_retries_keep_the_full_gap() {
    let mut a = app();
    let t = a.tab();
    add(t, &[(true, "Eski soru"), (false, "Eski yanıt")]);
    t.turn = 1;
    t.begin_attempt("Yeni soru".into(), None);
    t.docs.last_mut().unwrap().append("Yarım yanıt");
    t.attempt().unwrap().finish(true, true, false);
    // A retry adds a second attempt right under the failed one.
    t.turn = 2;
    t.begin_attempt("".into(), Some(1));
    t.docs.last_mut().unwrap().append("Tam yanıt");
    assert_eq!(t.docs.len(), 5);
    assert_eq!(gaps(t), [0., GAP, GAP, GAP, GAP]);
    assert_eq!(ends(t), [true; 5]);
    assert_eq!(t.turn_text(4), "Tam yanıt");
    assert_spacers(t);
}

#[test]
fn older_page_ending_mid_turn_joins_the_newer_page() {
    let mut a = app();
    let id = a.current().id;
    let t = a.tab();
    add(
        t,
        &[
            (false, "Devamı"),
            (true, "Sonraki soru"),
            (false, "Sonraki yanıt"),
        ],
    );
    assert_eq!(t.gap(0), 0.);
    t.history_gen = 7;
    t.loading = true;
    let older = page(
        t,
        vec![message(true, "Soru", None), message(false, "Başı", None)],
    );
    let _ = a.update(Msg::Loaded(id, 7, Ok(older)));
    let t = a.tab();
    assert_eq!(t.docs.len(), 5);
    assert_eq!(gaps(t), [0., GAP, RUN_GAP, GAP, GAP]);
    assert_eq!(ends(t), [true, false, true, true, true]);
    assert_spacers(t);
}

#[test]
fn a_day_heading_starts_a_new_block() {
    let _clock = time::pin(|_| time::ISTANBUL);
    let mut a = app();
    let t = a.tab();
    for m in [
        message(true, "Yedeklemeyi başlat.", Some("2026-12-20T20:58:00Z")),
        message(false, "Başladı.", Some("2026-12-20T20:59:00Z")),
        message(false, "Bitti.", Some("2026-12-20T21:01:30Z")),
        message(false, "Doğrulandı.", Some("2026-12-20T21:02:00Z")),
        message(false, "Zamansız ek.", None),
        message(false, "Son kontrol.", Some("2026-12-20T21:03:00Z")),
        message(true, "Yarın tekrar et.", None),
        message(false, "Tekrarladım.", Some("2026-12-22T07:00:00Z")),
        message(false, "Zamansız son.", None),
        message(false, "Ertesi gün.", Some("2026-12-23T07:00:00Z")),
    ] {
        t.add_doc(Doc::from_message(m))
    }
    // 23:59 and 00:01 at UTC+03: the heading above "Bitti." splits the turn.
    // An undated answer joins. A dated one after it splits, with or without
    // a heading: the rule cannot see past the undated one.
    assert_eq!(
        gaps(t),
        [0., GAP, GAP, RUN_GAP, RUN_GAP, GAP, GAP, GAP, RUN_GAP, GAP]
    );
    assert_eq!(
        ends(t),
        [
            true, true, false, false, true, true, true, false, true, true
        ]
    );
    let now = time::parse("2026-12-21T12:00:00Z").unwrap();
    let n = t.docs.len();
    let headings = clock::day_breaks(&t.docs, 0..n, |_| false, now);
    assert_eq!(
        headings.iter().map(Option::is_some).collect::<Vec<_>>(),
        [
            true, false, true, false, false, false, true, false, false, true
        ]
    );
    for (i, heading) in headings.iter().enumerate() {
        // A heading never sits inside a turn.
        assert!(heading.is_none() || t.gap(i) != RUN_GAP, "{i}");
        // Two answers split without a heading only after an undated one.
        let bare_split =
            i > 0 && heading.is_none() && t.gap(i) == GAP && !t.docs[i - 1].user && !t.docs[i].user;
        assert!(!bare_split || t.docs[i - 1].at.is_none(), "{i}");
    }
    assert_spacers(t);
    // "Saatleri göster" off: no headings, so a day change splits nothing.
    let _ = a.update(Set::Clock(false).into());
    assert!(!a.current().clocks());
    let t = a.tab();
    assert_eq!(
        gaps(t),
        [
            0., GAP, RUN_GAP, RUN_GAP, RUN_GAP, RUN_GAP, GAP, GAP, RUN_GAP, RUN_GAP
        ]
    );
    assert_eq!(
        ends(t),
        [
            true, false, false, false, false, true, true, false, false, true
        ]
    );
    assert_spacers(t);
    let _ = a.update(Set::Clock(true).into());
    assert_eq!(gaps(a.current())[2], GAP);
    assert_spacers(a.tab());
}

#[test]
fn long_mixed_lists_draw_every_window_with_exact_spacers() {
    let mut a = app();
    let id = a.current().id;
    let t = a.tab();
    for turn in 0..120 {
        add(t, &[(true, "Soru")]);
        for _ in 0..turn % 4 {
            add(t, &[(false, "Yanıt satırı\nikinci satır")]);
        }
    }
    let n = a.current().docs.len();
    for i in (0..n).step_by(7) {
        let _ = a.update(Msg::Measure(id, n, i, 40. + (i % 5) as f32 * 30.));
    }
    assert!(assert_spacers(a.tab()));
    // Folded, and measured again by a frame that was still on its way.
    fold(&mut a, true);
    assert!(assert_spacers(a.tab()));
    for i in (0..n).step_by(5) {
        let _ = a.update(Msg::Measure(id, n, i, 50. + (i % 4) as f32 * 30.));
    }
    assert!(assert_spacers(a.tab()));
    for i in (1..n).step_by(11).filter(|&i| i < n) {
        if !a.current().docs[i].user {
            let _ = a.update(Msg::Unfold(i));
        }
    }
    assert!(assert_spacers(a.tab()));
}

#[test]
fn messages_that_arrive_fold_the_ones_before_them() {
    let mut a = app();
    fold(&mut a, true);
    let t = a.tab();
    for (text, spaces) in [
        ("Bir", vec![0., GAP]),
        ("İki", vec![0., 0., GAP]),
        ("Uzun\n", vec![0., 0., 0., GAP]),
        ("devamı", vec![0., 0., 0., GAP, RUN_GAP]),
        ("Son", vec![0., 0., 0., 0., 0., GAP]),
    ] {
        if t.docs.is_empty() {
            add(t, &[(true, "Soru")])
        }
        add(t, &[(false, text)]);
        assert_eq!(gaps(t), spaces, "{text}");
        assert_spacers(t);
    }
}

#[test]
fn measuring_after_a_continuation_keeps_spacers_exact() {
    let mut a = app();
    let id = a.current().id;
    add(a.tab(), &[(true, "Soru"), (false, "Bir"), (false, "İki")]);
    let _ = a.update(Msg::Measure(id, 3, 1, 90.));
    assert_spacers(a.tab());
    // A third answer arrives: the second no longer ends the turn and loses
    // its action band when it is measured again.
    add(a.tab(), &[(false, "Üç")]);
    assert_eq!(a.current().gap(3), RUN_GAP);
    assert!(!a.current().ends_turn(2));
    let shrunk = a.current().docs[2].height - ACTIONS_H;
    let _ = a.update(Msg::Measure(id, 4, 2, shrunk));
    assert_eq!(a.current().docs[2].height, shrunk);
    assert_spacers(a.tab());
}

#[test]
fn notes_along_the_way_are_told_from_the_end_of_a_turn() {
    let mut a = app();
    let rows = [
        (true, "Soru"),
        (false, "Bakıyorum."),
        (false, "Buldum."),
        // A long record comes in two messages. The first ends with a line break.
        (false, "Bitti.\n"),
        (false, "Testler geçiyor."),
        (true, "Yeni soru"),
        (false, "Yanıt"),
    ];
    add(a.tab(), &rows);
    let which =
        |is: &dyn Fn(usize) -> bool| -> Vec<usize> { (0..rows.len()).filter(|&i| is(i)).collect() };
    let t = a.current();
    assert_eq!(which(&|i| t.concludes(i)), [3]);
    // Folded away, nothing stands above the end of the turn.
    fold(&mut a, true);
    let t = a.current();
    assert!(which(&|i| t.concludes(i)).is_empty());
}
#[test]
fn the_way_back_stands_beside_the_messages_and_words_bring_news() {
    let mut a = app();
    let _ = a.update(Msg::Size(WINDOW));
    a.left = false;
    let long = "Bir satır.\n\n".repeat(6);
    for _ in 0..12 {
        add(a.tab(), &[(true, "Soru"), (false, &long)])
    }
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    assert!(a.current().follow && w.place(&a, BACK_NAME).is_none());
    w.wheel(&mut a, 700.);
    assert!(!a.current().follow);
    let back = w.place(&a, BACK_NAME).expect("a way back to the end");
    let ends = (a.pane_width() + a.chat_width()) / 2.;
    assert!(
        back.x >= ends && back.x + back.width < WINDOW.width - 8.,
        "{back:?} {ends}"
    );
    let news = "Yanıt hazır, sona git";
    assert!(!w.texts(&a).iter().any(|t| t == news));
    a.tab().fresh = true;
    assert!(w.place(&a, BACK_NAME).is_none());
    w.click(&mut a, news);
    assert!(a.current().follow && !a.current().fresh);
}
#[test]
fn what_did_not_work_is_named_and_can_be_tried_again() {
    for (order, words) in [
        (
            Command::Open(true),
            "Geçmiş yüklenemedi, asistana ulaşılamadı.",
        ),
        (
            Command::Configure("mode".into(), "plan".into()),
            "Seçim uygulanamadı, asistana ulaşılamadı.",
        ),
    ] {
        let mut a = app();
        let _ = a.update(Msg::Size(WINDOW));
        let (worker, asked) = Handle::idle();
        a.tab().worker = Some(worker);
        add(a.tab(), &[(true, "Soru"), (false, "Yanıt")]);
        let end = |a: &mut App, result| {
            let t = a.current();
            let (id, turn, chat) = (t.id, t.turn, Box::new(t.chat.clone()));
            let _ = a.update(Msg::Wire(Wire {
                id,
                turn,
                value: Output::Done(chat, result),
                #[cfg(feature = "visual-test")]
                arrived: std::time::Instant::now(),
            }));
        };
        let _ = a.update(Msg::Start(order.clone()));
        let asked = || format!("{:?}", asked.try_recv().expect("something was asked").cmd);
        assert_eq!(asked(), format!("{order:?}"));
        end(&mut a, Err("bağlantı yok".into()));
        assert_eq!(a.current().error, words);
        let mut w = Window::new();
        assert!(w.texts(&a).iter().any(|t| t == "Bağlantılar"));
        w.settle_on(&mut a, "Yeniden dene");
        assert_eq!(asked(), format!("{order:?}"));
        assert!(a.current().busy && a.current().error.is_empty());
        // Whoever stops it is told nothing, and can stop the next one too.
        let _ = a.update(Msg::Cancel);
        end(&mut a, Err("durduruldu".into()));
        assert!(a.current().error.is_empty() && a.current().notice.is_empty());
        let _ = a.update(Msg::Start(order.clone()));
        assert!(a.current().busy && !a.current().cancelled);
        end(&mut a, Ok(()));
        assert!(a.current().error.is_empty() && a.current().order.is_none());
    }
}

#[test]
fn a_full_context_is_one_line_that_opens() {
    let words = "This session is being continued from a previous conversation that ran out \
                 of context.\n\n1. Primary Request: Kargo sayfası";
    let mut a = app();
    let at = Some("2026-12-20T07:40:00Z");
    for doc in [
        message(true, "Kargo sayfasını düzelt", at),
        message(false, "Düzelttim.", at),
        message(true, words, at),
        message(false, "Devam ediyorum.", at),
    ] {
        a.tab().add_doc(Doc::from_message(doc))
    }
    assert!(a.current().docs[2].recap && !a.current().docs[0].recap);
    let sees = |a: &App, words: &str| {
        let texts = crate::testing::Window::new().texts(a);
        texts.iter().any(|text| text.contains(words))
    };
    assert!(sees(&a, "Konuşma özetlendi") && !sees(&a, "Primary Request"));
    let _ = a.update(Msg::Unfold(2));
    assert!(sees(&a, "yerini bu özet alır"));
    // The user did not write it, so an arrow in the box does not bring it back.
    let _ = a.update(Msg::Unfold(2));
    assert_eq!(a.current().sent(), ["Kargo sayfasını düzelt"]);
}
