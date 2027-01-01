//! What is installed here and what a mode would make of it. Nothing in here asks Windows.
use super::{
    Mode, cli_bytes, gui_bytes,
    selection::{self, Selection},
};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct EnvInfo {
    pub root: String,
    pub free_bytes: Option<u64>,
    pub has_gui: bool,
    pub has_cli: bool,
    pub has_legacy: bool,
    pub has_legacy_alias: bool,
    pub cli_version: Option<String>,
    pub gui_version: Option<String>,
    pub running_procs: Vec<PathBuf>,
}

impl EnvInfo {
    pub(super) fn selected(&self, mode: Mode) -> Selection {
        Selection::new(mode, self.has_cli, self.has_gui).with_legacy_alias(self.has_legacy_alias)
    }
    pub fn includes_gui(&self, mode: Mode) -> bool {
        self.selected(mode).gui && mode != Mode::Remove
    }
    pub fn needed(&self, mode: Mode) -> u64 {
        self.selected(mode).needed(cli_bytes(), gui_bytes())
    }
    pub fn running_for(&self, mode: Mode) -> Vec<String> {
        let targets = self.selected(mode).targets(Path::new(&self.root));
        self.running_procs
            .iter()
            .filter(|image| selection::matches_image(&targets, image))
            .filter_map(|image| image.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    }
}

pub fn format_mb(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub const TARGET: &str = env!("CARGO_PKG_VERSION");

/// What a mode comes to on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Install,
    Update,
    /// This very version is here already.
    Again,
    Repair,
    Downgrade,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    Desktop,
    Terminal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found<'a> {
    Nothing,
    Version(&'a str),
    /// The parts have different versions, or one that cannot be read.
    Unclear,
}

impl EnvInfo {
    /// What the mode works on: whether each part is chosen, whether it is here, its version.
    fn parts(&self, mode: Mode) -> [Part<'_>; 2] {
        let selected = self.selected(mode);
        [
            Part {
                chosen: selected.gui,
                here: self.has_gui,
                version: self.gui_version.as_deref(),
            },
            Part {
                chosen: selected.cli,
                here: self.has_cli,
                version: self.cli_version.as_deref(),
            },
        ]
    }

    /// The version that a mode replaces, as far as one answer is true for all of its parts.
    pub fn found(&self, mode: Mode) -> Found<'_> {
        let parts = self.parts(mode);
        let mut here = parts.iter().filter(|part| part.chosen && part.here);
        let Some(first) = here.next() else {
            return Found::Nothing;
        };
        match first.version {
            Some(version) if here.all(|part| part.version == first.version) => {
                Found::Version(version)
            }
            _ => Found::Unclear,
        }
    }
    /// A decision covers just the components and versions the window showed.
    pub fn same_install(&self, now: &Self, mode: Mode) -> bool {
        self.parts(mode)
            .into_iter()
            .zip(now.parts(mode))
            .all(|(old, new)| {
                old.chosen == new.chosen
                    && (!old.chosen || (old.here, old.version) == (new.here, new.version))
            })
    }
    /// Something newer than this package that the mode would replace.
    pub fn newer(&self, mode: Mode) -> Option<&str> {
        let parts = self.parts(mode);
        parts
            .iter()
            .filter(|part| part.newer())
            .find_map(|part| part.version)
    }

    /// What an update that Huddlemux itself has started renews: all that is installed. None
    /// when there is nothing, or something newer: then the user looks at the page and decides.
    pub fn renewal(&self) -> Option<Mode> {
        let mode = match (self.has_gui, self.has_cli) {
            (true, true) => Mode::Both,
            (true, false) => Mode::Gui,
            _ => return None,
        };
        (self.action(mode) != Deed::Downgrade).then_some(mode)
    }
    pub fn action(&self, mode: Mode) -> Deed {
        let parts = self.parts(mode);
        if mode == Mode::Remove {
            Deed::Remove
        } else if parts.iter().any(Part::newer) {
            Deed::Downgrade
        } else if mode == Mode::Repair && (self.has_gui || self.has_cli) {
            Deed::Repair
        } else if parts.iter().any(|part| part.old()) {
            Deed::Update
        } else if parts.iter().all(|part| !part.chosen || part.here) {
            Deed::Again
        } else {
            Deed::Install
        }
    }
    /// The part that the mode adds beside the one that is here.
    pub fn added(&self, mode: Mode) -> Option<Piece> {
        let [gui, cli] = self.parts(mode).map(|part| (part.chosen, part.here));
        match (gui, cli) {
            ((true, false), (true, true)) => Some(Piece::Desktop),
            ((true, true), (true, false)) => Some(Piece::Terminal),
            _ => None,
        }
    }
}

struct Part<'a> {
    chosen: bool,
    here: bool,
    version: Option<&'a str>,
}

impl Part<'_> {
    /// Here, and not in this version as far as anybody can tell.
    fn old(&self) -> bool {
        self.chosen && self.here && self.version != Some(TARGET)
    }
    fn newer(&self) -> bool {
        let version = self.version.filter(|_| self.chosen && self.here);
        version
            .and_then(|v| semver::Version::parse(v).ok())
            .is_some_and(|v| v > semver::Version::parse(TARGET).unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_newer_installation_requires_a_new_decision() {
        let seen = EnvInfo {
            has_cli: true,
            cli_version: Some("0.1.0".into()),
            ..Default::default()
        };
        let mut now = seen.clone();
        now.cli_version = Some("999.0.0".into());
        assert!(!seen.same_install(&now, Mode::Both));
        assert!(!seen.same_install(&now, Mode::Repair));
        assert!(seen.same_install(&now, Mode::Gui));
        assert_eq!(now.action(Mode::Both), Deed::Downgrade);
        assert!(now.same_install(&now, Mode::Both));
        now.has_gui = true;
        assert!(!seen.same_install(&now, Mode::Gui));
    }

    #[test]
    fn desktop_alone_drives_what_is_found_and_the_downgrade() {
        let env = EnvInfo {
            has_gui: true,
            gui_version: Some("999.0.0".into()),
            ..Default::default()
        };
        assert_eq!(env.action(Mode::Both), Deed::Downgrade);
        assert_eq!(env.newer(Mode::Gui), Some("999.0.0"));
        assert_eq!(env.found(Mode::Gui), Found::Version("999.0.0"));
        assert_eq!(env.newer(Mode::Cli), None);
        assert_eq!(env.found(Mode::Cli), Found::Nothing);
        assert_eq!(env.action(Mode::Cli), Deed::Install);
    }

    #[test]
    fn a_version_is_named_only_when_it_holds_for_every_part() {
        let mut env = EnvInfo {
            has_gui: true,
            has_cli: true,
            gui_version: Some("0.1.0".into()),
            cli_version: Some("0.1.0".into()),
            ..Default::default()
        };
        assert_eq!(env.found(Mode::Both), Found::Version("0.1.0"));
        env.cli_version = Some("0.2.0".into());
        assert_eq!(env.found(Mode::Both), Found::Unclear);
        assert_eq!(env.found(Mode::Gui), Found::Version("0.1.0"));
        env.gui_version = None;
        assert_eq!(env.found(Mode::Gui), Found::Unclear);
        assert_eq!(env.action(Mode::Repair), Deed::Repair);
        assert_eq!(env.action(Mode::Remove), Deed::Remove);
    }

    #[test]
    fn the_same_version_is_no_update_and_a_missing_part_is_added() {
        let mut env = EnvInfo {
            has_gui: true,
            gui_version: Some(TARGET.into()),
            ..Default::default()
        };
        assert_eq!(env.action(Mode::Both), Deed::Install);
        assert_eq!(env.added(Mode::Both), Some(Piece::Terminal));
        assert_eq!(env.action(Mode::Gui), Deed::Again);
        assert_eq!(env.added(Mode::Gui), None);
        (env.has_cli, env.cli_version) = (true, Some(TARGET.into()));
        assert_eq!(env.action(Mode::Both), Deed::Again);
        assert_eq!(env.renewal(), Some(Mode::Both));
        env.cli_version = None;
        assert_eq!(env.action(Mode::Both), Deed::Update);
        assert_eq!(EnvInfo::default().added(Mode::Both), None);
        assert_eq!(EnvInfo::default().action(Mode::Repair), Deed::Install);
    }

    #[test]
    fn an_update_renews_what_is_there_and_never_goes_back() {
        let env = |gui: Option<&str>, cli: Option<&str>| EnvInfo {
            has_gui: gui.is_some(),
            has_cli: cli.is_some(),
            gui_version: gui.map(Into::into),
            cli_version: cli.map(Into::into),
            ..Default::default()
        };
        let old = Some("0.1.0");
        assert_eq!(env(old, old).renewal(), Some(Mode::Both));
        assert_eq!(env(old, None).renewal(), Some(Mode::Gui));
        for other in [
            env(None, None),
            env(None, old),
            env(Some("999.0.0"), None),
            env(old, Some("999.0.0")),
        ] {
            assert_eq!(other.renewal(), None);
        }
    }
}
