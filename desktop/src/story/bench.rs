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
