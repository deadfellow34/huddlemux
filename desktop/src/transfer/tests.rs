use super::*;
use crate::{
    app::Doc,
    probes::Probes,
    testing::{WINDOW, Window},
};
use huddlemux_core::connection::Profile;

fn app(rows: &[(bool, &str)]) -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    let t = a.tab();
    t.chat.connection = Connection::Codex;
    t.chat.cwd = "/proje".into();
    for (user, text) in rows {
        t.add_doc(Doc::new(*user, (*text).into()))
    }
    a
}
fn act(a: &mut App, act: Act) {
    let _ = a.update(Msg::Transfer(a.current().id, act));
}
fn count(a: &App) -> usize {
    a.current().transfer.as_ref().unwrap().plan.count
}
const TALK: [(bool, &str); 3] = [
    (true, "Önbellek\nekle"),
    (false, "Ekledim."),
    (true, "Teşekkürler"),
];

#[test]
fn the_messages_are_picked_by_pressing_them() {
    let mut a = app(&TALK);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let mut w = Window::new();
    let texts = w.texts(&a);
    for words in ["Claude’a geç", "Önbellek ekle", "Codex", "3 / 3 seçili"] {
        assert!(texts.contains(&words.into()), "{words}: {texts:?}");
    }
    w.settle_on(&mut a, "Ekledim.");
    assert_eq!(count(&a), 2);
    w.settle_on(&mut a, "Hepsini seç");
    assert_eq!(count(&a), 3);
    w.settle_on(&mut a, "Seçimi kaldır");
    assert_eq!(count(&a), 0);
    // Nothing to go on with: the button does nothing.
    let without = w.spot(&a, "Mesajsız geç");
    w.settle_on(&mut a, "Mesajlarla geç");
    act(&mut a, Act::Go(true));
    assert!(a.current().transfer.is_some());
    act(&mut a, Act::Toggle(0));
    act(&mut a, Act::Toggle(9));
    // The buttons stay where they are, whatever is picked.
    assert_eq!(w.spot(&a, "Mesajsız geç"), without);
    w.settle_on(&mut a, "1 mesajla geç");
    let t = a.current();
    assert!(t.transfer.is_none() && t.chat.connection == Connection::Claude);
    let carry = t.carry.as_ref().unwrap();
    assert!(carry.prefix.contains("Önbellek") && !carry.prefix.contains("Ekledim"));
}
#[test]
fn the_exact_text_is_shown_before_it_is_sent() {
    let mut a = app(&TALK);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let mut w = Window::new();
    w.settle_on(&mut a, "Eklenecek metin");
    let prefix = a.current().transfer.as_ref().unwrap().plan.prefix.clone();
    let texts = w.texts(&a);
    assert!(texts.contains(&prefix.trim_end().into()), "{texts:?}");
    assert!(!texts.contains(&"Önbellek ekle".into()));
    act(&mut a, Act::All(false));
    let texts = w.texts(&a);
    let none = "Hiç mesaj seçili değil. Yalnızca kendi mesajın gider.";
    assert!(texts.contains(&none.into()), "{texts:?}");
}
#[test]
fn the_form_says_why_messages_are_missing() {
    let many: Vec<_> = (0..40)
        .map(|n| (n % 2 == 0, format!("Mesaj {n}")))
        .collect();
    let mut rows: Vec<_> = many.iter().map(|(u, t)| (*u, t.as_str())).collect();
    rows.push((false, "parola: password=1"));
    // A turn without any text is nobody's loss.
    rows.push((false, " "));
    let mut a = app(&rows);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let texts = Window::new().texts(&a);
    let why = "16 mesaj sınıra sığmadı. 1 mesaj parola veya adres içerebilir, listeye alınmadı.";
    assert!(texts.contains(&why.into()), "{texts:?}");
}
#[test]
fn the_form_warns_of_a_paid_connection_and_of_a_missing_program() {
    let warns = |a: &App, words: &str| {
        let texts = Window::new().texts(a);
        texts.iter().any(|t| t.contains(words))
    };
    for (to, paid) in [(Connection::OpenAI, true), (Connection::Claude, false)] {
        let mut a = app(&TALK);
        let _ = a.update(Msg::Switch(to));
        assert_eq!(warns(&a, "ayrı ücretlendirilir"), paid, "{to:?}");
    }
    let absent = Connection::LocalAcp(Profile::OpenCode);
    for (to, gone) in [(absent, true), (Connection::Claude, false)] {
        let mut a = app(&TALK);
        let dir = a.current().chat.cwd.clone();
        a.diagnostics = Probes::sample(&dir, huddlemux_core::time::now());
        let _ = a.update(Msg::Switch(to));
        assert_eq!(warns(&a, "bu bilgisayarda bulunamadı"), gone, "{to:?}");
    }
}
#[test]
fn another_computer_names_itself_and_its_model() {
    let mut a = app(&TALK);
    a.far("Ofis", "/srv/proje".into());
    let t = a.tab();
    t.busy = false;
    t.loading = false;
    t.add_doc(Doc::new(true, "Merhaba".into()));
    // What is missing here says nothing about the programs over there.
    let dir = a.current().chat.cwd.clone();
    a.diagnostics = Probes::sample(&dir, huddlemux_core::time::now());
    let _ = a.update(Msg::Switch(Connection::LocalAcp(Profile::OpenCode)));
    let texts = Window::new().texts(&a);
    let facts =
        "Yeni sohbet Ofis bilgisayarında, varsayılan modelle açılır. Bu sohbet listede kalır.";
    assert!(texts.contains(&facts.into()), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("bulunamadı")), "{texts:?}");
}
#[test]
fn a_chat_without_messages_to_pass_on_can_still_go() {
    let mut a = app(&[(false, "  ")]);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let mut w = Window::new();
    let texts = w.texts(&a);
    assert!(texts.contains(&"Bu sohbette aktarılabilecek mesaj yok.".into()));
    assert!(!texts.contains(&"Geçmişle devam et".into()));
    w.settle_on(&mut a, "Mesajsız geç");
    assert_eq!(a.current().chat.connection, Connection::Claude);
    assert!(a.current().carry.is_none());
}
#[test]
fn a_plan_goes_along_with_the_answer_around_it() {
    let mut d = Doc::new(false, String::new());
    d.propose("# Plan");
    assert_eq!(d.handed(), "# Plan");
    d.append("Hazır.");
    assert_eq!(d.handed(), "Hazır.\n\n# Plan");
    assert_eq!(
        Doc::new(false, "Yalnız yanıt".into()).handed(),
        "Yalnız yanıt"
    );
}
#[test]
fn an_answer_of_a_form_that_is_gone_does_nothing() {
    let mut a = app(&TALK);
    let _ = a.update(Msg::Switch(Connection::Claude));
    let id = a.current().id;
    let _ = a.update(Msg::Transfer(id + 1, Act::Go(false)));
    assert!(a.current().transfer.is_some());
    let _ = a.update(Msg::Escape);
    act(&mut a, Act::Go(true));
    assert_eq!(a.current().chat.connection, Connection::Codex);
    // It cannot be opened over a running answer either.
    a.tab().busy = true;
    let _ = a.update(Msg::Switch(Connection::Claude));
    assert!(a.current().transfer.is_none() && !a.current().error.is_empty());
}
#[test]
fn a_chat_whose_command_still_runs_stays_beside_the_new_one() {
    let mut a = app(&TALK);
    let (worker, _inbox) = crate::worker::Handle::idle();
    let t = a.tab();
    t.worker = Some(worker);
    t.left_running(vec![huddlemux_core::chores::Chore {
        id: "s1".into(),
        title: "npm run dev".into(),
        since: std::time::Instant::now(),
        ends: true,
    }]);
    let _ = a.update(Msg::Switch(Connection::Claude));
    act(&mut a, Act::Go(false));
    assert_eq!((a.tabs.len(), a.active), (2, 1));
    assert!(a.tabs[0].worker.is_some() && a.tabs[0].chores().len() == 1);
}
#[test]
fn the_quotes_go_along_again_when_nobody_got_them() {
    use crate::worker::{Command, Output};
    let mut a = app(&TALK);
    let _ = a.update(Msg::Switch(Connection::Claude));
    act(&mut a, Act::Go(true));
    let (worker, inbox) = crate::worker::Handle::idle();
    let t = a.tab();
    t.worker = Some(worker);
    t.chat.cwd = std::env::temp_dir();
    let said = |a: &mut App| {
        let _ = a.dispatch(Command::Send("Devam".into()), None);
        match inbox.try_recv().unwrap().cmd {
            Command::Send(message) => message.text,
            _ => String::new(),
        }
    };
    assert!(said(&mut a).contains("Önbellek"));
    assert!(a.current().carry.is_none());
    let mut chat = a.current().chat.clone();
    let end = Output::Done(Box::new(chat.clone()), Err("Yok".into()));
    a.tab().apply_output(end);
    assert!(a.current().carry.is_some());
    assert!(said(&mut a).contains("Önbellek"));
    // Now the assistant has them.
    chat.id = Some("s1".into());
    a.tab()
        .apply_output(Output::Done(Box::new(chat), Err("Koptu".into())));
    assert!(a.current().carry.is_none() && said(&mut a) == "Devam");
}
