//! Turns as the providers report them, fed through the real Tab code, and what
//! the window shows of them.
use super::*;
use crate::{
    app::{App, Msg},
    preferences::{Depth, Set},
    testing::Window,
    worker::Output,
};
use huddlemux_core::{
    connection::Connection,
    model::Provider,
    stream::{Event, Steering, Tool},
};

fn app(connection: Connection) -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    let t = a.tab();
    t.chat.cwd = "/proje".into();
    t.chat.connection = connection;
    t.turn = 1;
    t.busy = true;
    t.begin_attempt("Soru".into(), None);
    a
}
fn text(a: &mut App, text: &str) {
    a.tab().apply_output(Output::Delta(text.into()))
}
fn remark(a: &mut App, text: &str) {
    let event = Event::Remark(text.into());
    a.tab().apply_output(Output::Notice(event))
}
fn tool(a: &mut App, tool: Tool) {
    a.tab().apply_output(Output::Notice(Event::Tool(tool)))
}
fn step(a: &mut App, id: &str, kind: &str, detail: &str) {
    tool(
        a,
        Tool {
            id: id.into(),
            kind: kind.into(),
            detail: detail.into(),
            status: "completed".into(),
            ..Default::default()
        },
    )
}
fn thought(a: &mut App, summary: &str, cut: Option<usize>) {
    let hud = Snapshot {
        summary: summary.into(),
        cut,
        ..Default::default()
    };
    a.tab().apply_output(Output::Hud(Box::new(hud)))
}
fn plan(a: &mut App, rows: &[&str]) {
    let rows = rows.iter().map(|r| r.to_string()).collect();
    a.tab().apply_output(Output::Notice(Event::Plan(rows)))
}
fn done(a: &mut App) {
    let chat = Box::new(a.current().chat.clone());
    a.tab().apply_output(Output::Done(chat, Ok(())))
}
fn doc(a: &App) -> &Doc {
    a.current().docs.last().unwrap()
}
/// Kind, steps before it and text of every piece.
fn told(d: &Doc) -> Vec<(Kind, usize, String)> {
    let answers = d.pieces.iter().filter(|p| p.kind == Kind::Answer);
    let starts: Vec<_> = answers.map(|p| p.start).collect();
    let end = |start| starts.iter().copied().find(|&s| s > start);
    let text = |p: &Piece| match p.kind {
        Kind::Answer => d.raw[p.start..end(p.start).unwrap_or(d.raw.len())].to_owned(),
        _ => p.text.clone(),
    };
    d.pieces
        .iter()
        .map(|p| (p.kind, p.after, text(p)))
        .collect()
}
fn row(kind: Kind, after: usize, text: &str) -> (Kind, usize, String) {
    (kind, after, text.into())
}

#[test]
fn everything_is_told_in_the_order_it_came() {
    let mut a = app(Connection::Codex);
    thought(&mut a, "Önce okuyacağım.", Some(0));
    remark(&mut a, "");
    remark(&mut a, "Dosyalara ");
    remark(&mut a, "bakıyorum.");
    step(&mut a, "1", "read", "src/a.rs");
    step(&mut a, "2", "read", "src/b.rs");
    plan(&mut a, &["Sürüyor · Düzelt", "Bekliyor · Dene"]);
    thought(&mut a, "Önce okuyacağım. Sorun burada.", Some(0));
    step(&mut a, "3", "edit", "src/a.rs");
    plan(&mut a, &["Tamamlandı · Düzelt", "Sürüyor · Dene"]);
    remark(&mut a, "");
    remark(&mut a, "Deniyorum.");
    a.tab().followups.direction = Some("Testi de ekle".into());
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    step(&mut a, "4", "execute", "cargo test");
    text(&mut a, "Düzeldi.");
    assert_eq!(
        told(doc(&a)),
        [
            row(Kind::Thought, 0, "Önce okuyacağım."),
            row(Kind::Remark, 0, "Dosyalara bakıyorum."),
            row(Kind::Plan, 2, ""),
            row(Kind::Thought, 2, "Sorun burada."),
            row(Kind::Remark, 3, "Deniyorum."),
            row(Kind::Word, 3, "Testi de ekle"),
            row(Kind::Answer, 4, "Düzeldi."),
        ]
    );
    assert_eq!(doc(&a).attempt.as_ref().unwrap().plan[1], "Sürüyor · Dene");
}

#[test]
fn a_plan_is_a_part_of_its_own() {
    for connection in [Connection::Codex, Connection::Claude] {
        let mut a = app(connection);
        remark(&mut a, "Bakıyorum.");
        let plan = Event::Proposal("# Plan\n\n1. Oku".into());
        a.tab().apply_output(Output::Notice(plan));
        let rows = [
            row(Kind::Remark, 0, "Bakıyorum."),
            row(Kind::Proposal, 0, "# Plan\n\n1. Oku"),
        ];
        assert_eq!(told(doc(&a)), rows);
    }
}

#[test]
fn text_after_a_step_is_a_part_of_its_own() {
    let mut a = app(Connection::Claude);
    text(&mut a, "Bakıyorum");
    text(&mut a, ".");
    step(&mut a, "1", "Read", "src/a.rs");
    // The core puts the blank line between two texts in front of the second.
    text(&mut a, "\n\nBuldum, ");
    text(&mut a, "düzeltiyorum.\n\nBirazdan bitecek.");
    // A step that only changes adds nothing new.
    step(&mut a, "1", "Read", "src/a.rs");
    text(&mut a, " Az kaldı.");
    step(&mut a, "2", "Edit", "src/a.rs");
    text(&mut a, "\n\nBitti.");
    let parts = [
        row(Kind::Answer, 0, "Bakıyorum.\n\n"),
        row(
            Kind::Answer,
            1,
            "Buldum, düzeltiyorum.\n\nBirazdan bitecek. Az kaldı.\n\n",
        ),
        row(Kind::Answer, 2, "Bitti."),
    ];
    assert_eq!(told(doc(&a)), parts);
    let whole = parts.map(|(_, _, text)| text).concat();
    assert_eq!(doc(&a).raw, whole);
}

#[test]
fn a_paragraph_or_a_code_block_is_never_torn_apart() {
    for (open, chunk, cut) in [
        // Nothing ends here: the rest of the sentence comes later.
        ("Bir cüm", "le daha", None),
        ("Bir satır\n", "ikinci satır", None),
        ("Bir satır\n", "\nyeni paragraf", Some("\n")),
        ("Bir cüm", "le.\n\nYeni", Some("le.\n\n")),
        ("Bir\n\n", "yeni", Some("")),
        ("Bir", "\n  \nYeni", Some("\n  \n")),
        // A blank line that is not finished may still get text.
        ("Bir\n", "  ", None),
        ("```sh\nbir\n", "\niki\n```\n\nYeni", Some("\niki\n```\n\n")),
        ("```sh\nbir\n", "\niki\n", None),
        (
            "~~~~\nbir\n",
            "~~~\n\n~~~~\n\nYeni",
            Some("~~~\n\n~~~~\n\n"),
        ),
        (
            "- madde\n\n  ```\n  bir\n",
            "\n  ```\n\nYeni",
            Some("\n  ```\n\n"),
        ),
        ("Satır içi ``` işaret", "\n\nYeni", Some("\n\n")),
        ("", "Yeni", None),
    ] {
        let at = cut.map(str::len);
        let mut boundary = Boundary::default();
        assert_eq!(
            boundary.find(&format!("{open}{chunk}"), open.len()),
            at,
            "{open:?} {chunk:?}"
        );
    }
}

#[test]
fn indentation_delivered_before_the_first_word_stays_in_the_answer() {
    let mut d = Doc::new(false, String::new());
    d.append("    ");
    d.append("örnek\n");
    assert_eq!(d.pieces[0].source(&d.raw), d.raw);
    let cold = Doc::new(false, d.raw.clone());
    assert_eq!(d.code(0), cold.code(0));
}

#[test]
fn indentation_after_a_step_stays_with_the_next_answer_across_chunks() {
    let answer = "    let x = 1;";
    let cold = Doc::new(false, answer.into());
    let delta = format!("\n\n{answer}");
    for split in 0..=delta.len() {
        let mut a = app(Connection::Claude);
        text(&mut a, "Önce");
        step(&mut a, "1", "Read", "");
        text(&mut a, &delta[..split]);
        let d = doc(&a);
        if delta[..split].trim().is_empty() {
            assert_eq!(d.pieces.len(), 1);
        }
        let _ = d.pieces[0].items(&d.raw);
        text(&mut a, &delta[split..]);
        let d = doc(&a);
        assert_eq!(d.pieces.len(), 2);
        assert_eq!(d.pieces[0].source(&d.raw), "Önce\n\n", "split {split}");
        assert_eq!(d.pieces[1].source(&d.raw), answer, "split {split}");
        assert_eq!(d.code(first_block(1)), cold.code(0), "split {split}");
    }
}

#[test]
fn after_a_step_split_fences_and_delayed_text_keep_their_order() {
    let mut d = Doc::new(false, "Önce\n\n``".into());
    d.remark("Ara");
    for chunk in ["`rust\n", "let a = 1;\n", "\n", "``", "`\n", "\n  "] {
        d.append(chunk);
        assert_eq!(d.pieces.len(), 2);
    }
    d.append("Sonra");
    assert_eq!(d.pieces.len(), 3);
    assert_eq!(d.said(false), "Sonra");
    assert_eq!(d.code(0), Some((Some("rust"), "let a = 1;\n\n")));
    assert_eq!(
        d.pieces[0].source(&d.raw).to_owned() + d.pieces[2].source(&d.raw),
        d.raw
    );
}

#[test]
fn streaming_code_lookup_rechecks_incomplete_fences_and_nested_blocks() {
    let mut d = Doc::new(false, "Önce.\n\n".repeat(50));
    let parts = [
        "``",
        "`rust\n",
        "42\n```\n\n",
        "> ```sh\n> ls\n> ```\n\n",
        "- ```\n  x\n  ```",
    ];
    for part in parts {
        d.append(part);
        for n in 0..4 {
            let expected = crate::prose::block(d.pieces[0].items(&d.raw), n);
            assert_eq!(d.code(n), expected);
        }
    }
    assert_eq!(d.code(0), Some((Some("rust"), "42\n")));
    assert_eq!(d.code(1), Some((Some("sh"), "ls\n")));
    assert_eq!(d.code(2), Some((None, "x\n")));
}

#[test]
fn the_answer_stays_whole_however_it_is_cut_into_pieces() {
    let source = "Önce bakıyorum: şu dosya.\n\n```rust\nfn a() {}\n\nfn b() {}\n```\n\n- bir\n\n- iki\n\n~~~\n```\n\n~~~\n\nSon söz ığüşöç.\n";
    let chars: Vec<char> = source.chars().collect();
    let mut seed = 7_u64;
    let mut roll = |n: u64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    for _ in 0..300 {
        let mut a = app(Connection::Claude);
        let mut rest = &chars[..];
        let mut steps = 0;
        while !rest.is_empty() {
            let (now, later) = rest.split_at(rest.len().min(1 + roll(24) as usize));
            text(&mut a, &now.iter().collect::<String>());
            if roll(3) == 0 {
                steps += 1;
                step(&mut a, &steps.to_string(), "Read", "")
            }
            rest = later
        }
        let d = doc(&a);
        assert_eq!(d.raw, source);
        let parts: Vec<_> = told(d).into_iter().map(|(_, _, text)| text).collect();
        assert_eq!(parts.concat(), source);
        for part in &parts {
            let fences = part.lines().filter(|l| l.starts_with("~~~")).count();
            assert_eq!(fences % 2, 0, "{part:?}");
            assert!(!part.trim().is_empty() && !part.starts_with("fn b"));
        }
    }
}

/// What Claude says in front of a call looks like a thought until all of it is there.
#[test]
fn a_thought_that_was_none_is_taken_back() {
    let (plan, both) = ("Önce oku.\n\n", "Önce oku.\n\nÜç uç daha var.\n\n");
    let mut a = app(Connection::Claude);
    for summary in [plan, both, plan] {
        thought(&mut a, summary, Some(0))
    }
    assert_eq!(told(doc(&a)), [row(Kind::Thought, 0, plan)]);
    // Behind a step it stood by itself, and nothing is left of it.
    step(&mut a, "1", "Read", "");
    for summary in [both, plan] {
        thought(&mut a, summary, Some(0))
    }
    text(&mut a, "Üç uç daha var.");
    let rows = told(doc(&a));
    let found: Vec<_> = rows.iter().filter(|r| r.2.contains("Üç uç")).collect();
    assert_eq!(found, [&row(Kind::Answer, 1, "Üç uç daha var.")]);
    thought(&mut a, "Önce oku.\n\nSonra yaz.", Some(0));
    let last = row(Kind::Thought, 1, "Sonra yaz.");
    assert_eq!(told(doc(&a)).last(), Some(&last));
}

#[test]
fn thinking_is_shown_once_and_where_it_happened() {
    let mut a = app(Connection::Claude);
    // The provider rewrites the end of what it has shared.
    thought(&mut a, "Dosyayı oku", Some(0));
    thought(&mut a, "Dosyayı okuyup karar vereceğim.", Some(0));
    thought(&mut a, "Dosyayı okuyup karar vereceğim.", Some(0));
    step(&mut a, "1", "Read", "");
    // The same snapshot after a step is nothing new.
    thought(&mut a, "Dosyayı okuyup karar vereceğim.", Some(0));
    assert_eq!(told(doc(&a)).len(), 1);
    let all = "Dosyayı okuyup karar vereceğim.\n\nZaman aşımı kısa.";
    thought(&mut a, all, Some(0));
    // The front is cut off when it grows long; positions stay the same.
    let more = format!("{all} Uzatacağım.");
    let cut = "Dosyayı okuyup ".len();
    thought(&mut a, &more[cut..], Some(cut));
    let cut = more.len() - 4;
    let more = format!("{more} Bitti.");
    thought(&mut a, &more[cut..], Some(cut));
    assert_eq!(
        told(doc(&a)),
        [
            row(Kind::Thought, 0, "Dosyayı okuyup karar vereceğim."),
            row(Kind::Thought, 1, "Zaman aşımı kısa. Uzatacağım. Bitti."),
        ]
    );
}

#[test]
fn an_ssh_host_tells_only_the_latest_state() {
    let mut a = app(Connection::Codex);
    let hud = |a: &mut App, summary: &str, note: &str| {
        let hud = Snapshot {
            summary: summary.into(),
            note: note.into(),
            ..Default::default()
        };
        a.tab().apply_output(Output::Hud(Box::new(hud)))
    };
    plan(&mut a, &["Sürüyor · Testleri çalıştır"]);
    hud(&mut a, "Bakıyorum", "Dosyaları tek tek inceliyorum");
    step(&mut a, "1", "read", "");
    hud(
        &mut a,
        "Bakıyorum. Buldum.",
        "Dosyaları tek tek inceliyorum, sonra yazacağım.",
    );
    hud(&mut a, "Bakıyorum. Buldum.", "Testleri çalıştır");
    hud(&mut a, "Buldum. Yazıyorum.", "Şimdi yazıyorum.");
    assert_eq!(
        told(doc(&a)),
        [
            row(Kind::Plan, 0, ""),
            row(Kind::Thought, 0, "Buldum. Yazıyorum."),
            row(
                Kind::Remark,
                0,
                "Dosyaları tek tek inceliyorum, sonra yazacağım."
            ),
            row(Kind::Remark, 1, "Şimdi yazıyorum."),
        ]
    );
}

#[test]
fn a_code_block_keeps_its_number_when_other_parts_fold() {
    let mut a = app(Connection::Claude);
    text(&mut a, "```\nbir\n```");
    step(&mut a, "1", "Read", "");
    text(&mut a, "\n\nMetin\n\n```\niki\n```\n\n```\nüç\n```");
    let d = doc(&a);
    let code = |piece, n| d.code(first_block(piece) + n).map(|(_, code)| code);
    assert_eq!(code(0, 0), Some("bir\n"));
    assert_eq!(code(1, 0), Some("iki\n"));
    assert_eq!(code(1, 1), Some("üç\n"));
    assert_eq!((code(0, 1), code(1, 2), code(2, 0)), (None, None, None));
}

/// A finished turn with work in it, in a window.
fn finished(connection: Connection) -> (App, Window) {
    let mut a = app(connection);
    thought(&mut a, "Önce dosyayı okuyacağım.", Some(0));
    remark(&mut a, "");
    remark(&mut a, "Ayarı arıyorum.");
    text(&mut a, "İlk bakış.");
    for (id, file) in [("1", "src/a.rs"), ("2", "src/b.rs"), ("3", "src/b.rs")] {
        step(&mut a, id, "read", file)
    }
    text(&mut a, "\n\nSebebi buldum.");
    step(&mut a, "4", "execute", "cargo test");
    text(&mut a, "\n\nArtık çalışıyor.");
    done(&mut a);
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    (a, w)
}
fn has(texts: &[String], part: &str) -> bool {
    texts.iter().any(|t| t.contains(part))
}
/// What is shown below the line of the last turn: texts as they are, steps by
/// their number.
fn shown(a: &App) -> Vec<String> {
    let d = doc(a);
    let all = told(d);
    let part = |part| match part {
        view::Part::Piece(n) if all[n].2.is_empty() => format!("{:?}", all[n].0),
        view::Part::Piece(n) => all[n].2.trim().to_owned(),
        view::Part::Steps(range) => format!("{range:?}"),
    };
    let parts = a.parts(d, d.attempt.as_ref().unwrap());
    parts.into_iter().map(part).collect()
}

/// Codex writes the answer again after the connection was lost.
#[test]
fn why_an_answer_stands_there_twice_is_told_without_summaries_too() {
    for summary in [true, false] {
        let mut a = app(Connection::Codex);
        a.prefs.summary = summary;
        let why = "Bağlantı koptu, yanıt baştan yazılıyor.";
        remark(&mut a, "Ara not.");
        text(&mut a, "Merhaba, bu yan");
        for part in ["", why, ""] {
            remark(&mut a, part)
        }
        text(&mut a, "\n\nMerhaba, bu yanıt tam.");
        let all = ["Ara not.", "Merhaba, bu yan", why, "Merhaba, bu yanıt tam."];
        let from = usize::from(!summary);
        assert_eq!(shown(&a), all[from..]);
        // It is no word of the assistant, so it stands there in the language of the window.
        assert!(has(&Window::new().texts(&a), why));
        a.prefs.language = crate::lang::Language::English;
        let said = Window::new().texts(&a);
        assert!(
            has(&said, "The connection was lost, the answer"),
            "{said:?}"
        );
        assert!(!has(&said, why));
        a.prefs.language = Default::default();
        done(&mut a);
        a.prefs.collapse = true;
        assert_eq!(shown(&a), all[if summary { 3 } else { 1 }..]);
    }
}
#[test]
fn a_finished_turn_is_one_line_and_its_answer() {
    let (mut a, mut w) = finished(Connection::Codex);
    let line = "Codex 2 dosya okudu ve 1 komut çalıştırdı";
    let texts = w.texts(&a);
    assert!(has(&texts, line) && !has(&texts, "cargo test"), "{texts:?}");
    assert_eq!(shown(&a), ["Artık çalışıyor."]);
    let last = a.current().docs.len() - 1;
    assert_eq!(a.shown_text(last), "Artık çalışıyor.");
    // Unfolded, everything stands in the order it happened.
    let _ = a.update(Msg::Expand(1, true));
    let texts = w.texts(&a);
    assert!(has(&texts, line) && has(&texts, "cargo test"), "{texts:?}");
    assert_eq!(
        shown(&a),
        [
            "Önce dosyayı okuyacağım.",
            "Ayarı arıyorum.",
            "İlk bakış.",
            "0..3",
            "Sebebi buldum.",
            "3..4",
            "Artık çalışıyor.",
        ]
    );
    assert_eq!(
        a.shown_text(last),
        "Ayarı arıyorum.\n\nİlk bakış.\n\nSebebi buldum.\n\nArtık çalışıyor."
    );
    // As source the answer is one text again, in its last place.
    let _ = a.update(Msg::Select(last));
    assert_eq!(
        shown(&a),
        [
            "Önce dosyayı okuyacağım.",
            "Ayarı arıyorum.",
            "0..4",
            "Artık çalışıyor.",
        ]
    );
}

#[test]
fn a_turn_without_an_answer_says_so() {
    let mut a = app(Connection::Claude);
    let mut w = Window::new();
    let line = "Claude yanıt yazmadan bitirdi";
    assert!(!has(&w.texts(&a), line), "it has only begun");
    done(&mut a);
    assert!(has(&w.texts(&a), line));
    let mut a = app(Connection::Claude);
    text(&mut a, "Tamam.");
    done(&mut a);
    assert!(!has(&w.texts(&a), line));
}

#[test]
fn the_settings_decide_what_is_told() {
    let (mut a, mut w) = finished(Connection::Claude);
    let _ = a.update(Msg::Expand(1, true));
    assert_eq!(shown(&a).len(), 7);
    // Without the steps their summaries go as well, the texts stay.
    let _ = a.update(Set::Steps(false).into());
    assert!(has(&w.texts(&a), "Claude düşündü"));
    let answers = ["İlk bakış.", "Sebebi buldum.", "Artık çalışıyor."];
    assert_eq!(shown(&a)[0], "Önce dosyayı okuyacağım.");
    assert_eq!(shown(&a)[1..], answers);
    // Without summaries there is no line and nothing to fold.
    let _ = a.update(Set::Thoughts(Provider::Claude, false).into());
    let _ = a.update(Msg::Expand(1, false));
    assert!(!has(&w.texts(&a), "Claude düşündü"));
    assert_eq!(shown(&a), answers);
}

#[test]
fn agents_and_the_words_of_the_user_stay_in_a_folded_turn() {
    use huddlemux_core::agents::{Agent, Status};
    let mut a = app(Connection::Claude);
    step(&mut a, "1", "Read", "");
    let agents = |a: &mut App, status: Status| {
        let row = format!(r#"{{"number":1,"ms":0,"status":"{}"}}"#, status.label());
        let agent = Agent::decode(&huddlemux_core::json::parse(row.as_bytes()).unwrap());
        let d = a.tab().docs.last_mut().unwrap();
        d.agents(vec![agent.expect("an agent of the core")])
    };
    agents(&mut a, Status::Running);
    a.tab().followups.direction = Some("Kısa tut".into());
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    step(&mut a, "2", "Read", "");
    text(&mut a, "Bitti.");
    done(&mut a);
    assert_eq!(shown(&a), ["Agents", "Kısa tut", "Bitti."]);
    agents(&mut a, Status::Complete);
    assert_eq!(shown(&a), ["Kısa tut", "Bitti."]);
    let _ = a.update(Msg::Expand(1, true));
    assert_eq!(shown(&a), ["0..1", "Agents", "Kısa tut", "1..2", "Bitti."]);
    // Its shortcut finds the list in a folded turn as well.
    let _ = a.update(Msg::Expand(1, false));
    let _ = a.update(Msg::AgentList(0));
    assert!(shown(&a).contains(&"Agents".to_owned()));
}

#[test]
fn an_answered_question_is_read_where_it_was_asked() {
    let mut a = app(Connection::Claude);
    step(&mut a, "1", "requestUserInput", "");
    let d = a.tab().docs.last_mut().unwrap();
    d.replied("Hangi veritabanı?\nKalıcı olacak.", "PostgreSQL");
    step(&mut a, "2", "Read", "");
    text(&mut a, "Bitti.");
    let words = row(
        Kind::Reply,
        1,
        "Hangi veritabanı?\nKalıcı olacak.\nPostgreSQL",
    );
    assert_eq!(told(doc(&a))[0], words);
    done(&mut a);
    // It stays when the work of the turn is folded, and it is no part of the answer.
    let texts = Window::new().texts(&a);
    for part in ["Hangi veritabanı?\nKalıcı olacak.", "PostgreSQL"] {
        assert!(texts.iter().any(|t| t == part), "{part}: {texts:?}");
    }
    assert_eq!(doc(&a).said(true), "Bitti.");
}

#[test]
fn what_is_being_read_does_not_fold_away() {
    for (follow, folded) in [(true, true), (false, false)] {
        let mut a = app(Connection::Codex);
        text(&mut a, "Ara söz.");
        step(&mut a, "1", "read", "src/a.rs");
        text(&mut a, "\n\nSon söz.");
        assert!(a.unfolded(doc(&a).attempt.as_ref().unwrap()));
        a.tab().follow = follow;
        done(&mut a);
        assert_eq!(!a.unfolded(doc(&a).attempt.as_ref().unwrap()), folded);
    }
    // A turn that failed shows how far it came.
    let mut a = app(Connection::Codex);
    step(&mut a, "1", "read", "src/a.rs");
    let chat = Box::new(a.current().chat.clone());
    a.tab().apply_output(Output::Done(chat, Err(String::new())));
    assert!(a.unfolded(doc(&a).attempt.as_ref().unwrap()));
}

#[test]
fn only_the_thought_that_goes_on_lies_open() {
    let mut a = app(Connection::Codex);
    thought(&mut a, "**Sırayı incelemek**\n\nSıra nerede?", Some(0));
    let mut w = Window::new();
    let mut line = |a: &App| has(&w.texts(a), "Düşündü");
    let folded = |a: &App| {
        let d = doc(a);
        !d.pieces[0].open && !d.thinks(d.attempt.as_ref().unwrap(), 0)
    };
    assert!(!folded(&a) && !line(&a));
    step(&mut a, "1", "read", "src/a.rs");
    assert!(folded(&a) && line(&a));
    let mut w = Window::new();
    assert!(has(&w.texts(&a), "Sırayı incelemek"));
    // A press opens it, and it stays open for the reader.
    w.click(&mut a, "Düşündü");
    assert!(!folded(&a) && !has(&w.texts(&a), "Sırayı incelemek"));
    text(&mut a, "Buldum.");
    done(&mut a);
    let _ = a.update(Msg::Expand(1, true));
    assert!(!folded(&a));
    w.click(&mut a, "Düşündü");
    assert!(folded(&a));
    // Words that are looked for there open it.
    a.uncover(1, 0);
    assert!(!folded(&a));
}

#[test]
fn thoughts_and_steps_are_hidden_by_two_switches() {
    let mut a = app(Connection::Codex);
    thought(&mut a, "Sıra nerede?", Some(0));
    step(&mut a, "1", "read", "src/a.rs");
    remark(&mut a, "Dosyaya bakıyorum.");
    let mut w = Window::new();
    let mut shown = |a: &App| {
        let texts = w.texts(a);
        let words = ["Düşündü", "a.rs"].map(|words| has(&texts, words));
        let d = doc(a);
        let said = view::Part::Piece(1);
        (
            words,
            a.parts(d, d.attempt.as_ref().unwrap()).contains(&said),
        )
    };
    assert_eq!(shown(&a), ([true, true], true));
    a.prefs.reading.thoughts = false;
    assert_eq!(shown(&a), ([false, true], true));
    let kept = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert!(!kept.reading.thoughts && kept.steps);
    a.prefs.reading.thoughts = true;
    a.prefs.steps = false;
    assert_eq!(shown(&a), ([true, false], true));
    let kept = crate::platform::Prefs::parse(a.prefs.encode().as_bytes());
    assert!(kept.reading.thoughts && !kept.steps);
}

#[test]
fn a_long_group_shows_its_newest_steps() {
    let mut a = app(Connection::Codex);
    for n in 0..9 {
        step(&mut a, &n.to_string(), "read", &format!("src/dosya{n}.rs"))
    }
    let mut w = Window::new();
    let shown = w.texts(&a);
    assert!(has(&shown, "Önceki 5 adım"), "{shown:?}");
    assert!(!has(&shown, "dosya4.rs") && has(&shown, "dosya5.rs"));
    let _ = a.update(Msg::Group(1, "0".into()));
    let shown = w.texts(&a);
    assert!(has(&shown, "dosya0.rs") && has(&shown, "Eski adımları gizle"));
}

#[test]
fn an_open_step_shows_what_was_asked_and_what_came_back() {
    let mut a = app(Connection::Codex);
    tool(
        &mut a,
        Tool {
            id: "1".into(),
            kind: "commandExecution".into(),
            status: "failed".into(),
            detail: "cargo test".into(),
            input: "cargo test --workspace".into(),
            output: "1 test başarısız".into(),
            exit: Some(101),
            ..Default::default()
        },
    );
    step(&mut a, "2", "read", "src/a.rs");
    let mut w = Window::new();
    let shown = w.texts(&a);
    assert!(
        has(&shown, "çıkış kodu 101") && !has(&shown, "1 test başarısız"),
        "{shown:?}"
    );
    // The row names the command itself, not only what kind of step it was.
    assert!(has(&shown, "cargo test --workspace"), "{shown:?}");
    let _ = a.update(Msg::Step(1, "1".into()));
    let shown = w.texts(&a);
    assert!(
        has(&shown, "--workspace") && has(&shown, "1 test başarısız"),
        "{shown:?}"
    );
}

/// As in the terminal of Claude Code: what was thought, asked and answered lies open.
#[test]
fn in_full_everything_behind_an_answer_lies_open_by_itself() {
    let mut a = app(Connection::Claude);
    let ran = |id: &str, input: &str, output: &str| Tool {
        id: id.into(),
        kind: "Bash".into(),
        status: "completed".into(),
        input: input.into(),
        output: output.into(),
        ..Default::default()
    };
    thought(&mut a, "Önce sıraya bakıyorum.", Some(0));
    tool(&mut a, ran("1", "grep -n sira", "42: sira(chats)"));
    tool(&mut a, ran("2", "curl -H 'X: Bearer abc'", "gizli yanıt"));
    text(&mut a, "Buldum.");
    done(&mut a);
    a.prefs.collapse = true;
    let mut w = Window::new();
    let thinks = |a: &App| {
        let d = doc(a);
        let parts = a.parts(d, d.attempt.as_ref().unwrap());
        d.pieces[0].kind == Kind::Thought && parts.contains(&view::Part::Piece(0))
    };
    let mut shown = |a: &App| {
        let texts = w.texts(a);
        ["42: sira(chats)", "Bearer abc", "gizli yanıt"].map(|words| has(&texts, words))
    };
    let depth = |a: &mut App, depth: Depth| {
        let _ = a.update(depth.set(&a.prefs).into());
    };
    depth(&mut a, Depth::High);
    assert!(!thinks(&a) && shown(&a) == [false; 3]);
    a.prefs.steps = false;
    depth(&mut a, Depth::Full);
    assert!(thinks(&a) && shown(&a) == [true; 3]);
    // A press closes a step, and the line over the turn all of them.
    let _ = a.update(Msg::Step(1, "1".into()));
    assert_eq!(shown(&a), [false, true, true]);
    let _ = a.update(Msg::Expand(1, false));
    assert!(!thinks(&a) && shown(&a) == [false; 3]);
}

#[test]
fn old_details_are_let_go_when_a_turn_grows_large() {
    let mut a = app(Connection::Codex);
    let output = "x".repeat(3 << 20);
    for n in 0..4 {
        tool(
            &mut a,
            Tool {
                id: n.to_string(),
                kind: "commandExecution".into(),
                status: "completed".into(),
                output: output.clone(),
                ..Default::default()
            },
        )
    }
    let steps = &doc(&a).attempt.as_ref().unwrap().steps;
    let kept: Vec<_> = steps.iter().map(|s| !s.output.is_empty()).collect();
    assert_eq!(kept, [false, false, true, true]);
}

#[test]
fn an_old_turn_shows_its_last_message() {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.tab().chat.cwd = "/proje".into();
    for (user, text) in [
        (true, "Soru"),
        (false, "Bakıyorum."),
        (false, "Buldum."),
        (false, "Uzun kayıt\n"),
        (false, "devamı."),
        (true, "Teşekkürler"),
        (false, "Rica ederim."),
    ] {
        a.tab().add_doc(Doc::new(user, text.into()))
    }
    let _ = a.update(Msg::Seen);
    let hidden = |a: &App| -> Vec<bool> {
        let t = a.current();
        (0..t.docs.len()).map(|i| t.hidden(i)).collect()
    };
    let folded = [false, true, true, false, false, false, false];
    assert_eq!(hidden(&a), folded);
    let t = a.current();
    assert_eq!(t.earlier(3), Some((2, false)));
    assert!([0, 4, 5, 6].iter().all(|&i| t.earlier(i).is_none()));
    assert_eq!(t.turn_text(4), "Uzun kayıt\ndevamı.");
    let mut w = Window::new();
    let shown = w.texts(&a);
    assert!(
        has(&shown, "2 ara mesaj") && !has(&shown, "Buldum."),
        "{shown:?}"
    );
    // The line keeps its name in the list, so it stays under the pointer.
    let name = a.current().place(3);
    let _ = a.update(Msg::Unfold(3));
    assert_eq!(hidden(&a), [false; 7]);
    let t = a.current();
    assert_eq!((t.earlier(1), t.place(1)), (Some((2, true)), name));
    assert_eq!(
        t.turn_text(4),
        "Bakıyorum.\n\nBuldum.\n\nUzun kayıt\ndevamı."
    );
    let _ = a.update(Msg::Unfold(1));
    assert_eq!(hidden(&a), folded);
    // "Yanıt bitince daralt" off: old turns are whole as well.
    let _ = a.update(Set::Collapse(false).into());
    assert_eq!(hidden(&a), [false; 7]);
    assert!(a.current().earlier(1).is_none());
}

#[test]
fn a_long_question_is_shown_in_part() {
    let long = (0..40).map(|n| format!("{n}. satır\n")).collect::<String>();
    let head = fold::head(&long).unwrap();
    assert_eq!(head.lines().count(), 11);
    assert!(long.starts_with(head));
    assert!(fold::head(&"ı".repeat(1500)).is_none());
    assert_eq!(fold::head(&"ı".repeat(1501)).unwrap().chars().count(), 1000);
    assert!(fold::head(&"satır\n".repeat(16)).is_none());

    let (mut a, _) = App::new();
    a.tab().chat.cwd = "/proje".into();
    a.tab().add_doc(Doc::new(true, long.clone()));
    let mut w = Window::new();
    let shown = w.texts(&a);
    assert!(has(&shown, "Tamamını göster") && !has(&shown, "39. satır"));
    let _ = a.update(Msg::Unfold(0));
    let shown = w.texts(&a);
    assert!(has(&shown, "Kısalt") && has(&shown, "39. satır"));
    // Copying a question always takes all of it.
    assert_eq!(a.shown_text(0), long);
}

/// Presses a text and expects it to be where it was, twice.
fn pressed_in_place(a: &mut App, w: &mut Window, part: &str) {
    for turn in ["opened", "closed"] {
        let before = w.spot(a, part).expect(part);
        w.click(a, part);
        let after = w.spot(a, part).expect(part);
        assert!(
            (before.y - after.y).abs() <= 1.,
            "{turn} {part}: {before:?} {after:?}"
        );
    }
}

#[test]
fn what_is_pressed_stays_under_the_pointer() {
    let paragraphs = ["Bir satır."; 7].join("\n\n");
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.tab().chat.cwd = "/proje".into();
    for turn in 0..6 {
        a.tab().add_doc(Doc::new(true, format!("{turn}. soru")));
        for _ in 0..4 + turn {
            a.tab().add_doc(Doc::new(false, paragraphs.clone()))
        }
    }
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    // At the end, and in the middle with much below it.
    assert!(a.current().follow);
    pressed_in_place(&mut a, &mut w, "8 ara mesaj");
    w.wheel(&mut a, 700.);
    assert!(!a.current().follow);
    pressed_in_place(&mut a, &mut w, "6 ara mesaj");
}

#[test]
fn a_running_turn_can_be_opened_without_losing_the_place() {
    let mut a = app(Connection::Codex);
    for n in 0..5 {
        text(&mut a, &format!("\n\n{n}. ara söz.\n\nBir satır daha."));
        tool(
            &mut a,
            Tool {
                id: n.to_string(),
                kind: "commandExecution".into(),
                detail: format!("komut-{n}"),
                output: "çıktı\n".repeat(40),
                status: "completed".into(),
                ..Default::default()
            },
        )
    }
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    assert!(a.current().follow);
    pressed_in_place(&mut a, &mut w, "komut-4");
    // Closed again, the end is in view and the list goes on with the answer.
    assert!(a.current().follow, "{}", a.current().scroll);
    w.click(&mut a, "komut-4");
    let before = w.spot(&a, "komut-4").unwrap();
    text(&mut a, &"\n\nBir satır.".repeat(20));
    w.settle(&mut a);
    let after = w.spot(&a, "komut-4").unwrap();
    assert!((before.y - after.y).abs() <= 1., "{before:?} {after:?}");
}

#[test]
fn a_short_chat_never_offers_a_way_to_its_end() {
    let mut a = app(Connection::Codex);
    step(&mut a, "1", "read", "src/a.rs");
    text(&mut a, "Kısa.");
    done(&mut a);
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    for _ in 0..2 {
        w.click(&mut a, "Codex 1 dosya okudu");
        assert!(a.current().follow);
        assert!(w.place(&a, "back-to-the-end").is_none());
    }
}

/// A step that changed a file, as Codex reports it.
fn change(a: &mut App, id: &str, patch: &str) {
    tool(
        a,
        Tool {
            id: id.into(),
            kind: "fileChange".into(),
            detail: "a.txt".into(),
            patch: patch.into(),
            status: "completed".into(),
            ..Default::default()
        },
    )
}

#[test]
fn a_long_line_of_a_step_follows_the_chat() {
    let mut a = app(Connection::Codex);
    let words = "çok uzun bir satır ".repeat(20);
    change(
        &mut a,
        "1",
        &format!("--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-a\n+{words}\n"),
    );
    let mut w = Window::new();
    w.texts(&a);
    w.settle(&mut a);
    // Changed lines show without a press.
    let mut high = |a: &App| w.spot(a, &words).expect("the changed line").height;
    assert!(a.current().wrap);
    let broken = high(&a);
    let _ = a.update(Msg::Wrap);
    assert!(broken > 2. * high(&a), "{broken}");
}

#[test]
fn the_lines_of_old_steps_make_room_for_new_ones() {
    let mut a = app(Connection::Codex);
    change(
        &mut a,
        "1",
        "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-a\n+b\n",
    );
    fn first(a: &App) -> &crate::diff::File {
        &doc(a).attempt.as_ref().unwrap().steps[0].files[0]
    }
    assert_eq!((first(&a).lines(), first(&a).note.as_str()), (2, ""));
    tool(
        &mut a,
        Tool {
            id: "2".into(),
            output: "x".repeat(8 << 20),
            ..Default::default()
        },
    );
    let old = first(&a);
    assert_eq!((old.lines(), old.path.as_str(), old.added), (0, "a.txt", 1));
    assert!(old.note.contains("artık tutulmuyor"));
}

#[test]
fn a_command_that_the_user_opened_stays_open_and_whole() {
    let command = "cd app\nsed -i s/a/b/ a.txt\ncargo fmt\ngit add -A\ngit commit -m x\ngit push";
    let ran = |status: &str, patch: &str| Tool {
        id: "1".into(),
        kind: "Bash".into(),
        status: status.into(),
        input: command.into(),
        patch: patch.into(),
        ..Default::default()
    };
    let patch = "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-eski\n+yeni satır\n";
    let mut w = Window::new();
    let mut sees = |a: &App, words: &str| has(&w.texts(a), words);
    // It is opened while it runs, and its result brings the lines that it changed.
    let mut a = app(Connection::Claude);
    tool(&mut a, ran("in_progress", ""));
    assert!(!sees(&a, "git push"));
    let _ = a.update(Msg::Step(1, "1".into()));
    assert!(sees(&a, "git push"));
    tool(&mut a, ran("completed", patch));
    assert!(sees(&a, "yeni satır") && sees(&a, "git push"));
    // By itself it shows the lines and says that there is more of the command.
    let mut a = app(Connection::Claude);
    tool(&mut a, ran("completed", patch));
    assert!(sees(&a, "yeni satır") && sees(&a, "3 satır daha") && !sees(&a, "git push"));
    let _ = a.update(Msg::WholeStep(1, "1".into()));
    assert!(sees(&a, "git push") && !sees(&a, "satır daha"));
    let _ = a.update(Msg::Step(1, "1".into()));
    assert!(!sees(&a, "yeni satır"));
}

#[test]
fn a_live_message_splits_an_unfinished_paragraph_in_place() {
    let mut a = app(Connection::Codex);
    text(&mut a, "Önce");
    a.tab().on_way("Şimdi".into(), None);
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    text(&mut a, "Sonra");
    assert_eq!(
        told(doc(&a)),
        [
            row(Kind::Answer, 0, "Önce"),
            row(Kind::Word, 0, "Şimdi"),
            row(Kind::Answer, 0, "Sonra"),
        ]
    );
}

#[test]
fn a_live_message_separates_streamed_remarks() {
    let mut a = app(Connection::Codex);
    remark(&mut a, "Önce");
    a.tab().on_way("Şimdi".into(), None);
    a.tab().apply_output(Output::Steering(Steering::Accepted));
    remark(&mut a, "Sonra");
    assert_eq!(
        told(doc(&a)),
        [
            row(Kind::Remark, 0, "Önce"),
            row(Kind::Word, 0, "Şimdi"),
            row(Kind::Remark, 0, "Sonra"),
        ]
    );
}

#[test]
fn the_model_line_distinguishes_a_retry_from_the_internal_turn_number() {
    let (mut a, mut w) = finished(Connection::Codex);
    a.prefs.detail = huddlemux_core::progress::Detail::High;
    let set = |a: &mut App, input| {
        let t = a.tab();
        let attempt = t.docs.last_mut().unwrap().attempt.as_mut().unwrap();
        attempt.id = 3;
        attempt.input = input;
        attempt.expanded = Some(true);
        attempt.model = "gpt-6.3-astra".into();
    };
    set(&mut a, 3);
    let texts = w.texts(&a);
    assert!(has(&texts, "gpt-6.3-astra"), "{texts:?}");
    assert!(!has(&texts, "deneme 3") && !has(&texts, "Yeniden denendi"));
    set(&mut a, 1);
    assert!(has(&w.texts(&a), "gpt-6.3-astra · Yeniden denendi"));
}

#[test]
fn hidden_markdown_is_lazy_and_streaming_preserves_split_answers() {
    let first = "İlk\n\n```rust\nlet n = 7;\n```";
    let mut d = Doc::new(false, first.into());
    assert!(d.pieces[0].content.get().is_none());
    assert_eq!(d.said(true), first);
    assert!(d.pieces[0].content.get().is_none());
    assert_eq!(d.code(0).unwrap().1.trim(), "let n = 7;");
    assert!(d.pieces[0].content.get().is_some());
    d.word("Devam");
    d.append("```text\nson\n```");
    assert_eq!(d.code(first_block(2)).unwrap().1.trim(), "son");
    assert_eq!(d.code(0).unwrap().1.trim(), "let n = 7;");
    assert_eq!(d.said(false), "```text\nson\n```");
    assert_eq!(d.said(true), format!("{first}\n\n```text\nson\n```"));
    d.think("Önce", None);
    assert!(crate::find::text_of(&d).contains("once"));
    d.think("Yeni", None);
    d.think("Yeni **özet**", None);
    let updated = crate::find::text_of(&d);
    assert!(
        !updated.contains("once") && updated.contains("ozet"),
        "{updated:?}"
    );
}

#[test]
fn shown_and_hidden_windows_paths_have_the_same_search_text() {
    let mut d = Doc::new(false, "Bak C:".into());
    for part in [r"\src", r"\_örnek", "\n\n```\n", r"C:\tmp\*değer*", "\n```"] {
        let _ = crate::find::text_of(&d);
        d.append(part);
    }
    let cold = Doc::new(false, d.raw.clone());
    assert_eq!(crate::find::text_of(&d), crate::find::text_of(&cold));
    assert_eq!(d.code(0), cold.code(0));
}
