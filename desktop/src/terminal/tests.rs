use super::*;
use crate::{
    app::Popup,
    testing::Window,
    worker::{Command, Handle},
};
use std::ffi::OsStr;

fn app() -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.editors = crate::open::Editors::of(&["vscode"]);
    a.tab().chat.cwd = "/proje".into();
    a
}
fn words(way: &Way) -> Vec<&OsStr> {
    way.args.iter().map(|arg| arg.as_os_str()).collect()
}
const LINE: &str = "claude --resume a1b2-c3";

#[test]
fn windows_terminal_comes_first_and_the_others_stand_in_for_it() {
    let system = Path::new("/sistem");
    let dir = Path::new("/iş/a b; c");
    let alias = || Some(PathBuf::from("/takma/wt.exe"));
    let names = |all: &[Way]| {
        let name = |way: &Way| way.bin.file_name().unwrap().to_string_lossy().into_owned();
        all.iter().map(name).collect::<Vec<_>>()
    };
    let all = ways(alias(), system, dir, None, None);
    assert_eq!(names(&all), ["wt.exe", "powershell.exe", "cmd.exe"]);
    // The folder is one argument, and its ";" ends no order.
    assert_eq!(words(&all[0]), ["-d", "/iş/a b\\; c"]);
    assert!(all[1].args.is_empty() && all[1].console && !all[0].console);
    // PowerShell may refuse the script that npm puts there for a program.
    let all = ways(alias(), system, dir, Some(LINE), None);
    assert_eq!(names(&all), ["wt.exe", "cmd.exe"]);
    let run = "set NoDefaultCurrentDirectoryInExePath=1&claude --resume a1b2-c3";
    let shell = system.join("cmd.exe");
    let shell = shell.as_os_str();
    assert_eq!(
        words(&all[0]),
        [
            OsStr::new("-d"),
            "/iş/a b\\; c".as_ref(),
            shell,
            "/k".as_ref(),
            run.as_ref()
        ]
    );
    assert_eq!(words(&all[1]), ["/k", run]);
    assert_eq!(
        names(&ways(None, system, dir, Some(LINE), None)),
        ["cmd.exe"]
    );
}
#[test]
fn the_chosen_shell_opens_before_all_others() {
    let system = Path::new("/sistem");
    let dir = Path::new("/iş");
    let alias = || Some(PathBuf::from("/takma/wt.exe"));
    let bash = Path::new("/git/bash.exe");
    let own = Some(("bash", bash));
    let all = ways(alias(), system, dir, None, own);
    let words_of = |way: &Way| {
        let text = |arg: &std::ffi::OsString| arg.to_string_lossy().into_owned();
        way.args.iter().map(text).collect::<Vec<_>>()
    };
    let tab = ["new-tab", "-d", "/iş", "/git/bash.exe", "--login", "-i"];
    assert_eq!(words_of(&all[0]), tab);
    assert_eq!((&*all[1].bin, all[1].console), (bash, true));
    // The usual ones stand in for it.
    assert_eq!(all[2..], usual_ways(alias(), system, dir, None));
    let line = r"C:\Araç\claude.exe --resume a1";
    let all = ways(alias(), system, dir, Some(line), own);
    let last = words_of(&all[0]).pop().unwrap();
    assert_eq!(
        last,
        r"C:/Araç/claude.exe --resume a1\; exec bash --login -i"
    );
    let last = words_of(&all[1]).pop().unwrap();
    assert_eq!(last, "C:/Araç/claude.exe --resume a1; exec bash --login -i");
    let own = Some(("pwsh", Path::new("/p/pwsh.exe")));
    let all = ways(None, system, dir, Some(LINE), own);
    assert_eq!(words_of(&all[0]).last().unwrap(), LINE);
    // A Linux does not find the programs of Windows.
    let own = Some(("wsl", Path::new("/p/wsl.exe")));
    let all = ways(None, system, dir, Some(LINE), own);
    assert_eq!(all, usual_ways(None, system, dir, Some(LINE)));
}
#[test]
fn a_command_holds_nothing_that_a_shell_would_read() {
    let bare = |line| spelled(line, None);
    assert_eq!(bare(LINE).as_deref(), Some(LINE));
    for strange in [
        "claude --resume a&calc",
        "claude --resume a|b",
        "claude --resume \"a",
        "claude --resume %PATH%",
        "claude --resume a;b",
        "claude --resume ",
        "claude --resume a\nb",
        "claude --resume $(x)",
        "claude --resume a^b",
    ] {
        assert_eq!(bare(strange), None, "{strange}");
    }
}
#[test]
fn the_program_that_ortak_uses_is_run_when_its_place_needs_no_quotes() {
    let at = |place: &str| spelled(LINE, Some(Path::new(place))).unwrap();
    let own = r"C:\Users\işık\.local\bin\claude.exe";
    assert_eq!(at(own), format!("{own} --resume a1b2-c3"));
    assert_eq!(at(r"C:\Users\Ali Can\claude.exe"), LINE);
}
#[test]
fn a_folder_is_named_the_way_a_shell_takes_it() {
    for (dir, shown) in [
        (r"\\?\C:\iş\ortak", r"C:\iş\ortak"),
        (r"C:\iş", r"C:\iş"),
        (r"\\?\UNC\ev\iş", r"\\?\UNC\ev\iş"),
    ] {
        assert_eq!(usual(dir.into()), PathBuf::from(shown));
    }
}
#[test]
fn a_folder_that_is_gone_opens_nothing() {
    assert!(open(Seat::Here("/yok/ortak-deneme".into(), None)).is_err());
    assert!(open(Seat::Here("proje".into(), None)).is_err());
}
#[test]
fn the_folder_of_the_project_opens_from_the_menu_beside_the_editor() {
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(Msg::Size(crate::testing::WINDOW));
    let _ = a.update(Msg::Popup(Some(Popup::Editors)));
    w.texts(&a);
    w.settle(&mut a);
    let pressed = w.clicked(&a, HERE);
    assert!(
        matches!(pressed[..], [Msg::Terminal(Act::Here)]),
        "{pressed:?}"
    );
    // The folder of another computer opens over there.
    a.far("Ofis", "/proje".into());
    let _ = a.update(Msg::Popup(Some(Popup::Editors)));
    w.texts(&a);
    w.settle(&mut a);
    let pressed = w.clicked(&a, HERE);
    assert!(matches!(pressed[..], [Msg::Terminal(Act::Here)]));
    assert_eq!(a.no_terminal(), None);
    a.ssh.links.clear();
    assert_eq!(a.no_terminal(), Some("Önce bağlan"));
}
#[cfg(unix)]
#[test]
fn a_terminal_of_another_computer_goes_there_with_openssh() {
    let mut a = app();
    a.far("Ofis", "/proje".into());
    a.tab().chat.connection = Connection::Claude;
    a.tab().chat.id = Some("0199".into());
    let resume = a.resume().unwrap();
    assert_eq!(resume, "claude --resume 0199");
    let place = a.ssh_link().unwrap().place();
    for (run, line) in [
        (None, None),
        (Some(Run::Typed("btop; ls".into())), Some("btop; ls")),
        (
            Some(Run::Ours(resume.clone(), Provider::Claude)),
            Some(&*resume),
        ),
    ] {
        let Seat::There(bin, args) = a.terminal_seat(run).unwrap() else {
            panic!("it opens here")
        };
        assert!(bin.ends_with("ssh"));
        assert!(args.contains(&"deniz".into()) && args.contains(&"ofis".into()));
        let order = typed::order(&place, line, "").unwrap();
        assert_eq!(args.last(), Some(&order));
        // Every option and every sign of the order arrives as it is.
        let words: Vec<_> = args.iter().map(Into::into).collect();
        let all = both(Some("/takma/wt.exe".into()), Path::new("/ev"), &bin, words);
        let tab: Vec<_> = self::words(&all[0]);
        assert_eq!(tab[..3], ["new-tab", "-d", "/ev"]);
        assert_eq!(tab[4..], args.iter().map(OsStr::new).collect::<Vec<_>>());
        assert!(all[1].console && all[1].bin == bin);
    }
}
#[test]
fn a_typed_line_is_read_by_the_shell_of_the_console() {
    let system = Path::new("/sistem");
    let dir = Path::new("/iş");
    let line = r#"echo "a b"; btop"#;
    let alias = || Some(PathBuf::from("/takma/wt.exe"));
    let of = |id| typed_ways(alias(), system, dir, line, (id, Path::new("/k")));
    for id in ["pwsh", "powershell", "bash", "wsl"] {
        let all = of(id);
        assert_eq!(all.len(), 2, "no other shell reads it");
        let whole = |way: &Way| {
            words(way)
                .iter()
                .any(|w| w.to_string_lossy().contains(['"', ';']))
        };
        assert!(!whole(&all[0]) && !whole(&all[1]), "{id}: {all:?}");
    }
    let cmd = of("cmd");
    let run = r#"set NoDefaultCurrentDirectoryInExePath=1&echo "a b""#;
    assert_eq!(
        *words(&cmd[0]).last().unwrap(),
        format!(r"{run}\; btop").as_str()
    );
    assert_eq!(
        *words(&cmd[1]).last().unwrap(),
        format!("{run}; btop").as_str()
    );
}
#[test]
fn a_chat_goes_on_in_a_terminal_when_nothing_answers_it_here() {
    let mut a = app();
    let connection = a.current().chat.connection;
    assert_eq!(connection, Connection::Codex);
    assert_eq!(a.no_resume(), Some("Sohbet henüz boş"));
    a.tab().chat.id = Some("a1b2".into());
    a.tab()
        .add_doc(crate::app::Doc::new(true, "Merhaba".into()));
    assert_eq!(a.no_resume(), None);
    (a.width, a.right) = (1366., true);
    let mut w = Window::of(iced::Size::new(1366., 1400.));
    let texts = w.texts(&a);
    assert!(texts.iter().any(|t| t == "codex resume a1b2"));
    let pressed = w.clicked(&a, "Terminalde sürdür");
    assert!(matches!(pressed[..], [Msg::Terminal(Act::Resume)]));
    // Two that write at once would not know of each other.
    let (worker, _inbox) = Handle::idle();
    a.tab().worker = Some(worker);
    let _ = a.dispatch(Command::Send("Sürdür".into()), None);
    assert_eq!(a.no_resume(), Some("Yanıt sürüyor"));
    w.texts(&a);
    assert!(w.clicked(&a, "Terminalde sürdür").is_empty());
}
