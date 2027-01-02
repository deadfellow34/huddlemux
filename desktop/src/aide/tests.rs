use super::*;
use crate::{
    testing::Window,
    worker::{Handle, Output},
};
use huddlemux_core::{
    agents::Roster,
    archive::story::Part,
    connection::Connection,
    json,
    stream::{Event, Tool},
};
use iced::Size;

/// Two sub-agents of Claude Code: the first one has ended, the other one works.
fn crew(status: &str) -> Vec<Agent> {
    both(("a1", "completed"), ("a2", status))
}
/// Two of them, each by its name and how it stands.
fn both(first: (&str, &str), second: (&str, &str)) -> Vec<Agent> {
    let mut r = Roster::default();
    let mut tell = |line: String| r.claude(&json::parse(line.as_bytes()).unwrap());
    for (id, title) in [
        (first.0, "Ödeme paketini incele"),
        (second.0, "Kargo paketini incele"),
    ] {
        tell(format!(
            r#"{{"type":"system","subtype":"task_started","task_id":"{id}","task_type":"local_agent","subagent_type":"Explore","description":"{title}"}}"#
        ))
    }
    for (id, status) in [first, second] {
        tell(format!(
            r#"{{"type":"system","subtype":"task_updated","task_id":"{id}","patch":{{"status":"{status}"}}}}"#
        ))
    }
    r.rows
}
fn app() -> App {
    let mut a = App::new().0;
    a.left = false;
    let _ = a.update(Msg::Size(Size::new(900., 600.)));
    let t = a.tab();
    t.chat = Chat::at(Connection::Claude, std::env::temp_dir(), None).unwrap();
    t.turn = 1;
    t.busy = true;
    t.begin_attempt("Paketleri incele.".into(), None);
    t.docs.last_mut().unwrap().agents(crew("running"));
    t.attempt().unwrap().roster_open = true;
    a
}
fn entry(user: bool, part: Part) -> Entry {
    Entry {
        user,
        part,
        at: None,
        pictures: 0,
        sent: Vec::new(),
        mark: None,
    }
}
fn step(id: &str, status: &str) -> Part {
    Part::Step(Box::new(Tool {
        id: id.into(),
        kind: "Bash".into(),
        status: status.into(),
        input: "ls kargo".into(),
        output: "kargo.py".into(),
        ..Default::default()
    }))
}
fn tell(a: &mut App, entries: Vec<Entry>) {
    let t = a.current();
    let serial = t.aides.open.as_ref().unwrap().serial;
    let seen = Seen::News {
        anew: false,
        entries,
        cut: false,
        sealed: false,
    };
    let told = Act::Told(t.id, serial, Arc::new(seen));
    let _ = a.update(told.into());
}

#[test]
fn a_plain_codex_assignment_is_visible_before_the_log_and_not_repeated() {
    let mut a = app();
    let mut roster = Roster::default();
    let event = br#"{"threadId":"root","item":{"type":"collabAgentToolCall","id":"task","senderThreadId":"root","receiverThreadIds":["child"],"tool":"spawnAgent","prompt":"Review the CPU panel"}}"#;
    roster.codex("root", &json::parse(event).unwrap());
    let t = a.tab();
    t.attempt().unwrap().connection = Connection::Codex;
    t.chat.connection = Connection::Codex;
    t.attempt().unwrap().agents = roster.rows;
    let n = t.attempt().unwrap().agents[0].number;
    let turn = t.turn;
    let _ = a.update(Act::Open(turn, n).into());
    let check = |a: &App| {
        let shown = Window::new().texts(a).join("\n");
        assert_eq!(shown.matches("Review the CPU panel").count(), 1, "{shown}");
        assert!(shown.contains("Görev") && !shown.contains("şifreli saklıyor"));
    };
    check(&a);
    tell(
        &mut a,
        vec![entry(true, Part::Text("Review the CPU panel".into()))],
    );
    a.tab().aides.open.as_mut().unwrap().sealed = true;
    check(&a);
}

#[test]
fn unavailable_task_instructions_leave_a_factual_summary_in_both_languages() {
    use crate::lang::{Language, choose};
    let mut a = app();
    let turn = a.current().turn;
    a.tab().attempt().unwrap().connection = Connection::Codex;
    a.tab().chat.connection = Connection::Codex;
    let _ = a.update(Act::Open(turn, 2).into());
    tell(
        &mut a,
        vec![
            entry(false, step("a", "Tamamlandı")),
            entry(false, step("b", "Tamamlandı")),
        ],
    );
    a.tab().aides.open.as_mut().unwrap().sealed = true;
    let tr = Window::new().texts(&a).join("\n");
    a.prefs.language = Language::English;
    let en = Window::new().texts(&a).join("\n");
    choose(Language::Turkish);
    assert!(
        tr.contains("ilk talimatı şifreli saklıyor") && tr.contains("Codex 2 komut çalıştırdı"),
        "{tr}"
    );
    assert!(
        en.contains("Codex stores the initial instructions for this subagent encrypted")
            && !en.contains("komut çalıştırdı"),
        "{en}"
    );
}

#[test]
fn the_roster_shows_real_child_settings_and_the_sheet_separates_cache_from_output() {
    use crate::lang::{Language, choose};
    let mut a = app();
    let data = br#"{"number":1,"title":"CPU","status":"Tamamland\u0131","ms":19540,"model":"gpt-6.3-astra","effort":"high","tokens":678763,"inputTokens":678388,"cachedInputTokens":663963,"outputTokens":375}"#;
    a.tab().attempt().unwrap().agents[0] = Agent::decode(&json::parse(data).unwrap()).unwrap();
    let attempt = a.current().docs.last().unwrap().attempt.as_ref().unwrap();
    let mut w = Window::new();
    for narrow in [true, false] {
        let labels = w.read(a.agent_rows(attempt, a.ink(), narrow)).join("\n");
        assert!(labels.contains("GPT-6.3 Astra · Yüksek"), "{labels}");
    }
    choose(Language::English);
    let labels = w.read(a.agent_rows(attempt, a.ink(), true)).join("\n");
    choose(Language::Turkish);
    assert!(labels.contains("GPT-6.3 Astra · High"), "{labels}");
    let turn = a.current().turn;
    let _ = a.update(Act::Open(turn, 1).into());
    let shown = w.texts(&a).join("\n");
    for part in ["14.425", "663.963", "375", "GPT-6.3 Astra · Yüksek"] {
        assert!(shown.contains(part), "{shown}");
    }
    a.prefs.language = Language::English;
    let shown = w.texts(&a).join("\n");
    choose(Language::Turkish);
    for part in [
        "Uncached input 14,425",
        "Cached input 663,963",
        "Output 375",
    ] {
        assert!(shown.contains(part), "{shown}");
    }
}

#[test]
fn requested_effort_is_marked_and_missing_effort_is_not_the_parents() {
    let mut a = app();
    let t = a.tab();
    t.chat.effort = Some("high".into());
    let agents = &mut t.attempt().unwrap().agents;
    agents[0].model = "gpt-6.3-astra".into();
    agents[0].effort = "low".into();
    agents[0].effort_requested = true;
    agents[1].model = "opus".into();
    let turn = a.current().docs.last().unwrap().attempt.as_ref().unwrap();
    let shown = Window::new()
        .read(a.agent_rows(turn, a.ink(), true))
        .join("\n");
    assert!(shown.contains("GPT-6.3 Astra · Düşük (istenen)"), "{shown}");
    // What nobody told is left out, and not taken from the chat.
    assert!(shown.contains("Opus") && !shown.contains("Çaba"), "{shown}");
    assert!(!shown.contains("Yüksek"), "{shown}");
}

#[test]
fn details_and_chat_show_each_known_subagent_total_beside_its_time() {
    use crate::lang::{Language, choose};
    let mut a = app();
    let data = r#"{"number":1,"title":"Ödeme paketini incele","status":"Tamamlandı","ms":61000,"tokens":24321}"#;
    a.tab().attempt().unwrap().agents[0] =
        Agent::decode(&json::parse(data.as_bytes()).unwrap()).unwrap();
    let attempt = a.current().docs.last().unwrap().attempt.as_ref().unwrap();
    let mut w = Window::new();
    for narrow in [true, false] {
        let labels = w.read(a.agent_rows(attempt, a.ink(), narrow));
        assert!(labels.iter().any(|l| l == "1dk 1sn"), "{labels:?}");
        assert!(labels.iter().any(|l| l == "24,3K token"), "{labels:?}");
        assert!(!labels.iter().any(|l| l == "0 token"));
    }
    choose(Language::English);
    let labels = w.read(a.agent_rows(attempt, a.ink(), true));
    choose(Language::Turkish);
    assert!(labels.iter().any(|l| l == "24.3K tokens"), "{labels:?}");
}
#[test]
fn a_press_on_a_row_opens_what_the_sub_agent_did() {
    let mut a = app();
    let mut w = Window::new();
    w.settle_on(&mut a, "Kargo paketini incele");
    let sheet = a.current().aides.open.as_ref().expect("a sheet");
    assert_eq!((sheet.row.id(), sheet.source), ("a2", Source::Waits));
    tell(
        &mut a,
        vec![
            entry(
                true,
                Part::Text("Kargo paketine bak ve sorunları yaz.".into()),
            ),
            entry(false, Part::Text("Önce dosyalara bakıyorum.".into())),
            entry(false, step("t1", "Çalışıyor")),
        ],
    );
    let texts = w.texts(&a).join("\n");
    for words in ["Görev", "Kargo paketine bak", "2 / 2", "Çalışıyor"] {
        assert!(texts.contains(words), "{words} in {texts}")
    }
    // It goes on: the same step gets its result, and the answer comes.
    tell(
        &mut a,
        vec![
            entry(false, step("t1", "Tamamlandı")),
            entry(false, Part::Text("Kargo temiz.".into())),
        ],
    );
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert_eq!(sheet.docs.len(), 2);
    assert_eq!(
        sheet.docs[1].raw,
        "Önce dosyalara bakıyorum.\n\nKargo temiz."
    );
    let turn = sheet.docs[1].attempt.as_ref().unwrap();
    assert_eq!((turn.steps.len(), turn.end.is_some()), (1, false));
    // A step of it opens like one of the chat, which keeps following its own end.
    let _ = a.update(Msg::Step(turn.id, "t1".into()));
    assert!(w.texts(&a).join("\n").contains("kargo.py"));
    assert!(a.current().follow && !a.current().aides.open.as_ref().unwrap().follow);
    let _ = a.update(Act::Go(false).into());
    assert_eq!(a.current().aides.open.as_ref().unwrap().row.id(), "a1");
    let _ = a.update(Act::Go(false).into());
    assert_eq!(a.current().aides.open.as_ref().unwrap().row.id(), "a1");
    let _ = a.update(Msg::Escape);
    assert!(a.current().aides.open.is_none() && a.current().busy);
}
#[test]
fn news_of_a_sheet_that_was_closed_count_for_nothing() {
    let mut a = app();
    let turn = a.current().turn;
    let _ = a.update(Act::Open(turn, 2).into());
    let old = a.current().aides.open.as_ref().unwrap().serial;
    let _ = a.update(Act::Open(turn, 1).into());
    let id = a.current().id;
    let _ = a.update(Act::Told(id, old, Arc::new(Seen::Nothing)).into());
    assert_eq!(
        a.current().aides.open.as_ref().unwrap().source,
        Source::Waits
    );
}
#[test]
fn a_sub_agent_without_a_log_shows_what_the_row_knows() {
    let mut a = app();
    let turn = a.current().turn;
    let _ = a.update(Act::Open(turn, 1).into());
    let (id, serial) = (
        a.current().id,
        a.current().aides.open.as_ref().unwrap().serial,
    );
    let nothing = || Act::Told(id, serial, Arc::new(Seen::Nothing)).into();
    let _ = a.update(nothing());
    let texts = Window::new().texts(&a).join("\n");
    assert!(texts.contains(LOST) && texts.contains("Explore"), "{texts}");
    // Of one that has just begun the log may still come.
    let _ = a.update(Act::Open(turn, 2).into());
    let serial = a.current().aides.open.as_ref().unwrap().serial;
    let _ = a.update(Act::Told(id, serial, Arc::new(Seen::Nothing)).into());
    assert_eq!(a.current().aides.open.as_ref().unwrap().source, Source::Yet);
}
#[test]
fn only_one_that_works_for_this_window_can_be_stopped() {
    let mut a = app();
    let turn = a.current().turn;
    let _ = a.update(Act::Open(turn, 2).into());
    let stop = |a: &App| Window::new().texts(a).iter().any(|t| t == "Durdur");
    assert!(!stop(&a), "a terminal runs it");
    a.tab().worker = Some(Handle::idle().0);
    assert!(stop(&a));
    let _ = a.update(Act::Stop.into());
    let _ = a.update(Act::Stop.into());
    assert_eq!(a.current().worker.as_ref().unwrap().ended(), ["a2"]);
    assert!(!stop(&a) && a.toast.is_none(), "nothing is asked");
    let _ = a.update(Act::Leave.into());
    a.tab().docs.last_mut().unwrap().agents(crew("stopped"));
    let _ = a.update(Msg::Minute);
    let said = format!("{:?}", a.toast);
    assert!(said.contains("Durduruldu: Kargo paketini incele"), "{said}");
    let _ = a.update(Act::Open(turn, 1).into());
    assert!(!stop(&a), "it has ended");
}
#[test]
fn an_assistant_that_does_not_stop_one_is_told_so() {
    let mut a = app();
    let turn = a.current().turn;
    a.tab().worker = Some(Handle::idle().0);
    let _ = a.update(Act::Open(turn, 2).into());
    let _ = a.update(Act::Stop.into());
    let id = a.current().id;
    let late = || Act::Late(id, "a2".into()).into();
    let _ = a.update(late());
    assert!(a.toast.is_none(), "it still has time");
    let ending = &mut a.tab().aides.endings[0];
    ending.at = ending.at.checked_sub(ENDS).unwrap();
    let _ = a.update(late());
    assert!(format!("{:?}", a.toast).contains("Durdurulamadı"));
    assert!(a.current().aides.endings.is_empty());
}
#[test]
fn of_every_one_that_was_stopped_it_is_said_how_it_went() {
    let mut a = app();
    let turn = a.current().turn;
    a.tab().worker = Some(Handle::idle().0);
    let show = |a: &mut App, first: &str, second: &str| {
        let rows = both(("a1", first), ("a2", second));
        a.tab().docs.last_mut().unwrap().agents(rows);
        let _ = a.update(Msg::Minute);
        format!("{:?}", a.toast.take())
    };
    show(&mut a, "running", "running");
    let _ = a.update(Act::Open(turn, 1).into());
    let _ = a.update(Act::Stop.into());
    let _ = a.update(Act::Go(true).into());
    let _ = a.update(Act::Stop.into());
    assert_eq!(a.current().worker.as_ref().unwrap().ended(), ["a1", "a2"]);
    let said = show(&mut a, "stopped", "running");
    assert!(
        said.contains("Durduruldu: Ödeme") && !said.contains("Kargo"),
        "{said}"
    );
    // What is said does not lie over the way to the next one.
    let _ = a.update(Msg::Size(Size::new(1366., 768.)));
    let _ = a.toast(Toast::new("Durduruldu: Ödeme"));
    let spot = |words: &str| Window::new().spot(&a, words).expect(words);
    let (toast, count) = (spot("Durduruldu: Ödeme"), spot("2 / 2"));
    assert!(toast.y + toast.height < count.y, "{toast:?} {count:?}");
    let row = a.current().aide(turn, 2).unwrap().clone();
    assert!(a.current().stopping(&row), "the other one is still awaited");
    // Two at once are told together.
    let _ = a.update(Act::Go(false).into());
    show(&mut a, "running", "running");
    let _ = a.update(Act::Stop.into());
    let said = show(&mut a, "completed", "killed");
    for words in ["kendisi bitmişti: Ödeme", "Durduruldu: Kargo"] {
        assert!(said.contains(words), "{words} in {said}")
    }
}
#[test]
fn a_chat_in_its_first_turn_is_looked_for_by_the_name_it_has_just_got() {
    let mut a = app();
    let turn = a.current().turn;
    let _ = a.update(Act::Open(turn, 2).into());
    let asked = |a: &App| {
        let asked = a.current().reads_aide(&a.store).expect("a log to read");
        let mut h = std::hash::DefaultHasher::new();
        asked.hash(&mut h);
        (asked.chat.id, h.finish())
    };
    let (id, before) = asked(&a);
    assert_eq!(id, None);
    let t = a.tab();
    t.apply_output(Output::Notice(Event::Session("s1".into())));
    assert_eq!(t.chat.id, None, "the chat has it at the end");
    let (id, now) = asked(&a);
    assert!(
        id.as_deref() == Some("s1") && now != before,
        "it is looked for anew"
    );
    let t = a.tab();
    let mut chat = t.chat.clone();
    chat.id = Some("s1".into());
    t.apply_output(Output::Done(Box::new(chat), Ok(())));
    assert_eq!(
        asked(&a),
        (Some("s1".into()), now),
        "and read on after the turn"
    );
}
#[test]
fn a_sheet_goes_along_with_a_new_message() {
    let mut a = app();
    let turn = a.current().turn;
    a.tab().worker = Some(Handle::idle().0);
    let _ = a.update(Act::Open(turn, 2).into());
    let t = a.tab();
    t.turn += 1;
    t.begin_attempt("Devam".into(), None);
    let next = t.turn;
    let _ = a.update(Msg::Minute);
    let texts = Window::new().texts(&a).join("\n");
    assert!(
        texts.contains("Durdur") && !texts.contains("bilinmiyor"),
        "{texts}"
    );
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert_eq!((sheet.turn, sheet.row.status), (next, Status::Running));
    // A new one stands beside it now.
    let rows = both(("a3", "running"), ("a2", "running"));
    a.tab().docs.last_mut().unwrap().agents(rows);
    let _ = a.update(Act::Go(false).into());
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert_eq!((sheet.turn, sheet.row.id()), (next, "a3"));
}
#[test]
fn the_palette_opens_the_one_that_works() {
    let mut a = App::new().0;
    assert!(!a.current().has_aides());
    a = app();
    let _ = a.update(Act::Last.into());
    assert_eq!(a.current().aides.open.as_ref().unwrap().row.id(), "a2");
}
#[test]
fn the_log_is_read_beside_the_window_while_it_grows() {
    let log = std::env::temp_dir().join(format!("ortak-sheet-{}", std::process::id()));
    let task = r#"{"type":"user","message":{"content":"Bak"}}"#;
    std::fs::write(&log, format!("{task}\n")).unwrap();
    let chat = Chat::at(Connection::Claude, std::env::temp_dir(), None).unwrap();
    let mut reading = Reading {
        log: aide::Aide::open(&log, &chat).ok(),
        told: false,
        anew: false,
        asked: Arc::new(Asked {
            store: Default::default(),
            chat,
            id: "a2".into(),
            tab: 1,
            serial: 7,
        }),
    };
    let look = |reading: &mut Reading| match reading.look() {
        Some(Seen::News { entries, anew, .. }) => Some((entries.len(), anew)),
        Some(Seen::Nothing) => Some((0, false)),
        None => None,
    };
    assert_eq!(look(&mut reading), Some((1, false)));
    assert_eq!(look(&mut reading), None);
    let more = r#"{"type":"assistant","message":{"stop_reason":"end_turn","content":[{"type":"text","text":"Oldu"}]}}"#;
    std::fs::write(&log, format!("{task}\n{more}\n")).unwrap();
    assert_eq!(look(&mut reading), Some((1, false)));
    std::fs::write(&log, "").unwrap();
    assert_eq!(look(&mut reading), None);
    assert!(
        reading.log.is_none() && reading.anew,
        "it is read from the beginning"
    );
    let _ = std::fs::remove_file(log);
}

fn nine_agents(size: Size) -> (App, Window) {
    let mut a = app();
    let _ = a.update(Msg::Size(size));
    a.prefs.chat_width = 0;
    let mut roster = Roster::default();
    for number in 1..=9 {
        let line = format!(
            r#"{{"type":"system","subtype":"task_started","task_id":"test-{number}","task_type":"local_agent","subagent_type":"Explore","description":"Worker {number}"}}"#
        );
        roster.claude(&json::parse(line.as_bytes()).unwrap());
    }
    let turn = a.current().turn;
    a.tab().docs.last_mut().unwrap().agents(roster.rows);
    a.tab().attempt().unwrap().roster_open = false;
    let _ = a.update(Act::Open(turn, 1).into());
    (a, Window::of(size))
}

#[test]
fn the_sheet_uses_the_window_and_the_ninth_agent_is_one_click_away() {
    let size = Size::new(1366., 768.);
    let (mut a, mut w) = nine_agents(size);
    let sheet = w.place(&a, "aide-sheet").unwrap();
    let log = w.place(&a, "aide-detail").unwrap();
    assert!(
        sheet.width > size.width * 0.9 && sheet.height > size.height * 0.84,
        "{sheet:?}"
    );
    assert!(log.width > 950. && log.height > 520., "{log:?}");
    let last = w.spot(&a, "Worker 9").unwrap();
    assert!(
        last.x + last.width < log.x && last.y + last.height < sheet.y + sheet.height,
        "{last:?}, {sheet:?}"
    );
    w.settle_on(&mut a, "Worker 9");
    assert_eq!(a.current().aides.open.as_ref().unwrap().row.id(), "test-9");
    assert!(w.texts(&a).iter().any(|s| s == "9 / 9"));
    assert_eq!(w.place(&a, "aide-sheet").unwrap(), sheet);
}

#[test]
fn a_narrow_window_can_pick_an_agent_and_return_to_the_log() {
    let (mut a, mut w) = nine_agents(Size::new(550., 700.));
    assert!(w.place(&a, "aide-detail").unwrap().width > 500.);
    w.settle_on(&mut a, "Alt ajanlar");
    assert!(a.current().aides.open.as_ref().unwrap().choosing);
    w.click(&mut a, "Worker 8");
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert!(!sheet.choosing);
    assert_eq!(sheet.row.id(), "test-8");
    assert!(w.texts(&a).iter().any(|s| s == "8 / 9"));
    tell(
        &mut a,
        vec![
            entry(true, Part::Text("Review the package".into())),
            entry(false, Part::Text("Answer stays".into())),
        ],
    );
    let before = w.texts(&a);
    let serial = a.current().aides.open.as_ref().unwrap().serial;
    w.settle_on(&mut a, "Alt ajanlar");
    assert!(a.current().aides.open.as_ref().unwrap().choosing);
    w.click(&mut a, "Geri");
    let sheet = a.current().aides.open.as_ref().unwrap();
    assert!(!sheet.choosing);
    assert_eq!(sheet.serial, serial);
    assert_eq!(sheet.docs.last().unwrap().raw, "Answer stays");
    let after = w.texts(&a);
    assert_eq!(before, after);
    assert!(after.iter().any(|s| s == "Görev"));
    assert!(w.place(&a, "aide-detail").is_some());
}

#[test]
fn fifteen_agents_filter_one_permission_without_reordering_the_open_row() {
    let mut rows: Vec<_> = (1..=15)
        .map(|number| {
            let data = format!(
                r#"{{"number":{number},"title":"Worker {number}","status":"Çalışıyor","ms":5}}"#
            );
            Agent::decode(&json::parse(data.as_bytes()).unwrap()).unwrap()
        })
        .collect();
    rows[4].status = Status::Waiting;
    rows[13].status = Status::Waiting;
    rows[13].permission_wait = true;
    let mut roster = RosterView::default();
    roster.select(&rows, "İzin bekliyor");
    assert_eq!(roster.tree(&rows), [(13, 0)]);
    rows[13].status = Status::Complete;
    assert_eq!(roster.tree(&rows), [(13, 0)]);
    roster.select(&rows, "İzin bekliyor");
    roster.query = "wORkeR 15".into();
    assert_eq!(roster.tree(&rows), [(14, 0)]);
    (rows[2].title, rows[3].title) = ("İş takibi".into(), "IŞIK".into());
    for (query, found) in [("iş t", 2), ("is t", 2), ("ışık", 3), ("ISIK", 3)] {
        roster.query = query.into();
        assert_eq!(roster.tree(&rows), [(found, 0)], "{query}");
    }
    roster.query.clear();
    rows[1].parent = Some(1);
    rows[2].parent = Some(2);
    assert_eq!(&roster.tree(&rows)[..3], &[(0, 0), (1, 1), (2, 2)]);
    roster.toggle(1);
    assert_eq!(roster.tree(&rows).len(), 13);
    roster.toggle(1);
    rows[0].parent = Some(3);
    assert_eq!(roster.tree(&rows).len(), 15);
}

#[test]
fn a_long_list_folds_what_is_done_and_offers_only_states_that_occur() {
    let mut a = app();
    let states = ["Çalışıyor"; 3].into_iter().chain(["Tamamlandı"; 12]);
    let rows = states.chain(["Hata"]).enumerate().map(|(i, state)| {
        let data = format!(
            r#"{{"number":{},"title":"İş {}.","status":"{state}","ms":5,"model":"claude-opus-5-6","effort":"xhigh","history":["cargo test"]}}"#,
            i + 1,
            i + 1
        );
        Agent::decode(&json::parse(data.as_bytes()).unwrap()).unwrap()
    });
    let rows: Vec<_> = rows.collect();
    let words = [("Çalışıyor", 3), ("Hata", 1), ("Tamamlandı", 12)];
    assert_eq!(chips(&rows), words);
    a.tab().attempt().unwrap().agents = rows;
    let turn = a.current().turn;
    let mut w = Window::new();
    let list = |a: &App, w: &mut Window| {
        let attempt = a.current().docs.last().unwrap().attempt.as_ref().unwrap();
        w.read(a.agent_rows(attempt, a.ink(), true))
    };
    let count = |all: &[String], words: &str| all.iter().filter(|s| *s == words).count();
    let short = list(&a, &mut w);
    assert_eq!(count(&short, "12 tamamlandı"), 1, "{short:?}");
    // Every row that is shown names its model and its effort, and what runs its last step.
    assert_eq!(count(&short, "Opus 5.6 · Çok yüksek"), 4, "{short:?}");
    assert_eq!(count(&short, "cargo test"), 3, "{short:?}");
    let _ = a.update(Act::Done(turn).into());
    assert_eq!(count(&list(&a, &mut w), "Opus 5.6 · Çok yüksek"), 16);
    let _ = a.update(Act::Done(turn).into());
    // The window: the one that is open stays in the list, although it is done.
    let _ = a.update(Msg::Size(Size::new(1366., 768.)));
    let _ = a.update(Act::Open(turn, 9).into());
    let mut w = Window::of(Size::new(1366., 768.));
    let texts = w.texts(&a);
    for words in [
        "11 tamamlandı",
        "Çalışıyor 3",
        "Hata 1",
        "Tamamlandı 12",
        "İş 9.",
    ] {
        assert!(texts.iter().any(|t| t == words), "{words}: {texts:?}");
    }
    assert!(
        !texts
            .iter()
            .any(|t| t == "İş 8." || t.starts_with("Bekliyor"))
    );
    let _ = a.update(Act::Filter("Hata").into());
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == "İş 16.") && !texts.iter().any(|t| t == "İş 1."));
}

#[test]
fn explicit_permission_round_trips_but_pending_does_not_imply_permission() {
    let rows = both(("one", "pending"), ("two", "waiting_for_approval"));
    assert!(!rows[0].permission_wait);
    assert!(rows[1].permission_wait);
    let encoded = rows[1].encode();
    assert!(
        Agent::decode(&json::parse(encoded.as_bytes()).unwrap())
            .unwrap()
            .permission_wait
    );
}

#[test]
fn pinning_and_expanding_keep_the_same_log_and_scroll_offset() {
    let (mut app, mut window) = nine_agents(Size::new(1366., 768.));
    let _ = app.update(Act::Pick(1, 4).into());
    let serial = app.current().aides.open.as_ref().unwrap().serial;
    let _ = app.update(Act::Scrolled(235.).into());
    let _ = app.update(Act::Pin.into());
    assert!(!app.sheet());
    assert!(window.place(&app, "aide-detail").unwrap().width <= 520.);
    let _ = app.update(Act::Pin.into());
    assert!(app.sheet());
    assert!(window.place(&app, "aide-detail").unwrap().width > 950.);
    let sheet = app.current().aides.open.as_ref().unwrap();
    assert_eq!(
        (sheet.serial, sheet.row.number, sheet.offset),
        (serial, 4, 235.)
    );
    assert!(!sheet.follow);
}

#[test]
fn a_pinned_sheet_waits_in_the_chat_while_the_changes_are_shown() {
    for width in [1366., 800.] {
        let (mut app, mut window) = nine_agents(Size::new(width, 768.));
        let _ = app.update(Act::Pin.into());
        app.page = crate::app::Page::Git;
        assert!(window.place(&app, "aide-sheet").is_none(), "{width}");
        assert!(!app.sheet(), "the page can be used");
        // Escape leaves the page, and the sheet is still there in the chat.
        let _ = app.update(Msg::Escape);
        assert!(app.page == crate::app::Page::Chat);
        assert!(window.place(&app, "aide-sheet").is_some(), "{width}");
        // Who asks for one on that page gets to see it.
        app.page = crate::app::Page::Git;
        let _ = app.update(Act::Last.into());
        assert!(window.place(&app, "aide-sheet").is_some(), "{width}");
    }
}
