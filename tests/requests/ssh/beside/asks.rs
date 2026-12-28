//! Permissions that a sub-agent asks for when its assistant has already answered.
use super::*;

/// A request of the sub-agent, and that it waits for the answer.
fn asks(id: &str, command: &str) -> [String; 2] {
    let request = format!(
        r#"{{"type":"control_request","request_id":"{id}","request":{{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"u{id}","agent_id":"a1","input":{{"command":"{command}"}}}}}}"#
    );
    [request, r#"{"wait":"control_response"}"#.into()]
}
impl Client {
    /// Listens whenever the assistant wants to be heard, until a card stands there. Gives the
    /// revision of its turn, its token and what it says.
    fn card(&mut self, mut revision: u64) -> (u64, String, String) {
        let start = Instant::now();
        loop {
            let rest = format!(r#","revision":{revision},"offset":0"#);
            let (speaks, card) = self.call("poll", &rest, |v| {
                ok(v);
                let v = &v["data"];
                let card = v["permits"].items().first();
                let card =
                    card.map(|p| (p["token"].text().to_owned(), p["detail"].text().to_owned()));
                (v["beside"].text() == "speaks", card)
            });
            if let Some((token, detail)) = card {
                return (revision, token, detail);
            }
            if speaks {
                revision = self.listen(revision).unwrap_or(revision)
            }
            assert!(start.elapsed() < LIMIT, "no card");
            thread::sleep(Duration::from_millis(20))
        }
    }
}

#[test]
fn a_sub_agent_that_goes_on_after_the_answer_can_ask_for_a_permission() {
    let [request, answered] = asks("7", "touch a");
    let f = play(&[
        &[
            BEGUN,
            &agent("task_started", ""),
            &text("Başladı"),
            ASKED,
            &until("go"),
            &request,
            &answered,
            &until("on"),
            &agent("task_notification", r#","status":"completed""#),
            INIT,
            &text("Bitti"),
            OWN,
        ],
        &[BEGUN, &text("Yeni"), ASKED],
    ]);
    let mut c = Client::open(&f, HELLO);
    c.begins("");
    assert_eq!(
        c.sees(1, |s| !s.active),
        seen("works", "Başladı", "Çalışıyor")
    );
    f.go("go");
    let (revision, token, detail) = c.card(1);
    assert_eq!((revision, &*detail), (2, r#"{"command":"touch a"}"#));
    assert_eq!(answers(&f.0), [""; 0], "nobody has said yes yet");
    let yes = format!(r#","revision":2,"token":"{token}","allow":true"#);
    c.call("answer", &yes, ok);
    // The turn of the card is over, and the sub-agent works on in the same program.
    assert_eq!(c.sees(2, |s| !s.active), seen("works", "", "Çalışıyor"));
    let told = answers(&f.0);
    assert!(
        told.len() == 1 && told[0].contains(r#""behavior":"allow""#),
        "{told:?}"
    );
    f.go("on");
    c.sees(2, |s| s.beside == "speaks");
    assert_eq!(c.listen(2), Some(3));
    assert_eq!(c.sees(3, |s| !s.active).text, "Bitti");
    c.tells(3, "devam", "");
    assert_eq!(c.sees(4, |s| !s.active).text, "Yeni");
    assert_eq!(f.starts(), 1);
}

#[test]
fn a_second_sub_agent_that_asks_behind_the_end_of_the_answer_gets_its_card() {
    let ([first, answered], [second, _]) = (asks("7", "touch a"), asks("8", "touch b"));
    let second = second.replace(r#""agent_id":"a1""#, r#""agent_id":"a2""#);
    let f = play(&[&[
        BEGUN,
        &agent("task_started", ""),
        &agent("task_started", "").replace("\"a1\"", "\"a2\""),
        &text("Başladı"),
        &first,
        ASKED,
        &second,
        // The user takes a moment, and all of this is there already.
        r#"{"touch":"said"}"#,
        &answered,
        &answered,
        &agent("task_notification", r#","status":"completed""#),
        &until("never"),
    ]]);
    let mut c = Client::open(&f, HELLO);
    c.begins("");
    let (revision, token, detail) = c.card(1);
    assert_eq!((revision, &*detail), (1, r#"{"command":"touch a"}"#));
    let start = Instant::now();
    while !f.0.join("said").exists() {
        assert!(start.elapsed() < LIMIT, "it says all of it");
        thread::sleep(Duration::from_millis(20))
    }
    thread::sleep(Duration::from_millis(200));
    let yes = |revision: u64, token: &str| {
        format!(r#","revision":{revision},"token":"{token}","allow":true"#)
    };
    c.call("answer", &yes(1, &token), ok);
    c.sees(1, |s| !s.active);
    let (revision, token, detail) = c.card(1);
    assert_eq!((revision, &*detail), (2, r#"{"command":"touch b"}"#));
    c.call("answer", &yes(2, &token), ok);
    let last = c.sees(2, |s| !s.active && s.agents.contains(&"Tamamlandı".into()));
    assert_eq!(last.agents, ["Tamamlandı", "Çalışıyor"]);
    let told = answers(&f.0);
    assert!(told.len() == 2 && told.iter().all(|t| t.contains(r#""behavior":"allow""#)));
}

#[test]
fn the_rules_of_the_user_count_between_two_answers_as_well() {
    let all = [
        asks("1", "cargo check --lib"),
        asks("2", "git push origin main"),
        asks("3", "cargo check; rm a"),
    ];
    let mut scene = vec![BEGUN.into(), agent("task_started", ""), ASKED.into()];
    scene.extend(all.into_iter().flatten());
    let scene: Vec<&str> = scene.iter().map(|row| &**row).collect();
    let f = play(&[&scene]);
    fs::create_dir_all(f.0.join(".huddlemux")).unwrap();
    let rules = r#"{"allow":["cargo check","git push"],"deny":["git push"]}"#;
    fs::write(f.0.join(".huddlemux/command-rules.json"), rules).unwrap();
    let mut c = Client::open(&f, HELLO);
    c.begins("");
    // The first card is the one for the third command.
    let (revision, token, detail) = c.card(1);
    assert_eq!(detail, r#"{"command":"cargo check; rm a"}"#);
    let told = answers(&f.0);
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(told[0].contains(r#""behavior":"allow""#), "{told:?}");
    assert!(told[1].contains(r#""behavior":"deny""#), "{told:?}");
    let no = format!(r#","revision":{revision},"token":"{token}","allow":false"#);
    c.call("answer", &no, ok);
    c.sees(revision, |s| !s.active);
    let told = answers(&f.0);
    assert!(told[2].contains(r#""behavior":"deny""#), "{told:?}");
}

const FULL: &str = r#","mode":"full","plan":false"#;
/// A sub-agent goes on after the answer. The scene waits until Claude Code was told of
/// another mode, `before` the assistant speaks by itself or while it does.
fn freed(before: bool) -> Fixture {
    let (told, go) = (r#"{"wait":"set_permission_mode"}"#, until("go"));
    let done = agent("task_notification", r#","status":"completed""#);
    let (started, begun, ended) = (agent("task_started", ""), text("Başladı"), text("Bitti"));
    let mut scene = vec![BEGUN, &*started, &begun, ASKED];
    scene.extend(before.then_some(told));
    scene.extend([&*go, &done, INIT, &ended]);
    scene.extend((!before).then_some(told));
    scene.push(OWN);
    play(&[&scene, &[BEGUN, ASKED]])
}
impl Fixture {
    /// The modes that Claude Code was told of while it ran.
    fn ruled(&self) -> Vec<String> {
        let wire = fs::read_to_string(self.0.join("wire")).unwrap();
        let rows = wire.lines().filter(|l| l.contains("set_permission_mode"));
        let mode = |line: &str| {
            let v = json::parse(line.as_bytes()).unwrap();
            v["request"]["mode"].text().to_owned()
        };
        rows.map(mode).collect()
    }
}
impl Client {
    /// The mode that counts there.
    fn counts(&mut self, revision: u64) -> String {
        let rest = format!(r#","revision":{revision},"offset":0"#);
        self.call("poll", &rest, |v| v["data"]["rights"].text().to_owned())
    }
    fn picks(&mut self, revision: u64, mode: &str) {
        let rest = format!(r#","revision":{revision},"mode":"{mode}""#);
        self.call("modes", &rest, |v| {
            ok(v);
            assert_eq!(v["data"]["rights"].text(), mode)
        })
    }
    /// Hears the assistant with this mode, and gives the one that counts then.
    fn listens(&mut self, revision: u64, mode: &str) -> String {
        self.sees(revision, |s| s.beside == "speaks");
        self.call("listen", &format!(r#","revision":{revision}{mode}"#), |v| {
            ok(v);
            v["data"]["rights"].text().to_owned()
        })
    }
}

/// In the process of the connection, and in one of its own.
#[test]
fn full_access_that_is_taken_back_after_the_answer_does_not_go_on() {
    for own in ["", &number(1)] {
        let f = freed(true);
        let mut c = Client::open(&f, HELLO);
        c.begins(&format!("{FULL}{own}"));
        c.sees(1, |s| !s.active);
        assert_eq!((c.counts(1), f.ruled()), ("full".into(), vec![]));
        c.picks(1, "ask");
        assert_eq!(c.counts(1), "ask");
        let start = Instant::now();
        while f.ruled() != ["default"] {
            assert!(
                start.elapsed() < LIMIT,
                "the sub-agent works on with full access"
            );
            thread::sleep(Duration::from_millis(20))
        }
        f.go("go");
        // Another window with the chat still shows the mode of before.
        assert_eq!(c.listens(1, r#","mode":"full""#), "ask");
        c.sees(2, |s| !s.active);
        assert_eq!((c.counts(2), f.ruled().len()), ("ask".into(), 1));
        assert_eq!(f.starts(), 1);
    }
}

/// The pick was lost with the connection, or the window is too old to tell its mode.
#[test]
fn an_assistant_that_goes_on_by_itself_is_never_freer_than_the_window_says() {
    for (mode, counts) in [(r#","mode":"provider""#, "provider"), ("", "ask")] {
        let f = freed(false);
        let mut c = Client::open(&f, HELLO);
        c.begins(FULL);
        c.sees(1, |s| !s.active);
        f.go("go");
        assert_eq!(c.listens(1, mode), counts);
        c.sees(2, |s| !s.active);
        assert_eq!(f.ruled(), ["default"], "{counts}");
    }
}
