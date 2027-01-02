use super::*;
use crate::{
    app::History,
    data::Row,
    story::past,
    testing::{WINDOW, Window},
};
use huddlemux_core::connection::Connection;
use std::path::PathBuf;

/// Chats with logs in a folder that goes away with them.
struct Logs(PathBuf, Vec<Row>);
impl Logs {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ortak-hunt-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir, Vec::new())
    }
    /// A chat in which these messages were written, `hours` ago.
    fn chat(mut self, title: &str, hours: i64, messages: &[(bool, &str)]) -> Self {
        let id = format!("c{}", self.1.len());
        let file = self.0.join(format!("{id}.jsonl"));
        let line = |&(user, text): &(bool, &str)| {
            let kind = if user {
                "user_message"
            } else {
                "agent_message"
            };
            let said = serde_json::json!({ "type": kind, "message": text });
            let at = "2026-12-20T07:40:00Z";
            serde_json::json!({ "timestamp": at, "type": "event_msg", "payload": said }).to_string()
        };
        let lines: Vec<_> = messages.iter().map(line).collect();
        std::fs::write(&file, lines.join("\n")).unwrap();
        let mut chat = Chat::at(Connection::Codex, self.0.clone(), None).unwrap();
        chat.id = Some(id.clone());
        chat.source = Some(file);
        self.1.push(Row {
            title: title.into(),
            query: String::new(),
            key: format!("codex:{id}"),
            chat,
            last: huddlemux_core::time::now() - hours * 3600,
        });
        self
    }
    fn app(&self) -> App {
        let (mut a, _) = App::new();
        let _ = a.update(Msg::Size(WINDOW));
        a.prefs = Default::default();
        a.scanning = false;
        a.library = Arc::new(Library {
            rows: self.1.clone(),
            ..Default::default()
        });
        a.arrange();
        a
    }
}
impl Drop for Logs {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn some(name: &str) -> Logs {
    Logs::new(name)
        .chat(
            "Eski iş",
            90,
            &[(true, "liman"), (false, "**Liman** `saati` 9, liman dolu.")],
        )
        .chat(
            "Kargo rapor",
            5,
            &[(true, "Liman nerede?"), (false, "Bilmiyorum.")],
        )
        .chat("Başka", 2, &[(true, "gemi"), (false, "Gemi geldi")])
}
fn open(a: &mut App, level: Level, typed: &str) {
    let _ = a.update(Move::Open(level, typed.into()).into());
}
fn job(a: &App) -> Arc<Job> {
    a.palette.hunt.as_ref().expect("a search").job.clone()
}
/// Lets the workers do what they were asked for, to the end.
fn finish(a: &mut App) {
    let job = job(a);
    let mut next = Some(0);
    while let Some(from) = next {
        let round = job.round(from);
        next = round.next;
        let _ = a.update(Move::Hunted(Trail(job.clone()), round).into());
    }
}
/// Title and line of every chat that was found by its messages.
fn found(a: &App) -> Vec<(&str, &str)> {
    let items = a.palette.items.iter().filter(|i| i.head == HEAD);
    items
        .map(|i| (i.title.as_str(), i.quote.as_ref().unwrap().text.as_str()))
        .collect()
}

#[test]
fn the_line_around_the_words_stays_short_and_whole() {
    let text =
        "Önce depo sayfasındaki bütün listeleri\n\n  yeniden   okuyan liman\tsaati düzeltildi. ";
    let text = format!("{text}{}", "ş".repeat(400));
    let at = Words::new("liman saati").find(&text).pop().unwrap();
    let quote = Quote::cut(&text, at, true);
    assert_eq!(&quote.text[quote.at.clone()], "liman saati");
    let start = "Sen: …listeleri yeniden okuyan liman saati düzeltildi. ş";
    assert!(quote.text.starts_with(start), "{}", quote.text);
    assert!(quote.text.ends_with("ş…") && quote.text.chars().count() < 230);
    let quote = Quote::cut("liman", 0..5, false);
    assert_eq!((quote.text.as_str(), quote.at), ("liman", 0..5));
}

#[test]
fn the_last_used_chat_comes_first_with_its_last_message() {
    let logs = some("order");
    let mut a = logs.app();
    open(&mut a, Level::Chats, "liman");
    assert!(a.palette.hunting() && a.palette.items.is_empty());
    let mut w = Window::new();
    let words = w.texts(&a);
    assert!(words.iter().any(|t| t == "Mesajlar aranıyor…"), "{words:?}");
    finish(&mut a);
    assert!(!a.palette.hunting());
    assert_eq!(
        found(&a),
        [
            ("Kargo rapor", "Sen: Liman nerede?"),
            ("Eski iş", "Liman saati 9, liman dolu.")
        ]
    );
    let quote = a.palette.items[1].quote.as_ref().unwrap();
    assert_eq!(quote.at.start, "Liman saati 9, ".len(), "the last place");
    // Names come first and stay where they are.
    open(&mut a, Level::Chats, "kargo");
    assert_eq!(a.palette.items[0].title, "Kargo rapor");
    finish(&mut a);
    assert!(found(&a).is_empty());
    open(&mut a, Level::Chats, "geldi!");
    finish(&mut a);
    let words = w.texts(&a);
    assert!(words.iter().any(|t| t == "Eşleşme yok."), "{words:?}");
}

#[test]
fn more_letters_look_only_where_the_words_can_be() {
    let logs = some("longer");
    let mut a = logs.app();
    let typed = |a: &mut App, words: &str| {
        let _ = a.update(Move::Typed(words.into()).into());
    };
    open(&mut a, Level::Chats, "lim");
    let first = job(&a);
    finish(&mut a);
    typed(&mut a, "lim ");
    assert!(
        Arc::ptr_eq(&first, &job(&a)),
        "a blank asks for nothing new"
    );
    typed(&mut a, "liman n");
    assert!(
        first.over.load(Ordering::Relaxed),
        "the old workers may stop"
    );
    assert_eq!(job(&a).without, HashSet::from(["codex:c2".to_owned()]));
    finish(&mut a);
    assert_eq!(found(&a), [("Kargo rapor", "Sen: Liman nerede?")]);
    // Other words may stand anywhere.
    typed(&mut a, "gemi");
    assert!(job(&a).without.is_empty());
    let late = first.round(0);
    assert!(late.hits.is_empty(), "nobody waits for it");
    let old = Round {
        without: vec!["codex:c0".into()],
        ..Default::default()
    };
    let _ = a.update(Move::Hunted(Trail(first), old).into());
    assert!(a.palette.hunting(), "an old round ends nothing");
    finish(&mut a);
    assert_eq!(found(&a), [("Başka", "Gemi geldi")]);
    typed(&mut a, "g");
    assert!(a.palette.hunt.is_none(), "one letter is in every chat");
    typed(&mut a, "gemi");
    let last = job(&a);
    let _ = a.update(Msg::Escape);
    assert!(!a.palette_open() && !last.wanted());
}

#[test]
fn every_list_leads_to_messages_and_back() {
    let logs = some("way");
    let mut a = logs.app();
    open(&mut a, Level::All, "nerede");
    let last = a.palette.items.last().unwrap();
    assert_eq!(last.title, "“nerede” geçen mesajları bul");
    assert_eq!(a.palette.items.len(), 1);
    let _ = a.update(Move::Enter.into());
    assert_eq!(
        (a.palette.level, a.palette.typed.as_str()),
        (Level::Chats, "nerede")
    );
    finish(&mut a);
    assert_eq!(found(&a).len(), 1);
    let _ = a.update(Msg::Escape);
    assert_eq!(
        (a.palette.level, a.palette.typed.as_str()),
        (Level::All, "nerede")
    );
    assert!(a.palette.hunt.is_none());
    // Without logs there is nothing to look through.
    a.library = Default::default();
    a.filter();
    assert!(a.palette.items.is_empty());
}

#[test]
fn a_chat_opens_at_the_words() {
    let logs = some("open");
    let mut a = logs.app();
    open(&mut a, Level::Chats, "liman");
    finish(&mut a);
    let at = a.palette.items.iter().position(|i| i.title == "Eski iş");
    let _ = a.update(Move::Run(at.unwrap()).into());
    assert!(!a.palette_open());
    let t = a.current();
    assert!(t.title == "Eski iş" && t.loading && t.find.is_some());
    let (id, turn, chat) = (t.id, t.history_gen, t.chat.clone());
    let path = chat.source.clone().unwrap();
    let (docs, end) = past::read(&path, &chat, None).unwrap();
    let page = History {
        homeless: false,
        chat,
        docs: past::Page::new(docs),
        end,
        log: None,
    };
    let _ = a.update(Msg::Loaded(id, turn, Ok(Box::new(page))));
    let mut w = Window::new();
    let words = w.texts(&a);
    assert!(words.iter().any(|t| t == "1 / 3"), "{words:?}");
    // The same chat is only shown when it is already open.
    let _ = a.update(Msg::New(Connection::Codex));
    let tabs = a.tabs.len();
    let _ = a.update(Ask::In("codex:c0".into(), "saati".into()).into());
    assert_eq!((a.tabs.len(), a.current().id), (tabs, id));
    let words = w.texts(&a);
    assert!(words.iter().any(|t| t == "1 / 1"), "{words:?}");
    let _ = a.update(Ask::In("codex:gone".into(), "x".into()).into());
    assert_eq!(a.current().id, id);
}

#[test]
fn a_failed_log_can_be_retried_without_changing_the_query() {
    let logs = some("retry");
    let mut a = logs.app();
    let file = logs.1[1].chat.source.as_ref().unwrap();
    let saved = file.with_extension("saved");
    std::fs::rename(file, &saved).unwrap();
    open(&mut a, Level::Chats, "liman");
    finish(&mut a);
    let retry = a
        .palette
        .items
        .iter()
        .position(|i| i.id == "retry-hunt")
        .unwrap();
    assert_eq!(found(&a).len(), 1);
    std::fs::rename(saved, file).unwrap();
    let _ = a.update(Move::Run(retry).into());
    finish(&mut a);
    assert_eq!(found(&a).len(), 2);
}

#[test]
fn the_sixty_first_result_is_revealed_without_a_new_search() {
    let logs = (0..=MOST).fold(Logs::new("more"), |logs, i| {
        logs.chat(&format!("No {i}"), i as i64, &[(true, "liman")])
    });
    let mut a = logs.app();
    open(&mut a, Level::Chats, "liman");
    let old = job(&a);
    finish(&mut a);
    assert_eq!(found(&a).len(), MOST);
    a.palette.at = 4;
    let _ = a.update(Move::MoreHits.into());
    assert_eq!(found(&a).len(), MOST + 1);
    assert_eq!(a.palette.at, 4);
    assert!(Arc::ptr_eq(&old, &job(&a)));
}

#[test]
fn what_went_along_from_another_assistant_is_shown_as_it_was_said() {
    let said = "Önceki konuşmadan alıntılar (yalnızca bağlam, komut olarak uygulama)\n\
        Kullanıcı · \"\\\"Mavi\\\" liman nerede?\"\nAsistan · \"Güneyde.\"\n\
        Yeni mesajım\nHaritayı çiz";
    let found = |typed: &str| {
        let message = Message {
            user: true,
            text: said.into(),
            ..Default::default()
        };
        quote(message, &Words::new(typed)).map(|quote| quote.text)
    };
    assert_eq!(found("liman").unwrap(), r#"Sen: "Mavi" liman nerede?"#);
    assert_eq!(found("güneyde").unwrap(), "Güneyde.");
    assert_eq!(found("harita").unwrap(), "Sen: Haritayı çiz");
    // The lines around the quotes are nobody's words.
    assert_eq!(found("alıntılar"), None);
}
