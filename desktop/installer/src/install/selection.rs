//! One component selection drives the UI, disk check, and process filter.
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Both,
    Cli,
    Gui,
    Repair,
    Remove,
}

#[derive(Clone, Copy)]
pub(super) struct Selection {
    pub cli: bool,
    pub gui: bool,
    pub remove: bool,
    legacy_alias: bool,
}

impl Selection {
    pub fn new(mode: Mode, has_cli: bool, has_gui: bool) -> Self {
        Self {
            cli: mode != Mode::Gui && (mode != Mode::Repair || has_cli || !has_gui),
            gui: mode != Mode::Cli && (mode != Mode::Repair || has_gui || !has_cli),
            remove: mode == Mode::Remove,
            legacy_alias: false,
        }
    }

    pub fn with_legacy_alias(mut self, present: bool) -> Self {
        self.legacy_alias = present;
        self
    }

    pub fn cli_names(self) -> &'static [&'static str] {
        if !self.cli {
            &[]
        } else if self.legacy_alias {
            &["huddlemux.exe", "hmux.exe", "ortak.exe"]
        } else {
            &["huddlemux.exe", "hmux.exe"]
        }
    }

    pub fn needed(self, cli: usize, gui: usize) -> u64 {
        if self.remove {
            return 0;
        }
        // Each CLI name is independently staged. Leave room for the shortcut and metadata.
        (self.cli_names().len() * cli) as u64 + u64::from(self.gui) * gui as u64 + 1024 * 1024
    }

    pub fn targets(self, root: &Path) -> Vec<PathBuf> {
        let mut targets = Vec::new();
        if self.cli {
            for name in self.cli_names() {
                targets.push(root.join(format!(r"Huddlemux CLI\bin\{name}")));
            }
            targets.push(root.join(r"Ortak CLI\bin\ortak.exe"));
        }
        if self.gui {
            targets.extend([
                root.join(r"Huddlemux Desktop\huddlemux-desktop.exe"),
                root.join(r"Ortak Desktop\ortak-desktop.exe"),
            ]);
        }
        targets
    }
}

pub(super) fn matches_image(targets: &[PathBuf], image: &Path) -> bool {
    targets
        .iter()
        .any(|target| target.as_os_str().eq_ignore_ascii_case(image.as_os_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_use_their_own_files_and_sizes() {
        let root = Path::new("Programs");
        let margin = 1024 * 1024;
        for (mode, cli_installed, gui_installed, count, bytes) in [
            (Mode::Cli, true, true, 3, margin + 10),
            (Mode::Gui, true, true, 2, margin + 9),
            (Mode::Both, true, true, 5, margin + 19),
            (Mode::Repair, false, true, 2, margin + 9),
            (Mode::Repair, true, false, 3, margin + 10),
            (Mode::Repair, true, true, 5, margin + 19),
            (Mode::Repair, false, false, 5, margin + 19),
            (Mode::Remove, true, true, 5, 0),
        ] {
            let selected = Selection::new(mode, cli_installed, gui_installed);
            assert_eq!(selected.targets(root).len(), count);
            assert_eq!(selected.needed(5, 9), bytes);
        }
    }

    #[test]
    fn compatibility_command_is_only_refreshed_for_upgrades() {
        let root = Path::new("Programs");
        let legacy = root.join(r"Huddlemux CLI\bin\ortak.exe");
        let fresh = Selection::new(Mode::Both, false, false);
        assert_eq!(fresh.cli_names(), ["huddlemux.exe", "hmux.exe"]);
        assert!(!fresh.targets(root).contains(&legacy));
        for mode in [Mode::Both, Mode::Cli, Mode::Repair, Mode::Remove] {
            let upgraded = Selection::new(mode, true, false).with_legacy_alias(true);
            assert!(upgraded.cli_names().contains(&"ortak.exe"));
            assert!(upgraded.targets(root).contains(&legacy));
            let extra = if mode == Mode::Remove { 0 } else { 5 };
            assert_eq!(
                upgraded.needed(5, 9),
                Selection::new(mode, true, false).needed(5, 9) + extra
            );
        }
        let desktop = Selection::new(Mode::Gui, true, true).with_legacy_alias(true);
        assert!(!desktop.targets(root).contains(&legacy));
        assert!(desktop.cli_names().is_empty());
    }

    #[test]
    fn paths_must_match_the_selected_installation() {
        let root = Path::new("Programs");
        let desktop = root.join(r"Huddlemux Desktop\huddlemux-desktop.exe");
        let portable = Path::new("Portable").join(r"Huddlemux Desktop\huddlemux-desktop.exe");
        let cli = root.join(r"Huddlemux CLI\bin\hmux.exe");
        let gui_only = Selection::new(Mode::Gui, true, true).targets(root);
        let cli_only = Selection::new(Mode::Cli, true, true).targets(root);
        assert!(matches_image(&gui_only, &desktop));
        assert!(matches_image(&cli_only, &cli));
        assert!(!matches_image(&gui_only, &portable));
        assert!(!matches_image(&gui_only, &cli));
        assert!(!matches_image(&cli_only, &desktop));
        assert!(!matches_image(
            &gui_only,
            Path::new("huddlemux-desktop.exe")
        ));
    }
}
