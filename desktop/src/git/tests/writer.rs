//! The message that an assistant writes. A function takes the place of the assistant: nothing
//! here starts a program.
use super::*;
use crate::probes::{self, Probe, Probes, Program, ResultRow, Ticket};
use huddlemux_core::{connection::Profile, git::status::status, model::Provider};
use iced::widget::text_editor::{Action, Edit, Motion};
use message::{Failure, Request};
use std::{
    sync::{Mutex, atomic::AtomicBool, mpsc::RecvTimeoutError},
    thread,
    time::Instant,
};

const WORDS: &str = "Kargo takibini ekle\n\nNeden burada.";
const MINE: &str = "Benim sözüm";
const OLD: &str = "Seçili dosyalar bu mesajdan sonra değişti.";
/// Far more than any step here takes.
const LIMIT: Duration = Duration::from_secs(60);

/// The good answer, about the files as they are.
fn good(request: &Request, _: &Arc<AtomicBool>) -> Result<Suggestion, Failure> {
    let status = status(&request.dir)?;
    let stamp = message::stamp(&status, &request.paths);
    let (subject, body) = WORDS.split_once("\n\n").unwrap();
    Ok(Suggestion {
        subject: subject.into(),
        body: body.into(),
        note: String::new(),
        stamp,
    })
}
/// The same, but only after somebody lost patience.
fn slow(request: &Request, cancel: &Arc<AtomicBool>) -> Result<Suggestion, Failure> {
    let start = Instant::now();
    while !cancel.load(Ordering::Relaxed) && start.elapsed() < LIMIT {
        thread::sleep(Duration::from_millis(5));
    }
    good(request, cancel)
}
fn bad(_: &Request, _: &Arc<AtomicBool>) -> Result<Suggestion, Failure> {
    Err(Failure {
        words: "Codex kotan doldu.".into(),
        assistant: true,
    })
}
type Answer = fn(&Request, &Arc<AtomicBool>) -> Result<Suggestion, Failure>;
/// The page with one file that changed.
fn page(p: &Project, answer: Answer) -> App {
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    a.scribe.write = Arc::new(answer);
    open(&mut a);
    a
}
fn field(a: &App) -> String {
    repo(a).message.text()
}
fn pen(a: &mut App, pen: Pen) -> Task<Msg> {
    a.update(Call::Pen(pen).into())
}
fn finish(a: &mut App, task: Task<Msg>) {
    run(a, task, |msg| matches!(msg, Msg::Repo(_)))
}
fn type_in(a: &mut App, letter: char) {
    send(a, Call::Edit(Action::Edit(Edit::Insert(letter))))
}

#[test]
fn a_press_fills_an_empty_field_from_the_ticked_files() {
    let p = Project::new();
    p.write("alt/b.txt", "bu kalsın\n");
    let mut a = page(&p, good);
    let asked = Arc::new(Mutex::new(Vec::new()));
    let ears = asked.clone();
    a.scribe.write = Arc::new(move |request, cancel| {
        ears.lock().unwrap().push(request.clone());
        good(request, cancel)
    });
    send(&mut a, Call::Tick("alt/b.txt".into()));
    say(&mut a, " \n");
    assert!(asked.lock().unwrap().is_empty(), "nothing goes out unasked");
    // The button has the name of the one who writes.
    click(&mut a, "Codex yazsın");
    assert_eq!(field(&a), WORDS);
    // A field without words has nothing to come back.
    assert!(!sees(&a, "Önceki metne dön") && !sees(&a, "Öneri") && !sees(&a, OLD));
    let request = Request {
        dir: p.dir.clone(),
        paths: vec!["a.txt".into()],
        parts: vec![],
        provider: Provider::Codex,
        account: Default::default(),
        model: None,
    };
    assert_eq!(*asked.lock().unwrap(), [request]);
    send(&mut a, Call::Save);
    assert_eq!(
        p.git(&["log", "-1", "--format=%s|%b"]),
        "Kargo takibini ekle|Neden burada."
    );
    assert!(repo(&a).desk.draft.is_none() && field(&a).is_empty());
}

#[test]
fn what_was_typed_stays_until_the_new_words_are_taken() {
    let p = Project::new();
    let mut a = page(&p, good);
    say(&mut a, MINE);
    click(&mut a, "yazsın");
    assert_eq!(field(&a), MINE);
    assert!(sees(&a, "Öneri") && sees(&a, "Neden burada."));
    click(&mut a, "Kullan");
    assert_eq!(field(&a), WORDS);
    assert!(!sees(&a, "Öneri"));
    // There and back again, as often as somebody likes.
    click(&mut a, "Önceki metne dön");
    assert_eq!(field(&a), MINE);
    assert!(sees(&a, "Öneri") && !sees(&a, "Önceki metne dön"));
    click(&mut a, "Kullan");
    send(&mut a, Call::Edit(Action::Move(Motion::End)));
    assert!(sees(&a, "Önceki metne dön"), "only the cursor moved");
    // With the first letter the words become the user's own.
    type_in(&mut a, '!');
    assert_eq!(field(&a), "Kargo takibini ekle!\n\nNeden burada.");
    assert!(!sees(&a, "Önceki metne dön"));
    click(&mut a, "yazsın");
    assert!(sees(&a, "Öneri"));
    click(&mut a, "Kapat");
    assert!(!sees(&a, "Öneri"));
}

/// Another good answer.
fn newer(request: &Request, cancel: &Arc<AtomicBool>) -> Result<Suggestion, Failure> {
    let subject = "Kargoyu izle".into();
    let new = good(request, cancel)?;
    Ok(Suggestion { subject, ..new })
}

#[test]
fn a_suggestion_nobody_touched_gives_way_to_a_newer_one() {
    let p = Project::new();
    let mut a = page(&p, good);
    click(&mut a, "yazsın");
    a.scribe.write = Arc::new(newer);
    click(&mut a, "yazsın");
    assert!(field(&a).starts_with("Kargoyu izle\n"));
    click(&mut a, "Önceki metne dön");
    assert_eq!(field(&a), WORDS);
}

#[test]
fn no_number_of_suggestions_costs_the_typed_text() {
    let p = Project::new();
    let mut a = page(&p, good);
    say(&mut a, MINE);
    click(&mut a, "yazsın");
    a.scribe.write = Arc::new(newer);
    click(&mut a, "yazsın");
    // The second one only takes the place of the first.
    assert_eq!(field(&a), MINE);
    assert!(sees(&a, "Kargoyu izle") && !sees(&a, "Kargo takibini ekle"));
    click(&mut a, "Kullan");
    a.scribe.write = Arc::new(good);
    click(&mut a, "yazsın");
    assert_eq!(field(&a), WORDS);
    click(&mut a, "Önceki metne dön");
    assert_eq!(field(&a), MINE);
}

#[test]
fn the_form_stays_usable_while_somebody_writes() {
    let p = Project::new();
    let mut a = page(&p, good);
    let task = pen(&mut a, Pen::Write);
    assert!(sees(&a, "Codex yazıyor…") && sees(&a, "Durdur") && !sees(&a, "yazsın"));
    assert!(a.git_ticks(), "the time goes on");
    // A second press asks nobody else, and what belongs to another try ends nothing.
    let again = pen(&mut a, Pen::Write);
    finish(&mut a, again);
    let late = Err("Geç kaldı.".to_owned().into());
    send(&mut a, Call::Written(p.dir.clone(), 0, late));
    assert!(repo(&a).desk.busy() && !sees(&a, "Geç kaldı."));
    type_in(&mut a, 'x');
    finish(&mut a, task);
    assert_eq!(field(&a), "x");
    assert!(sees(&a, "Öneri") && sees(&a, "yazsın") && !a.git_ticks());
}

#[test]
fn a_change_after_the_message_is_told() {
    let p = Project::new();
    p.write("alt/b.txt", "bu da\n");
    let mut a = page(&p, good);
    click(&mut a, "yazsın");
    assert!(!sees(&a, OLD));
    send(&mut a, Call::Tick("alt/b.txt".into()));
    assert!(sees(&a, OLD), "it is about two files");
    send(&mut a, Call::Tick("alt/b.txt".into()));
    assert!(!sees(&a, OLD));
    p.write("a.txt", "yine değişti\n");
    send(&mut a, Call::Look);
    assert!(sees(&a, OLD));

    // Also what changed while the assistant was still writing, and beside a typed text.
    say(&mut a, MINE);
    repo_mut(&mut a).desk.clear();
    let file = p.dir.join("a.txt");
    a.scribe.write = Arc::new(move |request, cancel| {
        let new = good(request, cancel);
        fs::write(&file, "bir kez daha değişti\n").unwrap();
        new
    });
    click(&mut a, "yazsın");
    assert!(sees(&a, "Öneri") && sees(&a, OLD));
}
fn repo_mut(a: &mut App) -> &mut Repo {
    let dir = a.folder().unwrap();
    a.repos.get_mut(&dir).unwrap()
}

#[test]
fn a_stopped_writer_leaves_nothing_behind() {
    let p = Project::new();
    let mut a = page(&p, slow);
    let task = pen(&mut a, Pen::Write);
    click(&mut a, "Durdur");
    // The row stays until the program is really gone.
    assert!(sees(&a, "Durduruluyor…"));
    assert!(Window::new().clicked(&a, "Durdur").is_empty());
    finish(&mut a, task);
    assert!(field(&a).is_empty() && repo(&a).desk.draft.is_none());
    assert!(repo(&a).desk.failure.is_none() && sees(&a, "yazsın"));

    // A commit needs no other message.
    let task = pen(&mut a, Pen::Write);
    say(&mut a, MINE);
    send(&mut a, Call::Save);
    finish(&mut a, task);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), MINE);
    assert!(field(&a).is_empty() && repo(&a).desk.draft.is_none());

    // The window closes only after the thread has ended.
    p.write("a.txt", "yine\n");
    send(&mut a, Call::Look);
    let _task = pen(&mut a, Pen::Write);
    let over = a.stop_git();
    assert_eq!(over.len(), 1);
    assert_eq!(
        over[0].recv_timeout(LIMIT),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
fn a_failure_is_told_in_the_form_and_changes_nothing() {
    let p = Project::new();
    let mut a = page(&p, good);
    say(&mut a, MINE);
    click(&mut a, "yazsın");
    click(&mut a, "Kullan");
    a.scribe.write = Arc::new(bad);
    click(&mut a, "yazsın");
    let words = "Codex kotan doldu.";
    assert!(sees(&a, words) && field(&a) == WORDS);
    click(&mut a, "Uyarıyı kapat");
    // The way back to the typed text is still there.
    assert!(!sees(&a, words) && sees(&a, "Önceki metne dön"));
    // The next try begins without the old reason.
    click(&mut a, "yazsın");
    a.scribe.write = Arc::new(good);
    let task = pen(&mut a, Pen::Write);
    assert!(!sees(&a, words));
    finish(&mut a, task);

    // A thread that dies is no silence.
    a.scribe.write = Arc::new(|_, _| panic!("a planned end"));
    click(&mut a, "yazsın");
    assert!(sees(&a, "beklenmedik şekilde kesildi"));
    // Somebody who went back to the chat hears of it there.
    a.scribe.write = Arc::new(good);
    let task = pen(&mut a, Pen::Write);
    let _ = a.update(Msg::Page(Page::Chat));
    finish(&mut a, task);
    assert!(sees(&a, "Codex commit mesajını yazdı.") && sees(&a, "Göster"));
}

#[test]
fn a_failure_and_an_older_offer_close_one_by_one() {
    let p = Project::new();
    let mut a = page(&p, good);
    say(&mut a, MINE);
    click(&mut a, "yazsın");
    a.scribe.write = Arc::new(bad);
    click(&mut a, "yazsın");
    let words = "Codex kotan doldu.";
    assert!(sees(&a, words) && sees(&a, "Öneri"));
    // Nobody has to guess which of the two a button means.
    let close = Window::new().texts(&a).into_iter();
    assert_eq!(close.filter(|text| text == "Kapat").count(), 1);
    click(&mut a, "Uyarıyı kapat");
    assert!(!sees(&a, words) && sees(&a, "Öneri"));
    click(&mut a, "Kapat");
    assert!(!sees(&a, "Öneri") && field(&a) == MINE);
}

/// What is known about a program.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Known {
    Gone,
    Here,
    Works,
    Refused,
}
/// The answers of a search for programs. Nothing is searched and nothing is started.
pub(super) fn search(a: &mut App, codex: Known, claude: Known) {
    a.diagnostics = Probes::default();
    let dir = a.current().chat.cwd.clone();
    let both = [(Connection::Codex, codex), (Connection::Claude, claude)];
    for (i, (connection, known)) in both.into_iter().enumerate() {
        let asked = matches!(known, Known::Works | Known::Refused);
        let action = if asked { Probe::Check } else { Probe::Scan };
        drop(a.probe(connection, action.clone()));
        let found = probes::Found {
            version: "1.0".into(),
            words: String::new(),
        };
        let row = ResultRow {
            ticket: Ticket {
                id: i as u64 + 1,
                connection,
                dir: dir.clone(),
                action,
            },
            status: match known {
                Known::Works => Ok(Some(found)),
                Known::Refused => Err("Giriş yok.".into()),
                _ => Ok(None),
            },
            program: (known != Known::Gone).then(|| Program {
                exe: "/yok/böyle/program".into(),
                source: "PATH",
            }),
            places: Vec::new(),
            stale: false,
        };
        assert!(a.accept_probe(Arc::new(row)));
    }
}

#[test]
fn the_assistant_of_the_chat_writes_or_else_one_that_is_here() {
    use Connection::{Anthropic, Claude, Codex, LocalAcp, OpenAI};
    use Known::{Gone, Here, Refused, Works};
    let p = Project::new();
    let mut a = page(&p, bad);
    let with = |a: &mut App, own| {
        a.tab().chat.connection = own;
        a.writer()
    };
    // Its chats work with it, so nobody has to look for the program before.
    assert_eq!(with(&mut a, Codex), Some(Codex));
    assert_eq!(with(&mut a, Claude), Some(Claude));
    // An API is no subscription, and what is not known is not offered.
    for own in [OpenAI, Anthropic, LocalAcp(Profile::Copilot)] {
        assert_eq!(with(&mut a, own), None);
        assert!(!sees(&a, "yazsın"));
        drop(pen(&mut a, Pen::Write));
        assert!(!repo(&a).desk.busy());
    }
    for (codex, claude, writes) in [
        (Here, Here, Some(Codex)),
        (Gone, Here, Some(Claude)),
        (Gone, Gone, None),
        // One that answered goes before one that nobody asked, and one that refused is out.
        (Here, Works, Some(Claude)),
        (Refused, Here, Some(Claude)),
        (Refused, Refused, None),
    ] {
        search(&mut a, codex, claude);
        assert_eq!(with(&mut a, OpenAI), writes);
        assert_eq!(sees(&a, "yazsın"), writes.is_some());
    }
    // The assistant of the chat is gone from this computer.
    search(&mut a, Gone, Here);
    assert_eq!(with(&mut a, Codex), Some(Claude));

    // Nobody knew that it would not work. The other one comes next, but not in a chat of its own.
    search(&mut a, Here, Here);
    let _ = with(&mut a, OpenAI);
    click(&mut a, "yazsın");
    assert_eq!(with(&mut a, OpenAI), Some(Claude));
    assert_eq!(with(&mut a, Codex), Some(Codex));
    a.scribe.write = Arc::new(good);
    click(&mut a, "yazsın");
    assert_eq!(with(&mut a, OpenAI), Some(Codex), "it works again");
}

#[test]
fn programs_are_looked_for_when_another_assistant_has_to_write() {
    let p = Project::new();
    let mut a = page(&p, good);
    let look = |a: &mut App| {
        let seen = Seen::read(&p.dir);
        // The search itself is dropped with the task.
        drop(a.update(Call::Looked(p.dir.clone(), Duration::ZERO, seen).into()));
        a.diagnostics.pending(Connection::Codex)
    };
    assert!(!look(&mut a), "the chat has an assistant that writes");
    a.tab().chat.connection = Connection::OpenAI;
    a.page = Page::Chat;
    assert!(!look(&mut a), "nobody sees the form");
    a.page = Page::Git;
    assert!(look(&mut a));
    // Known now, so nobody looks again.
    search(&mut a, Known::Gone, Known::Gone);
    assert!(!look(&mut a));
}

#[test]
fn the_button_waits_for_something_to_write_about() {
    let p = Project::new();
    let mut a = page(&p, good);
    send(&mut a, Call::TickAll);
    assert_eq!(repo(&a).blocked(), Some("En az bir dosya seç"));
    assert!(Window::new().clicked(&a, "yazsın").is_empty());
    drop(pen(&mut a, Pen::Write));
    assert!(!repo(&a).desk.busy());
    send(&mut a, Call::TickAll);
    assert!(!Window::new().clicked(&a, "yazsın").is_empty());
    // While a commit runs, its message stays what it is.
    say(&mut a, MINE);
    click(&mut a, "yazsın");
    let task = a.update(Call::Save.into());
    for each in [Pen::Write, Pen::Take] {
        drop(pen(&mut a, each));
    }
    assert!(!repo(&a).desk.busy() && field(&a) == MINE);
    assert!(Window::new().clicked(&a, "Kullan").is_empty());
    finish(&mut a, task);
    assert!(paths(&a).is_empty() && !sees(&a, "yazsın"));
}

#[test]
fn the_button_for_the_commit_keeps_its_place_in_a_low_window() {
    let p = Project::new();
    let mut a = page(&p, |request, cancel| {
        let body = "Neden burada.\n".repeat(40);
        let note = "Fark uzun olduğu için 1 dosya eksik gönderildi.".into();
        let new = good(request, cancel)?;
        Ok(Suggestion { body, note, ..new })
    });
    let _ = a.update(Msg::Size(crate::testing::WINDOW));
    let place = |a: &App, words| {
        let spot = Window::new().spot(a, words);
        spot.map(|r| (r.y, r.height)).expect("the button")
    };
    say(&mut a, MINE);
    let alone = place(&a, "main dalına commit et");
    let task = pen(&mut a, Pen::Write);
    assert_eq!(place(&a, "main dalına commit et"), alone);
    finish(&mut a, task);
    assert!(sees(&a, "1 dosya eksik"));
    assert_eq!(place(&a, "main dalına commit et"), alone);
    // A second try that fails, and everything else the form can show.
    a.scribe.write = Arc::new(bad);
    click(&mut a, "yazsın");
    let repo = repo_mut(&mut a);
    repo.branch = Some(String::new());
    assert_eq!(place(&a, "Yeni dalın adını yaz"), alone);
}

#[test]
fn an_older_host_writes_no_message() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = far::far(&p);
    super::there::knows_less(&mut a);
    a.scribe.write = Arc::new(|_, _| panic!("nothing may be sent"));
    assert!(sees(&a, "a.txt") && !sees(&a, "yazsın"));
    let task = pen(&mut a, Pen::Write);
    finish(&mut a, task);
    assert!(a.repos.is_empty());
}
