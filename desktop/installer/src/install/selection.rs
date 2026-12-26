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
}

impl Selection {
    pub fn new(mode: Mode, has_cli: bool, has_gui: bool) -> Self {
        Self {
            cli: mode != Mode::Gui && (mode != Mode::Repair || has_cli || !has_gui),
            gui: mode != Mode::Cli && (mode != Mode::Repair || has_gui || !has_cli),
            remove: mode == Mode::Remove,
        }
    }

    pub fn needed(self, cli: usize, gui: usize) -> u64 {
        if self.remove {
            return 0;
        }
        // Three independently staged CLI executables plus room for the shortcut and metadata.
        u64::from(self.cli) * 3 * cli as u64 + u64::from(self.gui) * gui as u64 + 1024 * 1024
    }

    pub fn targets(self, root: &Path) -> Vec<PathBuf> {
        let mut targets = Vec::new();
        if self.cli {
            targets.extend([
                root.join(r"Huddlemux CLI\bin\huddlemux.exe"),
                root.join(r"Huddlemux CLI\bin\hmux.exe"),
                root.join(r"Huddlemux CLI\bin\ortak.exe"),
                root.join(r"Ortak CLI\bin\ortak.exe"),
            ]);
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
            (Mode::Cli, true, true, 4, margin + 15),
            (Mode::Gui, true, true, 2, margin + 9),
            (Mode::Both, true, true, 6, margin + 24),
            (Mode::Repair, false, true, 2, margin + 9),
            (Mode::Repair, true, false, 4, margin + 15),
            (Mode::Repair, true, true, 6, margin + 24),
            (Mode::Repair, false, false, 6, margin + 24),
            (Mode::Remove, true, true, 6, 0),
        ] {
            let selected = Selection::new(mode, cli_installed, gui_installed);
            assert_eq!(selected.targets(root).len(), count);
            assert_eq!(selected.needed(5, 9), bytes);
        }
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
