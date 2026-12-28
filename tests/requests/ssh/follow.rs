//! A chat that a terminal writes, seen from a window on another computer.
use super::*;

/// The folder where Claude Code keeps the chats of the project.
pub(super) struct Terminal(PathBuf);
impl Terminal {
    pub(super) fn new(f: &Fixture) -> Self {
        let folder = f.0.join(".claude/projects/-proje");
        fs::create_dir_all(folder.join("terminal/subagents")).unwrap();
        Self(folder)
    }
    fn write(&self, file: &str, body: &str) {
        let project = self.0.ancestors().nth(3).unwrap().join("proje");
        let cwd = quote(&project.display().to_string());
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.0.join(file));
        writeln!(
            file.unwrap(),
            r#"{{"sessionId":"terminal","cwd":{cwd},{body}}}"#
        )
        .unwrap()
    }
    pub(super) fn asks(&self, file: &str, text: &str) {
        let text = quote(text);
        self.write(
            file,
            &format!(r#""type":"user","message":{{"role":"user","content":{text}}}"#),
        )
    }
    pub(super) fn says(&self, file: &str, stop: &str, text: &str) {
        let text = quote(text);
        self.write(file, &format!(r#""type":"assistant","message":{{"role":"assistant","stop_reason":"{stop}","content":[{{"type":"text","text":{text}}}]}}"#))
    }
}
pub(super) const CHAT: &str = "terminal.jsonl";
pub(super) const HELLO: &str = r#","features":["asks"]"#;

impl Terminal {
    /// It thinks, runs a command and gets its output.
    fn works(&self, id: &str, command: &str, output: &str) {
        let (command, output) = (quote(command), quote(output));
        self.write(CHAT, &format!(r#""type":"assistant","message":{{"role":"assistant","model":"claude-opus-5-6","stop_reason":"tool_use","content":[{{"type":"thinking","thinking":"Önce {id} gerekiyor."}}]}}"#));
        self.write(CHAT, &format!(r#""type":"assistant","message":{{"role":"assistant","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"{id}","name":"Bash","input":{{"command":{command}}}}}]}}"#));
        self.write(CHAT, &format!(r#""type":"user","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","content":{output}}}]}}"#))
    }
}

/// What came, how the turn stands, and the sub-agents if there is news of them.
pub(super) type News = (Vec<(bool, String)>, String, Option<Vec<String>>);
impl Client {
    pub(super) fn finds(&mut self) {
        self.key = self.call("list", r#","query":"""#, |v| {
            v["data"]["sessions"].items()[0]["key"].number().unwrap()
        })
    }
    pub(super) fn reads(&mut self, more: &str) -> (usize, bool) {
        let rest = format!(r#","revision":0,"before":""{more}"#);
        self.call("read", &rest, |v| {
            ok(v);
            (
                v["data"]["messages"].items().len(),
                v["data"]["follow"].yes() && v["data"]["page"].yes(),
            )
        })
    }
    pub(super) fn follows(&mut self, more: &str) -> News {
        self.call("follow", &format!(r#","revision":0{more}"#), |v| {
            ok(v);
            let v = &v["data"];
            let messages = v["reply"]["messages"].items().iter();
            let agents = v["agents"].items().iter();
            (
                messages
                    .map(|m| (m["user"].yes(), m["text"].text().to_owned()))
                    .collect(),
                v["state"].text().to_owned(),
                v["agents"].exists().then(|| {
                    agents
                        .map(|a| format!("{}: {}", a["title"].text(), a["status"].text()))
                        .collect()
                }),
            )
        })
    }
}
fn nothing() -> News {
    (vec![], String::new(), None)
}

#[test]
fn reopening_a_read_only_codex_chat_reports_an_abort_before_any_output() {
    let f = Fixture::new(LINES);
    let folder = f.0.join(".codex/sessions");
    fs::create_dir_all(&folder).unwrap();
    let cwd = quote(&f.0.join("proje").display().to_string());
    let log = format!(
        r#"{{"type":"session_meta","payload":{{"id":"0198ab77-abcd-4d00-9876-123456789012","cwd":{cwd},"source":"cli"}}}}
{{"type":"event_msg","payload":{{"type":"task_started","turn_id":"a"}}}}
{{"type":"event_msg","payload":{{"type":"item_completed","turn_id":"a","item":{{"type":"UserMessage","content":[{{"type":"text","text":"devam"}}]}}}}}}
{{"type":"event_msg","payload":{{"type":"turn_aborted","turn_id":"a","reason":"interrupted"}}}}
"#
    );
    fs::write(folder.join("rollout-a.jsonl"), log).unwrap();
    let mut client = Client::open(&f, HELLO);
    client.call("grant", r#","write":false"#, ok);
    client.finds();
    let read = r#","revision":0,"before":"","steps":"names""#;
    let stamp = client.call("read", read, |v| {
        ok(v);
        let rows = v["data"]["entries"].items();
        assert_eq!(rows.len(), 2);
        assert!(rows[0]["user"].yes());
        assert_eq!(rows[0]["text"].text(), "devam");
        assert!(rows[1]["stopped"].yes() && !rows[1]["text"].exists());
        v["data"]["stamp"].text().to_owned()
    });
    // The pages of older programs are read again.
    let oldest = stamp.strip_prefix("c3:").unwrap();
    let old = format!("c2:{oldest}");
    for (sent, unchanged) in [(oldest, false), (&old, false), (&stamp, true)] {
        client.call("read", &format!(r#"{read},"stamp":{}"#, quote(sent)), |v| {
            ok(v);
            assert_eq!(v["data"]["unchanged"].yes(), unchanged);
            if !unchanged {
                assert!(v["data"]["entries"].items()[1]["stopped"].yes());
            }
        });
    }
}

#[test]
fn a_chat_that_is_opened_names_the_effort_of_its_last_answer() {
    let f = Fixture::new(LINES);
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.write(CHAT, r#""type":"assistant","effort":"max","message":{"role":"assistant","model":"claude-opus-5-6","stop_reason":"end_turn","content":[{"type":"text","text":"Eski yanıt"}]}"#);
    let g = Fixture::new(LINES);
    let folder = g.0.join(".codex/sessions");
    fs::create_dir_all(&folder).unwrap();
    let cwd = quote(&g.0.join("proje").display().to_string());
    let rows = format!(
        r#"{{"type":"session_meta","payload":{{"id":"0198ab77-abcd-4d00-9876-123456789012","cwd":{cwd},"source":"cli"}}}}
{{"type":"turn_context","payload":{{"turn_id":"a","cwd":{cwd},"model":"gpt-6.2-sol","effort":"xhigh"}}}}
{{"type":"event_msg","payload":{{"type":"user_message","message":"devam"}}}}
{{"type":"event_msg","payload":{{"type":"agent_message","message":"Tamam"}}}}
"#
    );
    fs::write(folder.join("rollout-a.jsonl"), rows).unwrap();
    for (f, effort) in [(&f, "max"), (&g, "xhigh")] {
        let mut client = Client::open(f, HELLO);
        client.call("grant", r#","write":false"#, ok);
        client.finds();
        let read = r#","revision":0,"before":"","steps":"names""#;
        let stamp = client.call("read", read, |v| {
            ok(v);
            assert_eq!(v["data"]["effort"].text(), effort);
            v["data"]["stamp"].text().to_owned()
        });
        // Also when the window has the page already.
        client.call(
            "read",
            &format!(r#"{read},"stamp":{}"#, quote(&stamp)),
            |v| {
                assert!(v["data"]["unchanged"].yes());
                assert_eq!(v["data"]["effort"].text(), effort);
            },
        );
    }
}

#[test]
fn a_window_sees_what_a_terminal_there_does() {
    let f = Fixture::new(LINES);
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.says(CHAT, "end_turn", "Eski yanıt");
    let mut client = Client::open(&f, HELLO);
    client.call("grant", r#","write":false"#, ok);
    client.finds();

    // An older window does not ask for it, and nothing changes for it.
    assert_eq!(client.reads(""), (2, false));
    // A cached page may resume following without an explicit registration.
    assert_eq!(client.follows(""), nothing());
    log.asks(CHAT, "Önbellekten sürdür");
    let news = client.follows("");
    assert_eq!(news.0, vec![(true, "Önbellekten sürdür".into())]);
    log.says(CHAT, "end_turn", "Hazır");

    assert_eq!(client.reads(r#","follow":true"#), (4, true));
    assert_eq!(client.follows(""), nothing());
    log.asks(CHAT, "Paketleri incele");
    log.says(CHAT, "tool_use", "Bakıyorum.");
    let about = r#"{"agentType":"Explore","description":"Kargo paketi"}"#;
    fs::write(log.0.join("terminal/subagents/agent-a1.meta.json"), about).unwrap();
    let agent = "terminal/subagents/agent-a1.jsonl";
    log.asks(agent, "Bak");
    let told = vec![
        (true, "Paketleri incele".to_owned()),
        (false, "Bakıyorum.".to_owned()),
    ];
    let rows = |state: &str| Some(vec![format!("Kargo paketi: {state}")]);
    assert_eq!(client.follows(""), (told, "runs".into(), rows("Çalışıyor")));
    assert_eq!(client.follows(""), nothing());

    log.says(CHAT, "end_turn", "Biri sürüyor.");
    let told = vec![(false, "Biri sürüyor.".to_owned())];
    assert_eq!(client.follows(""), (told, "done".into(), None));
    log.says(agent, "end_turn", "Tamam");
    let (told, state, agents) = client.follows("");
    assert!(told.is_empty() && state.is_empty());
    assert_eq!(agents, rows("Tamamlandı"));

    // After a turn of Ortak only what comes next is new.
    log.asks(CHAT, "Ortak’ın sorusu");
    assert_eq!(client.follows(r#","behind":true"#), nothing());
    log.says(CHAT, "end_turn", "Ortak’ın yanıtı");
    assert_eq!(client.follows(""), nothing());
    log.asks(CHAT, "Terminalden");
    let told = vec![(true, "Terminalden".to_owned())];
    assert_eq!(client.follows("").0, told);
}

#[test]
fn a_first_turn_that_runs_is_left_to_the_follow() {
    let f = Fixture::new(LINES);
    let log = Terminal::new(&f);
    log.asks(CHAT, "İlk soru");
    let mut client = Client::open(&f, HELLO);
    client.finds();
    let told = vec![(true, "İlk soru".to_owned())];
    for _ in 0..2 {
        assert_eq!(client.reads(r#","follow":true"#), (0, true));
        assert_eq!(client.follows(""), (told.clone(), "runs".into(), None));
    }
}

#[test]
fn a_long_turn_is_told_in_parts_and_nothing_of_it_is_lost() {
    let f = Fixture::new(LINES);
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.says(CHAT, "end_turn", "Eski yanıt");
    log.asks(CHAT, "Uzun iş");
    let word = |n: usize| match n {
        // Together they are too long for one answer.
        150..154 => format!("{n} {}", "a".repeat(90_000)),
        _ => format!("{n}"),
    };
    for n in 0..220 {
        log.says(CHAT, "tool_use", &word(n))
    }
    let about = r#"{"agentType":"Explore","description":"Kargo paketi"}"#;
    fs::write(log.0.join("terminal/subagents/agent-a1.meta.json"), about).unwrap();
    log.asks("terminal/subagents/agent-a1.jsonl", "Bak");
    let mut client = Client::open(&f, HELLO);
    client.finds();
    assert_eq!(client.reads(r#","follow":true"#), (2, true));

    let (mut all, mut parts) = (Vec::new(), 0);
    let agents = loop {
        let (told, state, agents) = client.follows("");
        parts += 1;
        assert!(told.len() <= 100 && state == "runs");
        all.extend(told);
        if agents.is_some() {
            break agents;
        }
        assert!(parts < 9);
    };
    // They come with the end of what is known.
    assert_eq!(agents.unwrap(), ["Kargo paketi: Çalışıyor"]);
    let whole = (0..220).map(|n| (false, word(n)));
    let whole: Vec<_> = std::iter::once((true, "Uzun iş".to_owned()))
        .chain(whole)
        .collect();
    assert!(all == whole && parts == 3, "{} in {parts}", all.len());

    // Whole turns that came meanwhile end where they ended.
    log.says(CHAT, "end_turn", "Bitti");
    for n in 0..60 {
        log.asks(CHAT, &format!("Soru {n}"));
        log.says(CHAT, "end_turn", &format!("Yanıt {n}"))
    }
    log.asks(CHAT, "Son");
    let (told, state, _) = client.follows("");
    assert_eq!((told.len(), state.as_str()), (100, "runs"));
    let (told, state, _) = client.follows("");
    assert_eq!((told.len(), state.as_str()), (22, "runs"));
    assert_eq!(told[21], (true, "Son".to_owned()));
    assert_eq!(client.follows(""), nothing());
}

/// One entry in a line: whose it is, what it is and what it says.
fn line(e: &Value<'_>) -> String {
    let step = &e["step"];
    if step.exists() {
        let (id, input, output) = (&step["id"], &step["input"], &step["output"]);
        let status = step["status"].text();
        return format!("{} {status}: {}|{}", id.text(), input.text(), output.text());
    }
    let (who, thought) = (e["user"].yes(), e["thought"].text());
    match thought.is_empty() {
        true => format!("{} {}", if who { "S" } else { "Y" }, e["text"].text()),
        false => format!("D {thought}"),
    }
}
/// The entries of an answer, where the page before it ends, and how the turn stands.
fn entries(client: &mut Client, op: &str, rest: &str) -> (Vec<String>, String, String) {
    client.call(op, &format!(r#","revision":0{rest}"#), |v| {
        ok(v);
        let v = &v["data"];
        let reply = if op == "read" { v } else { &v["reply"] };
        assert!(
            reply["messages"].items().is_empty(),
            "nothing stands there twice"
        );
        (
            v["entries"].items().iter().map(line).collect(),
            reply["older"].text().to_owned(),
            v["state"].text().to_owned(),
        )
    })
}
#[test]
fn a_window_that_asks_sees_the_thoughts_the_commands_and_what_came_back() {
    let f = Fixture::new(LINES);
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.works("t1", "make --token=abc", "42 geçti");
    log.says(CHAT, "end_turn", "Eski yanıt");
    log.asks(CHAT, "Yeni");
    log.works("t2", "ls", "a.rs");
    let mut client = Client::open(&f, HELLO);
    client.finds();
    // Nobody who does not ask hears of a step.
    let plain = client.call("read", r#","revision":0,"before":"""#, |v| {
        v["data"].encode()
    });
    for held in ["entries", "abc", "geçti", "gerekiyor", "step"] {
        assert!(!plain.contains(held), "{held}: {plain}")
    }
    for (steps, first, second) in [
        ("names", "t1 Tamamlandı: |", "t2 Tamamlandı: |"),
        (
            "short",
            "t1 Tamamlandı: make --token=abc|42 geçti",
            "t2 Tamamlandı: ls|a.rs",
        ),
        (
            "full",
            "t1 Tamamlandı: make --token=abc|42 geçti",
            "t2 Tamamlandı: ls|a.rs",
        ),
    ] {
        let ask = format!(r#","steps":"{steps}""#);
        let read = format!(r#"{ask},"before":"","follow":true"#);
        let (page, older, _) = entries(&mut client, "read", &read);
        let old = ["S Eski", "D Önce t1 gerekiyor.", first, "Y Eski yanıt"];
        assert_eq!(
            (page.as_slice(), older.as_str()),
            (&old.map(String::from)[..], "")
        );
        // The turn that runs is left to the follow, and nothing of it is missing.
        let (told, _, state) = entries(&mut client, "follow", &ask);
        assert_eq!(told, ["S Yeni", "D Önce t2 gerekiyor.", second]);
        assert_eq!(state, "runs");
    }
    log.write(CHAT, r#""type":"assistant","message":{"role":"assistant","stop_reason":"tool_use","content":[{"type":"tool_use","id":"t3","name":"Bash","input":{"command":"sleep 9"}}]}"#);
    let full = r#","steps":"full""#;
    let next = |client: &mut Client| entries(client, "follow", full).0;
    assert_eq!(next(&mut client), ["t3 Çalışıyor: sleep 9|"]);
    log.write(CHAT, r#""type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t3","content":"uyandı"}]}"#);
    assert_eq!(next(&mut client), ["t3 Tamamlandı: sleep 9|uyandı"]);
    log.says(CHAT, "end_turn", "Bitti");
    let (told, _, state) = entries(&mut client, "follow", full);
    assert_eq!((told, state.as_str()), (vec!["Y Bitti".to_owned()], "done"));
    // One that asks no more gets the messages again.
    log.asks(CHAT, "Son");
    assert_eq!(client.follows("").0, [(true, "Son".to_owned())]);
}
#[test]
fn a_long_history_with_its_steps_comes_page_by_page_without_a_gap() {
    let f = Fixture::new(LINES);
    let log = Terminal::new(&f);
    let mut whole = Vec::new();
    // More than one window of the log, one page of rows and one answer in bytes.
    for turn in 0..2 {
        log.asks(CHAT, &format!("Soru {turn}"));
        whole.push(format!("S Soru {turn}"));
        for n in 0..110 {
            let (id, output) = (
                format!("t{turn}-{n}"),
                format!("{n} {}", "\"x".repeat(3300)),
            );
            log.works(&id, "make", &output);
            whole.push(format!("D Önce {id} gerekiyor."));
            whole.push(format!("{id} Tamamlandı: make|{output}"))
        }
        log.says(CHAT, "end_turn", &format!("Yanıt {turn}"));
        whole.push(format!("Y Yanıt {turn}"))
    }
    log.asks(CHAT, "Süren");
    let mut client = Client::open(&f, HELLO);
    client.finds();
    let (mut all, mut pages, mut older) = (Vec::new(), 0, String::new());
    loop {
        let ask = format!(r#","steps":"full","before":"{older}","follow":true"#);
        let (mut page, next, _) = entries(&mut client, "read", &ask);
        assert!(page.len() <= 400);
        page.append(&mut all);
        (all, older, pages) = (page, next, pages + 1);
        if older.is_empty() {
            break;
        }
        assert!(pages < 40);
    }
    assert!(all == whole, "{} of {} in {pages}", all.len(), whole.len());
    let (told, _, state) = entries(&mut client, "follow", r#","steps":"full""#);
    assert_eq!((told, state.as_str()), (vec!["S Süren".to_owned()], "runs"));
}
/// An answer that this window has asked for: each step once, and again when it has changed.
#[test]
fn the_steps_of_an_own_turn_come_whole_and_not_with_every_question() {
    let f = Fixture::new(
        r#"{"type":"system","subtype":"init","session_id":"demo","model":"claude-opus-5-6"}
{"type":"assistant","session_id":"demo","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"make --token=abc"}}]}}
{"type":"control_request","request_id":"1","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"t1","input":{"command":"make --token=abc"}}}
?
{"type":"user","session_id":"demo","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"42 geçti"}]}}
{"type":"result","subtype":"success","session_id":"demo","result":"Bitti"}"#,
    );
    let mut c = Client::open(&f, HELLO);
    c.ask("claude", "");
    let (token, _) = c.permit();
    let plain = c.poll(|v| (v["entries"].exists(), v["tools"].encode()));
    assert!(!plain.0 && !plain.1.contains("abc"), "{}", plain.1);
    let mut ask = |seen: u64| {
        let rest = format!(r#","revision":1,"offset":0,"steps":"full","seen":{seen}"#);
        c.call("poll", &rest, |v| {
            ok(v);
            let v = &v["data"];
            let step = |e: &Value<'_>| {
                let t = &e["step"];
                let (input, output) = (t["input"].text(), t["output"].text());
                format!("{input}|{output}")
            };
            let steps: Vec<_> = v["entries"].items().iter().map(step).collect();
            (steps, v["told"].number::<u64>().unwrap())
        })
    };
    let (steps, seen) = ask(0);
    assert_eq!(steps, ["make --token=abc|"]);
    assert!(ask(seen).0.is_empty());
    assert!(c.answer(&token, r#""allow":true"#));
    c.end();
    let rest = format!(r#","revision":1,"offset":0,"steps":"full","seen":{seen}"#);
    let last = c.call("poll", &rest, |v| v["data"]["entries"].encode());
    assert!(
        last.contains("make --token=abc") && last.contains("42 geçti"),
        "{last}"
    );
}

/// Ortak in a terminal over there, which lets others look on.
struct Live(Child, Option<ChildStdin>);
impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Live {
    fn new(f: &Fixture) -> Self {
        let mut child = f
            .command(env!("CARGO_BIN_EXE_huddlemux"))
            .args(["new", "claude"])
            .env("HUDDLEMUX_LIVE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        Self(child, input)
    }
}
/// The steps of an own terminal go to the window that asks for them, and to no other.
#[test]
fn a_terminal_of_ortak_there_tells_its_steps_as_well() {
    // The name of a socket has to be short, which the usual folder is not on a Mac.
    let f = Fixture::at(
        "/tmp".as_ref(),
        r#"{"type":"system","subtype":"init","session_id":"demo","model":"claude-opus-5-6"}
{"type":"assistant","session_id":"demo","message":{"content":[{"type":"text","text":"Derliyorum."}]}}
{"type":"assistant","session_id":"demo","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"make --token=abc"}}]}}
{"type":"user","session_id":"demo","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"42 geçti"}]}}
{"type":"result","subtype":"success","session_id":"demo","result":"Bitti"}"#,
    );
    let mut c = Client::open(&f, HELLO);
    let mut live = Live::new(&f);
    writeln!(live.1.as_mut().unwrap(), "Testleri çalıştır").unwrap();
    let start = Instant::now();
    let tag = loop {
        let found = c.call("list", r#","query":"""#, |v| {
            let row = v["data"]["sessions"].items().first()?;
            let tag = row["terminal"].text().to_owned();
            (!tag.is_empty()).then(|| (row["key"].number().unwrap(), tag))
        });
        if let Some((key, tag)) = found {
            c.key = key;
            break tag;
        }
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    };
    let mut watch = |more: &str| loop {
        let rest = format!(r#","revision":0,"terminal":"{tag}","turn":0,"offset":0{more}"#);
        let (done, text) = c.call("watch", &rest, |v| {
            ok(v);
            (v["data"]["done"].yes(), v["data"].encode())
        });
        if done {
            break text;
        }
        assert!(start.elapsed() < LIMIT);
        thread::sleep(Duration::from_millis(20))
    };
    let plain = watch("");
    assert!(plain.contains("Testleri çalıştır") && !plain.contains("entries"));
    let whole = watch(r#","steps":"full","seen":0"#);
    for word in ["make --token=abc", "42 geçti"] {
        assert!(!plain.contains(word), "{plain}");
        assert!(whole.contains(word), "{whole}");
    }
    // Nothing of it lies on the disk, and the channels go with the terminal.
    let own = f.0.join(".huddlemux");
    let found = Command::new("grep")
        .args(["-rl", "42 geçti"])
        .arg(&own)
        .output();
    assert!(found.unwrap().stdout.is_empty());
    let channels = || fs::read_dir(own.join("live")).unwrap().count();
    assert_eq!(channels(), 2);
    drop(live.1.take());
    assert!(live.0.wait().unwrap().success());
    assert_eq!(channels(), 0);
    let rest = format!(r#","revision":0,"terminal":"{tag}","turn":1,"offset":0,"steps":"full""#);
    assert!(c.call("watch", &rest, |v| v["data"]["closed"].yes()));
}

/// What the window is told of a sub-agent: the entries, and whether there is a log.
fn aide(client: &mut Client, rest: &str) -> (Vec<String>, bool) {
    of_crew(client, &format!(r#","revision":0,"there":true{rest}"#))
}
fn of_crew(client: &mut Client, rest: &str) -> (Vec<String>, bool) {
    client.call("aide", rest, |v| {
        ok(v);
        let v = &v["data"];
        assert_eq!(v["agent"]["title"].text(), "Kargo paketi");
        let row = |e: &Value<'_>| {
            let who = if e["user"].yes() { "soru" } else { "yanıt" };
            let step = &e["step"];
            match step.exists() {
                true => format!("adım {} {}", step["kind"].text(), step["detail"].text()),
                false => format!("{who} {}", e["text"].text()),
            }
        };
        let entries = v["entries"].items().iter().map(row).collect();
        (entries, !v["none"].yes())
    })
}
#[test]
fn a_sub_agent_is_read_in_the_first_turn_of_a_new_chat() {
    let f = Fixture::new(
        r#"{"type":"system","subtype":"init","session_id":"terminal","model":"claude-x"}
{"type":"system","subtype":"task_started","session_id":"terminal","task_id":"a1","task_type":"local_agent","description":"Kargo paketi"}
{"type":"control_request","request_id":"1","request":{"subtype":"can_use_tool","tool_name":"Bash","tool_use_id":"u1","input":{"command":"ls"}}}
?
{"type":"result","subtype":"success","session_id":"terminal","result":"Bitti"}"#,
    );
    let log = Terminal::new(&f);
    let mut client = Client::open(&f, HELLO);
    client.ask("claude", "");
    let (token, _) = client.permit();
    let rest = r#","revision":1,"agent":1,"first":true"#;
    assert_eq!(of_crew(&mut client, rest), (vec![], false));
    log.asks(CHAT, "dene");
    log.asks("terminal/subagents/agent-a1.jsonl", "Kargoya bak");
    let told = vec!["soru Kargoya bak".to_owned()];
    assert_eq!(of_crew(&mut client, rest), (told, true));
    // The client hears the name of the chat before the turn ends, so that a message can wait.
    let session = |v: &Value<'_>| v["session"].text().to_owned();
    assert_eq!(client.poll(session), "terminal");
    assert!(client.answer(&token, r#""allow":false"#));
    client.end();
    assert_eq!(client.poll(session), "terminal");
}
#[test]
fn a_window_reads_what_a_sub_agent_there_did() {
    let f = Fixture::new(LINES);
    let log = Terminal::new(&f);
    log.asks(CHAT, "Eski");
    log.says(CHAT, "end_turn", "Eski yanıt");
    let mut client = Client::open(&f, HELLO);
    client.finds();
    client.reads(r#","follow":true"#);
    log.asks(CHAT, "Paketleri incele");
    log.says(CHAT, "tool_use", "Bakıyorum.");
    let about = r#"{"agentType":"Explore","description":"Kargo paketi"}"#;
    fs::write(log.0.join("terminal/subagents/agent-a1.meta.json"), about).unwrap();
    let agent = "terminal/subagents/agent-a1.jsonl";
    log.asks(agent, "Kargoya bak");
    log.write(agent, r#""isSidechain":true,"type":"assistant","message":{"role":"assistant","stop_reason":"tool_use","content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cat gizli.txt --token=abc"}}]}"#);
    // Nothing is known of a row that was not told.
    let refused = |v: &Value<'_>| v["error"].exists();
    assert!(client.call("aide", r#","revision":0,"there":true,"agent":7"#, refused));
    client.follows("");
    for bad in [r#""../terminal""#, "7", "null"] {
        let rest = format!(r#","revision":0,"there":true,"agent":{bad}"#);
        assert!(client.call("aide", &rest, refused), "{bad}");
    }
    let (told, known) = aide(&mut client, r#","agent":1,"first":true"#);
    assert!(known && told[0] == "soru Kargoya bak" && told.len() == 2);
    assert!(told[1].starts_with("adım Bash") && !told[1].contains("abc"));
    assert_eq!(aide(&mut client, r#","agent":1"#), (vec![], true));
    log.says(agent, "end_turn", "Kargo tamam");
    let news = vec!["yanıt Kargo tamam".to_owned()];
    assert_eq!(aide(&mut client, r#","agent":1"#), (news, true));
    // Whoever opens it again gets all of it.
    assert_eq!(aide(&mut client, r#","agent":1,"first":true"#).0.len(), 3);
    let whole = r#","there":true,"agent":1,"first":true,"steps":"full""#;
    let whole = client.call("aide", &format!(r#","revision":0{whole}"#), |v| {
        v["data"]["entries"]
            .items()
            .iter()
            .map(line)
            .collect::<Vec<_>>()
    });
    assert_eq!(whole[1], "t1 Çalışıyor: cat gizli.txt --token=abc|");
}

#[test]
fn a_read_only_window_follows_codex_children_and_opens_their_details_by_number() {
    let f = Fixture::new(LINES);
    let folder = f.0.join(".codex/sessions/2026/01/01");
    fs::create_dir_all(&folder).unwrap();
    let cwd = quote(&f.0.join("proje").display().to_string());
    let parent = format!(
        r#"{{"type":"session_meta","payload":{{"id":"root","cwd":{cwd},"source":"cli"}}}}
{{"type":"event_msg","payload":{{"type":"task_started"}}}}
{{"type":"event_msg","payload":{{"type":"user_message","message":"dene"}}}}
"#
    );
    fs::write(folder.join("rollout-root.jsonl"), parent).unwrap();
    let mut client = Client::open(&f, HELLO);
    client.call("grant", r#","write":false"#, ok);
    client.finds();
    client.reads(r#","follow":true"#);
    assert_eq!(client.follows("").1, "runs");

    let child = folder.join("rollout-child.jsonl");
    let log = r#"{"type":"session_meta","payload":{"id":"child","source":{"subagent":{"thread_spawn":{"parent_thread_id":"root","agent_nickname":"Kargo paketi"}}}}}
{"type":"event_msg","payload":{"type":"task_started"}}
{"type":"event_msg","payload":{"type":"user_message","message":"Kargoya bak"}}
{"type":"token_usage_record","payload":{"thread_id":"child","usage":{"total_tokens":130}}}
"#;
    fs::write(&child, log).unwrap();
    fs::write(
        folder.join("rollout-other.jsonl"),
        log.replace("root", "elsewhere").replace("child", "other"),
    )
    .unwrap();
    client.call("follow", r#","revision":0"#, |v| {
        ok(v);
        let rows = v["data"]["agents"].items();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["number"].number::<u64>(), Some(1));
        assert_eq!(rows[0]["tokens"].number::<u64>(), Some(130));
        assert!(!v.encode().contains("Kargoya bak"));
        assert!(!v.encode().contains("child"));
    });
    assert_eq!(client.follows(""), nothing());
    assert_eq!(
        aide(&mut client, r#","agent":1,"first":true"#),
        (vec!["soru Kargoya bak".into()], true)
    );
    let mut file = fs::OpenOptions::new().append(true).open(child).unwrap();
    writeln!(
        file,
        r#"{{"type":"event_msg","payload":{{"type":"turn_complete"}}}}"#
    )
    .unwrap();
    assert_eq!(
        client.follows("").2,
        Some(vec!["Kargo paketi: Tamamlandı".into()])
    );
}
