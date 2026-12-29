use super::{file::store_in, *};
use crate::{app::Doc, testing};
use iced::widget::text_editor::Edit as Typed;
use std::{path::PathBuf, sync::Arc};

fn app() -> (App, impl Drop) {
    let scope = crate::platform::memory_profile();
    (App::new().0, scope)
}
fn write(a: &mut App, text: &str) {
    a.tab().draft = Content::with_text(text)
}
fn draft(a: &App) -> String {
    a.current().draft.text().trim_end().to_owned()
}
fn sees(a: &App, words: &str) -> bool {
    let texts = testing::Window::new().texts(a);
    texts.iter().any(|t| t.contains(words))
}
fn act(a: &mut App, act: Act) {
    let _ = a.update(act.into());
}
fn keep(a: &mut App, name: &str, text: &str) {
    act(a, Act::Open);
    act(a, Act::New(None));
    act(a, Act::Name(name.into()));
    act(a, Act::Text(Action::SelectAll));
    act(
        a,
        Act::Text(Action::Edit(Typed::Paste(Arc::new(text.into())))),
    );
    act(a, Act::Save)
}
fn wrong(a: &App) -> Option<&str> {
    match &a.saved.open {
        Some(Window::Form(form)) => form.wrong.as_deref(),
        _ => None,
    }
}

#[test]
fn a_saved_prompt_comes_into_the_box_and_is_not_sent() {
    let (mut a, _profile) = app();
    act(&mut a, Act::Open);
    assert!(a.sheet() && sees(&a, "Henüz kayıtlı istem yok."));
    keep(&mut a, "Kod inceleme", "Bu farkı incele.\nTürkçe yaz.");
    assert!(sees(&a, "/Kod-inceleme") && sees(&a, "Bu farkı incele."));
    act(&mut a, Act::Leave);
    assert!(!a.sheet());

    // The menu offers it, and Enter only writes it.
    write(&mut a, "/kod");
    let rows = a.picker().unwrap();
    assert_eq!(rows[0].title, "/Kod-inceleme");
    let _ = a.update(Msg::Send);
    assert_eq!(draft(&a), "Bu farkı incele.\nTürkçe yaz.");
    assert!(a.current().docs.is_empty() && !a.current().busy);
    // Words behind the name come below it.
    write(&mut a, "/kod-inceleme yalnızca src");
    let _ = a.update(Msg::Send);
    assert_eq!(draft(&a), "Bu farkı incele.\nTürkçe yaz.\n\nyalnızca src");
    // From the "+" it goes below what stands there.
    write(&mut a, "Önce şu:");
    let _ = a.update(Msg::Menu(Menu::Commands));
    act(&mut a, Act::Write("Kod-inceleme".into()));
    assert_eq!(draft(&a), "Önce şu:\n\nBu farkı incele.\nTürkçe yaz.");
    assert!(a.menu.is_none() && a.current().docs.is_empty());
}
#[test]
fn notes_on_lines_wait_with_their_draft() {
    let (mut a, _profile) = app();
    a.tab().along = crate::along::sample("Neden iki?");
    act(&mut a, Act::Aside);
    assert!(!a.current().laden() && sees(&a, "1 taslak"));
    act(&mut a, Act::Aside);
    assert_eq!(a.current().along, crate::along::sample("Neden iki?"));
    assert!(sees(&a, "1 satır notu") && a.saved.kept.drafts.is_empty());
}
#[test]
fn a_draft_with_notes_is_found_in_the_file_again() {
    use crate::along::{Act as Along, Remark, typed};
    let (mut a, _profile) = app();
    let id = a.current().id;
    // A pasted text came first, and one field was opened for nothing.
    assert_eq!(a.set_beside(id, &"satır\n".repeat(200)), Ok(true));
    for (line, words) in [(1, "Neden?"), (2, "Fazla."), (3, "")] {
        let remark = Remark::said("src/a.rs", line, "bir", String::new());
        let _ = a.update(Along::New(remark.into()).into());
        let _ = a.update(typed(words));
    }
    let told = a.current().along.told();
    assert_eq!(told, "2 satır notu ve 1 yapıştırılan metin");
    act(&mut a, Act::Aside);
    // The file is read again before the draft is taken out of it.
    let read = Kept::parse(a.saved.kept.encode().as_bytes()).unwrap();
    assert_eq!(read, a.saved.kept);
    a.saved.kept = read;
    testing::Window::new().click(&mut a, "Geri al");
    assert_eq!(a.current().along.told(), told);
    assert!(a.saved.kept.drafts.is_empty());
}
#[test]
fn a_text_over_the_limit_is_never_lost() {
    let (mut a, _profile) = app();
    let long = "uzun satır\n".repeat(MOST / 11);
    assert!(long.len() > MOST);
    // It cannot be sent, but it can wait, and it comes back into an empty box.
    write(&mut a, &long);
    act(&mut a, Act::Aside);
    assert!(a.current().draft.is_empty());
    act(&mut a, Act::Aside);
    assert_eq!(draft(&a), long.trim_end());
    assert!(a.saved.kept.drafts.is_empty());
    // Below other words it does not fit, and stays where it is.
    act(&mut a, Act::Aside);
    write(&mut a, "Şimdi");
    let kept = a.saved.kept.drafts[0].clone();
    act(&mut a, Act::Take(kept));
    assert_eq!(
        (draft(&a).as_str(), a.saved.kept.drafts.len()),
        ("Şimdi", 1)
    );

    // What was typed behind the name of a prompt stands nowhere else.
    write(&mut a, "");
    keep(&mut a, "incele", "Bunu incele.");
    act(&mut a, Act::Leave);
    write(&mut a, &format!("/incele {long}"));
    let _ = a.update(Msg::Send);
    assert_eq!(draft(&a), format!("Bunu incele.\n\n{}", long.trim_end()));
    let _ = a.update(Msg::Send);
    assert!(sees(&a, "Mesaj çok uzun") && a.current().error.is_empty());
    assert!(a.current().docs.is_empty());
}
#[test]
fn a_message_that_begins_with_a_path_is_not_a_name() {
    let (mut a, _profile) = app();
    keep(&mut a, "incele", "Bunu incele.");
    act(&mut a, Act::Leave);
    for text in ["/Users/ali/not.md dosyasını oku", "/tmp/not.md"] {
        write(&mut a, text);
        // Enter closes the "+" menu before its row does something.
        act(&mut a, Act::Write("incele".into()));
        assert_eq!(draft(&a), format!("{text}\n\nBunu incele."));
    }
    for typed in ["/", "/inc"] {
        write(&mut a, typed);
        act(&mut a, Act::Write("incele".into()));
        assert_eq!(draft(&a), "Bunu incele.");
    }
}
#[test]
fn a_form_that_was_left_comes_back_with_its_words() {
    let (mut a, _profile) = app();
    act(&mut a, Act::Open);
    act(&mut a, Act::New(None));
    // Nothing was written, so there is nothing to tell.
    act(&mut a, Act::Leave);
    assert!(a.toast.is_none());
    act(&mut a, Act::New(None));
    act(&mut a, Act::Name("uzun".into()));
    let words = Typed::Paste(Arc::new("Yarım kalan istem".into()));
    act(&mut a, Act::Text(Action::Edit(words)));
    // A press beside the window and Escape both leave it.
    let _ = a.update(Msg::Escape);
    assert!(sees(&a, "İstem kaydedilmedi.") && sees(&a, "Henüz kayıtlı istem yok."));
    testing::Window::new().click(&mut a, "Geri al");
    assert!(sees(&a, "Yeni istem") && a.toast.is_none());
    act(&mut a, Act::Save);
    assert_eq!(a.prompt("uzun").unwrap().text, "Yarım kalan istem");
    // One that was saved is not told to be lost.
    assert!(sees(&a, "/uzun kaydedildi."));
    act(&mut a, Act::Leave);
    assert!(!a.sheet() && !sees(&a, "İstem kaydedilmedi."));
}
#[test]
fn a_name_belongs_to_one_prompt() {
    let (mut a, _profile) = app();
    keep(&mut a, "test", "Bir");
    for (name, why) in [
        ("TEST", "Bu adda bir istem var."),
        ("model", "Huddlemux’un bu adda bir komutu var."),
        (" / ", "Bir ad yaz."),
    ] {
        keep(&mut a, name, "İki");
        assert_eq!(wrong(&a), Some(why), "{name}");
        act(&mut a, Act::Leave);
    }
    // Its own name is no obstacle, and it can get another one.
    for name in ["Test", "sına"] {
        let old = a.saved.kept.prompts[0].name.clone();
        act(&mut a, Act::Change(old));
        act(&mut a, Act::Name(name.into()));
        act(&mut a, Act::Save);
        let names: Vec<_> = a.saved.kept.prompts.iter().map(|p| &p.name).collect();
        assert_eq!(names, [name]);
    }
    // What was deleted comes back.
    act(&mut a, Act::Drop("sına".into()));
    assert!(a.saved.kept.prompts.is_empty() && sees(&a, "İstem silindi."));
    testing::Window::new().click(&mut a, "Geri al");
    assert!(a.prompt("sına").is_some());
}
#[test]
fn an_own_message_becomes_a_prompt() {
    let (mut a, _profile) = app();
    a.tab()
        .add_doc(Doc::new(true, "Testleri çalıştır ve özetle".into()));
    act(&mut a, Act::New(Some(0)));
    assert!(sees(&a, "Yeni istem"));
    act(&mut a, Act::Save);
    // It did not come from the list, so it does not lead there.
    assert!(!a.sheet());
    let prompt = a.prompt("testleri-çalıştır-ve").unwrap();
    assert_eq!(prompt.text, "Testleri çalıştır ve özetle");
}
#[test]
fn a_draft_waits_aside_for_any_chat() {
    let (mut a, _profile) = app();
    act(&mut a, Act::Aside);
    assert!(sees(&a, "Kenarda taslak yok."));
    write(&mut a, "Yarım kalan iş");
    a.tab().pictures = pictures::kept(vec![PathBuf::from("/a.png")]);
    act(&mut a, Act::Aside);
    assert!(a.current().draft.is_empty() && a.current().pictures.is_empty());
    assert!(sees(&a, "1 taslak"));
    // The toast undoes it.
    testing::Window::new().click(&mut a, "Geri al");
    assert_eq!(
        (draft(&a).as_str(), a.current().pictures.len()),
        ("Yarım kalan iş", 1)
    );
    assert!(a.saved.kept.drafts.is_empty());

    act(&mut a, Act::Aside);
    write(&mut a, "İkinci");
    act(&mut a, Act::Aside);
    // With more than one the menu asks which.
    a.tab().chat.id = Some("bir".into());
    let conn = a.current().chat.connection;
    let _ = a.update(Msg::New(conn));
    act(&mut a, Act::Aside);
    assert_eq!(a.menu, Some(Menu::Drafts));
    let rows = a.draft_rows();
    let titles: Vec<_> = rows.iter().map(|r| (&*r.title, &*r.note)).collect();
    assert_eq!(titles, [("İkinci", ""), ("Yarım kalan iş", "1 görsel")]);
    write(&mut a, "Şimdi");
    let _ = a.update(rows[1].msg.clone());
    // The same row pressed twice brings it once.
    let _ = a.update(rows[1].msg.clone());
    assert_eq!(draft(&a), "Şimdi\n\nYarım kalan iş");
    assert!(a.menu.is_none() && a.current().pictures.len() == 1);
    // One is left, and an empty box takes it without a question.
    write(&mut a, "");
    a.tab().pictures.clear();
    act(&mut a, Act::Aside);
    assert_eq!(draft(&a), "İkinci");
    assert!(a.saved.kept.drafts.is_empty() && !sees(&a, "taslak"));
}
#[test]
fn a_draft_with_a_file_waits_for_a_chat_that_takes_it() {
    use huddlemux_core::connection::Connection;
    let (mut a, _profile) = app();
    let conn = a.current().chat.connection;
    write(&mut a, "Rapora bak");
    a.tab().pictures = pictures::kept(vec!["/a.png".into(), "/rapor.pdf".into()]);
    act(&mut a, Act::Aside);
    let nowhere = [
        (conn, "", "Dosya eklemek için önce proje klasörünü seç."),
        (Connection::Anthropic, "/proje", "Doğrudan API sohbetleri"),
    ];
    for (conn, dir, why) in nowhere {
        (a.tab().chat.connection, a.tab().chat.cwd) = (conn, dir.into());
        act(&mut a, Act::Aside);
        assert!(
            sees(&a, why) && sees(&a, "Taslak kenarda duruyor."),
            "{why}"
        );
        assert!(draft(&a).is_empty() && a.current().pictures.is_empty());
        assert_eq!(a.saved.kept.drafts.len(), 1);
    }
    a.tab().chat.connection = conn;
    act(&mut a, Act::Aside);
    assert!(draft(&a).starts_with("Rapora bak") && draft(&a).ends_with("rapor.pdf"));
    assert_eq!(a.current().pictures.len(), 1);
    assert!(a.saved.kept.drafts.is_empty());
}
#[test]
fn old_news_from_the_file_changes_nothing() {
    let (mut a, _profile) = app();
    let before = a.saved.changes;
    write(&mut a, "Yarım kalan iş");
    act(&mut a, Act::Aside);
    // This look began before the draft was set aside.
    act(&mut a, Act::Read(before, Ok(Kept::default())));
    assert_eq!(a.saved.kept.drafts.len(), 1);
    // Another window took the draft while the menu was open.
    let _ = a.update(Msg::Menu(Menu::Drafts));
    let now = a.saved.changes;
    act(&mut a, Act::Read(now, Ok(Kept::default())));
    assert!(a.menu.is_none() && !sees(&a, "1 taslak"));
}
#[test]
fn two_windows_share_one_file_and_a_broken_one_is_left_alone() {
    let home = std::env::temp_dir().join(format!(
        "ortak-shelf-{}",
        huddlemux_core::cache::hash(std::time::SystemTime::now())
    ));
    std::fs::create_dir(&home).unwrap();
    let prompt = |name: &str| Prompt {
        name: name.into(),
        text: "\"tırnak\"\nve satır".into(),
    };
    let draft = Draft {
        text: String::new(),
        pictures: vec![home.join("a.png")],
        along: crate::along::sample("Neden?"),
        at: 7,
    };
    store_in(&home, &Edit::Keep(prompt("bir"), None)).unwrap();
    store_in(&home, &Edit::Aside(draft.clone())).unwrap();
    let kept = store_in(&home, &Edit::Keep(prompt("iki"), None)).unwrap();
    assert_eq!(kept.prompts, [prompt("bir"), prompt("iki")]);
    assert_eq!(kept.drafts, std::slice::from_ref(&draft));
    let read = Kept::parse(&text(&home).unwrap().unwrap()).unwrap();
    assert_eq!(read, kept);
    // The other one took it first.
    store_in(&home, &Edit::Take(draft.clone())).unwrap();
    assert!(
        store_in(&home, &Edit::Take(draft))
            .unwrap()
            .drafts
            .is_empty()
    );

    let file = home.join("desktop-shelf.json");
    for broken in ["{", "[]", ""] {
        std::fs::write(&file, broken).unwrap();
        assert!(store_in(&home, &Edit::Drop("bir".into())).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), broken);
    }
    std::fs::remove_dir_all(&home).unwrap();
}
