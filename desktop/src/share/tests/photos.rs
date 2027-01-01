use super::*;
use crate::worker::Handle;
use huddlemux_core::remote::attachments::caption;
use iced::widget::text_editor::Content;

const SAMPLE: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";

fn write() -> Rights {
    Rights {
        write: true,
        ..Rights::default()
    }
}
fn order(h: &Hub, text: &str) -> Value {
    let s = h.0.lock().unwrap();
    let p = &s.slots[0];
    json!({"op":"photograph-123456","rev":p.revision,"model":p.model,"text":text,"images":[SAMPLE]})
}

#[test]
fn a_large_upload_needs_a_current_writer_and_exactly_one_csrf_header() {
    let (hub, ..) = room(Connection::OpenAI);
    let (t, x) = pair(&hub, write());
    let cookie = format!("__Host-huddlemux-8743={t}");
    let mut headers = HashMap::from([
        ("host".to_owned(), "pc.lab.ts.net:8743"),
        ("cookie".into(), cookie.as_str()),
        ("x-huddlemux-csrf".into(), x.as_str()),
    ]);
    assert!(hub.allows_upload(&headers));
    headers.insert("x-ortak-csrf".into(), x.as_str());
    assert!(!hub.allows_upload(&headers));
    headers.remove("x-huddlemux-csrf");
    assert!(hub.allows_upload(&headers));
    headers.insert("x-ortak-csrf".into(), "other");
    assert!(!hub.allows_upload(&headers));
    headers.insert("x-ortak-csrf".into(), x.as_str());
    hub.0
        .lock()
        .unwrap()
        .devices
        .get_mut(&t)
        .unwrap()
        .rights
        .write = false;
    assert!(!hub.allows_upload(&headers));
    hub.0
        .lock()
        .unwrap()
        .devices
        .get_mut(&t)
        .unwrap()
        .rights
        .write = true;
    hub.deadline(Instant::now());
    assert!(!hub.allows_upload(&headers));
}

#[test]
fn photo_orders_require_a_writable_api_chat_and_a_valid_image_set() {
    for connection in [Connection::OpenAI, Connection::Claude] {
        let (hub, id, _) = room(connection);
        let path = format!("sessions/{id}/messages");
        let mut body = order(&hub, "hello");
        let (t, x) = pair(&hub, Rights::default());
        assert!(matches!(
            call(&hub, &path, &t, &x, body.clone()),
            Page::Denied
        ));
        let (t, x) = pair(&hub, write());
        if !connection.api() {
            assert!(matches!(
                call(&hub, &path, &t, &x, body.clone()),
                Page::Denied
            ));
        }
        for invalid in [Value::Null, json!([]), json!(SAMPLE), json!([null])] {
            body["images"] = invalid;
            assert!(matches!(
                call(&hub, &path, &t, &x, body.clone()),
                Page::Denied
            ));
        }
        if connection.api() {
            body["images"] = json!([SAMPLE, "invalid"]);
            let Page::Json(answer, _) = call(&hub, &path, &t, &x, body.clone()) else {
                panic!("an upload failure is distinct from a revoked device")
            };
            assert_eq!(
                serde_json::from_str::<Value>(&answer).unwrap()["state"],
                "upload_failed"
            );
            assert!(hub.0.lock().unwrap().queue.is_empty());
        }
        let new = format!("projects/{id}/sessions");
        assert!(matches!(
            call(&hub, &new, &t, &x, order(&hub, "hi")),
            Page::Denied
        ));
        let mut large = order(&hub, "hi");
        large.as_object_mut().unwrap().remove("images");
        large["extra"] = json!("a".repeat(105 * 1024));
        assert!(matches!(call(&hub, &path, &t, &x, large), Page::Denied));
        assert!(hub.0.lock().unwrap().queue.is_empty());
    }
}

#[test]
fn a_phone_send_keeps_the_checkpoint_task_without_switching_tabs() {
    use crate::{app::Msg, extra, suite};
    let _profile = crate::platform::memory_profile();
    for photo in [false, true] {
        let (hub, id, mut tab) = room(Connection::OpenAI);
        let (worker, inbox) = Handle::idle();
        tab.worker = Some(worker);
        let mut app = App::new().0;
        app.prefs.auto_checkpoint = true;
        let front = app.current().id;
        app.tabs.push(tab);
        let (t, x) = pair(&hub, write());
        let mut body = order(&hub, "check");
        if !photo {
            body.as_object_mut().unwrap().remove("images");
        }
        let path = format!("sessions/{id}/messages");
        assert!(matches!(call(&hub, &path, &t, &x, body), Page::Json(..)));
        let messages = crate::testing::answers(hub.consume(&mut app));
        assert_eq!(app.current().id, front);
        assert!(!app.behind);
        assert!(inbox.try_recv().is_ok());
        // The fixture is outside Git. The result, including a skipped snapshot,
        // proves the background task ran instead of being dropped on dispatch.
        let checkpoints = messages.iter().filter(|m| {
            matches!(
                m,
                Msg::Extra(extra::Act::Suite(suite::Act::CpSilentLoaded(..)))
            )
        });
        assert_eq!(checkpoints.count(), 1);
    }
}

#[test]
fn a_retried_phone_photo_reaches_the_worker_once_and_leaves_the_local_draft_alone() {
    for (connection, text) in [(Connection::OpenAI, ""), (Connection::Anthropic, "look")] {
        let (hub, id, mut tab) = room(connection);
        let (worker, inbox) = Handle::idle();
        tab.worker = Some(worker);
        tab.draft = Content::with_text("unsent");
        tab.pictures = crate::pictures::kept(vec!["mine.png".into()]);
        let (mut app, _) = App::new();
        app.tabs = vec![tab];
        let path = format!("sessions/{id}/messages");
        let (t, x) = pair(&hub, write());
        let body = order(&hub, text);
        let send = |body| call(&hub, &path, &t, &x, body);
        for _ in 0..2 {
            assert!(matches!(send(body.clone()), Page::Json(..)));
        }
        let mut changed = body.clone();
        changed["images"] = json!([SAMPLE, SAMPLE]);
        assert!(matches!(send(changed), Page::Conflict));
        let _ = hub.consume(&mut app);
        let Page::Json(response, _) = send(body) else {
            panic!()
        };
        assert_eq!(
            serde_json::from_str::<Value>(&response).unwrap()["state"],
            "accepted"
        );
        let Command::Send(m) = inbox.try_recv().unwrap().cmd else {
            panic!()
        };
        assert_eq!(m.text, if text.is_empty() { caption(1) } else { text });
        assert!(inbox.try_recv().is_err());
        assert_eq!(m.pictures.len(), 1);
        let file = &m.pictures[0].file;
        assert!(file.known() && file.path.is_file());
        assert_eq!(app.current().draft.text().trim(), "unsent");
        assert_eq!(
            app.current().pictures[0].file.path,
            PathBuf::from("mine.png")
        );
        let Page::Json(history, _) = call(&hub, &format!("sessions/{id}"), &t, "", Value::Null)
        else {
            panic!()
        };
        assert!(!history.contains(SAMPLE) && !history.contains(&file.name()));
        assert_eq!(
            serde_json::from_str::<Value>(&history).unwrap()["messages"][1]["pictures"],
            1
        );
    }
}

#[test]
fn a_revoked_or_stale_photo_is_discarded_before_dispatch() {
    for change in ["rights", "model", "session", "unshared", "closed"] {
        let (hub, id, mut tab) = room(Connection::OpenAI);
        let (worker, inbox) = Handle::idle();
        tab.worker = Some(worker);
        let (mut app, _) = App::new();
        app.tabs = vec![tab];
        let (t, x) = pair(&hub, write());
        let path = format!("sessions/{id}/messages");
        let data = order(&hub, "test");
        assert!(matches!(call(&hub, &path, &t, &x, data), Page::Json(..)));
        let photo = {
            let mut s = hub.0.lock().unwrap();
            match change {
                "model" => app.tab().chat.model = Some("new-model".into()),
                "session" => app.tab().chat.id = Some("different".into()),
                "unshared" => s.slots.clear(),
                "closed" => app.tabs.clear(),
                _ => s.devices.get_mut(&t).unwrap().rights.write = false,
            }
            let Act::Send(_, Some(upload)) = &s.queue[0].act else {
                panic!()
            };
            upload.pictures()[0].path.clone()
        };
        assert!(photo.is_file());
        let _ = hub.consume(&mut app);
        assert!(!photo.exists() && inbox.try_recv().is_err());
        let Page::Json(response, _) =
            call(&hub, "operations/photograph-123456", &t, &x, Value::Null)
        else {
            panic!("missing receipt for {change}")
        };
        assert_eq!(
            serde_json::from_str::<Value>(&response).unwrap()["state"],
            "conflict",
            "{change}"
        );
    }
}
