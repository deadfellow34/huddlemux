use super::*;
use crate::{app::App, testing::Window, worker::Output};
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
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("İncele".into(), None);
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
    a.tab().apply_output(told)
}
fn sees(a: &App, words: &str) -> bool {
    let seen = Window::new().texts(a);
    seen.iter().any(|s| s.contains(words))
}
fn act(a: &mut App, act: Act) {
    let key = (a.current().id, a.current().turn);
    a.standing_act(key, act)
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
                assert!(
                    a.open_questions(a.ink()).is_none(),
                    "{connection:?}: {text}"
                );
                assert!(!sees(&a, "sana soruyor"), "{connection:?}: {text}");
            }
        }
    }
}

#[test]
fn the_choices_go_into_the_message_box_only_when_the_user_says_so() {
    let mut a = running(Connection::Codex);
    a.tab().draft = iced::widget::text_editor::Content::with_text("Taslak");
    tell(&mut a, asked());
    for words in ["Codex sana soruyor", "Hangi sonuç?", "Rapor"] {
        assert!(sees(&a, words), "{words}");
    }
    act(&mut a, Act::Draft);
    assert_eq!(a.current().draft.text(), "Taslak");
    for pick in [(0, 1), (0, 0), (1, 1), (1, 1), (1, 0), (7, 0)] {
        act(&mut a, Act::Pick(pick.0, pick.1))
    }
    assert_eq!(a.current().draft.text(), "Taslak");
    // A press that was meant for the card of an earlier turn does nothing.
    let old = (a.current().id, a.current().turn - 1);
    a.standing_act(old, Act::Draft);
    assert_eq!(a.current().draft.text(), "Taslak");
    act(&mut a, Act::Draft);
    let draft = "Taslak\n\nHangi sonuç?\nA\n\nTeslim?\nTest";
    assert_eq!(a.current().draft.text(), draft);
    assert!(a.open_questions(a.ink()).is_none());
    assert!(a.current().busy, "nothing was sent or stopped");
}

#[test]
fn questions_that_were_put_away_or_answered_do_not_come_back() {
    let mut a = running(Connection::Codex);
    tell(&mut a, asked());
    // The key was meant for what stood there before.
    assert!(!a.questions_leave());
    a.tab().standing.since = None;
    assert!(a.questions_leave());
    assert!(!a.questions_leave());
    // A host tells them again with every word about the turn.
    tell(&mut a, asked());
    assert!(a.open_questions(a.ink()).is_none());
    // The same question asked once more has another name.
    tell(&mut a, vec![question("n/0", "Hangi sonuç?", &["A", "B"])]);
    assert!(a.open_questions(a.ink()).is_some());
    a.tab().steered("A olsun".into());
    assert!(a.open_questions(a.ink()).is_none());
    // The next message answers what is open after the turn.
    tell(&mut a, asked());
    a.tab().busy = false;
    assert!(a.open_questions(a.ink()).is_some());
    a.tab().turn += 1;
    a.tab().begin_attempt("Test".into(), None);
    assert!(a.open_questions(a.ink()).is_none());
}

#[test]
fn a_question_without_choices_is_answered_in_the_message_box() {
    let mut a = running(Connection::Codex);
    tell(&mut a, vec![question("m/0", "Adı ne olsun?", &[])]);
    assert!(sees(&a, "Adı ne olsun?"));
    assert!(sees(&a, "Yanıtını aşağıdaki kutuya yaz."));
    assert!(!sees(&a, "Taslağa ekle"));
    act(&mut a, Act::Draft);
    assert!(a.open_questions(a.ink()).is_some());
    act(&mut a, Act::Close);
    assert!(a.open_questions(a.ink()).is_none());
}

#[test]
fn a_question_with_several_choices_takes_all_that_are_picked() {
    let mut a = running(Connection::LocalAcp(Profile::Antigravity));
    let several = Question {
        many: true,
        ..question("call_1/1", "Hangileri?", &["A", "B", "C"])
    };
    let one = question("call_1/0", "Hangi renk?", &["Mor", "Mavi"]);
    tell(&mut a, vec![one, several]);
    // Antigravity has ended its answer with them.
    a.tab().busy = false;
    assert!(sees(&a, "Hangi renk?") && sees(&a, "Hangileri?"));
    for pick in [(0, 0), (0, 1), (1, 2), (1, 0), (1, 1), (1, 0), (9, 9)] {
        act(&mut a, Act::Pick(pick.0, pick.1))
    }
    act(&mut a, Act::Draft);
    let draft = "Hangi renk?\nMavi\n\nHangileri?\nB, C";
    assert_eq!(a.current().draft.text(), draft);
}
