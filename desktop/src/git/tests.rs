//! The page over real repositories. Each has a folder of its own, and settings
//! that keep those of the machine out.
use super::*;
use crate::{
    app::Popup,
    testing::{WINDOW, Window, run},
    worker::Request,
};
use huddlemux_core::{chat::Chat, connection::Connection};
use iced::{Size, keyboard::Modifiers, widget::text_editor::Content};
use std::{
    env, fs,
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};

mod again;
mod all;
mod amend;
mod away;
mod before;
mod below;
mod check;
#[cfg(unix)]
mod eye;
mod far;
mod finds;
mod join;
mod mine;
mod opinion;
mod past;
mod picker;
#[cfg(unix)]
mod pull;
mod room;
mod solve;
mod split;
mod there;
mod throw;
mod whole;
mod writer;

pub(crate) struct Project {
    pub(crate) base: PathBuf,
    pub(crate) dir: PathBuf,
}
impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}
impl Project {
    /// A folder without a repository.
    pub(crate) fn bare() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        // Git expands short Windows names and resolves symlinks in its worktree list.
        // Use the same path for the chat, without Windows' verbatim prefix.
        let temp = env::temp_dir().canonicalize().unwrap();
        #[cfg(windows)]
        let temp = PathBuf::from(huddlemux_core::editors::plain(temp.to_str().unwrap()));
        let base = temp.join(format!(
            "ortak sayfa ışığı-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&base);
        let dir = base.join("proje");
        fs::create_dir_all(&dir).unwrap();
        Self { base, dir }
    }
    /// Two files in a first commit.
    pub(crate) fn new() -> Self {
        let p = Self::bare();
        p.git(&["-c", "init.defaultBranch=main", "init", "-q", "--template="]);
        p.settings();
        p.write("a.txt", "bir\niki\nüç\n");
        p.write("alt/b.txt", "bir\niki\nüç\n");
        p.commit("ilk");
        p
    }
    fn settings(&self) {
        for (key, value) in [
            ("user.name", "Deneme"),
            ("user.email", "deneme@example.invalid"),
            ("commit.gpgSign", "false"),
            ("core.autocrlf", "false"),
            ("core.hooksPath", ".git/hooks"),
            ("core.fsmonitor", "false"),
            ("gc.auto", "0"),
        ] {
            self.git(&["config", key, value]);
        }
    }
    /// The same project with a remote, which has the first commit.
    pub(crate) fn shared() -> Self {
        let p = Self::new();
        let far = p.base.join("uzak.git");
        let far = far.to_str().unwrap();
        p.git(&["init", "-q", "--bare", "--template=", "-b", "main", far]);
        p.git(&["remote", "add", "origin", far]);
        p.git(&["push", "-q", "-u", "origin", "main"]);
        p
    }
    pub(crate) fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(&self.dir)
            .output()
            .unwrap();
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim_end().to_owned();
        assert!(out.status.success(), "git {args:?}\n{}", text(&out.stderr));
        text(&out.stdout)
    }
    pub(crate) fn write(&self, name: &str, text: &str) {
        let path = self.dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap()
    }
    pub(crate) fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join(name)).unwrap()
    }
    pub(crate) fn commit(&self, words: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", words]);
    }
    #[cfg(unix)]
    fn hook(&self, name: &str, script: &str) {
        use std::os::unix::fs::PermissionsExt;
        let path = self.dir.join(".git/hooks").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap()
    }
    /// An app with a chat in this folder. The list is folded away, so the page
    /// has room for a file beside its own list.
    pub(crate) fn app(&self) -> App {
        let (mut a, _) = App::new();
        let _ = a.update(Msg::Size(WINDOW));
        a.left = false;
        a.tab().chat.cwd = self.dir.clone();
        a
    }
}

/// Sends a message and does the work it asks for, with all that follows.
fn send(a: &mut App, msg: impl Into<Msg>) {
    let task = a.update(msg.into());
    let own = |msg: &Msg| matches!(msg, Msg::Repo(_) | Msg::Worked(..) | Msg::Ssh(_));
    run(a, task, own)
}
fn open(a: &mut App) {
    send(a, Msg::Page(Page::Git))
}

#[cfg(unix)]
#[test]
fn a_typed_undo_does_not_target_the_name_without_a_final_space() {
    let p = Project::new();
    p.write("a.txt ", "original\n");
    p.commit("neighbour");
    p.write("a.txt ", "target\n");
    p.write("a.txt", "nearby\n");
    let mut a = p.app();
    a.tab().draft = Content::with_text("/undo -h 1 a.txt ");
    send(&mut a, Msg::Send);
    let key = a.current().approval.as_ref().expect("approval").0;
    let id = a.current().id;
    send(&mut a, Msg::Decide(id, key, true));
    assert_eq!(p.read("a.txt"), "nearby\n");
    assert_eq!(p.read("a.txt "), "original\n");
}
fn repo(a: &App) -> &Repo {
    a.repo().expect("a folder that was looked at")
}
fn paths(a: &App) -> Vec<&str> {
    let changes = repo(a).changes().iter();
    changes.map(|c| c.path.as_str()).collect()
}
fn last(a: &App) -> (&str, bool) {
    let last = repo(a).last.as_ref().expect("a run that has ended");
    (&last.words, last.failed)
}
/// Leave room for the long labels even with a wider system font.
fn full_labels(mut a: App) -> App {
    let _ = a.update(Msg::Size(Size::new(1280., 720.)));
    a.left = false;
    a
}
fn sees(a: &App, words: &str) -> bool {
    let texts = Window::of(Size::new(a.width, a.height)).texts(a);
    texts.iter().any(|t| t.contains(words))
}
/// Presses a button with these words and does what it asks for.
fn click(a: &mut App, words: &str) {
    for msg in Window::of(Size::new(a.width, a.height)).clicked(a, words) {
        send(a, msg)
    }
}
/// What the keyboard can do on the page.
fn deeds(a: &App) -> Vec<Call> {
    let calls = |msg| match msg {
        Msg::Repo(call) => Some(call),
        _ => None,
    };
    let stops = Window::new().stops(a);
    stops.into_iter().filter_map(calls).collect()
}
fn say(a: &mut App, words: &str) {
    let dir = a.git_folder().unwrap();
    a.repos.get_mut(&dir).unwrap().message = Content::with_text(words)
}

#[test]
fn what_is_ticked_becomes_a_commit_and_the_rest_stays() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    p.write("alt/b.txt", "bu kalsın\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Tick("alt/b.txt".into()));
    // Without a message nothing happens.
    send(&mut a, Call::Save);
    assert!(repo(&a).run.is_none() && repo(&a).last.is_none());
    say(&mut a, "Yazıyı düzelt\n\nAyrıntısı burada.");
    send(&mut a, Call::Save);
    assert_eq!(
        p.git(&["log", "-1", "--format=%s|%b"]),
        "Yazıyı düzelt|Ayrıntısı burada."
    );
    assert_eq!(p.git(&["show", "--format=", "--name-only"]), "a.txt");
    assert_eq!(paths(&a), ["alt/b.txt"]);
    assert!(!last(&a).1, "{}", last(&a).0);
    assert!(sees(&a, last(&a).0));
    assert!(repo(&a).message.text().trim().is_empty());
    // The one that was left out stays left out.
    assert_eq!(repo(&a).chosen().count(), 0);
    // With nothing left the page shows what was just made.
    send(&mut a, Call::TickAll);
    say(&mut a, "Kalanı ekle");
    send(&mut a, Call::Save);
    assert!(paths(&a).is_empty());
    assert!(matches!(repo(&a).side, Side::Commit(_)));
    assert!(sees(&a, "Kalanı ekle") && sees(&a, "bu kalsın"));
    p.write("a.txt", "yine değişti\n");
    send(&mut a, Call::Look);
    assert_eq!(repo(&a).side, Side::File("a.txt".into()));
}

#[test]
fn what_is_typed_while_a_commit_runs_is_for_the_next_one() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    say(&mut a, "Düzelt");
    let task = a.update(Call::Save.into());
    say(&mut a, "Sonraki iş");
    let own = |msg: &Msg| matches!(msg, Msg::Repo(_));
    run(&mut a, task, own);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "Düzelt");
    assert_eq!(repo(&a).message.text().trim(), "Sonraki iş");
}

#[test]
fn a_closed_answer_gives_way_to_what_was_open_before() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    p.write("alt/b.txt", "bu da\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Open("alt/b.txt".into()));
    send(&mut a, Call::Check);
    send(&mut a, Call::Close);
    assert_eq!(repo(&a).side, Side::File("alt/b.txt".into()));
    assert!(sees(&a, "bu da"));
    // It is not in the list any more.
    send(&mut a, Call::Check);
    p.write("alt/b.txt", "bir\niki\nüç\n");
    send(&mut a, Call::Look);
    assert_eq!(repo(&a).side, Side::Check);
    send(&mut a, Call::Close);
    assert_eq!(repo(&a).side, Side::File("a.txt".into()));
    // A narrow page goes back to its list.
    let _ = a.update(Msg::Size(Size::new(600., 600.)));
    send(&mut a, Call::Check);
    send(&mut a, Call::Close);
    assert_eq!(repo(&a).side, Side::Nothing);
}

#[test]
fn a_new_branch_takes_the_commit() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    say(&mut a, "Düzelt");
    let _ = a.update(Msg::Popup(Some(Popup::Commit)));
    assert!(sees(&a, "Uzak depo bağlı değil."));
    click(&mut a, "Yeni dal…");
    assert!(a.popup.is_none() && sees(&a, "Yeni dalın adını yaz"));
    let _ = a.update(Call::Name("yeni iş".into()).into());
    assert!(sees(&a, "yeni-iş dalını aç ve commit et"));
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["branch", "--show-current"]), "yeni-iş");
    assert_eq!(p.git(&["log", "-1", "--format=%s", "yeni-iş"]), "Düzelt");
    assert_eq!(p.git(&["log", "-1", "--format=%s", "main"]), "ilk");
    assert!(repo(&a).branch.is_none());
}

#[cfg(unix)]
#[test]
fn a_hook_that_refuses_is_read_and_handed_over() {
    let p = Project::new();
    p.hook("pre-commit", "echo 'biçim bozuk: a.txt'\nexit 1");
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    say(&mut a, "Düzelt");
    send(&mut a, Call::Save);
    assert!(last(&a).1);
    assert_eq!(repo(&a).side, Side::Output);
    assert!(sees(&a, "biçim bozuk: a.txt") && sees(&a, "Codex’e bırak"));
    // What was written is still there for the next try.
    assert_eq!(repo(&a).message.text().trim(), "Düzelt");
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "ilk");
    let _ = a.update(Call::Hand.into());
    assert!(a.page == Page::Chat);
    let draft = a.current().draft.text();
    assert!(draft.starts_with("Commit oluşturulamadı."), "{draft}");
    assert!(draft.contains("biçim bozuk: a.txt"), "{draft}");
}

#[test]
fn a_push_goes_only_after_a_yes() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    p.commit("Kargo takibini ekle");
    let far = |p: &Project| p.git(&["log", "-1", "--format=%s", "origin/main"]);
    let mut a = p.app();
    open(&mut a);
    assert!(sees(&a, "1 commit gönderilmedi."));
    // The files are all committed, so the page shows the last commit.
    assert!(sees(&a, "Gönderilmedi"));
    send(&mut a, Call::Send);
    assert!(a.git_asks() && far(&p) == "ilk");
    assert!(sees(&a, "1 commit gönderilsin mi?") && sees(&a, "Kargo takibini ekle"));
    assert!(sees(&a, "varsayılan dalı"));
    // Escape is a no.
    let _ = a.update(Msg::Escape);
    assert!(!a.git_asks() && a.page == Page::Git && far(&p) == "ilk");
    send(&mut a, Call::Send);
    send(&mut a, Call::Answer(true));
    assert_eq!(far(&p), "Kargo takibini ekle");
    assert!(!last(&a).1, "{}", last(&a).0);
    assert_eq!(repo(&a).status.as_ref().unwrap().ahead, 0);
    assert!(matches!(repo(&a).side, Side::Commit(_)) && !sees(&a, "Gönderilmedi"));
}

#[test]
fn a_commit_can_go_on_to_the_question_about_sending_it() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    let mut a = full_labels(p.app());
    open(&mut a);
    say(&mut a, "Düzelt");
    let _ = a.update(Msg::Popup(Some(Popup::Commit)));
    click(&mut a, "Commit’ten sonra gönder");
    assert_eq!(a.popup, Some(Popup::Commit), "a tick keeps the menu open");
    let _ = a.update(Msg::Escape);
    assert!(a.page == Page::Git && a.popup.is_none());
    click(&mut a, "main dalına commit et ve gönder");
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "Düzelt");
    assert!(a.git_asks());
    assert_eq!(p.git(&["log", "-1", "--format=%s", "origin/main"]), "ilk");
}

#[test]
fn a_remote_repository_is_tied_by_its_address() {
    let p = Project::new();
    let far = p.base.join("uzak.git");
    let far = far.to_str().unwrap();
    p.git(&["init", "-q", "--bare", "--template=", "-b", "main", far]);
    // Two addresses on the web that lead into this folder. One leads nowhere.
    let gone = p.base.join("yok.git");
    for (place, name) in [(far, "magaza"), (gone.to_str().unwrap(), "yok")] {
        let key = format!("url.{place}.insteadOf");
        p.git(&["config", &key, &format!("https://ornek.test/{name}")]);
    }
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    assert!(sees(&a, "commit’ler yalnızca burada"));
    // There is nothing to fetch from or to send to yet.
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    assert!(sees(&a, "Uzak depo bağla…") && !sees(&a, "Yenilikleri al"));
    let _ = a.update(Msg::Popup(None));
    for call in [Call::Fetch, Call::Pull, Call::Send, Call::Bind] {
        send(&mut a, call);
        assert!(a.git_asks() && sees(&a, "Deponun adresi"));
        let _ = a.update(Msg::Escape);
        assert!(!a.git_asks() && a.page == Page::Git);
    }
    let typed = |a: &mut App, words: &str| {
        let _ = a.update(Call::Address(words.into()).into());
        click(a, "Bağla");
    };
    click(&mut a, "Uzak depo bağla…");
    typed(&mut a, "ext::sh -c id");
    assert!(a.git_asks() && sees(&a, "Adres https:// ya da ssh:// ile başlamalı"));
    typed(&mut a, "https://ornek.test/yok");
    assert!(!a.git_asks() && last(&a).0.contains("bulunamadı"));
    assert_eq!(p.git(&["remote"]), "");
    // The address waits for another try.
    click(&mut a, "Adresi düzelt");
    assert_eq!(repo(&a).tie.typed, "https://ornek.test/yok");
    typed(&mut a, "https://ornek.test/magaza");
    assert!(repo(&a).last.is_none() && repo(&a).tie.typed.is_empty());
    assert!(sees(&a, "1 commit yalnızca burada."));
    assert!(sees(&a, "Uzak depo bağlandı."));
    assert_eq!(p.git(&["--git-dir", far, "for-each-ref"]), "");
    send(&mut a, Call::Bind);
    assert!(!a.git_asks(), "there is one already");
    send(&mut a, Call::Send);
    assert!(a.git_asks() && sees(&a, "1 commit gönderilsin mi?"));
}

#[test]
fn a_refused_push_leads_to_the_pull() {
    let p = Project::shared();
    let other = p.base.join("başka");
    let far = p.base.join("uzak.git");
    p.git(&[
        "clone",
        "-q",
        far.to_str().unwrap(),
        other.to_str().unwrap(),
    ]);
    let there = |args: &[&str]| {
        let other = other.to_str().unwrap();
        p.git(
            &[
                &[
                    "-C",
                    other,
                    "-c",
                    "user.name=B",
                    "-c",
                    "user.email=b@example.invalid",
                ],
                args,
            ]
            .concat(),
        )
    };
    fs::write(other.join("c.txt"), "uzaktan\n").unwrap();
    there(&["add", "-A"]);
    there(&["commit", "-q", "--no-gpg-sign", "-m", "Uzaktaki iş"]);
    there(&["push", "-q"]);
    let mut a = p.app();
    open(&mut a);
    // The remote was not asked since.
    assert!(sees(&a, "Gönderilecek commit yok."));
    send(&mut a, Call::Fetch);
    assert!(!last(&a).1);
    assert_eq!(repo(&a).status.as_ref().unwrap().behind, 1);
    send(&mut a, Call::Pull);
    assert!(!last(&a).1, "{}", last(&a).0);
    assert_eq!(p.read("c.txt"), "uzaktan\n");

    fs::write(other.join("c.txt"), "yine\n").unwrap();
    there(&["commit", "-q", "--no-gpg-sign", "-am", "Bir iş daha"]);
    there(&["push", "-q"]);
    p.write("a.txt", "değişti\n");
    p.commit("Buradaki iş");
    send(&mut a, Call::Look);
    send(&mut a, Call::Send);
    send(&mut a, Call::Answer(true));
    assert_eq!(last(&a), (huddlemux_core::git::write::BEHIND, true));
    assert!(sees(&a, "Al"));
}

#[test]
fn files_do_not_change_under_an_assistant() {
    let p = Project::shared();
    let mut a = p.app();
    open(&mut a);
    // One that works in a terminal counts as well.
    let log = crate::elsewhere::tests::Terminal::new();
    log.work(a.tab());
    send(&mut a, Call::Pull);
    assert_eq!(last(&a), (BUSY, true));
    a.tab().leave_terminal();
    send(&mut a, Call::Dismiss);
    a.tab().busy = true;
    send(&mut a, Call::Pull);
    assert_eq!(last(&a), (BUSY, true));
    assert!(repo(&a).run.is_none());
    p.git(&["branch", "iş"]);
    send(&mut a, Call::Switch("iş".into(), false));
    assert_eq!(p.git(&["branch", "--show-current"]), "main");
    // Asking the remote changes no file.
    send(&mut a, Call::Fetch);
    assert!(!last(&a).1);
}

#[test]
fn a_folder_without_a_repository_gets_one() {
    let p = Project::bare();
    p.write("a.txt", "bir\n");
    let mut a = p.app();
    open(&mut a);
    assert!(repo(&a).status.is_none());
    assert!(sees(&a, "Bu klasörde Git deposu yok.") && sees(&a, "Depo başlat"));
    send(&mut a, Call::Start);
    assert!(p.dir.join(".git").exists());
    assert_eq!(paths(&a), ["a.txt"]);
    // Without a folder there is nothing to look at.
    a.tab().chat.cwd = PathBuf::new();
    open(&mut a);
    assert!(sees(&a, "Önce bir proje klasörü aç."));
}

#[test]
fn a_branch_is_chosen_and_opened_from_the_palette() {
    let p = Project::new();
    p.git(&["branch", "eski-iş"]);
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Branches);
    let titles =
        |a: &App| -> Vec<String> { a.palette.items.iter().map(|i| i.title.clone()).collect() };
    assert_eq!(titles(&a).len(), 2, "{:?}", titles(&a));
    assert!(titles(&a).contains(&"eski-iş".to_owned()));
    let _ = a.update(Move::Typed("yeni iş".into()).into());
    assert_eq!(titles(&a).last().unwrap(), "“yeni-iş” adında yeni dal aç");
    send(&mut a, Call::Switch("yeni-iş".into(), true));
    assert!(a.popup.is_none());
    assert_eq!(p.git(&["branch", "--show-current"]), "yeni-iş");
    send(&mut a, Call::Switch("eski-iş".into(), false));
    assert_eq!(p.git(&["branch", "--show-current"]), "eski-iş");
    // A name that is there already is only offered to switch to.
    send(&mut a, Call::Branches);
    let _ = a.update(Move::Typed("yeni-iş".into()).into());
    assert!(titles(&a).iter().all(|t| !t.contains("yeni dal aç")));
}

#[test]
fn a_block_is_taken_back_after_a_yes_and_put_in_again() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = p.app();
    open(&mut a);
    send(&mut a, Call::Undo(0));
    let decide = |a: &mut App, yes| {
        let t = a.current();
        let (id, key) = (t.id, t.approval.as_ref().expect("a question").0);
        send(a, Msg::Decide(id, key, yes))
    };
    decide(&mut a, false);
    assert!(p.read("a.txt").contains("buçuk"));
    send(&mut a, Call::Undo(0));
    decide(&mut a, true);
    assert_eq!(p.read("a.txt"), "bir\niki\nüç\n");
    assert_eq!(last(&a), ("Geri alındı.", false));
    assert!(sees(&a, "Yeniden uygula") && paths(&a).is_empty());
    send(&mut a, Msg::Work("/redo".into()));
    decide(&mut a, true);
    assert_eq!(p.read("a.txt"), "bir\niki buçuk\nüç\n");
    assert!(!repo(&a).last.as_ref().unwrap().redo);
}

#[test]
fn typed_commands_answer_on_the_page_of_their_chat() {
    let p = Project::new();
    p.write("a.txt", "bir\niki buçuk\nüç\n");
    let mut a = p.app();
    let _ = a.update(Msg::Size(Size::new(900., 600.)));
    send(&mut a, Msg::Work("/diff a.txt".into()));
    let id = a.current().id;
    assert!(a.page == Page::Git && repo(&a).side == Side::Report(id));
    assert!(sees(&a, "iki buçuk"));
    // The words reach the message, with the place they are at.
    let _ = a.update(Call::Quote(0).into());
    let draft = a.current().draft.text();
    assert!(
        draft.starts_with("`a.txt:2`\n```diff\n bir\n-iki\n+iki buçuk"),
        "{draft}"
    );
    // Another chat of the same folder does not see the answer.
    let chat = Chat::at(Connection::Claude, p.dir.clone(), None).unwrap();
    a.tabs.push(crate::app::Tab::new(77, chat, "Diğer".into()));
    a.active = 1;
    a.page = Page::Git;
    assert!(!sees(&a, "iki buçuk"));
    // In a narrow page it has the list, not an empty side without a way back.
    let _ = a.update(Msg::Size(Size::new(600., 600.)));
    assert!(sees(&a, "Önce bir mesaj yaz"));
    let _ = a.update(Msg::Size(WINDOW));
    // A failure is told on the page.
    send(&mut a, Msg::Work("/git --all yok.txt".into()));
    send(&mut a, Msg::Work("/git log".into()));
    assert!(repo(&a).pane == Pane::Past && sees(&a, "ilk"));
}

#[test]
fn a_folder_in_which_nobody_worked_is_left_alone() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    send(&mut a, Msg::Window(true));
    assert!(a.repos.is_empty());
    // The names of its branches do not run anything, and are no work either.
    send(&mut a, Move::Open(Level::Branches, String::new()));
    assert_eq!(a.palette.items.len(), 1);
    send(&mut a, Msg::Window(true));
    assert!(a.repos.is_empty());
    let _ = a.update(Msg::Popup(None));
    let id = a.current().id;
    let task = a.git_after(id);
    run(&mut a, task, |msg| matches!(msg, Msg::Repo(_)));
    assert_eq!(paths(&a), ["a.txt"]);
    // The bar over the chat tells how many files changed.
    a.page = Page::Chat;
    assert!(Window::new().texts(&a).contains(&"1".to_owned()));
}

#[test]
fn escape_answers_nothing_that_is_out_of_view() {
    let p = Project::new();
    let mut a = p.app();
    open(&mut a);
    let id = a.current().id;
    let ask = Request::new(id, 0, 1, "Bash".into(), r#"{"command":"ls"}"#.into());
    a.tab().pending.push(ask);
    a.tab().busy = true;
    assert!(sees(&a, "Bu sohbet izin bekliyor"));
    let _ = a.update(Msg::Escape);
    assert!(a.page == Page::Chat && a.current().pending.len() == 1);
}

#[test]
fn a_menu_closes_with_what_was_chosen_from_it() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    let _ = a.update(Msg::Popup(Some(Popup::Review)));
    assert!(sees(&a, "Yerel denetim") && sees(&a, "Yalnızca a.txt incelensin"));
    let _ = a.update(Call::Narrow.into());
    assert_eq!(a.popup, Some(Popup::Review), "a switch keeps the menu open");
    send(&mut a, Call::Check);
    assert!(a.popup.is_none());
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    assert!(sees(&a, "Uzaktaki yenilikleri denetle"));
}

#[test]
fn a_second_opinion_looks_at_what_was_chosen() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    let asks = |a: &App| {
        let mut w = Window::new();
        match &w.clicked(a, "Codex incelesin…")[..] {
            [Msg::Work(line)] => line.clone(),
            other => panic!("{other:?}"),
        }
    };
    let _ = a.update(Msg::Popup(Some(Popup::Review)));
    assert_eq!(asks(&a), "/review codex --all");
    click(&mut a, "Test kapsamı");
    assert_eq!(a.popup, Some(Popup::Review), "the menu stays open");
    assert_eq!(asks(&a), "/review codex --focus=tests --all");
    let task = a.update(Msg::Work(asks(&a)));
    run(&mut a, task, |msg| matches!(msg, Msg::Worked(..)));
    assert!(sees(&a, "Bakacağı konu: Test kapsamı"));
}
/// The other computer does the review, so it has to be told what about.
#[test]
fn another_computer_looks_at_what_was_chosen() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let line = "/review codex --focus=tests --all";
    let mut a = p.app();
    a.far("Ofis", p.dir.clone());
    open(&mut a);
    let _ = a.update(Msg::Popup(Some(Popup::Review)));
    click(&mut a, "Test kapsamı");
    let told = Window::new().clicked(&a, "Codex incelesin…");
    assert!(matches!(&told[..], [Msg::Work(told)] if told == line));
    send(&mut a, Msg::Work(line.into()));
    let detail = |a: &App| a.current().approval.as_ref().map(|(_, p)| p.detail.clone());
    assert!(detail(&a).unwrap().contains(r#""focus":"Test kapsamı""#));
    // An Ortak from before is not asked, and never reviews without the choice.
    let mut a = p.app();
    a.far_from("Ofis", p.dir.clone(), true);
    open(&mut a);
    let _ = a.update(Msg::Popup(Some(Popup::Review)));
    assert!(!sees(&a, "Test kapsamı"));
    send(&mut a, Msg::Work(line.into()));
    assert!(detail(&a).is_none() && !a.current().ssh.as_ref().unwrap().working);
    assert!(a.current().git_error.contains("konu seçimini bilmiyor"));
}

#[test]
fn the_keyboard_commits() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    say(&mut a, "Düzelt");
    let mut w = Window::new();
    let mut op = iced::advanced::widget::operation::focusable::focus::<()>(
        iced::advanced::widget::Id::new("git-message"),
    );
    w.operate(&a, &mut op);
    let command = if cfg!(target_os = "macos") {
        Modifiers::LOGO
    } else {
        Modifiers::CTRL
    };
    let enter = iced::keyboard::key::Named::Enter;
    let told = w.key(&a, enter, command);
    assert!(matches!(told[..], [Msg::Repo(Call::Save)]), "{told:?}");
}

#[cfg(unix)]
#[test]
fn leaving_the_app_stops_a_hook_that_still_runs() {
    let p = Project::new();
    p.hook("pre-commit", "sleep 60");
    p.write("a.txt", "değişti\n");
    let mut a = p.app();
    open(&mut a);
    say(&mut a, "Düzelt");
    // The thread starts with the message, the task only listens to it.
    let _task = a.update(Call::Save.into());
    assert!(a.git_ticks());
    std::thread::sleep(Duration::from_millis(400));
    let start = std::time::Instant::now();
    for over in a.stop_git() {
        let ended = over.recv_timeout(Duration::from_secs(7));
        assert_eq!(ended, Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
    }
    assert!(start.elapsed() < Duration::from_secs(7));
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "ilk");
}

#[test]
fn a_list_that_becomes_shorter_stays_in_view() {
    let p = Project::new();
    for n in 0..90 {
        p.write(&format!("dosya{n:02}.txt"), "bir\n")
    }
    let mut a = p.app();
    open(&mut a);
    let mut w = Window::new();
    let row = |a: &App, w: &mut Window, name: &str| w.texts(a).iter().any(|t| t == name);
    send(&mut a, Call::Open("dosya00.txt".into()));
    assert!(row(&a, &mut w, "dosya05.txt") && !row(&a, &mut w, "dosya89.txt"));
    let _ = a.update(Call::Scrolled(90. * list::ROW, 400.).into());
    assert!(row(&a, &mut w, "dosya89.txt") && !row(&a, &mut w, "dosya05.txt"));
    for n in 3..90 {
        fs::remove_file(p.dir.join(format!("dosya{n:02}.txt"))).unwrap()
    }
    send(&mut a, Call::Look);
    assert!(row(&a, &mut w, "dosya02.txt"));
    // The other list starts at its top.
    let _ = a.update(Call::Scrolled(300., 400.).into());
    send(&mut a, Call::Pane(Pane::Past));
    assert_eq!(repo(&a).offset, 0.);
}

#[test]
fn what_git_printed_stays_while_it_is_read() {
    let p = Project::new();
    let mut a = p.app();
    open(&mut a);
    let dir = a.folder().unwrap();
    let old = |a: &mut App| {
        let repo = a.repos.get_mut(&dir).unwrap();
        repo.say(What::Fetch, Ok(Done::new("Bitti.", "satır\n")));
        let last = repo.last.as_mut().unwrap();
        last.at -= Duration::from_secs(60)
    };
    old(&mut a);
    let _ = a.update(Call::Output.into());
    let _ = a.update(Call::Time.into());
    assert!(sees(&a, "satır"));
    let _ = a.update(Call::Close.into());
    let _ = a.update(Call::Time.into());
    assert!(repo(&a).last.is_none());
}

#[test]
fn a_late_address_does_not_stick_to_another_result() {
    let p = Project::new();
    let mut a = p.app();
    open(&mut a);
    let dir = a.folder().unwrap();
    let page = || Some("https://example.org/karşılaştır".to_owned());
    let told = |a: &mut App, what| {
        let done = Done::new("Bitti.", "");
        a.repos.get_mut(&dir).unwrap().say(what, Ok(done));
        let _ = a.update(Call::Page(dir.clone(), page()).into());
        repo(a).last.as_ref().unwrap().page.clone()
    };
    assert_eq!(told(&mut a, What::Push), page());
    assert_eq!(told(&mut a, What::Commit), None);
}

#[test]
fn the_page_fits_into_every_window() {
    let p = Project::shared();
    p.write("a.txt", &"uzun satır ".repeat(80));
    p.write(
        "çok/derin/bir/klasörün/içindeki/uzun adlı dosya.txt",
        "bir\n",
    );
    let mut a = p.app();
    open(&mut a);
    for width in [360., 608., 760., 900., 1366.] {
        for height in [360., 768.] {
            let size = Size::new(width, height);
            let _ = a.update(Msg::Size(size));
            for side in [
                Side::Nothing,
                Side::File("a.txt".into()),
                Side::Check,
                Side::Output,
            ] {
                let dir = a.folder().unwrap();
                a.repos.get_mut(&dir).unwrap().turn(side);
                assert!(!Window::of(size).texts(&a).is_empty());
            }
        }
    }
    let mut a = far::far(&p);
    send(&mut a, Msg::Work("/diff -- a.txt".into()));
    for width in [360., 760., 1366.] {
        let size = Size::new(width, 520.);
        let _ = a.update(Msg::Size(size));
        let texts = Window::of(size).texts(&a);
        assert!(texts.iter().any(|t| t.contains("uzun satır")))
    }
}
