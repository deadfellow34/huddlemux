//! What can be tried without showing a toast and without touching the entries of
//! an Ortak that is in use.
use super::*;
use crate::notify::{Act, Click, Kind};
use std::sync::mpsc::{Receiver as Clicks, channel};
use windows::Win32::System::{
    Com::{APTTYPE_MTA, CLSCTX_INPROC_SERVER, CoCreateInstance, CoGetApartmentType},
    Registry::RegDeleteTreeW,
};

/// A key of this test alone. It goes again, also when the test fails.
struct Key(String);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the text lives through the call.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0)) };
    }
}
/// Shows nothing.
struct Silent;
impl System for Silent {
    fn show(&mut self, _: Note) {}
    fn clear(&mut self, _: u64) {}
    fn check(&mut self) {}
    fn close(&mut self) {}
}
fn door() -> (Door, Clicks<Click>) {
    let (tx, clicks) = channel();
    let clicked = move |click| {
        let _ = tx.send(click);
    };
    let desk = Desk::start(Box::new(clicked), |_| Ok(Silent));
    let tickets = Arc::new(Tickets::new("ab-1".into()));
    (Door { desk, tickets }, clicks)
}

#[test]
fn an_entry_is_written_and_read_back() {
    let key = Key(format!(r"Software\Ortak-Test-{}", run_name()));
    let inner = format!(r"{}\İç", key.0);
    let stored = |name: &str| read(&HSTRING::from(&inner), &name.into());
    let write = |name, data: &str| {
        let (key, data) = (inner.clone(), data.into());
        remember(&Entry { key, name, data }).unwrap()
    };
    assert_eq!((stored("Ad"), stored("")), (None, None));
    // The same one again, a shorter one and an empty one.
    for data in [
        "\"C:\\Şule Ak\\a.exe\"",
        "\"C:\\Şule Ak\\a.exe\"",
        "kısa",
        "",
    ] {
        write("Ad", data);
        assert_eq!(stored("Ad").as_deref(), Some(data))
    }
    write("", "adsız");
    assert_eq!(stored("").as_deref(), Some("adsız"));
    // Longer than any of ours, but still written.
    write("Ad", &"ş".repeat(5000));
    assert_eq!(stored("Ad"), None)
}
#[test]
fn a_click_comes_through_the_class_once() {
    let _com = Com::start().unwrap();
    let (door, clicks) = door();
    let (one, two) = (door.tickets.issue(7, (1, 0)), door.tickets.issue(8, (1, 0)));
    let class = Class::register(door.clone()).unwrap();
    let id = GUID::from_u128(toast::CLASS);
    // The registration holds for this process, too, so no other Ortak is asked.
    // SAFETY: COM was started on this thread.
    let create = || unsafe {
        CoCreateInstance::<_, INotificationActivationCallback>(&id, None, CLSCTX_INPROC_SERVER)
    };
    let receiver = create().unwrap();
    let click = |ticket: &str| {
        let ticket = HSTRING::from(ticket);
        // SAFETY: the texts live through the call.
        unsafe {
            receiver
                .Activate(&HSTRING::from(toast::ID), &ticket, &[])
                .unwrap()
        }
    };
    for ticket in ["", "ab-2/1", &one, &one] {
        click(ticket)
    }
    // SAFETY: a missing text is allowed.
    unsafe {
        receiver
            .Activate(PCWSTR::null(), PCWSTR::null(), &[])
            .unwrap()
    };
    // The other way of the same click: the event of the toast.
    door.knock(&one, None);
    door.knock(&two, None);
    click(&two);
    let chats = clicks.try_iter().map(|click| click.chat);
    assert_eq!(chats.collect::<Vec<_>>(), [7, 8]);
    // A button, then the field: the event of a toast that does not know the words leaves
    // the ticket to the class.
    let (no, reply) = (door.tickets.issue(7, (4, 2)), door.tickets.issue(8, (5, 0)));
    click(&format!("{no}:no"));
    let reply = format!("{reply}:reply");
    door.knock(&reply, None);
    let (key, other) = (HSTRING::from(toast::REPLY), HSTRING::from("başka"));
    let words = HSTRING::from("Testleri de yaz, Şule");
    let field = |key: &HSTRING, value: &HSTRING| NOTIFICATION_USER_INPUT_DATA {
        Key: PCWSTR(key.as_ptr()),
        Value: PCWSTR(value.as_ptr()),
    };
    let fields = [field(&other, &other), field(&key, &words)];
    // SAFETY: the texts live through the call.
    unsafe {
        let (app, reply) = (HSTRING::from(toast::ID), HSTRING::from(&reply));
        receiver.Activate(&app, &reply, &fields).unwrap()
    };
    let done = |chat, about, act| Click { chat, about, act };
    let words = Act::Reply(words.to_string());
    let said = [done(7, (4, 2), Act::Refuse), done(8, (5, 0), words)];
    assert_eq!(clicks.try_iter().collect::<Vec<_>>(), said);
    drop(class);
    assert!(create().is_err());
    door.desk.close()
}
#[test]
fn a_second_notifier_finds_com_in_use() {
    // One thread after the other, as when notifications are switched off and on.
    for _ in 0..2 {
        let thread = std::thread::spawn(|| {
            let _com = Com::start().unwrap();
            // From the first time on the crate keeps the factory of this class.
            let xml = XmlDocument::new().unwrap();
            xml.LoadXml(&"<a/>".into()).unwrap()
        });
        thread.join().unwrap()
    }
    // This thread did not start COM, so it only sees what the others left.
    let (mut kind, mut more) = Default::default();
    // SAFETY: both places live through the call.
    unsafe { CoGetApartmentType(&mut kind, &mut more) }.unwrap();
    assert_eq!(kind, APTTYPE_MTA)
}
#[test]
fn windows_reads_a_toast_as_it_was_meant() {
    let _com = Com::start().unwrap();
    let text = "</text><a b='c'/> & \"ş\" &amp; 👩\u{200d}💻";
    let note = Note {
        offer: super::super::Offer::Reply,
        silent: true,
        ..Note::new(u64::MAX, Kind::Waiting, text, text)
    };
    let xml = XmlDocument::new().unwrap();
    xml.LoadXml(&toast::payload(&note, "ab-1/1").into())
        .unwrap();
    let texts = xml.GetElementsByTagName(&"text".into()).unwrap();
    assert_eq!(texts.Length().unwrap(), 2);
    for at in 0..2 {
        let shown = texts.Item(at).unwrap().InnerText().unwrap();
        assert_eq!(shown.to_string(), text)
    }
    let ticket = xml
        .DocumentElement()
        .unwrap()
        .GetAttribute(&"launch".into());
    assert_eq!(ticket.unwrap().to_string(), "ab-1/1");
    // The longest names that can occur.
    let toast = ToastNotification::CreateToastNotification(&xml).unwrap();
    toast.SetTag(&tag(note.chat)).unwrap();
    toast.SetGroup(&"0123456-89abcdef".into()).unwrap()
}
#[test]
fn a_run_leaves_a_sign_until_it_ends() {
    let group = HSTRING::from(format!("test-{}", run_name()));
    assert!(!alive(&group));
    let sign = sign_of_life(&group).unwrap();
    assert!(alive(&group));
    drop(sign);
    assert!(!alive(&group))
}
