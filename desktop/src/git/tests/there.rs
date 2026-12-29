//! What the page does in a project on another computer. A folder of this one stands in for it,
//! and its host does the same work as over SSH.
use super::*;
use huddlemux_core::remote::bridge::errands::FEATURE;

pub(super) fn say(a: &mut App, words: &str) {
    a.tab().far.message = Content::with_text(words)
}
/// The host is one from before: it reads, opens branches and commits whole files.
pub(super) fn knows_less(a: &mut App) {
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.retain(|f| f != FEATURE)
}
fn page(a: &App) -> &Repo {
    &a.current().far
}
fn ended(a: &App) -> (&str, bool) {
    let last = page(a).last.as_ref().expect("a run that has ended");
    (&last.words, last.failed)
}
/// Another clone sends a commit to the same remote.
fn news(p: &Project, name: &str, text: &str) {
    let other = p.base.join(format!("başka-{name}"));
    let other = other.to_str().unwrap();
    p.git(&[
        "clone",
        "-q",
        p.base.join("uzak.git").to_str().unwrap(),
        other,
    ]);
    fs::write(PathBuf::from(other).join(name), text).unwrap();
    for args in [
        &["add", "-A"][..],
        &[
            "-c",
            "user.name=Başka",
            "-c",
            "user.email=b@example.invalid",
            "commit",
            "-q",
            "-m",
            "Başkasının işi",
        ],
        &["push", "-q", "origin", "HEAD:main"],
    ] {
        p.git(&[&["-C", other], args].concat());
    }
}

#[test]
fn commits_go_out_from_there_only_after_a_yes() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    p.commit("Kargo takibini ekle");
    let sent = |p: &Project| p.git(&["log", "-1", "--format=%s", "origin/main"]);
    let mut a = super::far::far(&p);
    assert!(sees(&a, "1 commit gönderilmedi.") && sees(&a, "Gönder"));
    send(&mut a, Call::Send);
    assert!(
        a.git_asks() && sent(&p) == "ilk",
        "{:?}",
        page(&a).last.as_ref().map(|l| &l.words)
    );
    for words in [
        "1 commit gönderilsin mi?",
        "Kargo takibini ekle",
        "varsayılan dalı",
    ] {
        assert!(sees(&a, words), "{words}");
    }
    let _ = a.update(Msg::Escape);
    assert!(!a.git_asks() && a.page == Page::Git && sent(&p) == "ilk");
    send(&mut a, Call::Send);
    send(&mut a, Call::Answer(true));
    assert_eq!(sent(&p), "Kargo takibini ekle");
    assert!(!ended(&a).1, "{}", ended(&a).0);
    send(&mut a, Call::Dismiss);
    assert!(sees(&a, "Gönderilecek commit yok."));
    // The list knows that it was sent.
    assert!(!page(&a).past[0].unsent);
}

#[test]
fn news_from_the_remote_come_in_there() {
    let p = Project::shared();
    news(&p, "yeni.txt", "taze\n");
    let mut a = super::far::far(&p);
    click(&mut a, "Denetle");
    assert!(page(&a).asked.is_some() && !ended(&a).1);
    send(&mut a, Call::Dismiss);
    assert!(sees(&a, "Uzakta 1 yeni commit var."));
    click(&mut a, "Al");
    assert_eq!(p.read("yeni.txt"), "taze\n");
    assert!(!ended(&a).1, "{}", ended(&a).0);
    // Nothing is mixed without a question: branches that went apart are not pulled.
    news(&p, "öbür.txt", "x\n");
    p.write("a.txt", "burada\n");
    p.commit("Buranın işi");
    send(&mut a, Call::Pull);
    assert!(ended(&a).1 && sees(&a, "Birleştir…"), "{}", ended(&a).0);
    assert!(!p.dir.join("öbür.txt").exists());
    click(&mut a, "Birleştir…");
    assert!(a.git_asks() && sees(&a, "1 commit bu dala alınsın mı?"));
    send(&mut a, Call::Answer(true));
    assert_eq!(p.read("öbür.txt"), "x\n");
}

#[test]
fn what_is_ticked_becomes_a_commit_there() {
    let p = Project::shared();
    let lines = |first: &str, last: &str| {
        let middle: String = (0..20).map(|n| format!("satır {n}\n")).collect();
        format!("{first}\n{middle}{last}\n")
    };
    p.write("a.txt", &lines("baş", "son"));
    p.commit("uzun");
    p.write("a.txt", &lines("BAŞ", "SON"));
    p.write("alt/b.txt", "bu kalsın\n");
    let mut a = super::far::far(&p);
    assert!(sees(&a, "Önce bir mesaj yaz") && sees(&a, "2 dosya seçili"));
    send(&mut a, Call::Tick("alt/b.txt".into()));
    // Only the first block of the other file goes in.
    send(&mut a, Call::Open("a.txt".into()));
    send(&mut a, Call::TickBlock(1));
    assert!(sees(&a, "1/2 blok"));
    say(&mut a, "Başlığı düzelt");
    send(&mut a, Call::Onward);
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "Başlığı düzelt");
    let patch = p.git(&["show", "--format=", "HEAD"]);
    assert!(patch.contains("+BAŞ") && !patch.contains("+SON") && !patch.contains("b.txt"));
    assert!(page(&a).message.text().trim().is_empty());
    // Sending asks first, as always.
    assert!(a.git_asks());
    send(&mut a, Call::Answer(false));
    assert_ne!(
        p.git(&["log", "-1", "--format=%s", "origin/main"]),
        "Başlığı düzelt"
    );
    // What was left out stays left out, and the last commit can get other words.
    assert_eq!(page(&a).chosen().count(), 0);
    send(&mut a, Call::Amend);
    assert_eq!(page(&a).message.text().trim(), "Başlığı düzelt");
    say(&mut a, "Başlığı büyüt");
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "Başlığı büyüt");
    // A new branch takes the next one.
    send(&mut a, Call::Aside(true));
    let _ = a.update(Call::Name("yeni iş".into()).into());
    send(&mut a, Call::TickAll);
    say(&mut a, "Kalan");
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["branch", "--show-current"]), "yeni-iş");
}

#[cfg(unix)]
#[test]
fn a_hook_over_there_that_refuses_is_read_and_handed_over() {
    let p = Project::new();
    p.hook("pre-commit", "echo 'biçim bozuk: a.txt'\nexit 1");
    p.write("a.txt", "değişti\n");
    let mut a = super::far::far(&p);
    say(&mut a, "Düzelt");
    send(&mut a, Call::Save);
    assert!(ended(&a).1 && page(&a).side == Side::Output);
    assert!(sees(&a, "biçim bozuk: a.txt") && sees(&a, "Claude’a bırak"));
    assert_eq!(page(&a).message.text().trim(), "Düzelt");
    let _ = a.update(Call::Hand.into());
    let draft = a.current().draft.text();
    assert!(draft.starts_with("Commit oluşturulamadı.") && draft.contains("biçim bozuk"));
}

#[test]
fn an_assistant_over_there_writes_the_message() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    let mut a = super::far::far(&p);
    click(&mut a, "Claude yazsın");
    assert_eq!(page(&a).message.text().trim(), "Uzaktan yazılan başlık");
    assert!(!page(&a).desk.busy());
}

#[test]
fn changes_over_there_are_thrown_away_and_put_aside_and_come_back() {
    let p = Project::new();
    p.write("a.txt", "değişti\n");
    p.write("yeni.txt", "taze\n");
    let mut a = super::far::far(&p);
    send(&mut a, Call::Throw(Some("yeni.txt".into())));
    assert!(a.git_asks() && p.dir.join("yeni.txt").exists());
    assert!(sees(&a, "yeni.txt silinsin mi?") && sees(&a, "bağlantı kapanana kadar"));
    send(&mut a, Call::Answer(true));
    assert!(!p.dir.join("yeni.txt").exists());
    click(&mut a, "Geri al");
    assert_eq!(p.read("yeni.txt"), "taze\n");
    send(&mut a, Call::PutAside);
    assert!(sees(&a, "2 dosyadaki değişiklikler kenara konsun mu?"));
    send(&mut a, Call::Answer(true));
    assert!(p.git(&["status", "--porcelain"]).is_empty());
    assert!(
        sees(&a, "2 dosyanın değişiklikleri kenarda duruyor."),
        "{}",
        ended(&a).0
    );
    click(&mut a, "Geri getir");
    assert_eq!(p.read("a.txt"), "değişti\n");
    assert!(page(&a).aside.is_none() && page(&a).changes().len() == 2);
    // For good only after another question.
    send(&mut a, Call::PutAside);
    send(&mut a, Call::Answer(true));
    send(&mut a, Call::Forget);
    assert!(sees(&a, "değişiklikleri silinsin mi?"));
    send(&mut a, Call::Answer(true));
    assert!(p.git(&["stash", "list"]).is_empty() && page(&a).aside.is_none());
}

#[test]
fn a_merge_that_stopped_over_there_is_finished_or_given_up() {
    let p = Project::shared();
    news(&p, "a.txt", "orada\n");
    p.write("a.txt", "burada\n");
    p.commit("Buranın işi");
    let mut a = super::far::far(&p);
    send(&mut a, Call::Fetch);
    send(&mut a, Call::Take(Source::Upstream));
    send(&mut a, Call::Answer(true));
    assert!(sees(&a, "1 dosyada çakışma çözülmeli"));
    send(&mut a, Call::Solve(Act::Quit));
    assert!(a.git_asks() && sees(&a, "Birleştirme iptal edilsin mi?"));
    send(&mut a, Call::Answer(true));
    assert_eq!(p.read("a.txt"), "burada\n");
    // Somebody there has solved it.
    send(&mut a, Call::Take(Source::Upstream));
    send(&mut a, Call::Answer(true));
    p.write("a.txt", "ikisi\n");
    p.git(&["add", "a.txt"]);
    send(&mut a, Call::Look);
    click(&mut a, "Birleştirmeyi bitir");
    assert!(page(&a).status.as_ref().unwrap().operation.is_none());
    assert_eq!(p.git(&["log", "-1", "--format=%P"]).split(' ').count(), 2);
}

#[test]
fn a_repository_there_is_tied_to_a_remote() {
    let p = Project::new();
    let far = p.base.join("uzak.git");
    p.git(&[
        "init",
        "-q",
        "--bare",
        "--template=",
        "-b",
        "main",
        far.to_str().unwrap(),
    ]);
    let web = "https://ornek.test/magaza";
    p.git(&[
        "config",
        &format!("url.{}.insteadOf", far.to_str().unwrap()),
        web,
    ]);
    let mut a = super::far::far(&p);
    assert!(sees(&a, "Uzak depo bağlı değil"));
    send(&mut a, Call::Bind);
    assert!(a.git_asks() && sees(&a, "Deponun adresi"));
    let _ = a.update(Call::Address(web.into()).into());
    send(&mut a, Call::Tie(true));
    assert_eq!(
        p.git(&["remote"]),
        "origin",
        "{:?}",
        page(&a).last.as_ref().map(|l| &l.words)
    );
    assert!(sees(
        &a,
        "Dal henüz gönderilmedi, 1 commit yalnızca burada."
    ));
}

#[test]
fn without_the_right_to_write_the_page_only_reads_and_says_so() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    p.commit("bir iş");
    p.write("a.txt", "yine\n");
    let mut a = super::far::far(&p);
    a.ssh.links.values_mut().for_each(|l| l.write = false);
    assert!(sees(&a, "yazmayı aç") && !sees(&a, "Önce bir mesaj yaz"));
    // The button is there, but it waits.
    assert!(Window::new().clicked(&a, "Gönder").is_empty());
    send(&mut a, Call::Send);
    assert!(ended(&a).0.contains("yazmayı aç") && !a.git_asks());
    let _ = a.update(Msg::Popup(Some(Popup::Git)));
    assert!(sees(&a, "yazmayı aç") && !sees(&a, "Commit’leri gönder…"));
}

#[test]
fn an_older_host_still_commits_whole_files_and_names_what_it_lacks() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    p.write("alt/b.txt", "bu kalsın\n");
    let mut a = super::far::far(&p);
    knows_less(&mut a);
    send(&mut a, Call::Tick("alt/b.txt".into()));
    say(&mut a, "Yazıyı düzelt");
    send(&mut a, Call::Save);
    assert_eq!(p.git(&["log", "-1", "--format=%s"]), "Yazıyı düzelt");
    assert_eq!(p.git(&["show", "--format=", "--name-only"]), "a.txt");
    assert!(page(&a).message.text().trim().is_empty());
    send(&mut a, Call::Send);
    assert!(
        ended(&a).0.contains("güncelle") && !a.git_asks(),
        "{}",
        ended(&a).0
    );
    // The plain history is still there, and a search in it is not.
    send(&mut a, Call::Pane(Pane::Past));
    assert_eq!(page(&a).past.len(), 2);
    send(&mut a, Call::Seek(Seek::Words("ilk".into())));
    send(&mut a, Call::Seek(Seek::Go));
    assert!(sees(&a, "güncelle") && !sees(&a, "Commit bulunamadı."));
}

#[test]
fn an_answer_for_a_chat_that_was_left_waits_there() {
    let p = Project::shared();
    p.write("a.txt", "değişti\n");
    p.commit("bir iş");
    let mut a = super::far::far(&p);
    let own = |msg: &Msg| matches!(msg, Msg::Repo(_) | Msg::Ssh(_) | Msg::Worked(..));
    let task = a.update(Call::Fetch.into());
    let _ = a.update(Msg::Page(Page::Chat));
    run(&mut a, task, own);
    assert!(a.page == Page::Chat && page(&a).last.is_some());
    // And nothing comes of one whose chat is closed.
    open(&mut a);
    let task = a.update(Call::Fetch.into());
    let id = a.current().id;
    a.tabs.retain(|t| t.id != id);
    a.active = 0;
    run(&mut a, task, own);
    assert!(
        a.repos
            .keys()
            .all(|dir| dir.exists() || dir.as_os_str().is_empty())
    );
}
