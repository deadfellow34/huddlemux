use super::*;
use crate::{
    diff::{self, File},
    git::{Call, tests::Project},
    testing::{Window, run},
};
use huddlemux_core::json;
use iced::{Point, keyboard::key::Named, mouse};

const PATCH: &str = "--- a/a.rs\n+++ b/a.rs\n@@ -3,4 +3,5 @@ fn bul()\n let bir = 1;\n-let iki = 2;\n+let ikinci = 2;\n+}\n \n son();\n@@ -20,2 +21,3 @@\n }\n-eski\n+yeni\n+}\n";

fn file(patch: &str) -> File {
    diff::read(patch).0.remove(0)
}
/// A note about lines of a patch.
fn remark(patch: &str, lines: std::ops::Range<usize>, text: &str) -> Remark {
    Remark {
        text: text.into(),
        ..Remark::new("src/a.rs", &file(patch).page(), lines)
    }
}
fn place(remark: &Remark, patch: &str) -> Option<std::ops::Range<usize>> {
    remark.place(&file(patch).page())
}

#[test]
fn the_assistant_reads_where_what_and_why() {
    let mut along = Along::default();
    along.add(remark(PATCH, 1..4, "Adı  neden değişti?\n"));
    along.add(remark(PATCH, 1..2, "Bu kalsın."));
    // A field was opened and nothing was written.
    along.add(remark(PATCH, 5..6, " \n"));
    assert_eq!(along.told(), "2 satır notu");
    let told = "Şunlara bak.\n\nFarktaki satırlara notlarım:\n\n`src/a.rs:4-5`\n```diff\n-let iki = 2;\n+let ikinci = 2;\n+}\n```\nAdı  neden değişti?\n\n`src/a.rs:4` (silinen satır)\n```diff\n-let iki = 2;\n```\nBu kalsın.";
    assert_eq!(along.spoken("Şunlara bak.\n".into()), told);
    assert!(along.spoken(String::new()).starts_with(HEAD));
    assert_eq!(along.size(1), along.spoken("x".into()).len() - 1);
    let nothing = Along::default();
    assert_eq!(nothing.spoken("Merhaba\n".into()), "Merhaba\n");
    assert_eq!(nothing.size(0), 0);
}

#[test]
fn a_long_part_is_quoted_by_its_ends() {
    let lines: String = (1..=300).map(|i| format!("+satır {i}\n")).collect();
    let long = "x".repeat(2000);
    let patch = format!("--- a/a\n+++ b/a\n@@ -0,0 +1,301 @@\n{lines}+{long}\n");
    let one = remark(&patch, 9..200, "Bunlar tekrar ediyor.");
    let told = one.spoken();
    assert!(told.starts_with("`src/a.rs:10-200`\n```diff\n+satır 10\n"));
    assert!(
        told.contains("+satır 49\n … 131 satır …\n+satır 181\n"),
        "{told}"
    );
    assert!(told.contains("+satır 200\n```") && told.len() < 1200);
    assert_eq!(place(&one, &patch), Some(9..200));
    // One line without an end is not a message either.
    let one = remark(&patch, 300..301, "Kır.");
    assert!(one.spoken().len() < 500 && one.spoken().contains("x…\n"));
    assert_eq!(place(&one, &patch), Some(300..301));
}

#[test]
fn a_note_goes_with_its_lines_and_never_to_others() {
    let two = remark(PATCH, 2..3, "Adı kötü.");
    assert_eq!(place(&two, PATCH), Some(2..3));
    // Two lines were added above.
    let later = PATCH.replace(
        "@@ -3,4 +3,5 @@ fn bul()\n",
        "@@ -1,6 +1,9 @@\n+x\n+y\n bir\n iki\n",
    );
    assert_eq!(place(&two, &later), Some(6..7));
    // The line itself was written anew.
    assert_eq!(place(&two, &PATCH.replace("ikinci", "ikincil")), None);
    // Three lines say "}", so only the number tells which one it was.
    let brace = remark(PATCH, 3..4, "Gerekli mi?");
    assert_eq!(place(&brace, PATCH), Some(3..4));
    assert_eq!(place(&brace, &later), None);
    // A removed line is not the added one that says the same.
    let gone = remark(PATCH, 1..2, "Kalsın.");
    assert_eq!(place(&gone, &PATCH.replace("-let iki", "+let iki")), None);
    assert_eq!(place(&gone, "--- a/a\n+++ b/a\n"), None);
}

#[test]
fn notes_are_kept_and_read_again() {
    let mut along = Along::default();
    along.add(remark(PATCH, 1..4, "Bir \"soru\"\niki satır"));
    along.add(remark(PATCH, 7..8, ""));
    along.add(remark(PATCH, 8..9, "Son"));
    let text = along.encode();
    let read = Along::decode(&json::parse(text.as_bytes()).unwrap());
    assert_eq!(
        read.remarks.len(),
        2,
        "an empty one is nothing to come back to"
    );
    assert_eq!(read.spoken(String::new()), along.spoken(String::new()));
    assert_eq!(place(&read.remarks[0], PATCH), Some(1..4));
    // Whatever stands in the file, nothing in it breaks out of its place.
    let odd = r#"{"remarks":[{"path":"a`\n.rs","lines":[{"sign":"!","old":1,"new":1,"text":"a\nb"}],"skipped":9,"text":"x"},{"path":"","lines":[],"text":"y"},7]}"#;
    let odd = Along::decode(&json::parse(odd.as_bytes()).unwrap());
    assert_eq!(odd.remarks.len(), 1);
    let told = odd.spoken(String::new());
    assert!(told.contains("a'") && told.contains("\n a b\n"), "{told}");
    for old in ["{}", "[]", "1"] {
        assert!(Along::decode(&json::parse(old.as_bytes()).unwrap()).is_empty());
    }
    // Two windows had some of the same.
    let mut other = Along::default();
    other.add(remark(PATCH, 8..9, "Son"));
    other.add(remark(PATCH, 8..9, "Başka"));
    assert_eq!(read.join(other).told(), "3 satır notu");
}

/// The Git page with the lines of a file, over a real repository.
struct Page_ {
    a: App,
    w: Window,
    _p: Project,
}
impl Page_ {
    fn new() -> Self {
        let p = Project::new();
        p.write("a.txt", "bir\niki buçuk\nüç\ndört\n");
        let mut a = p.app();
        let own = |msg: &Msg| matches!(msg, Msg::Repo(_));
        let task = a.update(Msg::Page(Page::Git));
        run(&mut a, task, own);
        let task = a.update(Call::Open("a.txt".into()).into());
        run(&mut a, task, own);
        let mut w = Window::new();
        w.texts(&a);
        Self { a, w, _p: p }
    }
    fn act(&mut self, msg: impl Into<Msg>) {
        let task = self.a.update(msg.into());
        for msg in self.w.carry(&self.a, task) {
            self.act(msg)
        }
    }
    fn button(&mut self, down: bool, at: Point) {
        let left = mouse::Button::Left;
        let event = match down {
            true => mouse::Event::ButtonPressed(left),
            false => mouse::Event::ButtonReleased(left),
        };
        let pointer = mouse::Cursor::Available(at);
        for msg in self.w.send(&self.a, &iced::Event::Mouse(event), pointer) {
            self.act(msg)
        }
    }
    /// Presses the number beside a line.
    fn choose(&mut self, code: &str) {
        self.w.choose(&mut self.a, code)
    }
    fn sees(&mut self, words: &str) -> bool {
        self.w
            .texts(&self.a)
            .iter()
            .any(|text| text.contains(words))
    }
    /// Escape reaches the field, and then the window whatever took it.
    fn escape(&mut self) {
        for msg in self.w.key(&self.a, Named::Escape, Default::default()) {
            self.act(msg)
        }
        self.act(Msg::Shortcut(Box::new(Msg::Escape)))
    }
    fn sent(&mut self, words: &str) -> String {
        self.a.tab().draft = Content::with_text(words);
        self.a.current().written().text
    }
}

#[test]
fn a_line_is_noted_and_goes_with_the_message() {
    let mut p = Page_::new();
    p.choose("iki buçuk");
    assert!(p.sees("Satır 2") && p.sees("Vazgeç"));
    assert!(p.a.current().along.is_empty(), "nothing is written yet");
    p.act(typed("Neden buçuk?"));
    // Enter keeps it, and it stands there as a card.
    for msg in p.w.key(&p.a, Named::Enter, Default::default()) {
        p.act(msg)
    }
    assert!(p.a.current().noting.is_none(), "the field had the keyboard");
    assert!(p.sees("Neden buçuk?") && !p.sees("Vazgeç"));
    // Over the box it is one of the things that go along.
    p.act(Act::Go);
    assert_eq!(p.a.page, Page::Chat);
    assert!(p.sees("1 satır notu") && p.a.writes());
    let sent = p.sent("Düzelt.");
    assert!(sent.starts_with("Düzelt.\n\nFarktaki satırlara notlarım:\n\n`a.txt:2`"));
    assert!(sent.contains("+iki buçuk\n```\nNeden buçuk?"), "{sent}");
    // The words that wait for an answer do not take it with them.
    assert!(p.a.current().laden());
    p.w.click(&mut p.a, "1 satır notu");
    assert!(p.sees("a.txt:2") && p.sees("iki buçuk"));
    p.act(Act::Clear);
    assert!(!p.sees("satır notu") || p.sees("1 satır notu silindi."));
    assert_eq!(p.sent("Düzelt."), "Düzelt.");
}

#[test]
fn a_field_that_is_left_takes_nothing_away() {
    let mut p = Page_::new();
    p.choose("iki buçuk");
    // Nothing was written, so nothing stays.
    p.act(Act::Done);
    assert!(p.a.current().along.remarks.is_empty());
    p.choose("iki buçuk");
    p.act(typed("Neden?"));
    // Somebody goes on elsewhere without a word.
    p.act(Act::Go);
    assert_eq!(p.a.current().along.told(), "1 satır notu");
    // The same line has one note, and Escape leaves it as it was.
    p.act(Msg::Page(Page::Git));
    p.choose("iki buçuk");
    p.act(typed(" Emin misin?"));
    assert_eq!(p.a.current().along.remarks[0].text, "Neden? Emin misin?");
    p.escape();
    assert!(p.a.page == Page::Git && p.a.current().noting.is_none());
    assert_eq!(p.a.current().along.remarks[0].text, "Neden?");
    // A new one goes away with Escape, and can be called back.
    p.choose("dört");
    p.act(typed("Fazla."));
    p.escape();
    assert_eq!(p.a.current().along.told(), "1 satır notu");
    assert!(p.a.page == Page::Git && p.a.toast.is_some());
    p.w.click(&mut p.a, "Geri al");
    assert_eq!(p.a.current().along.told(), "2 satır notu");
    // In the window with all of them it closes the field and then the window.
    p.act(Act::List(true));
    p.act(Act::Change(p.a.current().along.remarks[0].key));
    p.escape();
    assert!(p.a.current().noting.is_none() && p.a.current().listing);
    p.escape();
    assert!(!p.a.current().listing && p.a.page == Page::Git);
    // Only then the page, and nothing that was written is lost on the way.
    p.choose("dört");
    p.act(typed(" Çok."));
    p.w.next(&p.a);
    p.act(Msg::Shortcut(Box::new(Msg::Escape)));
    assert_eq!(p.a.current().along.remarks[1].text, "Fazla. Çok.");
    p.escape();
    assert!(p.a.page == Page::Chat && p.a.current().along.told() == "2 satır notu");
}

#[test]
fn a_note_that_comes_back_leaves_the_open_field_alone() {
    let mut p = Page_::new();
    p.choose("iki buçuk");
    p.act(typed("Neden?"));
    p.act(Act::Done);
    p.act(Act::Drop(p.a.current().along.remarks[0].key));
    p.choose("dört");
    p.act(typed("Fazla"));
    p.w.click(&mut p.a, "Geri al");
    p.act(typed(" mı?"));
    let mut words: Vec<_> = p.a.current().along.remarks.iter().collect();
    words.sort_by_key(|remark| remark.line());
    let words: Vec<_> = words.iter().map(|remark| &*remark.text).collect();
    assert_eq!(words, ["Neden?", "Fazla mı?"]);
    p.act(Act::Undo);
    assert_eq!(p.a.current().along.remarks[0].text, "Neden?");
}

#[test]
fn a_line_that_changed_keeps_its_note_over_the_others() {
    let mut p = Page_::new();
    p.choose("iki buçuk");
    p.act(typed("Neden?"));
    p.act(Act::Done);
    p._p.write("a.txt", "bir\niki\nüç\nbeş\n");
    let own = |msg: &Msg| matches!(msg, Msg::Repo(_));
    let task = p.a.update(Call::Look.into());
    run(&mut p.a, task, own);
    assert!(p.sees("beş"), "the page looked again");
    assert!(p.sees("Satır 2, satır değişmiş") && p.sees("Neden?"));
}

#[test]
fn a_message_with_too_much_does_not_go() {
    let mut p = Page_::new();
    p.choose("iki buçuk");
    p.act(typed(&"a".repeat(crate::composer::MOST)));
    p.act(Act::Done);
    p.a.tab().draft = Content::with_text("Düzelt.");
    assert!(!p.a.writes());
    p.act(Act::Go);
    let _ = p.a.update(Msg::Send);
    assert!(p.a.current().docs.is_empty() && p.a.current().error.is_empty());
    assert!(p.sees("Mesaj çok uzun: 97 KB, en fazla 96 KB olabilir. Bir kısmını çıkar."));
    assert!(p.a.current().laden() && !p.a.current().draft.is_empty());
}

#[test]
fn an_order_says_what_it_needs() {
    let mut p = Page_::new();
    p.act(Act::Ask);
    assert!(p.sees("Önce Git sayfasında"));
    // Code that is selected becomes the lines of a note.
    let line = p.w.spot(&p.a, "iki buçuk").unwrap();
    let (from, to) = (
        Point::new(line.x + 4., line.y + 8.),
        Point::new(line.x + 60., line.y + 8.),
    );
    p.button(true, from);
    let moved = iced::Event::Mouse(mouse::Event::CursorMoved { position: to });
    p.w.send(&p.a, &moved, mouse::Cursor::Available(to));
    p.button(false, to);
    p.act(Act::Ask);
    assert!(p.a.current().noting.is_some());
}
