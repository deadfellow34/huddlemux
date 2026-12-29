use super::{
    keys::{System, page, started},
    words::{guide, number, reason, source, title},
};
use crate::{
    app::{App, Msg, Page},
    probes::{Probe, Probes, programs},
    testing::Window,
    theme::Ink,
};
use huddlemux_core::connection::{Connection, Profile};

const AGY: Connection = Connection::LocalAcp(Profile::Antigravity);
const OPENCODE: Connection = Connection::LocalAcp(Profile::OpenCode);

fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(crate::testing::WINDOW));
    a.page = Page::Connections;
    let dir = a.current().chat.cwd.clone();
    a.diagnostics = Probes::sample(&dir, huddlemux_core::time::now());
    a
}
fn seen(a: &App) -> Vec<String> {
    Window::new().texts(a)
}
fn at(texts: &[String], words: &str) -> usize {
    let mut all = texts.iter();
    all.position(|t| t == words)
        .unwrap_or_else(|| panic!("{words:?} is not among {texts:#?}"))
}

#[test]
fn a_version_is_the_number_in_what_the_program_writes() {
    for (written, shown) in [
        ("codex-cli 0.179.0", "0.179.0"),
        ("2.1.354 (Claude Code)", "2.1.354"),
        ("opencode v1.4.2", "1.4.2"),
        ("GitHub Copilot CLI 0.0.400, commit abc", "0.0.400"),
        ("nightly", ""),
        ("", ""),
    ] {
        assert_eq!(number(written), shown, "{written}");
    }
}
#[test]
fn every_program_has_a_page_and_a_way_to_sign_in() {
    for conn in programs() {
        let guide = guide(conn);
        assert!(crate::platform::web_address(guide.page), "{conn}");
        assert!(guide.page.starts_with("https://"), "{conn}");
        assert!(guide.login.starts_with(conn.provider().bin()), "{conn}");
        assert!(!title(conn).contains('·'), "{conn}");
    }
}
#[test]
fn every_word_of_the_core_is_translated() {
    // The reasons and sources that src/discovery.rs writes.
    let code = include_str!("../../../../src/discovery.rs");
    for name in [
        "ok",
        "missing_or_not_executable",
        "broken_link",
        "unreadable",
        "not_local",
        "project",
        "architecture_or_format",
        "wrapper",
    ] {
        assert!(code.contains(&format!("\"{name}\"")), "{name} is gone");
        assert_ne!(reason(name), reason("?"), "{name}");
    }
    for name in [
        "manual",
        "PATH",
        "registry",
        "user",
        "node-version",
        "config",
        "windows",
        "system",
        "npm-native",
        "npm-js",
    ] {
        assert!(code.contains(&format!("\"{name}\"")), "{name} is gone");
        assert_ne!(source(name), source("?"), "{name}");
    }
}
#[test]
fn installed_programs_come_first_and_tell_how_they_stand() {
    let texts = seen(&app());
    let missing = at(&texts, "Kurulu olmayanlar");
    let keys = at(&texts, "API anahtarları");
    assert!(at(&texts, "Kurulu programlar") < missing && missing < keys);
    for name in ["Codex", "Claude Code", "Google Antigravity"] {
        assert!(at(&texts, name) < missing, "{name}");
    }
    for name in ["OpenCode", "GitHub Copilot CLI"] {
        assert!(at(&texts, name) > missing, "{name}");
    }
    at(&texts, "0.179.0 sürümü, 3dk önce denetlendi");
    at(&texts, "Kurulu, girişi henüz denetlenmedi");
    // A failure says why without a further click.
    at(&texts, "Bağlanılamadı");
    at(&texts, "Giriş gerekiyor. Terminalde agy yazıp giriş yap.");
    // One that answers leads to a chat, and one that is missed can be looked for.
    assert!(at(&texts, "Hazır") < at(&texts, "Sohbet aç"));
    assert!(at(&texts, "Programları yeniden ara") > at(&texts, "Kurulu olmayanlar"));
}
#[test]
fn a_program_that_answers_opens_a_chat() {
    let mut a = app();
    let mut w = Window::new();
    let _ = a.update(Msg::ProbeDetail(AGY));
    // The way to sign in stands below, so the row does not say it as well.
    let texts = seen(&a);
    at(&texts, "agy");
    assert!(!texts.iter().any(|t| t.starts_with("Giriş gerekiyor.")));
    // Its chats are listed by a program that has answered.
    assert!(!texts.iter().any(|t| t == "Sohbet listesini yenile"));
    let _ = a.update(Msg::ProbeDetail(AGY));
    let pressed = w.clicked(&a, "Sohbet aç");
    assert!(matches!(pressed[..], [Msg::New(Connection::Codex)]));
    let _ = a.update(Msg::New(Connection::Codex));
    assert!(a.page == Page::Chat && a.current().welcome());
}
#[test]
fn a_key_is_asked_for_and_never_written_down() {
    let mut a = app();
    let (openai, anthropic) = (Connection::OpenAI, Connection::Anthropic);
    let shown = |a: &App, conn, system| {
        let c = Ink::new(true);
        Window::new().read(a.key(conn, system, c))
    };
    for (conn, name) in [(openai, "OPENAI_API_KEY"), (anthropic, "ANTHROPIC_API_KEY")] {
        assert!(crate::platform::web_address(page(conn)), "{conn}");
        a.diagnostics.detail = Some(conn);
        for system in [System::Mac, System::Linux] {
            let line = started(system, name);
            // It stays off the screen, and the shell writes only this line down.
            assert!(line.starts_with(&format!("read -rs {name}; export {name}; ")));
            at(&shown(&a, conn, system), &line);
        }
        let texts = shown(&a, conn, System::Windows);
        let order = [
            name,
            "Ortam değişkenlerini aç",
            "Huddlemux’u kapatıp yeniden aç.",
        ];
        assert!(order.map(|words| at(&texts, words)).is_sorted());
        assert!(
            !texts
                .iter()
                .any(|t| t.contains("read ") || t.contains("setx"))
        );
        // The key would also be taken by Claude Code itself.
        let warned = texts.iter().any(|t| t.contains("aboneliğin yerine"));
        assert_eq!(warned, conn == anthropic);
    }
}
#[test]
fn nothing_technical_shows_until_a_program_is_opened() {
    let mut a = app();
    assert!(!seen(&a).iter().any(|t| t.contains("/bin/codex")));
    let _ = a.update(Msg::ProbeDetail(Connection::Codex));
    let texts = seen(&a);
    at(&texts, "/opt/homebrew/bin/codex");
    at(&texts, "codex-cli 0.179.0");
    // The places that were searched stay folded as well.
    at(&texts, "Bakılan yerler (4)");
    at(&texts, "Sistem yolunda (PATH)");
    let searched = |bin: &str| {
        std::path::Path::new("/usr/bin")
            .join(bin)
            .display()
            .to_string()
    };
    let codex = searched("codex");
    assert!(!texts.contains(&codex));
    let _ = a.update(Msg::ProbePlaces);
    at(&seen(&a), &codex);
    // Another program opens with its own list folded.
    let _ = a.update(Msg::ProbeDetail(AGY));
    let texts = seen(&a);
    assert!(!texts.contains(&searched("agy")));
    at(&texts, "agy");
}
#[test]
fn a_missing_program_opens_with_the_steps_to_it() {
    let mut a = app();
    let _ = a.update(Msg::ProbeDetail(OPENCODE));
    let texts = seen(&a);
    let order = [
        "Programı kur",
        "Terminalde giriş yap",
        "opencode auth login",
        "Huddlemux’a dön ve programı yeniden ara",
    ];
    let order = order.map(|words| at(&texts, words));
    assert!(order.is_sorted(), "{order:?}");
    // Its button moved from the row to the first step.
    let pages = texts.iter().filter(|t| *t == "Kurulum sayfası").count();
    assert_eq!(pages, 2);
}
#[test]
fn a_check_of_all_asks_only_what_is_installed() {
    let mut a = app();
    let _ = a.update(Msg::CheckAll);
    let asked = programs().filter(|&c| a.diagnostics.pending(c));
    let asked: Vec<_> = asked.collect();
    assert_eq!(asked, [Connection::Codex, Connection::Claude, AGY]);
    // While they are asked, each says so and none can be asked twice.
    let texts = seen(&a);
    let busy = texts.iter().filter(|t| *t == "Denetleniyor…").count();
    assert_eq!(busy, 3);
    assert!(!texts.iter().any(|t| t == "Denetle" || t == "Yeniden dene"));
    let _ = a.update(Msg::Probe(OPENCODE, Probe::Repair));
    assert!(a.diagnostics.pending(OPENCODE));
}
#[test]
fn a_chat_on_another_computer_shows_the_programs_there() {
    let mut a = app();
    a.far("Ofis", "/home/deniz/magaza".into());
    a.page = Page::Connections;
    let texts = seen(&a);
    at(&texts, "Ofis üzerindeki programlar");
    at(&texts, "Claude Code");
    at(&texts, "Kurulu, girişi ilk mesajda anlaşılır");
    // Nothing about this computer: no version, no key, no search.
    let ours = ["Bu bilgisayardaki asistanların sürümü", "API anahtarları"];
    assert!(!texts.iter().any(|t| ours.contains(&t.as_str())));
}
#[test]
fn the_command_that_signs_in_runs_in_a_terminal_with_one_press() {
    use crate::terminal::Act;
    let mut a = app();
    // One that is missing, and one that did not let Ortak in.
    for (conn, line) in [(OPENCODE, "opencode auth login"), (AGY, "agy")] {
        let _ = a.update(Msg::ProbeDetail(conn));
        let mut w = Window::new();
        at(&w.texts(&a), line);
        let act = Msg::from(Act::Login(conn, line));
        let stops = w.stops(&a);
        assert!(
            stops
                .iter()
                .any(|msg| format!("{msg:?}") == format!("{act:?}"))
        );
    }
}
