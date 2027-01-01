use super::*;
use crate::{json, model::Provider};
use std::{fs, path::PathBuf};

const CODEX: Connection = Connection::Codex;
const CLAUDE: Connection = Connection::Claude;

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn dir(name: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("ortak-size-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}
fn astra() -> Limits {
    Limits::codex(Some(258_400), Some(828_400), 95)
}
fn claude() -> Limits {
    Limits::claude(400_000, 1_000_000)
}

#[test]
fn a_size_is_read_as_people_write_it() {
    for (words, n) in [
        ("800k", 800_000),
        ("800K", 800_000),
        (" 800 k ", 800_000),
        ("800 bin", 800_000),
        ("800k token", 800_000),
        ("800000", 800_000),
        ("1m", 1_000_000),
        ("1M", 1_000_000),
        ("1 milyon", 1_000_000),
        ("1,5m", 1_500_000),
        ("0.5M", 500_000),
        ("256,5k", 256_500),
        ("1.000k", 1_000_000),
        ("1.000.000", 1_000_000),
        ("1,000,000", 1_000_000),
        ("1 000 000", 1_000_000),
        ("400.000", 400_000),
        // As in Claude Code: a small number means thousands.
        ("200", 200_000),
        ("1000", 1_000_000),
        ("4096", 4096),
        ("999999m", END),
    ] {
        assert_eq!(Size::read(words), Some(Size::Tokens(n)), "{words}");
    }
    for words in ["auto", "Otomatik", "OTOMATİK", "varsayılan"] {
        assert_eq!(Size::read(words), Some(Size::Auto), "{words}");
    }
    for words in ["max", "MAX", "en büyük", "En  Büyük", "EN BÜYÜK", "largest"] {
        assert_eq!(Size::read(words), Some(Size::Largest), "{words}");
    }
    for words in [
        "",
        " ",
        "çok",
        "-5",
        "-800k",
        "0",
        "0k",
        "5",
        "99",
        "1e9",
        "12kk",
        "k",
        "800x",
        "1.5",
        "1.00.000",
        "1.000,000",
        "1..000",
        "0.000.000",
        "800k evet",
        "٨٠٠k",
        "0x400",
        "99999999999999999999",
    ] {
        assert_eq!(Size::read(words), None, "{words}");
    }
    assert_eq!(Size::read(&"9".repeat(5000)), None);
}
#[test]
fn only_what_was_written_by_us_is_read_from_a_file() {
    for size in [Size::Auto, Size::Largest, Size::Tokens(812_345)] {
        assert_eq!(Size::parse(&size.word()), Some(size));
    }
    for word in ["", "800k", "Auto", "999", "100000001", "-1", " 200000"] {
        assert_eq!(Size::parse(word), None, "{word}");
    }
}
#[test]
fn nothing_goes_beyond_what_the_model_can() {
    let most = Ok((Some(828_400), Some(Bound::Most)));
    assert_eq!(astra().fit(Size::Tokens(1_000_000)), most);
    assert_eq!(astra().fit(Size::Largest), Ok((Some(828_400), None)));
    assert_eq!(
        astra().fit(Size::Tokens(828_400)),
        Ok((Some(828_400), None))
    );
    assert_eq!(
        astra().fit(Size::Tokens(5000)),
        Ok((Some(32_000), Some(Bound::Least)))
    );
    assert_eq!(
        claude().fit(Size::Tokens(20_000)),
        Ok((Some(100_000), Some(Bound::Least)))
    );
    assert_eq!(astra().fit(Size::Auto), Ok((None, None)));
    let unknown = Limits::unknown(None);
    assert_eq!(unknown.fit(Size::Largest), Err(NO_LIMIT));
    assert_eq!(
        unknown.fit(Size::Tokens(700_000)),
        Ok((Some(700_000), None))
    );
    assert_eq!(
        Bound::Most.words(828_400),
        "Bu modelin en büyüğü 828K, o seçildi."
    );
}
#[test]
fn codex_is_told_so_much_more_that_the_chat_can_use_what_was_picked() {
    // The program keeps five of a hundred parts for itself.
    assert_eq!(astra().program(Size::Largest), Some(872_000));
    let told = astra().program(Size::Tokens(800_000)).unwrap();
    assert_eq!((told, told * 95 / 100), (842_106, 800_000));
    assert_eq!(astra().program(Size::Auto), None);
    assert_eq!(claude().program(Size::Largest), Some(1_000_000));
    assert_eq!(claude().program(Size::Tokens(600_000)), Some(600_000));
    // As the two programs do it.
    assert_eq!(astra().compacts_at(258_400), 244_800);
    assert_eq!(claude().compacts_at(400_000), 367_000);
}
#[test]
fn a_model_gets_only_sizes_that_make_a_difference() {
    let titles = |l: Limits| {
        let all = l.choices().into_iter().map(|size| l.title(size));
        all.collect::<Vec<_>>()
    };
    let shown = ["Otomatik · 258K", "200K", "400K", "600K", "En büyük · 828K"];
    assert_eq!(titles(astra()), shown);
    let shown = ["Otomatik · 400K", "200K", "600K", "800K", "En büyük · 1M"];
    assert_eq!(titles(claude()), shown);
    // It takes all that it can by itself.
    let full = Limits::codex(Some(258_400), Some(258_400), 95);
    assert_eq!(titles(full), ["Otomatik · 258K", "128K", "200K"]);
    assert_eq!(
        titles(Limits::unknown(None)),
        ["Otomatik", "128K", "200K", "400K"]
    );
    for (n, words) in [
        (258_400, "258K"),
        (999, "999"),
        (1_000_000, "1M"),
        (1_048_576, "1M"),
        (1_500_000, "1,5M"),
    ] {
        assert_eq!(short(n), words);
    }
}
#[test]
fn the_limits_of_codex_come_from_its_own_list_of_models() {
    let home = dir("codex");
    let list = r#"{"models":[
        {"slug":"gpt-6.3-astra","context_window":272000,"max_context_window":872000,"effective_context_window_percent":95},
        {"slug":"alt","context_window":272000,"effective_context_window_percent":95}]}"#;
    fs::write(home.0.join("models_cache.json"), list).unwrap();
    let cat = Catalog::from_homes(&home.0, &home.0);
    let mut chat = Chat::at(CODEX, "/".into(), Some("gpt-6.3-astra".into())).unwrap();
    assert_eq!(Limits::of(&cat, &chat, None), Some(astra()));
    // What the chat was asked for shows until Codex reports a number, and changes no limit.
    chat.requested_window = Some(872_000);
    assert_eq!(cat.current(&chat).window, Some(828_400));
    chat.requested_window = Some(2_000_000);
    assert_eq!(cat.current(&chat).window, Some(828_400));
    assert_eq!(Limits::of(&cat, &chat, None), Some(astra()));
    chat.model = Some("alt".into());
    assert_eq!(Limits::of(&cat, &chat, None).unwrap().most, Some(258_400));
    chat.model = Some("unknown".into());
    assert_eq!(Limits::of(&cat, &chat, None), Some(Limits::unknown(None)));
    for conn in [
        Connection::OpenAI,
        Connection::Anthropic,
        Connection::LocalAcp(crate::connection::Profile::Antigravity),
    ] {
        let chat = Chat::at(conn, "/".into(), None).unwrap();
        assert_eq!(Limits::of(&cat, &chat, None), None);
    }
}
#[test]
fn claude_has_a_million_since_the_models_that_have_it_by_themselves() {
    let plain = Settings::default();
    let both = (400_000, 1_000_000);
    for model in [
        "opus",
        "otomatik",
        "claude-opus-5-6",
        "claude-opus-4-7",
        "claude-sonnet-5-5",
        "claude-haiku-5-5",
        "claude-fable-5-2",
        "claude-opus-5-6[1m]",
        "something-new",
    ] {
        assert_eq!(plain.limits(model), both, "{model}");
    }
    for model in [
        "claude-opus-4-6",
        "claude-sonnet-4-6",
        "claude-sonnet-4-20250514",
        "claude-haiku-4-5",
        "claude-3-5-sonnet",
    ] {
        assert_eq!(plain.limits(model), (200_000, 200_000), "{model}");
    }
    assert_eq!(plain.limits("claude-opus-4-6[1m]"), (1_000_000, 1_000_000));
}
#[test]
fn by_itself_means_what_the_user_has_set_in_claude_code() {
    let text = br#"{"autoCompactWindow":300000,"modelSettings":{"claude-opus-5-6":{"autoCompactWindow":1000000},"claude-haiku-5-5":{}}}"#;
    let own = Settings::read(&json::parse(text).unwrap());
    assert_eq!(own.limits("claude-opus-5-6"), (1_000_000, 1_000_000));
    assert_eq!(own.limits("claude-haiku-5-5"), (300_000, 1_000_000));
    assert_eq!(own.limits("claude-opus-4-6"), (200_000, 200_000));
    let env = |key: &str| (key == CLAUDE_WINDOW).then(|| "500k".to_owned());
    assert_eq!(
        own.clone().with_env(env).limits("claude-opus-5-6").0,
        500_000
    );
    let off = |key: &str| (key == "CLAUDE_CODE_DISABLE_1M_CONTEXT").then(|| "1".to_owned());
    assert_eq!(own.with_env(off).limits("opus"), (200_000, 200_000));
}
#[test]
fn a_program_is_told_the_size_in_its_own_way_and_nothing_without_a_choice() {
    let started = |conn, window| {
        let mut chat = Chat::at(conn, "/".into(), None).unwrap();
        chat.requested_window = window;
        let mut cmd = Command::new("x");
        tell(&mut cmd, &chat);
        let own = |s: &std::ffi::OsStr| s.to_string_lossy().into_owned();
        let args: Vec<_> = cmd.get_args().map(own).collect();
        let envs = cmd.get_envs();
        let envs = envs.map(|(k, v)| format!("{}={}", own(k), own(v.unwrap())));
        (args, envs.collect::<Vec<_>>())
    };
    let none = || (Vec::<String>::new(), Vec::<String>::new());
    let codex = ["-c", "model_context_window=842106"].map(String::from);
    assert_eq!(started(CODEX, Some(842_106)), (codex.to_vec(), none().1));
    let claude = vec!["CLAUDE_CODE_AUTO_COMPACT_WINDOW=600000".to_owned()];
    assert_eq!(started(CLAUDE, Some(600_000)), (none().0, claude));
    assert_eq!(started(CODEX, None), none());
    assert_eq!(started(CLAUDE, None), none());
    let agy = Connection::resolve(Provider::parse("agy").unwrap(), None).unwrap();
    assert_eq!(started(agy, Some(200_000)), none());
}
#[test]
fn a_choice_is_there_after_a_restart_and_only_for_its_chat() {
    let home = dir("kept");
    let shelf = Shelf::at(&home.0);
    let size = Some(Size::Tokens(800_000));
    shelf.keep(CODEX, "bir", "", size).unwrap();
    shelf.keep(CLAUDE, "bir", "", Some(Size::Largest)).unwrap();
    shelf
        .keep(CODEX, "bir", "mac#proje", Some(Size::Auto))
        .unwrap();
    // Another program of this computer reads the same file.
    let shelf = Shelf::at(&home.0);
    assert_eq!(shelf.of(CODEX, "bir", ""), size);
    assert_eq!(shelf.of(CLAUDE, "bir", ""), Some(Size::Largest));
    assert_eq!(shelf.of(CODEX, "bir", "mac#proje"), Some(Size::Auto));
    assert_eq!(shelf.of(CODEX, "iki", ""), None);
    shelf.keep(CODEX, "bir", "", Some(Size::Auto)).unwrap();
    assert_eq!(shelf.of(CODEX, "bir", ""), None);
    assert_eq!(shelf.usual(CLAUDE), Size::Auto);
    shelf.keep_usual(CLAUDE, Size::Largest).unwrap();
    assert_eq!(shelf.usual(CLAUDE), Size::Largest);
    assert_eq!(shelf.usual(CODEX), Size::Auto);
    for (id, space) in [("", ""), ("a\nb", ""), ("a", "b\0")] {
        assert!(shelf.keep(CODEX, id, space, size).is_err());
    }
    assert!(shelf.keep(CODEX, &"a".repeat(300), "", size).is_err());
}
#[test]
fn a_file_we_cannot_read_is_not_replaced_by_one_new_choice() {
    let home = dir("unreadable");
    let file = home.0.join("context-sizes.json");
    let shelf = Shelf::at(&home.0);
    shelf.keep(CODEX, "one", "", Some(Size::Largest)).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        let unreadable = fs::read(&file).is_err();
        let result = shelf.keep(CLAUDE, "two", "", Some(Size::Largest));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(!unreadable || result.is_err());
        assert_eq!(shelf.of(CODEX, "one", ""), Some(Size::Largest));
    }
    for data in [
        vec![b' '; 1024 * 1024 + 1],
        br#"{"version":2,"chats":[]}"#.to_vec(),
    ] {
        fs::write(&file, &data).unwrap();
        assert!(shelf.keep_usual(CODEX, Size::Largest).is_err());
        assert_eq!(fs::read(&file).unwrap(), data);
    }
}
#[test]
fn a_damaged_context_row_cannot_target_the_local_chat_or_discard_other_choices() {
    let home = dir("damaged-row");
    let file = home.0.join("context-sizes.json");
    let shelf = Shelf::at(&home.0);
    for data in [
        r#"{"version":1,"usual":[],"chats":[["codex","one",null,"largest",1]]}"#,
        r#"{"version":1,"usual":[],"chats":{"other":"choices"}}"#,
        r#"{"version":1,"usual":[["unknown","largest"]],"chats":[]}"#,
    ] {
        fs::write(&file, data).unwrap();
        assert_eq!(shelf.of(CODEX, "one", ""), None);
        assert!(shelf.keep_usual(CLAUDE, Size::Largest).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), data);
    }
}
#[test]
fn a_damaged_file_is_kept_beside_the_new_one() {
    let home = dir("damaged");
    let file = home.0.join("context-sizes.json");
    fs::write(&file, "{yarım").unwrap();
    let shelf = Shelf::at(&home.0);
    assert_eq!(shelf.of(CODEX, "bir", ""), None);
    shelf.keep(CODEX, "bir", "", Some(Size::Largest)).unwrap();
    assert_eq!(shelf.of(CODEX, "bir", ""), Some(Size::Largest));
    let names = fs::read_dir(&home.0).unwrap();
    let names = names.map(|f| f.unwrap().file_name().into_string().unwrap());
    assert!(names.into_iter().any(|n| n.contains("damaged")));
    // Rows that make no sense are left out, the others count.
    let odd = r#"{"version":1,"usual":[["codex","800k"]],"chats":[["codex","a","","5",1],["x","b","","auto",1],["claude","c","","largest",1]]}"#;
    fs::write(&file, odd).unwrap();
    assert_eq!(shelf.usual(CODEX), Size::Auto);
    assert_eq!(shelf.of(CODEX, "a", ""), None);
    assert_eq!(shelf.of(CLAUDE, "c", ""), Some(Size::Largest));
}
#[test]
fn another_program_that_hangs_does_not_hold_up_the_window() {
    let home = dir("held");
    let shelf = Shelf::at(&home.0);
    let size = Some(Size::Largest);
    shelf.keep(CODEX, "bir", "", size).unwrap();
    let held = crate::system::lock(&home.0.join("context-sizes.lock"), true).unwrap();
    let start = std::time::Instant::now();
    assert!(shelf.keep(CODEX, "iki", "", size).is_err());
    assert!(start.elapsed() < std::time::Duration::from_secs(5));
    // What stands there can be read all the same.
    assert_eq!(shelf.of(CODEX, "bir", ""), size);
    drop(held);
    shelf.keep(CODEX, "iki", "", size).unwrap();
    assert_eq!(shelf.of(CODEX, "iki", ""), size);
}
#[test]
fn the_oldest_choices_make_room() {
    let home = dir("many");
    let shelf = Shelf::at(&home.0);
    let row = |n: usize| format!(r#"["codex","c{n}","","largest",{n}]"#);
    let rows: Vec<_> = (0..1000).map(row).collect();
    let text = format!(r#"{{"version":1,"usual":[],"chats":[{}]}}"#, rows.join(","));
    fs::write(home.0.join("context-sizes.json"), text).unwrap();
    shelf.keep(CODEX, "neu", "", Some(Size::Largest)).unwrap();
    assert_eq!(shelf.of(CODEX, "c0", ""), None);
    assert_eq!(shelf.of(CODEX, "c1", ""), Some(Size::Largest));
    assert_eq!(shelf.of(CODEX, "neu", ""), Some(Size::Largest));
}
#[test]
fn a_new_chat_keeps_its_size_under_the_name_it_gets() {
    let home = dir("own");
    let shelf = Shelf::at(&home.0);
    let size = Size::Tokens(600_000);
    let mut own = Own::default();
    own.follow(CODEX, None, "", &shelf).unwrap();
    assert_eq!(own.now(true, Size::Largest), Size::Largest);
    assert_eq!(own.now(false, Size::Largest), Size::Auto);
    own.pick(size, None, "", &shelf).unwrap();
    own.follow(CODEX, Some("bir"), "", &shelf).unwrap();
    assert_eq!(own.now(false, Size::Auto), size);
    // The app was closed, and the chat is opened again.
    let mut again = Own::default();
    again.follow(CODEX, Some("bir"), "", &shelf).unwrap();
    assert_eq!(again.now(false, Size::Auto), size);
    // Another name for the same chat, as after /clear.
    again.follow(CODEX, Some("iki"), "", &shelf).unwrap();
    assert_eq!(shelf.of(CODEX, "iki", ""), Some(size));
    // Another assistant in the same place.
    again.follow(CLAUDE, None, "", &shelf).unwrap();
    assert_eq!(again.now(false, Size::Auto), Size::Auto);
    // What new chats begin with stays with the chat, also when that setting changes.
    let mut new = Own::default();
    new.follow(CLAUDE, None, "", &shelf).unwrap();
    new.begins(Size::Largest);
    new.follow(CLAUDE, Some("üç"), "", &shelf).unwrap();
    assert_eq!(shelf.of(CLAUDE, "üç", ""), Some(Size::Largest));
    // Picked before anybody looked which chat it is.
    let mut early = Own::with(Some(size));
    early.follow(CODEX, Some("dört"), "", &shelf).unwrap();
    assert_eq!(shelf.of(CODEX, "dört", ""), Some(size));
}
#[test]
fn another_computer_keeps_the_size_once_it_has_heard_it() {
    let home = dir("far");
    let shelf = Shelf::at(&home.0);
    let far = "mac#proje";
    let mut own = Own::default();
    own.follow(CODEX, Some("bir"), far, &shelf).unwrap();
    own.told(Some(Size::Largest));
    assert_eq!(own.picked, Some(Size::Largest));
    own.pick(Size::Auto, Some("bir"), far, &shelf).unwrap();
    // It has not been sent, so what the other one still has does not count, not even after
    // a restart.
    own.told(Some(Size::Largest));
    let mut again = Own::default();
    again.follow(CODEX, Some("bir"), far, &shelf).unwrap();
    again.told(Some(Size::Largest));
    assert_eq!(
        (own.picked, again.picked),
        (Some(Size::Auto), Some(Size::Auto))
    );
    own.arrived(far, &shelf).unwrap();
    assert_eq!(shelf.of(CODEX, "bir", far), None);
    // Somebody has picked another one from a second computer.
    own.told(Some(Size::Tokens(400_000)));
    assert_eq!(own.picked, Some(Size::Tokens(400_000)));
}
#[test]
fn what_another_computer_says_about_its_models_is_checked() {
    let told = Limits::told(CODEX, 32_000, 258_400, 828_400, 95);
    assert_eq!(told, Some(astra()));
    assert_eq!(astra().encode(), "[32000,258400,828400,95]");
    assert_eq!(Limits::told(CODEX, 32_000, 0, 0, 95).unwrap().most, None);
    assert_eq!(Limits::told(CLAUDE, 100_000, 400_000, 0, 100), None);
    assert_eq!(Limits::told(CODEX, 0, 1, 1, 95), None);
    assert_eq!(Limits::told(CODEX, 32_000, 1, 1, 0), None);
    let agy = Connection::LocalAcp(crate::connection::Profile::Antigravity);
    assert_eq!(Limits::told(agy, 32_000, 258_400, 828_400, 95), None);
}
