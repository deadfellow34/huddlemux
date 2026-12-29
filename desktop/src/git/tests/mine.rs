//! The list of what the open chat has done itself.
use super::{far::far, *};
use huddlemux_core::{git::mine::Mine, remote::bridge::work::MINE};
use std::time::Duration;

/// A chat of this folder whose log says that it ran these commands just now.
fn told(a: &mut App, p: &Project, id: &str, commands: &[&str]) {
    let at = p.git(&["log", "-1", "--format=%cI"]);
    told_at(a, p, id, &at, commands)
}
/// The same with the time of the commands.
pub(super) fn told_at(a: &mut App, p: &Project, id: &str, at: &str, commands: &[&str]) {
    let log = p.base.join(format!("{id}.jsonl"));
    let rows = commands.iter().enumerate().map(|(n, command)| {
        let call = serde_json::json!({"type":"assistant","timestamp":at,"message":{"content":[
            {"type":"tool_use","id":format!("t{n}"),"name":"Bash","input":{"command":command}}
        ]}});
        let ran = serde_json::json!({"type":"user","timestamp":at,"message":{"content":[
            {"type":"tool_result","tool_use_id":format!("t{n}"),"content":"tamam"}
        ]}});
        format!("{call}\n{ran}\n")
    });
    fs::write(&log, rows.collect::<String>()).unwrap();
    let chat = &mut a.tab().chat;
    chat.id = Some(id.into());
    chat.connection = Connection::Claude;
    let chat = chat.clone();
    a.deeds.lock().unwrap().read(&log, &chat).unwrap();
}

#[test]
fn a_chat_shows_its_own_commits_and_open_files() {
    let p = Project::new();
    p.write("a.txt", "bir\nsohbetin satırı\nüç\n");
    p.commit("feat: sohbetin yaptığı değişiklik");
    p.write("alt/b.txt", "komutla yazıldı\n");
    p.write("başka.txt", "başka biri yazdı\n");
    let mut a = p.app();
    // Without a log there is no such list.
    open(&mut a);
    assert!(!sees(&a, "Bu sohbet"));
    let commit = "git commit -am 'feat: sohbetin yaptığı değişiklik'";
    told(&mut a, &p, "sohbet-1", &[commit, "sed -i s/a/b/ alt/b.txt"]);
    open(&mut a);
    assert!(sees(&a, "Bu sohbet"));
    assert_eq!(a.own_count(repo(&a)), 2);
    // What was open stays open until somebody presses it.
    assert_eq!(repo(&a).pane, Pane::Changes);
    send(&mut a, Call::Pane(Pane::Chat));
    for words in [
        "1 dosya commit’lenmedi",
        "1 commit",
        "b.txt",
        "komutla yazıldı",
    ] {
        assert!(sees(&a, words), "{words}")
    }
    assert!(!sees(&a, "başka.txt"));
    assert_eq!(repo(&a).side, Side::File("alt/b.txt".into()));
    // The commit opens with its words and its lines.
    send(&mut a, Call::Next(true));
    assert!(matches!(repo(&a).side, Side::Commit(_)));
    assert!(sees(&a, "sohbetin satırı"));
    let subject = Window::new().texts(&a);
    let subject = subject.iter().filter(|t| t.contains("sohbetin yaptığı"));
    assert_eq!(subject.count(), 2, "in the list and over the lines");
    send(&mut a, Call::Next(true));
    assert!(
        matches!(repo(&a).side, Side::Commit(_)),
        "it is the last row"
    );
}

#[test]
fn another_chat_of_the_folder_has_a_list_of_its_own() {
    let p = Project::new();
    p.write("a.txt", "bir\n");
    p.commit("feat: sohbetin yaptığı değişiklik");
    let mut a = p.app();
    let commit = "git commit -am 'feat: sohbetin yaptığı değişiklik'";
    told(&mut a, &p, "sohbet-1", &[commit]);
    open(&mut a);
    send(&mut a, Call::Pane(Pane::Chat));
    assert_eq!(a.own_count(repo(&a)), 1);
    // The same folder, but nothing was done there.
    let _ = a.update(Msg::New(Connection::Claude));
    a.tab().chat.cwd = p.dir.clone();
    told(&mut a, &p, "sohbet-2", &["ls"]);
    assert_eq!(a.own_count(repo(&a)), 0, "the list of the other one");
    open(&mut a);
    assert!(sees(&a, "Bu sohbetin commit’i ya da açık dosyası yok."));
    assert_eq!(repo(&a).side, Side::Nothing);
}

#[test]
fn a_chat_without_a_log_shows_nothing_of_another_one() {
    let p = Project::new();
    p.write("a.txt", "bir\n");
    p.commit("feat: sohbetin yaptığı değişiklik");
    let mut a = p.app();
    let commit = "git commit -am 'feat: sohbetin yaptığı değişiklik'";
    told(&mut a, &p, "sohbet-1", &[commit]);
    open(&mut a);
    send(&mut a, Call::Pane(Pane::Chat));
    assert!(matches!(repo(&a).side, Side::Commit(_)));
    let _ = a.update(Msg::New(Connection::Claude));
    a.tab().chat.cwd = p.dir.clone();
    // Not even before Git has answered.
    assert!(!sees(&a, "1 commit"));
    open(&mut a);
    assert!(!sees(&a, "1 commit") && !sees(&a, "Okunuyor…"));
    assert!(sees(&a, "Bu sohbetin commit’i ya da açık dosyası yok."));
    assert_eq!(repo(&a).side, Side::Nothing);
}

#[test]
fn an_answer_beside_the_list_of_the_chat_stays_open() {
    let p = Project::new();
    p.write("a.txt", "bir\n");
    p.commit("feat: sohbetin yaptığı değişiklik");
    let mut a = p.app();
    let commit = "git commit -am 'feat: sohbetin yaptığı değişiklik'";
    told(&mut a, &p, "sohbet-1", &[commit]);
    open(&mut a);
    send(&mut a, Call::Pane(Pane::Chat));
    let chat = a.current().id;
    let repo = a.repos.get_mut(&p.dir).unwrap();
    for side in [Side::Check, Side::Output, Side::Report(chat)] {
        repo.side = side.clone();
        repo.tell(chat, Ok(Mine::default()));
        assert_eq!(repo.side, side);
    }
    repo.side = Side::File("a.txt".into());
    repo.tell(chat, Ok(Mine::default()));
    assert_eq!(repo.side, Side::Nothing);
}

#[test]
fn a_wish_while_the_log_is_read_is_not_lost() {
    let p = Project::new();
    p.write("a.txt", "bir\n");
    let mut a = p.app();
    told(&mut a, &p, "sohbet-1", &["ls"]);
    open(&mut a);
    let id = a.current().id;
    let _ = a.read_mine(&p.dir, true);
    let _ = a.read_mine(&p.dir, true);
    let state = |a: &App| {
        let repo = &a.repos[&p.dir];
        (repo.telling, repo.tell_again)
    };
    assert_eq!(state(&a), (true, true));
    let took = Duration::from_secs(9);
    let _ = a.mine_came(&p.dir, id, took, Ok(Mine::default()));
    assert_eq!(state(&a), (true, false), "it is read once more");
    let _ = a.mine_came(&p.dir, id, took, Ok(Mine::default()));
    // It takes long, so a look by itself leaves it alone for a while.
    let _ = a.read_mine(&p.dir, false);
    assert_eq!(state(&a), (false, false));
    let _ = a.read_mine(&p.dir, true);
    assert_eq!(state(&a), (true, false));
}

#[test]
fn files_that_cannot_be_read_do_not_hide_what_the_chat_did() {
    let p = Project::new();
    p.write("a.txt", "bir\n");
    p.commit("feat: sohbetin yaptığı değişiklik");
    fs::write(p.dir.join("logo.png"), [0u8, 159, 146, 150]).unwrap();
    fs::write(p.dir.join("logo2.png"), [0u8, 159, 146, 150]).unwrap();
    let mut a = p.app();
    let commit = "git commit -am 'feat: sohbetin yaptığı değişiklik'";
    told(&mut a, &p, "sohbet-1", &[commit]);
    open(&mut a);
    send(&mut a, Call::All);
    assert!(sees(&a, "Okunacak bir fark yok."));
    click(&mut a, "Bu sohbetin yaptıklarını göster");
    assert_eq!(repo(&a).pane, Pane::Chat);
    assert!(matches!(repo(&a).side, Side::Commit(_)));
}

#[test]
fn a_chat_on_another_computer_shows_what_it_did_there() {
    let p = Project::new();
    p.write("a.txt", "bir\nsohbetin satırı\nüç\n");
    p.commit("feat: sohbetin yaptığı değişiklik");
    p.write("alt/b.txt", "orada yazıldı\n");
    p.write("başka.txt", "başka biri yazdı\n");
    let mut a = far(&p);
    // A chat that has not begun has done nothing yet.
    assert!(!sees(&a, "Bu sohbet"));
    a.tab().ssh.as_mut().unwrap().key = 7;
    send(&mut a, Call::Look);
    let page = |a: &App| a.current().far.pane;
    assert!(sees(&a, "Bu sohbet") && page(&a) == Pane::Changes);
    send(&mut a, Call::Pane(Pane::Chat));
    assert!(sees(&a, "1 dosya commit’lenmedi") && sees(&a, "orada yazıldı"));
    assert!(!sees(&a, "başka.txt"));
    // The list stays while its rows are opened.
    send(&mut a, Call::Next(true));
    assert!(page(&a) == Pane::Chat && sees(&a, "sohbetin satırı"));
    send(&mut a, Call::Next(false));
    assert!(page(&a) == Pane::Chat && sees(&a, "orada yazıldı"));

    // An older Ortak there has to be updated first, and it is not asked.
    let link = a.ssh.links.values_mut().next().unwrap();
    link.features.retain(|f| f != MINE);
    send(&mut a, Call::Look);
    assert!(sees(&a, "bir sohbetin neyi değiştirdiğini söyleyemiyor"));
    assert_eq!(a.current().git_error, "");
}

#[test]
fn four_tabs_stand_in_one_line_also_in_a_narrow_list() {
    let p = Project::new();
    p.git(&["switch", "-q", "-c", "iş"]);
    p.write("a.txt", "bir\n");
    p.commit("feat: sohbetin yaptığı değişiklik");
    p.write("alt/b.txt", "yeni\n");
    let mut a = p.app();
    let commit = "git commit -am 'feat: sohbetin yaptığı değişiklik'";
    told(&mut a, &p, "sohbet-1", &[commit]);
    open(&mut a);
    let titles = ["Değişiklikler", "Bu sohbet", "Geçmiş", "Tüm dal"];
    for (width, pane) in [
        (900., Pane::Changes),
        (900., Pane::Chat),
        (1200., Pane::Chat),
    ] {
        let _ = a.update(Msg::Size(Size::new(width, 700.)));
        send(&mut a, Call::Pane(pane));
        // The list of chats stands beside the page in the wide window.
        let left = a.left_width();
        let (list, mut last) = (super::width::list_width(width - left, 0.), left);
        for title in titles {
            let spot = Window::new().spot(&a, title).expect(title);
            assert!(
                spot.height < 24. && spot.x > last,
                "{title} at {width}: {spot:?}"
            );
            last = spot.x + spot.width;
        }
        assert!(last + 6. <= left + list, "{last} of {list} at {left}");
    }
}
