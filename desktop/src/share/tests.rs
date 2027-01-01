use super::*;
use huddlemux_core::{chat::Chat, remote::Page};

mod photos;

pub(super) fn room(connection: Connection) -> (Hub, String, Tab) {
    let mut tab = Tab::new(
        12,
        Chat::at(connection, std::env::temp_dir(), None).unwrap(),
        "Gizli konu".into(),
    );
    tab.add_doc(crate::app::Doc::new(
        true,
        "/Users/local/path sk-secret Merhaba".into(),
    ));
    assert!(Hub::new(std::slice::from_ref(&tab), &[], &Prefs::default()).is_err());
    let hub = Hub::new(std::slice::from_ref(&tab), &[12], &Prefs::default()).unwrap();
    let id = hub.0.lock().unwrap().slots[0].id.clone();
    (hub, id, tab)
}
pub(super) fn call(h: &Hub, path: &str, token: &str, csrf: &str, body: Value) -> Page {
    let cookie = format!("__Host-huddlemux-8743={token}");
    let headers = HashMap::from([
        ("host".to_owned(), "pc.lab.ts.net:8743"),
        ("cookie".into(), cookie.as_str()),
        ("x-huddlemux-csrf".into(), csrf),
    ]);
    let method = if body.is_null() { "GET" } else { "POST" };
    h.request(
        &format!("{method} /api/v1/{path} HTTP/1.1"),
        &headers,
        body.to_string().as_bytes(),
    )
}
pub(super) fn pair(h: &Hub, rights: Rights) -> (String, String) {
    let Page::Json(body, Some(key)) = call(h, "pair", "", "pair", json!({})) else {
        panic!()
    };
    assert!(!body.contains(&key));
    assert!(matches!(
        call(h, "projects", &key, "", Value::Null),
        Page::Denied
    ));
    assert!(matches!(
        call(h, "claim", "invented", "pair", json!({})),
        Page::Denied
    ));
    h.0.lock().unwrap().pending.get_mut(&key).unwrap().approved = Some(rights);
    let Page::Json(response, Some(token)) = call(h, "claim", &key, "pair", json!({})) else {
        panic!()
    };
    assert_ne!(token, key);
    assert!(matches!(
        call(h, "claim", &key, "pair", json!({})),
        Page::Denied
    ));
    let csrf = serde_json::from_str::<Value>(&response).unwrap()["csrf"]
        .as_str()
        .unwrap()
        .to_owned();
    (token, csrf)
}
/// A browser sends the cookies of all ports of a computer to each of them.
#[test]
fn two_windows_that_share_do_not_take_each_others_cookies() {
    let (h, ..) = room(Connection::Codex);
    let (token, _) = pair(&h, Rights::default());
    let state = |port: &str, cookies: &str| {
        let host = format!("pc.lab.ts.net:{port}");
        let headers = HashMap::from([
            ("host".to_owned(), host.as_str()),
            ("cookie".into(), cookies),
        ]);
        h.request("GET /api/v1/state HTTP/1.1", &headers, &[])
    };
    let both = format!("__Host-huddlemux-8743=other; __Host-huddlemux-8744={token}");
    assert!(matches!(state("8744", &both), Page::Json(..)));
    assert!(matches!(state("8743", &both), Page::Denied));
    let bare = format!("__Host-huddlemux={token}");
    assert!(matches!(state("8744", &bare), Page::Denied));
}
#[test]
fn older_pages_can_still_post_but_conflicting_csrf_headers_are_refused() {
    let (h, ..) = room(Connection::Codex);
    let (token, csrf) = pair(&h, Rights::default());
    let cookie = format!("__Host-huddlemux-8743={token}");
    let mut headers = HashMap::from([
        ("host".to_owned(), "pc.lab.ts.net:8743"),
        ("cookie".into(), cookie.as_str()),
        ("x-ortak-csrf".into(), csrf.as_str()),
    ]);
    let post = |headers: &HashMap<String, &str>| {
        h.request("POST /api/v1/activity HTTP/1.1", headers, b"{}")
    };
    assert!(matches!(post(&headers), Page::Json(..)));
    headers.insert("x-huddlemux-csrf".into(), "bogus");
    assert!(matches!(post(&headers), Page::Denied));
}
#[test]
fn ttl_scope_idle_and_revocation_apply_to_open_events() {
    let (h, id, _) = room(Connection::Codex);
    let Page::Json(_, Some(k)) = call(&h, "pair", "", "pair", json!({})) else {
        panic!()
    };
    h.0.lock().unwrap().pending.get_mut(&k).unwrap().at -= PAIR;
    assert!(matches!(
        call(&h, "claim", &k, "pair", json!({})),
        Page::Denied
    ));
    let (t, csrf) = pair(&h, Rights::default());
    assert!(matches!(
        call(&h, "sessions/other", &t, &csrf, Value::Null),
        Page::Denied
    ));
    assert!(matches!(
        call(&h, "activity", &t, "", json!({})),
        Page::Denied
    ));
    let Page::Json(body, None) = call(&h, &format!("sessions/{id}"), &t, "", Value::Null) else {
        panic!()
    };
    assert!(body.contains("Merhaba") && !body.contains("secret") && !body.contains("local/path"));
    let Page::Events(mut next) = call(&h, &format!("sessions/{id}/events/0"), &t, "", Value::Null)
    else {
        panic!()
    };
    assert!(next().unwrap().contains("reset"));
    h.0.lock().unwrap().devices.get_mut(&t).unwrap().last -= IDLE;
    assert!(next().is_none());
    assert!(matches!(
        call(&h, "projects", &t, &csrf, Value::Null),
        Page::Denied
    ));
}
/// A page that has heard nothing for a while asks this. The answer brings no
/// text, and to ask does not count as somebody being there.
#[test]
fn a_silent_page_may_ask_where_a_chat_stands() {
    let (h, id, _) = room(Connection::Codex);
    let (t, _) = pair(&h, Rights::default());
    let last = || h.0.lock().unwrap().devices[&t].last;
    let before = last();
    let path = format!("sessions/{id}/before/0");
    let Page::Json(body, None) = call(&h, &path, &t, "", Value::Null) else {
        panic!()
    };
    let answer: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(answer["event"], h.0.lock().unwrap().slots[0].number);
    assert_eq!(answer["messages"], json!([]));
    assert_eq!(last(), before);
}
#[test]
fn scoped_messages_are_idempotent_and_agents_are_monitor_only() {
    for c in [Connection::OpenAI, Connection::Claude] {
        let (h, id, _) = room(c);
        let path = format!("sessions/{id}/messages");
        let (t, x) = pair(&h, Rights::default());
        let model = h.0.lock().unwrap().slots[0].model.clone();
        let mut data = json!({"op":"operation-123456","rev":1,"model":model,"text":"test"});
        assert!(matches!(
            call(&h, &path, &t, &x, data.clone()),
            Page::Denied
        ));
        let (t, x) = pair(
            &h,
            Rights {
                write: true,
                ..Default::default()
            },
        );
        if !c.api() {
            assert!(matches!(call(&h, &path, &t, &x, data), Page::Denied));
            continue;
        }
        data["text"] = json!(" /run uname");
        assert!(matches!(
            call(&h, &path, &t, &x, data.clone()),
            Page::Denied
        ));
        data["text"] = json!("hello");
        for _ in 0..2 {
            assert!(matches!(
                call(&h, &path, &t, &x, data.clone()),
                Page::Json(..)
            ))
        }
        data["text"] = json!("hi");
        assert!(matches!(call(&h, &path, &t, &x, data), Page::Conflict));
        assert_eq!(h.0.lock().unwrap().queue.len(), 1);
    }
}
/// A page that lost its line sends the same order again, or gives it up. What
/// the line still held back must not count after that.
#[test]
fn an_order_counts_once_even_when_the_line_breaks() {
    let (h, id, tab) = room(Connection::OpenAI);
    let (t, x) = pair(
        &h,
        Rights {
            write: true,
            ..Default::default()
        },
    );
    let state = |page: Page| match page {
        Page::Json(body, None) => serde_json::from_str::<Value>(&body).unwrap()["state"].clone(),
        Page::Conflict => json!("409"),
        _ => json!("403"),
    };
    let path = format!("sessions/{id}/messages");
    let order = |op: &str| json!({"op":op,"rev":1,"model":h.0.lock().unwrap().slots[0].model,"text":"bir kez"});
    let send = |op: &str| state(call(&h, &path, &t, &x, order(op)));
    let give_up = |op: &str| state(call(&h, &format!("operations/{op}"), &t, &x, json!({})));
    assert_eq!(give_up("never-came-123456"), "void");
    assert_eq!(send("never-came-123456"), "409");
    assert!(h.0.lock().unwrap().queue.is_empty());
    assert_eq!(send("did-arrive-123456"), "queued");
    assert_eq!(give_up("did-arrive-123456"), "queued", "it is on its way");
    // The chat has moved on because of the order. It is still known.
    {
        let mut s = h.0.lock().unwrap();
        assert_eq!(s.queue.len(), 1);
        s.queue.clear();
        let mut busy = tab;
        busy.busy = true;
        let slot = &mut s.slots[0];
        slot.held = false;
        slot.sync(&busy, true);
        assert_ne!(slot.revision, 1);
        let own = |(_, op): &(String, String)| op.starts_with("did");
        let (_, receipt) = s.receipts.iter_mut().find(|(k, _)| own(k)).unwrap();
        receipt.result["state"] = json!("accepted");
    }
    assert_eq!(send("did-arrive-123456"), "accepted");
    assert!(h.0.lock().unwrap().queue.is_empty());
    assert_eq!(give_up("kisa"), "403");
}
/// A chat can go on over the phone for days. What was done long ago is forgotten, but
/// not an order that still waits.
#[test]
fn a_device_never_runs_out_of_orders() {
    let (h, id, _) = room(Connection::OpenAI);
    let rights = Rights {
        write: true,
        ..Default::default()
    };
    let (t, x) = pair(&h, rights);
    let path = format!("sessions/{id}/messages");
    for n in 0..3 * RECEIPTS {
        let mut s = h.0.lock().unwrap();
        let (rev, model) = (s.slots[0].revision, s.slots[0].model.clone());
        s.slots[0].held = false;
        s.queue.clear();
        drop(s);
        let op = format!("order-{n:012}");
        let order = json!({"op":op,"rev":rev,"model":model,"text":"bir"});
        let page = call(&h, &path, &t, &x, order);
        assert!(matches!(page, Page::Json(..)), "{n}");
        let mut s = h.0.lock().unwrap();
        assert!(s.receipts.len() <= RECEIPTS);
        // The first one waits all the time.
        if n > 0 {
            let own = |(_, o): &(String, String)| *o == op;
            let (_, receipt) = s.receipts.iter_mut().find(|(k, _)| own(k)).unwrap();
            receipt.result["state"] = json!("accepted")
        }
    }
    let s = h.0.lock().unwrap();
    let known = |n: usize| {
        let op = format!("order-{n:012}");
        s.receipts.keys().any(|(_, o)| *o == op)
    };
    assert!(known(0) && !known(1) && known(3 * RECEIPTS - 1));
}
#[test]
fn two_devices_only_the_first_matching_decision_is_reserved() {
    let (h, id, mut tab) = room(Connection::Claude);
    tab.busy = true;
    tab.turn = 7;
    tab.pending.push(Request::new(
        12,
        7,
        6,
        "Read".into(),
        r#"{"file_path":"README.md"}"#.into(),
    ));
    let (path, rev) = {
        let mut s = h.0.lock().unwrap();
        let slot = &mut s.slots[0];
        slot.sync(&tab, true);
        (
            format!(
                "sessions/{id}/approvals/{}",
                slot.permit.as_ref().unwrap().external
            ),
            slot.revision,
        )
    };
    let rights = Rights {
        decide: true,
        ..Default::default()
    };
    let (a, x) = pair(&h, rights);
    let (b, y) = pair(&h, rights);
    let mut data = json!({"op":"approval-test-1234","rev":rev,"turn":6,"allow":true});
    assert!(matches!(
        call(&h, &path, &a, &x, data.clone()),
        Page::Denied
    ));
    data["turn"] = json!(7);
    assert!(matches!(
        call(&h, &path, &a, &x, data.clone()),
        Page::Json(..)
    ));
    assert!(matches!(call(&h, &path, &b, &y, data), Page::Conflict));
    assert_eq!(h.0.lock().unwrap().queue.len(), 1);
    let Page::Events(mut stream) =
        call(&h, &format!("sessions/{id}/events/0"), &a, "", Value::Null)
    else {
        panic!()
    };
    h.0.lock().unwrap().devices.remove(&a);
    assert!(stream().is_none());
    assert!(matches!(
        call(&h, "projects", &b, "", Value::Null),
        Page::Json(..)
    ));
    h.revoke();
    assert!(matches!(
        call(&h, "projects", &b, "", Value::Null),
        Page::Denied
    ));
}

#[test]
fn questions_and_plans_stay_at_the_computer() {
    use huddlemux_core::stream::{Ask, Question};
    let question = Question {
        free: true,
        ..Question::new("a", "", "GİZLİ SORU")
    };
    for ask in [
        Ask::with_questions("Read", vec![question]),
        Ask::with_plan("Read", r#"{"file_path":"README.md"}"#),
    ] {
        let (h, id, mut tab) = room(Connection::Claude);
        (tab.busy, tab.turn) = (true, 7);
        tab.pending.push(Request::of(12, 7, 6, ask, None));
        let revision = |tab: &Tab| {
            let mut state = h.0.lock().unwrap();
            state.slots[0].sync(tab, true);
            state.slots[0].revision
        };
        let shown = revision(&tab);
        assert_eq!(
            revision(&tab),
            shown,
            "the page must not load again and again"
        );
        let rights = Rights {
            decide: true,
            ..Default::default()
        };
        let (t, x) = pair(&h, rights);
        let Page::Json(body, None) = call(&h, &format!("sessions/{id}"), &t, "", Value::Null)
        else {
            panic!()
        };
        let page: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(
            (&page["permit"], &page["waiting"]),
            (&Value::Null, &json!(true))
        );
        assert_eq!(page["stage"], "Bilgisayarda yanıtın bekleniyor");
        assert!(!body.contains("GİZLİ"));
        for allow in [true, false] {
            let data = json!({"op":"approval-test-1234","rev":page["rev"],"turn":7,"allow":allow});
            let path = format!("sessions/{id}/approvals/x");
            assert!(matches!(call(&h, &path, &t, &x, data), Page::Conflict));
        }
        assert!(h.0.lock().unwrap().queue.is_empty());
        tab.pending.clear();
        assert!(revision(&tab) > shown, "the page still waits");
    }
}
#[test]
fn an_answer_from_the_web_never_counts_for_a_question_or_a_plan() {
    use huddlemux_core::stream::{Answer, Ask, Question};
    let readme = r#"{"file_path":"README.md"}"#;
    let question = Question {
        free: true,
        ..Question::new("a", "", "Hangisi?")
    };
    for (ask, counts) in [
        (Ask::new("Read", readme), true),
        (Ask::with_plan("Read", readme), false),
        (Ask::with_questions("Read", vec![question]), false),
    ] {
        let (h, id, mut tab) = room(Connection::Claude);
        let rights = Rights {
            decide: true,
            ..Default::default()
        };
        let (t, _) = pair(&h, rights);
        let (worker, given) = crate::worker::Handle::asking(4);
        (tab.busy, tab.turn, tab.worker) = (true, 7, Some(worker));
        let (mut app, _) = App::new();
        app.tabs = vec![tab];
        for yes in [true, false] {
            app.tabs[0].pending = vec![Request::of(12, 7, 6, ask.clone(), None)];
            h.sync(&app);
            {
                let mut s = h.0.lock().unwrap();
                let intent = Intent {
                    device: s.devices[&t].id.clone(),
                    op: "approval-test-1234".into(),
                    slot: id.clone(),
                    rev: s.slots[0].revision,
                    act: Act::Answer(6, yes),
                };
                s.queue.push_back(intent)
            }
            let _ = h.consume(&mut app);
            let answer = if yes { Answer::Allow } else { Answer::Deny };
            assert_eq!(given.try_recv().ok(), counts.then_some((7, 6, answer)));
            assert_eq!(app.tabs[0].pending.is_empty(), counts, "{ask:?}");
        }
    }
}
/// How freely an agent works is picked in the window and nowhere else.
#[test]
fn a_web_device_never_starts_an_agent_and_picks_no_mode() {
    use huddlemux_core::mode::Mode;
    let every = Rights {
        write: true,
        cancel: true,
        decide: true,
        approve: true,
    };
    for connection in [Connection::Codex, Connection::Claude, Connection::OpenAI] {
        let (h, id, mut tab) = room(connection);
        // It starts nothing, also when this test fails.
        let (worker, asked) = crate::worker::Handle::idle();
        (tab.worker, tab.chat.mode, tab.chat.plan) = (Some(worker), Mode::Full, true);
        let (mut app, _) = App::new();
        app.tabs = vec![tab];
        let (t, x) = pair(&h, every);
        let agent = !connection.api();
        let asks = [
            (
                format!("sessions/{id}/messages"),
                Act::Send("dene".into(), None),
            ),
            (format!("projects/{id}/sessions"), Act::New("yeni".into())),
        ];
        // An agent gets neither, and of the API only the new chat matters here.
        for (n, (path, act)) in asks.into_iter().enumerate().skip(!agent as usize) {
            h.sync(&app);
            let (rev, model) = {
                let s = h.0.lock().unwrap();
                (s.slots[0].revision, s.slots[0].model.clone())
            };
            let op = format!("operation-12345{n}");
            let body = json!({"op":op,"rev":rev,"model":model,"text":"dene","mode":"full","plan":true,"permissionMode":"bypassPermissions"});
            let page = call(&h, &path, &t, &x, body);
            assert_eq!(matches!(page, Page::Denied), agent, "{path}");
            if agent {
                // Not even one that got past the check above is carried out.
                let mut s = h.0.lock().unwrap();
                let device = s.devices[&t].id.clone();
                let slot = id.clone();
                s.queue.push_back(Intent {
                    device,
                    op,
                    slot,
                    rev,
                    act,
                })
            }
            let _ = h.consume(&mut app);
        }
        assert!(h.0.lock().unwrap().queue.is_empty());
        assert!(asked.try_recv().is_err() && !app.tabs[0].busy);
        let new: Vec<_> = app.tabs[1..].iter().map(|t| &t.chat).collect();
        assert_eq!(new.len(), !agent as usize);
        assert!(new.iter().all(|c| c.mode == Mode::Provider && !c.plan));
    }
}
#[test]
fn switching_one_provider_off_removes_replayable_summaries() {
    let (_, _, mut tab) = room(Connection::Claude);
    tab.turn = 8;
    tab.busy = true;
    tab.begin_attempt("test".into(), None);
    let a = tab.attempt().unwrap();
    a.summary = "Yayımlanan özet".into();
    a.phase = "Düşünüyor".into();
    let mut prefs = Prefs::default();
    let test = Hub::new(std::slice::from_ref(&tab), &[12], &prefs).unwrap();
    let mut state = test.0.lock().unwrap();
    let slot = &mut state.slots[0];
    assert_eq!(slot.lines.last().unwrap().summary, "Yayımlanan özet");
    tab.attempt().unwrap().summary.push_str(" burada");
    slot.sync(&tab, prefs.show_summary(tab.chat.connection));
    assert!(slot.ring.back().unwrap().1.contains("burada"));
    prefs.set_provider(Connection::Claude.provider(), false);
    assert!(prefs.show_summary(Connection::Codex));
    assert!(!prefs.show_summary(Connection::Anthropic));
    slot.sync(&tab, prefs.show_summary(tab.chat.connection));
    assert_eq!(slot.ring.len(), 1);
    assert_eq!(slot.stage, "Çalışıyor");
    assert!(slot.lines.iter().all(|l| l.summary.is_empty()));
    assert!(!slot.ring[0].1.contains("burada"));
    prefs.set_provider(Connection::Claude.provider(), true);
    slot.sync(&tab, prefs.show_summary(tab.chat.connection));
    assert!(slot.lines.last().unwrap().summary.contains("burada"));
}

/// Commands, results and refusals of a step are for this window only.
#[test]
fn a_shared_chat_never_carries_the_details_of_a_step() {
    use crate::worker::Output;
    use huddlemux_core::stream::{CommandInfo, Event, Tool};
    let (_, _, mut tab) = room(Connection::Claude);
    tab.turn = 1;
    tab.busy = true;
    tab.begin_attempt("test".into(), None);
    let mut slot = Slot::new("oda".into(), &tab, true);
    let tool = Tool {
        id: "x".into(),
        kind: "Bash".into(),
        status: "Çalışıyor".into(),
        patch: "YAMA".into(),
        input: "GİRDİ".into(),
        output: "ÇIKTI".into(),
        reason: "NEDEN".into(),
        ..Default::default()
    };
    let command = CommandInfo {
        name: "KOMUT".into(),
        ..Default::default()
    };
    tab.apply_output(Output::Notice(Event::Tool(tool)));
    tab.apply_output(Output::Notice(Event::Commands(vec![command])));
    slot.sync(&tab, true);
    let rights = Rights {
        write: true,
        cancel: true,
        decide: true,
        approve: true,
    };
    let shared = format!("{} {:?}", slot.page(rights, "x", usize::MAX), slot.ring);
    assert_eq!(tab.tools[0].input, "GİRDİ");
    for local in ["YAMA", "GİRDİ", "ÇIKTI", "NEDEN", "KOMUT"] {
        assert!(!shared.contains(local), "{local}: {shared}");
    }
}

/// Promotion requires a matching device list and an explicit confirmation.
#[test]
fn a_chat_that_a_phone_began_can_be_shared_with_all() {
    let (hub, _, tab) = room(Connection::OpenAI);
    let mut own = room(Connection::OpenAI).2;
    own.id = tab.id + 1;
    let slot = |hub: &Hub| {
        let s = hub.0.lock().unwrap();
        let found = s.slots.iter().find(|p| p.tab == own.id);
        found.map(|p| p.owner.clone())
    };
    let prefs = Prefs::default();
    hub.toggle(&own, &prefs).unwrap();
    let _ = pair(&hub, Rights::default());
    let ids = hub.0.lock().unwrap().audience();
    hub.0.lock().unwrap().slots.last_mut().unwrap().owner = Some(ids[0].clone());
    assert!(hub.toggle(&own, &prefs).is_err());
    let _ = pair(&hub, Rights::default());
    assert!(hub.widen(own.id, &ids[0], &ids).is_err());
    let current = hub.0.lock().unwrap().audience();
    hub.widen(own.id, &ids[0], &current).unwrap();
    assert_eq!(slot(&hub), Some(None));
    // The next press takes it back, as for any other chat.
    hub.toggle(&own, &prefs).unwrap();
    assert_eq!(slot(&hub), None);
}

/// A page that is open shows what its device may do. It must not go on
/// offering what was taken away, or hide what was given.
#[test]
fn a_changed_right_reaches_a_page_that_is_open() {
    use crate::share::panel::Control;
    let mut a = App::new().0;
    a.tabs = vec![room(Connection::OpenAI).2];
    a.active = 0;
    a.share_open();
    a.share_device("telefon", Rights::default(), 0);
    let hub = a.remote.live.hub.clone().unwrap();
    let id = hub.0.lock().unwrap().slots[0].id.clone();
    let get = |path: &str| call(&hub, path, "telefon", "", Value::Null);
    let read = || {
        let Page::Json(body, None) = get(&format!("sessions/{id}")) else {
            panic!()
        };
        serde_json::from_str::<Value>(&body).unwrap()
    };
    let before = read();
    let Page::Events(mut next) = get(&format!("sessions/{id}/events/{}", before["event"])) else {
        panic!()
    };
    assert_eq!(next().unwrap(), "");
    let _ = a.share_control(Control::Allow("telefon".into(), Right::Write));
    assert!(next().unwrap().contains(r#""kind":"reset""#));
    let after = read();
    assert_eq!([&before["write"], &after["write"]], [false, true]);
    // The chat itself is the same: an order that is on its way still counts.
    assert_eq!(before["rev"], after["rev"]);
    // Nobody else is told for a device that is gone.
    let _ = a.share_control(Control::Allow("yok".into(), Right::Write));
    assert_eq!(next().unwrap(), "");
}

#[test]
fn a_turn_in_a_terminal_is_shown_to_its_last_word() {
    use crate::elsewhere::tests::{Terminal, look};
    let log = Terminal::new();
    log.asks("Eski");
    log.says("end_turn", "Eski yanıt");
    let mut a = log.open();
    let hub = Hub::new(&a.tabs, &[a.current().id], &a.prefs).unwrap();
    let all = Rights {
        write: true,
        cancel: true,
        decide: true,
        approve: true,
    };
    let page = |a: &App| {
        hub.sync(a);
        let page = hub.0.lock().unwrap().slots[0].page(all, "x", usize::MAX);
        let last = page["messages"].as_array().unwrap().last().unwrap()["text"].clone();
        (page, last)
    };
    assert_eq!(page(&a).0["busy"], false);

    log.asks("Testleri çalıştır");
    look(&mut a);
    let (now, _) = page(&a);
    assert_eq!(
        (&now["busy"], &now["cancel"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(now["stage"], "Yanıt bekleniyor");
    log.says("end_turn", "Testler geçti, hata yok.");
    look(&mut a);
    let (over, last) = page(&a);
    assert_eq!(
        (&over["busy"], &over["cancel"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(last, "Testler geçti, hata yok.");
}

/// What is hidden leaves the lines as they are, or a list and a code block fall apart.
#[test]
fn a_hidden_word_keeps_the_end_of_its_line() {
    let text = "- /etc/hosts\n- iki\n```sh\ncd /Users/a\n```\nsonra /tmp";
    let safe = "- [gizli]\n- iki\n```sh\ncd [gizli]\n```\nsonra [gizli]";
    assert_eq!(safe_text(text), safe);
    assert_eq!(safe_text("düz\tmetin "), "düz\tmetin ");
}

/// The numbers of the details go along, but no folder and nothing that a tool was given.
#[test]
fn a_page_learns_how_its_chat_stands_without_a_path_or_a_secret() {
    use huddlemux_core::{archive::ledger::Ledger, index::Stats, model::Tokens};
    let mut a = App::new().0;
    a.tabs = vec![room(Connection::Claude).2];
    a.active = 0;
    let stats = Stats {
        tokens: Tokens {
            total: 3_860_200,
            ..Tokens::default()
        },
        usd: 4.873,
        ..Stats::default()
    };
    let t = &mut a.tabs[0];
    t.add_doc(crate::app::Doc::new(false, "Bitti.".into()));
    (t.state.context, t.state.capacity) = (Some(84_000), Some(200_000));
    t.state.model = "claude-opus-5-6".into();
    let tool = |i: u64| (format!("Arac{i}"), i);
    t.book.told = Some(Box::new(Ledger {
        stats,
        tools: [("/Users/local/gizli".into(), 9)]
            .into_iter()
            .chain((1..=30).map(tool))
            .collect(),
        whole: true,
        ..Ledger::default()
    }));
    let hub = Hub::new(&a.tabs, &[12], &a.prefs).unwrap();
    assert!(hub.watched().is_empty(), "nobody looks yet");
    hub.sync(&a);
    let page = || hub.0.lock().unwrap().slots[0].page(Rights::default(), "x", usize::MAX);
    let before = page();
    let facts = &before["facts"];
    assert_eq!(
        facts["context"],
        json!({"used":84_000,"size":200_000,"estimated":true})
    );
    assert_eq!(facts["book"]["stats"][4], 3_860_200);
    assert_eq!(facts["book"]["partial_coverage"], false);
    let tools = facts["book"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 25);
    assert_eq!(tools[24][0], "Diğer");
    let text = before.to_string();
    let dir = a.tabs[0].chat.cwd.to_string_lossy().into_owned();
    assert!(!text.contains(&dir) && !text.contains("gizli\""), "{text}");
    assert!(before["messages"][1]["spend"].is_null());

    // What the answer used comes later, and an order that is on its way still counts.
    a.tabs[0].docs[1].spent = Some(Box::new(crate::ledger::Spent { stats, tools: 3 }));
    hub.sync(&a);
    let after = page();
    assert_eq!(after["messages"][1]["spend"]["tools"], 3);
    assert_eq!(
        (&after["rev"], &after["turn"]),
        (&before["rev"], &before["turn"])
    );
    assert!(after["event"].as_u64() > before["event"].as_u64());
    // Nothing is told again as long as nothing changes.
    hub.0.lock().unwrap().slots[0].looked = None;
    hub.sync(&a);
    assert_eq!(page()["event"], after["event"]);
    a.tabs[0].state.context = Some(90_000);
    hub.0.lock().unwrap().slots[0].looked = None;
    hub.sync(&a);
    let last = hub.0.lock().unwrap().slots[0]
        .ring
        .back()
        .unwrap()
        .1
        .clone();
    assert!(
        last.contains(r#""kind":"facts""#) && last.contains("90000"),
        "{last}"
    );
}

#[test]
fn a_chat_that_a_device_looks_at_is_counted_although_it_is_not_in_view() {
    let mut a = App::new().0;
    let mut own = room(Connection::OpenAI).2;
    own.id = 13;
    let mut shared = room(Connection::Claude).2;
    shared.chat.id = Some("a1".into());
    a.tabs = vec![own, shared];
    a.active = 0;
    a.share_open();
    let _ = a.ledger_follows();
    a.tabs[1].turns_page(false);
    assert!(
        a.tabs[1].book_asked(),
        "not asked for before a device is there"
    );
    a.tabs[1].book = Default::default();
    a.share_device("telefon", Rights::default(), 0);
    let _ = a.ledger_follows();
    a.tabs[1].turns_page(false);
    assert!(!a.tabs[1].book_asked(), "asked for already");
}

#[test]
fn session_countdown_respects_both_idle_and_host_deadlines() {
    let (hub, _, _) = room(Connection::OpenAI);
    let (token, csrf) = pair(&hub, Rights::default());
    hub.deadline(Instant::now() + Duration::from_secs(180));
    hub.0.lock().unwrap().devices.get_mut(&token).unwrap().last -= IDLE - Duration::from_secs(60);
    let remaining = |page| {
        let Page::Json(body, None) = page else {
            panic!()
        };
        serde_json::from_str::<Value>(&body).unwrap()["expires_ms"]
            .as_u64()
            .unwrap()
    };
    assert!(remaining(call(&hub, "state", &token, "", Value::Null)) <= 60_000);
    assert!((120_000..=180_000).contains(&remaining(call(
        &hub,
        "activity",
        &token,
        &csrf,
        json!({})
    ))));
    hub.deadline(Instant::now());
    assert!(matches!(
        call(&hub, "state", &token, "", Value::Null),
        Page::Denied
    ));
}
