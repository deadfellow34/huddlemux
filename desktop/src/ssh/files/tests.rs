use super::*;
use crate::testing::{Window, run};
use iced::widget::text_editor::Content;
use std::{path::PathBuf, sync::Mutex};

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("ortak-far-files-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
    fn picture(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        image::RgbImage::new(6, 4).save(&path).unwrap();
        path
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
type Asked = Arc<Mutex<Vec<Value>>>;
/// A chat on another computer that writes down what it is asked. It has room for so many
/// bytes.
fn app(room: u64) -> (App, Asked) {
    let (mut a, _) = App::new();
    a.far("Ofis", "/srv/proje".into());
    let asked = Asked::default();
    let (keep, mut count) = (asked.clone(), 0);
    let pipe = Pipe::to(move |v| {
        if crate::ssh::stub::asks_place(&v) {
            return Ok(json!({}));
        }
        keep.lock().unwrap().push(v.clone());
        match v["op"].as_str().unwrap_or_default() {
            "new" => Ok(json!({"key":7})),
            "send" => Ok(json!({"revision":1,"active":true})),
            "queue-steer-v1" => Ok(json!({"delivery_id":v["delivery_id"]})),
            "queue" => Ok(json!({
                "identity": "p:codex:bir",
                "version": "111111111111111111111111",
                "serial": 1,
                "paused": false,
                "rows": [{"id": 1, "turn": v["turn"], "text": v["text"],"expected_files": v["expected_files"]}]
            })),
            "file" if v["file"].is_null() => {
                count += 1;
                Ok(json!({"file":format!("{count:024}")}))
            }
            "file" if v["at"].as_u64().is_some_and(|at| at >= room) => Err("Yer yok.".into()),
            "file" => Ok(json!({})),
            _ => Err("Bilinmiyor.".into()),
        }
    });
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().pipe = pipe;
    (a, asked)
}
/// Does the task, with all that the files ask for after it.
fn done(a: &mut App, task: Task<Msg>) {
    run(a, task, |m| match m {
        Msg::Picture(_) => true,
        Msg::Ssh(ui) => matches!(**ui, Ui::Brought(..)),
        _ => false,
    })
}
fn drop_in(a: &mut App, paths: &[PathBuf]) {
    let task = a.update(Msg::Dropped(paths.to_vec()));
    done(a, task)
}
fn write(a: &mut App, text: &str) {
    a.tab().draft = Content::with_text(text)
}
fn names(a: &App) -> Vec<String> {
    let shots = a.current().pictures.iter();
    shots.map(|s| s.file.name()).collect()
}
fn of<'a>(asked: &'a [Value], op: &str) -> Vec<&'a Value> {
    asked.iter().filter(|v| v["op"] == op).collect()
}

fn active_with_pictures(room: u64, live: bool) -> (App, Asked) {
    let (mut a, asked) = app(room);
    a.page = Page::Chat;
    a.width = crate::testing::WINDOW.width;
    a.height = crate::testing::WINDOW.height;
    a.left = false;
    a.ssh_offers(&["codex"]);
    let t = a.tab();
    t.chat.connection = Connection::Codex;
    t.chat.id = Some("bir".into());
    t.ssh.as_mut().unwrap().key = 7;
    (t.turn, t.busy) = (1, true);
    t.begin_attempt("Başla".into(), None);
    let space = t.ssh.as_ref().unwrap().space.clone();
    if live {
        a.ssh
            .links
            .get_mut(&space)
            .unwrap()
            .features
            .push("steer-images-v1".into());
    }
    steer_poll(&mut a, "ready", true);
    (a, asked)
}

fn steer_poll(a: &mut App, status: &str, active: bool) {
    let t = a.current();
    let s = t.ssh.as_ref().unwrap();
    let (space, id, turn, seq) = (s.space.clone(), t.id, t.turn, s.seq + 1);
    let mut response = json!({"reply":{"v":1,"revision":0,"active":active,"offset":0},
        "steering":status, "steer_serial":u64::from(status == "accepted")});
    if let Some(id) = t.followups.steered_id() {
        response["steer_delivery_id"] = json!(s.delivery.upload_ticket(id));
    }
    let task = a.ssh_reply(0, &space, id, turn, Op::Poll, Ok((seq, response)));
    let _ = crate::testing::answers(task);
}

#[test]
fn interrupt_two_ssh_photos_uploads_only_the_head_after_the_stop() {
    let f = Folder::new("interrupt-two");
    let (mut a, asked) = active_with_pictures(u64::MAX, false);
    let later = f.picture("second.png");
    for (name, path) in [("First", f.picture("first.png")), ("Second", later.clone())] {
        drop_in(&mut a, &[path]);
        write(&mut a, name);
        let t = a.tab();
        let msg = t.written();
        t.unload();
        t.draft = Content::default();
        t.followups.admit(msg, 1).unwrap();
        t.followups.show = true;
    }
    let mut w = Window::new();
    assert!(!w.texts(&a).iter().any(|s| s == "Yanıta ilet"));
    let click = w
        .clicked(&a, "Durdur ve gönder")
        .into_iter()
        .find(|m| matches!(m, Msg::Queue(crate::follow::Action::Interrupt(..))))
        .unwrap();
    let _ = crate::testing::answers(a.update(click));
    assert!(a.current().cancelled);
    assert_eq!(of(&asked.lock().unwrap(), "cancel").len(), 1);
    steer_poll(&mut a, "", true);
    assert!(!a.current().followups.ready);
    assert!(of(&asked.lock().unwrap(), "file").is_empty());
    steer_poll(&mut a, "", false);
    write(&mut a, "Unrelated draft");
    let task = a.go_on();
    assert!(a.current().brings() && !a.current().cancelled);
    let _ = crate::testing::answers(a.update(Msg::Queue(crate::follow::Action::Toggle)));
    assert!(a.current().followups.pending.is_none());
    assert!(of(&asked.lock().unwrap(), "queue").is_empty());
    done(&mut a, task);
    assert_eq!(a.current().draft.text(), "Unrelated draft");
    let rows = &a.current().followups;
    assert_eq!(rows.queue.rows().len(), 1);
    assert_eq!(crate::pictures::paths(rows.pictures(2)), [later]);
    let asked = asked.lock().unwrap();
    let sends = of(&asked, "send");
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0]["entry"], 1);
    assert_eq!(sends[0]["text"], "First");
    assert_eq!(sends[0]["files"], json!([format!("{:024}", 1)]));
    assert_eq!(of(&asked, "file")[0]["name"], "first.png");
}

#[test]
fn live_picture_ssh_row_is_preserved_if_the_upload_becomes_stale() {
    use crate::follow::Action;
    let f = Folder::new("steer-stale");
    for scenario in ["changed", "stopped", "finished"] {
        let (mut a, asked) = active_with_pictures(u64::MAX, true);
        let space = a.current().ssh.as_ref().unwrap().space.clone();
        a.ssh
            .links
            .get_mut(&space)
            .unwrap()
            .features
            .push("delivery-v1".into());
        let photo = f.picture("later.png");
        drop_in(&mut a, &[photo.clone(), f.picture("other.png")]);
        write(&mut a, "Later");
        let t = a.tab();
        let msg = t.written();
        t.unload();
        t.draft = Content::default();
        t.followups.admit(msg, 1).unwrap();
        t.followups.show = true;
        let mut w = Window::new();
        assert!(w.texts(&a).iter().any(|s| s == "Yanıta ilet"));
        if scenario == "changed" {
            std::fs::write(&photo, b"not a picture").unwrap();
        }
        let task = a.update(Msg::Queue(Action::Into(1)));
        assert!(a.current().followups.live_upload.is_some());
        if scenario == "stopped" {
            let _ = a.update(Msg::Cancel);
            assert!(a.current().cancelled);
            assert!(a.current().followups.live_upload.is_none());
        } else if scenario == "finished" {
            steer_poll(&mut a, "", false);
            assert!(a.current().followups.live_upload.is_none());
            assert!(
                a.current()
                    .ssh
                    .as_ref()
                    .unwrap()
                    .delivery
                    .label()
                    .starts_with('!')
            );
        }
        run(
            &mut a,
            task,
            |m| matches!(m, Msg::Ssh(ui) if matches!(**ui,Ui::Result(..))),
        );
        let t = a.current();
        assert!(t.followups.queue.paused);
        assert_eq!(t.followups.pictures(1).len(), 2);
        let asked = asked.lock().unwrap();
        assert!(of(&asked, "queue-steer-v1").is_empty());
        assert!(of(&asked, "file").is_empty());
    }
}

#[test]
fn live_picture_ssh_draft_stays_in_queue_until_agent_receipt() {
    let f = Folder::new("live-draft");
    for room in [u64::MAX, 0] {
        let (mut a, asked) = active_with_pictures(room, true);
        a.prefs.direct = true;
        drop_in(&mut a, &[f.picture("live.png")]);
        write(&mut a, "Bak");
        let task = a.update(Msg::Send);
        run(&mut a, task, |m| {
            matches!(m,Msg::Ssh(ui) if matches!(**ui,
            Ui::Result(_,_,_,_,Op::Queue,_) | Ui::Result(_,_,_,_,Op::Steer(_),Err(_))))
        });
        assert_eq!(a.current().followups.pictures(1).len(), 1);
        assert_eq!(a.current().followups.queue.rows().len(), 1);
        {
            let asked = asked.lock().unwrap();
            assert!(of(&asked, "cancel").is_empty() && of(&asked, "send").is_empty());
            assert!(of(&asked, "steer").is_empty());
            let live = of(&asked, "queue-steer-v1");
            if room == 0 {
                assert!(live.is_empty());
                assert!(a.current().followups.queue.paused);
                continue;
            }
            assert_eq!(live.len(), 1);
            assert_eq!(live[0]["text"], "Bak");
            assert_eq!(live[0]["files"], json!([format!("{:024}", 1)]));
        }
        steer_poll(&mut a, "accepted", true);
        let t = a.current();
        assert!(t.busy && !t.cancelled && t.followups.queue.rows().is_empty());
        assert!(t.followups.pictures(1).is_empty());
        let asked = asked.lock().unwrap();
        let calls = of(&asked, "queue");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0]["change"], "add");
        assert_eq!(calls[0]["expected_files"], 1);
        assert!(calls[0].get("files").is_none());
    }
}

#[test]
fn a_recovery_click_during_a_queue_add_keeps_the_submitted_prefix_intact() {
    use crate::follow::Action;
    for action in [Action::Add, Action::AddLive] {
        let (mut a, _asked) = active_with_pictures(u64::MAX, true);
        a.tab().recover_held("Önceki".into());
        write(&mut a, "Sıraya");
        let task = a.ssh_follow(action);
        assert!(matches!(
            a.current().followups.pending,
            Some(Action::Add | Action::AddLive)
        ));
        let id = a.current().id;
        let _ = a.update(Msg::After(crate::held::Act::Back(id)));
        assert_eq!(a.current().draft.text(), "Sıraya");
        run(
            &mut a,
            task,
            |msg| matches!(msg, Msg::Ssh(ui) if matches!(**ui, Ui::Result(_, _, _, _, Op::Queue, _))),
        );
        let t = a.current();
        assert!(t.draft.is_empty() && t.followups.pending.is_none());
        assert_eq!(t.followups.queue.rows()[0].text, "Sıraya");
        assert!(t.held_recovered());
        let _ = a.update(Msg::After(crate::held::Act::Back(id)));
        assert_eq!(a.current().draft.text(), "Önceki");
    }
}

#[test]
fn a_recovery_click_during_upload_keeps_the_card_for_after_the_send() {
    recover_during_upload(false);
}

#[test]
fn a_late_ssh_failure_during_upload_keeps_the_card_for_after_the_send() {
    recover_during_upload(true);
}

fn recover_during_upload(automatic: bool) {
    let f = Folder::new(if automatic {
        "recovery-late"
    } else {
        "recovery-send"
    });
    let (mut a, asked) = app(u64::MAX);
    let old = f.picture("old.png");
    let previous = Message {
        text: "Önceki".into(),
        pictures: crate::pictures::kept(vec![old.clone()]),
    };
    let mut request = json!({"op":"send"});
    if automatic {
        let d = &mut a.tab().ssh.as_mut().unwrap().delivery;
        d.issue(&mut request, false).unwrap();
        d.recover = Some(previous);
    } else {
        a.tab().recover_held(previous);
    }
    drop_in(&mut a, &[f.picture("new.png")]);
    write(&mut a, "Yeni");
    let task = a.update(Msg::Send);
    assert!(a.current().brings());
    let id = a.current().id;
    if automatic {
        let t = a.current();
        let s = t.ssh.as_ref().unwrap();
        let failed =
            json!({"delivery_id":request["delivery_id"], "delivery":"unknown", "state":"failed"});
        let receipt = Ui::Result(
            0,
            s.space.clone(),
            id,
            t.turn,
            Op::Receipt,
            Ok((s.seq + 1, failed)),
        );
        let _ = a.update(message(receipt));
    } else {
        let _ = a.update(Msg::After(crate::held::Act::Back(id)));
    }
    assert_eq!(a.current().draft.text(), "Yeni");
    assert_eq!(names(&a), ["new.png"]);
    assert!(
        !Window::new()
            .texts(&a)
            .iter()
            .any(|s| s.contains("Kutuya yaz"))
    );
    done(&mut a, task);
    assert!(a.current().busy && a.current().draft.is_empty() && a.current().pictures.is_empty());
    assert!(a.current().held_recovered());
    assert_eq!(of(&asked.lock().unwrap(), "send")[0]["text"], "Yeni");
    assert!(
        Window::new()
            .texts(&a)
            .iter()
            .any(|s| s.contains("Kutuya yaz"))
    );
    let _ = a.update(Msg::After(crate::held::Act::Back(id)));
    assert_eq!(a.current().draft.text(), "Önceki");
    assert_eq!(crate::pictures::paths(&a.current().pictures), [old]);
}

#[test]
fn the_message_follows_its_files() {
    let f = Folder::new("send");
    let (mut a, asked) = app(u64::MAX);
    let bytes: Vec<u8> = (0..200_000u32).map(|n| n as u8).collect();
    let picture = f.picture("ekran.png");
    let paths = [picture.clone(), f.file("iş planı.pdf", &bytes)];
    drop_in(&mut a, &paths);
    assert_eq!(names(&a), ["ekran.png", "iş planı.pdf"]);
    assert!(a.current().error.is_empty() && asked.lock().unwrap().is_empty());
    write(&mut a, "Bunlara bak");
    let task = a.update(Msg::Send);
    // Until they are there nothing is sent, and what waits stays as it is.
    assert!(a.current().makes() && !a.current().busy);
    let _ = a.update(Msg::TypeOn("x".into()));
    // Neither do words that would go below it: they would be lost with the box.
    use crate::quote::Act as Quote;
    let _ = a.update(Quote::Marked(a.current().id, Some("Bir cümle".into())).into());
    let _ = a.update(Quote::Add.into());
    let _ = a.update(Msg::AddFinding("Bir bulgu".into()));
    assert_eq!(a.current().draft.text().trim(), "Bunlara bak");
    assert!(a.toast.is_some() && a.marked().is_some());
    let mut w = Window::new();
    let texts = w.texts(&a);
    let told = |t: &String| t.starts_with("Dosyalar uzak bilgisayara gönderiliyor…");
    assert!(texts.iter().any(told), "{texts:?}");
    done(&mut a, task);
    let t = a.current();
    assert!(t.busy && !t.makes() && t.pictures.is_empty() && t.draft.is_empty());
    assert!(t.ssh.as_ref().unwrap().files.is_empty());
    let sent = t.docs.iter().find(|d| d.user).unwrap();
    assert_eq!((sent.raw.as_str(), sent.pictures.len()), ("Bunlara bak", 2));
    let asked = asked.lock().unwrap();
    let files = of(&asked, "file");
    assert!(files.iter().all(|v| v["project"] == "proje"));
    let begun: Vec<_> = files.iter().filter(|v| v["name"].is_string()).collect();
    assert_eq!(begun[1]["name"], "iş planı.pdf");
    assert_eq!(begun[1]["size"], 200_000);
    // All of it, in pieces that follow each other.
    let second = format!("{:024}", 2);
    let mut at = 0;
    for piece in files.iter().filter(|v| v["file"] == *second) {
        assert_eq!(piece["at"], at);
        let data = piece["data"].as_str().unwrap();
        let end = at + data.trim_end_matches('=').len() * 3 / 4;
        assert!(data == encode(&bytes[at..end]), "the piece at {at}");
        at = end
    }
    assert_eq!(at, bytes.len());
    let sent = of(&asked, "send")[0];
    assert_eq!(sent["text"], "Bunlara bak");
    assert_eq!(sent["files"], json!([format!("{:024}", 1), second]));
    assert_eq!(asked.last().unwrap()["op"], "send");
}

#[test]
fn an_edited_ssh_message_uploads_the_new_picture_to_the_same_project() {
    let f = Folder::new("edit-sent");
    let (mut a, asked) = app(u64::MAX);
    let old = a.current().id;
    a.tab()
        .add_doc(crate::app::Doc::new(true, "Buna bak".into()));
    let _ = a.update(crate::branch::Act::From(0, true).into());
    let tab = a.current().id;
    assert_ne!(tab, old);
    assert!(a.current().ssh.is_some());
    let task = a.update(crate::pictures::Act::Picked(tab, vec![f.picture("yeni.png")]).into());
    done(&mut a, task);
    assert_eq!(names(&a), ["yeni.png"]);
    let task = a.update(Msg::Send);
    done(&mut a, task);

    let asked = asked.lock().unwrap();
    let files = of(&asked, "file");
    assert_eq!(files[0]["name"], "yeni.png");
    assert_eq!(files[0]["project"], "proje");
    let sent = of(&asked, "send");
    assert_eq!(sent[0]["text"], "Buna bak");
    assert_eq!(sent[0]["files"], json!([format!("{:024}", 1)]));
    let first = a.tabs.iter().find(|t| t.id == old).unwrap();
    assert!(first.docs[0].pictures.is_empty());
}

#[test]
fn what_does_not_get_there_stays_in_the_box() {
    let f = Folder::new("fails");
    let (mut a, asked) = app(FIRST as u64);
    drop_in(&mut a, &[f.file("a.zip", &[7; 100_000])]);
    write(&mut a, "Aç");
    let task = a.update(Msg::Send);
    done(&mut a, task);
    let t = a.current();
    assert!(!t.busy && !t.makes() && t.docs.is_empty());
    assert_eq!(
        (names(&a), t.draft.text().trim()),
        (vec!["a.zip".into()], "Aç")
    );
    assert!(
        t.error.starts_with("Yer yok. Mesajın gönderilmedi"),
        "{}",
        t.error
    );
    {
        let asked = asked.lock().unwrap();
        assert!(of(&asked, "send").is_empty());
        assert_eq!(
            asked.last().unwrap()["drop"],
            true,
            "half a file is of no use"
        );
    }
    // One that is gone is told before anything goes.
    asked.lock().unwrap().clear();
    fs::remove_file(f.0.join("a.zip")).unwrap();
    let task = a.update(Msg::Send);
    done(&mut a, task);
    assert!(a.current().error.starts_with("a.zip okunamadı."));
    assert!(asked.lock().unwrap().is_empty());
}

#[test]
fn stop_gives_the_message_back() {
    let f = Folder::new("stop");
    let (mut a, asked) = app(u64::MAX);
    drop_in(&mut a, &[f.file("a.zip", &[7; 1000])]);
    write(&mut a, "Aç");
    let task = a.update(Msg::Send);
    let _ = a.update(Msg::Cancel);
    assert!(!a.current().makes());
    done(&mut a, task);
    let t = a.current();
    assert!(!t.busy && t.error.is_empty() && t.pictures.len() == 1);
    assert_eq!(t.draft.text().trim(), "Aç");
    assert!(of(&asked.lock().unwrap(), "send").is_empty());
}

#[test]
fn the_message_goes_also_behind_another_chat() {
    let f = Folder::new("behind");
    let (mut a, _asked) = app(u64::MAX);
    drop_in(&mut a, &[f.file("a.txt", b"a")]);
    let task = a.update(Msg::Send);
    let first = a.current().id;
    let _ = a.update(Msg::New(Connection::Claude));
    let open = a.current().id;
    assert_ne!(first, open);
    write(&mut a, "Yarım");
    done(&mut a, task);
    let t = a.tabs.iter().find(|t| t.id == first).unwrap();
    assert!(t.busy && t.pictures.is_empty());
    let sent = t.docs.iter().find(|d| d.user).unwrap();
    assert_eq!(sent.raw, "Ekteki dosyaya bak.", "a file alone is a message");
    assert_eq!(a.current().id, open);
    assert_eq!(a.current().draft.text().trim(), "Yarım");
}

#[test]
fn the_message_waits_while_the_other_computer_is_asked_something_else() {
    let f = Folder::new("asked");
    type Set = fn(&mut Tab, bool);
    let asks: [(Set, &str); 3] = [
        (|t, on| t.ssh.as_mut().unwrap().working = on, "Süren"),
        (|t, on| t.loading = on, "Süren"),
        (|t, on| t.approval = on.then(question), "Bekleyen"),
    ];
    for (asked_for, why) in asks {
        let (mut a, asked) = app(u64::MAX);
        drop_in(&mut a, &[f.file("a.txt", b"a")]);
        write(&mut a, "Bak");
        let task = a.update(Msg::Send);
        asked_for(a.tab(), true);
        done(&mut a, task);
        // It is there and waits, and the box says so.
        let t = a.current();
        assert!(!t.busy && t.makes() && t.error.is_empty() && t.pictures.len() == 1);
        let words = t.brings_words().unwrap();
        assert!(
            words.starts_with(&format!("Dosyalar hazır. {why}")),
            "{words}"
        );
        assert!(of(&asked.lock().unwrap(), "send").is_empty());
        asked_for(a.tab(), false);
        let task = a.update(Msg::Tick);
        assert!(a.current().busy && a.current().pictures.is_empty());
        done(&mut a, task);
        let asked = asked.lock().unwrap();
        assert_eq!(
            of(&asked, "send")[0]["files"],
            json!([format!("{:024}", 1)])
        );
        let begun = of(&asked, "file")
            .iter()
            .filter(|v| v["name"].is_string())
            .count();
        assert_eq!(begun, 1, "nothing goes twice");
    }
}
fn question() -> (u64, crate::work::Approval) {
    let action = crate::work::Action::Remote("a".repeat(24));
    let (title, detail) = ("SSH · Komut".into(), "ls".into());
    (
        1,
        crate::work::Approval {
            title,
            detail,
            action,
        },
    )
}

#[test]
fn a_message_that_cannot_go_after_its_files_comes_back() {
    let f = Folder::new("back");
    type End = fn(&mut App, &str);
    let ends: [(End, &str); 2] = [
        (
            |a, _| a.tab().ssh.as_mut().unwrap().lost = true,
            "Bağlantı kesildi. Mesajın",
        ),
        (
            |a, space| a.ssh.links.get_mut(space).unwrap().write = false,
            "Mesaj göndermek için önce",
        ),
    ];
    for (end, why) in ends {
        let (mut a, _asked) = app(u64::MAX);
        drop_in(&mut a, &[f.file("a.txt", b"a")]);
        write(&mut a, "Bak");
        let task = a.update(Msg::Send);
        a.tab().loading = true;
        done(&mut a, task);
        let far = a.current().ssh.as_ref().unwrap();
        let (first, space) = (a.current().id, far.space.clone());
        end(&mut a, &space);
        a.tab().loading = false;
        a.tabs
            .push(Tab::new(99, a.current().chat.clone(), "Başka".into()));
        a.active = a.tabs.len() - 1;
        let _ = a.update(Msg::Tick);
        let t = a.tabs.iter().find(|t| t.id == first).unwrap();
        assert!(!t.busy && !t.makes() && t.unread, "{why}");
        assert!(t.error.starts_with(why), "{}", t.error);
        assert_eq!((t.pictures.len(), t.draft.text().trim()), (1, "Bak"));
    }
}

#[test]
fn enter_waits_for_a_drop_before_uploading_the_ssh_message() {
    let f = Folder::new("late");
    let (mut a, _asked) = app(u64::MAX);
    drop_in(&mut a, &[f.file("a.pdf", b"a")]);
    let late = a.update(Msg::Dropped(vec![f.file("b.pdf", b"b")]));
    write(&mut a, "Bak");
    let task = a.update(Msg::Send);
    done(&mut a, task);
    assert!(!a.current().busy && !a.current().makes());
    assert_eq!(names(&a), ["a.pdf"]);
    done(&mut a, late);
    assert!(a.current().busy);
    let sent = a.current().docs.iter().find(|d| d.user).unwrap();
    assert_eq!(sent.pictures.len(), 2);
    assert!(names(&a).is_empty());
}

#[test]
fn a_closed_chat_comes_back_with_a_message_that_can_be_sent() {
    let f = Folder::new("closed");
    for early in [true, false] {
        let (mut a, asked) = app(u64::MAX);
        drop_in(&mut a, &[f.file("a.txt", b"a")]);
        write(&mut a, "Bak");
        let id = a.current().id;
        let mut task = Some(a.update(Msg::Send));
        let _ = a.update(Msg::Close(0));
        if !early {
            done(&mut a, task.take().unwrap())
        }
        Window::new().click(&mut a, "Geri al");
        if let Some(task) = task {
            done(&mut a, task)
        }
        let t = a.current();
        assert!(t.id == id && !t.makes() && !t.busy);
        assert_eq!(
            (names(&a), t.draft.text().trim()),
            (vec!["a.txt".into()], "Bak")
        );
        assert!(of(&asked.lock().unwrap(), "send").is_empty());
    }
}

#[test]
fn a_choice_during_the_way_of_the_files_is_not_lost() {
    use huddlemux_core::connection::Profile;
    let f = Folder::new("choice");
    let (mut a, asked) = app(u64::MAX);
    let bin = Profile::Antigravity.bin();
    for link in a.ssh.links.values_mut() {
        link.providers = json!([{"bin":bin,"installed":true}])
    }
    a.tab().chat.connection = Connection::LocalAcp(Profile::Antigravity);
    drop_in(&mut a, &[f.file("a.txt", b"a")]);
    write(&mut a, "Bak");
    let task = a.update(Msg::Send);
    let _ = a.update(Msg::Pick("model".into(), "hızlı".into()));
    let t = a.current();
    assert_eq!(t.picked("model"), Some("hızlı"));
    // The message goes as it was when Enter was pressed, and the box says so.
    assert!(t.brings_words().unwrap().contains("sonraki mesajda"));
    // The choices can still be loaded, and the message waits for that too.
    let load = a.update(Msg::Start(Command::Open(false)));
    done(&mut a, task);
    done(&mut a, load);
    assert!(a.current().busy && a.current().makes());
    let task = a.far_ends();
    done(&mut a, task);
    let task = a.update(Msg::Tick);
    done(&mut a, task);
    let t = a.current();
    assert!(t.busy && !t.makes() && t.picked("model").is_some());
    let end = a.far_ends();
    done(&mut a, end);
    let task = a.update(Msg::Tick);
    done(&mut a, task);
    assert!(a.current().picked("model").is_none());
    let asked = asked.lock().unwrap();
    let ops: Vec<_> = asked.iter().filter_map(|v| v["op"].as_str()).collect();
    let place = |op| ops.iter().position(|o| *o == op).unwrap();
    let order = [place("load"), place("send"), place("configure")];
    assert!(order.is_sorted(), "{ops:?}");
}

#[test]
fn an_older_ortak_there_says_what_to_do() {
    let f = Folder::new("old");
    let (mut a, _) = App::new();
    a.far_from("Ofis", "/srv/proje".into(), true);
    write(&mut a, "Bak");
    let ways = [
        Msg::Attach(false),
        Msg::Dropped(vec![f.picture("a.png")]),
        Msg::Dropped(vec![f.file("a.txt", b"a")]),
    ];
    for way in ways {
        a.tab().error.clear();
        let task = a.update(way);
        done(&mut a, task);
        let told = "Uzak bilgisayardaki Huddlemux (0.9.3) dosya alamıyor. Orada güncelle.";
        assert_eq!(a.current().error, told);
        assert!(a.current().pictures.is_empty());
        assert_eq!(a.current().draft.text().trim(), "Bak");
    }
    let takes = |features| lacks(&json!({"version":"0.12.0","features":features})).is_none();
    assert!(takes(json!(["list", "files"])) && !takes(json!(["list"])));
}

#[test]
fn a_message_with_files_waits_in_the_remote_queue_and_sends_after_the_turn() {
    let f = Folder::new("queue");
    let (mut a, asked) = app(u64::MAX);
    let t = a.tab();
    t.chat.id = Some("bir".into());
    t.ssh.as_mut().unwrap().key = 7;
    t.busy = true;
    t.begin_attempt("Başla".into(), None);
    drop_in(&mut a, &[f.file("a.txt", b"merhaba")]);
    write(&mut a, "Sonra");
    let task = a.update(Msg::Send);
    run(
        &mut a,
        task,
        |m| matches!(m, Msg::Ssh(ui) if matches!(**ui, Ui::Result(..))),
    );
    let t = a.current();
    assert!(t.error.is_empty(), "{}", t.error);
    assert!(t.pictures.is_empty() && t.draft.text().trim().is_empty());
    assert_eq!(t.followups.queue.rows().len(), 1);
    assert_eq!(t.followups.pictures(1).len(), 1);
    // The running turn finishes and the queued message uploads its file and sends with claim.
    a.tab().busy = false;
    let task = a.dequeue();
    assert!(a.current().brings());
    done(&mut a, task);
    assert!(!a.current().brings() && a.current().busy);
    assert!(a.current().followups.queue.rows().is_empty());
    let asked = asked.lock().unwrap();
    let sends = of(&asked, "send");
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0]["text"], "Sonra");
    assert_eq!(sends[0]["entry"], 1);
    assert_eq!(sends[0]["files"].as_array().unwrap().len(), 1);
}

#[test]
fn a_queued_remote_message_keeps_its_files_when_upload_fails() {
    let f = Folder::new("queue-fail");
    let (mut a, _asked) = app(0);
    let t = a.tab();
    t.chat.id = Some("bir".into());
    t.ssh.as_mut().unwrap().key = 7;
    t.busy = true;
    t.begin_attempt("Başla".into(), None);
    drop_in(&mut a, &[f.file("a.txt", b"merhaba")]);
    write(&mut a, "Sonra");
    let task = a.update(Msg::Send);
    run(
        &mut a,
        task,
        |m| matches!(m, Msg::Ssh(ui) if matches!(**ui, Ui::Result(..))),
    );
    a.tab().busy = false;
    let task = a.dequeue();
    run(
        &mut a,
        task,
        |m| matches!(m, Msg::Ssh(ui) if matches!(**ui, Ui::Brought(..))),
    );
    let t = a.current();
    assert!(!t.busy && !t.brings());
    assert!(t.error.contains("Mesajın sırada bekliyor"));
    assert!(t.followups.queue.paused);
    assert_eq!(t.followups.queue.rows().len(), 1);
    assert_eq!(t.followups.pictures(1).len(), 1);
}

#[test]
fn every_kind_of_file_is_taken_within_bounds() {
    let f = Folder::new("kinds");
    let (mut a, _asked) = app(u64::MAX);
    let large = f.file("film.mkv", b"");
    let file = File::options().write(true).open(&large).unwrap();
    file.set_len(LARGEST + 1).unwrap();
    let told = open(&large).unwrap_err();
    assert!(told.starts_with("film.mkv çok büyük.") && told.contains("32 MB"));
    file.set_len(LARGEST).unwrap();
    assert!(open(&large).is_ok_and(|p| !p.known()));
    assert!(open(&f.0).unwrap_err().contains("bir klasör"));
    assert!(
        open(&f.0.join("yok.pdf"))
            .unwrap_err()
            .contains("okunamadı")
    );
    // The name of a picture that has none in it.
    assert!(open(&f.file("a.png", b"Metin")).is_err());
    assert!(open(&f.picture("b.png")).unwrap().known());
    let many: Vec<_> = (0..12).map(|n| f.file(&format!("{n}.txt"), b"a")).collect();
    drop_in(&mut a, &many);
    let t = a.current();
    assert_eq!(t.pictures.len(), 10);
    assert!(t.error.contains("en çok 10 dosya"), "{}", t.error);
    let mut w = Window::new();
    assert!(w.texts(&a).iter().any(|t| t == "TXT"));
    // It is no picture that could be shown large.
    let _ = a.update(crate::pictures::Act::Show(crate::pictures::Source::Box, 0).into());
    assert!(a.current().viewer.is_none());
}

#[test]
fn pieces_follow_the_speed_of_the_line() {
    let after = |piece, ms| next(piece, Duration::from_millis(ms));
    assert_eq!(after(FIRST, 80), 2 * FIRST);
    assert_eq!(after(FIRST, 900), FIRST);
    assert_eq!(after(FIRST, 4000), FIRST / 2);
    assert_eq!(after(PIECE, 10), PIECE);
    assert_eq!(after(FIRST / 4, 9000), FIRST / 4);
}
#[test]
fn what_is_added_while_the_queue_is_saved_stays_for_the_next_message() {
    let (mut a, _asked) = app(u64::MAX);
    let mut goes = |now: &str, later: bool| {
        write(&mut a, "İlk mesaj");
        a.tab().along = crate::along::sample("Neden iki?");
        let whole = a.current().written().text;
        a.tab().followups.typing = "İlk mesaj".into();
        write(&mut a, now);
        if later {
            let key = a.current().along.written().next().unwrap().key;
            let _ = a.update(crate::along::Act::Drop(key).into());
            a.tab().along = crate::along::sample("Sonradan");
        }
        a.tab().queued_there(&whole);
        let t = a.current();
        (t.draft.text().trim_end().to_owned(), t.along.is_empty())
    };
    assert_eq!(goes("İlk mesaj", false), (String::new(), true));
    assert_eq!(
        goes("İlk mesaj\nbir de bu", false),
        ("bir de bu".into(), true)
    );
    assert_eq!(goes("Başka söz", true), ("Başka söz".into(), false));
}
/// A message with a file that has waited for a terminal over there, and what is typed now.
fn waits(a: &mut App, f: &Folder) -> Task<Msg> {
    drop_in(a, &[f.file("not.txt", b"iki")]);
    write(a, "Buna bak");
    a.tab().hold();
    write(a, "Sonraki");
    assert!(a.current().pictures.is_empty());
    a.let_go()
}
#[test]
fn a_message_that_has_waited_brings_its_files_and_leaves_the_box() {
    let f = Folder::new("held");
    let (mut a, asked) = app(u64::MAX);
    let task = waits(&mut a, &f);
    assert!(a.current().brings() && a.current().held.is_some());
    done(&mut a, task);
    let t = a.current();
    assert!(t.busy && t.held.is_none() && !t.brings());
    assert_eq!(t.draft.text().trim_end(), "Sonraki");
    let asked = asked.lock().unwrap();
    assert_eq!(of(&asked, "send").len(), 1);
}
#[test]
fn a_message_that_has_waited_is_not_lost_with_its_files() {
    let f = Folder::new("held-lost");
    // They do not fit there.
    let (mut a, asked) = app(0);
    let task = waits(&mut a, &f);
    done(&mut a, task);
    let stays = |a: &App| {
        let t = a.current();
        let held = t.held.as_ref().unwrap();
        assert!(!t.busy && !t.brings() && t.draft.text().trim_end() == "Sonraki");
        assert_eq!(held.message.pictures.len(), 1);
        assert!(crate::keep::written(t).contains("Buna bak"));
        held.message.text == "Buna bak"
    };
    assert!(stays(&a) && a.current().error.starts_with("Yer yok."));
    assert!(of(&asked.lock().unwrap(), "send").is_empty());
    // It does not try again by itself.
    let _ = a.let_go();
    assert!(!a.current().brings());
    // The user stops it on the way.
    let (mut a, _) = app(u64::MAX);
    let _ = waits(&mut a, &f);
    let _ = a.update(Msg::Cancel);
    assert!(stays(&a));
}

#[test]
fn replacing_a_queued_file_stops_before_the_first_upload_request() {
    let folder = Folder::new("queue-changed");
    let (mut a, asked) = app(u64::MAX);
    let t = a.tab();
    t.chat.id = Some("bir".into());
    t.ssh.as_mut().unwrap().key = 7;
    t.busy = true;
    t.begin_attempt("Başla".into(), None);
    let path = folder.file("document.txt", b"first");
    drop_in(&mut a, std::slice::from_ref(&path));
    write(&mut a, "Sonra");
    let task = a.update(Msg::Send);
    run(
        &mut a,
        task,
        |m| matches!(m, Msg::Ssh(ui) if matches!(**ui, Ui::Result(..))),
    );
    fs::write(&path, b"replacement").unwrap();
    a.tab().busy = false;
    let task = a.dequeue();
    run(
        &mut a,
        task,
        |m| matches!(m, Msg::Ssh(ui) if matches!(**ui, Ui::Brought(..))),
    );
    assert!(
        a.current().error.contains("document.txt değişti"),
        "{}",
        a.current().error
    );
    assert!(a.current().followups.queue.paused);
    assert_eq!(a.current().followups.pictures(1).len(), 1);
    let requests = asked.lock().unwrap();
    assert!(of(&requests, "file").is_empty());
    assert!(of(&requests, "send").is_empty());
}
