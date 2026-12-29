//! What the worker tells the window while it works: the steps, the log and the end of it.
use super::Mode;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageStatus {
    Pending,
    Active,
    Done,
    Skipped,
    Failed,
}

#[derive(Clone, Debug)]
pub struct Stage {
    pub title: &'static str,
    pub status: StageStatus,
    pub elapsed_ms: Option<u128>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Ok,
    Warn,
    Err,
}

#[derive(Clone, Debug)]
pub struct LogEntry {
    pub elapsed: String,
    pub level: LogLevel,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct InstallSummary {
    pub headline: &'static str,
    pub elapsed: Duration,
    pub can_launch: bool,
}

/// What an attempt that failed leaves behind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Left {
    /// Everything is as before.
    #[default]
    Whole,
    /// The files are as before. PATH or the folder menu may have changed in part.
    Entries,
    /// Not every file could be put back.
    Files,
}
impl Left {
    pub(super) fn of(entries: bool, files: usize) -> Self {
        match (entries, files) {
            (_, 1..) => Self::Files,
            (true, 0) => Self::Entries,
            (false, 0) => Self::Whole,
        }
    }
}

/// Why it stopped. `text` holds everything, as the log has it.
#[derive(Clone, Debug)]
pub struct Failure {
    pub code: i32,
    pub phase: &'static str,
    pub left: Left,
    pub text: String,
}

/// The program that is closed may be waiting for an answer. The window says so as well.
pub const QUESTION: &str = "Huddlemux bir şey soruyor olabilir, penceresine bak.";

pub struct ProgressState {
    pub percent: f32,
    /// The present step as one sentence.
    pub current_label: String,
    pub stages: Vec<Stage>,
    pub logs: Vec<LogEntry>,
    pub finished: Option<Result<InstallSummary, Failure>>,
}

impl ProgressState {
    pub fn new(mode: Mode) -> Self {
        let remove = mode == Mode::Remove;
        let titles = [
            "Boş yer ve yazma izni",
            "Açık pencereler",
            "Dosyaları hazırlama",
            if remove {
                "Dosyaları kaldırma"
            } else {
                "Dosyaları yerleştirme"
            },
            "Terminal komutunu deneme",
            "Kısayollar ve terminal yolu",
            "Eski dosyaları temizleme",
        ];
        let stages = titles.map(|title| Stage {
            title,
            status: StageStatus::Pending,
            elapsed_ms: None,
        });
        Self {
            percent: 0.02,
            current_label: "Hazırlanıyor".into(),
            stages: stages.into(),
            logs: Vec::new(),
            finished: None,
        }
    }

    pub fn full_log_text(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "Huddlemux Kurulum Günlüğü (v{})\r\n",
            env!("CARGO_PKG_VERSION")
        ));
        for entry in &self.logs {
            let tag = match entry.level {
                LogLevel::Info => "INFO",
                LogLevel::Ok => " OK ",
                LogLevel::Warn => "WARN",
                LogLevel::Err => "ERR ",
            };
            out.push_str(&format!("[{}] [{}] {}\r\n", entry.elapsed, tag, entry.text));
        }
        out
    }
}

pub(super) struct Reporter {
    shared: Option<Arc<Mutex<ProgressState>>>,
    started: Instant,
    stage_started: Instant,
    pub left: Left,
}

impl Reporter {
    pub fn new(shared: Option<Arc<Mutex<ProgressState>>>) -> Self {
        let now = Instant::now();
        Self {
            shared,
            started: now,
            stage_started: now,
            left: Left::Whole,
        }
    }

    pub fn log(&self, level: LogLevel, msg: impl Into<String>) {
        let Some(shared) = &self.shared else { return };
        let ms = self.started.elapsed().as_millis();
        let elapsed = format!("{:02}.{:03}s", ms / 1000, ms % 1000);
        if let Ok(mut st) = shared.lock() {
            st.logs.push(LogEntry {
                elapsed,
                level,
                text: msg.into(),
            });
        }
    }

    pub fn start_stage(&mut self, idx: usize, pct: f32, label: &str) {
        self.stage_started = Instant::now();
        let Some(shared) = &self.shared else { return };
        if let Ok(mut st) = shared.lock() {
            st.percent = pct;
            if let Some(stage) = st.stages.get_mut(idx) {
                stage.status = StageStatus::Active;
                st.current_label = label.into();
            }
        }
    }

    pub fn bump(&self, pct: f32, label: &str) {
        let Some(shared) = &self.shared else { return };
        if let Ok(mut st) = shared.lock() {
            st.percent = st.percent.max(pct);
            st.current_label = label.into();
        }
    }

    pub fn finish_stage(&self, idx: usize, status: StageStatus, pct: f32) {
        let elapsed_ms = self.stage_started.elapsed().as_millis();
        let Some(shared) = &self.shared else { return };
        if let Ok(mut st) = shared.lock() {
            st.percent = st.percent.max(pct);
            if let Some(stage) = st.stages.get_mut(idx) {
                stage.status = status;
                stage.elapsed_ms = Some(elapsed_ms);
            }
        }
    }

    pub fn fail_active(&self) {
        let elapsed_ms = self.stage_started.elapsed().as_millis();
        let Some(shared) = &self.shared else { return };
        if let Ok(mut st) = shared.lock() {
            for stage in &mut st.stages {
                if stage.status == StageStatus::Active {
                    stage.status = StageStatus::Failed;
                    stage.elapsed_ms = Some(elapsed_ms);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_that_are_lost_count_more_than_entries() {
        assert_eq!(Left::of(false, 0), Left::Whole);
        assert_eq!(Left::of(true, 0), Left::Entries);
        assert_eq!(Left::of(true, 1), Left::Files);
        assert_eq!(Left::of(false, 2), Left::Files);
    }
}
