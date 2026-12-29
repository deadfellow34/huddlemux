use super::*;
use crate::{
    data::Library,
    probes::Probes,
    testing::{WINDOW, Window},
    worker::Handle,
};
use huddlemux_core::{
    allowance::{self, Card},
    connection::Profile,
    failure::{Failure, Kind},
    json,
};
use iced::widget::text_editor;
use std::sync::Arc;

const HOUR: i64 = 3600;

/// What Claude Code tells about the short quota.
fn reading(used: u32, reset: i64) -> Vec<Card> {
    let part = f64::from(used) / 100.;
    let text =
        format!(r#"{{"rateLimitType":"five_hour","utilization":{part},"resetsAt":{reset}}}"#);
    allowance::claude_event(&json::parse(text.as_bytes()).unwrap(), time::now())
}
fn app() -> App {
    let (mut a, _) = App::new();
    let _ = a.update(Msg::Size(WINDOW));
    a.left = false;
    a.focused = true;
    let t = a.tab();
    t.chat.connection = Connection::Claude;
    t.chat.cwd = std::env::temp_dir();
    t.worker = Some(Handle::idle().0);
    t.turn = 1;
    a
}
/// What stands over the page after the next thing that happens.
fn said(a: &mut App) -> Option<String> {
    let _ = a.update(Msg::ToastTime);
    a.toast.as_ref()?;
    let texts = Window::new().texts(a);
    let words = texts.iter().find(|t| t.starts_with("Claude’un"));
    Some(words.expect("the words of the toast").clone())
}

#[test]
fn a_chat_says_once_that_its_quota_ends() {
    let mut a = app();
    let reset = time::now() + 3 * HOUR + 600;
    a.tab().limits = reading(80, reset);
    assert_eq!(said(&mut a), None);
    a.tab().limits = reading(92, reset);
    let words = "Claude’un 5 saatlik kotasında %8 kaldı. 3sa 10dk sonra yenilenir.";
    // The seconds that have passed can take one minute off.
    let later = words.replace("10dk", "9dk");
    let told = said(&mut a).expect("a word about it");
    assert!([words, &later].contains(&told.as_str()), "{told}");
    let usage = |m: &Msg| matches!(m, Msg::Page(Page::Usage));
    let mut w = Window::new();
    w.texts(&a);
    assert!(w.clicked(&a, "Kullanımı aç").iter().any(usage));
    // The same period, read again, and a little off.
    a.toast = None;
    a.tab().limits = reading(97, reset - 40);
    assert_eq!(said(&mut a), None);
    // The next one.
    a.tab().limits = reading(100, reset + 5 * HOUR);
    let told = said(&mut a).expect("a word about the next period");
    assert!(
        told.starts_with("Claude’un 5 saatlik kotası doldu."),
        "{told}"
    );
}

#[test]
fn whoever_only_looks_at_a_chat_is_not_warned() {
    let mut a = app();
    a.tab().limits = reading(95, time::now() + HOUR);
    a.tab().turn = 0;
    assert_eq!(said(&mut a), None);
    // A message was sent.
    a.tab().turn = 1;
    assert!(said(&mut a).is_some());
}

#[test]
fn it_waits_until_the_user_can_read_it() {
    let low = || reading(95, time::now() + HOUR);
    let mut a = app();
    a.tab().limits = low();
    a.focused = false;
    assert_eq!(said(&mut a), None);
    a.focused = true;
    // Something else can still be undone.
    let _ = a.toast(Toast::new("Sohbet arşivlendi.").action("Geri al", Msg::Seen));
    let _ = a.update(Msg::ToastTime);
    assert!(Window::new().spot(&a, "Geri al").is_some());
    a.toast = None;
    assert!(said(&mut a).is_some());
    // Switched off, for a chat without a quota, and on the page that shows it in red.
    let mut a = app();
    a.tab().limits = low();
    a.prefs.warn_low = false;
    assert_eq!(said(&mut a), None);
    a.prefs.warn_low = true;
    a.tab().chat.connection = Connection::Anthropic;
    assert_eq!(said(&mut a), None);
    a.tab().chat.connection = Connection::Claude;
    a.page = Page::Usage;
    assert_eq!(said(&mut a), None);
    a.page = Page::Chat;
    assert_eq!(said(&mut a), None, "it was seen there");
}

/// The last turn of the chat ended because nothing was left.
fn used_up(answer: &str) -> App {
    let mut a = app();
    let dir = a.current().chat.cwd.clone();
    a.diagnostics = Probes::sample(&dir, time::now());
    let t = a.tab();
    t.add_doc(crate::app::Doc::new(true, "Önbelleği ekle".into()));
    t.add_doc(crate::app::Doc::new(false, "Ekledim.".into()));
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Testleri çalıştır".into(), None);
    t.docs.last_mut().unwrap().append(answer);
    let attempt = t.attempt().unwrap();
    attempt.finish(true, false, false);
    attempt.failure = Some(Failure::of(Kind::Quota));
    t.busy = false;
    a
}
fn press(a: &mut App, title: &str) {
    let mut w = Window::new();
    w.settle_on(a, title);
}

#[test]
fn another_assistant_takes_over_and_the_question_waits_in_its_box() {
    let mut a = used_up("");
    assert_eq!(a.stand_in(), Some(Connection::Codex));
    press(&mut a, "Codex ile sürdür · kota bilinmiyor");
    let plan = a.current().carry.as_ref().expect("automatic handoff");
    let rows: Vec<_> = plan.excerpts.iter().map(|e| e.text.as_str()).collect();
    assert_eq!(rows, ["Önbelleği ekle", "Ekledim."]);
    let t = a.current();
    assert!(t.transfer.is_none() && t.due.is_none() && !t.busy);
    assert_eq!(t.docs.len(), 2);
    assert_eq!(t.chat.connection, Connection::Codex);
    assert_eq!(t.draft.text().trim(), "Testleri çalıştır");
}

#[test]
fn what_was_answered_or_is_being_written_stays_where_it_is() {
    // A part of the answer: the question belongs to what was said.
    let mut a = used_up("İlk test geçti.");
    press(&mut a, "Codex ile sürdür · kota bilinmiyor");
    let t = a.current();
    assert_eq!(t.carry.as_ref().unwrap().excerpts.len(), 4);
    assert!(t.draft.text().trim().is_empty());
    // Other words are in the box.
    let mut a = used_up("");
    a.tab().draft = text_editor::Content::with_text("Sonra bak");
    press(&mut a, "Codex ile sürdür · kota bilinmiyor");
    let t = a.current();
    assert_eq!(t.draft.text().trim(), "Sonra bak");
    assert_eq!(t.carry.as_ref().unwrap().excerpts.len(), 3);
}

#[test]
fn nobody_takes_over_who_is_missing_or_used_up_too() {
    let sees = |a: &App, title: &str| Window::new().spot(a, title).is_some();
    let mut a = used_up("");
    let mut cards = reading(100, time::now() + HOUR);
    cards[0].provider = Connection::Codex.provider();
    let other = Some(Connection::LocalAcp(Profile::Antigravity));
    // Codex itself has just said so, before the logs were read again.
    let _ = a.update(Msg::Quota(Connection::Codex.provider(), Ok(cards.clone())));
    assert_eq!(a.stand_in(), other);
    a.asked = Default::default();
    assert_eq!(a.stand_in(), Some(Connection::Codex));
    a.library = Arc::new(Library {
        cards,
        ..Default::default()
    });
    assert_eq!(a.stand_in(), other);
    a.diagnostics = Probes::default();
    assert_eq!(a.stand_in(), None);
    assert!(sees(&a, "Kullanımı aç") && !sees(&a, "Codex ile sürdür"));
}

fn far() -> App {
    let mut a = app();
    a.far("Ofis", "/srv/proje".into());
    a.ssh_offers(&["claude", "codex", "agy"]);
    a.usage.owner = a.usage_owner();
    a
}

fn quota(c: Connection, used: u32) -> Card {
    let mut cards = reading(used, time::now() + HOUR);
    cards[0].provider = c.provider();
    cards.remove(0)
}

#[test]
fn ssh_prefers_measured_quota_and_skips_exhausted_and_stale_readings() {
    let mut a = far();
    let other = Connection::LocalAcp(Profile::Antigravity);
    assert_eq!(a.stand_in_choice(), Some((Connection::Codex, true)));
    a.usage.report.cards.push(quota(other, 35));
    assert_eq!(a.stand_in_choice(), Some((other, false)));
    assert_eq!(
        a.alternative_line().as_deref(),
        Some("Antigravity’de 5 saatlik %65 kaldı")
    );
    a.usage.report.cards.push(quota(Connection::Codex, 100));
    assert_eq!(a.stand_in(), Some(other));
    a.usage.report.cards[0] = quota(other, 100);
    assert_eq!(a.stand_in(), None);
    a.usage.report.cards[1].windows[0].reset = Some(time::now() - 1);
    assert_eq!(a.stand_in_choice(), Some((Connection::Codex, true)));
}

#[test]
fn ssh_never_uses_local_or_another_hosts_limits() {
    let mut a = far();
    let other = Connection::LocalAcp(Profile::Antigravity);
    let local = vec![quota(Connection::Codex, 100), quota(other, 10)];
    a.library = Arc::new(Library {
        cards: local.clone(),
        ..Default::default()
    });
    a.asked.cards = local.clone();
    a.usage.report.cards = local;
    a.usage.owner = "local".into();
    assert_eq!(a.stand_in_choice(), Some((Connection::Codex, true)));
    a.usage.owner = a.usage_owner();
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    a.ssh.links.get_mut(&space).unwrap().generation += 1;
    assert_eq!(a.stand_in_choice(), Some((Connection::Codex, true)));
    a.tab().chat.connection = Connection::Codex;
    a.tab().limits = vec![quota(Connection::Codex, 100)];
    a.far("Ev", "/srv/proje".into());
    a.ssh_offers(&["claude", "codex", "agy"]);
    assert_eq!(a.stand_in_choice(), Some((Connection::Codex, true)));
    a.tab().ssh.as_mut().unwrap().space = space;
    assert_eq!(a.stand_in_choice(), Some((other, true)));
}

#[test]
fn ssh_quota_failure_labels_unknown_fallback() {
    let mut a = far();
    let t = a.tab();
    t.turn += 1;
    t.busy = true;
    t.begin_attempt("Testleri çalıştır".into(), None);
    let attempt = t.attempt().unwrap();
    attempt.finish(true, false, false);
    attempt.failure = Some(Failure::of(Kind::Quota));
    t.busy = false;
    let texts = Window::new().texts(&a);
    assert!(
        texts.contains(&"Codex ile sürdür · kota bilinmiyor".into()),
        "{texts:?}"
    );
}

#[test]
fn ssh_antigravity_uses_only_the_default_models_quota_group() {
    let mut a = far();
    let other = Connection::LocalAcp(Profile::Antigravity);
    let space = a.current().ssh.as_ref().unwrap().space.clone();
    let cards = br#"{"groups":[
        {"group":"Pro","models":["pro-2"],"remainingPercent":70,"remainingCount":5},
        {"group":"Flash","models":["flash-2"],"remainingPercent":0,"remainingCount":0}
    ]}"#;
    a.usage.report.cards = allowance::agy(&json::parse(cards).unwrap(), time::now());
    assert_eq!(a.usage.report.cards.len(), 2);
    for (model, expected) in [
        ("PRO-2", Some(true)),
        ("Flash", Some(false)),
        ("other", None),
    ] {
        a.ssh.links.get_mut(&space).unwrap().providers[2]["default"] = model.into();
        assert_eq!(a.alternative_quota(other, time::now()), expected);
    }
}

#[test]
fn local_fallback_checks_live_units_before_recommending_a_provider() {
    let mut a = used_up("");
    let agy = Connection::LocalAcp(Profile::Antigravity);
    let cards = |left, at| {
        let msg = format!(r#"{{"groups":[{{"group":"Pro","remainingCount":{left}}}]}}"#);
        let mut cards = allowance::agy(&json::parse(msg.as_bytes()).unwrap(), at);
        cards.push(quota(Connection::Codex, 100));
        cards
    };
    a.asked.cards = cards(0, time::now());
    assert_eq!(a.stand_in_choice(), None);
    assert_eq!(a.alternative_line(), None);
    a.asked.cards = cards(1, time::now());
    assert_eq!(a.stand_in_choice(), Some((agy, false)));
    assert_eq!(
        a.alternative_line().as_deref(),
        Some("Antigravity’de 1 istek kaldı")
    );
    a.asked.cards.pop();
    assert_eq!(
        a.stand_in_choice(),
        Some((agy, false)),
        "measured beats unknown"
    );
    a.asked.cards = cards(0, time::now() - 2 * HOUR);
    assert_eq!(a.stand_in_choice(), Some((agy, true)), "stale is unknown");
    assert_eq!(a.alternative_line(), None, "nobody has measured it");
}

#[test]
fn model_limit_after_two_general_limits_can_trigger_a_warning() {
    let mut a = app();
    a.prefs.quota_warn_at = 85;
    a.prefs.warn_low = true;
    let reset = time::now() + HOUR;
    let mut cards = reading(40, reset);
    cards[0].windows[0].minutes = 10080;
    cards[0].windows[0].period = "Haftalık".into();
    let short = reading(20, reset)[0].windows[0].clone();
    let mut opus = reading(95, reset)[0].windows[0].clone();
    opus.minutes = 10080;
    opus.period = "Haftalık · Opus".into();
    opus.scope = "Opus".into();
    cards[0].windows.extend([short, opus]);
    a.tab().limits = cards;
    a.tab().state.model = "claude-sonnet".into();
    assert_eq!(said(&mut a), None);
    a.tab().state.model = "claude-opus-5-6[1m]".into();
    assert!(said(&mut a).is_some_and(|s| s.contains("Opus") && s.contains("%5")));
    a.toast = None;
    a.tab().limits[0].windows.reverse();
    assert_eq!(said(&mut a), None);
    let mut b = app();
    b.prefs.quota_warn_at = 85;
    b.tab().limits = a.current().limits.clone();
    b.tab().state.model = "claude-opus-5-6[1m]".into();
    b.tab().limits[0].windows.last_mut().unwrap().remaining = Some(10.);
    assert!(
        said(&mut b).is_some_and(|s| s.contains("Opus")),
        "warn about the tightest limit first"
    );
}

#[test]
fn ssh_and_local_fallback_match_for_count_only_limits() {
    let mut local = used_up("");
    let mut remote = far();
    let agy = Connection::LocalAcp(Profile::Antigravity);
    for (left, age, expected) in [(1, 0, Some(true)), (0, 0, Some(false)), (0, 2 * HOUR, None)] {
        let raw = format!(r#"{{"groups":[{{"group":"Pro","remainingCount":{left}}}]}}"#);
        let now = time::now();
        let cards = allowance::agy(&json::parse(raw.as_bytes()).unwrap(), now - age);
        remote.usage.report.cards = cards.clone();
        local.asked.cards = cards;
        assert_eq!(local.alternative_quota(agy, now), expected);
        assert_eq!(remote.alternative_quota(agy, now), expected);
    }
}

#[test]
fn an_exhausted_irrelevant_model_group_does_not_raise_a_warning() {
    let mut a = app();
    let t = a.tab();
    t.chat.connection = Connection::LocalAcp(Profile::Antigravity);
    t.state.model = "pro-2".into();
    let groups = br#"{"groups":[
        {"group":"Pro","models":["pro-2"],"remainingCount":1},
        {"group":"Flash","models":["flash-2"],"remainingCount":0}
    ]}"#;
    t.limits = allowance::agy(&json::parse(groups).unwrap(), time::now());
    let _ = a.tell_low();
    assert!(a.toast.is_none());
    a.tab().state.model = "flash-2".into();
    let _ = a.tell_low();
    assert!(a.toast.is_some());
}

#[test]
fn a_used_up_group_of_agy_warns_only_the_chats_with_its_models() {
    let mut a = app();
    let t = a.tab();
    t.chat.connection = Connection::LocalAcp(Profile::Antigravity);
    t.state.model = "claude-opus-5-5".into();
    let groups = br#"{"groups":[
        {"name":"Gemini Models","buckets":[{"window":"5h","remaining_fraction":0.0}]},
        {"name":"Claude and GPT models","buckets":[{"window":"5h","remaining_fraction":0.8}]}
    ]}"#;
    t.limits = allowance::agy(&json::parse(groups).unwrap(), time::now());
    let _ = a.tell_low();
    assert!(a.toast.is_none());
    a.tab().state.model = "gemini-4-neon-high".into();
    let _ = a.tell_low();
    assert!(a.toast.is_some());
}

#[test]
fn the_card_of_a_used_up_quota_has_one_plain_line_and_no_message_over_it() {
    let mut a = used_up("");
    let mut cards = vec![quota(Connection::Codex, 26)];
    let mut week = cards[0].windows[0].clone();
    (week.minutes, week.period, week.remaining) = (10080, "Haftalık".into(), Some(42.));
    cards[0].windows.insert(0, week);
    a.asked.cards = cards;
    let line = "Codex’te haftalık %42, 5 saatlik %74 kaldı";
    assert_eq!(a.alternative_line().as_deref(), Some(line));
    let texts = Window::new().texts(&a);
    assert!(texts.iter().any(|t| t == line), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("Ölçülmedi")));
    // The card of the open answer says it, so nothing lies over the words.
    a.prefs.warn_low = true;
    a.tab().limits = reading(100, time::now() + HOUR);
    assert_eq!(said(&mut a), None);
}
