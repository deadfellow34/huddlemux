//! Drawings in the window: when they come, and what stays code.
use super::*;
use crate::{
    app::{App, Doc, Msg},
    prose,
    testing::Window,
    theme::Ink,
};

const DIAGRAM: &str = "graph TD\n  Tests[Akış] --> Kapanış";

fn app(answer: &str) -> App {
    let mut a = App::new().0;
    a.prefs = Default::default();
    let t = a.tab();
    t.chat.cwd = "/proje".into();
    t.turn = 1;
    t.add_doc(Doc::new(true, "Çiz".into()));
    t.add_doc(Doc::new(false, answer.into()));
    a
}
/// What the window shows once everything that it asked for is made.
fn seen(a: &App, w: &mut Window) -> Vec<String> {
    w.texts(a);
    store::finish();
    w.texts(a)
}
fn has(seen: &[String], words: &str) -> bool {
    seen.iter().any(|text| text.contains(words))
}
/// The texts that are drawn of an answer that came in these pieces.
fn drawn(parts: &[&str]) -> Vec<String> {
    let mut doc = Doc::new(false, String::new());
    for part in parts {
        doc.append(part);
        for piece in &doc.pieces {
            piece.items(&doc.raw);
        }
    }
    let pieces = doc.pieces.iter();
    let spots = pieces.flat_map(|p| prose::read(p.items(&doc.raw), Ink::new(true)));
    spots.map(|spot| spot.text().to_owned()).collect()
}

#[test]
fn a_diagram_takes_the_place_of_its_code_when_the_block_is_closed() {
    let mut a = app("");
    let mut w = Window::new();
    let text = format!("Şema:\n\n```mermaid\n{DIAGRAM}\n```\nSon.");
    let closed = text.find("\n```\nSon").unwrap() + 4;
    for (at, c) in text.char_indices() {
        a.tab().docs[1].append(&text[at..at + c.len_utf8()]);
        let seen = seen(&a, &mut w);
        let whole = at + c.len_utf8() >= closed;
        assert_eq!(has(&seen, "Çizim"), whole, "{:?} {seen:?}", &text[..at]);
    }
    // The reader can still see the code, and copies it in both.
    let key = store::key(Kind::Diagram, DIAGRAM);
    let block = |a: &App| {
        let doc = &a.current().docs[1];
        let (language, code) = doc.code(0).unwrap();
        let place = card::Place {
            c: a.ink(),
            size: 16.,
            width: 700.,
            title: String::new(),
            copy: Msg::Release,
            copied: false,
        };
        let block = card::Block::new(language, code, doc, 0).unwrap();
        block.drawn(&place).is_some()
    };
    assert!(block(&a));
    let _ = a.update(Act::Switch(key, true).into());
    assert!(!block(&a) && has(&seen(&a, &mut w), "Çizim"));
    let _ = a.update(Act::Switch(key, false).into());
    assert!(block(&a));
    assert_eq!(a.current().docs[1].code(0).unwrap().1.trim_end(), DIAGRAM);
    assert!(a.current().docs[1].raw.contains(DIAGRAM));
}
#[test]
fn a_drawing_stays_while_a_second_one_with_the_same_end_comes() {
    let mut a = app(
        "```mermaid\ngraph TD\nsubgraph Ilk\nBir\nend\n```\n\n```mermaid\ngraph TD\nsubgraph Son\nIki\nend",
    );
    let mut w = Window::new();
    let count = |seen: &[String]| seen.iter().filter(|text| *text == "Çizim").count();
    let now = seen(&a, &mut w);
    assert_eq!(count(&now), 1, "{now:?}");
    a.tab().docs[1].append("\n```\n");
    assert_eq!(count(&seen(&a, &mut w)), 2);
}
#[test]
fn what_is_not_drawn_is_code_with_a_quiet_line() {
    let mut w = Window::new();
    for (code, words) in [
        ("mindmap\n  kök", "Bu tür şema burada çizilemiyor."),
        ("graph TD\nA[açık --> B", "Şema çizilemedi, kodu görünüyor."),
    ] {
        let a = app(&format!("```mermaid\n{code}\n```\n"));
        let seen = seen(&a, &mut w);
        assert!(has(&seen, words) && !has(&seen, "Çizim"), "{seen:?}");
    }
    let a = app("$$\\unbekannt{x}$$");
    let all = seen(&a, &mut w);
    assert!(
        has(&all, "Formül çizilemedi") && has(&all, "LaTeX"),
        "{all:?}"
    );
    // Other code has no such line, and nothing is asked for it.
    let a = app("```rust\nfn a() {}\n```\n");
    assert!(!has(&seen(&a, &mut w), "çizilemedi"));
}
#[test]
fn a_formula_of_its_own_stands_there_without_a_card() {
    let mut w = Window::new();
    let a = app("Alan:\n\n$$\\frac{a}{b}$$\n\n$5 ve $10, `$HOME`");
    let seen = seen(&a, &mut w);
    assert!(
        !has(&seen, "LaTeX") && !has(&seen, "çizilemedi"),
        "{seen:?}"
    );
    assert!(store::source(store::key(Kind::Formula, "\\frac{a}{b}")).is_some());
}
#[test]
fn an_answer_with_formulas_is_the_same_however_it_comes_in() {
    let text = "Enerji $E = mc^2$ ve \\(a_i\\).\n\n$$\nx = \\frac{1}{2}\n$$\n\n- madde $x^2$\n  \\[\n  y = 3\n  \\]\n\n\
                Fiyat $5 ve $10.\n\n```sh\necho $HOME $PATH\n```\n\nSon $n$ söz.\n\n> $$\n> z^2\n> $$\n\nBitti.";
    let all = drawn(&[text]);
    for size in [1, 2, 3, 7, 40] {
        let letters: Vec<char> = text.chars().collect();
        let parts: Vec<String> = letters.chunks(size).map(|c| c.iter().collect()).collect();
        let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
        assert_eq!(drawn(&parts), all, "{size}");
    }
}
#[test]
fn one_can_be_opened_large_and_made_larger() {
    let mut a = app(&format!("```mermaid\n{DIAGRAM} --> Büyük\n```\n"));
    let mut w = Window::new();
    seen(&a, &mut w);
    let key = store::key(Kind::Diagram, &format!("{DIAGRAM} --> Büyük"));
    let _ = a.update(Act::Open(key).into());
    let large = seen(&a, &mut w);
    assert!(has(&large, "Şema") && has(&large, "%"), "{large:?}");
    let _ = a.update(Act::Zoom(Some(2.)).into());
    assert!(has(&seen(&a, &mut w), "%200"));
    let _ = a.update(Act::Zoom(Some(1e9)).into());
    assert!(has(&seen(&a, &mut w), "%600"));
    let _ = a.update(Msg::Escape);
    assert!(a.extra.card.is_none());
}
