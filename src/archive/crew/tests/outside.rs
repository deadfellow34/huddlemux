use super::*;
use crate::{
    accounts::tests::Place,
    agents::Status::{self, *},
    archive::{
        follow::{
            Follow,
            tests::{ago, answers, asks, text},
        },
        story::tests::chat,
    },
    json::quote,
};
use std::{
    io::Write,
    sync::atomic::{AtomicUsize, Ordering},
};

/// A chat of Claude Code, and the logs of Codex on the same computer.
struct Disk(Place);
impl Disk {
    fn new() -> Self {
        // Two tests can begin at the same moment.
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let nth = NEXT.fetch_add(1, Ordering::Relaxed);
        Self(Place::new(&format!("outside-{nth}")))
    }
    fn add(&self, path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::OpenOptions::new().create(true).append(true).open(path);
        file.unwrap().write_all(text.as_bytes()).unwrap()
    }
    fn log(&self) -> PathBuf {
        self.0.dir.join("a.jsonl")
    }
    fn chat(&self, text: &str) {
        self.add(&self.log(), text)
    }
    fn run(&self, id: &str) -> PathBuf {
        let (y, m, d) = time::civil(time::day(time::now()));
        let day = format!("codex/sessions/{y:04}/{m:02}/{d:02}/rollout-{id}.jsonl");
        self.0.dir.join(day)
    }
    /// A log of Codex that was begun so many seconds ago.
    fn begins(&self, id: &str, seconds: i64, dir: &str, by: &str) {
        let at = ago(seconds);
        let head = format!(
            r#"{{"timestamp":"{at}","type":"session_meta","payload":{{"id":"{id}","timestamp":"{at}","cwd":"{dir}","originator":"{by}","source":"exec","thread_source":"user"}}}}"#
        );
        self.add(&self.run(id), &(head + "\n"));
        self.goes_on(id, seconds, r#"{"type":"task_started","turn_id":"t"}"#)
    }
    fn goes_on(&self, id: &str, seconds: i64, event: &str) {
        let at = ago(seconds);
        let row = format!(r#"{{"timestamp":"{at}","type":"event_msg","payload":{event}}}"#);
        self.add(&self.run(id), &(row + "\n"))
    }
    fn follow(&self) -> Follow {
        Follow::open(&self.log(), &chat(Connection::Claude)).unwrap()
    }
}
const OVER: &str = r#"{"type":"task_complete","turn_id":"t"}"#;
const LAUNCH: &str = r#"foreach ($a in 'ses-duzeni','harita') { bash baslat.sh $a }"#;

fn step(seconds: i64, id: &str, tool: &str, command: &str) -> String {
    let command = quote(command);
    let call = format!(
        r#"{{"type":"tool_use","id":"{id}","name":"{tool}","input":{{"command":{command}}}}}"#
    );
    answers(seconds, "tool_use", &call)
}
fn result(seconds: i64, id: &str) -> String {
    let at = ago(seconds);
    let part = format!(r#"{{"type":"tool_result","tool_use_id":"{id}","content":"0"}}"#);
    format!("{{\"type\":\"user\",\"timestamp\":\"{at}\",\"message\":{{\"content\":[{part}]}}}}\n")
}
fn rows(follow: &mut Follow) -> Option<Vec<(String, Status)>> {
    let _ = follow.read().unwrap();
    let rows = follow.crew()?;
    Some(rows.into_iter().map(|a| (a.title, a.status)).collect())
}
fn names(command: &str, dir: &str) -> bool {
    let call = format!(
        r#"{{"type":"tool_use","id":"t","input":{{"command":{}}}}}"#,
        quote(command)
    );
    let step = Step::read(&json::parse(call.as_bytes()).unwrap(), 0).unwrap();
    step.names(&Begun {
        path: PathBuf::new(),
        id: "r".into(),
        cwd: dir.into(),
        here: dir == "/isler/oyun",
        near: near(Path::new(dir), Path::new("/isler/oyun")),
        at: 0,
    })
}

#[test]
fn a_step_names_a_whole_folder_and_not_a_part_of_another_name() {
    assert!(names(LAUNCH, "/ajanlar/harita") && names(LAUNCH, "/ajanlar/Ses-Duzeni"));
    assert!(!names(LAUNCH, "/ajanlar/ses") && !names(LAUNCH, "/ajanlar/duzeni"));
    assert!(names("cd /ajanlar/kule && codex exec -", "/ajanlar/kule"));
    // Every command runs in the folder of the chat, so that says nothing.
    assert!(!names("cd /isler/oyun && npm test", "/isler/oyun"));
    assert!(names("codex.exe exec 'Testleri yaz'", "/isler/oyun"));
    assert!(!names("exec codex", "/isler/oyun"));
    assert!(!names("ls src ab", "/isler/ab"), "too short");
}

#[test]
fn an_everyday_command_claims_no_run_of_somebody_else() {
    for (command, dir) in [
        ("npm test", "/baska/test"),
        ("NODE_ENV=test npm test", "/baska/test"),
        ("cd /isler/oyun && npm test", "/baska/oyun"),
        ("cd /isler/oyun && npm test", "/baska/test"),
        ("cd /isler/oyun && bash baslat.sh", "/baska/oyun"),
        (r"cd E:\isler\oyun; npm test", r"E:\baska\oyun"),
        ("cd /ajanlar/kule && codex exec -", "/baska/kule"),
        ("bash kur.sh src/oyun", "/baska/oyun"),
        ("git checkout oyun", "/baska/oyun"),
        ("python3 -m pytest oyun", "/baska/oyun"),
        ("bash -c 'cd /isler/oyun; make test'", "/baska/test"),
        ("rg 'kale|oyun' src | head", "/baska/oyun"),
        ("cat notlar/oyun.md", "/baska/oyun"),
    ] {
        assert!(!names(command, dir), "{command} in {dir}");
    }
    // Beside the folder of the chat and below it even that is a sign.
    assert!(names("npm test", "/isler/test") && names("npm test", "/isler/oyun/a/test"));
}

#[test]
fn a_script_is_followed_into_the_folder_that_it_was_given() {
    let agent = r"E:\Is_Klasoru\ilk-ajan";
    for (command, dir) in [
        (r"powershell -File E:\Is_Klasoru\baslat.ps1 ilk-ajan", agent),
        ("cd /e/Is_Klasoru && ./baslat.sh ilk-ajan", agent),
        ("cd /e/Is_Klasoru && make ilk-ajan", agent),
        ("cd e:/is_klasoru/Ilk-Ajan && npm start", agent),
        (
            r"Start-Process codex -WorkingDirectory 'E:\Is_Klasoru\ilk-ajan'",
            agent,
        ),
        ("cd ilk-ajan && bash ../baslat.sh", agent),
        (r#"$KOK = 'E:\x'; make -C "$KOK"/ilk-ajan"#, agent),
        (r"make -C $env:USERPROFILE\ilk-ajan", agent),
        ("bash baslat.sh harita", "/ajanlar/harita"),
        ("python3 baslat.py harita", "/ajanlar/harita"),
        ("bash baslat.sh gorevler/harita.md", "/ajanlar/harita"),
        (
            "for a in kule harita; do bash baslat.sh $a; done",
            "/ajanlar/harita",
        ),
        ("ADLAR=(harita kule); ./baslat.sh", "/ajanlar/harita"),
        ("make -C ../ajanlar/harita", "/ajanlar/harita"),
        ("make -C /ajanlar/eski/../harita", "/ajanlar/harita"),
    ] {
        assert!(names(command, dir), "{command} in {dir}");
    }
    let home = crate::model::home().unwrap();
    let below = Path::new(&home).join("ajanlar").join("harita");
    assert!(names("make -C ~/ajanlar/harita", &below.to_string_lossy()));
    assert!(!names("make -C ~/harita", &below.to_string_lossy()));
}

#[test]
fn a_space_in_the_name_of_a_folder_can_be_escaped() {
    for command in [
        r"cd /w/my\ app && make",
        "cd '/w/my app' && make",
        r"make -C w/my\ app",
    ] {
        assert!(names(command, "/w/my app"), "{command}");
    }
    assert!(!names(r"cd /v/my\ app && make", "/w/my app"));
}

#[test]
fn runs_that_a_step_has_started_stand_among_the_sub_agents() {
    let disk = Disk::new();
    disk.chat(&asks(600, "Ajanları başlat"));
    let mut follow = disk.follow();
    // Waited for a permission for a while.
    disk.chat(&step(500, "t1", "PowerShell", LAUNCH));
    disk.begins("r1", 60, "/ajanlar/harita", "codex_exec");
    disk.begins("r2", 50, "/ajanlar/ses-duzeni", "codex_exec");
    // By hand in a terminal, before the step, and in a folder that it does not name.
    disk.begins("r3", 55, "/ajanlar/harita", "codex-tui");
    disk.begins("r4", 590, "/ajanlar/harita", "codex_exec");
    disk.begins("r5", 55, "/ajanlar/kule", "codex_exec");
    let both = [("harita".into(), Running), ("ses-duzeni".into(), Running)];
    assert_eq!(rows(&mut follow).unwrap(), both);
    let first = follow.member(1).unwrap();
    assert_eq!((first.id(), first.role.as_str()), ("r1", "Codex"));
    assert_eq!(first.by, Some(Provider::Codex));
    assert!(first.outside && first.background);
    assert_eq!(first.place.as_deref(), Some(Path::new("/ajanlar/harita")));

    // The step and the turn end, and the runs go on.
    disk.chat(&result(45, "t1"));
    disk.chat(&answers(40, "end_turn", &text("Başlattım.")));
    disk.begins("r6", 2, "/ajanlar/harita", "codex_exec");
    assert_eq!(rows(&mut follow), None, "begun long after the step");
    disk.goes_on("r1", 1, OVER);
    let left = [("ses-duzeni".into(), Running), ("harita".into(), Complete)];
    assert_eq!(rows(&mut follow).unwrap(), left);
}

#[test]
fn a_chat_that_is_opened_later_finds_what_it_has_started() {
    let disk = Disk::new();
    disk.chat(&asks(900, "Ajanları başlat"));
    disk.chat(&step(800, "t1", "Bash", LAUNCH));
    disk.chat(&result(700, "t1"));
    disk.chat(&answers(690, "end_turn", &text("Başlattım.")));
    disk.begins("r1", 720, "/ajanlar/harita", "codex_exec");
    disk.begins("r2", 300, "/ajanlar/ses-duzeni", "codex_exec");
    let mut follow = disk.follow();
    assert_eq!(rows(&mut follow).unwrap(), [("harita".into(), Running)]);

    // So does the next connection of the same chat.
    let mut own = chat(Connection::Claude);
    (own.id, own.source) = (Some("a".into()), Some(disk.log()));
    let mut kept = Outside::default();
    let until = |kept: &Outside, roster: &mut Roster, n: usize| {
        let start = Instant::now();
        while roster.rows.len() < n {
            kept.with(|watch| watch.looked = None);
            kept.look(roster);
            assert!(start.elapsed() < Duration::from_secs(20), "{n}");
            thread::sleep(Duration::from_millis(5))
        }
    };
    let mut roster = Roster::default();
    let first = kept.goes_on(&own);
    until(&kept, &mut roster, 1);
    assert_eq!(roster.rows[0].title, "harita");

    // A terminal goes on with the chat and starts another one, and then it goes on here.
    disk.chat(&step(100, "t2", "Bash", "bash baslat.sh kule"));
    disk.chat(&result(90, "t2"));
    disk.begins("r3", 95, "/ajanlar/kule", "codex_exec");
    // That one is over by then.
    disk.chat(&step(80, "t3", "Bash", "bash baslat.sh liman"));
    disk.chat(&result(70, "t3"));
    disk.begins("r4", 75, "/ajanlar/liman", "codex_exec");
    disk.goes_on("r4", 0, OVER);
    let next = kept.goes_on(&own);
    assert!(Arc::ptr_eq(&next.0, &first.0));
    until(&kept, &mut roster, 2);
    assert_eq!(roster.rows[1].title, "kule");
    for _ in 0..20 {
        kept.with(|watch| watch.looked = None);
        kept.look(&mut roster);
    }
    assert_eq!(
        roster.rows.len(),
        2,
        "nothing of it is news for this answer"
    );
    disk.goes_on("r3", 0, OVER);
    kept.with(|watch| watch.looked = None);
    assert!(kept.look(&mut roster));
    assert_eq!(roster.rows[1].status, Complete);
}

#[test]
fn a_command_in_the_background_starts_them_later() {
    let disk = Disk::new();
    disk.chat(&asks(900, "Ajanları başlat"));
    let launch = step(800, "t1", "Bash", LAUNCH);
    let launch = launch.replace(r#""input":{"#, r#""input":{"run_in_background":true,"#);
    disk.chat(&(launch + &result(799, "t1")));
    disk.begins("r1", 300, "/ajanlar/harita", "codex_exec");
    assert_eq!(rows(&mut disk.follow()).unwrap().len(), 1);
}

#[test]
fn a_script_in_the_background_goes_on_when_its_chat_is_opened_again() {
    let disk = Disk::new();
    disk.chat(&asks(900, "Ajanları başlat"));
    let launch = step(800, "t1", "Bash", LAUNCH);
    let launch = launch.replace(r#""input":{"#, r#""input":{"run_in_background":true,"#);
    disk.chat(&(launch + &result(799, "t1")));
    // This one can begin nothing any more.
    disk.chat(&step(700, "t2", "Bash", "bash baslat.sh kule"));
    disk.chat(&result(690, "t2"));
    let mut follow = disk.follow();
    assert_eq!(rows(&mut follow), None);

    let mut own = chat(Connection::Claude);
    (own.id, own.source) = (Some("a".into()), Some(disk.log()));
    let outside = Outside::default().goes_on(&own);
    let steps = |watch: &mut Watch| {
        let steps = watch.crew.outside.iter().flat_map(|runs| &runs.steps);
        steps.map(|step| step.id.clone()).collect::<Vec<_>>()
    };
    let start = Instant::now();
    while outside.with(steps).unwrap().is_empty() {
        assert!(start.elapsed() < Duration::from_secs(20));
        thread::sleep(Duration::from_millis(5))
    }
    assert_eq!(outside.with(steps).unwrap(), ["t1"]);

    disk.begins("r1", 0, "/ajanlar/harita", "codex_exec");
    disk.begins("r2", 0, "/ajanlar/kule", "codex_exec");
    assert_eq!(rows(&mut follow).unwrap(), [("harita".into(), Running)]);
    let mut roster = Roster::default();
    outside.with(|watch| watch.looked = None);
    assert!(outside.look(&mut roster));
    assert_eq!(roster.rows.len(), 1);
    assert_eq!(roster.rows[0].title, "harita");
}

#[test]
fn a_chat_of_this_program_keeps_them_apart_from_its_own_sub_agents() {
    let disk = Disk::new();
    let mut kept = Outside::default();
    let outside = kept.goes_on(&chat(Connection::Claude));
    let look = |roster: &mut Roster| {
        outside.with(|watch| watch.looked = None);
        outside.look(roster)
    };
    let mut roster = Roster::default();
    let hear = |row: String| outside.hear(&json::parse(row.trim().as_bytes()).unwrap());
    hear(r#"{"type":"system","subtype":"init","session_id":"sohbet"}"#.into());
    hear(step(5, "t1", "Bash", LAUNCH));
    disk.begins("r1", 3, "/ajanlar/harita", "codex_exec");
    assert!(look(&mut roster));
    assert!(!look(&mut roster), "nothing new");
    // No end of the assistant ends it, and nothing waits for it.
    assert!(roster.live() && !roster.running() && !roster.works("r1"));
    roster.stopped();
    roster.disconnected();
    assert_eq!(roster.rows[0].status, Running);
    let sent = roster.rows[0].encode();
    let sent = crate::agents::Agent::decode(&json::parse(sent.as_bytes()).unwrap()).unwrap();
    assert!(sent.outside && sent.by == Some(Provider::Codex));
    // A new connection of the chat goes on with the same ones.
    let mut same = chat(Connection::Claude);
    same.id = Some("sohbet".into());
    let next = kept.goes_on(&same);
    assert!(Arc::ptr_eq(&next.0, &outside.0));
    // Another one in the same folder does not.
    let fresh = kept.clone().goes_on(&chat(Connection::Claude));
    assert!(!Arc::ptr_eq(&fresh.0, &outside.0));

    disk.goes_on("r1", 0, OVER);
    assert!(look(&mut roster));
    assert_eq!(roster.rows[0].status, Complete);
    roster.move_on();
    disk.goes_on("r1", 0, r#"{"type":"token_count","info":{}}"#);
    look(&mut roster);
    assert!(roster.rows.is_empty(), "it has left the list");
    // It gets another task, and is there again.
    disk.goes_on("r1", 0, r#"{"type":"task_started","turn_id":"u"}"#);
    assert!(look(&mut roster));
    assert_eq!(roster.rows[0].status, Running);

    let mut other = chat(Connection::Claude);
    other.background = true;
    assert!(
        Outside::default()
            .goes_on(&other)
            .0
            .lock()
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_step_ends_with_the_answer_or_with_the_assistant() {
    let disk = Disk::new();
    let mut runs = Runs::of(Path::new("/isler/oyun")).unwrap();
    let hear = |runs: &mut Runs, row: &str, at| {
        runs.hear(&json::parse(row.trim().as_bytes()).unwrap(), at);
    };
    let now = time::now();
    let own = step(900, "t1", "Bash", LAUNCH);
    let aide = step(900, "t2", "Bash", "bash baslat.sh kule");
    let aide = aide.replacen('{', r#"{"parent_tool_use_id":"a1","#, 1);
    hear(&mut runs, &own, now - 900);
    hear(&mut runs, &aide, now - 900);
    hear(&mut runs, r#"{"type":"result"}"#, now - 800);
    // Somebody else begins one there long after the answer.
    disk.begins("r1", 30, "/ajanlar/harita", "codex_exec");
    disk.begins("r2", 30, "/ajanlar/kule", "codex_exec");
    let found = |runs: &mut Runs| {
        let ids = runs.look().into_iter().map(|run| run.id);
        ids.collect::<Vec<_>>()
    };
    assert_eq!(found(&mut runs), ["r2"], "a sub-agent still worked");
    assert!(runs.waits());
    runs.rest();
    assert!(!runs.waits());
}

#[test]
fn the_folder_of_the_chat_is_known_by_its_other_names() {
    let disk = Disk::new();
    let real = disk.0.dir.join("oyun");
    fs::create_dir_all(&real).unwrap();
    let chat = real.join("..").join("oyun");
    let begun = |dir: &Path| {
        let head = format!(
            r#"{{"timestamp":"{}","type":"session_meta","payload":{{"id":"r1","cwd":{},"originator":"codex_exec"}}}}"#,
            ago(5),
            quote(&dir.to_string_lossy())
        );
        let row = json::parse(head.as_bytes()).unwrap();
        Begun::read(Path::new("r1.jsonl"), &row, &Runs::of(&chat).unwrap().chat).unwrap()
    };
    assert!(begun(&real).here && begun(&chat).here);
    assert!(!begun(&disk.0.dir).here);
}
