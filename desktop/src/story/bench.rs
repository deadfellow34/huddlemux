//! Synthetic, offline workloads. Run an individual case in a fresh test
//! process to measure peak resident memory without other tests' allocations.
use crate::app::Doc;
use std::{hint::black_box, time::Instant};

fn history(all: bool) {
    let body = concat!(
        "## Durum\n\n",
        "Bu adımda **yerel** geçmişi [incele](https://example.org) ve `kota` değerini kaydet.\n\n",
        "- Birinci seçenek\n- İkinci seçenek\n\n",
        "```rust\nlet limit = 10;\n```\n\n",
        "Ardından `src/app.rs` dosyasını kontrol et.\n\n"
    )
    .repeat(6);
    let start = Instant::now();
    let docs: Vec<_> = (0..1000)
        .map(|i| Doc::new(i % 2 == 0, format!("{i}\n\n{body}")))
        .collect();
    let loaded = start.elapsed();
    // User bubbles display the original text. Read Markdown from the last
    // ten replies or, in the full replay, every reply.
    let count = if all { 500 } else { 10 };
    for doc in docs.iter().rev().filter(|d| !d.user).take(count) {
        let (language, code) = doc.code(0).expect("fenced code");
        assert_eq!(language, Some("rust"));
        assert_eq!(code.trim(), "let limit = 10;");
    }
    println!(
        "docs={} visible={} load_us={} ready_us={}",
        docs.len(),
        count,
        loaded.as_micros(),
        start.elapsed().as_micros()
    );
    black_box(&docs);
}

#[test]
#[ignore = "offline history benchmark"]
fn open_history() {
    history(false)
}

#[test]
#[ignore = "offline replay benchmark"]
fn replay_history() {
    history(true)
}

#[test]
#[ignore = "offline streaming benchmark"]
fn streamed_paths() {
    let mut doc = Doc::new(false, String::new());
    let chunk = "İnceleniyor C:\\work\\.cache\\history.md\n\n";
    let start = Instant::now();
    for _ in 0..1200 {
        doc.append(chunk);
        black_box(doc.code(0));
    }
    println!("chunks=1200 stream_us={}", start.elapsed().as_micros());
    assert_eq!(doc.raw, chunk.repeat(1200));
}

/// Rebuilding the visible Markdown widgets, excluding layout and rendering.
/// Run in isolation with --ignored --nocapture --test-threads=1.
#[test]
#[ignore = "offline Markdown view benchmark"]
fn rebuild_markdown() {
    use crate::{
        find::words::{Sought, Words},
        prose::{Page, Place},
        theme::Ink,
    };
    let plain = "Ayarlar altında **kullanım**, *kota* ve **açık sohbetler** gösteriliyor. Denetimler geçince bilgileri güncelle.\n\n".repeat(120);
    let mixed =
        "Metin içinde `a.py`, /tmp/örnek.rs ve [yardım](https://example.org) bulunuyor.\n\n"
            .repeat(80);
    let code = format!(
        "```rust\n{}```\n",
        "let limit = values.get(index).unwrap_or(&0);\n".repeat(120)
    );
    let c = Ink::new(true);
    for (name, source, needle) in [
        ("plain", &plain, None),
        ("links", &mixed, None),
        ("code", &code, None),
        ("search", &code, Some("e")),
    ] {
        let doc = Doc::new(false, source.clone());
        let words = needle.map(Words::new);
        let items = doc.pieces[0].items(&doc.raw);
        let build = || {
            let sought = words.as_ref().map(|w| Sought::new(w, Some(1)));
            let page = Page::new(c, 16., 900., Place::Chat(0), &doc).seek(sought);
            black_box(page.view(black_box(items)));
        };
        build();
        let start = Instant::now();
        for _ in 0..80 {
            build();
        }
        println!(
            "markdown={name} builds=80 elapsed_us={}",
            start.elapsed().as_micros()
        );
    }
}
#[test]
#[ignore = "synthetic history replay"]
fn scroll_history() {
    let mut app = crate::app::App::new().0;
    let t = app.tab();
    let body = concat!(
        "## Durum\n\n",
        "Bu adımda **yerel** geçmişi [incele](https://example.org) ve `kota` değerini kaydet.\n\n",
        "- Birinci seçenek\n- İkinci seçenek\n\n",
        "```rust\nlet limit = 10;\n```\n\n",
        "Ardından `src/app.rs` dosyasını kontrol et.\n\n"
    )
    .repeat(6);
    let start = Instant::now();
    let docs: Vec<_> = (0..1000)
        .map(|i| Doc::new(i % 2 == 0, format!("{i}\n\n{body}")))
        .collect();
    let loaded = start.elapsed();
    t.docs = docs;
    for first in (0..1000).step_by(10).rev() {
        t.keep_markdown(first, first + 10);
        for doc in t.docs[first..first + 10].iter().rev().filter(|d| !d.user) {
            let (language, code) = doc.code(0).expect("fenced code");
            assert_eq!(language, Some("rust"));
            assert_eq!(code.trim(), "let limit = 10;");
        }
    }
    let hot = t
        .docs
        .iter()
        .filter(|d| d.pieces[0].content.get().is_some())
        .count();
    println!(
        "docs=1000 visible=500 load_us={} ready_us={} retained={}",
        loaded.as_micros(),
        start.elapsed().as_micros(),
        hot
    );
    black_box(t);
}
