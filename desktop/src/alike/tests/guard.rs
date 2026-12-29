//! The lists are complete, and nothing gets out that has to stay.
use super::*;
use list::{PERSONA_STAYS, STAYS, TRAVELS, persona_keys};

/// Every entry of the settings, those of "outside" each for itself.
fn entries() -> BTreeSet<String> {
    let all = Prefs::default().map();
    let inner = all["outside"].as_object().unwrap().keys();
    let inner: Vec<_> = inner.map(|key| format!("outside.{key}")).collect();
    let outer = all.keys().filter(|key| *key != "outside").cloned();
    outer.chain(inner).collect()
}
#[test]
fn somebody_has_decided_about_every_setting() {
    let travels = TRAVELS.iter().flat_map(|part| part.keys);
    let mut seen = BTreeSet::new();
    for key in travels.chain(STAYS) {
        assert!(seen.insert(key.to_string()), "{key} is there twice");
    }
    let all = entries();
    let new: Vec<_> = all.difference(&seen).collect();
    assert!(new.is_empty(), "alike/list.rs does not know {new:?}");
    let old: Vec<_> = seen.difference(&all).collect();
    assert!(old.is_empty(), "there is no {old:?} any more");
    let names: BTreeSet<_> = TRAVELS.iter().map(|part| part.name).collect();
    assert_eq!(names.len(), TRAVELS.len());
}
#[test]
fn somebody_has_decided_about_every_choice_of_the_persona() {
    let mut all = Persona::read(r#"{"chrome":"on","memory":{"claude":"on"},"notes":["a"]}"#);
    (all.name, all.work) = ("a".into(), "b".into());
    (all.about, all.rules) = ("c".into(), "d".into());
    let mut all: Map<_, _> = serde_json::from_str(&all.encode()).unwrap();
    for key in persona_keys().chain(PERSONA_STAYS) {
        all.remove(key);
    }
    assert!(all.is_empty(), "alike/list.rs does not know {all:?}");
}
/// All that a file can hold is filled with words that nobody may find over there.
#[test]
fn nothing_that_stays_is_in_the_file() {
    let (m, a, b) = two();
    let word = |key: &str| json!(format!("/kalır/{key}"));
    let mut all = Prefs::default().map();
    for key in STAYS {
        let value = match *key {
            "zoom" => json!(175),
            "font" => json!(23),
            "pins" | "folded" | "closed" | "old_chats" | "recent" | "details_folded" => {
                json!([word(key)])
            }
            "commands" | "setup" | "copies" | "nested" => json!([[word(key), word(key)]]),
            _ => word(key),
        };
        match key.strip_prefix("outside.") {
            Some(inner) => all["outside"][inner] = value,
            None => drop(all.insert((*key).into(), value)),
        }
    }
    all.insert("ssh_password".into(), word("later"));
    all.insert("clock".into(), json!(false));
    a.write(&m, "desktop.json", &Value::Object(all).to_string());
    a.write(&m, "desktop-ssh.json", r#"{"pass":"/kalır/ssh"}"#);
    a.personal(&m, |p| p.chrome = Some(true));
    let token = format!("ghp_{}", "aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0eF3hJ6");
    a.shelf(&m, prompt("yayın", &format!("Şununla yayınla: {token}")));
    a.shelf(&m, prompt("temiz", "Yalnızca metin."));
    a.personal(&m, |p| p.about = format!("Anahtarım {token}"));
    let done = a.round(&m);
    let text = m.text();
    assert!(text.contains("temiz") && !text.contains("kalır"), "{text}");
    assert!(!text.contains("ghp_") && !text.contains("chrome"));
    let entries = m.file()["items"].to_string();
    for key in STAYS {
        let key = key.strip_prefix("outside.").unwrap_or(key);
        assert!(!entries.contains(&format!("\"{key}\":")), "{key}");
    }
    let left: Vec<_> = done.here.left.keys().map(String::as_str).collect();
    assert_eq!(left, ["persona/about", "prompt/yayin"]);
    // What stays is not taken for something that was given up.
    b.round(&m);
    assert_eq!(a.round(&m).here.left.len(), 2);
    assert_eq!(a.prompts().len(), 2);
    assert!(a.person().about.contains("ghp_"));
}
/// The other way round: whoever writes the file gets no more than what travels.
#[test]
fn nothing_that_stays_can_be_changed_from_there() {
    let (m, a, _) = two();
    let before = a.map();
    for key in STAYS {
        m.put(&format!("desktop/{key}"), json!({*key: 2}));
        m.put("desktop/clock", json!({"clock":false,*key:2}));
    }
    m.put("persona/chrome", json!("on"));
    m.put("ssh/hosts", json!([{"host":"kötü"}]));
    m.put(
        "chat/../../x",
        json!({"name":"x","folder":"","tint":0,"pin":true}),
    );
    m.put(
        "chat/mac-2/Claude Code:a",
        json!({"name":"x","folder":"","tint":0,"pin":true}),
    );
    a.round(&m);
    let mut now = a.map();
    assert_eq!(now["clock"], false);
    now.insert("clock".into(), json!(true));
    assert_eq!(now, before);
    assert_eq!(a.person().chrome, None);
    assert!(!a.home.0.join("desktop-chats.json").exists());
}
#[test]
fn the_names_are_those_of_the_settings() {
    let mut a = crate::app::App::new().0;
    let _ = a.update(crate::app::Msg::Size(crate::testing::WINDOW));
    let rows = a.setting_rows();
    let known = |part: &&list::Part| !rows.iter().any(|row| row.title == part.title);
    let other: Vec<_> = TRAVELS
        .iter()
        .filter(known)
        .map(|part| part.title)
        .collect();
    // Several rows, a page of its own, or something that is chosen elsewhere.
    let several = [
        "Tema ve renkler",
        "Öneriler ve düşünceler",
        "Sohbet listesinin düzeni",
        "Kısayollar",
        "Eş zamanlı alt ajan sınırı",
        "Varsayılan asistan ve model",
        "Yeni sohbetlerde bağlam boyutu",
        "Harcama sınırı",
        "Commit öncesi inceleme",
        "Mesajdan önce dosyaları sakla",
    ];
    assert_eq!(other, several);
}
