//! Which windows of an open Huddlemux are asked to close. A cross that is pressed a second time
//! means "stop what runs", so no window gets it twice while somebody may be reading a question.
use std::collections::HashMap;

/// How the program names the windows that people see. Everything else belongs to Windows or to
/// the program itself: closing its hidden windows stops it from hearing anything.
const SEEN: &str = "Window Class";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Window {
    pub id: isize,
    pub class: String,
    /// It is no window of the task bar.
    pub tool: bool,
    pub visible: bool,
}

/// The windows that were asked, and whether each was hidden then.
#[derive(Default)]
pub(super) struct Asked(HashMap<isize, bool>);

impl Asked {
    /// The windows that get a cross now. One that went beside the clock instead of closing
    /// gets it once more there: then it is meant.
    pub fn due(&mut self, windows: &[Window]) -> Vec<isize> {
        let ours = |w: &&Window| !w.tool && w.class == SEEN;
        let due = windows.iter().filter(ours).filter(|w| {
            let before = self.0.get(&w.id);
            before.is_none_or(|hidden| !hidden && !w.visible)
        });
        let due: Vec<_> = due.map(|w| (w.id, !w.visible)).collect();
        self.0.extend(due.iter().copied());
        due.into_iter().map(|(id, _)| id).collect()
    }
    /// Somebody may have to answer first.
    pub fn waits(&self, windows: &[Window]) -> bool {
        let asked = |w: &Window| self.0.contains_key(&w.id) && w.visible;
        windows.iter().any(asked)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: isize, visible: bool) -> Window {
        Window {
            id,
            class: SEEN.into(),
            tool: false,
            visible,
        }
    }

    #[test]
    fn only_windows_that_people_see_are_closed() {
        let own = |class: &str, tool| Window {
            class: class.into(),
            tool,
            ..window(9, true)
        };
        let all = [
            own("Winit Thread Event Target", true),
            own("HuddlemuxShell", true),
            own("IME", false),
            window(1, true),
        ];
        assert_eq!(Asked::default().due(&all), [1]);
    }

    #[test]
    fn a_question_is_never_answered_and_a_window_beside_the_clock_is_asked_again() {
        // It asks whether to stop what runs. The cross would mean yes now.
        let mut asked = Asked::default();
        assert_eq!(asked.due(&[window(1, true)]), [1]);
        assert!(asked.due(&[window(1, true)]).is_empty());
        assert!(asked.waits(&[window(1, true)]));
        // The first cross has only put it away. The next one leads to that question.
        assert_eq!(asked.due(&[window(1, false)]), [1]);
        assert!(asked.due(&[window(1, true)]).is_empty());
        assert!(asked.due(&[window(1, false)]).is_empty());
        // It was away from the start.
        let mut asked = Asked::default();
        assert_eq!(asked.due(&[window(1, false)]), [1]);
        assert!(asked.due(&[window(1, true)]).is_empty());
    }
}
