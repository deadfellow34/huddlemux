//! What the command line asks for. The forms are used by scripts, so none of them changes.
use crate::install::Mode;

#[derive(Debug, PartialEq, Eq)]
pub enum Order {
    /// The window. `renews`: Huddlemux itself has started this for an update.
    Window {
        renews: bool,
    },
    /// Without a window.
    Quiet {
        mode: Mode,
        /// Folders get “Huddlemux’ta aç” in their menu.
        folders: bool,
        /// An open Huddlemux is asked to close.
        close: bool,
    },
    Unknown,
}

pub fn read(words: &[&str]) -> Order {
    let (first, rest) = match words {
        [] => return Order::Window { renews: false },
        // The window of a running Huddlemux says it: `desktop/src/preferences/about/setup.rs`.
        ["--update"] => return Order::Window { renews: true },
        [first, rest @ ..] => (*first, rest),
    };
    let mode = match first {
        "--both" => Mode::Both,
        "--cli" => Mode::Cli,
        "--desktop" => Mode::Gui,
        "--repair" => Mode::Repair,
        "--uninstall" => Mode::Remove,
        _ => return Order::Unknown,
    };
    let (folders, close) = match rest {
        ["--quiet"] => (true, false),
        ["--quiet", "--no-menu"] => (false, false),
        ["--quiet", "--close-running"] => (true, true),
        ["--quiet", "--no-menu", "--close-running"]
        | ["--quiet", "--close-running", "--no-menu"] => (false, true),
        _ => return Order::Unknown,
    };
    Order::Quiet {
        mode,
        folders,
        close,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_that_scripts_use_is_understood() {
        for (word, mode) in [
            ("--both", Mode::Both),
            ("--cli", Mode::Cli),
            ("--desktop", Mode::Gui),
            ("--repair", Mode::Repair),
            ("--uninstall", Mode::Remove),
        ] {
            for (rest, folders, close) in [
                (&["--quiet"][..], true, false),
                (&["--quiet", "--no-menu"], false, false),
                (&["--quiet", "--close-running"], true, true),
                (&["--quiet", "--no-menu", "--close-running"], false, true),
                (&["--quiet", "--close-running", "--no-menu"], false, true),
            ] {
                let quiet = Order::Quiet {
                    mode,
                    folders,
                    close,
                };
                assert_eq!(read(&[&[word], rest].concat()), quiet);
            }
            assert_eq!(read(&[word]), Order::Unknown);
            assert_eq!(read(&[word, "--no-menu", "--quiet"]), Order::Unknown);
        }
    }

    #[test]
    fn the_window_opens_without_a_word_or_for_an_update() {
        assert_eq!(read(&[]), Order::Window { renews: false });
        assert_eq!(read(&["--update"]), Order::Window { renews: true });
        for wrong in [&["--update", "--quiet"][..], &["--quiet"], &["--help"]] {
            assert_eq!(read(wrong), Order::Unknown);
        }
    }
}
