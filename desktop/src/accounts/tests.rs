use super::*;
use crate::{
    app::{Doc, Menu, Page},
    probes::Probes,
    testing::{WINDOW, Window},
    worker::Handle,
};
use huddlemux_core::{
    allowance::{self, Card},
    failure::{Failure, Kind},
    json,
};
use std::path::PathBuf;

const CLAUDE: Provider = Provider::Claude;
const CODEX: Provider = Provider::Codex;
const HOUR: i64 = 3600;

fn id(n: u8) -> Account {
    Account::parse(&format!("{n:016x}")).unwrap()
}
pub(crate) fn entry(p: Provider, n: u8, name: &str) -> Entry {
    Entry {
        provider: p,
        id: id(n),
        name: name.into(),
        made: i64::from(n),
        trouble: None,
    }
}
pub(crate) fn knows(a: &mut App, all: Vec<Entry>) {
    a.extra.accounts.known = Some(Known {
        shelf: Some(Shelf::at("/tmp/huddlemux".into(), None, None)),
        all,
        trouble: String::new(),
        read: true,
    });
}
fn app(conn: Connection) -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a.left = false;
    let dir = std::env::temp_dir();
    a.diagnostics = Probes::sample(&dir, time::now());
    let t = a.tab();
    (t.chat.connection, t.chat.cwd) = (conn, dir);
    t.worker = Some(Handle::idle().0);
    a
}
/// The last turn of this chat found its quota used up.
fn used_up(conn: Connection, answer: &str) -> App {
    let mut a = app(conn);
    let t = a.tab();
    t.chat.id = Some("11111111-2222-4333-8444-555555555555".into());
    t.add_doc(Doc::new(true, "Önbelleği ekle".into()));
    t.add_doc(Doc::new(false, "Ekledim.".into()));
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Testleri çalıştır".into(), None);
    t.docs.last_mut().unwrap().append(answer);
    let attempt = t.attempt().unwrap();
    attempt.finish(true, false, false);
    attempt.failure = Some(Failure::of(Kind::Quota));
    t.busy = false;
    knows(&mut a, vec![entry(CLAUDE, 1, "İş"), entry(CODEX, 2, "İş")]);
    a
}
fn act(a: &mut App, act: Act) {
    let _ = a.update(act.into());
}
fn sees(a: &App, words: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(words))
}
fn titles(a: &mut App) -> Vec<String> {
    a.menu = Some(Menu::Model);
    let rows = a.picker().unwrap();
    a.menu = None;
    let rows = rows.into_iter().filter(|r| match &r.msg {
        Msg::Extra(extra::Act::Account(Act::Pick(..))) => true,
        _ => r.head.contains("esap"),
    });
    rows.map(|r| r.title).collect()
}
fn card(owner: Owner, used: u32) -> Card {
    let part = f64::from(used) / 100.;
    let at = time::now() + HOUR;
    let text = format!(r#"{{"rateLimitType":"five_hour","utilization":{part},"resetsAt":{at}}}"#);
    let mut cards = allowance::claude_event(&json::parse(text.as_bytes()).unwrap(), time::now());
    (cards[0].provider, cards[0].whose) = owner;
    cards.remove(0)
}

#[test]
fn who_has_one_account_sees_nothing_of_it_but_the_button() {
    let mut a = app(Connection::Claude);
    knows(&mut a, Vec::new());
    assert!(titles(&mut a).is_empty());
    assert_eq!(a.account_name(a.current()), None);
    assert!(!sees(&a, USUAL));
    a.page = Page::Connections;
    assert!(sees(&a, "Hesap ekle") && !sees(&a, "Diğer hesaplar"));
    // An account of another assistant changes nothing for this one.
    a.page = Page::Chat;
    knows(&mut a, vec![entry(CODEX, 2, "İş")]);
    assert!(titles(&mut a).is_empty() && !sees(&a, USUAL));
}

#[test]
fn a_new_chat_gets_the_account_that_was_picked_and_so_does_the_next_one() {
    let mut a = app(Connection::Claude);
    knows(&mut a, vec![entry(CLAUDE, 1, "İş")]);
    assert_eq!(titles(&mut a), [USUAL, "İş"]);
    let tab = a.current().id;
    act(&mut a, Act::Pick(tab, id(1)));
    assert_eq!(a.current().chat.account, id(1));
    assert_eq!(a.account_name(a.current()), Some("İş"));
    let dir = a.current().chat.cwd.clone();
    assert_eq!(a.fresh_chat(Connection::Claude, dir.clone()).account, id(1));
    assert!(a.fresh_chat(Connection::Codex, dir).account.usual());
    // It is written down, and one account needs no word for it.
    let written = a.prefs.usual.write();
    let read =
        |text: &str| crate::composer::usual::Usual::read(&json::parse(text.as_bytes()).unwrap());
    assert_eq!(read(&written).account(Connection::Claude), id(1));
    // A start that is always the same names the model, and not whose quota it uses.
    let begin = a.prefs.fix(true);
    assert!(!begin.write().contains("0000000000000001"));
    a.prefs.begin = begin;
    let dir = a.current().chat.cwd.clone();
    assert_eq!(a.fresh_chat(Connection::Claude, dir).account, id(1));
    a.prefs.begin = Default::default();
    act(&mut a, Act::Pick(tab, Account::USUAL));
    assert!(!a.prefs.usual.write().contains("0000000000000001"));
}

#[test]
fn an_account_that_is_gone_or_broken_gives_way_to_the_ordinary_one_and_says_so() {
    let broken = Entry {
        trouble: Some("Hesabın bilgileri okunamıyor."),
        ..entry(CLAUDE, 1, "İş")
    };
    for all in [vec![], vec![broken], vec![entry(CLAUDE, 3, "Ev")]] {
        let mut a = app(Connection::Claude);
        knows(&mut a, vec![entry(CLAUDE, 1, "İş")]);
        let tab = a.current().id;
        act(&mut a, Act::Pick(tab, id(1)));
        let known = Known {
            all,
            read: true,
            ..Known::default()
        };
        let _ = a.accounts_read(known);
        let t = a.current();
        assert!(t.chat.account.usual());
        assert!(
            t.notice.contains("Varsayılan hesabıyla açıldı"),
            "{}",
            t.notice
        );
        let dir = t.chat.cwd.clone();
        assert!(a.fresh_chat(Connection::Claude, dir).account.usual());
    }
    // A chat that has begun belongs to its account. It is not opened with another one.
    let mut a = used_up(Connection::Claude, "");
    a.tab().chat.account = id(1);
    let none = Known {
        read: true,
        ..Known::default()
    };
    let _ = a.accounts_read(none);
    assert_eq!(a.current().chat.account, id(1));
}

#[test]
fn the_same_chat_goes_on_with_the_other_account_when_the_quota_is_used_up() {
    let mut a = used_up(Connection::Claude, "");
    let said = |a: &App| a.current().docs.iter().filter(|d| d.user).count();
    let (tab, before) = (a.current().id, said(&a));
    let mut w = Window::new();
    let pressed = w.clicked(&a, "İş hesabıyla devam et");
    assert!(
        matches!(&pressed[..], [Msg::Extra(extra::Act::Account(Act::GoOn(t, to)))] if *t == tab && *to == id(1)),
        "{pressed:?}"
    );
    // Nothing goes by itself before that.
    assert!(a.current().chat.account.usual());
    act(&mut a, Act::GoOn(tab, id(1)));
    let t = a.current();
    assert!(t.loading && t.worker.is_none() && t.chat.account.usual());
    let mut chat = t.chat.clone();
    chat.account = id(1);
    let (worker, asked) = Handle::idle();
    a.tab().worker = Some(worker);
    act(
        &mut a,
        Act::Moved(tab, id(1), true, Ok(Some(Box::new(chat)))),
    );
    let t = a.current();
    assert_eq!((t.id, t.chat.account, a.tabs.len()), (tab, id(1), 1));
    assert_eq!(t.docs[0].raw, "Önbelleği ekle");
    // The message goes out again, and does not stand there twice.
    let sent = asked.try_recv().expect("the message");
    assert!(matches!(&sent.cmd, crate::worker::Command::Send(m) if m.text == "Testleri çalıştır"));
    assert_eq!(sent.chat.account, id(1));
    assert_eq!(said(&a), before);
}

#[test]
fn a_turn_that_had_begun_is_not_begun_a_second_time() {
    let mut a = used_up(Connection::Claude, "İlk test geçti.");
    let tab = a.current().id;
    act(&mut a, Act::GoOn(tab, id(1)));
    let (worker, asked) = Handle::idle();
    a.tab().worker = Some(worker);
    let mut chat = a.current().chat.clone();
    chat.account = id(1);
    // What is being written, and what waits for a terminal, is not that message.
    a.tab().draft = iced::widget::text_editor::Content::with_text("bekleyen");
    a.tab().hold();
    a.tab().draft = iced::widget::text_editor::Content::with_text("yarım kalan");
    act(
        &mut a,
        Act::Moved(tab, id(1), true, Ok(Some(Box::new(chat)))),
    );
    let sent = asked.try_recv().expect("a message");
    assert!(matches!(&sent.cmd, crate::worker::Command::Send(m) if m.text.contains("devam et")));
    assert_eq!(a.current().draft.text(), "yarım kalan");
    assert_eq!(a.current().held.as_ref().unwrap().message.text, "bekleyen");
}

#[test]
fn a_chat_that_cannot_go_stays_with_its_account_and_says_why() {
    let mut a = used_up(Connection::Claude, "");
    let tab = a.current().id;
    act(&mut a, Act::GoOn(tab, id(1)));
    act(
        &mut a,
        Act::Moved(tab, id(1), true, Err("Diskte yer kalmamış.".into())),
    );
    let t = a.current();
    assert!(!t.loading && t.chat.account.usual() && !t.busy);
    assert_eq!(a.toast.as_ref().unwrap().words(), "Diskte yer kalmamış.");
}

#[test]
fn codex_is_told_the_messages_and_the_question_waits_in_the_box() {
    let mut a = used_up(Connection::Codex, "");
    let first = a.current().chat.id.clone();
    let tab = a.current().id;
    act(&mut a, Act::GoOn(tab, id(2)));
    let t = a.current();
    assert_eq!(a.tabs.len(), 1);
    assert_eq!(
        (t.chat.connection, t.chat.account),
        (Connection::Codex, id(2))
    );
    // The session of the other account is not opened with this one.
    assert_eq!(t.chat.id, None);
    assert_eq!(t.draft.text().trim(), "Testleri çalıştır");
    assert_eq!(t.docs[0].raw, "Önbelleği ekle");
    let carry = t.carry.as_ref().expect("the messages go along");
    let rows: Vec<_> = carry.excerpts.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(rows, ["Önbelleği ekle", "Ekledim."]);
    assert!(sees(&a, "Varsayılan → İş"));
    // Back with the first account its own session goes on.
    let tab = a.current().id;
    act(&mut a, Act::Pick(tab, Account::USUAL));
    let t = a.current();
    assert!(t.chat.account.usual());
    assert_eq!((&t.chat.id, t.docs.len()), (&first, 2));
}

#[test]
fn nobody_is_sent_to_an_account_that_has_nothing_left_or_no_sign_in() {
    let mut a = used_up(Connection::Claude, "");
    knows(&mut a, vec![entry(CLAUDE, 1, "İş"), entry(CLAUDE, 3, "Ev")]);
    let offers = |a: &App| a.account_offer().map(|(_, name)| name);
    a.asked.cards = vec![card((CLAUDE, id(1)), 100), card((CLAUDE, id(3)), 40)];
    assert_eq!(offers(&a).as_deref(), Some("Ev"));
    // What the open account has used says nothing about the others.
    a.asked.cards = vec![
        card((CLAUDE, Account::USUAL), 100),
        card((CLAUDE, id(3)), 90),
    ];
    assert_eq!(offers(&a).as_deref(), Some("Ev"), "measured beats unknown");
    let out = Proof {
        at: 1,
        found: Err("Giriş yok".into()),
    };
    a.extra.accounts.proofs.insert((CLAUDE, id(3)), out);
    assert_eq!(offers(&a).as_deref(), Some("İş"));
    a.asked.cards = vec![card((CLAUDE, id(1)), 100)];
    assert_eq!(offers(&a), None);
    // The other assistant is offered as before.
    assert!(sees(&a, "Codex ile sürdür"));
}

#[test]
fn a_quota_belongs_to_one_account() {
    let mut a = app(Connection::Claude);
    knows(&mut a, vec![entry(CLAUDE, 1, "İş")]);
    a.asked.cards = vec![
        card((CLAUDE, Account::USUAL), 80),
        card((CLAUDE, id(1)), 30),
    ];
    let used = |a: &App| a.rights()[0].used.map(|used| used.round());
    assert_eq!(used(&a), Some(80.));
    a.tab().chat.account = id(1);
    assert_eq!(used(&a), Some(30.));
    // Each card says whose it is.
    let mut report = allowance::Dashboard {
        at: time::now(),
        ..Default::default()
    };
    report.cards.clone_from(&a.asked.cards);
    a.page = Page::Usage;
    (a.usage.report, a.usage.owner) = (report, a.usage_owner());
    let texts = Window::new().texts(&a);
    let named = |name: &str| texts.iter().filter(|t| *t == name).count();
    assert_eq!((named(USUAL), named("İş")), (1, 1), "{texts:?}");
}

#[test]
fn a_new_account_shares_with_the_ordinary_one_and_shows_how_to_sign_in() {
    let dir =
        std::env::temp_dir().join(format!("huddlemux-window-accounts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let make = |name: &str| {
        let path: PathBuf = dir.join(name);
        std::fs::create_dir_all(&path).unwrap();
        path.canonicalize().unwrap()
    };
    let shelf = Shelf::at(make("own"), Some(make("claude")), Some(make("codex")));
    let mut a = app(Connection::Claude);
    let _ = a.accounts_read(Known::of(shelf.clone()));
    a.page = Page::Connections;
    act(&mut a, Act::Add);
    act(&mut a, Act::Kind(CLAUDE));
    // Without a name nothing is made.
    let _ = a.account_sure();
    assert!(Shelf::list(&shelf).unwrap().is_empty());
    act(&mut a, Act::Name("İş".into()));
    let done = form::add(shelf.clone(), CLAUDE, "İş");
    let owner = done.as_ref().unwrap().0;
    let _ = a.account_sure();
    act(&mut a, Act::Added(done));
    assert!(a.extra.card.is_none());
    let texts = Window::of(iced::Size::new(1280., 1600.)).texts(&a);
    for words in ["Diğer hesaplar", "İş", "Girişi denetle"] {
        assert!(texts.iter().any(|t| t == words), "{words} in {texts:#?}");
    }
    if cfg!(unix) {
        let home = shelf.home(owner.0, owner.1).unwrap();
        let line = format!("CLAUDE_CONFIG_DIR='{}' claude auth login", home.display());
        assert!(texts.contains(&line), "{texts:#?}");
    }
    // The same name again is refused where it was typed.
    act(&mut a, Act::Add);
    act(&mut a, Act::Name("iş".into()));
    let _ = a.account_sure();
    act(&mut a, Act::Added(form::add(shelf, CLAUDE, "iş")));
    assert!(a.extra.card.is_some() && sees(&a, "Bu adda bir hesap zaten var."));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn whoever_takes_an_account_away_reads_first_what_goes() {
    let mut a = app(Connection::Claude);
    knows(&mut a, vec![entry(CLAUDE, 1, "İş")]);
    let owner = (CLAUDE, id(1));
    act(&mut a, Act::Remove(owner));
    // Not before it was counted.
    let ready = |a: &App| !Window::new().clicked(a, "Kaldır").is_empty();
    assert!(sees(&a, "Sohbetler sayılıyor…") && !ready(&a));
    let holds = Holds {
        chats: 12,
        bytes: 3 << 20,
    };
    act(&mut a, Act::Held((CLAUDE, id(2)), Holds::default()));
    assert!(!ready(&a), "that was another one");
    act(&mut a, Act::Held(owner, holds));
    assert!(ready(&a) && sees(&a, "Sohbetler listede ve aramada kalır"));
    act(&mut a, Act::Chats(true));
    assert!(sees(&a, "Silinen sohbet geri gelmez."));
    // An answer that is under way would be cut off.
    a.tab().chat.account = id(1);
    a.tab().busy = true;
    let _ = a.account_sure();
    assert!(sees(&a, "Bu hesapla bir yanıt veya arka plan işi sürüyor."));
}

#[test]
fn another_name_ends_nothing_and_an_answer_goes_to_the_form_that_asked() {
    let mut a = app(Connection::Claude);
    knows(
        &mut a,
        vec![entry(CLAUDE, 1, "İş"), entry(CLAUDE, 2, "Yedek")],
    );
    a.tab().chat.account = id(1);
    act(&mut a, Act::Rename((CLAUDE, id(1))));
    let _ = a.account_sure();
    assert!(a.current().worker.is_some(), "its program goes on");
    // The form was left, and the one for another account is open.
    a.extra.card = None;
    act(&mut a, Act::SignOut((CLAUDE, id(2))));
    act(&mut a, Act::Changed((CLAUDE, id(1)), Err("Olmadı.".into())));
    assert!(a.extra.card.is_some() && a.toast.is_some());
    act(
        &mut a,
        Act::Changed((CLAUDE, id(1)), Ok(("Tamam.".into(), Known::default()))),
    );
    assert!(a.extra.card.is_some());
}

#[test]
fn before_the_accounts_were_read_nothing_is_said_of_them() {
    let none = Known::default();
    assert_eq!(
        (none.name((CLAUDE, id(1))), none.refuses((CLAUDE, id(1)))),
        (None, None)
    );
    let read = Known {
        read: true,
        ..Known::default()
    };
    assert_eq!(read.name((CLAUDE, id(1))), Some("Kaldırılmış hesap"));
    assert_eq!(read.refuses((CLAUDE, id(1))), Some(GONE));
}

#[test]
fn the_quota_of_an_account_goes_with_it() {
    let mut a = app(Connection::Claude);
    let known = |all| Known {
        all,
        read: true,
        ..Known::default()
    };
    let _ = a.accounts_read(known(vec![entry(CLAUDE, 1, "İş")]));
    a.usage.owner = "local".into();
    let cards = vec![
        card((CLAUDE, Account::USUAL), 10),
        card((CLAUDE, id(1)), 40),
    ];
    (a.asked.cards, a.usage.report.cards) = (cards.clone(), cards);
    let _ = a.accounts_read(known(Vec::new()));
    assert_eq!((a.asked.cards.len(), a.usage.report.cards.len()), (1, 1));
}

#[test]
fn a_change_of_the_account_changes_nothing_else() {
    let mut a = used_up(Connection::Codex, "");
    let t = a.tab();
    (t.chat.model, t.chat.effort) = (Some("gpt-6-luna".into()), Some("high".into()));
    t.state.context = Some(1200);
    t.docs.last_mut().unwrap().append("Yanıt");
    let tab = a.current().id;
    act(&mut a, Act::Pick(tab, id(2)));
    let chat = &a.current().chat;
    assert_eq!(chat.account, id(2));
    let picked = (chat.model.as_deref(), chat.effort.as_deref());
    assert_eq!(picked, (Some("gpt-6-luna"), Some("high")));
    // What the chat has used is known to the next program.
    let mut a = app(Connection::Claude);
    a.tab().state.context = Some(1200);
    let _ = a.tab().let_go();
    assert_eq!(a.current().chat.context, Some(1200));
}

#[test]
fn a_warning_names_the_account_whose_quota_ends() {
    let mut a = app(Connection::Claude);
    knows(&mut a, vec![entry(CLAUDE, 1, "İş")]);
    a.focused = true;
    a.tab().turn = 1;
    a.tab().chat.account = id(1);
    a.tab().limits = vec![card((CLAUDE, id(1)), 95)];
    let _ = a.update(Msg::ToastTime);
    let words = a.toast.as_ref().expect("a word about it").words();
    assert!(words.starts_with("Claude “İş” hesabının"), "{words}");
}

mod far;
