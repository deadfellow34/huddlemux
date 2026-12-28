//! How long a turn may be silent before Ortak gives up on it. The clock measures silence,
//! never the length of the work, and a step that still runs explains a long silence.
use crate::progress::Progress;
use std::time::Duration;

const QUIET: Duration = Duration::from_secs(30 * 60);
/// A build or a test may say nothing for hours. The user can stop it at any time.
const WORKING: Duration = Duration::from_secs(6 * 60 * 60);
pub(crate) const SILENT: &str = "Asistandan uzun süre hiç ses çıkmadı, Huddlemux beklemeyi bıraktı. Tekrar göndermeden önce yapılanları denetle.";

/// `waits` when the assistant has gone quiet for a command that it left running.
pub(crate) fn limit(progress: &Progress, waits: bool) -> Duration {
    #[cfg(test)]
    let (quiet, working) = SHORT.get().unwrap_or((QUIET, WORKING));
    #[cfg(not(test))]
    let (quiet, working) = (QUIET, WORKING);
    if progress.active.is_empty() && !progress.agents.running() && !waits {
        quiet
    } else {
        working
    }
}

#[cfg(test)]
thread_local! {
    /// Shorter limits for the turns of one test.
    pub(crate) static SHORT: std::cell::Cell<Option<(Duration, Duration)>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_running_step_explains_a_long_silence() {
        let mut p = Progress::new(Default::default());
        assert_eq!(limit(&p, false), QUIET);
        assert_eq!(limit(&p, true), WORKING);
        p.start("a", "Bash");
        assert_eq!(limit(&p, false), WORKING);
        p.done("a", false, None, None);
        assert_eq!(limit(&p, false), QUIET);
    }
}
