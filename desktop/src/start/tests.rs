use super::*;
use crate::{
    app::{ArchiveRow, Doc},
    composer::modes,
    data::Row as Known,
    probes::Probes,
    testing::Window,
    worker::Handle,
};
use huddlemux_core::mode::Mode;
use iced::widget::text_editor::Content;
use std::path::Path;

fn project(name: &str) -> PathBuf {
    std::env::temp_dir().join("projeler").join(name)
}

/// A new chat with Claude in the project "kargo".
fn app() -> App {
    let (mut a, _) = App::new();
    a.left = false;
    a.library = Default::default();
    a.prefs.recent.clear();
    a.prefs.commands.clear();
    a.prefs.scope = None;
    let t = a.tab();
    t.chat = Chat::at(Connection::Claude, project("kargo"), None).unwrap();
    a
}
fn titles(a: &App) -> Vec<String> {
    a.ways().into_iter().map(|w| w.title).collect()
}
fn sees(a: &App, what: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t == what)
}

#[test]
fn a_way_to_begin_only_writes_into_the_message_box() {
    let mut a = app();
    let mut w = Window::new();
    assert_eq!(titles(&a), ["Bu projeyi anlat", "Bir hatayı bul ve düzelt"]);
    let mut b = app();
    for msg in w.clicked(&b, "Bir hatayı bul ve düzelt") {
        let _ = b.update(msg);
    }
    assert_eq!(b.current().draft.text(), "Şu hatayı bul ve düzelt: ");
    // The caret stands behind the words, where the user goes on.
    assert_eq!(
        b.current().draft.cursor().position.column,
        "Şu hatayı bul ve düzelt: ".len()
    );
    assert!(!b.current().busy && b.current().docs.is_empty());
    // A message that is being written has no other one beside it.
    assert!(b.ways().is_empty() && !sees(&b, "Bu projeyi anlat"));
    // Taking it away brings the ways back.
    b.tab().draft = Content::new();
    assert!(sees(&b, "Bu projeyi anlat"));
    a.tasks = true;
    assert!(!sees(&a, "Bu projeyi anlat"), "the panel needs the room");
}

#[test]
fn the_ways_fit_the_state_of_the_project() {
    let mut a = app();
    let dir = project("kargo");
    let found = vec!["npm run dev".into(), "npm run test".into()];
    let _ = a.update(crate::tasks::Act::Found(dir.clone(), found).into());
    a.repos
        .insert(dir.clone(), crate::git::Repo::of(&["a", "b", "c"]));
    let all = a.ways();
    assert_eq!(
        titles(&a),
        [
            "Bu projeyi anlat",
            "3 dosyadaki değişikliği gözden geçir",
            "Testleri çalıştır, kırılanı düzelt"
        ]
    );
    assert_eq!(all[2].note, "npm run test");
    assert!(
        matches!(&all[2].go, Msg::Write(words) if words.starts_with("`npm run test` çalıştır."))
    );
    // Who has worked here goes back to that first.
    let row = |title: &str, last, dir: &Path| {
        let mut chat = Chat::at(Connection::Codex, dir.into(), None).unwrap();
        chat.id = Some(title.into());
        Known {
            chat,
            title: title.into(),
            query: String::new(),
            key: title.into(),
            last,
        }
    };
    let rows = vec![
        row("Eski", 100, &dir),
        row("Yeni", 200, &dir),
        row("Başka yer", 300, &project("diger")),
    ];
    a.library = std::sync::Arc::new(crate::data::Library {
        rows,
        ..Default::default()
    });
    a.arrange();
    let all = a.ways();
    assert_eq!(all[0].title, "Yeni");
    assert!(matches!(all[0].go, Msg::Open(1)) && all.len() == 3);
    assert!(all.iter().all(|w| w.title != "Bu projeyi anlat"));
    assert!(a.rows.iter().any(|r| matches!(r, ArchiveRow::Session(_))));
}

#[test]
fn the_command_for_the_tests_is_found_by_its_words() {
    let find = |all: &[&'static str]| tests(all.iter().copied());
    assert_eq!(find(&["cargo run", "cargo test"]), Some("cargo test"));
    assert_eq!(find(&["go test ./..."]), Some("go test ./..."));
    assert_eq!(find(&["pytest"]), Some("pytest"));
    assert_eq!(find(&["npm run latest", "make contest"]), None);
}

#[test]
fn a_new_chat_moves_to_another_project_with_everything_in_it() {
    let mut a = app();
    let t = a.tab();
    t.draft = Content::with_text("Yarım ileti");
    t.chat.model = Some("sonnet".into());
    t.chat.effort = Some("high".into());
    t.worker = Some(Handle::idle().0);
    t.agent_limit = std::num::NonZeroU8::new(3);
    t.hands = Some(huddlemux_core::hands::By::Codex);
    let _ = a.update(modes::Act::Pick(Mode::Ask).into());
    let _ = a.update(modes::Act::Plan.into());
    let id = a.current().id;
    let _ = a.update(Msg::Project(Some(project("diger"))));
    let t = a.current();
    assert_eq!(a.tabs.len(), 1);
    assert!(
        t.id != id && t.worker.is_none(),
        "the old folder was left behind"
    );
    assert_eq!(t.chat.cwd, project("diger"));
    assert_eq!(t.draft.text(), "Yarım ileti");
    assert_eq!(t.chat.model.as_deref(), Some("sonnet"));
    assert_eq!(t.chat.effort.as_deref(), Some("high"));
    assert!(t.rights.plan && t.rights.mode == Mode::Ask);
    assert_eq!(t.agent_limit, std::num::NonZeroU8::new(3));
    assert_eq!(t.hands, Some(huddlemux_core::hands::By::Codex));
    // What needs trust was meant for the other folder.
    for mode in [Mode::Auto, Mode::Full] {
        a.tab().rights.mode = mode;
        let _ = a.update(Msg::Project(Some(project("kargo"))));
        assert_eq!(a.current().rights.mode, Mode::Provider);
    }
    // A chat that has begun stays where it is.
    a.tab().add_doc(Doc::new(true, "Soru".into()));
    let _ = a.update(Msg::Project(Some(project("diger"))));
    assert_eq!(a.tabs.len(), 2);
    assert_eq!(a.tabs[0].chat.cwd, project("kargo"));
}

#[test]
fn the_name_of_the_project_opens_the_list_of_projects() {
    let mut a = app();
    a.prefs.recent = vec![project("diger"), project("kargo")];
    let mut w = Window::new();
    w.settle_on(&mut a, "kargo");
    assert!(a.palette_open() && a.palette.level == Level::Projects);
    assert!(sees(&a, "Başka bir klasör aç…"));
    w.settle_on(&mut a, "diger");
    assert!(!a.palette_open());
    assert_eq!(a.current().chat.cwd, project("diger"));
    assert_eq!(a.tabs.len(), 1);
}

#[test]
fn a_chat_that_was_left_unsent_is_listed_by_its_words() {
    let mut a = app();
    a.tab().draft = Content::with_text("Fatura şablonunu düzelt\nve bana gönder");
    let left = a.current().id;
    let _ = a.update(Msg::New(Connection::Codex));
    let name = |a: &App| {
        let rows = a.rows.iter().copied();
        let mut open = rows.filter(|r| matches!(r, ArchiveRow::Open(id, _) if *id == left));
        let line = a.recent_line(open.next()?, 0., 0, a.ink())?;
        Some(line.title)
    };
    // By the short name that it gets when it is sent.
    assert_eq!(name(&a).as_deref(), Some("Fatura şablonunu düzelt"));
    // A name that the user gave stays.
    let t = a.tabs.iter_mut().find(|t| t.id == left).unwrap();
    (t.title, t.named) = ("Faturalar".into(), true);
    assert_eq!(name(&a).as_deref(), Some("Faturalar"));
}

#[test]
fn a_chat_without_a_project_asks_for_one() {
    let mut a = app();
    a.tab().chat.cwd = PathBuf::new();
    assert!(sees(&a, "Hangi projede çalışalım?") && sees(&a, "Proje klasörü aç"));
    a.prefs.recent = (0..6).map(|i| project(&format!("p{i}"))).collect();
    assert_eq!(
        titles(&a),
        ["p0", "p1", free::TITLE, "Başka bir klasör aç…"]
    );
    let mut w = Window::new();
    let seen = w.texts(&a);
    for title in titles(&a) {
        assert!(seen.contains(&title), "{title}: {seen:?}")
    }
    a.tab().draft = Content::with_text("Taslak");
    let _ = a.update(Msg::Project(Some(project("p1"))));
    assert_eq!(a.current().draft.text(), "Taslak");
    assert!(sees(&a, "projesinde ne yapalım?"));
}

#[test]
fn one_press_changes_who_answers() {
    let mut a = app();
    assert!(!sees(&a, "Codex"), "nobody else was found");
    let dir = a.current().chat.cwd.clone();
    a.diagnostics = Probes::sample(&dir, 0);
    // Antigravity does not answer, but it is here. OpenCode and Copilot are not.
    let names: Vec<_> = a.partners().into_iter().map(name).collect();
    assert_eq!(names, ["Codex", "Claude", "Antigravity"]);
    a.tab().draft = Content::with_text("Yarım ileti");
    let mut w = Window::new();
    w.settle_on(&mut a, "Codex");
    assert_eq!(a.current().chat.connection, Connection::Codex);
    assert_eq!(a.current().draft.text(), "Yarım ileti");
    assert_eq!(a.tabs.len(), 1);
    // The one in use stands there also when it pays by use.
    a.tab().chat.connection = Connection::OpenAI;
    assert!(a.partners().contains(&Connection::OpenAI));
    assert!(!a.partners().contains(&Connection::Anthropic));
}

#[test]
fn a_low_window_drops_rows_before_anything_else() {
    let mut a = app();
    let dir = a.current().chat.cwd.clone();
    a.diagnostics = Probes::sample(&dir, 0);
    let mut last = WAYS;
    for height in [900., 768., 520., 420., 340., 200.] {
        a.height = height;
        let (over, under, rows) = a.halves();
        assert!(rows <= last && over > 0. && under >= 0., "{height}");
        let used = HEADER_H + BOX + over + under;
        assert!(
            used <= height.max(HEADER_H + BOX + over),
            "{height}: {used}"
        );
        last = rows
    }
    assert_eq!(last, 0);
    a.height = 520.;
    assert_eq!(a.halves().2, WAYS);
}

#[test]
fn a_project_of_another_computer_keeps_its_name() {
    let mut a = app();
    a.far("Ofis", "/yerel".into());
    // The chat itself knows no folder; the connection does.
    assert_eq!(a.current().label(), "");
    assert!(sees(&a, "magaza") && sees(&a, "projesinde ne yapalım?"));
    a.tab().add_doc(Doc::new(true, "Merhaba".into()));
    a.tab().title = "Stok uyarısı".into();
    assert!(sees(&a, "magaza") && sees(&a, "Stok uyarısı"));
    // Without the connection nobody knows the project.
    a.tab().docs.clear();
    a.tab().reflow();
    a.ssh.links.clear();
    assert!(sees(&a, "Ne yapalım?") && !sees(&a, "projesinde ne yapalım?"));
}

#[test]
fn a_chat_can_begin_without_a_project() {
    let (mut a, _) = App::new();
    // Nothing was ever opened: the first thing to do is seen, and the other way too.
    assert!(sees(&a, "Proje klasörü aç") && sees(&a, free::TITLE));
    assert!(sees(&a, free::NOTE));
    let place = free::dir().unwrap();
    assert!(free::is(&place) && !free::is(&project("Projesiz")));
    let _ = a.update(Msg::Project(Some(place.clone())));
    assert!(!a.current().homeless() && a.current().chat.cwd == place);
    assert!(sees(&a, "Projesiz") && sees(&a, FREE) && !sees(&a, REST));
    assert_eq!(titles(&a)[0], "Bir konuyu açıkla");
    // It is offered once, not as a project as well.
    let (mut b, _) = App::new();
    b.prefs.recent = vec![project("kargo"), place];
    b.tab().chat.cwd = PathBuf::new();
    assert_eq!(titles(&b), ["kargo", free::TITLE, "Başka bir klasör aç…"]);
}

#[test]
fn a_chat_without_a_project_can_go_on_in_one() {
    let (mut a, _) = App::new();
    a.prefs.recent = vec![project("kargo")];
    a.tab().chat.cwd = free::dir().unwrap();
    a.tab().title = "Bir soru".into();
    a.tab().add_doc(Doc::new(true, "Merhaba".into()));
    a.tab().add_doc(Doc::new(false, "Buyur".into()));
    a.tab().reflow();
    a.arrange();
    // Neither a Git page nor a copy belongs to it.
    assert_eq!(a.no_branches(), Some(free::NO_GIT));
    assert_eq!(a.no_copy(), Some("Bu sohbetin projesi yok"));
    let _ = a.update(Msg::Popup(Some(crate::app::Popup::Chat)));
    assert!(sees(&a, free::CARRY));
    let _ = a.update(Msg::Escape);
    let _ = a.update(Move::Open(Level::Carry, String::new()).into());
    assert!(sees(&a, "kargo") && sees(&a, "Başka bir klasör…"));
    let old = a.current().id;
    let _ = a.update(Msg::Escape);
    let _ = a.update(free::Act::Carry(Some(project("kargo"))).into());
    assert!(a.current().transfer.is_some());
    let _ = a.update(Msg::Transfer(old, crate::transfer::Act::Go(true)));
    assert_ne!(a.current().id, old);
    assert_eq!(a.current().chat.cwd, project("kargo"));
    // A chat of a project is not carried anywhere.
    let _ = a.update(free::Act::Carry(Some(project("web"))).into());
    assert!(a.current().transfer.is_none());
}

#[test]
fn project_picker_and_prompts_have_separate_targets_in_both_languages() {
    use crate::lang::Language;
    for (language, question, first, last) in [
        (
            Language::Turkish,
            REST,
            "Bu projeyi anlat",
            "Bir hatayı bul ve düzelt",
        ),
        (
            Language::English,
            "what’s next?",
            "Describe this project",
            "Find and fix a bug",
        ),
    ] {
        let mut a = app();
        a.prefs.language = language;
        for width in [560., 1250.] {
            let size = iced::Size::new(width, 635.);
            let _ = a.update(Msg::Size(size));
            let mut w = Window::of(size);
            let project = w.spot(&a, "kargo").unwrap();
            let q = w.spot(&a, question).unwrap();
            let one = w.spot(&a, first).unwrap();
            let two = w.spot(&a, last).unwrap();
            assert!(project.x + project.width < q.x);
            assert!(one.x + one.width < two.x || one.y + one.height < two.y);
            assert!(two.x + two.width <= width && two.y + two.height < size.height);
            assert!(
                w.clicked(&a, last)
                    .iter()
                    .any(|m| matches!(m, Msg::Write(_)))
            );
        }
    }
}

#[test]
fn short_windows_keep_all_short_prompts_and_literal_folder_names() {
    let mut a = app();
    let size = iced::Size::new(900., 420.);
    let _ = a.update(Msg::Size(size));
    a.tab().chat.cwd = free::dir().unwrap();
    a.diagnostics = Probes::sample(&a.current().chat.cwd, 0);
    let mut w = Window::of(size);
    assert!(a.names_partners());
    let first = w.spot(&a, "Bir konuyu açıkla").unwrap();
    let last = w.spot(&a, "Bir hatayı yorumla").unwrap();
    assert_eq!(first.y, last.y);
    assert!(last.y + last.height < size.height);
    a.prefs.language = crate::lang::Language::English;
    a.tab().chat.cwd = project("Sunucu");
    assert!(w.spot(&a, "Sunucu").is_some());
}

#[test]
fn setup_from_first_chat_preserves_unsent_draft() {
    let mut a = app();
    a.tab().draft = Content::with_text("taslak");
    // It is there, so nothing has to be set up.
    a.diagnostics = Probes::sample(&a.current().chat.cwd, 0);
    assert!(a.assistant_setup().is_none());
    let absent = Connection::LocalAcp(huddlemux_core::connection::Profile::OpenCode);
    a.tab().chat.connection = absent;
    let (label, open) = a.assistant_setup().unwrap();
    assert_eq!(label, "Asistanı kur ve oturum aç");
    let _ = a.update(open);
    assert_eq!(a.diagnostics.detail, Some(absent));
    assert_eq!(a.current().draft.text(), "taslak");
    assert!(a.current().docs.is_empty() && !a.current().busy);
}
