use super::*;
use crate::{
    testing::{WINDOW, Window},
    worker::{Command, Handle, Input, Output, Wire},
};
use huddlemux_core::{chat::Chat, connection::Profile, stream::Event};
use iced::{
    Rectangle, Size,
    advanced::{
        Layout,
        layout::Limits,
        widget::{
            Id, Operation, Tree,
            operation::{Scrollable, black_box},
        },
    },
    keyboard::{Modifiers, key::Named},
};
use std::sync::mpsc::Receiver;

mod full;

fn app(conn: Connection) -> (App, Receiver<Input>) {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    let (worker, asked) = Handle::idle();
    let t = a.tab();
    t.chat.connection = conn;
    t.chat.cwd = "/proje".into();
    t.worker = Some(worker);
    (a, asked)
}
fn send(a: &mut App, asked: &Receiver<Input>, text: &str) -> Chat {
    a.tab().draft = text_editor::Content::with_text(text);
    let _ = a.update(Msg::Send);
    sent(asked).0
}
fn sent(asked: &Receiver<Input>) -> (Chat, String) {
    let input = asked.try_recv().expect("a message that was sent");
    let Command::Send(message) = input.cmd else {
        panic!("not a message")
    };
    (input.chat, message.text)
}
fn emit(a: &mut App, value: Output) {
    let _ = a.update(Msg::Wire(Wire {
        id: a.current().id,
        turn: a.current().turn,
        value,
        #[cfg(feature = "visual-test")]
        arrived: std::time::Instant::now(),
    }));
}
fn end(a: &mut App) {
    let chat = a.current().chat.clone();
    emit(a, Output::Done(Box::new(chat), Ok(())))
}
fn told(a: &mut App, real: Option<Mode>) {
    emit(a, Output::Notice(Event::Mode(real)))
}

#[test]
fn full_access_mid_turn_answers_pending_and_new_tools_until_revoked() {
    for (conn, action) in [
        (Connection::Codex, "Komut"),
        (Connection::Claude, "Bash"),
        (Connection::Claude, "PowerShell"),
    ] {
        let (mut a, asked) = app(conn);
        assert_eq!(send(&mut a, &asked, "test").mode, Mode::Provider);
        let (worker, given) = Handle::asking(4);
        a.tab().worker = Some(worker);
        let (id, turn) = (a.current().id, a.current().turn);
        let request = |key| {
            Output::Ask(Request::new(
                id,
                turn,
                key,
                action.into(),
                r#"{"command":"ls"}"#.into(),
            ))
        };
        emit(&mut a, request(1));
        let _ = a.update(Act::Pick(Mode::Full).into());
        let _ = a.update(Act::Full(false).into());
        assert!(given.try_recv().is_err());
        assert_eq!(a.current().pending.len(), 1);
        let _ = a.update(Act::Pick(Mode::Full).into());
        let _ = a.update(Act::Full(true).into());
        assert_eq!(given.try_recv(), Ok((turn, 1, Answer::Allow)));
        emit(&mut a, request(2));
        assert_eq!(given.try_recv(), Ok((turn, 2, Answer::Allow)));
        assert!(a.current().pending.is_empty());
        assert_eq!(
            a.current().open_attempt().unwrap().status,
            crate::turn::Phase::Running
        );
        let _ = a.update(Act::Pick(Mode::Provider).into());
        emit(&mut a, request(3));
        assert!(given.try_recv().is_err());
        assert_eq!(a.current().pending[0].key, 3);
    }
}

#[test]
fn full_access_mid_turn_is_limited_to_this_turn_and_ordinary_permissions() {
    use huddlemux_core::stream::{Ask, Question};
    let (mut a, asked) = app(Connection::Codex);
    send(&mut a, &asked, "test");
    let _ = a.update(Act::Pick(Mode::Full).into());
    let _ = a.update(Act::Full(true).into());
    let t = a.tab();
    let mut r = Request::new(t.id, t.turn, 8, "Komut".into(), "ls".into());
    assert!(t.grants_tool(&r));
    r.ask.lasting = true;
    assert!(!t.grants_tool(&r));
    r.ask.lasting = false;
    // The deny rules of the user could not be read, or nobody can say what the command does.
    r.ask.unsure = true;
    assert!(!t.grants_tool(&r) && !t.lets_pass(&r));
    r.ask.unsure = false;
    r.limit = Some(std::time::Duration::ZERO);
    assert!(!t.grants_tool(&r));
    r.limit = None;
    r.turn += 1;
    assert!(!t.grants_tool(&r));
    r.turn = t.turn;
    r.id += 1;
    assert!(!t.grants_tool(&r));
    r.id = t.id;
    t.cancelled = true;
    assert!(!t.grants_tool(&r));
    t.cancelled = false;
    for other in [
        Ask::new("MCP aracı", "external"),
        Ask::new("Komut", ""),
        Ask::with_plan("Komut", "Plan"),
        Ask::with_questions(
            "Komut",
            vec![Question {
                free: true,
                ..Question::new("q", "Proje", "Hangi proje?")
            }],
        ),
    ] {
        assert!(!t.grants_tool(&Request::of(t.id, t.turn, 9, other, None)));
    }
    assert!(t.grants_tool(&r));
    end(&mut a);
    assert_eq!(send(&mut a, &asked, "iki").mode, Mode::Full);
    told(&mut a, Some(Mode::Ask));
    r.turn = a.current().turn;
    emit(&mut a, Output::Ask(r));
    assert_eq!(a.current().pending.len(), 1);
}

#[test]
fn full_access_mid_turn_leaves_a_running_plan_alone() {
    for conn in [Connection::Codex, Connection::Claude] {
        let (mut a, asked) = app(conn);
        let _ = a.update(Act::Plan.into());
        assert!(send(&mut a, &asked, "planla").plan);
        let _ = a.update(Act::Plan.into());
        let _ = a.update(Act::Pick(Mode::Full).into());
        let _ = a.update(Act::Full(true).into());
        assert!(!a.current().upgraded());
        end(&mut a);
        let next = send(&mut a, &asked, "uygula");
        assert_eq!((next.mode, next.plan), (Mode::Full, false));
    }
}

#[test]
fn full_access_mid_turn_answers_an_ssh_token_once() {
    for pending in [true, false] {
        let (mut a, _) = App::new();
        a.ssh_saved();
        a.far("Ofis", "/srv/proje".into());
        let asked = a.far_hears();
        a.ssh_offers(&["codex"]);
        a.tab().chat.connection = Connection::Codex;
        a.tab().busy = true;
        a.tab().ssh.as_mut().unwrap().key = 7;
        if pending {
            let _ = a.far_asks();
            assert_eq!(a.current().pending.len(), 1);
        }
        let _ = a.update(Act::Pick(Mode::Full).into());
        let _ = crate::testing::answers(a.update(Act::Full(true).into()));
        for _ in 0..2 {
            let _ = crate::testing::answers(a.far_asks());
        }
        assert!(a.current().pending.is_empty());
        let sent = asked.lock().unwrap();
        let replies: Vec<_> = sent.iter().filter(|v| v["op"] == "answer").collect();
        assert_eq!(replies.len(), 1);
        assert_eq!(replies[0]["token"], "a".repeat(24));
        assert_eq!(replies[0]["key"], 7);
        assert_eq!(replies[0]["allow"], true);
        assert_ne!(replies[0]["session"], true);
    }
}

#[test]
fn a_message_goes_with_the_mode_of_this_window_and_a_turn_brings_back_none() {
    for conn in [Connection::Codex, Connection::Claude] {
        let (mut a, asked) = app(conn);
        let first = send(&mut a, &asked, "bir");
        assert_eq!((first.mode, first.plan), (Mode::Provider, false));
        end(&mut a);
        let _ = a.update(Act::Pick(Mode::Ask).into());
        let _ = a.update(Act::Plan.into());
        let second = send(&mut a, &asked, "iki");
        assert_eq!((second.mode, second.plan), (Mode::Ask, true));
        // The engine gives back a chat that knows neither.
        let back = Chat::at(conn, "/proje".into(), None).unwrap();
        emit(&mut a, Output::Done(Box::new(back), Ok(())));
        assert_eq!(a.current().chat.mode, Mode::Provider);
        let third = send(&mut a, &asked, "üç");
        assert_eq!((third.mode, third.plan), (Mode::Ask, true));
    }
}
#[test]
fn a_new_chat_and_one_with_another_assistant_begin_without_a_mode() {
    let (mut a, asked) = app(Connection::Codex);
    let _ = a.update(Act::Pick(Mode::Edits).into());
    let _ = a.update(Act::Plan.into());
    let _ = send(&mut a, &asked, "bir");
    end(&mut a);
    let _ = a.update(Msg::New(Connection::Codex));
    assert_eq!(a.tabs.len(), 2);
    assert!(a.current().rights.mode == Mode::Provider && !a.current().rights.plan);
    let _ = a.update(Msg::Focus(a.tabs[0].id));
    let _ = a.update(Msg::Switch(Connection::Claude));
    let _ = a.update(Msg::Transfer(
        a.current().id,
        crate::transfer::Act::Go(true),
    ));
    assert_eq!(a.current().chat.connection, Connection::Claude);
    assert!(a.current().rights.mode == Mode::Provider && !a.current().rights.plan);
}
#[test]
fn full_access_is_asked_about_every_time_it_is_picked() {
    let (mut a, asked) = app(Connection::Codex);
    let mut w = Window::new();
    let _ = a.update(Msg::Menu(Menu::Mode));
    let title = "Codex’e tam yetki verilsin mi?";
    for round in 0..2 {
        let _ = a.update(Act::Pick(Mode::Full).into());
        assert!(w.texts(&a).contains(&title.into()), "round {round}");
        assert_eq!(a.current().rights.mode, Mode::Provider);
        let _ = a.update(Msg::Escape);
        assert!(!w.texts(&a).contains(&title.into()));
        assert_eq!(a.current().rights.mode, Mode::Provider);
        // Nothing was asked: this yes belongs to no question.
        let _ = a.update(Act::Full(true).into());
        assert_eq!(a.current().rights.mode, Mode::Provider);
        let _ = a.update(Act::Pick(Mode::Full).into());
        w.settle_on(&mut a, "Tam yetki ver");
        assert_eq!(a.current().rights.mode, Mode::Full);
        assert_eq!(send(&mut a, &asked, "bir").mode, Mode::Full);
        end(&mut a);
        let _ = a.update(Act::Pick(Mode::Provider).into());
        assert_eq!(a.current().rights.mode, Mode::Provider);
    }
}
#[test]
fn nothing_can_be_typed_or_sent_behind_the_question() {
    let (mut a, asked) = app(Connection::Claude);
    let mut w = Window::new();
    w.focus(&a);
    a.tab().draft = text_editor::Content::with_text("Sil");
    let _ = a.update(Act::Pick(Mode::Full).into());
    w.texts(&a);
    let typed = w.press(&a, "x", Modifiers::empty());
    assert!(
        typed.iter().all(|m| !matches!(m, Msg::Edit(_))),
        "{typed:?}"
    );
    assert!(!a.heeds(&Msg::Do(crate::shortcuts::Do::NewChat)));
    let _ = a.update(Msg::Send);
    assert!(asked.try_recv().is_err() && !a.current().busy);
}
#[test]
fn shift_tab_turns_plan_mode_on_and_off_where_there_is_one() {
    let (mut a, _asked) = app(Connection::Claude);
    let mut w = Window::new();
    w.focus(&a);
    for on in [true, false] {
        for msg in w.key(&a, Named::Tab, Modifiers::SHIFT) {
            let _ = a.update(msg);
        }
        assert_eq!(a.current().rights.plan, on);
        assert!(w.focused(&a));
    }
    for conn in [
        Connection::OpenAI,
        Connection::LocalAcp(Profile::Antigravity),
    ] {
        let (a, _asked) = app(conn);
        let mut w = Window::new();
        w.focus(&a);
        let msgs = w.key(&a, Named::Tab, Modifiers::SHIFT);
        assert!(!msgs.iter().any(|m| matches!(m, Msg::Mode(_))), "{conn:?}");
    }
}
#[test]
fn a_typed_command_picks_a_mode_or_asks_for_a_plan() {
    let (mut a, asked) = app(Connection::Codex);
    let _ = a.slash("/mode otomatik");
    assert_eq!(a.current().rights.mode, Mode::Auto);
    let _ = a.slash("/mode ask");
    assert_eq!(a.current().rights.mode, Mode::Ask);
    // A command is no shortcut around the question.
    let _ = a.slash("/mode full");
    assert!(a.current().rights.asks && a.current().rights.mode == Mode::Ask);
    let _ = a.update(Msg::Escape);
    let _ = a.slash("/mode yok");
    assert!(a.current().error.contains("“yok”"));
    assert_eq!(a.current().rights.mode, Mode::Ask);

    let _ = a.slash("/plan");
    assert!(a.current().rights.plan && asked.try_recv().is_err());
    let _ = a.slash("/plan");
    assert!(!a.current().rights.plan);
    let _ = a.slash("/plan Önbelleği yeniden yaz");
    let (chat, text) = sent(&asked);
    assert_eq!((text.as_str(), chat.plan), ("Önbelleği yeniden yaz", true));
}
#[test]
fn an_assistant_without_this_plan_mode_keeps_its_own_command() {
    let (mut a, _asked) = app(Connection::LocalAcp(Profile::Copilot));
    let listed = |a: &App| a.commands("/plan").len();
    assert_eq!(listed(&a), 0);
    let plan = huddlemux_core::stream::CommandInfo {
        name: "plan".into(),
        description: "Create an implementation plan".into(),
        hint: String::new(),
    };
    a.tab().commands = vec![plan];
    assert_eq!(listed(&a), 1);
    assert_eq!(a.judge("/plan şu"), super::super::Line::Message);
    a.tab().chat.connection = Connection::Claude;
    assert_eq!(listed(&a), 2);
    assert_eq!(a.judge("/plan şu"), super::super::Line::Ours);
}
#[test]
fn only_claude_takes_another_mode_while_it_answers() {
    for (conn, now) in [(Connection::Claude, true), (Connection::Codex, false)] {
        let (mut a, asked) = app(conn);
        let _ = a.update(Act::Pick(Mode::Ask).into());
        let _ = send(&mut a, &asked, "bir");
        assert!(a.current().busy);
        let _ = a.update(Act::Pick(Mode::Edits).into());
        assert_eq!(a.current().rights.mode, Mode::Edits);
        assert_eq!(a.current().chat.mode == Mode::Edits, now, "{conn:?}");
        assert_eq!(a.mode_hint().contains("sonraki mesajda"), !now, "{conn:?}");
        told(&mut a, Some(Mode::Ask));
        let line = a.mode_refused().unwrap();
        if now {
            assert_eq!(a.mode_shown().unwrap().0, Mode::Ask);
            assert!(line.contains("kabul etmedi"));
            told(&mut a, Some(Mode::Edits));
            assert_eq!(a.mode_refused(), None);
        } else {
            assert_eq!(a.mode_shown().unwrap().0, Mode::Edits);
            assert!(line.contains("sonraki mesajında"));
        }
        end(&mut a);
        assert_eq!(send(&mut a, &asked, "iki").mode, Mode::Edits);
    }
}
#[test]
fn the_chip_names_the_mode_that_is_in_force() {
    let (mut a, asked) = app(Connection::Codex);
    let mut w = Window::new();
    let mut shows = |a: &App, words: &str| w.texts(a).iter().any(|t| t == words);
    assert!(shows(&a, "Kendi ayarların"));
    let _ = a.update(Act::Pick(Mode::Auto).into());
    assert!(shows(&a, "Otomatik"));
    let _ = send(&mut a, &asked, "bir");
    // An administrator allows less.
    told(&mut a, Some(Mode::Ask));
    assert!(shows(&a, "Önce sor") && !shows(&a, "Otomatik"));
    assert!(a.mode_hint().contains("Otomatik") && a.mode_hint().contains("Önce sor"));
    // The next message is about another mode, of which nothing is known yet.
    let _ = a.update(Act::Pick(Mode::Edits).into());
    assert!(shows(&a, "Düzenlemeler serbest"));
    // What comes now is still about the turn that runs.
    told(&mut a, None);
    assert!(shows(&a, "Düzenlemeler serbest"));
    let _ = a.update(Act::Pick(Mode::Auto).into());
    assert!(shows(&a, "Asistanın modu"));
    told(&mut a, Some(Mode::Auto));
    assert!(shows(&a, "Otomatik"));
}
#[test]
fn every_mode_explains_itself_on_one_line() {
    let mut w = Window::new();
    for conn in [Connection::Codex, Connection::Claude] {
        let (mut a, _asked) = app(conn);
        let _ = a.update(Msg::Menu(Menu::Mode));
        let rows = a.mode_rows();
        assert_eq!(rows.len(), 5);
        for row in rows {
            let spot = w.spot(&a, &row.about).expect(&row.about);
            let needs = crate::fit::measure(&row.about, 12.5, crate::theme::face());
            assert!(spot.width >= needs, "{}: {spot:?}", row.about);
        }
        // The settings of the assistant in use, not of another one.
        let texts = w.texts(&a);
        let own = |name: &str| texts.contains(&format!("{name} içindeki ayarların geçerli olur."));
        assert_eq!(own("Codex"), conn == Connection::Codex);
        assert_eq!(own("Claude Code"), conn == Connection::Claude);
    }
}
/// What of a menu is out of view, and how far down its texts reach.
#[derive(Default)]
struct Reach {
    choices: Option<Rectangle>,
    hidden: f32,
    low: f32,
    high: f32,
}
impl Operation for Reach {
    fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
        each(self)
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _: iced::Vector,
        _: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::new("choices")) {
            self.choices = Some(bounds);
        }
        self.hidden = content.height - bounds.height
    }
    fn text(&mut self, _: Option<&Id>, bounds: Rectangle, _: &str) {
        self.low = self.low.max(bounds.y + bounds.height);
        self.high = self.high.min(bounds.y)
    }
}
#[test]
fn effort_menu_follows_the_box_after_a_display_change_without_a_resize_event() {
    let (mut a, asked) = app(Connection::Codex);
    send(&mut a, &asked, "test");
    end(&mut a);
    assert!(!a.starts());
    for (old, actual) in [(1440., 900.), (720., 1200.)] {
        let _ = a.update(Msg::Size(Size::new(1440., old)));
        let mut window = Window::of(Size::new(1440., actual));
        window.texts(&a);
        window.settle(&mut a);
        let _ = a.update(Msg::Menu(Menu::Effort));
        window.settle(&mut a);
        let b = a.current().composer_bounds;
        let mut reach = Reach::default();
        window.operate(&a, &mut reach);
        let list = reach.choices.expect("visible effort choices");
        let gap = b.y - list.y - list.height;
        assert!((0.0..32.).contains(&gap), "{b:?} {list:?} gap {gap}");
    }
}
#[test]
fn every_mode_is_in_view_wherever_the_box_stands() {
    let r = crate::testing::renderer();
    let (mut a, _asked) = app(Connection::Claude);
    for (width, height) in [(760., 520.), (608., 416.), (1366., 768.)] {
        let _ = a.update(Msg::Size(Size::new(width, height)));
        // On the page of a new chat, and at the end of one that has begun.
        for y in [height * 0.4, height - 130.] {
            a.tab().composer_bounds = Rectangle::new((60., y).into(), (width - 120., 90.).into());
            a.menu = Some(Menu::Mode);
            let mut menu = a.choices(a.ink()).expect("a menu");
            let mut tree = Tree::new(&menu);
            let limits = Limits::new(Size::ZERO, Size::new(width, height));
            let node = menu.as_widget_mut().layout(&mut tree, &r, &limits);
            let mut reach = Reach::default();
            let mut op = black_box::<(), ()>(&mut reach);
            menu.as_widget_mut()
                .operate(&mut tree, Layout::new(&node), &r, &mut op);
            drop(op);
            let place = format!("{width}x{height}, box at {y}");
            assert!(reach.hidden <= 0.5, "{} hidden at {place}", reach.hidden);
            assert!(reach.low < height && reach.high >= 0., "{place}");
        }
    }
}
#[test]
fn one_choice_has_one_name() {
    let (mut a, _asked) = app(Connection::Claude);
    let mut w = Window::new();
    let _ = a.update(Msg::Menu(Menu::Mode));
    assert!(w.texts(&a).contains(&NAME.into()));
    assert!(a.mode_hint().starts_with(NAME));
    let note = |a: &App| {
        let rows = a.commands("/mode");
        let row = rows.into_iter().find(|row| row.title == "/mode");
        row.unwrap().note
    };
    assert_eq!(note(&a), NAME);
    // On an older host an ACP agent has only modes of its own, and they are called so.
    let _ = a.update(Msg::Escape);
    a.far_from("Ofis", "/srv/proje".into(), true);
    a.tab().chat.connection = Connection::LocalAcp(Profile::Copilot);
    let _ = a.update(Msg::Menu(Menu::Mode));
    assert!(w.texts(&a).contains(&OWN.into()));
    assert_eq!(note(&a), OWN);
}
#[test]
fn a_mode_that_was_refused_is_told_below_the_box() {
    let (mut a, asked) = app(Connection::Claude);
    let mut w = Window::new();
    let _ = a.update(Act::Pick(Mode::Auto).into());
    let _ = send(&mut a, &asked, "bir");
    let words = "“Önce sor” geçerli, Claude “Otomatik” seçimini kabul etmedi";
    assert!(!w.texts(&a).iter().any(|t| t == words));
    told(&mut a, Some(Mode::Ask));
    end(&mut a);
    assert!(w.texts(&a).iter().any(|t| t == words));
    // What Ortak has to say about the last key comes first.
    a.tab().notice = "Kopyalandı".into();
    assert!(!w.texts(&a).iter().any(|t| t == words));
    a.tab().notice.clear();
    let _ = a.update(Act::Pick(Mode::Ask).into());
    assert!(!w.texts(&a).iter().any(|t| t == words));
}
#[test]
fn chats_without_these_modes_say_so() {
    let (mut a, _asked) = app(Connection::OpenAI);
    let _ = a.update(Msg::Menu(Menu::Mode));
    let texts = Window::new().texts(&a);
    let why = "Bu sohbette araç çalışmaz, izin de gerekmez.";
    assert!(texts.iter().any(|t| t == why));
    let _ = a.update(Act::Pick(Mode::Auto).into());
    assert_eq!(a.current().rights.mode, Mode::Provider);
}
#[test]
fn an_older_host_decides_how_freely_the_assistant_works() {
    let (mut a, _asked) = app(Connection::Claude);
    a.far_from("Ofis", "/srv/proje".into(), true);
    a.tab().chat.connection = Connection::Claude;
    for act in [Act::Pick(Mode::Auto), Act::Pick(Mode::Full), Act::Plan] {
        let _ = a.update(act.into());
    }
    let r = &a.current().rights;
    assert_eq!((r.mode, r.plan, r.asks), (Mode::Provider, false, false));
    assert!(!Window::new().texts(&a).contains(&"Kendi ayarların".into()));
    // Whatever stood there before is not sent along.
    a.tab().rights.mode = Mode::Edits;
    a.tab().rights.plan = true;
    a.tab().arm();
    let chat = &a.current().chat;
    assert_eq!((chat.mode, chat.plan), (Mode::Provider, false));
}

#[test]
fn a_refused_mode_change_is_visible_even_while_the_footer_is_loading() {
    let (mut a, _) = App::new();
    a.far("Ofis", "/srv/proje".into());
    let _asked = a.far_says(|_| Err("Oturum değişti.".into()));
    let t = a.tab();
    t.ssh.as_mut().unwrap().key = 7;
    (t.chat.mode, t.rights.mode, t.busy) = (Mode::Ask, Mode::Ask, true);
    let task = a.update(Act::Pick(Mode::Edits).into());
    crate::testing::run(&mut a, task, |msg| matches!(msg, Msg::Ssh(_)));
    assert!(a.current().response.is_none());
    assert_eq!(a.mode_shown().unwrap().0, Mode::Ask);
    let hint = a.mode_hint();
    assert!(
        hint.contains("Önce sor") && hint.contains("Oturum değişti."),
        "{hint}"
    );
    assert!(a.mode_refused().unwrap().contains("Oturum değişti."));
    a.tab().mode_told(None);
    assert_eq!(a.mode_shown().unwrap().1, "Asistanın modu");
    assert!(a.mode_hint().contains("Oturum değişti."));
}

#[test]
fn a_chat_over_ssh_sends_what_was_picked_with_the_message() {
    let (mut a, _) = App::new();
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    let asked = a.far_hears();
    assert!(a.current().governed());
    let _ = a.update(Act::Pick(Mode::Full).into());
    assert!(a.asks_full(), "also asked there, every time");
    let _ = a.update(Act::Full(false).into());
    let _ = a.update(Act::Pick(Mode::Ask).into());
    let _ = a.update(Act::Plan.into());
    a.tab().draft = text_editor::Content::with_text("Planla");
    let task = a.update(Msg::Send);
    let _ = crate::testing::answers(task);
    let sent = asked.lock().unwrap();
    let sent = sent.iter().find(|v| v["op"] == "send").expect("sent");
    assert_eq!(
        (&sent["mode"], &sent["plan"]),
        (&"ask".into(), &true.into())
    );
}

/// An agent that told of two modes of its own.
fn agent() -> (App, Receiver<Input>) {
    let (mut a, asked) = app(Connection::LocalAcp(Profile::Antigravity));
    a.tab().options.mode = huddlemux_core::stream::OptionList {
        id: "mode".into(),
        current: "auto".into(),
        items: vec![
            ("auto".into(), "Auto".into()),
            ("plan".into(), "Planning".into()),
        ],
        ..Default::default()
    };
    (a, asked)
}
#[test]
fn an_agent_gets_full_access_from_the_same_menu() {
    let (mut a, asked) = agent();
    let mut w = Window::new();
    // Its own mode stands on the chip, and there is no plan mode of Ortak.
    let shown = w.texts(&a);
    assert!(shown.contains(&"Auto".into()) && !shown.contains(&"Plan".into()));
    let _ = a.update(Msg::Menu(Menu::Mode));
    let texts = w.texts(&a);
    for words in [
        NAME,
        "Kendi ayarların",
        "Antigravity içindeki ayarların geçerli olur.",
        "Tam yetki",
        "Antigravity çalışma modu",
        "Planning",
    ] {
        assert!(texts.iter().any(|t| t == words), "{words}: {texts:?}");
    }
    assert!(!texts.iter().any(|t| t == "Önce sor"));
    let _ = a.update(Act::Pick(Mode::Ask).into());
    assert_eq!(a.current().rights.mode, Mode::Provider);
    let _ = a.slash("/mode bypass");
    assert!(a.asks_full());
    w.settle_on(&mut a, "Tam yetki ver");
    assert!(w.texts(&a).contains(&"Tam yetki".into()));
    assert_eq!(send(&mut a, &asked, "bir").mode, Mode::Full);
    // It counts for the answer that runs, too.
    let _ = a.update(Act::Pick(Mode::Provider).into());
    assert_eq!(a.current().chat.mode, Mode::Provider);
    end(&mut a);
    // Its own modes still go to the agent.
    let _ = a.update(Msg::Pick("mode".into(), "plan".into()));
    assert_eq!(a.current().rights.mode, Mode::Provider);
    assert!(a.current().error.is_empty());
}
#[test]
fn full_access_of_an_agent_over_ssh_needs_a_host_that_knows_it() {
    for old in [false, true] {
        let (mut a, _) = App::new();
        a.ssh_saved();
        a.far_from("Ofis", "/srv/proje".into(), old);
        a.tab().chat.connection = Connection::LocalAcp(Profile::Antigravity);
        a.ssh_offers(&["claude", "agy"]);
        let asked = a.far_hears();
        let _ = a.update(Act::Pick(Mode::Full).into());
        assert_eq!(a.asks_full(), !old);
        let _ = a.update(Act::Full(true).into());
        a.tab().draft = text_editor::Content::with_text("Derle");
        let task = a.update(Msg::Send);
        let _ = crate::testing::answers(task);
        let sent = asked.lock().unwrap();
        let sent = sent.iter().find(|v| v["op"] == "send");
        let mode = sent.map(|v| v["mode"].clone()).unwrap_or_default();
        assert_eq!(mode == "full", !old, "{sent:?}");
    }
}

#[test]
fn slash_commands_accept_english_and_turkish_arguments() {
    let (mut a, _) = App::new();
    a.tab().chat.connection = Connection::Claude;
    let _ = a.slash("/mode ask first");
    assert_eq!(a.current().rights.mode, Mode::Ask);
    let _ = a.slash("/mode edits allowed");
    assert_eq!(a.current().rights.mode, Mode::Edits);
    let _ = a.slash("/mode automatic");
    assert_eq!(a.current().rights.mode, Mode::Auto);
    let _ = a.slash("/mode default");
    assert_eq!(a.current().rights.mode, Mode::Provider);
    let _ = a.slash("/mode full access");
    assert!(a.asks_full());
    let _ = a.update(Act::Full(false).into());
    let _ = a.slash("/effort very high");
    assert_eq!(a.current().chat.effort.as_deref(), Some("xhigh"));
    let _ = a.slash("/effort yüksek");
    assert_eq!(a.current().chat.effort.as_deref(), Some("high"));
    let _ = a.slash("/effort automatic");
    assert_eq!(a.current().chat.effort, None);
    let _ = a.slash("/thinking detailed");
    assert_eq!(a.prefs.detail, huddlemux_core::progress::Detail::High);
    let _ = a.slash("/thinking özet");
    assert_eq!(a.prefs.detail, huddlemux_core::progress::Detail::Medium);
    let _ = a.slash("/thinking all");
    assert_eq!(a.prefs.detail, huddlemux_core::progress::Detail::Full);
    let _ = a.slash("/model automatic");
    assert_eq!(a.current().chat.model, None);
}

#[test]
fn a_remembered_yes_is_for_new_chats_of_this_computer_until_it_is_taken_back() {
    let (mut a, _asked) = app(Connection::Claude);
    let new = |a: &App, id: Option<&str>, space: Option<&str>| {
        let mut chat = a.current().chat.clone();
        (chat.id, chat.mode) = (id.map(Into::into), Mode::Ask);
        let mut tab = Tab::new(99, chat, String::new());
        tab.rights.mode = Mode::Ask;
        tab.ssh = space.map(|space| crate::ssh::Target {
            space: space.into(),
            ..Default::default()
        });
        a.apply_bypass_policy(&mut tab);
        tab.rights.mode
    };
    for policy in [1, 2] {
        a.prefs.bypass_policy = policy;
        let _ = a.mode_act(Act::Pick(Mode::Full));
        let _ = a.mode_act(Act::Full(true));
        assert_eq!(new(&a, None, None), Mode::Full);
        assert_eq!(new(&a, Some("eski"), None), Mode::Ask);
        assert_eq!(new(&a, None, Some("ofis#p1")), Mode::Ask);
        let _ = a.mode_act(Act::Pick(Mode::Ask));
        assert_eq!(new(&a, None, None), Mode::Ask, "{policy}");
    }
}

/// Full access for this chat, and the answer to a first message with it. Its assistant can
/// still go on by itself.
fn freed(conn: Connection) -> (App, Receiver<Input>) {
    let (mut a, asked) = app(conn);
    let _ = a.update(Act::Pick(Mode::Full).into());
    let _ = a.update(Act::Full(true).into());
    assert_eq!(send(&mut a, &asked, "bir").mode, Mode::Full);
    end(&mut a);
    a.current().worker.as_ref().unwrap().attend();
    (a, asked)
}
fn shows(a: &App, words: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t == words)
}
/// The assistant begins by itself. Gives the mode that counts for it.
fn begins(a: &mut App, asked: &Receiver<Input>) -> Mode {
    emit(a, Output::Speaks);
    let input = asked.try_recv().expect("somebody listens");
    assert!(matches!(input.cmd, Command::Listen) && a.current().busy);
    input.chat.mode
}
#[test]
fn what_an_assistant_does_by_itself_keeps_to_the_mode_in_the_box() {
    for conn in [
        Connection::LocalAcp(Profile::Antigravity),
        Connection::Claude,
    ] {
        let (mut a, asked) = freed(conn);
        let _ = a.update(Act::Pick(Mode::Provider).into());
        let turn = a.current().turn;
        let told = a.current().worker.as_ref().unwrap().told_mode();
        assert_eq!(told, Some((turn, Mode::Provider)), "{conn:?}");
        assert!(shows(&a, "Kendi ayarların") && !shows(&a, "Tam yetki"));
        assert_eq!(begins(&mut a, &asked), Mode::Provider, "{conn:?}");
    }
}
#[test]
fn the_box_says_that_codex_keeps_full_access_until_the_next_message() {
    let (mut a, asked) = freed(Connection::Codex);
    let line = "Şu an “Tam yetki” sürüyor, “Önce sor” sonraki mesajında geçerli olur";
    let _ = a.update(Act::Pick(Mode::Ask).into());
    // Codex goes on for its goal, before a turn of its own and in it.
    assert!(shows(&a, "Tam yetki") && shows(&a, line) && !shows(&a, "Önce sor"));
    assert_eq!(begins(&mut a, &asked), Mode::Full);
    assert!(shows(&a, "Tam yetki") && shows(&a, line));
    end(&mut a);
    assert_eq!(send(&mut a, &asked, "iki").mode, Mode::Ask);
    assert!(shows(&a, "Önce sor") && !shows(&a, "Tam yetki") && !shows(&a, line));
    // Less than before is news as well, more is not.
    let _ = a.update(Act::Pick(Mode::Auto).into());
    assert!(shows(&a, "Otomatik"));
}
#[test]
fn full_access_picked_after_the_answer_counts_for_what_comes_then() {
    let (mut a, asked) = app(Connection::Claude);
    let _ = a.update(Act::Pick(Mode::Ask).into());
    send(&mut a, &asked, "bir");
    end(&mut a);
    a.current().worker.as_ref().unwrap().told_mode();
    let _ = a.update(Act::Pick(Mode::Full).into());
    let _ = a.update(Act::Full(true).into());
    // Its process cannot be set free now. The window says yes to what it asks for.
    assert_eq!(a.current().worker.as_ref().unwrap().told_mode(), None);
    assert_eq!(begins(&mut a, &asked), Mode::Ask);
    assert!(a.current().upgraded());
    let _ = a.update(Act::Pick(Mode::Ask).into());
    assert!(!a.current().upgraded());
}
