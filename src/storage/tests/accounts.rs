//! Each account of Claude Code has its own chats, its own archive and its own choices.
use super::*;

fn second(home: &Home) -> (Account, Home) {
    let shelf = Shelf {
        own: home.places.own.clone(),
        claude: Some(home.places.claude.clone()),
        codex: None,
    };
    let account = shelf.add(Provider::Claude, "İş").unwrap().id;
    let places = home.places.of(account).unwrap();
    // Its folder is below that of the first one and goes with it.
    let dir = home.dir.join("yok");
    (account, Home { dir, places })
}

#[test]
fn a_limit_of_one_account_does_not_touch_the_chats_of_another() {
    let home = Home::new("accounts");
    let (account, other) = second(&home);
    let (mine, theirs) = (home.chat("proje", 1, 40), other.chat("proje", 2, 40));
    assert_ne!(
        home.places.vault().pack_file(&mine),
        other.places.vault().pack_file(&mine)
    );
    other.policy(|p| (p.limit, p.archive) = (1, true));
    assert_eq!(Policy::read(&home.places), Policy::default());
    assert_eq!(other.sweep(&[]).unwrap().packed, 1);
    assert!(home.log("proje", &mine).is_file());
    assert!(!other.log("proje", &theirs).is_file());

    // Everybody who reads the packed one finds it, and it goes back to its own account.
    let log = other.log("proje", &theirs);
    assert!(super::there(&log) && super::ready(&log).unwrap().is_file());
    super::back(Account::default(), &theirs).unwrap();
    assert!(!log.is_file());
    super::back(account, &theirs).unwrap();
    assert!(log.is_file() && !home.log("proje", &theirs).is_file());
    std::mem::forget(other);
}

#[test]
fn a_window_asks_for_one_account_and_reminds_of_all_of_them() {
    let home = Home::new("accounts-ask");
    let (account, other) = second(&home);
    let old = other.chat("proje", 2, 25);
    let ask = |text: String| {
        let text = format!("{{{text}}}");
        ask::answer_in(&home.places, &crate::json::parse(text.as_bytes()).unwrap())
    };
    let state = |text: String| State::parse(&crate::json::parse(text.as_bytes()).unwrap()).unwrap();
    // The ordinary one asks as it always did, so an older computer understands it.
    assert_eq!(
        Ask::State.encode_of(Account::USUAL, &[]),
        Ask::State.encode(&[])
    );
    assert_eq!(state(ask(Ask::State.encode(&[])).unwrap()).soon, 0);
    assert_eq!(
        state(ask(Ask::State.encode_of(account, &[])).unwrap()).soon,
        1
    );
    assert!(ask(r#""action":"state","account":"../x""#.into()).is_err());
    assert!(ask(r#""action":"state","account":"00000000000000aa""#.into()).is_err());

    // Its limit works although only the ordinary one is ever asked for.
    other.policy(|p| (p.limit, p.archive) = (1, true));
    ask(Ask::Sweep.encode(&[])).unwrap();
    let until = std::time::Instant::now() + Duration::from_secs(20);
    while other.log("proje", &old).is_file() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20))
    }
    assert!(!other.log("proje", &old).is_file());
    while step(&other.places).is_some() && std::time::Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20))
    }
    std::mem::forget(other);
}
