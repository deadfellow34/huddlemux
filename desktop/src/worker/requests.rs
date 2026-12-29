//! A request between the agent and the window.
use super::*;
use huddlemux_core::{
    connection::Connection,
    stream::{Choice, Question},
};

/// Both ends of a worker without an agent: this side is the window.
struct Room {
    tx: Sender<Wire>,
    shown: Receiver<Wire>,
    answers: Option<mpsc::SyncSender<(u64, u64, Answer)>>,
    decisions: mpsc::Receiver<(u64, u64, Answer)>,
    directions: mpsc::Receiver<Direction>,
    cancel: AtomicBool,
    picked: Picked,
    ends: Ends,
    orders: Orders,
}
const TURN: u64 = 3;
impl Room {
    fn new() -> Self {
        let (tx, shown) = channel(96);
        let (answers, decisions) = mpsc::sync_channel(12);
        Self {
            tx,
            shown,
            answers: Some(answers),
            decisions,
            directions: mpsc::channel().1,
            cancel: AtomicBool::new(false),
            picked: Picked::default(),
            ends: Ends::default(),
            orders: Orders::default(),
        }
    }
    fn gui(&self) -> Gui<'_> {
        let chat = Chat::at(Connection::Codex, PathBuf::new(), None).unwrap();
        Gui {
            dir: std::path::Path::new("/srv/proje"),
            tx: &self.tx,
            id: 1,
            turn: TURN,
            directions: &self.directions,
            decisions: &self.decisions,
            cancel: &self.cancel,
            picked: &self.picked,
            ends: &self.ends,
            orders: &self.orders,
            hud: Hud::new(&chat, &Default::default()),
            last: Instant::now(),
            last_hud: Instant::now(),
            sent_thinking: false,
            sent_summary: false,
            first: true,
            buffer: String::new(),
            aside: false,
            told: 0,
            left: Left::default(),
            serial: 0,
        }
    }
    fn say(&self, turn: u64, key: u64, answer: Answer) {
        let answers = self.answers.as_ref().unwrap();
        answers.try_send((turn, key, answer)).unwrap()
    }
    fn outputs(&mut self) -> Vec<Output> {
        std::iter::from_fn(|| self.shown.try_recv().ok())
            .map(|wire| wire.value)
            .collect()
    }
}
#[test]
fn a_chat_over_acp_is_named_as_soon_as_its_assistant_has_made_it() {
    let mut room = Room::new();
    let acp = Connection::LocalAcp(huddlemux_core::connection::Profile::Antigravity);
    let mut chat = Chat::at(acp, PathBuf::new(), None).unwrap();
    let told = |room: &mut Room, chat: &Chat| {
        room.gui().session(chat);
        let named = |out| match out {
            Output::Notice(Event::Session(id)) => Some(id),
            _ => None,
        };
        room.outputs().into_iter().find_map(named)
    };
    assert_eq!(told(&mut room, &chat), None);
    chat.id = Some("a1".into());
    assert_eq!(
        told(&mut room, &chat),
        None,
        "the others tell it themselves"
    );
    chat.remote = Some("uzak".into());
    assert_eq!(told(&mut room, &chat).as_deref(), Some("a1"));
    chat.id = Some("--help".into());
    assert_eq!(told(&mut room, &chat), None);
}
#[test]
fn a_command_of_a_turn_that_broke_off_does_not_stay_in_the_window() {
    let row = huddlemux_core::chores::Chore {
        ends: true,
        ..huddlemux_core::chores::Chore::new("b1", "npm run dev")
    };
    let room = Room::new();
    let mut gui = room.gui();
    gui.event(Event::Chores(vec![row.clone()]));
    let mut left = gui.left;
    assert!(left.news(&[row]).is_none(), "the window knows it");
    // Its assistant is gone, and nobody has said so during the turn.
    let news = left.news(&[]);
    assert!(matches!(news, Some(Output::Notice(Event::Chores(rows))) if rows.is_empty()));
    assert!(left.news(&[]).is_none());
}
fn command() -> Ask {
    Ask {
        session: Some("Aynı komut için izin istenmez.".into()),
        ..Ask::new("Komut", r#"{"command":"ls","threadId":"t"}"#)
    }
}
fn question() -> Ask {
    let q = Question {
        options: vec![Choice::new("Evet", ""), Choice::new("Hayır", "")],
        ..Question::new("a", "Şema", "Hangisi?")
    };
    Ask::with_questions("Soru", vec![q])
}

#[test]
fn a_request_reaches_the_window_whole_and_waits_without_a_limit() {
    for ask in [command(), question(), Ask::with_plan("Plan", "# Plan")] {
        let mut room = Room::new();
        // Answers to another turn and to another request come first.
        room.say(TURN - 1, 1, Answer::Allow);
        room.say(TURN, 9, Answer::Allow);
        room.say(TURN, 1, Answer::Session);
        let mut gui = room.gui();
        assert!(gui.questions() && gui.patience().is_none());
        assert_eq!(gui.ask(&ask, &mut || true), Answer::Session);
        let shown = room.outputs();
        let [Output::Ask(request), Output::Withdraw(1)] = &shown[..] else {
            panic!("{shown:?}")
        };
        assert_eq!((request.turn, request.key, &request.ask), (TURN, 1, &ask));
        assert_eq!((request.limit, request.left()), (None, u64::MAX));
    }
}

#[test]
fn without_a_window_or_an_agent_there_is_no_yes() {
    let mut room = Room::new();
    room.say(TURN, 1, Answer::Allow);
    // The agent ends just when the answer has arrived.
    let mut looks = 0;
    let answer = room.gui().ask(&command(), &mut || {
        looks += 1;
        looks < 2
    });
    assert_eq!(answer, Answer::Deny);
    assert!(matches!(
        room.outputs()[..],
        [Output::Ask(_), Output::Withdraw(1)]
    ));

    room.say(TURN, 1, Answer::Allow);
    let stopped = room.gui().ask(&command(), &mut || {
        room.cancel.store(true, Ordering::Release);
        true
    });
    assert_eq!(stopped, Answer::Deny);
    assert_eq!(room.gui().request(5, &command()), Some(Answer::Deny));

    let mut room = Room::new();
    room.answers = None;
    assert_eq!(room.gui().ask(&command(), &mut || true), Answer::Deny);
}

#[test]
fn a_request_that_cannot_be_shown_is_turned_down_at_once() {
    let mut room = Room::new();
    let long = Ask::new("Komut", &"x".repeat(huddlemux_core::stream::ROOM + 1));
    for ask in [Ask::new("Komut", ""), Ask::new(" ", "ls"), long] {
        assert_eq!(room.gui().request(5, &ask), Some(Answer::Deny));
    }
    assert!(room.outputs().is_empty());
    // One that stays open gets its answer later.
    let mut gui = room.gui();
    assert_eq!(gui.request(5, &command()), None);
    assert_eq!(gui.decision(), None);
    room.say(TURN + 1, 5, Answer::Allow);
    room.say(TURN, 5, Answer::Session);
    assert_eq!(gui.decision(), Some((5, Answer::Session)));
    assert_eq!(gui.decision(), None);
}

#[test]
fn a_card_keeps_back_only_what_it_knows_to_be_of_no_use() {
    let shown = |ask: &Ask| Request::of(1, 1, 1, ask.clone(), None).wish;
    let known = shown(&command());
    assert_eq!((known.command.as_str(), known.raw.as_str()), ("ls", ""));
    assert!(known.fields.is_empty());
    // A change that comes with more than its patch is not drawn as a mere patch.
    let change = |more: &str| {
        let patch = r#"{"path":"/a","kind":{"type":"add"},"diff":"x\n"}"#;
        format!("[{patch}{more}]")
    };
    let card = |detail: &str| shown(&Ask::new("Dosya değişikliği", detail));
    let usual = card(&change(""));
    assert_eq!((usual.files.len(), usual.raw.as_str()), (1, ""));
    let detail = change(r#",{"environmentId":"uzak"}"#);
    let new = card(&detail);
    assert_eq!((new.files.len(), new.raw.as_str()), (0, detail.as_str()));
    // For another tool the same field can be what it is all about.
    let detail = r#"{"command":{"rm":true},"threadId":"t","itemId":null}"#;
    let wish = shown(&Ask::new("mcp__posta__sil", detail));
    assert_eq!(wish.raw, detail);
    assert_eq!(shown(&question()).raw, "Hangisi?\n- Evet\n- Hayır");
    assert_eq!(shown(&Ask::with_plan("Plan", "# Plan")).raw, "# Plan");
}

#[test]
fn an_answer_that_finds_no_room_is_not_taken() {
    let request = Request::of(1, TURN, 1, command(), None);
    // Nobody waits any more, so the card can go.
    assert!(Handle::idle().0.answer(&request, Answer::Allow));
    let (handle, waiting) = Handle::asking(1);
    assert!(handle.answer(&request, Answer::Session));
    assert!(!handle.answer(&request, Answer::Allow));
    assert_eq!(waiting.try_recv(), Ok((TURN, 1, Answer::Session)));
}

#[test]
fn pictures_stay_with_their_direction_and_only_reach_the_right_turn() {
    let mut room = Room::new();
    let mut handle = Handle::idle().0;
    (handle.directions, room.directions) = mpsc::sync_channel(2);
    let pictures = vec![Picture::kept("ekran.png".into())];
    assert!(handle.steer(TURN - 1, "Önceki".into(), pictures.clone()));
    assert!(handle.steer(TURN, "Now".into(), pictures.clone()));
    let mut gui = room.gui();
    assert_eq!(
        gui.take_direction_with_pictures(),
        Some(("Now".into(), pictures.clone()))
    );
    assert_eq!(gui.take_direction_with_pictures(), None);
    // A text-only provider must never accept a caption by itself.
    assert!(handle.steer(TURN, "Ekrana bak".into(), pictures));
    assert_eq!(gui.take_direction(), None);
    assert!(matches!(
        room.outputs()[..],
        [Output::Steering(Steering::Unconfirmed)]
    ));
    assert!(handle.steer(TURN, "Devam".into(), vec![]));
    assert_eq!(room.gui().take_direction().as_deref(), Some("Devam"));
}

#[test]
fn a_mode_picked_during_a_turn_is_handed_over_once_and_only_the_latest() {
    let room = Room::new();
    let mut handle = Handle::idle().0;
    handle.picked = room.picked.clone();
    let mut gui = room.gui();
    assert_eq!(gui.take_mode(), None);
    handle.pick(TURN, Mode::Auto);
    handle.pick(TURN, Mode::Ask);
    // Whoever only looks takes nothing away.
    let look = gui.picks().unwrap();
    assert_eq!((look(), look()), (Some(Mode::Ask), Some(Mode::Ask)));
    assert_eq!(gui.take_mode(), Some(Mode::Ask));
    assert_eq!(look(), None);
    assert_eq!(gui.take_mode(), None);
    // Nobody took it before that turn ended. The next message has its own mode.
    handle.pick(TURN - 1, Mode::Full);
    assert_eq!((look(), gui.take_mode()), (None, None));
    assert!(room.picked.lock().unwrap().is_none());
}
