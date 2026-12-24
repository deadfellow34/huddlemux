use super::*;
use crate::apart::onward::{Do, Seen, TITLE};
use huddlemux_core::fork::Fork;
use std::fs;

const ASK: &str = "Kargo listesi neden yavaş?";

/// A chat with one question and its answer, and words for the next one in its box.
fn begun(p: &Project, connection: Connection) -> App {
    let mut a = app(p);
    let t = a.tab();
    t.chat.connection = connection;
    t.chat.id = Some("eski".into());
    t.title = "Kargo listesi".into();
    t.add_doc(Doc::new(true, ASK.into()));
    t.add_doc(Doc::new(false, "Her satır ayrı sorgu.".into()));
    t.draft = Content::with_text("Tek sorguda topla");
    a
}
/// The card as Git fills it. No program of an assistant is asked.
fn ask(a: &mut App, whole: bool) {
    let _ = a.update(Do::Ask(None).into());
    let t = a.current();
    let look = copy::look(&t.chat.cwd, &t.title).unwrap();
    let seen = Seen::sample(look, whole);
    let _ = a.update(Do::Looked(t.id, Box::new(seen)).into());
}
/// Presses the button, and brings the copy.
fn go(a: &mut App) {
    let task = a.update(Do::Go.into());
    assert!(a.current().makes() && !a.sheet());
    for msg in answers(task) {
        send(a, msg)
    }
}
fn read(dir: &Path, name: &str) -> Option<String> {
    fs::read_to_string(dir.join(name)).ok()
}

#[test]
fn a_chat_goes_on_in_a_copy_with_the_files_of_the_project() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    p.write("yeni/iç.txt", "yeni\n");
    let mut a = begun(&p, Connection::Claude);
    let old = a.current().id;
    let task = a.update(Do::Ask(None).into());
    assert!(a.sheet() && sees(&a, "Projeye bakılıyor…"));
    for msg in answers(task) {
        let _ = a.update(msg);
    }
    assert!(sees(&a, "kargo-listesi (main dalından)") && sees(&a, "proje-kargo-listesi"));
    assert!(sees(&a, "Commit edilmemiş 2 dosya da gelsin"));
    assert!(sees(
        &a,
        "Dosyalar kopyalanır, projede de olduğu gibi kalır."
    ));
    assert!(sees(&a, "Claude bu sohbeti başka bir klasörde açamıyor."));
    go(&mut a);
    let copy = p.base.join("proje-kargo-listesi");
    let t = a.current();
    assert!(t.id != old && same(&t.chat.cwd, &copy) && t.chat.id.is_none());
    assert_eq!(t.chat.connection, Connection::Claude);
    // What was in the box came along, and quotes go with it.
    assert_eq!(t.draft.text(), "Tek sorguda topla");
    let quotes = &t.carry.as_ref().expect("quotes").prefix;
    assert!(quotes.contains(ASK) && t.docs.len() == 2 && t.title == "Kargo listesi (2)");
    assert!(sees(&a, "önceki sohbetten 2 alıntı eklenecek"));
    assert!(a.is_copy(&a.current().chat.cwd) && a.toast.is_none());
    // The files are in both places, and the old chat is as it was.
    for dir in [&p.dir, &copy] {
        assert_eq!(read(dir, "a.txt").as_deref(), Some("değişti\n"));
        assert_eq!(read(dir, "yeni/iç.txt").as_deref(), Some("yeni\n"));
    }
    let t = a.tabs.iter().find(|t| t.id == old).unwrap();
    assert_eq!((t.docs.len(), &*t.title), (2, "Kargo listesi"));
    assert!(t.chat.cwd == p.dir && !t.makes() && t.draft.is_empty() && !t.busy);
}
#[test]
fn codex_takes_all_of_its_session_there() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = begun(&p, Connection::Codex);
    ask(&mut a, true);
    assert!(sees(&a, "Codex bu sohbetin tamamını kopyada da biliyor."));
    // Without the tick the files stay behind.
    let _ = a.update(Do::Bring(false).into());
    go(&mut a);
    let t = a.current();
    assert_eq!(t.chat.fork, Fork::new("ornek", None));
    assert!(t.carry.is_none() && t.docs.len() == 2 && t.chat.cwd != p.dir);
    assert!(sees(&a, "Asistan buraya kadarki konuşmayı biliyor."));
    let copy = &a.current().chat.cwd;
    assert_eq!(read(copy, "a.txt").as_deref(), Some("bir\niki\nüç\n"));
}
#[cfg(unix)]
#[test]
fn files_that_stay_behind_are_named() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    std::os::unix::fs::symlink("/etc/hosts", p.dir.join("dışarı")).unwrap();
    let mut a = begun(&p, Connection::Claude);
    ask(&mut a, false);
    assert!(sees(&a, "Commit edilmemiş 1 dosya da gelsin"));
    assert!(sees(&a, "Projede kalanlar: dışarı. Git’in yok saydıkları,"));
    go(&mut a);
    let there = a.current().chat.cwd.join("dışarı");
    assert!(there.symlink_metadata().is_err());
}
#[test]
fn a_copy_that_is_stopped_leaves_nothing() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = begun(&p, Connection::Claude);
    ask(&mut a, false);
    let task = a.update(Do::Go.into());
    // The words wait, and nothing is sent meanwhile.
    let _ = a.update(Msg::Send);
    assert!(!a.current().busy && sees(&a, "Projenin kopyası hazırlanıyor…"));
    let told = answers(task);
    let _ = a.update(Msg::Cancel);
    for msg in told {
        send(&mut a, msg)
    }
    assert!(!a.current().makes() && a.tabs.len() == 1);
    assert!(!p.base.join("proje-kargo-listesi").exists());
    assert_eq!(p.git(&["branch", "--format=%(refname:short)"]), "main");
    assert_eq!(a.current().draft.text(), "Tek sorguda topla");
    assert_eq!(p.read("a.txt"), "değişti\n");
}
#[test]
fn it_goes_on_behind_another_chat() {
    let p = Project::new();
    let mut a = begun(&p, Connection::Claude);
    ask(&mut a, false);
    let task = a.update(Do::Go.into());
    let _ = a.update(Msg::New(Connection::Codex));
    let front = a.current().id;
    a.tab().draft = Content::with_text("Başka iş");
    for msg in answers(task) {
        let _ = a.update(msg);
    }
    assert_eq!((a.current().id, a.tabs.len()), (front, 3));
    assert_eq!(a.current().draft.text(), "Başka iş");
    assert!(sees(&a, "“Kargo listesi (2)” kopyada sürüyor."));
    Window::new().click(&mut a, "Göster");
    assert_eq!(a.current().draft.text(), "Tek sorguda topla");
}
#[test]
fn the_card_says_how_much_the_assistant_will_know() {
    let p = Project::new();
    let mut a = begun(&p, Connection::Claude);
    ask(&mut a, false);
    assert!(sees(
        &a,
        "Kopyadaki ilk mesajına bu sohbetten 2 alıntı eklenir."
    ));
    let _ = a.update(Msg::Escape);
    a.tab()
        .add_doc(Doc::new(true, "password: a ile bağlan".into()));
    ask(&mut a, false);
    assert!(sees(
        &a,
        "2 alıntı eklenir. 1 mesaj parola, anahtar veya adres içerebilir, alınmaz."
    ));
    // The chat of the list is still being read when its card opens.
    let _ = a.update(Msg::Escape);
    a.tab().loading = true;
    let (id, look) = (a.current().id, copy::look(&p.dir, "iş").unwrap());
    let _ = a.update(Do::Ask(None).into());
    let _ = a.update(Do::Looked(id, Box::new(Seen::sample(look, false))).into());
    assert!(sees(&a, "bu sohbetten alıntılar eklenir."));
    a.tab().loading = false;
    let _ = a.update(Msg::Minute);
    assert!(sees(&a, "bu sohbetten 2 alıntı eklenir."));
    // Nothing is left to quote.
    let _ = a.update(Msg::Escape);
    let t = a.tab();
    t.docs.clear();
    t.heights.clear();
    t.add_doc(Doc::new(
        true,
        "https://ornek.invalid sorununu düzelt".into(),
    ));
    t.add_doc(Doc::new(false, "https://ornek.invalid düzeldi".into()));
    ask(&mut a, false);
    assert!(sees(
        &a,
        "Bu sohbetten alıntı da eklenemiyor, kopyada boş bir sohbet açılır. 2 mesaj parola"
    ));
    go(&mut a);
    assert!(a.current().carry.is_none() && a.current().docs.is_empty());
}
/// A chat whose last turn proposed a plan, or failed.
fn waits(p: &Project, plan: bool) -> (App, Receiver<Input>) {
    let mut a = begun(p, Connection::Claude);
    let (worker, asked) = Handle::idle();
    let t = a.tab();
    t.worker = Some(worker);
    t.turn = 1;
    t.begin_attempt("Nasıl olur?".into(), None);
    if plan {
        t.docs.last_mut().unwrap().propose("# Tek sorgu\n\n1. Yaz.");
    }
    let attempt = t.attempt().unwrap();
    attempt.finish(!plan, false, false);
    t.response = None;
    (a, asked)
}
#[test]
fn no_turn_begins_while_the_copy_is_made() {
    let p = Project::new();
    for plan in [true, false] {
        let name = if plan {
            "Planı uygula"
        } else {
            "Yeniden dene"
        };
        let (mut a, asked) = waits(&p, plan);
        let mut w = Window::new();
        w.texts(&a);
        assert!(w.clicked(&a, name).len() == 1, "{name}");
        ask(&mut a, false);
        let task = a.update(Do::Go.into());
        assert!(a.current().makes());
        let there = w.texts(&a).iter().any(|text| text == name);
        assert!(!there || w.clicked(&a, name).is_empty(), "{name}");
        let (id, turn, last) = {
            let t = a.current();
            (t.id, t.turn, t.docs.len() - 1)
        };
        let _ = a.update(Msg::Retry(id, turn));
        let _ = a.update(crate::story::proposal::Act::Go(last).into());
        let _ = a.dispatch(Command::Send("Merhaba".into()), None);
        assert!(!a.current().busy && asked.try_recv().is_err());
        for msg in answers(task) {
            send(&mut a, msg)
        }
        assert!(a.current().id != id && a.current().carry.is_some());
    }
}
#[test]
fn half_a_turn_does_not_go_into_the_copy() {
    let p = Project::new();
    let mut a = begun(&p, Connection::Claude);
    ask(&mut a, false);
    let task = a.update(Do::Go.into());
    a.tab().busy = true;
    for msg in answers(task) {
        send(&mut a, msg)
    }
    assert!(a.tabs.len() == 1 && !a.current().makes());
    assert_eq!(a.current().draft.text(), "Tek sorguda topla");
    assert!(sees(
        &a,
        "“Kargo listesi” kopyada sürdürülemedi. Yanıt sürüyor."
    ));
    assert!(!p.base.join("proje-kargo-listesi").exists());
}
#[test]
fn it_says_why_it_cannot_be_done() {
    let p = Project::new();
    let mut a = begun(&p, Connection::Claude);
    assert_eq!(a.no_onward(), None);
    for (change, why) in [
        ((|t| t.busy = true) as fn(&mut Tab), "Yanıt sürüyor"),
        (|t| t.loading = true, "Geçmiş yükleniyor"),
        (|t| t.chat.cwd = PathBuf::new(), "Önce klasör aç"),
        (
            |t| t.chat.connection = Connection::Anthropic,
            "Doğrudan API dosyalarda çalışmaz",
        ),
        (
            |t| t.ssh = Some(Default::default()),
            "Uzak bilgisayarda yapılamaz",
        ),
    ] {
        let mut a = begun(&p, Connection::Claude);
        change(a.tab());
        assert_eq!(a.no_onward(), Some(why));
    }
    let new = app(&p);
    assert_eq!(new.no_onward(), Some("Sohbet henüz boş"));
    // A turn that begins under the open card holds it back.
    ask(&mut a, false);
    a.tab().busy = true;
    let _ = a.update(Do::Go.into());
    assert!(!a.current().makes() && a.sheet());
    let _ = a.update(Msg::Escape);
    assert!(!a.sheet());
    // Git's own words, where it can make no copy.
    let bare = Project::bare();
    bare.git(&["-c", "init.defaultBranch=main", "init", "-q", "--template="]);
    let mut a = begun(&bare, Connection::Claude);
    send(&mut a, Do::Ask(None));
    assert!(sees(&a, "Bu projede henüz commit yok."));
}
fn texts_of_menu(a: &mut App, which: crate::sidebar::act::Which) -> Vec<String> {
    let popup = crate::app::Popup::Row(which.tab, which.row, 90);
    let _ = a.update(Msg::Popup(Some(popup)));
    let texts = Window::new().texts(a);
    a.close_popup();
    texts
}
#[test]
fn the_menus_and_the_palette_lead_there() {
    use crate::palette::{Level, Move};
    let p = Project::new();
    let mut a = begun(&p, Connection::Claude);
    send(&mut a, Msg::Minute);
    // Below the box, once the chat has begun.
    assert!(a.picks_place());
    let _ = a.update(Msg::Menu(Menu::Place));
    let rows = a.place_rows();
    let rows: Vec<_> = rows.iter().map(|r| (&*r.title, r.on)).collect();
    assert_eq!(rows, [(HERE, true), (TITLE, false)]);
    Window::new().click(&mut a, TITLE);
    assert!(a.sheet() && a.menu.is_none());
    let _ = a.update(Msg::Escape);
    let _ = a.update(Move::Open(Level::All, TITLE.into()).into());
    let _ = a.update(Move::Enter.into());
    assert!(a.sheet() && !a.palette_open());
    let _ = a.update(Msg::Escape);
    // One of the list is opened for it.
    a.library = library(vec![row(&p.dir, "Listedeki", 100)]);
    a.arrange();
    let which = crate::sidebar::act::Which {
        tab: None,
        row: Some(0),
    };
    assert!(a.goes_on(which));
    assert!(texts_of_menu(&mut a, which).contains(&TITLE.to_owned()));
    let _ = a.update(Do::Ask(Some(which)).into());
    assert!(a.current().title == "Listedeki" && a.sheet());
}
#[test]
fn a_new_chat_can_take_the_files_along_too() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = app(&p);
    send(&mut a, Msg::Menu(Menu::Place));
    let row = a.place_rows().remove(2);
    assert_eq!(
        (&*row.title, row.on),
        ("Commit edilmemiş 1 dosya da gelsin", false)
    );
    let _ = a.update(row.msg.clone());
    // The copy is chosen with it. Another place does not get the files.
    assert!(a.menu.is_some() && a.place_rows()[1].on && a.place_rows()[2].on);
    let _ = a.update(Act::Pick(Place::Main).into());
    assert!(!a.place_rows()[2].on);
    let _ = a.update(row.msg);
    // The same place once more changes nothing.
    let _ = a.update(a.place_rows()[1].msg.clone());
    let _ = a.update(Msg::Menu(Menu::Place));
    assert!(sees(&a, "Commit edilmemiş 1 dosya da gelir."));
    a.menu = None;
    // Another assistant gets them as well, and the next run too.
    let _ = a.update(Msg::Switch(Connection::Codex));
    let place = a.current().place;
    assert_eq!((a.tabs.len(), place), (1, Some(Place::Work)));
    assert_eq!(Place::read(Place::Work.word()), place);
    assert!(sees(&a, "Yeni kopyada, 1 dosyayla, main dalından"));
    let asked = stand_in(&mut a);
    send(&mut a, Msg::Send);
    let copy = asked.try_recv().expect("a message").chat.cwd;
    assert_eq!(read(&copy, "a.txt").as_deref(), Some("değişti\n"));
    assert_eq!(p.read("a.txt"), "değişti\n");
}
