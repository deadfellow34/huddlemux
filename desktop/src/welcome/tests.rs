use super::*;
use crate::{
    platform::Prefs,
    preferences::Set,
    probes::Probes,
    testing::{Window, answers},
};
use huddlemux_core::mode::Mode;
use iced::{
    Rectangle, Size, Vector,
    advanced::widget::{Id, Operation, operation::Scrollable},
    keyboard::Modifiers,
};
use serde_json::{Map, Value};

/// A maximised window on a small laptop.
const LAPTOP: Size = Size::new(1366., 728.);

fn app() -> App {
    let mut a = App::new().0;
    a.prefs = Prefs::default();
    a.diagnostics = Probes::sample("".as_ref(), 0);
    a.tab().chat.cwd = Default::default();
    (a.ready, a.focused) = (true, true);
    (a.width, a.height) = (LAPTOP.width, LAPTOP.height);
    a
}
fn first() -> App {
    let mut a = app();
    a.extra.welcome.start = Start::First;
    let _ = a.welcome_begins();
    a
}
fn at(key: &str) -> App {
    let mut a = first();
    let _ = a.update(Act::Go(steps::at(key)).into());
    a
}
fn act(a: &mut App, act: Act) {
    let _ = a.update(act.into());
}
fn step(a: &App) -> Option<&'static str> {
    a.extra.welcome.step.map(|n| STEPS[n].key)
}
fn texts(a: &App) -> Vec<String> {
    Window::of(LAPTOP).texts(a)
}
fn has(texts: &[String], word: &str) -> bool {
    texts.iter().any(|t| t.contains(word))
}
fn saved(a: &App) -> Map<String, Value> {
    serde_json::from_str(&a.prefs.encode()).unwrap()
}
/// What another state of the settings has that this one had not.
fn changed(before: &Map<String, Value>, a: &App) -> Vec<String> {
    let now = saved(a);
    assert_eq!(now.len(), before.len());
    let other = |(key, value): (&String, &Value)| (before[key] != *value).then(|| key.clone());
    let all = now.iter().filter_map(other);
    all.filter(|key| key != "welcome").collect()
}

#[test]
fn the_first_start_brings_it_and_nothing_else_does() {
    let mut a = first();
    assert_eq!(step(&a), Some("look"));
    assert!(a.welcome_front() && has(&texts(&a), "hoş geldin"));
    act(&mut a, Act::Later);
    for start in [Start::Quiet, Start::Updated, Start::Rests] {
        let mut a = app();
        a.extra.welcome.start = start;
        let _ = a.welcome_begins();
        assert_eq!(step(&a), None);
    }
}
#[test]
fn whoever_updates_reads_one_quiet_note_once() {
    let mut a = app();
    a.focused = false;
    a.extra.welcome.start = Start::Updated;
    let _ = a.welcome_begins();
    assert!(a.toast.is_none(), "nobody would read it");
    a.focused = true;
    let _ = a.welcome_note();
    let toast = a.toast.take().expect("a note");
    assert_eq!(toast.words(), "Önemli ayarlar artık tek ekranda.");
    let _ = a.welcome_note();
    assert!(a.toast.is_none());
    // The next start finds that it was told.
    let kept = Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(kept.welcome, Mark::Told(String::new()));
    act(&mut a, Act::Open);
    assert_eq!(step(&a), Some("look"));
    act(&mut a, Act::Close);
    assert_eq!(a.prefs.welcome, Mark::Done);
}
#[test]
fn it_goes_on_where_it_was_left() {
    let mut a = first();
    act(&mut a, Act::Next);
    act(&mut a, Act::Next);
    assert_eq!(step(&a), Some("model"));
    // The window is closed in the middle.
    let kept = Prefs::parse(a.prefs.encode().as_bytes());
    assert_eq!(kept.welcome, Mark::At("model".into()));
    let mut b = app();
    b.prefs = kept;
    b.extra.welcome.start = Start::On("model".into());
    let _ = b.welcome_begins();
    assert_eq!(step(&b), Some("model"));
    // Not now: the next start asks, and only once.
    act(&mut b, Act::Later);
    assert_eq!(step(&b), None);
    assert!(b.toast.take().unwrap().words().contains("Ayarlar → Genel"));
    assert_eq!(b.prefs.welcome, Mark::Later("model".into()));
    let mut c = app();
    c.prefs = Prefs::parse(b.prefs.encode().as_bytes());
    c.extra.welcome.start = Start::Rests;
    let _ = c.welcome_begins();
    assert_eq!(
        c.toast.take().unwrap().words(),
        "Karşılama ekranı yarım kaldı."
    );
    assert_eq!(c.prefs.welcome, Mark::Told("model".into()));
    act(&mut c, Act::Resume);
    assert_eq!(step(&c), Some("model"));
    while step(&c).is_some() {
        act(&mut c, Act::Next);
    }
    assert_eq!(c.prefs.welcome, Mark::Done);
}
#[test]
fn leaving_everything_as_it_comes_changes_nothing() {
    let before = saved(&app());
    let mut a = first();
    assert!(has(&texts(&a), "Hepsini varsayılan bırak"));
    act(&mut a, Act::Defaults);
    assert_eq!(step(&a), None);
    assert_eq!(changed(&before, &a), [""; 0]);
    assert_eq!(a.prefs.welcome, Mark::Done);
    // Going through all of it without a press changes nothing either.
    let mut a = first();
    while step(&a).is_some() {
        let _ = texts(&a);
        act(&mut a, Act::Next);
    }
    assert_eq!(changed(&before, &a), [""; 0]);
}
#[test]
fn after_a_change_nobody_is_told_that_everything_stays_as_it_comes() {
    let mut a = first();
    act(&mut a, Act::Next);
    act(&mut a, Act::Back);
    assert!(has(&texts(&a), "Hepsini varsayılan bırak"));
    let _ = a.update(Set::Zoom(125).into());
    let seen = texts(&a);
    assert!(has(&seen, "Kapat") && !has(&seen, "Hepsini varsayılan bırak"));
    act(&mut a, Act::Close);
    assert_eq!((step(&a), &a.prefs.welcome), (None, &Mark::Done));
}
#[test]
fn each_step_changes_only_the_settings_it_shows() {
    let own: [(&str, &[&str]); 8] = [
        ("look", &["language", "theme", "zoom"]),
        ("assistants", &[]),
        ("model", &["begin"]),
        ("mode", &["begin"]),
        ("agents", &["agent_limits"]),
        ("chats", &[]),
        (
            "daily",
            &[
                "alerts",
                "outside",
                // Which periods were warned of starts anew with another limit.
                "low",
                "quota_warn_at",
                "auto_checkpoint",
                "resume",
                "enter",
                "auto_update",
            ],
        ),
        ("end", &[]),
    ];
    for ((key, own), known) in own.iter().zip(STEPS) {
        assert_eq!(*key, known.key);
        let a = at(key);
        let before = saved(&a);
        let mut seen = std::collections::BTreeSet::new();
        for msg in Window::of(LAPTOP).stops(&a) {
            let mut a = at(key);
            let _ = a.update(msg);
            seen.extend(changed(&before, &a));
        }
        let own = own.iter().map(|s| s.to_string()).collect();
        assert_eq!(seen, own, "{key}");
    }
}
#[test]
fn the_settings_say_the_same_as_the_page() {
    let mut a = at("model");
    let fixed = a
        .prefs
        .fix(true)
        .with_partner(huddlemux_core::connection::Connection::Codex);
    let _ = a.update(fixed.with_mode(Mode::Auto).into());
    let _ = a.update(Set::AgentsOff(true, true).into());
    act(&mut a, Act::Go(steps::at("end")));
    let end = texts(&a);
    for said in ["Codex", "Otomatik", "SSH: kapalı"] {
        assert!(has(&end, said), "{said}: {end:?}");
    }
    // Settings lie over the page, and leaving them leads back to it.
    let _ = a.update(Msg::Preferences(crate::app::SettingsTab::Chat));
    assert!(!a.welcome_front());
    let rows = Window::of(LAPTOP).texts(&a);
    for said in [
        "Yeni sohbetler",
        "Yeni sohbetin yetkisi",
        "Alt ajanlara izin ver",
    ] {
        assert!(has(&rows, said), "{said}: {rows:?}");
    }
    let begin = a.prefs.begin.clone();
    assert_eq!((begin.fixed, begin.mode), (true, Mode::Auto));
    let _ = a.update(Msg::Escape);
    assert_eq!(step(&a), Some("end"));
}
#[test]
fn full_access_is_asked_about_and_nothing_else_is() {
    let mut a = at("mode");
    let mut w = Window::of(LAPTOP);
    w.settle_on(&mut a, "Otomatik");
    assert_eq!(a.prefs.begin.mode, Mode::Auto);
    w.click(&mut a, "Tam yetki");
    assert_eq!(a.prefs.begin.mode, Mode::Auto, "only after the answer");
    let card = w.texts(&a);
    assert!(has(&card, "tam yetkiyle mi başlasın"), "{card:?}");
    assert!(!has(&card, "Devam"), "nothing behind it can be reached");
    // Escape is a no, and the page is still there.
    let _ = a.update(Msg::Escape);
    assert!(a.extra.card.is_none());
    assert_eq!((step(&a), a.prefs.begin.mode), (Some("mode"), Mode::Auto));
    act(&mut a, Act::Full(None));
    act(&mut a, Act::Full(Some(false)));
    assert_eq!(a.prefs.begin.mode, Mode::Auto);
    act(&mut a, Act::Full(None));
    act(&mut a, Act::Full(Some(true)));
    assert_eq!(a.prefs.begin.mode, Mode::Full);
}
#[test]
fn enter_goes_on_and_escape_loses_nothing() {
    let mut a = first();
    let enter = |modifiers| {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(Named::Enter),
            modified_key: Key::Named(Named::Enter),
            physical_key: keyboard::key::Physical::Code(keyboard::key::Code::Enter),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        })
    };
    use iced::event::Status::{Captured, Ignored};
    assert!(enters(&enter(Modifiers::empty()), Ignored).is_some());
    assert!(enters(&enter(Modifiers::empty()), Captured).is_none());
    assert!(enters(&enter(Modifiers::CTRL), Ignored).is_none());
    assert!(a.welcome_keys().is_some());
    act(&mut a, Act::Next);
    act(&mut a, Act::Next);
    let _ = a.update(Msg::Escape);
    assert_eq!(step(&a), Some("assistants"));
    let _ = a.update(Msg::Escape);
    let _ = a.update(Msg::Escape);
    assert_eq!(step(&a), Some("look"), "the first page stays");
    // Opened from the settings it is only looked at.
    let mut a = app();
    let _ = a.update(Msg::Preferences(crate::app::SettingsTab::General));
    let mut w = Window::of(LAPTOP);
    assert!(has(&w.texts(&a), "Karşılama ekranı"));
    act(&mut a, Act::Open);
    act(&mut a, Act::Next);
    assert_eq!(step(&a), Some("assistants"));
    assert!(has(&texts(&a), "Kapat") && !has(&texts(&a), "Şimdilik geç"));
    let _ = a.update(Msg::Escape);
    assert_eq!((step(&a), &a.prefs.welcome), (None, &Mark::Done));
}
#[test]
fn it_is_over_once_it_was_finished_from_the_settings() {
    let mut a = first();
    act(&mut a, Act::Later);
    act(&mut a, Act::Open);
    while step(&a).is_some() {
        act(&mut a, Act::Next);
    }
    assert_eq!(a.prefs.welcome, Mark::Done);
    // Opened over itself it stays the page of the first start.
    let mut a = at("mode");
    act(&mut a, Act::Open);
    assert_eq!(step(&a), Some("look"));
    assert!(has(&texts(&a), "Şimdilik geç"));
}
#[test]
fn a_chat_that_is_asked_for_comes_out_from_behind_it() {
    let mut a = at("mode");
    let id = a.current().id;
    let _ = a.update(Msg::Focus(id));
    assert_eq!(step(&a), None);
    assert_eq!(a.prefs.welcome, Mark::Later("mode".into()));
    // An Escape that a field took for itself only leaves the field.
    let mut a = at("mode");
    let _ = a.update(Msg::Mild(Box::new(Msg::Escape)));
    assert_eq!(step(&a), Some("mode"));
}
#[test]
fn nothing_reaches_the_chat_behind_it() {
    let mut a = first();
    let _ = a.update(Msg::TypeOn("x".into()));
    let _ = a.update(Msg::Send);
    assert_eq!(a.current().draft.text().trim(), "");
    assert!(a.current().pending.is_empty());
    let page = texts(&a);
    assert!(!has(&page, "Klasör seç"), "{page:?}");
}
/// Old chats: what is pressed here asks as the settings do, and only the answer deletes.
#[test]
fn no_chat_goes_without_the_question_of_the_settings() {
    use huddlemux_core::storage::{self, Plan, State};
    let mut a = at("chats");
    a.ssh_saved();
    a.far("Ofis", "/srv/proje".into());
    for link in a.ssh.links.values_mut() {
        link.features.push(storage::FEATURE.into())
    }
    let state = || State {
        days: 30,
        folder: Some((8 << 30, 1240)),
        ..State::default()
    };
    let plan = Plan {
        chats: 340,
        bytes: 3 << 30,
        over: 0,
    };
    let heard = a.far_tells_back(move |v| {
        let text = match v["action"].as_str() {
            Some("plan") => plan.encode(),
            _ => state().encode(),
        };
        serde_json::from_str(&text).unwrap()
    });
    let run = |a: &mut App, task: Task<Msg>| {
        let mut left: Vec<Msg> = answers(task);
        while let Some(msg) = left.pop() {
            let task = a.update(msg);
            left.extend(answers(task))
        }
    };
    let look = a.update(Act::Go(steps::at("chats")).into());
    run(&mut a, look);
    let office = a.storage_names().pop().unwrap();
    assert_eq!(office.1, "Ofis");
    act(&mut a, Act::Place(office.0.clone()));
    let page = texts(&a);
    assert!(has(&page, "1240 sohbet"), "{page:?}");
    let change = storage::Change {
        limit: Some(5 << 30),
        ..Default::default()
    };
    let pick = a.update(crate::storage::Act::Pick(office.0, change).into());
    run(&mut a, pick);
    let card = texts(&a);
    assert!(has(&card, "En eski 340 sohbet"), "{card:?}");
    let _ = a.update(Msg::Escape);
    assert_eq!(step(&a), Some("chats"));
    let heard = heard.lock().unwrap();
    assert!(heard.iter().all(|v| v["action"] != "set"), "{heard:?}");
}
#[test]
fn nobody_gets_stuck_without_an_assistant() {
    let mut a = at("assistants");
    a.diagnostics = Probes::none("".as_ref());
    let page = texts(&a);
    for words in [
        "Hiçbiri bulunamadı",
        "SSH ile bağlan",
        "Devam",
        "Kurulum sayfası",
    ] {
        assert!(has(&page, words), "{words}: {page:?}");
    }
    act(&mut a, Act::Next);
    assert_eq!(step(&a), Some("model"));
}

/// The height of the list with the step in it, and of what is in it.
struct Room(Option<(f32, f32)>);
impl Operation for Room {
    fn traverse(&mut self, f: &mut dyn FnMut(&mut dyn Operation)) {
        f(self)
    }
    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        _: Vector,
        _: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::new(frame::BODY)) {
            self.0 = Some((bounds.height, content.height))
        }
    }
}
#[test]
fn every_step_fits_a_small_laptop_without_scrolling() {
    for language in [
        crate::lang::Language::Turkish,
        crate::lang::Language::English,
    ] {
        for known in STEPS {
            let mut a = at(known.key);
            a.prefs.language = language;
            a.prefs.begin = a.prefs.fix(true);
            let mut room = Room(None);
            let mut w = Window::of(LAPTOP);
            let _ = w.texts(&a);
            w.operate(&a, &mut room);
            let (shown, whole) = room.0.expect("the step is in a list");
            assert!(whole <= shown, "{}: {whole} in {shown}", known.key);
        }
    }
    crate::lang::choose(crate::lang::Language::Turkish);
}
#[test]
fn every_step_speaks_english() {
    for known in STEPS {
        for fixed in [false, true] {
            let mut a = at(known.key);
            a.prefs.begin = a.prefs.fix(fixed).with_mode(Mode::Auto);
            let turkish = texts(&a);
            a.prefs.language = crate::lang::Language::English;
            let english = texts(&a);
            // Names and figures are the same in both.
            let same = |t: &&String| {
                let word = t.chars().filter(|c| c.is_alphabetic()).count() > 3;
                word && turkish.contains(t) && !SAME.iter().any(|name| t.contains(name))
            };
            let left: Vec<_> = english.iter().filter(same).collect();
            assert!(left.is_empty(), "{}: {left:?}", known.key);
        }
    }
    crate::lang::choose(crate::lang::Language::Turkish);
}
const SAME: [&str; 8] = [
    "Türkçe",
    "English",
    "Model",
    "Codex",
    "Claude",
    "Antigravity",
    "OpenCode",
    "Copilot",
];
/// The answer that counts lies on a tint of the accent, and its badge on one of the text.
#[test]
fn the_answer_that_counts_can_be_read_in_every_theme() {
    use crate::theme::{
        Ink, Paint,
        tests::{contrast, themes},
    };
    let mix = |under: iced::Color, over: iced::Color, share: f32| {
        let part = |a: f32, b: f32| a + (b - a) * share;
        iced::Color::from_rgb(
            part(under.r, over.r),
            part(under.g, over.g),
            part(under.b, over.b),
        )
    };
    // Grounds of the user, with an accent and without one.
    let grounds = [0x000000, 0x2e3440, 0x3a3030, 0xf4f1ea, 0x00ffff];
    let accents = [None, Some(0xbf0000), Some(0xff8a35)];
    let own = grounds.into_iter().flat_map(|ground| {
        accents.map(|accent| {
            let paint = Paint {
                ground: Some(ground),
                accent,
                ..Paint::default()
            };
            let c = Ink::new(true).painted(paint).greeting();
            (format!("{ground:06x} {accent:x?}"), c)
        })
    });
    for (name, c) in themes().chain(own) {
        let ground = mix(c.bg, c.mint, frame::PICKED);
        for (role, tone) in [("fg", c.fg), ("muted", c.muted), ("gold", c.gold)] {
            let ratio = contrast(tone, ground);
            assert!(ratio >= 4.5, "{name}: {role} is {ratio:.2}");
        }
        let ratio = contrast(c.fg, mix(ground, c.fg, crate::kit::TINT));
        assert!(ratio >= 4.5, "{name}: the badge is {ratio:.2}");
        assert!(contrast(c.mint, ground) >= 3., "{name}: the sign");
    }
}
