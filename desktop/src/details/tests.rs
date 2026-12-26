use super::*;
use crate::{
    app::Doc,
    testing::Window,
    turn::Step,
    worker::{Command, Handle},
};
use huddlemux_core::stream::{CommandInfo, Tool};

#[test]
fn a_path_is_told_from_the_folder_of_the_chat() {
    assert_eq!(below("/srv/proje/src/a.rs", "/srv/proje"), "src/a.rs");
    assert_eq!(below("/srv/proje/src/a.rs", "/srv/proje/"), "src/a.rs");
    assert_eq!(below(r"C:\iş\src\a.rs", r"C:\iş"), "src/a.rs");
    assert_eq!(below(r"\\?\C:\iş\src\a.rs", r"C:\iş"), "src/a.rs");
    assert_eq!(
        below("/srv/proje-2/a.rs", "/srv/proje"),
        "/srv/proje-2/a.rs"
    );
    assert_eq!(below("src/a.rs", "/srv/proje"), "src/a.rs");
    assert_eq!(below("/a.rs", ""), "/a.rs");
}
fn app() -> App {
    let (mut a, _) = App::new();
    a.prefs = Default::default();
    a.page = Page::Chat;
    a.tab().chat.cwd = "/srv/proje".into();
    a
}
fn turn(a: &mut App, patches: &[&str]) {
    let t = a.tab();
    t.turn += 1;
    t.begin_attempt("Düzelt".into(), None);
    let attempt = t.attempt().unwrap();
    for (i, patch) in patches.iter().enumerate() {
        attempt.step(&Tool {
            id: format!("{i}"),
            name: "Edit".into(),
            status: "Tamamlandı".into(),
            patch: (*patch).into(),
            ..Default::default()
        });
    }
}
fn sees(a: &App, words: &str) -> bool {
    Window::new().texts(a).iter().any(|t| t.contains(words))
}
const NEW: &str = "diff --git a/src/b.rs b/src/b.rs\nnew file mode 100644\n--- /dev/null\n+++ b/src/b.rs\n@@ -0,0 +1,2 @@\n+bir\n+iki\n";
const EDIT: &str = "diff --git a/src/b.rs b/src/b.rs\n--- a/src/b.rs\n+++ b/src/b.rs\n@@ -1,2 +1,2 @@\n bir\n-iki\n+üç\n";
const OTHER: &str = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1 @@\n-x\n+y\n";

#[test]
fn the_files_of_all_turns_are_added_up_the_latest_first() {
    let mut a = app();
    turn(&mut a, &[OTHER, NEW]);
    turn(&mut a, &[EDIT]);
    let files = touched(a.current(), "/srv/proje");
    let told: Vec<_> = files
        .iter()
        .map(|f| (f.path.as_str(), f.change, f.added, f.removed))
        .collect();
    assert_eq!(
        told,
        [
            ("src/b.rs", Change::Created, 3, 1),
            ("a.rs", Change::Edited, 1, 1)
        ]
    );
}
#[test]
fn an_empty_chat_has_no_details_beside_it() {
    let mut a = app();
    a.width = 1366.;
    a.right = true;
    assert!(a.current().welcome() && a.right_width() == 0.);
    assert!(!sees(&a, "Ayrıntılar"));
    a.tab().add_doc(Doc::new(true, "Merhaba".into()));
    assert!(a.right_width() > 0. && sees(&a, "Ayrıntılar"));
    assert!(sees(&a, "ilk yanıttan sonra görünür"));
    // What opens it does not close it again.
    let _ = a.update(Act::Open.into());
    assert!(a.right);
}
#[test]
fn a_full_context_offers_to_make_room_and_keeps_the_draft() {
    let mut a = app();
    a.width = 1366.;
    a.right = true;
    a.tab().add_doc(Doc::new(true, "Merhaba".into()));
    a.tab().state.context = Some(164_000);
    a.tab().state.capacity = Some(200_000);
    assert!(sees(&a, "%82 dolu") && !sees(&a, "Sohbeti özetle"));
    a.tab().commands = vec![CommandInfo {
        name: "compact".into(),
        ..Default::default()
    }];
    assert!(sees(&a, "Sohbeti özetle"));
    a.tab().draft = text_editor::Content::with_text("yarım kalan");
    let (worker, asked) = Handle::idle();
    a.tab().worker = Some(worker);
    let _ = a.update(Act::Compact.into());
    let order = asked.try_recv().expect("nothing was sent").cmd;
    assert!(matches!(order, Command::Send(message) if message.text == "/compact"));
    let sent = a.current().docs.iter().rev().find(|d| d.user);
    assert_eq!(sent.map(|d| d.raw.as_str()), Some("/compact"));
    assert_eq!(a.current().draft.text().trim_end(), "yarım kalan");
    // While the turn runs there is nothing to press.
    assert!(a.current().busy && !a.may_compact());
}
#[test]
fn what_keeps_a_chat_from_being_summarised_is_said_in_words() {
    let compact = || CommandInfo {
        name: "compact".into(),
        ..Default::default()
    };
    let mut a = app();
    assert_eq!(a.no_compact(), Some("Sohbet henüz boş"));
    a.tab().add_doc(Doc::new(true, "Merhaba".into()));
    assert_eq!(a.no_compact(), Some("Önce bir mesaj gönder"));
    a.tab().commands = vec![CommandInfo {
        name: "review".into(),
        ..Default::default()
    }];
    assert_eq!(a.no_compact(), Some("Bu asistanda yok"));
    a.tab().commands.push(compact());
    assert_eq!(a.no_compact(), None);
    a.tab().busy = true;
    assert_eq!(a.no_compact(), Some("Yanıt sürüyor"));
    // Another computer has to be able to say what it offers.
    let mut far = app();
    far.far("Ofis", "/srv/uzak".into());
    far.tab().add_doc(Doc::new(true, "Merhaba".into()));
    assert_eq!(far.no_compact(), Some("Önce bir mesaj gönder"));
    for link in far.ssh.links.values_mut() {
        link.features.clear()
    }
    assert_eq!(
        far.no_compact(),
        Some("Uzak bilgisayarda Huddlemux’u güncelle")
    );
    far.tab().commands = vec![compact()];
    assert_eq!(far.no_compact(), None);
}
#[test]
fn a_far_chat_names_its_computer_and_nothing_of_this_one() {
    let mut a = app();
    a.far("Ofis", "/srv/uzak".into());
    a.width = 1366.;
    a.right = true;
    a.tab().add_doc(Doc::new(true, "Merhaba".into()));
    a.tab().chat.id = Some("0199".into());
    assert!(sees(&a, "Ofis") && sees(&a, "/home/deniz/magaza"));
    assert!(!sees(&a, "/srv/proje"));
    a.tab().chat.connection = Connection::Claude;
    assert_eq!(a.resume().as_deref(), Some("claude --resume 0199"));
    let mut here = app();
    here.tab().chat.connection = Connection::Claude;
    here.tab().chat.id = Some("0199".into());
    assert_eq!(here.resume().as_deref(), Some("claude --resume 0199"));
    here.tab().chat.connection = Connection::OpenAI;
    assert_eq!(here.resume(), None);
}
#[test]
fn a_step_without_a_file_leaves_the_list_alone() {
    let mut a = app();
    turn(&mut a, &[""]);
    let steps: &[Step] = &a
        .current()
        .docs
        .last()
        .unwrap()
        .attempt
        .as_ref()
        .unwrap()
        .steps;
    assert_eq!(steps.len(), 1);
    assert!(touched(a.current(), "/srv/proje").is_empty());
}
#[test]
fn an_older_ortak_there_is_named_where_the_spending_would_stand() {
    let mut a = app();
    a.far("Ofis", "/srv/uzak".into());
    a.width = 1366.;
    a.right = true;
    a.tab().chat.connection = Connection::Claude;
    a.tab().chat.id = Some("0199".into());
    a.tab().add_doc(Doc::new(true, "Merhaba".into()));
    let old = serde_json::json!({"version":"0.14.1","features":[]});
    a.far_tells(old, None);
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.clear();
    a.install_stock();
    assert!(sees(&a, "sayamıyor") && sees(&a, "Huddlemux’u güncelle"));
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.push("ledger".into());
    assert!(!sees(&a, "sayamıyor"));
}

#[test]
fn draft_impact_uses_only_unsent_text_and_the_active_context() {
    use iced::widget::text_editor::Content;
    let mut a = app();
    assert!(a.draft_impact().is_none());
    a.tab().state.capacity = Some(1000);
    a.tab().state.context = Some(200);
    a.tab().draft = Content::with_text(&"x".repeat(300));
    let (title, _) = a.draft_impact().unwrap();
    assert!(title.contains("75–150") && title.contains("%30"), "{title}");
    a.tab().along = crate::along::sample("Yerel açıklama");
    let (_, hint) = a.draft_impact().unwrap();
    assert!(hint.contains("a.rs"));
    assert!(!hint.contains("Yerel açıklama"));
    a.tab().draft = Content::with_text("/tools");
    assert!(a.draft_impact().is_none());
}
