use super::*;
use crate::{
    git::tests::Project,
    ssh::stub::far_home,
    testing::{Window, run},
    touched::{Records, Watch},
    worker::{Output, Wire},
};
use huddlemux_core::{
    chat::Message,
    connection::{Connection, Profile},
    fork::Fork,
    git::snapshot::Store,
    turns::{self, Shelf},
};
use serde_json::json;
use std::{fs, sync::Arc};

const QUOTES: &str = "alıntı olarak eklenir";
const WORDS: [&str; 3] = ["Kur", "Düzelt", "Sil"];

/// Does what is asked and all that follows from it.
fn act(a: &mut App, act: Act) {
    let task = a.return_act(act);
    let own = |m: &Msg| matches!(m, Msg::Returned(_) | Msg::Branch(_) | Msg::Touched(_));
    run(a, task, own)
}
fn sees(a: &App, what: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(what))
}
fn texts(a: &App) -> Vec<&str> {
    a.current().docs.iter().map(|d| d.raw.as_str()).collect()
}
fn draft(a: &App) -> String {
    a.current().draft.text().trim_end().to_owned()
}
fn read(p: &Project, name: &str) -> Option<String> {
    fs::read_to_string(p.dir.join(name)).ok()
}
/// What the three turns do: a new file, a change in a file, and a file less.
fn work(p: &Project, n: usize) {
    match n {
        0 => p.write("yeni.txt", "merhaba\n"),
        1 => p.write("a.txt", "bir\niki buçuk\nüç\n"),
        _ => fs::remove_file(p.dir.join("alt/b.txt")).unwrap(),
    }
}
/// Begins a turn with this message.
fn begin(a: &mut App, words: &str) {
    let t = a.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt(words.into(), None)
}
/// The words of the answer, with the place where the session can be cut.
fn answered(a: &mut App, n: usize) {
    let t = a.tab();
    t.chat.id = Some("s-1".into());
    let i = t.docs.len() - 1;
    t.docs[i].raw = format!("Yanıt {n}");
    t.docs[i].mark = Fork::new("s-1", Some(&format!("m{n}")));
    t.busy = false
}
/// A chat on this computer. Its assistant cannot go back, so quotes go along.
fn here(p: &Project) -> App {
    let mut a = p.app();
    a.records = Records::at(&p.base.join("kayıt"));
    a.tab().chat.connection = Connection::LocalAcp(Profile::OpenCode);
    for (n, words) in WORDS.iter().enumerate() {
        let records = a.records.clone();
        begin(&mut a, words);
        let who = a.current().chat.clone();
        let mut watch = Watch::begin(&records, &who).unwrap();
        work(p, n);
        watch.end();
        let touched = Output::Touched(Box::new(watch.compare(&who)));
        let (id, turn) = (a.current().id, a.current().turn);
        for value in [Output::Done(Box::new(who), Ok(())), touched] {
            let _ = a.update(Msg::Wire(Wire {
                #[cfg(feature = "visual-test")]
                arrived: std::time::Instant::now(),
                id,
                turn,
                value,
            }));
        }
        answered(&mut a, n)
    }
    a
}
/// The same on another computer, whose assistant can go back.
fn there(p: &Project) -> App {
    let mut a = p.app();
    a.far("Ofis", p.dir.clone());
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let link = a.ssh.links.get_mut(&space).unwrap();
    link.features.push("fork".into());
    let home = far_home(&p.dir);
    for (n, words) in WORDS.iter().enumerate() {
        begin(&mut a, words);
        let store = Store::open(&home.join("kayıt")).map(Arc::new);
        let watch = turns::Watch::with(Shelf::of(&home), store, &p.dir).unwrap();
        work(p, n);
        let id = watch.end("claude", "s-1").0.id;
        let end = a.far_tells_of(false, json!({"turn":id,"changed":1}));
        run(&mut a, end, |m| matches!(m, Msg::Touched(_)));
        answered(&mut a, n)
    }
    a
}

fn goes_back_and_comes_again(p: &Project, mut a: App) {
    let was = "bir\niki\nüç\n";
    let old = a.current().id;
    a.tab().draft = iced::widget::text_editor::Content::with_text("yarım");
    act(&mut a, Act::Ask(2));
    for what in [
        "Bu mesaja dönülsün mü?",
        "“Düzelt”",
        "a.txt",
        "alt/b.txt",
        "Geri gelecek",
        "Commit’ler, dallar",
    ] {
        assert!(sees(&a, what), "{what}")
    }
    assert!(read(p, "alt/b.txt").is_none(), "nothing before the yes");
    // Quotes go along where the assistant cannot copy its session.
    assert_eq!(sees(&a, QUOTES), a.current().ssh.is_none());
    act(&mut a, Act::Go(true));
    // The files and the talk are where they were before the second message.
    assert_eq!(read(p, "a.txt").as_deref(), Some(was));
    assert!(read(p, "alt/b.txt").is_some() && read(p, "yeni.txt").is_some());
    assert_ne!(a.current().id, old);
    assert_eq!((texts(&a), &*draft(&a)), (vec!["Kur", "Yanıt 0"], "Düzelt"));
    assert!(sees(&a, "2 dosya bu mesajdan önceki haline döndü."));
    assert!(!sees(&a, "sonraki değişiklikler geri alınmadı"));
    let chat = a.tabs.iter().find(|t| t.id == old).unwrap();
    assert_eq!(
        (chat.docs.len(), chat.draft.text().trim_end()),
        (6, "yarım")
    );
    // From the new chat it goes on to the first message, whose answer is a copy there.
    let middle = a.current().id;
    act(&mut a, Act::Ask(0));
    assert!(sees(&a, "yeni.txt") && sees(&a, "Silinecek"));
    act(&mut a, Act::Go(true));
    assert!(read(p, "yeni.txt").is_none() && texts(&a).is_empty() && draft(&a) == "Kur");
    // Both returns are taken back, one after the other.
    let last = a.current().id;
    act(&mut a, Act::Again(last));
    assert_eq!(
        (read(p, "yeni.txt").as_deref(), a.current().id),
        (Some("merhaba\n"), middle)
    );
    assert!(a.tabs.iter().all(|t| t.id != last), "nobody wrote in it");
    act(&mut a, Act::Again(middle));
    assert_eq!(read(p, "a.txt").as_deref(), Some("bir\niki buçuk\nüç\n"));
    assert!(read(p, "alt/b.txt").is_none());
    assert_eq!(
        (a.current().id, a.tabs.iter().any(|t| t.id == middle)),
        (old, false)
    );
    // The answers count as they were, so it can go back once more.
    act(&mut a, Act::Ask(4));
    act(&mut a, Act::Go(true));
    assert!(read(p, "alt/b.txt").is_some() && read(p, "a.txt").as_deref() != Some(was));
}
#[test]
fn a_chat_goes_back_to_a_message_with_its_files() {
    let p = Project::new();
    let a = here(&p);
    goes_back_and_comes_again(&p, a)
}
#[test]
fn a_chat_over_ssh_goes_back_the_same_way() {
    let p = Project::new();
    let a = there(&p);
    goes_back_and_comes_again(&p, a)
}
#[test]
fn the_talk_there_is_copied_by_the_assistant() {
    let p = Project::new();
    let mut a = there(&p);
    act(&mut a, Act::Ask(2));
    assert!(!sees(&a, QUOTES));
    act(&mut a, Act::Go(false));
    // Only the talk was wanted.
    assert_eq!(a.current().chat.fork, Fork::new("s-1", Some("m0")));
    assert!(read(&p, "alt/b.txt").is_none() && sees(&a, "sonraki değişiklikler geri alınmadı"));
}
#[test]
fn what_changed_since_stays_and_is_said() {
    let p = Project::new();
    let mut a = here(&p);
    p.write("yeni.txt", "kullanıcı\n");
    act(&mut a, Act::Ask(0));
    assert!(sees(&a, "1 dosya aynı kalacak: yeni.txt"));
    act(&mut a, Act::Go(true));
    assert_eq!(read(&p, "yeni.txt").as_deref(), Some("kullanıcı\n"));
    assert!(read(&p, "alt/b.txt").is_some() && sees(&a, "1 dosya aynı kaldı."));
}
#[test]
fn nothing_goes_back_while_somebody_works_or_without_the_right() {
    let p = Project::new();
    let mut a = there(&p);
    a.tab().busy = true;
    act(&mut a, Act::Ask(2));
    assert!(!a.returning() && a.no_return() == Some("Yanıt sürüyor"));
    a.tab().busy = false;
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().write = false;
    act(&mut a, Act::Ask(2));
    assert!(!a.returning() && sees(&a, "yazmayı aç"));
    a.ssh.links.get_mut(&space).unwrap().write = true;
    // An answer that began under the question stops it as well.
    act(&mut a, Act::Ask(2));
    a.tab().busy = true;
    act(&mut a, Act::Go(true));
    assert!(read(&p, "alt/b.txt").is_none() && a.tabs.len() == 2);
}
#[test]
fn a_talk_without_files_goes_back_after_the_same_question() {
    let p = Project::new();
    let mut a = p.app();
    a.records = Records::at(&p.base.join("kayıt"));
    let doc = |user, text: &str| {
        crate::app::Doc::from_message(Message {
            user,
            text: text.into(),
            ..Default::default()
        })
    };
    let t = a.tab();
    t.chat.connection = Connection::LocalAcp(Profile::OpenCode);
    t.put_before(vec![doc(true, "Sor"), doc(false, "Yaptım.")]);
    act(&mut a, Act::Last);
    assert!(sees(&a, "değişen dosya yok.") && !sees(&a, "Önce anlık görüntü"));
    act(&mut a, Act::Leave);
    assert!(!a.returning() && a.tabs.len() == 1);
    act(&mut a, Act::Ask(0));
    act(&mut a, Act::Go(false));
    assert!(a.tabs.len() == 2 && draft(&a) == "Sor");
}
/// The answer ran a command. `past`: it comes from the log.
fn commands(a: &mut App, past: bool) {
    begin(a, "Sor");
    let t = a.tab();
    let i = t.docs.len() - 1;
    let turn = t.docs[i].attempt.as_deref_mut().unwrap();
    turn.step(&huddlemux_core::stream::Tool {
        id: "1".into(),
        kind: "execute".into(),
        detail: "make".into(),
        status: "completed".into(),
        ..Default::default()
    });
    turn.finish(false, false, false);
    if past {
        turn.id = crate::turn::past()
    }
    answered(a, 0)
}
#[test]
fn an_answer_without_a_record_is_named_and_one_on_its_way_is_waited_for() {
    let p = Project::new();
    let mut a = p.app();
    a.records = Records::at(&p.base.join("kayıt"));
    a.tab().chat.connection = Connection::LocalAcp(Profile::OpenCode);
    commands(&mut a, true);
    act(&mut a, Act::Ask(0));
    assert!(sees(&a, "1 yanıtın değişiklik kaydı yok."));
    act(&mut a, Act::Leave);
    commands(&mut a, false);
    act(&mut a, Act::Ask(2));
    assert!(!a.returning() && sees(&a, "hâlâ kaydediliyor"));
}
#[test]
fn what_was_added_to_the_new_chat_keeps_it() {
    let p = Project::new();
    let mut a = here(&p);
    act(&mut a, Act::Ask(4));
    act(&mut a, Act::Go(true));
    let new = a.current().id;
    a.tab().pictures = crate::pictures::kept(vec!["ekran.png".into()]);
    act(&mut a, Act::Again(new));
    assert!(read(&p, "alt/b.txt").is_none());
    assert!(a.tabs.iter().any(|t| t.id == new && t.pictures.len() == 1));
}
