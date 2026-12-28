//! The tools that change files of the project ask first and tell what went wrong.
use super::*;
use crate::testing::Window;
use iced::Size;

fn point(id: &str) -> Checkpoint {
    Checkpoint {
        id: id.into(),
        at: huddlemux_core::time::now(),
        label: "İlk hal".into(),
        tree: "0123456789abcdef".into(),
    }
}
fn with_points() -> App {
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir().join("huddlemux-no-project");
    a.extra.card = Some(Card::Suite(DialogKind::Checkpoints));
    a.extra.suite.checkpoints = vec![point("cp-1"), point("cp-2")];
    a
}

#[test]
fn a_checkpoint_is_restored_only_after_a_second_press() {
    let mut a = with_points();
    let press = |a: &mut App, id: &str| a.checkpoint_act(Act::CpRestore(id.into()));
    let _ = press(&mut a, "cp-1");
    assert!(!a.extra.suite.checkpoint_busy);
    let _ = press(&mut a, "cp-2");
    assert!(!a.extra.suite.checkpoint_busy, "another one asks again");
    let texts = Window::of(Size::new(1280., 800.)).texts(&a);
    assert!(texts.iter().any(|t| t == "Eminim, geri al"), "{texts:?}");
    let _ = press(&mut a, "cp-2");
    assert!(a.extra.suite.checkpoint_busy);
}

#[test]
fn no_checkpoint_is_restored_under_a_working_assistant() {
    let mut a = with_points();
    a.extra.suite.checkpoint_sure = Some("cp-1".into());
    a.tab().busy = true;
    let _ = a.checkpoint_act(Act::CpRestore("cp-1".into()));
    assert!(!a.extra.suite.checkpoint_busy);
    assert_eq!(a.extra.suite.checkpoint_sure, None);
}

#[test]
fn a_chat_in_another_folder_of_the_repository_holds_up_a_restore() {
    let repo = tempfile::tempdir().unwrap();
    let top = repo.path().canonicalize().unwrap();
    let mut git = std::process::Command::new("git");
    assert!(
        git.args(["init", "-q"])
            .current_dir(&top)
            .status()
            .unwrap()
            .success()
    );
    for name in ["a", "b"] {
        std::fs::create_dir(top.join(name)).unwrap()
    }
    let mut a = with_points();
    a.tab().chat.cwd = top.join("a");
    a.tab()
        .add_doc(crate::app::Doc::new(true, "Merhaba".into()));
    let chat = huddlemux_core::chat::Chat::at(
        huddlemux_core::connection::Connection::Codex,
        top.join("b"),
        None,
    )
    .unwrap();
    let _ = a.new_tab(chat, "Başka".into());
    let other = a.tabs.len() - 1;
    assert_ne!(other, 0);
    a.tabs[other].chat.cwd = top.join("b");
    a.tabs[other].busy = true;
    a.active = 0;
    a.extra.suite.checkpoint_sure = Some("cp-1".into());
    let _ = a.checkpoint_act(Act::CpRestore("cp-1".into()));
    assert!(!a.extra.suite.checkpoint_busy);
    a.tabs[other].busy = false;
    a.extra.suite.checkpoint_sure = Some("cp-1".into());
    let _ = a.checkpoint_act(Act::CpRestore("cp-1".into()));
    assert!(a.extra.suite.checkpoint_busy);
}
#[test]
fn a_kept_preview_does_not_hold_the_connection() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::new().0;
    a.far_from("Ofis", dir.path().into(), false);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().write = true;
    let place = a.write_place().unwrap();
    assert_eq!(Arc::strong_count(&a.ssh.links[&space].pipe), 1);
    assert_eq!(place.write("a.txt", None, "bir"), Ok(place::Wrote::Done));
    a.ssh.links.remove(&space);
    assert!(place.look("a.txt").unwrap_err().contains("yeniden bağlan"));
}
#[test]
fn a_check_over_an_older_host_runs_to_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::new().0;
    a.far_from("Ofis", dir.path().into(), false);
    let polls = std::sync::atomic::AtomicUsize::new(0);
    let heard = a.far_tells_back(move |v| match v["op"].as_str() {
        Some("verify") => json!({"check":"c1"}),
        Some("verify_poll") if polls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 => {
            json!({"pending":true})
        }
        Some("verify_poll") => json!({"ok":true,"code":0,"output":"tamam"}),
        _ => json!({}),
    });
    a.enable_verify("cargo test");
    let task = a.suite_act(Act::VerifyRunNow);
    carry(&mut a, task);
    let ops = heard.lock().unwrap();
    let ops: Vec<_> = ops.iter().filter_map(|v| v["op"].as_str()).collect();
    assert_eq!(ops, ["verify", "verify_poll", "verify_poll"]);
}

#[test]
fn a_failed_automatic_checkpoint_is_told_once() {
    let mut a = with_points();
    let key = a.profile_key();
    let fail = |a: &mut App, why: &str| {
        let _ = a.checkpoint_act(Act::CpSilentLoaded(key.clone(), Err(why.into())));
        a.toast.take().is_some()
    };
    assert!(fail(&mut a, "disk dolu"));
    assert!(!fail(&mut a, "disk dolu"));
    assert!(fail(&mut a, "yetki yok"));
}

/// It is promised for every message, also for a queued one and one that goes by itself.
#[test]
fn every_message_that_goes_out_has_a_snapshot_before_it() {
    let mut a = App::new().0;
    a.far("Ofis", "/srv/proje".into());
    a.prefs.auto_checkpoint = true;
    let heard = a.far_hears();
    let points = || {
        let heard = heard.lock().unwrap();
        let points = heard.iter().filter(|v| v["op"] == "checkpoint");
        let points = points.map(|v| v["label"].as_str().unwrap().to_owned());
        points.collect::<Vec<_>>()
    };
    a.tab().draft = iced::widget::text_editor::Content::with_text("Bir");
    let task = a.update(Msg::Send);
    crate::testing::answers(task);
    assert_eq!(points(), ["Bir"]);
    // One is under way, so this one does not go.
    let task = a.dispatch(crate::worker::Command::Send("Araya".into()), None);
    crate::testing::answers(task);
    assert_eq!(points(), ["Bir"]);
    a.tab().busy = false;
    let task = a.dispatch(crate::worker::Command::Send("Sıradaki".into()), None);
    crate::testing::answers(task);
    assert_eq!(points(), ["Bir", "Sıradaki"]);
}
/// The other computer lets the message wait for a snapshot that it knows of already.
#[test]
fn over_ssh_the_snapshot_is_asked_for_before_the_message() {
    let mut a = App::new().0;
    a.far("Ofis", "/srv/proje".into());
    a.prefs.auto_checkpoint = true;
    let heard = a.far_tells_back(|v| match v["op"].as_str().unwrap() {
        "checkpoint" => serde_json::json!({"check":"a"}),
        "verify_poll" => serde_json::json!({"items":[]}),
        _ => serde_json::json!({"revision":1,"active":true,"key":7}),
    });
    let ops = || {
        let heard = heard.lock().unwrap();
        let ops = heard.iter().map(|v| v["op"].as_str().unwrap().to_owned());
        ops.collect::<Vec<_>>()
    };
    let task = a.dispatch(crate::worker::Command::Send("Bir".into()), None);
    // Nothing of the task has run yet.
    let start = std::time::Instant::now();
    while ops().is_empty() && start.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(5))
    }
    assert_eq!(ops(), ["checkpoint"]);
    assert_eq!(heard.lock().unwrap()[0]["background"], true);
    crate::testing::answers(task);
    let ops = ops();
    let place = |op: &str| ops.iter().position(|o| o == op).unwrap();
    assert!(place("checkpoint") < place("send") && ops.contains(&"verify_poll".into()));
}
/// An answer on this computer is on its way before the task of the snapshot runs.
#[test]
fn an_answer_on_this_computer_waits_until_its_snapshot_is_there() {
    let (base, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut a = App::new().0;
    a.tab().chat.cwd = dir.path().into();
    let waits = || {
        let looked = std::cell::Cell::new(false);
        Checkpoint::wait_in(base.path(), dir.path(), || {
            looked.set(true);
            false
        });
        looked.get()
    };
    assert!(a.checkpoint_mark_in(base.path(), "Bir").is_none(), "off");
    a.prefs.auto_checkpoint = true;
    assert!(a.checkpoint_mark_in(base.path(), " ").is_none());
    let mark = a.checkpoint_mark_in(base.path(), "Bir");
    assert!(mark.is_some() && waits());
    let task = a.checkpoint_before("Bir", mark).unwrap();
    assert!(waits(), "nothing of it has run yet");
    crate::testing::answers(task);
    assert!(!waits());
    // One that never runs holds up nobody.
    let mark = a.checkpoint_mark_in(base.path(), "İki");
    drop(a.checkpoint_before("İki", mark));
    assert!(!waits());
}
#[test]
fn the_first_message_in_a_folder_of_this_computer_has_a_snapshot_too() {
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    a.prefs.auto_checkpoint = true;
    assert!(a.repo().is_none(), "nobody has looked at it");
    assert!(a.checkpoint_before("Merhaba", None).is_some());
    assert!(a.checkpoint_before(" ", None).is_none());
    // A folder without Git is no trouble that somebody has to hear of before every message.
    let key = a.profile_key();
    let _ = a.checkpoint_act(Act::CpSilentLoaded(key, Err(String::new())));
    assert!(a.toast.is_none());
}

/// The answer that a task brings, and what the window makes of it.
fn carry(a: &mut App, task: Task<Msg>) {
    let mut next = crate::testing::answers(task);
    while !next.is_empty() {
        let msg = next.remove(0);
        let task = a.update(msg);
        next.extend(crate::testing::answers(task))
    }
}
/// The same project once on this computer and once behind SSH.
fn both(test: impl Fn(&mut App, &std::path::Path)) {
    for far in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut a = App::new().0;
        if far {
            a.far_from("Ofis", dir.path().into(), false);
            let space = a.current().ssh.as_ref().unwrap().space.clone();
            a.ssh.links.get_mut(&space).unwrap().write = true;
        } else {
            a.tab().chat.cwd = dir.path().into();
        }
        test(&mut a, dir.path())
    }
}

#[test]
fn the_file_browser_asks_before_it_writes_over_a_file() {
    both(|a, dir| {
        let path = dir.join("not.txt");
        a.extra.card = Some(Card::Suite(DialogKind::Files));
        let save = |a: &mut App, text: &str| {
            let _ = a.pro_act(Act::FsWritePath("not.txt".into()));
            let _ = a.pro_act(Act::FsWriteBody(text.into()));
            let task = a.pro_act(Act::FsWrite);
            carry(a, task)
        };
        save(a, "bir");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "bir");
        assert_eq!(a.extra.suite.pro.fs_write_path, "");
        save(a, "iki");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "bir");
        let texts = Window::of(Size::new(1280., 800.)).texts(a);
        assert!(texts.iter().any(|t| t == "Üzerine yaz"), "{texts:?}");
        // Somebody changes it before the answer: then it is not what the user has agreed to.
        std::fs::write(&path, "arada").unwrap();
        let task = a.pro_act(Act::FsWrite);
        carry(a, task);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "arada");
        for _ in 0..2 {
            let task = a.pro_act(Act::FsWrite);
            carry(a, task)
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "iki");
    })
}

#[test]
fn a_template_shows_the_difference_before_it_replaces_a_file() {
    use crate::preferences::Finds;
    both(|a, dir| {
        let path = dir.join("AGENTS.md");
        std::fs::write(&path, "benim kurallarım\n").unwrap();
        a.tools_open_templates();
        let task = a.find_tools(Finds::InstallTemplate(0));
        carry(a, task);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "benim kurallarım\n"
        );
        assert!(
            a.tools_preview()
                .is_some_and(|d| d.contains("- benim kurallarım"))
        );
        let task = a.find_tools(Finds::ApplyTemplate(true));
        carry(a, task);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with("benim kurallarım\n") && text.len() > 60,
            "{text}"
        );
        let task = a.find_tools(Finds::UndoTemplate);
        carry(a, task);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "benim kurallarım\n"
        );
    })
}

#[test]
fn an_older_host_is_not_asked_to_write_over_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::new().0;
    a.far_from("Ofis", dir.path().into(), true);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().write = true;
    assert!(a.write_place().unwrap_err().contains("güncelle"));
}

/// Runs the scan of what is staged and gives the texts of its page.
fn scanned(a: &mut App) -> Vec<String> {
    a.extra.card = Some(Card::Suite(DialogKind::Secrets));
    let task = a.pro_act(Act::SecretScanStaged);
    carry(a, task);
    Window::of(Size::new(1280., 800.)).texts(a)
}
#[test]
fn staged_changes_are_called_clean_only_when_they_were_read() {
    both(|a, dir| {
        let clean = |texts: &[String]| {
            let words = "1 dosyanın eklenen satırlarında gizli bilgi bulunmadı.";
            texts.iter().any(|t| t == words)
        };
        a.extra.card = Some(Card::Suite(DialogKind::Secrets));
        let texts = Window::of(Size::new(1280., 800.)).texts(a);
        assert!(
            texts.iter().any(|t| t.contains("henüz taranmadı")),
            "{texts:?}"
        );
        // Without a repository nothing can be read.
        let texts = scanned(a);
        assert!(
            texts.iter().any(|t| t.starts_with("Taranamadı.")),
            "{texts:?}"
        );
        let git = |args: &[&str]| {
            let mut git = std::process::Command::new("git");
            assert!(git.current_dir(dir).args(args).status().unwrap().success());
        };
        git(&["init", "-q"]);
        let texts = scanned(a);
        assert!(
            texts
                .iter()
                .any(|t| t == "Commit’e hazırlanan değişiklik yok.")
        );
        std::fs::write(dir.join("a.txt"), "bir\n").unwrap();
        git(&["add", "-A"]);
        assert!(clean(&scanned(a)));
        let key = "TOKEN: ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ123456\n";
        std::fs::write(dir.join("a.txt"), format!("bir\n{key}")).unwrap();
        git(&["add", "-A"]);
        let texts = scanned(a);
        assert!(
            !clean(&texts) && texts.iter().any(|t| t == "a.txt:2"),
            "{texts:?}"
        );
        // The answer for one chat says nothing about another.
        a.tab().id += 1000;
        a.extra.card = Some(Card::Suite(DialogKind::Secrets));
        let texts = Window::of(Size::new(1280., 800.)).texts(a);
        assert!(!texts.iter().any(|t| t == "a.txt:2"), "{texts:?}");
    })
}
#[test]
fn an_older_host_is_not_taken_for_a_clean_project() {
    let mut a = App::new().0;
    a.far_from("Ofis", std::env::temp_dir(), true);
    let texts = scanned(&mut a);
    assert!(
        texts.iter().any(|t| t.contains("Önce orayı güncelle")),
        "{texts:?}"
    );
}

#[test]
fn a_hook_that_fails_is_told_and_one_that_works_is_quiet() {
    let run = |line: &str| {
        let dir = tempfile::tempdir().unwrap();
        let mut a = App::new().0;
        a.tab().chat.cwd = dir.path().into();
        let toml = format!("[hooks]\non_turn_done = \"{line}\"\n");
        std::fs::write(dir.path().join("huddlemux.toml"), toml).unwrap();
        let profile = huddlemux_core::profile::ProjectProfile::load(dir.path());
        assert_eq!(profile.on_turn_done, line);
        let key = a.profile_key();
        a.extra.suite.profiles.insert(key, profile);
        let task = a.run_trusted_hook(a.current(), line.into());
        carry(&mut a, task);
        a.toast.take().map(|t| format!("{t:?}"))
    };
    assert_eq!(run("exit 0"), None);
    let told = run("exit 7").unwrap();
    assert!(
        told.contains("Proje kancası çalışmadı. Çıkış kodu 7."),
        "{told}"
    );
}

#[test]
fn a_profile_made_in_a_chat_of_agy_can_be_applied() {
    use huddlemux_core::connection::{Connection, Profile};
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::new().0;
    a.tab().chat.cwd = dir.path().into();
    a.tab().chat.connection = Connection::LocalAcp(Profile::Antigravity);
    for act in [Act::ProfileInit, Act::ProfileApply] {
        let task = a.suite_act(act);
        carry(&mut a, task);
    }
    let made = std::fs::read_to_string(dir.path().join("huddlemux.toml")).unwrap();
    assert!(made.contains("assistant = \"agy\""), "{made}");
    let told = format!("{:?}", a.toast.take());
    assert!(told.contains("uygulandı"), "{told}");
}

#[test]
fn the_comments_of_the_pr_that_was_pressed_last_stay() {
    use huddlemux_core::ops::PrComment;
    let mut a = App::new().0;
    let dir = tempfile::tempdir().unwrap();
    a.tab().chat.cwd = dir.path().into();
    let of = a.automation_project(a.current());
    let answer = |pr| {
        let one = PrComment {
            body: format!("{pr}"),
            author: String::new(),
            path: String::new(),
            line: 1,
        };
        Act::GithubFor(
            of.clone(),
            Box::new(Act::PrCommentsLoaded(pr, Ok(vec![one]))),
        )
    };
    let _ = a.suite_act(Act::PrCommentsLoad(1));
    let _ = a.suite_act(Act::PrCommentsLoad(2));
    let _ = a.suite_act(answer(2));
    // `gh` took longer for the first one.
    let _ = a.suite_act(answer(1));
    let g = &a.extra.suite.github;
    let shown: Vec<_> = g.pr_comments.iter().map(|c| c.body.as_str()).collect();
    assert_eq!((g.pr_comments_pr, shown), (2, vec!["2"]));
}

#[test]
fn a_profile_says_which_right_it_does_not_give() {
    use huddlemux_core::{
        connection::{Connection, Profile},
        mode::Mode,
    };
    let dir = tempfile::tempdir().unwrap();
    let mut a = App::new().0;
    a.tab().chat.cwd = dir.path().into();
    let told = |a: &mut App, mode: &str| {
        let toml = format!("mode = \"{mode}\"\n");
        std::fs::write(dir.path().join("huddlemux.toml"), toml).unwrap();
        for act in [Act::ProfileLoad, Act::ProfileApply] {
            let task = a.suite_act(act);
            carry(a, task);
        }
        a.toast.take().unwrap().words()
    };
    let words = told(&mut a, "edits");
    assert_eq!(words, "Proje profili bu sohbete uygulandı.");
    for (name, label) in [("auto", "Otomatik"), ("full", "Tam yetki")] {
        let words = told(&mut a, name);
        let both = words.contains(label) && words.contains("kendin seç");
        assert!(both, "{words}");
        assert_eq!(a.current().rights.mode, Mode::Edits);
    }
    a.extra.card = Some(Card::Suite(DialogKind::Profile));
    let texts = Window::of(Size::new(1280., 800.)).texts(&a);
    assert!(texts.iter().any(|t| t.contains("full")), "{texts:?}");
    // agy has no such choice at all, so nobody is sent to look for it.
    let mut a = App::new().0;
    a.tab().chat.cwd = dir.path().into();
    a.tab().chat.connection = Connection::LocalAcp(Profile::Antigravity);
    let words = told(&mut a, "edits");
    assert!(words.contains("bu sohbette yok"), "{words}");
}

#[test]
fn a_look_into_a_log_without_errors_says_that_there_are_none() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.log"), "hazır\n").unwrap();
    let mut a = App::new().0;
    a.tab().chat.cwd = dir.path().into();
    let _ = a.suite_act(Act::Open(DialogKind::Logs));
    let shown = |a: &App| {
        let texts = Window::of(Size::new(1280., 800.)).texts(a);
        texts.iter().any(|t| t.contains("Hata bulunamadı."))
    };
    let scan = |a: &mut App| {
        let task = a.suite_act(Act::LogScan);
        carry(a, task);
        shown(a)
    };
    assert!(!shown(&a));
    let _ = a.suite_act(Act::LogSource("a.log".into()));
    assert!(scan(&mut a));
    // The words are about what was looked at, not about what is typed next.
    let _ = a.suite_act(Act::LogSource("b.log".into()));
    assert!(!shown(&a));
    assert!(!scan(&mut a), "a file that is not there was not looked at");
}

#[test]
fn docker_without_an_answer_is_told_beside_the_ports() {
    use huddlemux_core::ops::Services;
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    let _ = a.suite_act(Act::Open(DialogKind::Services));
    let of = a.answers_here();
    for docker_silent in [true, false] {
        let items = Vec::new();
        let all = Services {
            items,
            docker_silent,
        };
        let _ = a.update(of(Act::ServicesLoaded(Ok(all))));
        let texts = Window::of(Size::new(1280., 800.)).texts(&a);
        let has = |words: &str| texts.iter().any(|t| t.contains(words));
        assert_eq!(has("Docker yanıt vermedi"), docker_silent, "{texts:?}");
        assert_eq!(has("Çalışan konteyner veya"), !docker_silent);
    }
}

#[test]
fn a_clipboard_that_came_in_part_says_so() {
    use super::intel_ui::IntelAct;
    let mut a = App::new().0;
    let mut told = |cut: bool| {
        let v = serde_json::json!({"text": "ş".repeat(1024), "cut": cut});
        let _ = a.intel_act(IntelAct::ClipPulled(Ok(v)));
        a.toast.take().unwrap().words()
    };
    assert_eq!(told(false), "Uzak pano bu bilgisayara çekildi.");
    let words = told(true);
    assert!(words.contains("ilk 2 KB"), "{words}");
}

#[test]
fn an_answer_of_github_stays_with_its_project() {
    use huddlemux_core::github::Overview;
    let mut a = App::new().0;
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    a.tab().chat.cwd = one.path().into();
    let _ = a.suite_act(Act::GithubTab(0));
    let of = a.automation_project(a.current());
    let answer = || {
        let found = Overview {
            issues: vec![huddlemux_core::github::Issue {
                number: 3,
                title: "iş".into(),
                state: "OPEN".into(),
                labels: Vec::new(),
                url: String::new(),
            }],
            ..Overview::default()
        };
        Act::GithubFor(of.clone(), Box::new(Act::GithubLoaded(Ok(found))))
    };
    let _ = a.suite_act(answer());
    let shown = |a: &App| a.extra.suite.github.data.issues.len();
    assert_eq!(shown(&a), 1);
    a.tab().chat.cwd = two.path().into();
    let tabs = a.tabs.len();
    let _ = a.suite_act(Act::GithubSolve(3, "Başka projenin işi".into()));
    assert_eq!(a.tabs.len(), tabs, "the row belongs to the other project");
    assert_eq!(shown(&a), 0);
    let _ = a.suite_act(answer());
    assert_eq!(shown(&a), 0);
}

#[test]
fn what_was_asked_in_one_project_is_not_shown_in_another() {
    use huddlemux_core::ops::{ServiceItem, Services};
    let mut a = App::new().0;
    let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    a.tab().chat.cwd = one.path().into();
    let _ = a.suite_act(Act::Open(DialogKind::Services));
    let from_one = a.answers_here();
    let web = || {
        Act::ServicesLoaded(Ok(Services {
            items: vec![ServiceItem {
                name: "web".into(),
                kind: "docker".into(),
                state: "running".into(),
                detail: String::new(),
            }],
            docker_silent: false,
        }))
    };
    let _ = a.update(from_one(web()));
    assert_eq!(a.extra.suite.pro.services.items.len(), 1);
    let _ = a.update(from_one(Act::DbDone(Ok("bir".into()))));
    a.tab().chat.cwd = two.path().into();
    // The button of the other computer does nothing here but ask anew.
    let _ = a.suite_act(Act::ServiceOp("web".into(), "stop".into()));
    assert!(a.extra.suite.pro.services.items.is_empty() && a.extra.suite.pro.services_busy);
    let _ = a.update(from_one(web()));
    assert!(a.extra.suite.pro.services.items.is_empty());
    assert!(!a.extra.suite.pro.services_busy, "nothing waits for ever");
    let _ = a.suite_act(Act::Open(DialogKind::Db));
    assert!(a.extra.suite.pro.db_output.is_empty());
}

#[test]
fn a_long_folder_is_shown_in_parts_and_a_cut_file_says_so() {
    use huddlemux_core::ops::FsEntry;
    let mut a = App::new().0;
    a.tab().chat.cwd = std::env::temp_dir();
    let _ = a.suite_act(Act::Open(DialogKind::Files));
    let key = a.extra.suite.fs_request.as_ref().unwrap().key;
    let all = (0..60).map(|n| FsEntry {
        path: format!("dosya{n:02}.txt"),
        is_dir: false,
        size: 1,
    });
    let _ = a.suite_act(Act::FsListed(key, Ok(all.collect())));
    let mut w = Window::of(Size::new(1280., 800.));
    let has = |w: &mut Window, a: &App, name: &str| w.texts(a).iter().any(|t| t.contains(name));
    assert!(has(&mut w, &a, "dosya39") && !has(&mut w, &a, "dosya40"));
    assert!(has(&mut w, &a, "20 öğe daha göster"));
    let _ = a.suite_act(Act::FsMore);
    assert!(has(&mut w, &a, "dosya59") && !has(&mut w, &a, "daha göster"));
    let _ = a.suite_act(Act::FsReadDone(
        key,
        "uzun.txt".into(),
        Ok("x".repeat(7000)),
    ));
    let _ = a.suite_act(Act::FsInject(key));
    assert!(a.current().draft.text().contains("devamı eklenmedi"));
}
