use super::*;
use crate::{
    app::Doc,
    testing::{Window, answers},
};

fn take(a: &mut App, task: Task<Msg>) {
    for msg in answers(task) {
        let task = a.update(msg);
        take(a, task)
    }
}
fn chat(a: &mut App, id: &str) {
    a.tab().chat.id = Some(id.into());
    a.tab().title = "Rapor".into();
    a.tab().add_doc(Doc::new(true, "Rapor nerede?".into()));
    a.tab()
        .add_doc(Doc::new(false, "Rapor hazır, uzun uzun.".into()));
}
#[test]
fn the_times_fit_the_clock_on_the_wall() {
    let _clock = time::pin(|_| time::ISTANBUL);
    // 10:40 on Monday, 21 December 2026.
    let now = 1_797_838_800;
    let told = |at: i64| (time::day(at) - time::day(now), time::clock(at));
    assert_eq!(told(When::In(120).at(now)), (0, "12:40".into()));
    assert_eq!(told(When::Tomorrow.at(now)), (1, "09:00".into()));
    assert_eq!(told(When::Monday.at(now)), (7, "09:00".into()));
    assert_eq!(told(next(now, 15 * 60)), (0, "15:00".into()));
    assert_eq!(told(next(now, 9 * 60)), (1, "09:00".into()));
}
#[test]
fn a_message_comes_back_here_and_over_ssh() {
    let _profile = crate::platform::memory_profile();
    for far in [false, true] {
        let mut a = App::new().0;
        if far {
            a.ssh_saved();
            a.far("Ofis", std::env::temp_dir())
        }
        chat(&mut a, "s1");
        let task = a.update(Act::Open(Some(1)).into());
        take(&mut a, task);
        let seen = Window::new().texts(&a);
        assert!(seen.iter().any(|t| t == "2 saat sonra"), "{seen:?}");
        let task = a.update(Act::At(When::In(120)).into());
        take(&mut a, task);
        assert!(a.extra.card.is_none());
        let task = a.remind_look();
        take(&mut a, task);
        assert_eq!(a.extra.reminders.all[0]["told"], Value::Null, "not yet");
        a.extra.reminders.all[0]["at"] = json!(time::now() - 1);
        a.toast = None;
        let task = a.remind_look();
        take(&mut a, task);
        assert!(a.toast.as_ref().unwrap().words().contains("Rapor"));
        // It is said once, and stays in the list until somebody looks.
        a.toast = None;
        let task = a.remind_look();
        take(&mut a, task);
        assert!(a.toast.is_none());
        let id = a.extra.reminders.all[0]["id"].as_u64().unwrap();
        a.tab().follow = true;
        let task = a.update(Act::Go(id).into());
        take(&mut a, task);
        assert!(a.extra.reminders.all.is_empty() && a.extra.reminders.seek.is_none());
        assert!(!a.current().follow, "the message was looked for");
    }
}
#[test]
fn a_reminder_that_was_deleted_comes_back_at_its_place() {
    let _profile = crate::platform::memory_profile();
    let mut a = App::new().0;
    let all = [1, 2, 3].map(|id| json!({"id":id,"at":time::now() + 600,"title":"Rapor"}));
    a.extra.reminders.all = all.to_vec();
    let task = a.update(Act::Drop(2).into());
    take(&mut a, task);
    assert_eq!(a.extra.reminders.all.len(), 2);
    let task = a.update(Msg::ToastAction);
    take(&mut a, task);
    assert_eq!(a.extra.reminders.all, all);
}
#[test]
fn a_window_tells_only_of_its_own_computer_unless_nobody_else_does() {
    let v = json!({"at":1000,"computer":"ofis"});
    assert!(due(&v, 1000, Some("ofis")) && !due(&v, 999, Some("ofis")));
    assert!(!due(&v, 1000, None) && due(&v, 1000 + LATE, None));
    let own = json!({"at":1000,"computer":""});
    assert!(due(&own, 1000, None) && !due(&own, 1000, Some("ofis")));
}
