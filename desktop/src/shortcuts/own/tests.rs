use super::*;
use huddlemux_core::json;

fn char(s: &str) -> Key {
    Key::Character(s.into())
}
fn press(key: &str, typed: &str, held: Modifiers) -> Press {
    let (key, typed) = (char(key), char(typed));
    Press { key, typed, held }
}
fn named_press(key: Named, held: Modifiers) -> Press {
    let key = Key::Named(key);
    let typed = key.clone();
    Press { key, typed, held }
}
fn read(text: &str) -> Own {
    Own::read(&json::parse(text.as_bytes()).unwrap())
}
const CTRL: Modifiers = Modifiers::COMMAND;
fn both() -> Modifiers {
    CTRL | Modifiers::SHIFT
}

#[test]
fn new_keys_are_named_as_the_table_names_them() {
    let usual = Own::default();
    let new = |press: &Press| {
        let own = usual.given(Do::Rename, press).unwrap();
        // The press that made them is the one that is heard later.
        let heard = super::super::pressed(&own, &press.key, &press.typed, press.held);
        assert!(matches!(heard, Some(crate::app::Msg::Do(Do::Rename))));
        own.combo(Do::Rename)
    };
    assert_eq!(new(&press("m", "m", CTRL)), "Mod M");
    assert_eq!(new(&press("r", "R", both())), "Mod Shift R");
    // The keys of a Turkish keyboard. The one without a dot is not “I”.
    assert_eq!(new(&press("ğ", "Ğ", both())), "Mod Shift Ğ");
    assert_eq!(new(&press("ı", "ı", CTRL)), "Mod ı");
    assert_eq!(new(&press("i", "i", CTRL)), "Mod I");
    // A sign has the name that the keyboard types, with or without Shift.
    assert_eq!(new(&press("8", "(", both())), "Mod (");
    assert_eq!(new(&press("*", "*", CTRL)), "Mod *");
    let none = Modifiers::default();
    assert_eq!(new(&named_press(Named::F6, none)), "F6");
    let shift = Modifiers::SHIFT;
    assert_eq!(new(&named_press(Named::F6, shift)), "Shift F6");
    assert_eq!(new(&named_press(Named::F2, both())), "Mod Shift F2");
}
#[test]
fn keys_that_something_needs_are_refused_with_the_reason() {
    let own = Own::default();
    let no = |press: Press| own.given(Do::Rename, &press).unwrap_err();
    let ctrl = spelled("Mod");
    let used = |press, keys: &str, by: &str| {
        let want = format!("{} zaten “{by}” için kullanılıyor.", spelled(keys));
        assert_eq!(no(press), want)
    };
    used(press("f", "f", CTRL), "Mod F", "Bu sohbette ara");
    used(press("7", "/", both()), "Mod /", "Klavye kısayolları");
    used(press("3", "3", CTRL), "Mod 3", "Listedeki sohbete geç");
    // One key of an American keyboard types both.
    used(press("=", "=", CTRL), "Mod =", "Mesaj yazısını büyüt");
    // The box and an answer read these themselves.
    let quote = "Seçili yazıyı mesaja alıntıla";
    used(press("e", "E", both()), "Mod Shift E", quote);
    for (key, what) in [
        ("a", "tümünü seçmek"),
        ("c", "kopyalamak"),
        ("v", "yapıştırmak"),
        ("x", "kesmek"),
        ("y", "yinelemek"),
        ("z", "geri almak"),
    ] {
        let keys = format!("{ctrl}+{}", key.to_uppercase());
        assert_eq!(
            no(press(key, key, CTRL)),
            format!("{keys} {what} için gerekli.")
        );
    }
    // Windows reports AltGr like that.
    let altgr = Modifiers::CTRL | Modifiers::ALT;
    assert!(no(press("q", "@", altgr)).starts_with("Alt ve AltGr olmaz"));
    assert!(no(named_press(Named::F4, Modifiers::ALT)).starts_with("Alt ve AltGr olmaz"));
    let none = Modifiers::default();
    for plain in [
        press("n", "n", none),
        press("n", "N", Modifiers::SHIFT),
        press("ş", "ş", none),
        named_press(Named::Space, none),
    ] {
        let want = format!("Bu tuş yazı yazmak için gerekli. {ctrl} ile birlikte bas.");
        assert_eq!(no(plain), want)
    }
    use Named::*;
    let sends = "Yanıta ilet";
    used(named_press(Enter, CTRL), "Mod Enter", sends);
    // Next chat always uses Control, including on macOS where COMMAND is Cmd.
    used(
        named_press(Tab, Modifiers::CTRL),
        "Ctrl Tab",
        "Sonraki açık sohbet",
    );
    if cfg!(target_os = "macos") {
        assert!(no(named_press(Tab, CTRL)).contains("kısayol olamaz"));
    }
    for key in [Space, Backspace, Delete, ArrowUp, Home, PageDown] {
        assert!(
            no(named_press(key, CTRL)).contains("kısayol olamaz"),
            "{key:?}"
        );
    }
    assert!(no(named_press(F10, none)).starts_with("F10 kısayol olamaz"));
    // Only a sign that nobody can name.
    assert!(no(press("3", "ʼ", both())).starts_with("Bu tuş kısayol olamaz"));
}
#[test]
fn two_signs_on_one_key_are_for_two_commands_in_either_order() {
    // Turkish Q has “>” above “<”, and “;” above the “,” that opens the settings.
    let (less, more) = (press("<", "<", CTRL), press("<", ">", both()));
    let does = |own: &Own, press: &Press| match super::super::pressed(
        own,
        &press.key,
        &press.typed,
        press.held,
    ) {
        Some(crate::app::Msg::Do(what)) => Some(what),
        _ => None,
    };
    let new = Own::default();
    let one = new.given(Do::PreviousChat, &more).unwrap();
    let one = one.given(Do::NextChat, &less).unwrap();
    let two = new.given(Do::NextChat, &less).unwrap();
    let two = two.given(Do::PreviousChat, &more).unwrap();
    for own in [one, two] {
        assert_eq!(own.combo(Do::PreviousChat), "Mod >");
        assert_eq!(does(&own, &more), Some(Do::PreviousChat));
        assert_eq!(does(&own, &less), Some(Do::NextChat));
        assert_eq!(read(&own.write()), own);
    }
    let above = press(",", ";", both());
    let own = new.given(Do::Rename, &above).unwrap();
    assert_eq!(does(&own, &above), Some(Do::Rename));
    let settings = does(&own, &press(",", ",", CTRL));
    assert_eq!(settings, Some(Do::Settings));
    // Nobody else has the second sign, so the key alone decides.
    assert_eq!(does(&new, &above), Some(Do::Settings));
    // It is the settings that ask for the second one.
    let own = new.given(Do::Settings, &above).unwrap();
    assert_eq!(own.combo(Do::Settings), "Mod ;");
}
#[test]
fn a_command_gets_its_usual_keys_back_when_they_are_free() {
    let own = Own::default();
    let own = own.given(Do::Find, &press("m", "m", CTRL)).unwrap();
    // The keys that it had are free for another one.
    let own = own.given(Do::Rename, &press("f", "f", CTRL)).unwrap();
    assert_eq!(
        (own.combo(Do::Find), own.combo(Do::Rename)),
        ("Mod M", "Mod F")
    );
    let no = own.back(Do::Find).unwrap_err();
    let keys = spelled("Mod F");
    let want = format!("{keys} artık “Yeniden adlandır” için kullanılıyor.");
    assert!(no.starts_with(&want), "{no}");
    let f2 = named_press(Named::F2, Modifiers::default());
    let own = own.given(Do::Rename, &f2).unwrap();
    assert!(
        !own.changed(Do::Rename),
        "the usual keys are nothing of its own"
    );
    assert_eq!(own.back(Do::Find).unwrap(), Own::default());
}
#[test]
fn the_settings_keep_the_keys_and_leave_out_what_is_broken() {
    let own = Own::default();
    let own = own.with(Do::Rename, known("Mod Shift R"));
    let own = own.with(Do::Find, known("Mod Ğ"));
    assert_eq!(
        own.write(),
        r#"[["Rename","Mod Shift R"],["Find","Mod Ğ"]]"#
    );
    assert_eq!(read(&own.write()), own);
    let odd = r#"[["Rename","Mod Shift R"],["Yarın","Mod M"],["Find","Alt M"],["Git","mod m"],
        ["Tasks","Mod C"],["Open"],[7,8],"x",["Usage","Mod Shift R Mod Shift R"]]"#;
    assert_eq!(
        read(odd),
        Own::default().with(Do::Rename, known("Mod Shift R"))
    );
    for broken in ["{}", "7", r#""Mod M""#, "[]"] {
        assert_eq!(read(broken), Own::default());
    }
}
#[test]
fn of_two_commands_with_the_same_keys_one_has_its_usual_ones() {
    let twice = read(r#"[["Rename","Mod M"],["Find","Mod M"]]"#);
    assert_eq!(
        (twice.combo(Do::Rename), twice.combo(Do::Find)),
        ("Mod M", "Mod F")
    );
    // The keys of a command that never had others.
    assert_eq!(read(r#"[["Rename","Mod F"]]"#), Own::default());
    assert_eq!(read(r#"[["Rename","Mod Shift V"]]"#), Own::default());
    // The second one goes back to its usual keys, which the first one has.
    let chain = read(r#"[["Rename","Mod F"],["Find","Mod M"],["Git","Mod M"]]"#);
    assert_eq!(
        (chain.combo(Do::Rename), chain.combo(Do::Find)),
        ("Mod F", "Mod M")
    );
    let round = read(r#"[["Rename","Mod F"],["Git","Mod M"],["Find","Mod M"]]"#);
    assert_eq!(round, read(r#"[["Git","Mod M"]]"#));
    let signs = read(r#"[["Rename","Mod ="]]"#);
    assert_eq!(signs, Own::default(), "“+” and “=” are one key in places");
}
#[test]
fn the_names_in_the_settings_stay_the_same() {
    let names: Vec<_> = all().filter_map(|one| one.what).map(name).collect();
    let want = "Stop Allow Model Effort CopyAnswer Aside Snip NewChat CloseChat NextChat PreviousChat \
        Waiting Rename Find Search Palette Sidebar Details Changes OpenFile Tasks Terminal Git Open Agents \
        Usage Settings Keys Mini Larger Smaller Regular";
    assert_eq!(names, want.split_whitespace().collect::<Vec<_>>());
    // What Ortak comes with could be chosen as well.
    let usual = all().filter(|one| one.what.is_some()).map(|one| one.combo);
    let usual = usual.filter(|combo| !combo.ends_with("Tab"));
    usual.for_each(|combo| assert!(known(combo).is_some(), "{combo}"));
}
