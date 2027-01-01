//! Terminals in the whole window, with a real shell of this computer. Nothing here reads the
//! files of the user: the shell is /bin/sh, in a folder of the test.
use super::{
    live::{End, Size},
    *,
};
use crate::{app::Tab as Chat, testing::Window};
use iced::{
    Color, Event, Point, Rectangle,
    advanced::widget::{Id, Operation, operation::Focusable},
    keyboard::{Modifiers, key::Named},
    mouse,
};
use std::{path::PathBuf, time::Instant};

/// A window with a chat in a folder of its own, and the tab of the terminals open.
struct Desk {
    a: App,
    w: Window,
    dir: PathBuf,
}
impl Drop for Desk {
    fn drop(&mut self) {
        for over in self.a.consoles_close() {
            let _ = over.recv_timeout(Duration::from_secs(5));
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Desk {
    fn new(name: &str) -> Self {
        let dir = format!("ortak-terminal-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut a = App::new().0;
        a.prefs = Default::default();
        a.tab().chat.cwd = dir.clone();
        let _ = a.update(Msg::Size(crate::testing::WINDOW));
        let w = Window::new();
        let mut desk = Self { a, w, dir };
        desk.does(panel::Act::Show(Tab::Console).into());
        desk
    }
    /// The app does it, and then what comes of it in the window.
    fn does(&mut self, msg: Msg) {
        let task = self.a.update(msg);
        self.w.texts(&self.a);
        for msg in self.w.carry(&self.a, task) {
            self.does(msg)
        }
        self.frame()
    }
    fn frame(&mut self) {
        let now = Event::Window(iced::window::Event::RedrawRequested(Instant::now()));
        for msg in self.w.send(&self.a, &now, mouse::Cursor::Unavailable) {
            let _ = self.a.update(msg);
        }
    }
    fn heard(&mut self, all: Vec<Msg>) {
        for msg in all {
            self.does(msg)
        }
    }
    fn types(&mut self, text: &str) {
        for letter in text.chars() {
            let told = self
                .w
                .press(&self.a, &letter.to_string(), Modifiers::empty());
            assert!(self.w.taken, "{letter}: the terminal has the keyboard");
            self.heard(told)
        }
    }
    fn key(&mut self, key: Named, held: Modifiers) {
        let told = self.w.key(&self.a, key, held);
        self.heard(told)
    }
    fn enter(&mut self) {
        self.key(Named::Enter, Modifiers::empty())
    }
    fn live(&self) -> Arc<Live> {
        let one = self.a.console_group().and_then(Group::now);
        one.expect("a terminal").live.clone()
    }
    fn count(&self) -> usize {
        self.a.console_group().map_or(0, |group| group.all.len())
    }
    /// Until something is there.
    fn until(&mut self, what: &str, holds: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !holds(self) {
            let shown = self.live().shown();
            assert!(Instant::now() < end, "{what} never comes: {shown}");
            std::thread::sleep(Duration::from_millis(10));
            self.frame()
        }
    }
    fn shows(&mut self, text: &str) {
        self.until(text, |desk| desk.live().shown().contains(text))
    }
    fn sees(&mut self, text: &str) -> bool {
        let texts = self.w.texts(&self.a);
        texts.iter().any(|t| t.contains(text))
    }
    /// Where the screen is in the window.
    fn bounds(&mut self) -> Rectangle {
        struct At(Option<Rectangle>);
        impl Operation for At {
            fn traverse(&mut self, each: &mut dyn FnMut(&mut dyn Operation)) {
                each(self)
            }
            fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, _: &mut dyn Focusable) {
                if id == Some(&Id::new(screen::SCREEN)) {
                    self.0 = Some(bounds)
                }
            }
        }
        let mut at = At(None);
        self.w.operate(&self.a, &mut at);
        at.0.expect("the screen is in view")
    }
    fn gone(pid: &str) -> bool {
        let mut cmd = std::process::Command::new("/bin/kill");
        let cmd = cmd.args(["-0", pid]).stderr(std::process::Stdio::null());
        !cmd.status().unwrap().success()
    }
}

#[test]
fn a_shell_opens_in_the_folder_and_hears_the_keys() {
    let mut desk = Desk::new("tuslar");
    assert_eq!(desk.count(), 1, "the first one opens with the tab");
    desk.types("printf 'yer=%s\\n' \"$PWD\"; printf '%s\\n' çığ-$((40+2))");
    desk.enter();
    let place = format!("yer={}", desk.dir.display());
    // A long folder goes on in the next row.
    let whole = move |desk: &Desk| desk.live().shown().replace('\n', "").contains(&place);
    desk.until("the folder", whole);
    desk.shows("çığ-42");
    // The program knows how large the screen is.
    let size = {
        use alacritty_terminal::grid::Dimensions;
        let live = desk.live();
        let term = live.term();
        format!("{} {}", term.screen_lines(), term.columns())
    };
    desk.types("clear; stty size");
    desk.enter();
    desk.shows(&size);
    assert_ne!(size, "24 80");
}
#[test]
fn the_keys_of_the_window_reach_the_program_and_a_few_do_not() {
    let mut desk = Desk::new("kisayol");
    let control = Modifiers::CTRL;
    let told = desk.w.press(&desk.a, "w", control);
    assert!(told.is_empty() && desk.w.taken, "it closes no chat");
    assert!(took(), "the shortcuts pass it over");
    // Another terminal, back to the first one, and out.
    let both = control | Modifiers::SHIFT;
    let told = desk.w.press(&desk.a, "t", both);
    desk.heard(told);
    let second = desk.live().id;
    assert_eq!(desk.count(), 2);
    desk.key(Named::Tab, control);
    assert_ne!(desk.live().id, second);
    desk.types("a");
    assert!(!desk.w.focused(&desk.a));
    desk.key(Named::Escape, Modifiers::SHIFT);
    assert!(desk.w.focused(&desk.a), "the message box has the keyboard");
}
#[test]
fn an_end_is_said_and_enter_begins_again() {
    let mut desk = Desk::new("bitis");
    desk.types("exit 3");
    desk.enter();
    desk.until("the end", |desk| desk.live().over());
    assert!(desk.sees("Süreç bitti (kod 3)."));
    let old = desk.live().id;
    desk.enter();
    assert_ne!(desk.live().id, old);
    desk.types("echo yine-$((1+1))");
    desk.enter();
    desk.shows("yine-2");
    // One that cannot begin says why.
    std::fs::remove_dir_all(&desk.dir).unwrap();
    desk.does(Act::New.into());
    desk.until("the reason", |desk| desk.live().over());
    assert!(matches!(&desk.live().said().end, Some(End::Failed(_))));
    assert!(desk.sees("Klasör bulunamadı."));
}
#[test]
fn a_running_program_is_asked_about_and_nothing_of_it_stays() {
    let mut desk = Desk::new("kapat");
    desk.types("sleep 300 & echo p=$! .; sleep 301");
    desk.enter();
    desk.shows("p=");
    desk.until("the program", |desk| desk.a.consoles_busy() == 1);
    let shown = desk.live().shown();
    let pid = shown.lines().rev().find_map(|line| line.strip_prefix("p="));
    let pid = pid.unwrap().trim_end_matches([' ', '.']).to_owned();
    assert!(!Desk::gone(&pid));
    let id = desk.live().id;
    desk.does(Act::Close(id).into());
    assert_eq!(desk.count(), 1);
    assert!(desk.sees("Bu terminalde bir program çalışıyor."));
    // The window asks as well before it ends.
    let _ = desk.a.update(Msg::Quit);
    assert!(desk.a.asks_stop() && desk.sees("Program çalışıyor"));
    desk.a.ask_answer(false);
    desk.does(Act::Answer(id, false).into());
    assert!(!desk.sees("Bu terminalde bir program çalışıyor."));
    desk.does(Act::Close(id).into());
    desk.does(Act::Answer(id, true).into());
    assert_eq!(desk.count(), 0);
    let end = Instant::now() + Duration::from_secs(10);
    while !Desk::gone(&pid) {
        assert!(Instant::now() < end, "it still runs");
        std::thread::sleep(Duration::from_millis(20))
    }
}
#[test]
fn terminals_belong_to_the_folder_and_there_are_not_too_many() {
    let mut desk = Desk::new("klasor");
    let first = desk.live().id;
    let own = desk.dir.clone();
    // Another chat in the same folder sees the same ones, one in another folder sees none.
    let chat = |dir: PathBuf, id| {
        let connection = huddlemux_core::connection::Connection::Codex;
        let chat = huddlemux_core::chat::Chat::at(connection, dir, None).unwrap();
        Chat::new(id, chat, "Başka".into())
    };
    desk.a.tabs.push(chat(own, 901));
    desk.a.tabs.push(chat(std::env::temp_dir(), 902));
    desk.a.active = 1;
    assert_eq!(desk.live().id, first);
    desk.a.active = 2;
    assert_eq!(desk.count(), 0);
    assert!(desk.sees("Projenin klasöründe bir kabuk açar."));
    desk.a.active = 0;
    for _ in 0..8 {
        desk.does(Act::New.into())
    }
    assert_eq!(desk.count(), MOST);
    for over in desk.a.consoles_close() {
        over.recv_timeout(Duration::from_secs(5)).unwrap()
    }
    assert_eq!(desk.count(), 0);
}
#[test]
fn a_line_from_elsewhere_waits_for_enter_unless_the_button_said_run() {
    let mut desk = Desk::new("satir");
    desk.does(Act::Type(Ok("echo bekler-$((2+3))".into()), false).into());
    assert_eq!(desk.count(), 1, "nobody has typed there yet");
    desk.shows("echo bekler");
    std::thread::sleep(Duration::from_millis(100));
    assert!(!desk.live().shown().contains("bekler-5"));
    desk.enter();
    desk.shows("bekler-5");
    desk.does(Act::Type(Ok("echo gider-$((3+3))".into()), true).into());
    assert_eq!(desk.count(), 2, "what somebody types is left alone");
    desk.shows("gider-6");
    desk.does(Act::Type(Ok("echo a\necho b".into()), true).into());
    assert_eq!(desk.count(), 2);
}
#[test]
fn successive_button_commands_do_not_share_a_pending_line() {
    let mut desk = Desk::new("reserved");
    desk.types("echo keep");
    desk.does(Act::Type(Ok("echo first".into()), false).into());
    let first = desk.live();
    assert!(first.used());
    desk.does(Act::Type(Ok("echo second".into()), false).into());
    assert_ne!(desk.live().id, first.id);
    assert_eq!(desk.count(), 3);
}
#[test]
fn a_terminal_of_another_computer_begins_in_the_project_there() {
    let mut desk = Desk::new("uzak");
    let place = desk.dir.display().to_string();
    desk.a.ssh_saved();
    desk.a.far("Ofis", place.clone().into());
    let link = desk.a.ssh.links.values_mut().next().unwrap();
    link.dir = place.clone();
    assert_eq!(desk.count(), 0);
    desk.does(panel::Act::Show(Tab::Console).into());
    assert_eq!(desk.count(), 1);
    // What the other computer would be asked to do runs here in the test.
    desk.types("echo yer=$PWD/ $COLORTERM");
    desk.enter();
    let wanted = format!("yer={place}/ truecolor");
    desk.until("the folder", move |desk| {
        desk.live().shown().replace('\n', "").contains(&wanted)
    });
    assert!(desk.sees("Ofis · "));
    desk.a.ssh.links.clear();
    assert_eq!(desk.a.no_console(), Some("Önce bağlan"));
}
#[test]
fn a_restart_does_not_use_an_old_ssh_route_after_disconnection() {
    let mut desk = Desk::new("yeniden");
    desk.a.ssh_saved();
    desk.a.far("Ofis", desk.dir.clone());
    desk.a.ssh.links.values_mut().next().unwrap().dir = desk.dir.display().to_string();
    desk.does(panel::Act::Show(Tab::Console).into());
    desk.types("exit");
    desk.enter();
    desk.until("exit", |desk| desk.live().over());
    let id = desk.live().id;
    desk.a.ssh.links.clear();
    desk.does(Act::Again(id).into());
    assert_eq!(desk.live().id, id);
    assert!(desk.live().over());
}
#[test]
fn many_lines_are_pasted_only_after_a_yes() {
    let mut desk = Desk::new("yapistir");
    // Before the shell starts, both the terminal driver and the shell may
    // echo the queued input. Paste only once cat owns the terminal.
    desk.types("cat");
    desk.enter();
    desk.until("cat in the foreground", |desk| desk.live().busy());
    let id = desk.live().id;
    desk.does(Act::Pasted(id, "bir\niki\n".into()).into());
    assert!(desk.sees("2 satır yapıştırılsın mı?"));
    desk.does(Act::Answer(id, false).into());
    desk.does(Act::Pasted(id, "üç\ndört\n".into()).into());
    desk.does(Act::Answer(id, true).into());
    // Once from the keys and once from the program.
    desk.until("the lines", |desk| {
        desk.live().shown().matches("dört").count() == 2
    });
    assert!(!desk.live().shown().contains("iki"));
}
#[test]
fn a_program_may_offer_a_text_and_never_read_what_was_copied() {
    let mut desk = Desk::new("pano");
    // "gizli" in base64, and then a question for what is there.
    desk.types(r"printf '\033]52;c;Z2l6bGk=\007\033]52;c;?\007\033]0;Derleme\007'; cat -v");
    desk.enter();
    desk.until("the offer", |desk| desk.live().said().offer.is_some());
    assert!(desk.sees("Program panoya metin koymak istiyor: “gizli”"));
    desk.until("the name", |desk| desk.live().said().title == "Derleme");
    assert!(desk.sees("Derleme"));
    let id = desk.live().id;
    // A yes counts for the text that was shown, and another one is asked about.
    desk.does(Act::Offer(id, Some("eski".into())).into());
    assert!(desk.sees("Program panoya"));
    desk.does(Act::Offer(id, None).into());
    assert!(!desk.sees("Program panoya"));
    std::thread::sleep(Duration::from_millis(100));
    // An answer would come through the keys, and "cat" shows them.
    assert!(
        !desk.live().shown().contains("^["),
        "{}",
        desk.live().shown()
    );
}
#[test]
fn marked_text_goes_into_the_message() {
    let mut desk = Desk::new("sec");
    let id = desk.live().id;
    desk.live().resize(Size::new(60, 20, (8, 18)));
    desk.types("echo seçilen satır");
    desk.enter();
    desk.shows("\nseçilen satır");
    desk.does(Act::Quote(id).into());
    assert_eq!(desk.a.current().draft.text().trim(), "");
    // Three clicks mark the line.
    let bounds = desk.bounds();
    let shown = desk.live().shown();
    let lines: Vec<_> = shown.lines().collect();
    let row = lines.iter().rposition(|line| *line == "seçilen satır");
    let row = row.unwrap();
    let high = glyphs::Face::of(13.).cell.height;
    let at = Point::new(bounds.x + 30., bounds.y + 8. + (row as f32 + 0.5) * high);
    let pointer = mouse::Cursor::Available(at);
    for _ in 0..3 {
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            let told = desk.w.send(&desk.a, &Event::Mouse(event), pointer);
            desk.heard(told)
        }
    }
    let both = Modifiers::CTRL | Modifiers::SHIFT;
    let told = desk.w.press(&desk.a, "e", both);
    desk.heard(told);
    let draft = desk.a.current().draft.text();
    assert_eq!(draft.trim(), "> seçilen satır");
}
#[test]
fn work_in_the_background_does_not_keep_the_window_awake() {
    let mut desk = Desk::new("uyku");
    let live = desk.live();
    // In view it looks for itself, so the bell is silent after the first ring.
    desk.types("for i in 1 2 3 4 5; do echo satır-$i; done");
    desk.enter();
    desk.shows("satır-5");
    assert!(desk.a.console_seen(live.id));
    desk.a.right = false;
    assert!(!desk.a.console_seen(live.id));
    let _later = desk.a.update(Act::Woke(live.id).into());
    desk.a.right = true;
    let _ = desk.a.update(Act::Rested(live.id).into());
    desk.types("echo sonra");
    desk.enter();
    desk.shows("\nsonra");
}
#[test]
fn colours_marks_and_the_caret_stand_in_their_cells() {
    let mut desk = Desk::new("renk");
    desk.types("PS1=; clear; exec cat");
    desk.enter();
    desk.until("an empty screen", |desk| desk.live().shown().is_empty());
    let live = desk.live();
    // Red, a colour of its own, two marked cells, a full block, and the caret behind them.
    live.write_screen(b"\x1b[H\x1b[41m \x1b[48;2;1;2;3m \x1b[0m  \xe2\x96\x88");
    {
        use alacritty_terminal::{
            index::{Column, Line, Point, Side},
            selection::{Selection, SelectionType},
        };
        let at = |column| Point::new(Line(0), Column(column));
        let mut marked = Selection::new(SelectionType::Simple, at(2), Side::Left);
        marked.update(at(3), Side::Right);
        live.term().selection = Some(marked);
    }
    let bounds = desk.bounds();
    let cell = glyphs::Face::of(13.).cell;
    let width = crate::testing::WINDOW.width as usize;
    let pixels = desk.w.frame(&desk.a, Instant::now(), 1);
    let colors = colors::Colors::of(desk.a.ink());
    let at = |column: f32, row: f32| {
        let x = bounds.x + 12. + (column + 0.5) * cell.width;
        let y = bounds.y + 8. + (row + 0.5) * cell.height;
        let from = (y as usize * width + x as usize) * 4;
        [pixels[from], pixels[from + 1], pixels[from + 2]]
    };
    let of = |color: Color| {
        let [r, g, b, _] = color.into_rgba8();
        [r, g, b]
    };
    let red = colors.at(1);
    assert_eq!(at(0., 0.), [red.r, red.g, red.b]);
    assert_eq!(at(1., 0.), [1, 2, 3]);
    assert_eq!(
        (at(2., 0.), at(3., 0.)),
        (of(colors.chosen), of(colors.chosen))
    );
    assert_eq!((at(4., 0.), at(5., 0.)), (of(colors.fg), of(colors.fg)));
    assert_eq!((at(6., 0.), at(0., 1.)), (of(colors.bg), of(colors.bg)));
    // Without the keyboard the caret is only a frame.
    desk.w.focus(&desk.a);
    let pixels = desk.w.frame(&desk.a, Instant::now(), 1);
    let x = (bounds.x + 12. + 5.5 * cell.width) as usize;
    let from = ((bounds.y + 8. + 0.5 * cell.height) as usize * width + x) * 4;
    assert_eq!(pixels[from..from + 3], of(colors.bg));
}
#[test]
fn every_button_of_the_mouse_takes_the_keyboard_from_the_message_box() {
    let mut desk = Desk::new("dugme");
    for button in [mouse::Button::Right, mouse::Button::Left] {
        desk.w.focus(&desk.a);
        assert!(desk.w.focused(&desk.a));
        let pointer = mouse::Cursor::Available(desk.bounds().center());
        for event in [
            mouse::Event::ButtonPressed(button),
            mouse::Event::ButtonReleased(button),
        ] {
            let told = desk.w.send(&desk.a, &Event::Mouse(event), pointer);
            desk.heard(told)
        }
        assert!(!desk.w.focused(&desk.a), "{button:?}");
        desk.types("a")
    }
}
#[test]
fn a_step_of_the_wheel_is_one_for_a_program_and_three_rows_for_the_text() {
    let mut desk = Desk::new("teker");
    desk.types("stty -echo; PS1=; clear; exec cat -v");
    desk.enter();
    desk.until("an empty screen", |desk| desk.live().shown().is_empty());
    let live = desk.live();
    let turn = |desk: &mut Desk, delta| {
        let pointer = mouse::Cursor::Available(desk.bounds().center());
        let event = Event::Mouse(mouse::Event::WheelScrolled { delta });
        let told = desk.w.send(&desk.a, &event, pointer);
        desk.heard(told)
    };
    let one = mouse::ScrollDelta::Lines { x: 0., y: 1. };
    live.write_screen("\r\n".repeat(200).as_bytes());
    turn(&mut desk, one);
    assert_eq!(live.term().grid().display_offset(), 3);
    live.write_screen(b"\x1b[2J\x1b[H\x1b[?1000h\x1b[?1006h");
    turn(&mut desk, one);
    desk.enter();
    desk.until("one step", |desk| {
        desk.live().shown().matches("^[[<64;").count() == 1
    });
    // A pad tells pixels, and three rows of them are a step as well.
    let high = glyphs::Face::of(13.).cell.height;
    for _ in 0..3 {
        turn(&mut desk, mouse::ScrollDelta::Pixels { x: 0., y: high })
    }
    desk.enter();
    desk.until("two steps", |desk| {
        desk.live().shown().matches("^[[<64;").count() == 2
    });
}
#[test]
fn a_key_that_was_let_go_over_a_dialog_opens_no_address() {
    let mut desk = Desk::new("adres");
    let live = desk.live();
    live.write_screen(b"\x1b[2J\x1b[Hhttps://ornek.example/yol");
    let bounds = desk.bounds();
    let at = Point::new(bounds.x + 40., bounds.y + 14.);
    let pointer = mouse::Cursor::Available(at);
    let opens = |desk: &mut Desk, over: bool| {
        let held = |held| Event::Keyboard(iced::keyboard::Event::ModifiersChanged(held));
        let send = |desk: &mut Desk, event: Event| {
            let told = desk.w.send(&desk.a, &event, pointer);
            let opens = told.iter().any(|msg| matches!(msg, Msg::OpenLink(_)));
            let rest = told.into_iter().filter(|m| !matches!(m, Msg::OpenLink(_)));
            desk.heard(rest.collect());
            opens
        };
        send(
            desk,
            Event::Mouse(mouse::Event::CursorMoved { position: at }),
        );
        send(desk, held(Modifiers::COMMAND));
        if over {
            use crate::palette::{Level, Move};
            desk.does(Move::Open(Level::All, String::new()).into());
            send(desk, held(Modifiers::empty()));
            desk.does(Msg::Escape);
        }
        let down = mouse::Event::ButtonPressed(mouse::Button::Left);
        let opens = send(desk, Event::Mouse(down));
        let up = mouse::Event::ButtonReleased(mouse::Button::Left);
        send(desk, Event::Mouse(up));
        send(desk, held(Modifiers::empty()));
        opens
    };
    assert!(opens(&mut desk, false));
    assert!(!opens(&mut desk, true));
}
#[test]
fn a_line_for_one_place_does_not_run_in_another() {
    let mut desk = Desk::new("yer");
    let key = desk.a.console_key();
    desk.does(Act::Runs(Some("ssh\nbaska".into()), Ok("echo yanlış".into())).into());
    assert!(desk.sees("Sohbet değişti, komut çalıştırılmadı."));
    assert!(!desk.live().used());
    desk.does(Act::Runs(key, Ok("echo doğru-$((1+1))".into())).into());
    desk.shows("doğru-2");
}
