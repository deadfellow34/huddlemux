use super::*;
use crate::{app::App, permit::Act, testing::Window, worker::Output};
use huddlemux_core::{
    connection::{Connection, Profile},
    stream::{Choice, Event},
};

const ALL: [Connection; 3] = [
    Connection::Claude,
    Connection::Codex,
    Connection::LocalAcp(Profile::Antigravity),
];

fn running(connection: Connection) -> App {
    let mut a = App::new().0;
    let t = a.tab();
    t.chat.connection = connection;
    t.chat.cwd = std::env::temp_dir();
    let (worker, asked) = crate::worker::Handle::idle();
    std::mem::forget(asked);
    t.worker = Some(worker);
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("İncele".into(), None);
    t.followups.can_steer = true;
    a
}
fn question(id: &str, text: &str, options: &[&str]) -> Question {
    Question {
        free: true,
        options: options.iter().map(|o| Choice::new(o, "")).collect(),
        ..Question::new(id, "", text)
    }
}
fn asked() -> Vec<Question> {
    vec![
        question("m/0", "Hangi sonuç?", &["A", "B"]),
        question("m/1", "Teslim?", &["Test", "Rapor"]),
    ]
}
fn tell(a: &mut App, questions: Vec<Question>) {
    let told = Output::Notice(Event::Standing(questions));
    a.tab().apply_output(told);
    let _ = a.update(Msg::Window(true));
    a.tab().reply.rest();
}
fn sees(a: &App, words: &str) -> bool {
    let seen = Window::new().texts(a);
    seen.iter().any(|s| s.contains(words))
}
fn act(a: &mut App, act: Act) {
    let key = (a.current().id, a.current().turn, OPEN);
    let _ = a.update(Msg::Permit(key, act));
}
fn open(a: &App) -> bool {
    a.current().asks_openly()
}
fn direction(a: &App) -> Option<&str> {
    a.current().followups.direction.as_deref()
}

/// A user saw this answer covered by a form, only because a heading in it ends with "?".
#[test]
fn a_heading_with_a_question_mark_is_no_question_of_the_assistant() {
    let answer = "Dördü de gönderildi.\n\n**Ne değişti?**\n\n- **Komut adları:** Liste artık komutun ne yaptığını yazıyor.\n- **Bellek:** Boşta duran asistan kapanıyor.\n- **Araçlar:** On ailede toplandı.\n\nYeni sürüm çıkmadan bunları göremezsin.";
    for connection in ALL {
        for text in [answer, "Hangisi?\n- A\n- B", "Devam edeyim mi?"] {
            let mut a = running(connection);
            a.tab().docs.last_mut().unwrap().append(text);
            for busy in [true, false] {
                a.tab().busy = busy;
                assert!(!open(&a), "{connection:?}: {text}");
                assert!(!sees(&a, "sana soruyor"), "{connection:?}: {text}");
            }
        }
    }
}

#[test]
fn the_answer_goes_into_the_running_answer_and_the_box_keeps_its_words() {
    let mut a = running(Connection::Codex);
    a.tab().draft = iced::widget::text_editor::Content::with_text("Taslak");
    a.tab().followups.admit("Sıradaki".into(), 1).unwrap();
    tell(&mut a, asked());
    for words in ["Codex sana soruyor", "Hangi sonuç?", "Kendi yanıtın"] {
        assert!(sees(&a, words), "{words}");
    }
    // It says that it waits, though the assistant works on.
    let state = a.current().standing(a.ink()).unwrap();
    assert_eq!(state.words, "Sana soruyor");
    act(&mut a, Act::Pick(0));
    act(&mut a, Act::Go);
    assert_eq!(direction(&a), None, "there is one more question");
    act(&mut a, Act::Pick(1));
    // A press that was meant for the card of an earlier turn does nothing.
    let old = (a.current().id, a.current().turn - 1, OPEN);
    let _ = a.update(Msg::Permit(old, Act::Go));
    assert_eq!(direction(&a), None);
    act(&mut a, Act::Go);
    let words = "Hangi sonuç?\nA\n\nTeslim?\nRapor";
    assert_eq!(direction(&a), Some(words));
    assert!(!open(&a) && a.current().busy);
    assert_eq!(a.current().draft.text().trim_end(), "Taslak");
    assert_eq!(a.current().followups.queue.rows().len(), 1);
}

#[test]
fn after_the_turn_the_answer_is_the_next_message_and_the_queue_waits_for_it() {
    let mut a = running(Connection::LocalAcp(Profile::Antigravity));
    let several = Question {
        many: true,
        ..question("call_1/1", "Hangileri?", &["A", "B", "C"])
    };
    a.tab().followups.admit("Sıradaki".into(), 1).unwrap();
    tell(&mut a, vec![several]);
    // Antigravity has ended its answer with them.
    let chat = Box::new(a.current().chat.clone());
    a.tab().apply_output(Output::Done(chat, Ok(())));
    let _ = a.update(Msg::Window(true));
    assert!(open(&a) && !a.current().busy);
    assert_eq!(a.current().followups.queue.rows().len(), 1);
    for one in [Act::Pick(2), Act::Pick(0), Act::Pick(1), Act::Pick(0)] {
        act(&mut a, one);
    }
    let turn = a.current().turn;
    act(&mut a, Act::Go);
    let t = a.current();
    assert_eq!((t.turn, t.busy), (turn + 1, true));
    let mut said = t.docs.iter().filter(|d| d.user).map(|d| &*d.raw);
    assert_eq!(said.next_back(), Some("B, C"));
    assert_eq!(t.followups.queue.rows().len(), 1);
}

#[test]
fn questions_that_were_put_away_or_answered_do_not_come_back() {
    let mut a = running(Connection::Codex);
    let told = Output::Notice(Event::Standing(asked()));
    a.tab().apply_output(told);
    let _ = a.update(Msg::Window(true));
    // The key was meant for what stood there before.
    let _ = a.update(Msg::Escape);
    assert!(open(&a));
    a.tab().reply.rest();
    let _ = a.update(Msg::Escape);
    assert!(!open(&a) && a.current().busy);
    // A host tells them again with every word about the turn.
    tell(&mut a, asked());
    assert!(!open(&a));
    // The same question asked once more has another name.
    tell(&mut a, vec![question("n/0", "Hangi sonuç?", &["A", "B"])]);
    assert!(open(&a));
    a.tab().steered("A olsun".into());
    assert!(!open(&a));
    // The next message answers what is open after the turn.
    tell(&mut a, asked());
    a.tab().busy = false;
    assert!(open(&a));
    a.tab().turn += 1;
    a.tab().begin_attempt("Test".into(), None);
    assert!(!open(&a));
}

#[test]
fn words_that_nobody_takes_come_into_the_box() {
    let mut a = running(Connection::Codex);
    tell(&mut a, vec![question("m/0", "Adı ne olsun?", &[])]);
    assert!(sees(&a, "Adı ne olsun?"));
    act(&mut a, Act::Go);
    assert!(open(&a), "nothing was written");
    // Its answer is not at a point where it takes anything.
    a.tab().followups.can_steer = false;
    for c in "Kargo".chars() {
        let typed = iced::widget::text_editor::Edit::Insert(c);
        let _ = a.update(Msg::Edit(iced::widget::text_editor::Action::Edit(typed)));
    }
    a.tab().followups.admit("Sıradaki".into(), 1).unwrap();
    act(&mut a, Act::Go);
    let rows = a.current().followups.queue.rows();
    assert_eq!(rows[0].text, "Adı ne olsun?\nKargo", "it goes first");
    assert_eq!(rows.len(), 2);
    assert!(!open(&a));
}
