//! Two commands of the shell against each other, in the project and without any tokens.
use super::{Path, quote};
use crate::jobs::wait::{self, Cut};
use std::{
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

/// Rounds when nobody has said another number.
pub const ROUNDS: u32 = 3;

#[derive(Clone, Debug, Default)]
struct Side {
    runs: Vec<u64>,
    ok: bool,
    out: String,
}
impl Side {
    fn average(&self) -> u64 {
        self.runs.iter().sum::<u64>() / self.runs.len().max(1) as u64
    }
    /// Both streams are written side by side, so the order of the lines means nothing.
    fn lines(&self) -> Vec<&str> {
        let mut lines: Vec<_> = self.out.lines().map(str::trim_end).collect();
        lines.sort_unstable();
        lines
    }
    fn encode(&self) -> String {
        let (min, max) = (self.runs.iter().min(), self.runs.iter().max());
        format!(
            r#"{{"avg_ms":{},"min_ms":{},"max_ms":{},"ok":{},"out":{}}}"#,
            self.average(),
            min.copied().unwrap_or_default(),
            max.copied().unwrap_or_default(),
            self.ok,
            quote(&self.out.chars().take(1000).collect::<String>())
        )
    }
}

/// They take turns, so that what the first one leaves in a cache helps both.
pub fn run(
    dir: &Path,
    lines: [&str; 2],
    rounds: u32,
    stop: Option<&Receiver<()>>,
) -> Result<String, String> {
    let rounds = rounds.clamp(1, 10);
    if lines.iter().any(|line| line.trim().is_empty()) {
        return Err("İki komutu da yaz (A ve B).".into());
    }
    let start = Instant::now();
    let mut sides = [(); 2].map(|()| Side {
        ok: true,
        ..Default::default()
    });
    for round in 0..rounds {
        for (side, line) in sides.iter_mut().zip(lines) {
            let left = wait::LONGEST.saturating_sub(start.elapsed());
            let end = wait::run(dir, line, stop, left).map_err(told)?;
            side.runs.push(whole(end.took));
            side.ok &= end.status.success();
            if round == 0 {
                side.out = end.text
            }
        }
    }
    let [a, b] = &sides;
    let same = a.lines() == b.lines();
    let (winner, a, b) = (quote(&winner(a, b)), a.encode(), b.encode());
    Ok(format!(
        r#"{{"runs":{rounds},"winner":{winner},"same_output":{same},"a":{a},"b":{b}}}"#
    ))
}
fn whole(took: Duration) -> u64 {
    took.as_millis() as u64
}
fn told(cut: Cut) -> String {
    match cut {
        Cut::Stopped => "Karşılaştırma durduruldu.".into(),
        Cut::Late => "Karşılaştırma 15 dakikada bitmedi ve durduruldu.".into(),
        Cut::Failed(why) => why,
    }
}
fn winner(a: &Side, b: &Side) -> String {
    let (fast, slow) = (a.average(), b.average());
    let ratio = fast.max(slow) as f64 / fast.min(slow).max(1) as f64;
    match (a.ok, b.ok) {
        (true, false) => "A kazandı (B hata verdi)".into(),
        (false, true) => "B kazandı (A hata verdi)".into(),
        (false, false) => "İkisi de hata verdi".into(),
        _ if fast < slow => format!("A daha hızlı ({ratio:.2}×)"),
        _ if slow < fast => format!("B daha hızlı ({ratio:.2}×)"),
        _ => "Eşit hız".into(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn both_run_in_every_round_and_their_whole_output_is_compared() {
        let dir = std::env::temp_dir();
        let long = "printf '%2000s' x";
        let told = run(&dir, [long, &format!("{long}; echo son")], 3, None).unwrap();
        let v = crate::json::parse(told.as_bytes()).unwrap();
        assert_eq!(v["runs"].number::<u32>(), Some(3));
        assert!(!v["same_output"].yes() && v["a"]["ok"].yes());
        let told = run(&dir, ["sleep 0.3; echo a", "echo a; exit 3"], 1, None).unwrap();
        let v = crate::json::parse(told.as_bytes()).unwrap();
        assert!(v["same_output"].yes() && !v["b"]["ok"].yes());
        assert!(v["a"]["avg_ms"].number::<u64>().unwrap() >= 300);
        assert_eq!(v["winner"].text(), "A kazandı (B hata verdi)");
        assert!(run(&dir, ["", "echo a"], 1, None).is_err());
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        drop(tx);
        assert!(run(&dir, ["sleep 30", "sleep 30"], 1, Some(&rx)).is_err());
    }
}
