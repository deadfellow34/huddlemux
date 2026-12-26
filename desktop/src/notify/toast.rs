//! What a Windows toast says, where its click leads and what the registry has to
//! know about Huddlemux. The calls to Windows are in `windows`; this part is tested
//! on every system.
use super::{About, Act, Click, Kind, Note, Offer, State, chats::Chats, text::escape};
use crate::lang::say;
use std::{
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// AppUserModelID, the name Windows knows a program by. The settings the user
/// made for Huddlemux hang on it, so it must not change.
pub const ID: &str = "com.github.deadfellow34.huddlemux";
/// The COM class that Windows hands a click to.
pub const CLASS: u128 = 0xb5c95e1b_fc1f_40af_8522_ac6820013438;

/// Where the icon is put below the local app data.
pub const ICON_FILE: &str = r"Huddlemux\huddlemux.png";

/// A text below HKEY_CURRENT_USER.
#[derive(Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    pub name: &'static str,
    pub data: String,
}
/// Everything Windows has to know. Huddlemux-Setup removes both keys and the icon
/// again (desktop/installer/src/install.rs), so another one belongs there, too.
pub fn entries(program: &Path, icon: Option<&Path>) -> Vec<Entry> {
    let class = class_name();
    let app = format!(r"Software\Classes\AppUserModelId\{ID}");
    let entry = |name, data: String| Entry {
        key: app.clone(),
        name,
        data,
    };
    let mut entries = vec![
        entry("DisplayName", "Huddlemux".into()),
        // Behind the icon on the settings page.
        entry("IconBackgroundColor", "FFDDDDDD".into()),
        entry("CustomActivator", class.clone()),
        // Started for the click on a toast that has outlived its program.
        Entry {
            key: format!(r"Software\Classes\CLSID\{class}\LocalServer32"),
            name: "",
            data: format!("\"{}\"", program.display()),
        },
    ];
    entries.extend(icon.map(|icon| entry("IconUri", icon.display().to_string())));
    entries
}
/// The class as the registry writes it.
fn class_name() -> String {
    let hex = format!("{CLASS:032X}");
    let part = |from: usize, to: usize| &hex[from..to];
    format!(
        "{{{}-{}-{}-{}-{}}}",
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32)
    )
}

/// What stands behind the ticket when a button was used, and the name of the field.
const REFUSE: &str = "no";
const ALLOW: &str = "yes";
pub const REPLY: &str = "reply";
/// More than anybody writes into a line that short.
const MOST: usize = 4000;

/// The buttons and the field below the text. One that does its work without the window
/// says so, and Windows leaves the window where it is.
fn actions(note: &Note, ticket: &str) -> String {
    let button = |title: &str, what: &str, more: &str| {
        let title = say(title);
        format!(r#"<action content="{title}" arguments="{ticket}:{what}"{more}/>"#)
    };
    let quiet = r#" activationType="background""#;
    let open = format!(r#"<action content="{}" arguments="{ticket}"/>"#, say("Aç"));
    let refuse = button("Reddet", REFUSE, quiet);
    let rows = match (note.offer, note.kind) {
        (Offer::Nothing, Kind::Waiting) => open,
        (Offer::Nothing, _) => return String::new(),
        (Offer::Refuse, _) => format!("{open}{refuse}"),
        (Offer::Decide, _) => format!("{}{refuse}{open}", button("İzin ver", ALLOW, quiet)),
        (Offer::Reply, _) => format!(
            r#"<input id="{REPLY}" type="text" placeHolderContent="{}"/>{}{open}"#,
            say("Yanıtını yaz"),
            button(
                "Gönder",
                REPLY,
                &format!(r#"{quiet} hint-inputId="{REPLY}""#)
            )
        ),
    };
    format!("<actions>{rows}</actions>")
}
/// What a click means: the ticket, and what was done. `words` is what stands in the
/// field. None for something that no toast of ours has.
pub fn read<'a>(arguments: &'a str, words: Option<&str>) -> Option<(&'a str, Act)> {
    let Some((ticket, what)) = arguments.split_once(':') else {
        return Some((arguments, Act::Open));
    };
    let act = match what {
        REFUSE => Act::Refuse,
        ALLOW => Act::Allow,
        REPLY => Act::Reply(words?.chars().take(MOST).collect()),
        _ => return None,
    };
    Some((ticket, act))
}

/// The toast as XML. `ticket` comes back with the click.
pub fn payload(note: &Note, ticket: &str) -> String {
    let stay = if note.kind == Kind::Waiting {
        r#" duration="long""#
    } else {
        ""
    };
    let text = |text: &str| match text {
        "" => String::new(),
        text => format!("<text>{}</text>", escape(text)),
    };
    let sound = match note.silent {
        true => r#"<audio silent="true"/>"#,
        false => "",
    };
    format!(
        r#"<toast launch="{ticket}"{stay}><visual><binding template="ToastGeneric">{}{}</binding></visual>{sound}{}</toast>"#,
        text(&note.title),
        text(&note.body),
        actions(note, ticket)
    )
}

/// Windows reports a click twice, through the toast and through the class, and in
/// any order. A ticket leads to its chat only once, whatever was done with the toast,
/// and it knows what that was about. It names the run as well: the class can be asked
/// about a toast of an earlier or of another running Huddlemux.
pub struct Tickets {
    run: String,
    open: Mutex<(u64, Chats<Ticket>)>,
}
type Ticket = (String, About);
impl Tickets {
    /// `run` consists of letters that need no escape.
    pub fn new(run: String) -> Self {
        let open = Mutex::new((0, Chats::default()));
        Self { run, open }
    }
    fn lock(&self) -> MutexGuard<'_, (u64, Chats<Ticket>)> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// For the toast of `chat`. The ticket of an older one is void.
    pub fn issue(&self, chat: u64, about: About) -> String {
        let mut open = self.lock();
        open.0 += 1;
        let ticket = format!("{}/{}", self.run, open.0);
        open.1.put(chat, (ticket.clone(), about));
        ticket
    }
    pub fn void(&self, chat: u64) {
        self.lock().1.take(chat);
    }
    pub fn redeem(&self, ticket: &str, act: Act) -> Option<Click> {
        let mut open = self.lock();
        let chat = open.1.chat(|(own, _)| own == ticket)?;
        let (_, about) = open.1.take(chat)?;
        Some(Click { chat, about, act })
    }
}

/// A value of Windows.UI.Notifications.NotificationSetting.
pub fn state(setting: i32) -> State {
    let reason = match setting {
        0 => return State::Ready,
        1 => {
            "Windows’ta Huddlemux’un bildirimleri kapalı. Ayarlar > Sistem > Bildirimler bölümünden aç."
        }
        2 => "Windows bildirimleri kapalı. Ayarlar > Sistem > Bildirimler bölümünden aç.",
        3 => "Bu bilgisayarı yöneten kurum bildirimleri kapatmış. Yöneticine sor.",
        _ => {
            "Windows, Huddlemux’un bildirimlerini göstermiyor. Ayarlar > Sistem > Bildirimler bölümüne bak."
        }
    };
    State::Off(reason.into())
}
/// Windows gave this error instead of a toast.
pub fn refused(code: i32) -> State {
    State::Off(format!(
        "Windows bildirimi göstermedi (0x{code:08X}). Ayarlar > Sistem > Bildirimler bölümüne bak, sonra Huddlemux’u yeniden aç."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(title: &str, body: &str, kind: Kind) -> Note {
        Note::new(1, kind, title, body)
    }
    fn chat(tickets: &Tickets, ticket: &str) -> Option<u64> {
        tickets.redeem(ticket, Act::Open).map(|click| click.chat)
    }

    #[test]
    fn a_toast_is_one_piece_of_xml() {
        assert_eq!(
            payload(&note("Kargo", "Yanıt hazır", Kind::Ready), "ab-1/1"),
            "<toast launch=\"ab-1/1\"><visual><binding template=\"ToastGeneric\">\
             <text>Kargo</text><text>Yanıt hazır</text></binding></visual></toast>"
        );
        // Nothing in a text can end it and add a part of its own.
        let toast = payload(&note("</text><audio/>", "a & b", Kind::Failed), "t");
        assert!(toast.contains("<text>&lt;/text&gt;&lt;audio/&gt;</text>"));
        assert!(toast.contains("<text>a &amp; b</text>"));
        assert_eq!(toast.matches("<text>").count(), 2)
    }
    #[test]
    fn only_a_waiting_note_stays_longer() {
        let long = |kind| payload(&note("a", "", kind), "t").contains("duration=\"long\"");
        assert!(long(Kind::Waiting) && !long(Kind::Ready) && !long(Kind::Failed));
        // An empty line would only take room.
        assert_eq!(
            payload(&note("a", "", Kind::Ready), "t")
                .matches("<text>")
                .count(),
            1
        )
    }
    #[test]
    fn only_what_is_offered_can_be_done() {
        let toast = |kind, offer| {
            let note = note("a", "b", kind);
            payload(&Note { offer, ..note }, "ab-1/1")
        };
        let has = |toast: &str, what: &str| toast.contains(what);
        let plain = toast(Kind::Failed, Offer::Nothing);
        assert!(!has(&plain, "<action") && !has(&plain, "<input"));
        let waits = toast(Kind::Waiting, Offer::Refuse);
        assert!(has(&waits, r#"content="Aç" arguments="ab-1/1"/>"#));
        assert!(has(&waits, r#"content="Reddet" arguments="ab-1/1:no""#));
        assert!(!has(&waits, "İzin ver"));
        let whole = toast(Kind::Waiting, Offer::Decide);
        assert!(has(&whole, r#"content="İzin ver" arguments="ab-1/1:yes""#));
        let ready = toast(Kind::Ready, Offer::Reply);
        assert!(has(&ready, r#"<input id="reply" type="text""#));
        assert!(has(&ready, r#"hint-inputId="reply""#));
        // The field comes before the buttons, or Windows takes none of it.
        assert!(ready.find("<input") < ready.find("<action "));
        assert!(!has(&ready, "<audio"));
        let silent = Note {
            silent: true,
            ..note("a", "b", Kind::Ready)
        };
        assert!(has(
            &payload(&silent, "t"),
            r#"<audio silent="true"/></toast>"#
        ));
    }
    #[test]
    fn a_button_says_what_was_done() {
        assert_eq!(read("ab-1/1", None), Some(("ab-1/1", Act::Open)));
        assert_eq!(read("ab-1/1:no", None), Some(("ab-1/1", Act::Refuse)));
        assert_eq!(read("ab-1/1:yes", Some("x")), Some(("ab-1/1", Act::Allow)));
        let words = Act::Reply("Şimdi testleri yaz".into());
        let given = read("ab-1/1:reply", Some("Şimdi testleri yaz"));
        assert_eq!(given, Some(("ab-1/1", words)));
        // The other report of the click may bring the words.
        assert_eq!(read("ab-1/1:reply", None), None);
        for odd in ["ab-1/1:", "ab-1/1:session", ":no:yes"] {
            assert_eq!(read(odd, Some("x")), None, "{odd}");
        }
        let long = "ş".repeat(MOST * 2);
        let Some((_, Act::Reply(words))) = read("t:reply", Some(&long)) else {
            panic!()
        };
        assert_eq!(words.chars().count(), MOST);
    }
    #[test]
    fn a_ticket_leads_to_its_chat_once() {
        let tickets = Tickets::new("ab-1".into());
        let (one, two) = (tickets.issue(7, (3, 5)), tickets.issue(8, (1, 0)));
        assert_ne!(one, two);
        // The second report of the same click finds nothing.
        let click = Click {
            chat: 7,
            about: (3, 5),
            act: Act::Refuse,
        };
        assert_eq!(tickets.redeem(&one, Act::Refuse), Some(click));
        assert_eq!(chat(&tickets, &one), None);
        // Neither does a toast that was replaced or taken back.
        let newer = tickets.issue(8, (1, 1));
        assert_eq!(chat(&tickets, &two), None);
        tickets.void(8);
        assert_eq!(chat(&tickets, &newer), None);
    }
    #[test]
    fn a_ticket_of_another_run_leads_nowhere() {
        // Both count from one and have the same tabs.
        let (ours, theirs) = (Tickets::new("ab-1".into()), Tickets::new("ab-2".into()));
        let (own, foreign) = (ours.issue(7, (1, 0)), theirs.issue(7, (1, 0)));
        for wrong in [
            foreign.as_str(),
            "",
            "ab-1",
            "ab-1/",
            "ab-1/2",
            "ab-1/1 ",
            "1",
        ] {
            assert_eq!(chat(&ours, wrong), None, "{wrong}")
        }
        assert_eq!(chat(&ours, &own), Some(7))
    }
    #[test]
    fn the_registry_names_the_program_and_its_class() {
        let program = Path::new(r"C:\Users\Şule Ak\Huddlemux\huddlemux-desktop.exe");
        let entries = entries(program, Some(Path::new(r"C:\huddlemux.png")));
        let data = |name: &str| {
            let entry = entries.iter().find(|entry| entry.name == name).unwrap();
            (entry.key.as_str(), entry.data.as_str())
        };
        let app = r"Software\Classes\AppUserModelId\com.github.deadfellow34.huddlemux";
        let class = "{B5C95E1B-FC1F-40AF-8522-AC6820013438}";
        assert_eq!(data("DisplayName"), (app, "Huddlemux"));
        assert_eq!(data("CustomActivator"), (app, class));
        assert_eq!(data("IconUri"), (app, r"C:\huddlemux.png"));
        // In quotes, because Windows runs it as a command line.
        assert_eq!(
            data(""),
            (
                format!(r"Software\Classes\CLSID\{class}\LocalServer32").as_str(),
                "\"C:\\Users\\Şule Ak\\Huddlemux\\huddlemux-desktop.exe\""
            )
        );
        assert_eq!(super::entries(program, None).len(), entries.len() - 1)
    }
    #[test]
    fn the_installer_takes_everything_back() {
        let installer = include_str!("../../installer/src/install.rs");
        let icon = Path::new(ICON_FILE);
        for entry in entries(Path::new("a"), Some(icon)) {
            // Its own key or the one that holds it.
            let above = entry.key.trim_end_matches(r"\LocalServer32");
            assert!(installer.contains(&format!("r\"{above}\"")), "{above}")
        }
        assert!(installer.contains(&format!("r\"{ICON_FILE}\"")))
    }
    #[test]
    fn the_setting_of_windows_becomes_a_state() {
        assert_eq!(state(0), State::Ready);
        for setting in 1..=5 {
            assert!(matches!(state(setting), State::Off(_)), "{setting}")
        }
        let State::Off(reason) = refused(0x8007_0490_u32 as i32) else {
            panic!()
        };
        assert!(reason.contains("(0x80070490)"))
    }
}
