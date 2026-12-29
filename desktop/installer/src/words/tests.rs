use super::*;

fn env() -> EnvInfo {
    EnvInfo {
        root: r"C:\Users\Deniz\AppData\Local\Programs".into(),
        free_bytes: Some(200 * GB),
        ..Default::default()
    }
}
fn has(version: &str) -> EnvInfo {
    EnvInfo {
        has_gui: true,
        has_cli: true,
        gui_version: Some(version.into()),
        cli_version: Some(version.into()),
        ..env()
    }
}
fn only(lines: Vec<Line>) -> String {
    assert_eq!(lines.len(), 1, "{lines:?}");
    lines[0].text.clone()
}

#[test]
fn one_sentence_says_what_will_happen() {
    let to = format!("sürümünden {TARGET} sürümüne güncellenecek.");
    let first = |env: &EnvInfo, mode| only(first(env, mode));
    assert!(first(&env(), Mode::Both).starts_with("Masaüstü uygulaması ve terminal"));
    assert_eq!(first(&has("0.1.0"), Mode::Both), format!("0.1.0 {to}"));
    let desktop = first(&has("0.1.0"), Mode::Gui);
    assert_eq!(desktop, format!("Masaüstü uygulaması 0.1.0 {to}"));
    assert!(first(&has(TARGET), Mode::Both).contains("zaten kurulu"));
    let newer = first(&has("999.0.0"), Mode::Both);
    assert!(newer.contains("999.0.0") && newer.contains(TARGET));
    assert!(first(&has(TARGET), Mode::Remove).contains("Sohbetlerin ve ayarların kalır"));
    assert!(first(&env(), Mode::Remove).starts_with("Kurulu bir Huddlemux yok"));
    let mut part = has(TARGET);
    part.has_cli = false;
    assert!(first(&part, Mode::Both).ends_with("terminal komutları da eklenecek."));
    // Nothing is claimed about a version that cannot be read.
    part = has("0.1.0");
    part.gui_version = None;
    let unclear = format!("Huddlemux {TARGET} sürümüne güncellenecek.");
    assert_eq!(first(&part, Mode::Both), unclear);
}

#[test]
fn a_problem_is_named_only_while_it_is_there() {
    let mut env = has("0.1.0");
    env.free_bytes = Some(0);
    env.has_legacy = true;
    let lines = first(&env, Mode::Both);
    assert_eq!(lines.len(), 3);
    assert!(lines[1].bad && lines[1].text.starts_with("Diskte yer yetmiyor"));
    assert!(!lines[2].bad && lines[2].text.contains("Ortak"));
    // It is said once, and removing needs no room.
    assert_eq!(space(&env, Mode::Both), None);
    assert!(first(&env, Mode::Remove).iter().all(|line| !line.bad));
    env.free_bytes = None;
    assert_eq!(first(&env, Mode::Both).len(), 2);
}

#[test]
fn an_error_says_what_to_do_and_what_is_left() {
    let failure = |code, left| Failure {
        code,
        phase: "CLI sürüm kontrolü",
        left,
        text: String::new(),
    };
    let left = |code, left, before| trouble(&failure(code, left), 5 * MB, before, false);
    for code in [1, 5, 32, 33, 112] {
        let lines = left(code, Left::Whole, true);
        assert!(lines[0].bad && lines[1..].iter().all(|line| !line.bad));
        assert_eq!(lines[2].text, "Önceki sürüm olduğu gibi duruyor.");
        assert_eq!(left(code, Left::Whole, false).len(), 2);
    }
    assert!(
        left(112, Left::Whole, false)[1]
            .text
            .starts_with("5 MB yer aç")
    );
    assert!(
        left(1, Left::Whole, false)[0]
            .text
            .contains("CLI sürüm kontrolü")
    );
    // Nobody may read that all is well when files could not be put back.
    let torn = left(1, Left::Files, true);
    assert_eq!(torn.len(), 2);
    assert!(torn[1].text.contains("Onar"));
    // Nor that files are lost when only an entry of Windows could not be written.
    for (before, count) in [(true, 3), (false, 2)] {
        let lines = left(1, Left::Entries, before);
        assert_eq!(lines.len(), count);
        assert!(lines[0].text.contains("PATH"));
        assert!(lines.iter().all(|line| !line.text.contains("yedek")));
    }
}

#[test]
fn the_end_says_what_comes_next() {
    let end = |deed, terminal, opened| only(done(deed, terminal, opened));
    assert!(end(Deed::Remove, false, false).contains("yerinde duruyor"));
    assert!(end(Deed::Update, true, true).contains("Huddlemux açıldı"));
    assert!(end(Deed::Install, true, false).contains("yeni açtığın terminalde"));
    assert!(end(Deed::Install, false, false).contains("Başlat"));
    assert_eq!(now("Dosyalar yerleştiriliyor", false).len(), 1);
    assert_eq!(now("Dosyalar yerleştiriliyor", true).len(), 2);
}

#[test]
fn sizes_never_promise_too_much() {
    assert_eq!(above(MB + 1), "2 MB");
    assert_eq!(below(2 * MB - 1), "1 MB");
    assert_eq!(above(GB + 1), "1,1 GB");
    assert_eq!(below(3 * GB / 2), "1,5 GB");
    assert_eq!(below(250 * GB), "250 GB");
}

#[test]
fn a_long_path_keeps_its_ends() {
    assert_eq!(short("kısa", 10), "kısa");
    let path = r"C:\Users\Çok Uzun Bir Adı Olan Kişi\AppData\Local\Programs";
    let cut = short(path, 30);
    assert_eq!(cut.chars().count(), 30);
    assert!(cut.starts_with(r"C:\Users") && cut.ends_with(r"Local\Programs"));
}
