//! What the user learns when the picture was lost and came back (vendor/iced_renderer): a line
//! in the record beside desktop.log, and one in Ayarlar > Hakkında.
// The build for pictures has no record of crashes, so nothing listens there.
#![cfg_attr(feature = "visual-test", allow(dead_code))]
use iced_renderer::recover::{Event, Why};
use std::{
    sync::atomic::{AtomicU32, Ordering},
    thread,
};

/// Whose lines these are in the record.
pub(crate) const CARD: &str = "ekran kartı";
/// How often the picture came back since the start.
static REPAIRS: AtomicU32 = AtomicU32::new(0);

fn seconds(took: std::time::Duration) -> String {
    format!("{:.1}", took.as_secs_f64()).replace('.', ",")
}
/// One line for the record. The words of the driver are not the user's, so they can stand there.
fn words(event: &Event) -> String {
    match event {
        Event::Broke(Why::Lost) => "görüntü koptu: sürücü sıfırlandı ya da kart gitti".into(),
        Event::Broke(Why::Full) => "görüntü koptu: kartın belleği doldu".into(),
        Event::Broke(Why::Silent) => "görüntü koptu: saniyelerce yeni kare alınamadı".into(),
        Event::Broke(Why::Panic) => "görüntü koptu: karta çizerken hata oldu".into(),
        Event::Failed(why) => {
            let why: String = why.split_whitespace().collect::<Vec<_>>().join(" ");
            format!(
                "yeniden kurulamadı: {}",
                why.chars().take(200).collect::<String>()
            )
        }
        Event::Repaired { took, tries, card } => {
            format!(
                "görüntü geri geldi: {} sn, {tries}. deneme, {card}",
                seconds(*took)
            )
        }
    }
}
fn hears(event: &Event) {
    if matches!(event, Event::Repaired { .. }) {
        REPAIRS.fetch_add(1, Ordering::Relaxed);
    }
    // The window is drawn on this thread, and a disk can be slow.
    let words = words(event);
    #[cfg(not(feature = "visual-test"))]
    let writes = move || crate::crash::record(CARD, &words);
    // A run for pictures keeps no record of faults.
    #[cfg(feature = "visual-test")]
    let writes = move || eprintln!("{CARD}: {words}");
    let _ = thread::Builder::new().name("record".into()).spawn(writes);
}
/// From now on each loss of the picture leaves a line.
pub(crate) fn watch() {
    iced_renderer::recover::listen(hears)
}
/// What Hakkında says of it, when there is something to say.
pub(super) fn note() -> Option<String> {
    told(REPAIRS.load(Ordering::Relaxed))
}
fn told(times: u32) -> Option<String> {
    (times > 0).then(|| {
        format!("Ekran kartıyla bağlantı bu açılışta {times} kez koptu, görüntü yeniden kuruldu.")
    })
}

#[cfg(test)]
mod tests;
