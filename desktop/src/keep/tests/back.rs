//! What comes back, and what is told when something is missing.
use super::*;
use crate::{keep::back::Look, testing::Window};
use huddlemux_core::picture::Picture;

const HERE: Look = Look {
    folder: true,
    held: false,
};
/// Two chats that were sent and one that was not; the second is in front.
fn three(home: &Home) -> App {
    let mut a = start(home);
    open(&mut a, Connection::Codex, "kargo");
    write_in(&mut a, "kargo taslağı");
    open(&mut a, Connection::Codex, "rapor");
    open(&mut a, Connection::Claude, "");
    write_in(&mut a, "yeni taslak");
    a.active = 2;
    again(a, home)
}
fn asleep(a: &App) -> Vec<&str> {
    let t = a.tabs.iter().filter(|t| a.keep.asleep.contains(&t.id));
    t.map(|t| t.chat.id.as_deref().unwrap()).collect()
}
fn toast(a: &App) -> String {
    a.toast.as_ref().map_or(String::new(), |t| format!("{t:?}"))
}
/// Presses the button of the message over the page.
fn undo(a: &mut App) {
    let _ = a.update(Msg::ToastAction);
}

#[test]
fn a_held_message_and_a_full_draft_survive_reopening_without_sending() {
    let home = Home::new("held-draft");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "held");
    write_in(&mut a, "first");
    a.tab().hold();
    let fresh = "a".repeat(file::TEXT - 6);
    write_in(&mut a, &fresh);
    let mut a = again(a, &home);
    assert_eq!(a.current().draft.text().len(), fresh.len());
    assert_eq!(a.current().draft.text(), fresh);
    a.tab()
        .held_hears(huddlemux_core::archive::follow::State::Runs);
    assert!(!a.any_held(), "a later terminal turn must not release it");
    let _ = a.keeping_box(|app| {
        app.tab().turn += 1;
        Task::none()
    });
    assert!(
        a.current().held.is_some(),
        "an unrelated turn cannot consume it"
    );
    let id = a.current().id;
    let _ = a.held_act(crate::held::Act::Back(id));
    assert!(a.current().held.is_some());
    assert_eq!(a.current().draft.text(), fresh);
    write_in(&mut a, "");
    let _ = a.held_act(crate::held::Act::Back(id));
    assert_eq!(a.current().draft.text(), "first");
    assert!(a.current().held.is_none());
}

#[test]
fn a_held_message_does_not_displace_a_new_attachment_after_reopening() {
    let home = Home::new("held-files");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "held");
    let paths: Vec<_> = (0..huddlemux_core::picture::MOST)
        .map(|i| home.0.join(format!("held-{i}.png")))
        .collect();
    a.tab().pictures = pictures::kept(paths.clone());
    write_in(&mut a, "first");
    a.tab().hold();
    let new = home.0.join("new.png");
    a.tab().pictures = pictures::kept(vec![new.clone()]);
    write_in(&mut a, "second");
    let a = again(a, &home);
    let a = again(a, &home);
    let t = a.current();
    assert_eq!(pictures::paths(&t.pictures), [new]);
    assert_eq!(
        pictures::paths(&t.held.as_ref().unwrap().message.pictures),
        paths
    );
    assert_eq!(t.draft.text(), "second");
    assert!(!a.any_held());
}

#[test]
fn an_unconfirmed_message_and_a_draft_with_the_same_words_keep_their_own_files() {
    for changed in [false, true] {
        let home = Home::new("unanswered-files");
        let mut a = start(&home);
        open(&mut a, Connection::Codex, "kargo");
        let first = home.0.join("first.png");
        let later = if changed {
            home.0.join("second.png")
        } else {
            first.clone()
        };
        send(&mut a, "Eke bak");
        a.tab().docs[0].hold(pictures::kept(vec![first.clone()]));
        a.tab().pictures = pictures::kept(vec![later.clone()]);
        write_in(&mut a, "Eke bak");
        let a = again(a, &home);
        let t = a.current();
        assert_eq!(t.draft.text(), "Eke bak");
        assert_eq!(pictures::paths(&t.pictures), [later]);
        if changed {
            assert_eq!(waiting(t), ["Eke bak"]);
            assert_eq!(pictures::paths(t.followups.pictures(1)), [first]);
            assert!(t.followups.queue.paused && !t.followups.ready);
        } else {
            assert!(waiting(t).is_empty());
        }
    }
}

#[test]
fn an_unconfirmed_message_beside_a_full_queue_never_truncates_the_new_draft() {
    let home = Home::new("unanswered-full");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    send(&mut a, "İlk mesaj");
    queue(&mut a, &["Bekleyen"; file::WAITING]);
    let fresh = "y".repeat(file::TEXT);
    write_in(&mut a, &fresh);
    let a = again(a, &home);
    let t = a.current();
    assert_eq!(waiting(t), ["Bekleyen"; file::WAITING]);
    assert_eq!(t.draft.text().matches('y').count(), file::TEXT);
    assert_eq!(
        t.held.as_ref().map(|held| held.message.text.as_str()),
        Some("İlk mesaj")
    );
    assert!(!a.any_held());
}

#[test]
fn an_unconfirmed_message_survives_an_occupied_recovery_card_and_full_draft() {
    for remote in [false, true] {
        let home = Home::new("recovery-overflow");
        let open_far = |a: &mut App| {
            a.far("Ofis", "/srv/proje".into());
            a.tab().chat.id = Some("uzak".into());
            look(a);
        };
        let mut a = start(&home);
        if remote {
            open_far(&mut a);
        } else {
            open(&mut a, Connection::Codex, "yerel");
        }
        let path = |n: usize| home.0.join(format!("{n}.png"));
        a.tab().recover_held(crate::worker::Message {
            text: "Önceki".into(),
            pictures: pictures::kept(vec![path(1)]),
        });
        send(&mut a, "Onaysız");
        a.tab().docs[0].hold(pictures::kept(vec![path(2)]));
        if remote {
            a.tab().ssh.as_mut().unwrap().starting = true;
        } else {
            queue(&mut a, &["Bekleyen"; file::WAITING]);
        }
        let full = "x".repeat(file::TEXT);
        a.tab().pictures = pictures::kept(vec![path(3)]);
        write_in(&mut a, &full);
        for _ in 0..2 {
            a = again(a, &home);
            if remote {
                open_far(&mut a);
            } else {
                assert_eq!(waiting(a.current()), ["Bekleyen"; file::WAITING]);
            }
            assert_eq!(a.current().draft.text().matches('x').count(), file::TEXT);
            assert_eq!(pictures::paths(&a.current().pictures), [path(3)]);
            assert!(!a.any_held());
        }
        let id = a.current().id;
        for (n, text) in [(1, "Önceki"), (2, "Onaysız")] {
            a.tab().pictures.clear();
            write_in(&mut a, "");
            let _ = a.held_act(crate::held::Act::Back(id));
            assert_eq!(a.current().draft.text(), text);
            assert_eq!(pictures::paths(&a.current().pictures), [path(n)]);
        }
        assert!(a.current().held.is_none());
    }
}

#[test]
fn recovery_cards_keep_their_click_order_and_read_their_images() {
    for restart in [false, true] {
        click_recovery_cards(restart);
    }
}

fn click_recovery_cards(restart: bool) {
    let home = Home::new("recovery-order");
    let mut a = start(&home);
    let path = |n: usize| home.0.join(format!("{n}.png"));
    for (n, text) in [(1, "Bir"), (2, "İki")] {
        image::RgbImage::new(3, 3).save(path(n)).unwrap();
        a.tab().recover_held(crate::worker::Message {
            text: text.into(),
            pictures: pictures::kept(vec![path(n)]),
        });
    }
    image::RgbImage::new(3, 3).save(path(3)).unwrap();
    a.tab().pictures = pictures::kept(vec![path(3)]);
    write_in(&mut a, "Taslak");
    let mut a = again(a, &home);
    for (n, text) in ["Bir\n\nTaslak", "Bir\n\nİki\n\nTaslak"]
        .into_iter()
        .enumerate()
    {
        if n == 1 && restart {
            a = again(a, &home);
        }
        let id = a.current().id;
        let task = a.held_act(crate::held::Act::Back(id));
        run(&mut a, task, |msg| matches!(msg, Msg::Picture(_)));
        assert_eq!(a.current().draft.text(), text);
    }
    let t = a.current();
    assert_eq!(pictures::paths(&t.pictures), [path(1), path(2), path(3)]);
    assert!(t.pictures.iter().all(|s| s.drawn()));
    assert!(t.held.is_none() && !t.busy && waiting(t).is_empty());
}

#[test]
fn absent_or_stale_recovery_boundaries_never_reorder_a_saved_draft() {
    for change in ["words", "utf8", "file", "version", "count", "legacy"] {
        let home = Home::new("recovery-stale");
        let mut a = start(&home);
        a.tab().recover_held(crate::worker::Message {
            text: "Bir".into(),
            pictures: pictures::kept(vec![home.0.join("one.png")]),
        });
        a.tab().recover_held("İki".into());
        write_in(&mut a, "Taslak");
        let id = a.current().id;
        let _ = a.held_act(crate::held::Act::Back(id));
        let mut saved = a.kept();
        drop(a);
        let draft = &mut saved.chats[0].words;
        match change {
            "words" => draft.text = "Yaz\n\nTaslak".into(),
            "utf8" => draft.text = "Bağ\n\nTaslak".into(),
            "file" => draft.pictures[0].path = home.0.join("two.png"),
            "version" => draft.pictures[0].version = Some("new".into()),
            "count" => draft.restored.as_mut().unwrap().files = usize::MAX,
            _ => draft.restored = None,
        }
        let expected = format!("İki\n\n{}", draft.text);
        let pictures = draft.pictures.clone();
        let (saved, _) = Kept::decode(saved.encode().as_bytes()).unwrap();
        let mut a = start(&home);
        let _ = a.come_back(saved);
        let id = a.current().id;
        let _ = a.held_act(crate::held::Act::Back(id));
        assert_eq!(a.current().draft.text(), expected, "{change}");
        assert_eq!(pictures::selections(&a.current().pictures), pictures);
    }
}

#[test]
fn recovery_does_not_rebuild_an_edited_or_detached_prefix_after_restart() {
    for change in ["edit", "remove", "replace", "suffix"] {
        let home = Home::new("recovery-edited");
        let mut a = start(&home);
        let path = home.0.join("one.png");
        a.tab().recover_held(crate::worker::Message {
            text: "Bir".into(),
            pictures: pictures::kept(vec![path.clone()]),
        });
        a.tab().recover_held("İki".into());
        write_in(&mut a, "Taslak");
        let id = a.current().id;
        let _ = a.held_act(crate::held::Act::Back(id));
        let expected = match change {
            "edit" => {
                write_in(&mut a, "Yaz\n\nTaslak");
                "İki\n\nYaz\n\nTaslak"
            }
            "suffix" => {
                write_in(&mut a, "Bir\n\nYeni");
                "Bir\n\nİki\n\nYeni"
            }
            _ => {
                a.tab().pictures.clear();
                if change == "replace" {
                    a.tab().pictures = pictures::kept(vec![path.clone()]);
                }
                "İki\n\nBir\n\nTaslak"
            }
        };
        let mut a = again(a, &home);
        let id = a.current().id;
        let _ = a.held_act(crate::held::Act::Back(id));
        assert_eq!(a.current().draft.text(), expected, "{change}");
        assert_eq!(a.current().pictures.len(), usize::from(change != "remove"));
    }
}

#[test]
fn a_drawing_on_a_recovered_photo_survives_the_next_card() {
    for restart in [false, true] {
        let home = Home::new("recovery-drawing");
        let mut a = start(&home);
        let edited = home.0.join("drawing.png");
        image::RgbImage::new(3, 3).save(&edited).unwrap();
        a.tab().recover_held(crate::worker::Message {
            text: "Bir".into(),
            pictures: pictures::kept(vec![home.0.join("one.png")]),
        });
        a.tab().recover_held("İki".into());
        let id = a.current().id;
        let _ = a.held_act(crate::held::Act::Back(id));
        let key = a.current().pictures[0].key();
        let path = edited.clone();
        let task = a.swap_picture(key, move || Ok(path));
        run(&mut a, task, |msg| matches!(msg, Msg::Picture(_)));
        assert_eq!(a.current().pictures[0].file.path, edited);
        if restart {
            a = again(a, &home);
        }
        let id = a.current().id;
        let _ = a.held_act(crate::held::Act::Back(id));
        assert_eq!(pictures::paths(&a.current().pictures), [edited]);
        assert_eq!(a.current().draft.text(), "İki\n\nBir");
    }
}

fn tracked_chat(a: &mut App) {
    a.far("Ofis", "/srv/proje".into());
    a.ssh
        .links
        .values_mut()
        .next()
        .unwrap()
        .features
        .push("delivery-v1".into());
    a.tab().chat.id = Some("uzak".into());
    a.tab().ssh.as_mut().unwrap().key = 7;
    look(a);
}

fn tracked_reply(a: &App, op: Op, reply: Result<serde_json::Value, String>) -> Msg {
    let t = a.current();
    let s = t.ssh.as_ref().unwrap();
    crate::ssh::message(Ui::Result(
        0,
        s.space.clone(),
        t.id,
        t.turn,
        op,
        reply.map(|v| (s.seq + 1, v)),
    ))
}

fn lost_send(a: &mut App, text: &str, file: PathBuf) -> String {
    let heard = a.far_hears();
    // The file arrived, but the answer to the send was lost.
    a.tab().ssh.as_mut().unwrap().files.push("a".repeat(24));
    let message = crate::worker::Message {
        text: text.into(),
        pictures: pictures::kept(vec![file]),
    };
    let task = a.ssh_dispatch(crate::worker::Command::Send(message), None);
    let _ = crate::testing::answers(task);
    a.tab().ssh.as_mut().unwrap().files.clear();
    let requests = heard.lock().unwrap();
    let req = requests.iter().find(|v| v["op"] == "send").unwrap();
    let ticket = req["delivery_id"].as_str().unwrap().to_owned();
    drop(requests);
    let _ = a.update(tracked_reply(a, Op::Run, Err("lost".into())));
    a.tab().docs.clear();
    assert!(!a.current().busy && a.current().ssh.as_ref().unwrap().delivery.needs_recovery());
    ticket
}

#[test]
fn tracked_delivery_only_outstanding_messages_survive_restart_in_send_order() {
    use serde_json::json;
    for accepted in [None, Some(0usize), Some(1)] {
        let home = Home::new("tracked-restart");
        let mut a = start(&home);
        tracked_chat(&mut a);
        let files = [home.0.join("one.png"), home.0.join("two.png")];
        let tickets = [
            lost_send(&mut a, "Aynı", files[0].clone()),
            lost_send(&mut a, "Aynı", files[1].clone()),
        ];
        for (i, op) in [Op::PriorReceipt, Op::Receipt].into_iter().enumerate() {
            let status = if accepted == Some(i) {
                "accepted"
            } else {
                "received"
            };
            let receipt = json!({"delivery_id":tickets[i],"delivery":status,"state":"running"});
            let _ = a.update(tracked_reply(&a, op, Ok(receipt)));
        }
        write_in(&mut a, "Taslak");
        let mut a = again(a, &home);
        tracked_chat(&mut a);
        let t = a.current();
        assert_eq!(t.draft.text(), "Taslak");
        assert!(!a.any_held() && !t.busy && waiting(t).is_empty());
        let held = t
            .held
            .as_ref()
            .expect("unconfirmed uploads must stay local");
        let cards = std::iter::once(&held.message).chain(&held.more);
        let actual: Vec<_> = cards.flat_map(|m| pictures::paths(&m.pictures)).collect();
        let expected: Vec<_> = files
            .into_iter()
            .enumerate()
            .filter_map(|(i, file)| (accepted != Some(i)).then_some(file))
            .collect();
        assert_eq!(actual, expected);
        a.page = crate::app::Page::Chat;
        let labels = Window::new().texts(&a);
        assert!(labels.iter().any(|word| word.contains("Kutuya yaz")));
        assert!(
            !labels
                .iter()
                .any(|word| word.contains("Henüz gönderilmedi"))
        );
        assert!(labels.iter().any(|word| word.contains("Teslimi denetle")));
    }
}

#[test]
fn tracked_delivery_final_receipts_schedule_a_save_for_current_and_prior_sends() {
    use serde_json::json;
    let home = Home::new("tracked-debounce");
    let mut a = start(&home);
    tracked_chat(&mut a);
    let old = lost_send(&mut a, "Bir", home.0.join("one.png"));
    let new = lost_send(&mut a, "İki", home.0.join("two.png"));
    for (op, ticket) in [(Op::PriorReceipt, old), (Op::Receipt, new)] {
        let receipt = json!({"delivery_id":ticket, "delivery":"accepted", "state":"done"});
        let msg = tracked_reply(&a, op, Ok(receipt));
        assert!(a.keep_watch(&msg).touched);
        let _ = a.update(msg);
    }
    assert!(words(a.current(), None).is_empty());
}

#[test]
fn tracked_delivery_live_output_retires_the_recovery_copy_before_the_receipt() {
    use serde_json::json;
    for (active, delta) in [(true, "ok"), (false, "")] {
        let home = Home::new("tracked-live");
        let mut a = start(&home);
        tracked_chat(&mut a);
        let heard = a.far_hears();
        let task = a.ssh_dispatch(crate::worker::Command::Send("İlk".into()), None);
        let _ = crate::testing::answers(task);
        let requests = heard.lock().unwrap();
        let req = requests.iter().find(|v| v["op"] == "send").unwrap();
        let ticket = req["delivery_id"].clone();
        drop(requests);
        assert_eq!(words(a.current(), None).held.len(), 1);
        let ack = json!({"_key":7,"revision":1,"delivery_id":ticket,"delivery":"received"});
        let _ = a.update(tracked_reply(&a, Op::Run, Ok(ack)));
        assert_eq!(words(a.current(), None).held.len(), 1);
        let poll = json!({"reply":{"v":1,"revision":1,"active":active,"offset":delta.len(),"delta":delta}});
        let msg = tracked_reply(&a, Op::Poll, Ok(poll));
        let touched = a.keep_watch(&msg).touched;
        let _ = a.update(msg);
        assert!(words(a.current(), None).is_empty(), "active {active}");
        assert!(touched, "the previous snapshot may still include the send");
    }
}

#[test]
fn a_recovery_click_never_puts_a_message_in_an_assistant_answer() {
    for answer in ["", "gizli yanıt"] {
        let home = Home::new("recovery-asked");
        let mut a = start(&home);
        open(&mut a, Connection::Codex, "kargo");
        send(&mut a, "Başla");
        reached(&mut a);
        let path = home.0.join("one.png");
        a.tab().recover_held(crate::worker::Message {
            text: "Önceki".into(),
            pictures: pictures::kept(vec![path.clone()]),
        });
        asked(&mut a, false);
        write_in(&mut a, answer);
        assert!(a.current().answering());
        let id = a.current().id;
        let _ = a.update(Msg::After(crate::held::Act::Back(id)));
        assert_eq!(a.current().draft.text(), answer);
        assert!(a.current().pictures.is_empty() && a.current().held_recovered());
        a.page = crate::app::Page::Chat;
        let labels = Window::new().texts(&a);
        assert!(!labels.iter().any(|s| s.contains("Kutuya yaz")));
        let mut a = again(a, &home);
        assert!(!file(&home).contains("gizli yanıt"));
        assert!(a.current().draft.is_empty() && a.current().held_recovered());
        let id = a.current().id;
        let _ = a.update(Msg::After(crate::held::Act::Back(id)));
        assert_eq!(a.current().draft.text(), "Önceki");
        assert_eq!(pictures::paths(&a.current().pictures), [path]);
    }
}

#[test]
fn a_question_does_not_block_recovery_into_a_preexisting_draft() {
    let home = Home::new("recovery-not-answer");
    let mut a = start(&home);
    send(&mut a, "Başla");
    a.tab().recover_held("Önceki".into());
    write_in(&mut a, "Taslak");
    asked(&mut a, false);
    assert!(a.current().front().is_some() && !a.current().answering());
    let id = a.current().id;
    let _ = a.update(Msg::After(crate::held::Act::Back(id)));
    assert_eq!(a.current().draft.text(), "Önceki\n\nTaslak");
    assert!(a.current().held.is_none());
}

#[test]
fn cancelling_a_waiting_message_during_a_question_prevents_auto_send() {
    let home = Home::new("recovery-cancel");
    let mut a = start(&home);
    send(&mut a, "Başla");
    write_in(&mut a, "Bekleyen");
    a.tab().hold();
    asked(&mut a, false);
    assert!(a.current().answering() && a.any_held());
    let id = a.current().id;
    let _ = a.update(Msg::After(crate::held::Act::Back(id)));
    assert!(a.current().draft.is_empty());
    assert!(a.current().held_recovered() && !a.any_held());
    assert_eq!(a.current().held.as_ref().unwrap().message.text, "Bekleyen");
}

#[test]
fn a_prior_ssh_failure_waits_on_a_card_while_the_box_holds_an_answer() {
    use serde_json::json;
    let home = Home::new("tracked-asked");
    let mut a = start(&home);
    tracked_chat(&mut a);
    let path = home.0.join("one.png");
    let old = lost_send(&mut a, "Önceki", path.clone());
    let heard = a.far_hears();
    let task = a.ssh_dispatch(crate::worker::Command::Send("Başla".into()), None);
    let _ = crate::testing::answers(task);
    let requests = heard.lock().unwrap();
    let ticket = requests.iter().find(|v| v["op"] == "send").unwrap()["delivery_id"].clone();
    drop(requests);
    let accepted = json!({"delivery_id":ticket, "delivery":"accepted", "state":"running"});
    let _ = a.update(tracked_reply(&a, Op::Receipt, Ok(accepted)));
    asked(&mut a, false);
    write_in(&mut a, "gizli yanıt");
    assert!(a.current().answering());
    let failed = json!({"delivery_id":old, "delivery":"unknown", "state":"failed"});
    let _ = a.update(tracked_reply(&a, Op::PriorReceipt, Ok(failed)));
    assert_eq!(a.current().draft.text(), "gizli yanıt");
    assert!(a.current().pictures.is_empty() && a.current().held_recovered());
    let mut a = again(a, &home);
    assert!(!file(&home).contains("gizli yanıt"));
    tracked_chat(&mut a);
    assert!(a.current().draft.is_empty() && a.current().held_recovered());
    let id = a.current().id;
    let _ = a.update(Msg::After(crate::held::Act::Back(id)));
    assert_eq!(a.current().draft.text(), "Önceki");
    assert_eq!(pictures::paths(&a.current().pictures), [path]);
    assert!(a.current().held.is_none());
}

#[test]
fn tracked_delivery_returned_drafts_keep_send_order_beside_a_new_draft() {
    for reverse in [false, true] {
        check_returned_drafts(reverse, false);
    }
}

#[test]
fn tracked_delivery_after_an_automatic_return_the_next_card_keeps_its_place() {
    for reverse in [false, true] {
        check_returned_drafts(reverse, true);
    }
}

fn check_returned_drafts(reverse: bool, restart: bool) {
    use serde_json::json;
    let home = Home::new("tracked-spare");
    let mut a = start(&home);
    tracked_chat(&mut a);
    let path = |n: usize| home.0.join(format!("{n}.png"));
    let old = lost_send(&mut a, "Bir", path(1));
    let new = lost_send(&mut a, "İki", path(2));
    a.tab().pictures = pictures::kept(vec![path(3)]);
    write_in(&mut a, "Taslak");
    let mut receipts = [(Op::PriorReceipt, old), (Op::Receipt, new)];
    if reverse {
        receipts.reverse();
    }
    for (i, (op, ticket)) in receipts.into_iter().enumerate() {
        if i == 1 && restart {
            a = again(a, &home);
            tracked_chat(&mut a);
            let id = a.current().id;
            let _ = a.held_act(crate::held::Act::Back(id));
            break;
        }
        let receipt = json!({"delivery_id":ticket, "delivery":"unknown", "state":"failed"});
        let _ = a.update(tracked_reply(&a, op, Ok(receipt)));
    }
    let t = a.current();
    assert_eq!(t.draft.text(), "Bir\n\nİki\n\nTaslak", "reverse={reverse}");
    assert_eq!(pictures::paths(&t.pictures), [path(1), path(2), path(3)]);
    assert!(t.held.is_none() && waiting(t).is_empty() && !t.busy);
}

#[test]
fn tracked_delivery_never_undoes_edits_between_automatic_returns() {
    use serde_json::json;
    let home = Home::new("tracked-edit");
    let mut a = start(&home);
    tracked_chat(&mut a);
    let old = lost_send(&mut a, "Bir", home.0.join("one.png"));
    let new = lost_send(&mut a, "İki", home.0.join("two.png"));
    let failed = |id| json!({"delivery_id":id, "delivery":"unknown", "state":"failed"});
    let _ = a.update(tracked_reply(&a, Op::PriorReceipt, Ok(failed(old))));
    assert_eq!(a.current().draft.text(), "Bir");
    a.tab().pictures.clear();
    write_in(&mut a, "Düzenlendi");
    let _ = a.update(tracked_reply(&a, Op::Receipt, Ok(failed(new))));
    assert_eq!(a.current().draft.text(), "İki\n\nDüzenlendi");
    assert_eq!(
        pictures::paths(&a.current().pictures),
        [home.0.join("two.png")]
    );
}

#[test]
fn tracked_delivery_late_failures_cannot_overwrite_a_full_draft() {
    check_late_failures(false, false);
    check_late_failures(true, false);
}

#[test]
fn tracked_delivery_restart_between_receipts_preserves_send_order() {
    check_late_failures(true, true);
}

fn check_late_failures(reverse: bool, restart_between: bool) {
    use serde_json::json;
    let home = Home::new("tracked-full");
    let mut a = start(&home);
    tracked_chat(&mut a);
    let old = lost_send(&mut a, "Bir", home.0.join("one.png"));
    let new = lost_send(&mut a, "İki", home.0.join("two.png"));
    let full = "x".repeat(file::TEXT);
    write_in(&mut a, &full);
    let mut receipts = [(Op::PriorReceipt, old), (Op::Receipt, new)];
    if reverse {
        receipts.reverse();
    }
    for (n, (op, ticket)) in receipts.into_iter().enumerate() {
        let receipt = json!({"delivery_id":ticket, "delivery":"unknown", "state":"failed"});
        let _ = a.update(tracked_reply(&a, op, Ok(receipt)));
        if n == 0 && restart_between {
            a = again(a, &home);
            tracked_chat(&mut a);
            assert_card_order(a.current(), &home);
        }
    }
    assert_eq!(a.current().draft.text().len(), full.len());
    assert!(a.current().pictures.is_empty() && !a.any_held());
    assert_card_order(a.current(), &home);
    let mut a = again(a, &home);
    tracked_chat(&mut a);
    assert_eq!(a.current().draft.text(), full);
    assert_card_order(a.current(), &home);
}

fn assert_card_order(t: &Tab, home: &Home) {
    let held = t.held.as_ref().unwrap();
    assert_eq!(held.message.text, "Bir");
    assert_eq!(
        pictures::paths(&held.message.pictures),
        [home.0.join("one.png")]
    );
    assert_eq!(held.more.len(), 1);
    assert_eq!(held.more[0].text, "İki");
    assert_eq!(
        pictures::paths(&held.more[0].pictures),
        [home.0.join("two.png")]
    );
}

#[test]
fn tracked_delivery_interleaved_failures_keep_older_cards_and_duplicate_sends() {
    use serde_json::json;
    let home = Home::new("tracked-interleaved");
    let mut a = start(&home);
    tracked_chat(&mut a);
    a.tab().recover_held("Önceki".into());
    let mut tickets = Vec::new();
    for name in ["x", "y", "x", "z"] {
        tickets.push(lost_send(&mut a, "Aynı", home.0.join(name)));
    }
    write_in(&mut a, &"x".repeat(file::TEXT));
    for i in [2, 3, 0, 1, 2] {
        let op = if i == 3 {
            Op::Receipt
        } else {
            Op::PriorReceipt
        };
        let receipt = json!({"delivery_id":tickets[i], "delivery":"unknown", "state":"failed"});
        let _ = a.update(tracked_reply(&a, op, Ok(receipt)));
        let saved = words(a.current(), None);
        assert_eq!(saved.held[0].text, "Önceki");
        assert_eq!(saved.held.len(), 5);
        for (card, name) in saved.held[1..].iter().zip(["x", "y", "x", "z"]) {
            assert_eq!(card.text, "Aynı");
            assert_eq!(card.pictures, [home.0.join(name)]);
        }
    }
}

#[test]
fn a_chat_reads_its_history_when_it_is_shown() {
    let home = Home::new("asleep");
    let mut a = three(&home);
    assert_eq!(a.active, 1);
    assert_eq!(asleep(&a), ["kargo", "rapor"]);
    // Nothing can be read before the archive is there.
    look(&mut a);
    assert!(a.current().loading && !a.tabs[0].loading);
    archive(
        &mut a,
        &[("kargo", "Kargo takibi"), ("rapor", "Haftalık rapor")],
    );
    assert_eq!(asleep(&a), ["kargo"]);
    let rapor = a.current().id;
    assert!(a.current().loading && a.current().chat.source.is_some());
    assert_eq!(a.current().title, "Haftalık rapor");
    let history = a.current().history_gen;
    let _ = a.update(Event::Looked(rapor, HERE).into());
    assert!(a.current().loading && a.current().history_gen == history + 1);
    assert!(a.current().error.is_empty());
    // The other one has its record, and nothing of it was read.
    let t = &a.tabs[0];
    assert_eq!(t.title, "Kargo takibi");
    assert!(t.chat.source.is_some() && !t.loading && t.history_gen == 0);
    assert_eq!(t.draft.text(), "kargo taslağı");
    let kargo = t.id;
    let _ = a.update(Msg::Focus(kargo));
    assert!(asleep(&a).is_empty() && a.current().loading);
    // Going there again reads nothing again.
    let _ = a.update(Event::Looked(kargo, HERE).into());
    let history = a.current().history_gen;
    let _ = a.update(Msg::Focus(rapor));
    let _ = a.update(Msg::Focus(kargo));
    assert_eq!(a.current().history_gen, history);
}
/// History of the chat in view has come. Its log knows this effort.
fn page(a: &mut App, order: u64, effort: &str) {
    let t = a.current();
    let mut chat = t.chat.clone();
    chat.effort = Some(effort.into());
    let page = crate::app::History {
        homeless: false,
        chat,
        docs: Default::default(),
        end: None,
        log: None,
    };
    let _ = a.update(Msg::Loaded(t.id, order, Ok(Box::new(page))));
}
fn loaded(a: &mut App, effort: &str) {
    page(a, a.current().history_gen, effort);
    assert!(!a.current().loading);
}
#[test]
fn the_model_and_the_effort_stay_as_they_were_picked() {
    let effort = |a: &App| a.current().chat.effort.clone().unwrap();
    let home = Home::new("picks");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    a.tab().chat.model = Some("gpt-6.3-astra".into());
    a.tab().chat.effort = Some("low".into());
    let mut a = again(a, &home);
    archive(&mut a, &[("kargo", "Kargo")]);
    assert_eq!(a.current().chat.model.as_deref(), Some("gpt-6.3-astra"));
    let id = a.current().id;
    let _ = a.update(Event::Looked(id, HERE).into());
    // One that nobody waits for any more changes nothing.
    page(&mut a, 0, "high");
    loaded(&mut a, "high");
    assert_eq!(effort(&a), "low");
    // Later the log is right: it may be read again because it went on there.
    loaded(&mut a, "high");
    assert_eq!(effort(&a), "high");
    // Another program has gone on with the chat since then.
    a.tab().chat.effort = Some("low".into());
    let mut a = again(a, &home);
    let id = a.current().id;
    a.keep.marks.get_mut(&id).unwrap().at = 100 - 2 * 60;
    archive(&mut a, &[("kargo", "Kargo")]);
    let id = a.current().id;
    let _ = a.update(Event::Looked(id, HERE).into());
    loaded(&mut a, "high");
    assert!(effort(&a) == "high" && a.current().chat.model.is_none());
}
#[test]
fn the_effort_of_the_log_does_not_go_with_another_model_that_was_picked() {
    let home = Home::new("other-model");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    a.tab().chat.model = Some("gpt-6.3-astra".into());
    let mut a = again(a, &home);
    archive(&mut a, &[("kargo", "Kargo")]);
    let id = a.current().id;
    let _ = a.update(Event::Looked(id, HERE).into());
    loaded(&mut a, "max");
    assert_eq!(a.current().chat.model.as_deref(), Some("gpt-6.3-astra"));
    assert_eq!(a.current().chat.effort, None);
}
#[test]
fn an_older_page_does_not_undo_the_effort_that_was_picked_since() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("s.jsonl");
    let row = |i: usize| {
        let text = format!("Bölüm {i} {}", "uzun ".repeat(2000));
        let said = match i % 2 {
            0 => serde_json::json!({"type":"user","message":{"role":"user","content":text}}),
            _ => serde_json::json!({"type":"assistant","isSidechain":false,"effort":"max",
                "message":{"role":"assistant","model":"claude-opus-5-6",
                    "content":[{"type":"text","text":text}]}}),
        };
        said.to_string()
    };
    let rows: Vec<_> = (0..400).map(row).collect();
    std::fs::write(&file, rows.join("\n") + "\n").unwrap();
    let mut a = App::new().0;
    a.tab().chat = chat(Connection::Claude, "uzun");
    a.tab().chat.cwd = dir.path().into();
    a.tab().chat.source = Some(file);
    let read = |a: &mut App, first| {
        let task = App::load_history(a.tab(), first);
        crate::testing::run(a, task, |m| matches!(m, Msg::Loaded(..)));
        a.current().chat.effort.clone()
    };
    assert_eq!(read(&mut a, true).as_deref(), Some("max"));
    assert!(a.current().end.is_some());
    a.tab().chat.effort = Some("low".into());
    assert_eq!(read(&mut a, false).as_deref(), Some("low"));
}
#[test]
fn an_archive_that_cannot_be_read_does_not_keep_a_chat_waiting() {
    let home = Home::new("scan");
    let mut a = three(&home);
    let _ = a.update(Msg::Indexed(0, Err("Arşiv açılamadı.".into())));
    assert!(!a.current().loading && asleep(&a).len() == 2);
    // The next try finds it.
    a.scanning = true;
    archive(&mut a, &[("kargo", "Kargo"), ("rapor", "Rapor")]);
    assert!(a.current().loading && asleep(&a) == ["kargo"]);
}
#[test]
fn a_chat_that_was_used_without_its_history_is_left_as_it_is() {
    let home = Home::new("used");
    let mut a = three(&home);
    let _ = a.update(Msg::Indexed(0, Err("Arşiv açılamadı.".into())));
    a.tab().chat.effort = Some("high".into());
    send(&mut a, "Devam et");
    a.scanning = true;
    archive(&mut a, &[("kargo", "Kargo"), ("rapor", "Rapor")]);
    let t = a.current();
    assert!(t.busy && !t.loading && t.docs.len() == 2);
    assert_eq!(t.chat.effort.as_deref(), Some("high"));
    assert_eq!(asleep(&a), ["kargo"]);
}
#[test]
fn a_chat_without_a_date_waits_for_its_place_in_the_list() {
    let home = Home::new("place");
    let mut a = three(&home);
    let listed = |a: &App| {
        let open = |r: &crate::app::ArchiveRow| match r {
            crate::app::ArchiveRow::Open(id, _) => Some(*id),
            _ => None,
        };
        a.rows.iter().filter_map(open).collect::<Vec<u64>>()
    };
    // The chat in view and the one that was never sent have no older place.
    let ids: Vec<u64> = a.tabs.iter().map(|t| t.id).collect();
    a.arrange();
    assert!(listed(&a).len() == 2 && !listed(&a).contains(&ids[0]));
    archive(&mut a, &[("kargo", "Kargo"), ("rapor", "Rapor")]);
    assert!(listed(&a).len() == 3 && listed(&a).contains(&ids[0]));
    // Without an archive nobody could find it otherwise.
    let mut a = again(a, &home);
    let _ = a.update(Msg::Indexed(0, Err("Arşiv açılamadı.".into())));
    a.arrange();
    assert_eq!(listed(&a).len(), 3);
}
#[test]
fn a_chat_whose_record_is_gone_loses_no_word() {
    let home = Home::new("record");
    let mut a = three(&home);
    archive(&mut a, &[]);
    // The empty one is in view, so it says what happened.
    let names: Vec<_> = a.tabs.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(names, [TITLE; 3]);
    assert_eq!(texts(&a), ["kargo taslağı", "", "yeni taslak"]);
    assert!(a.tabs[0].error.contains("Yazdıkların burada"));
    assert!(a.current().error.contains("yerine yeni bir sohbet"));
    assert!(a.tabs.iter().all(|t| t.chat.id.is_none() && !t.loading));
    // Behind another one it leaves without a word.
    let mut a = again(a, &home);
    open(&mut a, Connection::Codex, "eski");
    open(&mut a, Connection::Codex, "");
    let mut a = again(a, &home);
    let count = a.tabs.len();
    archive(&mut a, &[]);
    assert_eq!(a.tabs.len(), count - 1);
    assert!(a.current().chat.id.is_none() && a.current().error.is_empty());
    assert!(texts(&a).contains(&"kargo taslağı".into()));
}
/// A chat of agy exists as soon as its models were looked at. No list shows it.
#[test]
fn a_chat_in_which_nothing_was_said_yet_comes_back_as_well() {
    let home = Home::new("silent");
    let mut a = three(&home);
    archive(&mut a, &[("kargo", "Kargo"), ("rapor", "Rapor")]);
    let mut library = (*a.library).clone();
    let mut a = again(a, &home);
    library.silent = std::mem::take(&mut library.rows);
    let _ = a.update(Msg::Indexed(0, Ok(Arc::new(library))));
    assert_eq!(a.current().chat.id.as_deref(), Some("rapor"));
    assert!(a.current().error.is_empty());
}
#[test]
fn a_record_that_could_not_be_read_is_not_gone() {
    let home = Home::new("unread");
    let mut a = three(&home);
    let library = Library {
        warning: "1 kayıt okunamadı.".into(),
        ..Library::default()
    };
    let _ = a.update(Msg::Indexed(0, Ok(Arc::new(library))));
    assert_eq!(a.current().chat.id.as_deref(), Some("rapor"));
    assert!(a.current().error.contains("okunamıyor"));
    let a = again(a, &home);
    assert_eq!(a.current().chat.id.as_deref(), Some("rapor"));
}
#[test]
fn a_chat_that_cannot_go_on_says_why() {
    let home = Home::new("why");
    let mut a = three(&home);
    archive(&mut a, &[("kargo", "Kargo"), ("rapor", "Rapor")]);
    let id = a.current().id;
    let held = Look {
        folder: true,
        held: true,
    };
    let _ = a.update(Event::Looked(id, held).into());
    assert!(
        a.current()
            .error
            .contains("başka bir Huddlemux penceresinde")
    );
    let links = |a: &App| Window::new().texts(a).contains(&"Bağlantılar".to_owned());
    assert!(!links(&a), "it is no failure of a connection");
    // It can still be read.
    assert!(a.current().loading);
    let kargo = a.tabs[0].id;
    let _ = a.update(Msg::Focus(kargo));
    let gone = Look {
        folder: false,
        held: false,
    };
    let _ = a.update(Event::Looked(kargo, gone).into());
    let t = a.current();
    // What was said in it is read all the same.
    assert!(t.error.contains("klasörü bulunamadı") && t.loading);
    assert_eq!(t.draft.text(), "kargo taslağı");
    // A real failure after that looks like one again.
    assert!(a.keep.told(a.current()));
    a.tab().error = "Bağlantı koptu.".into();
    assert!(!a.keep.told(a.current()));
}
#[test]
fn a_chat_finds_its_folder_when_it_is_back() {
    let home = Home::new("found");
    let mut a = three(&home);
    archive(&mut a, &[("kargo", "Kargo"), ("rapor", "Rapor")]);
    let rapor = a.current().id;
    // What coming to the window or to the chat starts here, and leaving it.
    let visits = |a: &mut App| {
        let visits = [Msg::Window(true), Msg::Focus(rapor), Msg::Window(false)];
        visits.map(|msg| {
            let before = a.keep_watch(&msg);
            a.keep_up(before).units()
        })
    };
    let _ = a.update(Event::Looked(rapor, HERE).into());
    a.tab().loading = false;
    assert_eq!(visits(&mut a), [0, 0, 0]);
    let folder = home.0.join("proje");
    a.tab().chat.cwd.clone_from(&folder);
    a.tab().error = "Bir not.".into();
    let gone = Look {
        folder: false,
        held: false,
    };
    let _ = a.update(Event::Looked(rapor, gone).into());
    let note = a.current().error.clone();
    assert!(note.starts_with("Bir not. Bu sohbetin klasörü bulunamadı"));
    assert_eq!(visits(&mut a), [1, 1, 0]);
    let again = |a: &mut App| {
        let task = a.seek_folder();
        run(a, task, |msg| matches!(msg, Msg::Keep(_)))
    };
    // It is not there: nothing moves, and a note that was closed stays away.
    again(&mut a);
    assert_eq!(a.current().error, note);
    a.tab().error.clear();
    again(&mut a);
    assert!(a.current().error.is_empty() && !a.current().loading);
    // Now it is. What else was said is still true.
    a.tab().error = note;
    std::fs::create_dir(&folder).unwrap();
    again(&mut a);
    assert_eq!(a.current().error, "Bir not.");
    assert!(a.current().loading && a.keep.told(a.current()));
    loaded(&mut a, "high");
    assert_eq!(visits(&mut a), [0, 0, 0]);
}
#[test]
fn a_late_look_takes_no_message_away() {
    let home = Home::new("late");
    let mut a = three(&home);
    archive(&mut a, &[("kargo", "Kargo"), ("rapor", "Rapor")]);
    let rapor = a.current().id;
    let gone = Look {
        folder: false,
        held: false,
    };
    let _ = a.update(Event::Looked(rapor, gone).into());
    // The disk is slow. Meanwhile someone writes, and that fails too.
    let source = a.current().chat.source.clone();
    assert!(source.is_some());
    send(&mut a, "Uzun uzun yazdığım soru");
    done(&mut a, "rapor", false);
    a.tab().chat.source = source;
    let _ = a.update(Event::Looked(rapor, HERE).into());
    assert!(!a.current().loading);
    assert_eq!(a.current().docs[0].raw, "Uzun uzun yazdığım soru");
    let a = again(a, &home);
    assert_eq!(a.current().draft.text(), "Uzun uzun yazdığım soru");
}
#[test]
fn a_new_chat_without_its_folder_moves_on_with_everything() {
    let home = Home::new("homeless");
    let mut a = start(&home);
    open(&mut a, Connection::Claude, "");
    write_in(&mut a, "taslak");
    queue(&mut a, &["bir"]);
    let missing = home.0.join("yok/böyle/bir/yer");
    a.tab().chat.cwd = missing.clone();
    let mut a = again(a, &home);
    let id = a.current().id;
    let _ = a.update(Event::Homeless(vec![id]).into());
    assert!(
        a.current()
            .error
            .contains(&crate::platform::tilde(&missing))
    );
    assert!(a.current().chat.cwd.as_os_str().is_empty());
    // The disk may only be away for a while: the next start looks again.
    let mut a = again(a, &home);
    assert_eq!(a.current().chat.cwd, missing);
    let id = a.current().id;
    let _ = a.update(Event::Homeless(vec![id]).into());
    let count = a.tabs.len();
    let dir = std::env::temp_dir();
    let _ = a.update(Msg::Project(Some(dir.clone())));
    let t = a.current();
    assert_eq!(
        (t.draft.text().as_str(), waiting(t)),
        ("taslak", vec!["bir"])
    );
    assert_eq!((&t.chat.cwd, t.chat.connection), (&dir, Connection::Claude));
    assert_eq!(a.tabs.len(), count, "an empty one stays behind");
}
#[test]
fn a_chat_that_lost_its_folder_does_not_slip_into_the_last_project() {
    let home = Home::new("lost");
    let mut a = start(&home);
    write_in(&mut a, "taslak");
    a.tab().chat.cwd = home.0.join("yok/böyle/bir/yer");
    let mut a = again(a, &home);
    let id = a.current().id;
    let mut prefs = a.prefs.clone();
    prefs.dir = std::env::temp_dir();
    let read = || Box::new((prefs.clone(), Default::default()));
    // The folder is looked for while the settings are read: either is first.
    let _ = a.update(Msg::Init(read()));
    let _ = a.update(Event::Homeless(vec![id]).into());
    assert!(a.current().chat.cwd.as_os_str().is_empty());
    let _ = a.update(Msg::Init(read()));
    assert!(a.current().chat.cwd.as_os_str().is_empty());
}
#[test]
fn a_chat_without_its_folder_does_not_hide_the_last_project() {
    let home = Home::new("last");
    let mut a = start(&home);
    let last = std::env::temp_dir();
    let kargo = open(&mut a, Connection::Codex, "kargo");
    let lost = open(&mut a, Connection::Claude, "");
    write_in(&mut a, "taslak");
    let _ = a.update(Msg::Focus(kargo));
    assert_eq!(a.prefs.dir, last);
    let _ = a.update(Event::Homeless(vec![lost]).into());
    let _ = a.update(Msg::Focus(lost));
    assert!(a.current().chat.cwd.as_os_str().is_empty());
    // The next start would not know a project any more.
    assert_eq!(a.prefs.dir, last);
    // A new chat beside it is a chat like any other.
    let _ = a.update(Msg::New(Connection::Codex));
    assert_eq!(a.current().chat.cwd, last);
}
#[test]
fn what_waits_is_never_sent_by_itself() {
    let home = Home::new("paused");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    // They wait for the end of a turn, and Ortak is closed before it comes.
    a.tab().busy = true;
    queue(&mut a, &["bir", "iki"]);
    let mut a = again(a, &home);
    archive(&mut a, &[("kargo", "Kargo")]);
    let id = a.current().id;
    let _ = a.update(Event::Looked(id, HERE).into());
    a.tab().loading = false;
    for _ in 0..3 {
        look(&mut a)
    }
    let t = a.current();
    assert!(!t.busy && t.worker.is_none() && t.docs.is_empty());
    assert_eq!(waiting(t), ["bir", "iki"]);
    assert!(t.followups.queue.paused && !t.followups.ready && t.followups.show);
    assert!(t.notice.contains("duraklatıldı"));
    // Another chat on the way leaves them where they are.
    let _ = a.update(Msg::New(Connection::Claude));
    assert!(a.tabs.iter().any(|t| waiting(t) == ["bir", "iki"]));
}
#[test]
fn a_new_chat_with_only_waiting_messages_is_not_replaced() {
    let home = Home::new("replace");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "");
    queue(&mut a, &["bir"]);
    let mut a = again(a, &home);
    archive(&mut a, &[("kargo", "Kargo")]);
    let _ = a.update(Msg::Open(0));
    assert_eq!(a.current().chat.id.as_deref(), Some("kargo"));
    let kept = a.tabs.iter().find(|t| waiting(t) == ["bir"]).unwrap().id;
    // It can be found in the list.
    let row = |r: &crate::app::ArchiveRow| matches!(r, crate::app::ArchiveRow::Open(id, _) if *id == kept);
    assert!(a.rows.iter().any(row));
}
#[test]
fn a_long_text_says_that_its_end_is_missing() {
    let home = Home::new("long");
    let mut a = start(&home);
    write_in(&mut a, &"ş".repeat(file::TEXT));
    let a = again(a, &home);
    let text = a.current().draft.text();
    assert!(text.len() <= file::TEXT && text.len() > file::TEXT - 4);
    assert!(a.current().error.contains("sonu saklanamadı"));
}

#[test]
fn a_closed_chat_gives_its_words_back_when_it_is_opened() {
    let home = Home::new("closed");
    let mut a = start(&home);
    archive(&mut a, &[("kargo", "Kargo"), ("rapor", "Rapor")]);
    let _ = a.update(Msg::Open(0));
    write_in(&mut a, "yarım kalan");
    queue(&mut a, &["bir"]);
    let _ = a.update(Msg::Close(0));
    assert!(a.tabs.iter().all(|t| t.draft.is_empty()));
    assert!(a.toast.is_none(), "it is found in the list");
    // Another chat gets nothing of it.
    let _ = a.update(Msg::Open(1));
    assert!(a.current().draft.is_empty() && waiting(a.current()).is_empty());
    // Not even the next run loses it, although the chat is not open then.
    let mut a = again(a, &home);
    assert!(a.tabs.iter().all(|t| t.chat.id.as_deref() != Some("kargo")));
    archive(&mut a, &[("kargo", "Kargo"), ("rapor", "Rapor")]);
    let _ = a.update(Msg::Open(0));
    assert_eq!(a.current().draft.text(), "yarım kalan");
    assert_eq!(waiting(a.current()), ["bir"]);
    assert!(a.keep.shelf.is_empty(), "it would come back twice");
    // Whoever empties the box means it.
    write_in(&mut a, "");
    a.tab().followups = Default::default();
    look(&mut a);
    let _ = a.update(Msg::Close(0));
    let _ = a.update(Msg::Open(0));
    assert!(a.current().draft.is_empty());
}
#[test]
fn old_words_do_not_push_newer_ones_out_of_the_box() {
    let (mut a, _) = App::new();
    open(&mut a, Connection::Codex, "kargo");
    write_in(&mut a, "eski");
    let _ = a.update(Msg::Close(0));
    a.serial += 1;
    let mut tab = Tab::new(a.serial, chat(Connection::Codex, "kargo"), "kargo".into());
    tab.draft = Content::with_text("yeni");
    a.tabs.push(tab);
    a.active = a.tabs.len() - 1;
    look(&mut a);
    assert_eq!(a.current().draft.text(), "yeni");
    // They wait together then.
    let _ = a.update(Msg::Close(0));
    assert_eq!(a.keep.shelf.len(), 1);
    assert_eq!(a.keep.shelf[0].words.text, "yeni\n\neski");
}
#[test]
fn each_of_two_closed_chats_comes_back_by_its_own_message() {
    let (mut a, _) = App::new();
    let mut closed = Vec::new();
    for words in ["birinci", "ikinci"] {
        open(&mut a, Connection::Claude, "");
        write_in(&mut a, words);
        closed.push(a.current().id);
    }
    for id in &closed {
        let _ = a.update(Msg::Close(*id));
    }
    let text = |a: &App, id: u64| {
        let t = a.tabs.iter().find(|t| t.id == id);
        t.map(|t| t.draft.text())
    };
    undo(&mut a);
    assert_eq!(text(&a, closed[1]).as_deref(), Some("ikinci"));
    undo(&mut a);
    assert_eq!(text(&a, closed[0]).as_deref(), Some("birinci"));
    assert_eq!(text(&a, closed[1]).as_deref(), Some("ikinci"));
    // One whose message has gone is given up, and the other one is not.
    for id in &closed {
        let _ = a.update(Msg::Close(*id));
    }
    let _ = a.update(Msg::Seen);
    look(&mut a);
    undo(&mut a);
    assert_eq!(text(&a, closed[0]).as_deref(), Some("birinci"));
    assert_eq!(text(&a, closed[1]), None);
}
#[test]
fn a_new_chat_that_is_closed_can_be_brought_back() {
    let home = Home::new("undo");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    open(&mut a, Connection::Claude, "");
    a.tab().chat.model = Some("claude-opus-5-6".into());
    write_in(&mut a, "hiç gönderilmedi");
    let id = a.current().id;
    let _ = a.update(Msg::Close(id));
    assert!(a.tabs.iter().all(|t| t.id != id) && toast(&a).contains("Geri al"));
    undo(&mut a);
    let t = a.current();
    assert_eq!((t.id, t.draft.text().as_str()), (id, "hiç gönderilmedi"));
    assert_eq!(t.chat.model.as_deref(), Some("claude-opus-5-6"));
    assert!(a.toast.is_none());
    // The message is gone: so is the chat.
    let _ = a.update(Msg::Close(id));
    a.toast = None;
    look(&mut a);
    assert!(a.keep.stash.is_empty());
    let count = a.tabs.len();
    undo(&mut a);
    assert_eq!(a.tabs.len(), count);
    // An empty one is no loss.
    open(&mut a, Connection::Claude, "");
    let _ = a.update(Msg::Close(0));
    assert!(a.toast.is_none());
}
#[test]
fn the_last_chat_comes_back_into_the_place_of_the_empty_one() {
    let (mut a, _) = App::new();
    write_in(&mut a, "tek sohbet");
    let _ = a.update(Msg::Close(0));
    assert!(a.tabs.len() == 1 && a.current().draft.is_empty());
    undo(&mut a);
    assert_eq!(texts(&a), ["tek sohbet"]);
}
#[test]
fn an_answer_is_not_given_back_as_a_draft() {
    let (mut a, _) = App::new();
    archive(&mut a, &[("kargo", "Kargo")]);
    let _ = a.update(Msg::Open(0));
    send(&mut a, "Başla");
    reached(&mut a);
    asked(&mut a, false);
    write_in(&mut a, "gizli yanıt");
    done(&mut a, "kargo", false);
    let _ = a.update(Msg::Close(0));
    assert!(a.keep.shelf.is_empty());
}
#[test]
fn a_remote_agent_limit_returns_to_its_session_without_a_draft() {
    let home = Home::new("far-limit");
    let mut a = start(&home);
    a.far("Ofis", "/srv/proje".into());
    a.tab().chat.id = Some("uzak".into());
    a.tab().agent_limit = std::num::NonZeroU8::new(17);
    let mut a = again(a, &home);
    for id in ["baska", "uzak"] {
        a.far("Ofis", "/srv/proje".into());
        a.tab().chat.id = Some(id.into());
        look(&mut a);
        assert_eq!(
            a.current().agent_limit.map(|n| n.get()),
            (id == "uzak").then_some(17)
        );
    }
}

#[test]
fn chats_of_other_computers_wait_until_they_are_opened_again() {
    let home = Home::new("far");
    let mut a = start(&home);
    a.far("Ofis", "/srv/proje".into());
    a.tab().chat.id = Some("uzak".into());
    a.tab().title = "Uzak sohbet".into();
    write_in(&mut a, "uzak taslak");
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let mut a = again(a, &home);
    // Nobody is connected to, and nothing of it is in the list.
    assert!(a.ssh.links.is_empty() && a.tabs.iter().all(|t| t.ssh.is_none()));
    assert!(texts(&a).iter().all(String::is_empty));
    let there = |a: &mut App, space: &str, id: &str| {
        a.far("Ofis", "/srv/proje".into());
        a.tab().ssh.as_mut().unwrap().space = space.into();
        a.tab().chat.id = Some(id.into());
        look(a);
        a.current().draft.text()
    };
    assert_eq!(there(&mut a, "deniz@ev#proje", "uzak"), "");
    assert_eq!(there(&mut a, &space, "başka"), "");
    // It has waited through all of that.
    let mut a = again(a, &home);
    assert_eq!(there(&mut a, &space, "uzak"), "uzak taslak");
}
#[test]
fn an_uploading_ssh_queue_row_keeps_its_files_until_the_host_claims_it() {
    let (mut a, _) = App::new();
    a.far("Ofis", "/srv/proje".into());
    let t = a.tab();
    t.chat.id = Some("uzak".into());
    t.ssh.as_mut().unwrap().key = 7;
    t.followups.queue.add("Dosya".into(), 3).unwrap();
    let path = std::env::temp_dir().join("yükleniyor.png");
    t.followups.insert_pictures(1, pictures::kept(vec![path]));
    let before = words(t, None);
    let _upload = a.dequeue();
    let t = a.current();
    assert!(
        t.brings() && t.followups.saved_rows().is_empty(),
        "{}",
        t.error
    );
    assert_eq!(before.remote.len(), 1);
    assert_eq!(words(t, None).remote, before.remote);
}

#[test]
fn ssh_editor_and_main_draft_recover_independent_attachment_limits() {
    let home = Home::new("ssh-queue-edit-limit");
    let open = |a: &mut App| {
        a.far("Ofis", "/srv/proje".into());
        a.tab().chat.id = Some("uzak".into());
        look(a);
    };
    let receive = |a: &mut App, text: &str| {
        a.tab().followups.queue.add(text.into(), 1).unwrap();
        let id = a.current().id;
        a.keep.queue_read(id);
        look(a);
    };
    let paths = |name: &str| {
        (0..huddlemux_core::picture::MOST)
            .map(|i| home.0.join(format!("{name}-{i}.png")))
            .collect::<Vec<_>>()
    };
    let mut a = start(&home);
    open(&mut a);
    write_in(&mut a, "taslak");
    queue(&mut a, &["soru"]);
    let t = a.tab();
    t.pictures = pictures::kept(paths("main"));
    t.followups.editing = Some((1, Content::with_text("düzenleme")));
    t.followups.edit_pictures = pictures::kept(paths("edit"));
    let mut a = again(a, &home);
    open(&mut a);
    receive(&mut a, "soru");
    let t = a.current();
    assert_eq!(t.draft.text(), "taslak");
    assert_eq!(pictures::paths(&t.pictures), paths("main"));
    assert_eq!(t.followups.edit_text(), Some((1, "düzenleme".into())));
    assert_eq!(pictures::paths(&t.followups.edit_pictures), paths("edit"));
    assert!(t.followups.queue.paused && t.followups.pictures(1).is_empty());

    let mut a = again(a, &home);
    open(&mut a);
    receive(&mut a, "değişti");
    assert_eq!(pictures::paths(&a.current().pictures), paths("main"));
    assert!(a.current().error.contains("yer yok"));
    a.tab().pictures.clear();
    let long = "z".repeat(crate::composer::MOST - 1);
    a.tab().draft = Content::with_text(&long);
    let mut a = again(a, &home);
    open(&mut a);
    receive(&mut a, "değişti");
    assert_eq!(a.current().draft.text(), long);
    assert!(a.current().pictures.is_empty());
    assert!(a.current().error.contains("yer yok"));
    a.tab().draft = Content::new();
    let mut a = again(a, &home);
    open(&mut a);
    receive(&mut a, "değişti");
    assert_eq!(pictures::paths(&a.current().pictures), paths("edit"));
    assert_eq!(a.current().draft.text(), "düzenleme");
}

#[test]
fn only_the_same_ssh_queue_row_recovers_files_and_changed_rows_return_to_the_draft() {
    let home = Home::new("ssh-queue-pictures");
    let mut a = start(&home);
    let open = |a: &mut App, id: &str| {
        a.far("Ofis", "/srv/proje".into());
        a.tab().chat.id = Some(id.into());
        look(a);
    };
    open(&mut a, "uzak");
    write_in(&mut a, "taslak");
    let rows = ["aynı", "düzenlendi", "başka tur", "silindi"];
    queue(&mut a, &rows);
    let file = |i: u64| home.0.join(format!("{i}.png"));
    for i in 1..=4 {
        a.tab()
            .followups
            .insert_pictures(i, pictures::kept(vec![file(i)]));
    }
    // Even a second restart before the host replies keeps the association.
    let mut a = again(a, &home);
    let receive = |a: &mut App| {
        let id = a.current().id;
        a.keep.queue_read(id);
        look(a);
    };
    open(&mut a, "yanlış");
    queue(&mut a, &rows);
    receive(&mut a);
    assert_eq!(a.current().followups.shots().count(), 0);
    open(&mut a, "uzak");
    assert_eq!(a.current().draft.text(), "taslak");
    assert!(waiting(a.current()).is_empty());
    let mut a = again(a, &home);
    open(&mut a, "uzak");
    let q = &mut a.tab().followups.queue;
    q.admit("aynı".into(), 1).unwrap();
    q.admit("yeni metin".into(), 1).unwrap();
    q.admit("başka tur".into(), 2).unwrap();
    receive(&mut a);
    let t = a.current();
    assert!(t.followups.queue.paused && t.followups.show && !t.followups.ready);
    assert_eq!(waiting(t), ["aynı", "yeni metin", "başka tur"]);
    assert_eq!(pictures::paths(t.followups.pictures(1)), [file(1)]);
    assert_eq!(t.followups.shots().count(), 1);
    assert_eq!(pictures::paths(&t.pictures), [file(2), file(3), file(4)]);
    assert_eq!(
        t.draft.text(),
        "düzenlendi\n\nbaşka tur\n\nsilindi\n\ntaslak"
    );
    assert!(t.error.contains("Uzak sıra değişti"));
    receive(&mut a);
    assert_eq!(a.current().pictures.len(), 3);
}

#[test]
fn a_message_that_another_computer_did_not_confirm_is_kept() {
    let (mut a, _) = App::new();
    a.far("Ofis", "/srv/proje".into());
    a.tab().chat.id = Some("uzak".into());
    send(&mut a, "Uzun uzun yazdığım soru");
    // It got the message, and its own log holds that.
    assert_eq!(said(&a), None);
    // The connection broke before it could say so.
    let t = a.tab();
    t.ssh.as_mut().unwrap().starting = true;
    let told = Box::new(t.chat.clone());
    t.apply_output(Output::Done(told, Err(String::new())));
    let _ = a.update(Msg::Close(0));
    assert_eq!(a.keep.shelf.len(), 1);
    a.far("Ofis", "/srv/proje".into());
    a.tab().chat.id = Some("uzak".into());
    look(&mut a);
    assert_eq!(a.current().draft.text(), "Uzun uzun yazdığım soru");
    assert!(a.current().error.contains("yanıtsız kaldı"));
}

#[test]
fn an_unconfirmed_ssh_message_survives_a_queue_refresh_beside_a_new_draft() {
    use crate::ssh::{Op, message};
    use serde_json::json;
    let home = Home::new("ssh-unanswered-and-draft");
    let mut a = start(&home);
    let open = |a: &mut App| {
        a.far("Ofis", "/srv/proje".into());
        a.tab().chat.id = Some("uzak".into());
        a.tab().ssh.as_mut().unwrap().key = 7;
        look(a);
    };
    open(&mut a);
    send(&mut a, "İlk mesaj");
    a.tab().ssh.as_mut().unwrap().starting = true;
    write_in(&mut a, "İkinci taslak");
    assert_eq!(said(&a), Some("İlk mesaj"));
    let mut a = again(a, &home);
    open(&mut a);
    let t = a.current();
    assert_eq!(t.draft.text(), "İkinci taslak");
    let space = t.ssh.as_ref().unwrap().space.clone();
    let state = json!({"version":"v2","serial":1,"paused":false,
        "rows":[{"id":1,"turn":1,"text":"Uzaktaki mesaj"}]});
    let read = json!({"unchanged":true,"queue":state});
    let _ = a.update(message(Ui::Result(
        0,
        space,
        t.id,
        t.turn,
        Op::Read(false),
        Ok((1, read)),
    )));
    let t = a.current();
    assert_eq!(waiting(t), ["Uzaktaki mesaj"]);
    assert!(t.followups.queue.paused && !t.followups.ready);
    assert_eq!(t.draft.text(), "İkinci taslak");
    assert_eq!(
        t.held.as_ref().map(|held| held.message.text.as_str()),
        Some("İlk mesaj")
    );
    assert!(!a.any_held(), "recovery must require an explicit action");
    let mut a = again(a, &home);
    open(&mut a);
    assert_eq!(a.current().draft.text(), "İkinci taslak");
    assert!(a.current().held.is_some() && !a.any_held());
    let id = a.current().id;
    let _ = a.held_act(crate::held::Act::Back(id));
    assert_eq!(a.current().draft.text(), "İlk mesaj\n\nİkinci taslak");
}
#[test]
fn a_new_chat_there_gets_what_was_written_in_one() {
    let home = Home::new("far-new");
    let mut a = start(&home);
    a.far("Ofis", "/srv/proje".into());
    write_in(&mut a, "yeni uzak taslak");
    // Written for that computer, so no chat of this one may get it.
    let mut a = again(a, &home);
    let _ = a.update(Msg::New(Connection::Claude));
    assert!(a.current().draft.is_empty());
    a.far("Ofis", "/srv/proje".into());
    look(&mut a);
    assert_eq!(a.current().draft.text(), "yeni uzak taslak");
}
#[test]
fn the_words_of_closed_chats_do_not_grow_for_ever() {
    let (mut a, _) = App::new();
    for i in 0..file::CHATS + 20 {
        open(&mut a, Connection::Codex, &format!("sohbet-{i}"));
        write_in(&mut a, "taslak");
        let _ = a.update(Msg::Close(0));
    }
    assert_eq!(a.keep.shelf.len(), file::CHATS);
}
/// Puts a picture into the message box of the chat in view.
fn picture(a: &mut App, home: &Home) -> PathBuf {
    let path = home.0.join("ekran.png");
    image::RgbImage::new(6, 4).save(&path).unwrap();
    let task = a.update(Msg::Dropped(vec![path.clone()]));
    run(a, task, |msg| matches!(msg, Msg::Picture(_)));
    assert_eq!(a.current().pictures.len(), 1);
    path
}
#[test]
fn pictures_come_back_with_their_message() {
    let home = Home::new("pictures");
    let mut a = start(&home);
    open(&mut a, Connection::Claude, "");
    picture(&mut a, &home);
    let id = a.current().id;
    let _ = a.update(Msg::Close(id));
    assert!(a.tabs.iter().all(|t| t.id != id) && toast(&a).contains("Geri al"));
    // The chat in front has one by now, and is not written over.
    picture(&mut a, &home);
    undo(&mut a);
    assert_eq!(a.current().id, id);
    assert!(a.tabs.iter().all(|t| t.pictures.len() == 1) && a.tabs.len() == 2);
    // One waits with a message, one stands alone in the box.
    let message = a.current().written();
    a.tab().followups.admit(message, 1).unwrap();
    let mut a = again(a, &home);
    let t = a.tabs.iter().find(|t| !t.followups.queue.rows().is_empty());
    let t = t.expect("the message came back");
    let waits = t.followups.queue.rows()[0].id;
    assert_eq!(pictures::paths(&t.pictures), [home.0.join("ekran.png")]);
    assert_eq!(
        t.followups.pictures(waits),
        t.followups.shots().cloned().collect::<Vec<_>>()
    );
    assert_eq!(
        t.followups.pictures(waits)[0].file.path,
        home.0.join("ekran.png")
    );
    assert!(a.tabs.iter().all(|t| t.pictures.len() == 1) && a.tabs.len() == 2);
    // They are read once more, so they can be seen.
    let task = Task::batch(a.tabs.iter().map(Tab::read_pictures));
    run(&mut a, task, |msg| matches!(msg, Msg::Picture(_)));
    let seen = |t: &Tab| {
        t.pictures
            .iter()
            .chain(t.followups.shots())
            .all(|s| s.drawn())
    };
    assert!(a.tabs.iter().all(seen));
}
#[test]
fn a_picture_that_is_gone_is_told_when_the_message_is_sent() {
    let home = Home::new("gone");
    let mut a = start(&home);
    open(&mut a, Connection::Claude, "bir");
    let path = picture(&mut a, &home);
    // The chat has a name: what was not sent waits until it is opened again.
    let id = a.current().id;
    let _ = a.update(Msg::Close(id));
    assert!(a.tabs.iter().all(|t| t.id != id) && a.keep.shelf.len() == 1);
    std::fs::remove_file(&path).unwrap();
    open(&mut a, Connection::Claude, "bir");
    let shots: Vec<_> = a
        .current()
        .pictures
        .iter()
        .map(|s| s.file.clone())
        .collect();
    assert_eq!(shots.len(), 1);
    let why = Picture::open(&shots[0].path).unwrap_err();
    assert!(why.contains("ekran.png okunamadı"), "{why}");
}
/// 0.10.0 left such a chat out, and its tab was gone.
#[test]
fn a_tab_with_more_words_than_the_file_takes_comes_back() {
    let home = Home::new("huge");
    let mut a = start(&home);
    open(&mut a, Connection::Codex, "kargo");
    write_in(&mut a, "kargo taslağı");
    open(&mut a, Connection::Codex, "rapor");
    let long: Vec<String> = (0..file::WAITING)
        .map(|n| format!("{n}{}", "\n".repeat(file::TEXT - 3)))
        .collect();
    queue(&mut a, &long.iter().map(String::as_str).collect::<Vec<_>>());
    write_in(&mut a, "yarım kalan");
    let a = again(a, &home);
    assert!(file(&home).len() <= file::BYTES);
    assert_eq!(a.current().chat.id.as_deref(), Some("rapor"));
    assert_eq!(a.current().draft.text(), "yarım kalan");
    assert!(waiting(a.current()).last() == long.last().map(String::as_str).as_ref());
    assert!(a.current().error.contains("bir kısmı saklanamadı"));
    assert!(texts(&a).contains(&"kargo taslağı".to_owned()));
}

#[test]
fn a_claimed_ssh_rows_files_survive_restart_but_an_accepted_row_stays_gone() {
    use crate::ssh::{Op, message};
    use serde_json::json;
    for result in ["interrupted", "ours", "other", "unproven", "still running"] {
        let home = Home::new("ssh-claim");
        let file = home.0.join("waiting.png");
        let mut a = start(&home);
        let open = |a: &mut App| {
            a.far("Ofis", "/srv/site".into());
            let t = a.tab();
            t.chat.id = Some("s1".into());
            t.ssh.as_mut().unwrap().key = 7;
            look(a);
        };
        open(&mut a);
        a.ssh
            .links
            .values_mut()
            .next()
            .unwrap()
            .features
            .push("delivery-v1".into());
        queue(&mut a, &["waiting"]);
        a.tab()
            .followups
            .insert_pictures(1, pictures::kept(vec![file.clone()]));
        a.tab().ssh.as_mut().unwrap().files.push("a".repeat(24));
        let _ = a.dequeue();
        let snapshot = words(a.current(), None);
        assert!(snapshot.text.is_empty() && snapshot.queue.is_empty());
        assert_eq!(snapshot.remote.len(), 1);
        assert_eq!(
            snapshot.remote[0].message.pictures,
            std::slice::from_ref(&file)
        );
        let ticket = &snapshot.remote[0].delivery;
        assert_eq!(ticket.len(), 32);
        let mut a = again(a, &home);
        open(&mut a);
        let t = a.current();
        let space = t.ssh.as_ref().unwrap().space.clone();
        let mut state = json!({"version":"v2","serial":1,"paused":false,"accepted":[1],"rows":[]});
        match result {
            "interrupted" | "still running" => {
                state = json!({"version":"v2","serial":1,"paused":true,
                    "rows":[{"id":1,"turn":1,"text":"waiting"}]});
                if result == "interrupted" {
                    state["uncertain"] = json!(1);
                } else {
                    state["claimed"] = json!(ticket);
                }
            }
            "ours" => state["accepted_deliveries"] = json!({"1":ticket}),
            "other" => state["accepted_deliveries"] = json!({"1":"f".repeat(32)}),
            _ => {}
        }
        let read = json!({"unchanged":true,"queue":state});
        let reply = Ui::Result(0, space, t.id, t.turn, Op::Read(false), Ok((1, read)));
        let _ = a.update(message(reply));
        let t = a.current();
        if matches!(result, "other" | "unproven") {
            assert_eq!(t.draft.text(), "waiting");
            assert_eq!(pictures::paths(&t.pictures), [file]);
            assert!(t.followups.queue.rows().is_empty());
            continue;
        }
        assert!(t.draft.is_empty() && t.pictures.is_empty());
        assert_eq!(
            t.followups.queue.rows().len(),
            usize::from(result != "ours")
        );
        if result == "still running" {
            assert_eq!(&words(t, None).remote[0].delivery, ticket);
        }
        if result != "ours" {
            assert!(t.followups.queue.paused && !t.followups.ready);
            assert_eq!(pictures::paths(t.followups.pictures(1)), [file]);
        }
    }
}

#[test]
fn staged_handoff_survives_restart_on_the_same_host_and_assistant_only() {
    let home = Home::new("staged-handoff");
    let mut a = start(&home);
    a.far("Ofis", "/srv/proje".into());
    queue(&mut a, &["last", "first"]);
    let image = home.0.join("still-here.png");
    let f = &mut a.tab().followups;
    f.queue.earlier(2);
    f.insert_pictures(2, pictures::kept(vec![image.clone()]));
    f.staged = true;
    let mut a = again(a, &home);
    a.far("Ofis", "/srv/proje".into());
    a.tab().chat.connection = Connection::Codex;
    look(&mut a);
    assert!(waiting(a.current()).is_empty());
    a.far("Ofis", "/srv/proje".into());
    look(&mut a);
    let t = a.current();
    assert_eq!(waiting(t), ["first", "last"]);
    assert!(t.followups.staged && t.followups.queue.paused && !t.followups.ready);
    assert_eq!(pictures::paths(t.followups.pictures(2)), [image]);
    assert!(t.followups.pictures(1).is_empty());
}

#[test]
fn ssh_handoff_checkpoints_the_source_before_the_host_can_detach_it() {
    for restart in [true, false] {
        for move_all in [true, false] {
            recover_handoff(restart, move_all);
        }
    }
}

fn recover_handoff(restart: bool, move_all: bool) {
    use crate::{
        follow::Action,
        ssh::{Op, message},
        transfer::Act,
    };
    use serde_json::json;
    let home = Home::new("handoff-checkpoint");
    let mut a = start(&home);
    a.far("Ofis", "/srv/proje".into());
    a.ssh_offers(&["claude", "codex"]);
    let t = a.tab();
    t.chat.id = Some("source".into());
    let s = t.ssh.as_mut().unwrap();
    s.key = 7;
    s.queue_version = "before".into();
    queue(&mut a, &["waiting 1", "waiting 2"]);
    let image = home.0.join("waiting.png");
    a.tab()
        .followups
        .insert_pictures(1, pictures::kept(vec![image.clone()]));
    let file = home.0.join("desktop-keep.json");
    let heard = a.far_tells_back(move |v| {
        let data = std::fs::read(&file).unwrap();
        let (saved, _) = Kept::decode(&data).unwrap();
        let source = saved
            .chats
            .iter()
            .find(|e| e.id.as_deref() == Some("source"))
            .unwrap();
        assert!(source.words.staged);
        assert_eq!(source.words.remote.len(), 2);
        assert_eq!(source.words.remote[1].message.text, "waiting 2");
        assert_eq!(v["change"], "handoff");
        serde_json::json!({"serial":2,"rows":[],"version":"after"})
    });
    let id = a.current().id;
    let _ = a.update(Msg::Transfer(id, Act::Continue(Connection::Codex)));
    let task = a.update(Msg::Transfer(id, Act::MoveQueue));
    // The host committed. The UI never got its acknowledgement.
    let replies = crate::testing::answers(task);
    assert!(replies.iter().any(|m| matches!(m, Msg::Ssh(event) if matches!(event.as_ref(), Ui::Result(_,_,_,_,Op::Queue,Ok(_))))));
    assert_eq!(heard.lock().unwrap().len(), 1);
    if restart {
        drop(a);
        a = start(&home);
        a.far("Ofis", "/srv/proje".into());
        a.ssh_offers(&["claude", "codex"]);
        a.tab().chat.id = Some("source".into());
        a.tab().ssh.as_mut().unwrap().key = 7;
        look(&mut a);
    } else {
        let profile = a.ssh_link().unwrap().profile.id();
        let _ = a.update(message(Ui::Disconnect(profile)));
        assert!(a.current().ssh.as_ref().unwrap().lost);
        a.tab().ssh.as_mut().unwrap().lost = false;
    }
    let heard = a.far_hears();
    assert_eq!(waiting(a.current()), ["waiting 1", "waiting 2"]);
    assert!(a.current().followups.queue.paused && !a.current().followups.ready);
    assert!(!a.current().detached_queue());
    // Before the fresh read neither the source nor a new assistant can
    // send the locally staged head.
    let id = a.current().id;
    let _ = a.update(Msg::Queue(Action::DraftHead(id, 1)));
    assert!(a.current().draft.is_empty());
    let t = a.current();
    let space = t.ssh.as_ref().unwrap().space.clone();
    let state = json!({"serial":2,"version":"after","accepted":[],"rows":[]});
    let read = json!({"unchanged":true,"queue":state});
    let _ = a.update(message(Ui::Result(
        0,
        space,
        id,
        t.turn,
        Op::Read(false),
        Ok((1, read)),
    )));
    assert!(a.current().detached_queue(), "{}", a.current().error);
    if move_all {
        let _ = a.update(Msg::Transfer(id, Act::Continue(Connection::Codex)));
        let task = a.update(Msg::Transfer(id, Act::MoveQueue));
        let _ = crate::testing::answers(task);
        let t = a.current();
        assert_eq!(t.chat.connection, Connection::Codex, "{}", t.error);
        assert!(t.chat.id.is_none() && t.draft.is_empty());
        assert_eq!(waiting(t), ["waiting 1", "waiting 2"]);
        assert_eq!(pictures::paths(t.followups.pictures(1)), [image]);
    } else {
        let _ = a.update(Msg::Queue(Action::DraftHead(id, 1)));
        let _ = a.update(Msg::Queue(Action::DraftHead(id, 1)));
        let t = a.current();
        assert_eq!(t.draft.text(), "waiting 1");
        assert_eq!(pictures::paths(&t.pictures), [image]);
        assert_eq!(waiting(t), ["waiting 2"]);
    }
    assert!(a.current().followups.queue.paused && !a.current().followups.ready);
    let heard = heard.lock().unwrap();
    assert!(
        heard
            .iter()
            .all(|r| r["op"] != "send" && r["op"] != "queue")
    );
}

#[test]
fn ssh_handoff_rejects_an_unrecoverable_or_superseded_checkpoint() {
    let home = Home::new("handoff-blocked");
    let mut a = start(&home);
    a.far("Ofis", "/srv/proje".into());
    a.tab().chat.id = Some("source".into());
    queue(&mut a, &["waiting"]);
    a.tab().followups.staged = true;
    // Relative paths cannot be restored safely on the next launch.
    a.tab()
        .followups
        .insert_pictures(1, pictures::kept(vec!["relative.png".into()]));
    assert!(a.queue_checkpoint()().is_err());
    a.tab().followups.insert_pictures(1, Vec::new());
    let save = a.queue_checkpoint();
    // The user disabled saving before the pending write ran.
    a.prefs.resume = false;
    let task = a.keep_switched();
    run(&mut a, task, |msg| matches!(msg, Msg::Keep(_)));
    assert!(save().is_err());
    assert!(file(&home).is_empty());
    assert_eq!(waiting(a.current()), ["waiting"]);
}

#[test]
fn queued_selection_survives_restart_and_rejects_replacement() {
    let home = Home::new("selection-version");
    let mut app = start(&home);
    open(&mut app, Connection::Claude, "");
    let path = picture(&mut app, &home);
    let message = app.current().written();
    app.tab().followups.admit(message, 1).unwrap();
    app.tab().pictures.clear();
    let app = again(app, &home);
    let tab = app
        .tabs
        .iter()
        .find(|t| !t.followups.queue.rows().is_empty())
        .unwrap();
    let id = tab.followups.queue.rows()[0].id;
    let shot = &tab.followups.pictures(id)[0];
    shot.verify_selection().unwrap();
    std::fs::write(path, b"replacement").unwrap();
    let reason = shot.verify_selection().unwrap_err();
    assert!(
        reason.contains("ekran.png") && reason.contains("değişti"),
        "{reason}"
    );
}
