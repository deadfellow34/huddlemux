//! The composer keeps its editor state (focus, IME) while the busy line above
//! it comes and goes. iced matches widget state by child position.
use crate::{
    app::{App, Doc, Menu, Msg},
    follow::Action,
    testing::{WINDOW, Window},
    worker::{Command, Handle, Input, Output, Request, Wire},
};
use iced::{Size, keyboard::Modifiers, widget::text_editor};

/// A tab with one finished exchange, so a new turn only adds messages.
fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a.tab().chat.cwd = "/proje".into();
    a.tab().add_doc(Doc::new(true, "Soru".into()));
    a.tab().add_doc(Doc::new(false, "Yanıt".into()));
    a
}

/// What dispatch() does to the tab, without its focus() task.
fn start_turn(a: &mut App, turn: u64) {
    a.tab().turn = turn;
    a.tab().busy = true;
    a.tab().begin_attempt("Testleri çalıştır".into(), None);
}

fn emit(a: &mut App, turn: u64, value: Output) {
    let _ = a.update(Msg::Wire(Wire {
        id: a.current().id,
        turn,
        value,
        #[cfg(feature = "visual-test")]
        arrived: std::time::Instant::now(),
    }));
}
fn end_turn(a: &mut App, turn: u64) {
    let chat = a.current().chat.clone();
    emit(a, turn, Output::Done(Box::new(chat), Ok(())))
}

#[test]
fn composer_keeps_focus_when_the_turn_ends() {
    let mut a = app();
    start_turn(&mut a, 1);
    let mut w = Window::new();
    // The user clicks into the composer during the turn and types on.
    w.focus(&a);
    assert!(a.busy_line().is_some() && w.focused(&a));
    end_turn(&mut a, 1);
    assert!(a.busy_line().is_none());
    assert!(w.focused(&a), "the busy line left and took the focus");
}

#[test]
fn composer_keeps_focus_when_a_queued_turn_starts() {
    let mut a = app();
    let mut w = Window::new();
    w.focus(&a);
    assert!(a.busy_line().is_none() && w.focused(&a));
    start_turn(&mut a, 1);
    assert!(a.busy_line().is_some());
    assert!(w.focused(&a), "the busy line came and took the focus");
}

#[test]
fn composer_keeps_focus_when_something_appears_above_it() {
    let mut a = app();
    start_turn(&mut a, 1);
    let mut w = Window::new();
    w.focus(&a);
    let ask = Request::new(
        a.current().id,
        1,
        5,
        "Bash".into(),
        r#"{"command":"ls"}"#.into(),
    );
    emit(&mut a, 1, Output::Ask(ask));
    assert!(a.current().waiting());
    assert!(w.focused(&a), "the permission card came and took the focus");
    a.tab().error = "Bir şey oldu.".into();
    a.tab().follow = false;
    assert!(w.focused(&a), "an error took the focus");
    emit(&mut a, 1, Output::Withdraw(5));
    assert!(!a.current().waiting());
    assert!(w.focused(&a), "the permission card left and took the focus");
}

fn write(a: &mut App, text: &str) {
    let paste = text_editor::Edit::Paste(std::sync::Arc::new(text.to_owned()));
    let _ = a.update(Msg::Edit(text_editor::Action::Edit(paste)));
}
/// A turn that runs in the open chat; the receiver gets the turns after it.
fn running(a: &mut App) -> std::sync::mpsc::Receiver<Input> {
    let (worker, asked) = Handle::idle();
    a.tab().worker = Some(worker);
    start_turn(a, 1);
    asked
}
fn answer(a: &mut App) {
    emit(a, 1, Output::Delta("Tamam.".into()));
    end_turn(a, 1)
}
fn sent(asked: &std::sync::mpsc::Receiver<Input>) -> (String, Option<String>, Option<String>) {
    let input = asked.try_recv().expect("nothing was sent");
    let Command::Send(message) = input.cmd else {
        panic!("not a message")
    };
    (message.text, input.chat.model, input.chat.effort)
}

#[test]
fn subagent_limit_follows_the_local_or_ssh_chat() {
    use huddlemux_core::connection::Connection;
    use std::num::NonZeroU8;
    for remote in [None, Some(false), Some(true)] {
        let mut a = app();
        let local = NonZeroU8::new(5);
        a.prefs.agent_limits.set(Connection::Claude, false, local);
        a.prefs
            .agent_limits
            .set(Connection::Claude, true, NonZeroU8::new(20));
        if let Some(old) = remote {
            a.ssh_saved();
            a.far_from("Ofis", "/srv/proje".into(), old);
            let asked = a.far_hears();
            a.tab().draft = text_editor::Content::with_text("Derle");
            let _ = crate::testing::answers(a.update(Msg::Send));
            let heard = asked.lock().unwrap();
            let send = heard.iter().find(|v| v["op"] == "send");
            if old {
                assert!(send.is_none());
                assert!(a.current().error.contains("SSH"));
                assert_eq!(a.current().draft.text(), "Derle");
            } else {
                assert_eq!(send.unwrap()["subagent_limit"], 20);
            }
        } else {
            a.tab().chat.connection = Connection::Claude;
            let (worker, asked) = Handle::idle();
            a.tab().worker = Some(worker);
            write(&mut a, "Derle");
            let _ = a.update(Msg::Send);
            assert_eq!(asked.try_recv().unwrap().chat.subagent_limit, local);
        }
    }
}

#[test]
fn the_subagent_menu_overrides_only_this_chat_and_applies_on_the_next_send() {
    use std::num::NonZeroU8;
    for connection in crate::platform::limits::SUPPORTED {
        let mut a = app();
        a.tab().chat.connection = connection;
        a.prefs
            .agent_limits
            .set(connection, false, NonZeroU8::new(3));
        let id = a.current().id;
        let asked = running(&mut a);
        let _ = a.update(Msg::Menu(Menu::AgentLimit));
        let rows = a.picker().unwrap();
        // In a chat with Claude Code the menu begins with who does the work.
        let first = rows.iter().position(|row| row.title == "Varsayılan");
        let rows = &rows[first.unwrap()..];
        assert_eq!(rows.len(), 7);
        assert!(rows[0].on && rows[0].hint.contains('3'));
        let _ = a.update(rows[5].msg.clone());
        assert_eq!(a.agent_limit(), NonZeroU8::new(20));
        assert_eq!(a.current().chat.subagent_limit, None);
        answer(&mut a);
        write(&mut a, "Devam");
        let _ = a.update(Msg::Send);
        assert_eq!(
            asked.try_recv().unwrap().chat.subagent_limit,
            NonZeroU8::new(20)
        );
        let _ = a.update(Msg::New(connection));
        assert_eq!(a.agent_limit(), NonZeroU8::new(3));
        let _ = a.update(Msg::Focus(id));
        assert_eq!(a.agent_limit(), NonZeroU8::new(20));
        let _ = a.update(Msg::AgentLimit(None));
        assert_eq!(a.agent_limit(), NonZeroU8::new(3));
    }
}

#[test]
fn the_limit_menu_takes_a_custom_number_without_editing_the_draft() {
    use iced::keyboard::key::Named;
    let mut a = app();
    a.left = false;
    write(&mut a, "Taslak");
    let mut w = Window::new();
    w.settle_on(&mut a, "Alt ajanlar");
    assert_eq!(a.menu, Some(Menu::AgentLimit));
    for msg in w.clicked(&a, "Özel sayı") {
        let task = a.update(msg);
        let _ = w.carry(&a, task);
    }
    for digit in ["4", "2"] {
        for msg in w.press(&a, digit, Modifiers::empty()) {
            let _ = a.update(msg);
        }
    }
    for msg in w.key(&a, Named::Enter, Modifiers::empty()) {
        let _ = a.update(msg);
    }
    assert_eq!(a.menu, None);
    assert_eq!(a.agent_limit().map(|n| n.get()), Some(42));
    assert_eq!(a.current().draft.text(), "Taslak");
}

#[test]
fn a_custom_subagent_limit_is_checked_and_sent_over_ssh() {
    let mut a = app();
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    let requests = a.far_hears();
    let _ = a.update(Msg::Menu(Menu::AgentLimit));
    let custom = a.picker().unwrap().pop().unwrap();
    let _ = a.update(custom.msg);
    for bad in ["", "x", "0", "256"] {
        let _ = a.update(Msg::LimitInput(bad.to_owned()));
        assert!(a.chosen().is_none());
    }
    let _ = a.update(Msg::LimitInput("37".into()));
    let _ = a.update(a.chosen().unwrap());
    assert_eq!(a.limit_label(), "Alt ajanlar · 37");
    a.tab().draft = text_editor::Content::with_text("Derle");
    let _ = crate::testing::answers(a.update(Msg::Send));
    let all = requests.lock().unwrap();
    assert!(
        all.iter()
            .any(|r| r["op"] == "send" && r["subagent_limit"] == 37)
    );
}

#[test]
fn enter_during_a_turn_queues_the_message() {
    let mut a = app();
    let asked = running(&mut a);
    let mut w = Window::new();
    w.focus(&a);
    write(&mut a, "Sonra testleri çalıştır");
    let _ = a.update(Msg::Send);
    let f = &a.current().followups;
    assert_eq!(f.queue.rows()[0].text, "Sonra testleri çalıştır");
    assert!(f.show && !f.queue.paused);
    assert!(a.current().draft.text().trim().is_empty());
    assert!(w.focused(&a), "the queue came and took the focus");
    // Nothing is sent before the turn has ended.
    assert!(asked.try_recv().is_err());
    answer(&mut a);
    assert_eq!(sent(&asked).0, "Sonra testleri çalıştır");
    assert!(a.current().busy && a.current().followups.queue.rows().is_empty());
}

#[test]
fn a_choice_made_during_a_turn_is_for_the_message_after_it() {
    let mut a = app();
    let asked = running(&mut a);
    write(&mut a, "Sıradaki");
    let _ = a.update(Msg::Send);
    let _ = a.update(Msg::Pick("model".into(), "gpt-6.2-sol".into()));
    let _ = a.update(Msg::Pick("effort".into(), "low".into()));
    // Another model drops the effort that was picked for the one before.
    let _ = a.update(Msg::Pick("model".into(), "gpt-6.3-astra".into()));
    let _ = a.update(Msg::Pick("effort".into(), "high".into()));
    let t = a.current();
    assert!(t.chat.model.is_none() && t.chat.effort.is_none());
    assert_eq!(t.model_id(), Some("gpt-6.3-astra"));
    assert_eq!(t.model_name().as_deref(), Some("GPT-6.3 Astra"));
    assert_eq!(a.effort_level().as_deref(), Some("high"));
    answer(&mut a);
    let (text, model, effort) = sent(&asked);
    assert_eq!(text, "Sıradaki");
    assert_eq!(model.as_deref(), Some("gpt-6.3-astra"));
    assert_eq!(effort.as_deref(), Some("high"));
    assert!(a.current().picks.is_empty());
}

#[test]
fn the_effort_menu_says_what_automatic_means() {
    let mut a = app();
    a.tab().chat.model = Some("gpt-6.3-astra".into());
    a.tab().state.effort = "high".into();
    let _ = a.update(Msg::Menu(Menu::Effort));
    let rows = a.picker().unwrap();
    assert_eq!(
        (rows[0].id(), rows[0].hint.as_str()),
        ("auto", "Şu an yüksek")
    );
    // Enter must not pick a level nobody chose.
    assert!(rows[0].on && rows.iter().filter(|r| r.on).count() == 1);
    let _ = a.update(Msg::Pick("effort".into(), "low".into()));
    let _ = a.update(Msg::Menu(Menu::Effort));
    let on: Vec<_> = a.picker().unwrap().into_iter().filter(|r| r.on).collect();
    assert_eq!((on.len(), on[0].id()), (1, "low"));
}

#[test]
fn a_choice_that_is_refused_holds_the_queue() {
    let mut a = app();
    let asked = running(&mut a);
    write(&mut a, "Sıradaki");
    let _ = a.update(Msg::Send);
    let _ = a.update(Msg::Pick("effort".into(), "böyle bir düzey yok".into()));
    answer(&mut a);
    let t = a.current();
    assert!(!t.error.is_empty() && t.followups.queue.paused && !t.busy);
    assert!(asked.try_recv().is_err());
}

#[test]
fn an_open_edit_only_delays_the_queue() {
    for fails in [false, true] {
        let mut a = app();
        let asked = running(&mut a);
        write(&mut a, "Sıradaki");
        let _ = a.update(Msg::Send);
        let id = a.current().followups.queue.rows()[0].id;
        let _ = a.update(Msg::Queue(Action::Edit(id)));
        if fails {
            let chat = Box::new(a.current().chat.clone());
            emit(&mut a, 1, Output::Done(chat, Err("koptu".into())))
        } else {
            answer(&mut a)
        }
        assert!(asked.try_recv().is_err(), "sent while it was being edited");
        let more = text_editor::Edit::Paste(std::sync::Arc::new(" iş".to_owned()));
        let _ = a.update(Msg::Queue(Action::Text(text_editor::Action::Edit(more))));
        let _ = a.update(Msg::Queue(Action::Save));
        assert!(a.current().followups.editing.is_none());
        if fails {
            // A turn that went wrong stops the queue; the user decides.
            assert!(a.current().followups.queue.paused);
            assert!(asked.try_recv().is_err());
        } else {
            assert_eq!(sent(&asked).0, "Sıradaki iş");
        }
    }
}

#[test]
fn the_queue_goes_on_behind_another_chat() {
    let mut a = app();
    let asked = running(&mut a);
    write(&mut a, "Arkada sürsün");
    let _ = a.update(Msg::Send);
    let behind = a.current().id;
    let _ = a.update(Msg::New(huddlemux_core::connection::Connection::Claude));
    write(&mut a, "Yarım taslak");
    let _ = a.update(Msg::Menu(Menu::Model));
    let open = a.current().id;
    assert_ne!(open, behind);
    for value in [
        Output::Delta("Tamam.".into()),
        Output::Done(Box::new(a.tabs[0].chat.clone()), Ok(())),
    ] {
        let _ = a.update(Msg::Wire(Wire {
            id: behind,
            turn: 1,
            value,
            #[cfg(feature = "visual-test")]
            arrived: std::time::Instant::now(),
        }));
    }
    assert_eq!(sent(&asked).0, "Arkada sürsün");
    assert!(a.tabs[0].busy);
    // The open chat was not touched.
    assert_eq!(a.current().id, open);
    assert_eq!(a.current().draft.text().trim_end(), "Yarım taslak");
    assert!(a.menu == Some(Menu::Model) && !a.current().busy);
}

#[test]
fn commands_run_during_a_turn_and_never_join_the_queue() {
    let mut a = app();
    let _asked = running(&mut a);
    write(&mut a, "/hud");
    assert!(a.picker().is_some_and(|rows| rows.len() == 1));
    let shown = a.current().show_hud;
    let _ = a.update(Msg::Send);
    assert_ne!(a.current().show_hud, shown);
    write(&mut a, "/hud");
    let _ = a.update(Msg::Queue(Action::Now));
    assert_eq!(a.current().show_hud, shown);
    assert!(a.current().followups.queue.rows().is_empty());
}

#[test]
fn a_waiting_message_cannot_become_a_command() {
    let mut a = app();
    let asked = running(&mut a);
    write(&mut a, "/tmp/a.txt oku");
    let _ = a.update(Msg::Send);
    let id = a.current().followups.queue.rows()[0].id;
    let mut save = |text: &str| {
        a.tab().error.clear();
        let _ = a.update(Msg::Queue(Action::Edit(id)));
        let all = text_editor::Action::SelectAll;
        let paste = text_editor::Edit::Paste(std::sync::Arc::new(text.to_owned()));
        for action in [all, text_editor::Action::Edit(paste)] {
            let _ = a.update(Msg::Queue(Action::Text(action)));
        }
        let _ = a.update(Msg::Queue(Action::Save));
        let t = a.current();
        let row = t.followups.queue.rows()[0].text.clone();
        (row, t.error.is_empty())
    };
    // The same path with other words is still a message.
    let path = "/tmp/a.txt özetle";
    assert_eq!(save(path), (path.to_owned(), true));
    for command in ["/run ls", "/yok"] {
        assert_eq!(save(command), (path.to_owned(), false), "{command}");
    }
    let _ = a.update(Msg::Queue(Action::Leave));
    answer(&mut a);
    assert_eq!(sent(&asked).0, path);
}

#[test]
fn arrows_move_through_a_text_that_only_looks_like_a_command() {
    use iced::keyboard::{self, Key, key};
    let mut a = app();
    let mut w = Window::new();
    write(&mut a, "/tmp/a.txt\nbu dosyayı oku");
    w.focus(&a);
    let up = iced::Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Named(key::Named::ArrowUp),
        modified_key: Key::Named(key::Named::ArrowUp),
        physical_key: key::Physical::Code(key::Code::ArrowUp),
        location: keyboard::Location::Standard,
        modifiers: Modifiers::empty(),
        text: None,
        repeat: false,
    });
    let line = |a: &App| a.current().draft.cursor().position.line;
    assert_eq!(line(&a), 1);
    for msg in w.send(&a, &up, iced::mouse::Cursor::Unavailable) {
        let _ = a.update(msg);
    }
    assert_eq!(line(&a), 0);
}

#[test]
fn escape_closes_the_list_of_commands_until_typing_goes_on() {
    let mut a = app();
    write(&mut a, "/mo");
    assert!(a.picker().is_some());
    let _ = a.update(Msg::Escape);
    assert!(a.picker().is_none());
    assert_eq!(a.current().draft.text().trim_end(), "/mo");
    write(&mut a, "d");
    assert!(a.picker().is_some());
}

#[test]
fn a_menu_closes_when_the_window_really_changes_its_size() {
    let mut a = app();
    let _ = a.update(Msg::Menu(Menu::Effort));
    let _ = a.update(Msg::Size(WINDOW));
    assert!(a.menu.is_some());
    let _ = a.update(Msg::Size(Size::new(1000., 700.)));
    assert!(a.menu.is_none());
}

#[test]
fn a_shortcut_does_not_type_its_letter() {
    let a = app();
    let mut w = Window::new();
    w.focus(&a);
    let typed = |messages: Vec<Msg>| messages.iter().any(|m| matches!(m, Msg::Edit(_)));
    assert!(typed(w.press(&a, "k", Modifiers::default())));
    assert!(!typed(w.press(&a, "k", Modifiers::COMMAND)));
    // AltGr on Windows is Ctrl and Alt together.
    let altgr = Modifiers::COMMAND | Modifiers::ALT;
    assert!(typed(w.press(&a, "@", altgr)));
}

#[test]
fn a_menu_is_drawn_while_a_request_waits() {
    let mut a = app();
    start_turn(&mut a, 1);
    let id = a.current().id;
    let ask = Request::new(id, 1, 4, "Bash".into(), r#"{"command":"ls"}"#.into());
    emit(&mut a, 1, Output::Ask(ask));
    let mut w = Window::new();
    let sees = |w: &mut Window, a: &App, what: &str| w.texts(a).iter().any(|t| t == what);
    let allow = "Bir kez izin ver";
    assert!(sees(&mut w, &a, allow));
    let _ = a.update(Msg::Menu(Menu::Effort));
    assert!(
        sees(&mut w, &a, "Otomatik"),
        "the menu blocks an empty page"
    );
    // A question of the app itself waits behind the request.
    let _ = a.update(Msg::Escape);
    let run = crate::work::Approval {
        title: "Programı çalıştır".into(),
        detail: String::new(),
        action: crate::work::Action::Remote("anahtar".into()),
    };
    a.tab().approval = Some((1, run));
    assert!(sees(&mut w, &a, allow));
}

#[test]
fn the_line_below_the_box_tells_what_is_left() {
    use huddlemux_core::{allowance, connection::Connection, json, time};
    let mut a = app();
    let now = time::now();
    let report = format!(
        r#"{{"rate_limits":{{"limits":[{{"kind":"weekly_all","percent":87,"resets_at":{}}},{{"kind":"session","percent":94,"window_minutes":300}}]}}}}"#,
        now + 2 * time::DAY + 1800
    );
    // Over the page it would say the same.
    a.prefs.warn_low = false;
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.limits = allowance::claude_report(&json::parse(report.as_bytes()).unwrap(), now);
    let mut w = Window::new();
    let mut shown = |a: &App| -> Vec<String> {
        let texts = w.texts(a).into_iter();
        texts.filter(|text| text.contains("kaldı")).collect()
    };
    assert_eq!(shown(&a), ["%13 kaldı", "%6 kaldı"]);
    // The panel beside it says it with its bars, so the line below the box does not.
    assert!(a.quotas(a.ink()).is_some());
    a.tab()
        .add_doc(crate::app::Doc::new(true, "Merhaba".into()));
    let _ = a.update(Msg::Size(Size::new(1366., 768.)));
    a.prefs.tab = crate::panel::Tab::Details;
    a.right = true;
    assert!(a.panel_tells("quota") && a.quotas(a.ink()).is_none());
    a.right = false;
    // Without the room for two it is the one that ends first.
    let _ = a.update(Msg::Size(Size::new(470., 520.)));
    assert!(a.chat_width() < 480.);
    assert_eq!(shown(&a), ["%6 kaldı"]);
}

#[test]
fn requesting_effort_loads_acp_options_without_sending_the_draft() {
    use huddlemux_core::connection::{Connection, Profile};
    let mut a = app();
    a.tab().chat.connection = Connection::LocalAcp(Profile::Antigravity);
    a.tab().draft = text_editor::Content::with_text("Bu taslak kalsın");
    let (idle, asked) = Handle::idle();
    a.tab().worker = Some(idle);
    assert!(a.effort_level().is_some());
    let _ = a.update(Msg::Menu(Menu::Effort));
    assert!(matches!(
        asked.try_recv().unwrap().cmd,
        Command::Open(false)
    ));
    assert_eq!(a.menu, Some(Menu::Effort));
    assert_eq!(a.current().draft.text().trim_end(), "Bu taslak kalsın");
    assert!(asked.try_recv().is_err());
    let mut options = a.current().options.clone();
    options.effort.items = vec![("high".into(), "High".into())];
    let turn = a.current().turn;
    emit(
        &mut a,
        turn,
        Output::Notice(huddlemux_core::stream::Event::Options(
            Box::new(options),
            Default::default(),
        )),
    );
    end_turn(&mut a, turn);
    assert!(a.picker().unwrap().iter().any(|r| r.id() == "high"));
}

#[test]
fn requesting_effort_over_ssh_uses_the_remote_folder_only() {
    use huddlemux_core::connection::{Connection, Profile};
    let mut a = app();
    a.far("Ofis", std::env::temp_dir());
    a.tab().chat.connection = Connection::LocalAcp(Profile::Antigravity);
    a.tab().chat.cwd.clear();
    a.ssh_offers(&["agy"]);
    assert!(a.ssh_writable());
    let asked = a.far_hears();
    let task = a.update(Msg::Menu(Menu::Effort));
    let _ = crate::testing::answers(task);
    assert_eq!(a.menu, Some(Menu::Effort));
    let requests = asked.lock().unwrap();
    assert_eq!(requests.len(), 2, "{requests:?}");
    assert_eq!(requests[0]["op"], "new");
    assert_eq!(requests[0]["provider"], "agy");
    assert_eq!(requests[1]["op"], "load");
    assert_eq!(requests[1]["key"], 7);
}

#[test]
fn utf8_budget_counts_bytes_without_attachments() {
    let mut a = app();
    let words = "ş".repeat(super::MOST / 2);
    a.tab().draft = text_editor::Content::with_text(&words);
    assert_eq!(a.draft_size().0, super::MOST);
    assert!(a.writes());
    a.tab().draft = text_editor::Content::with_text(&format!("{words}ü"));
    assert_eq!(a.draft_size().0, super::MOST + 2);
    assert!(!a.writes());
}
