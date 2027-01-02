//! What a sub-agent of this program's own chat has used, counted from its log. Claude Code
//! names only one number for it, and that is not the sum of all its calls.
use super::Member;
use crate::model::Tokens;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub(crate) struct Spent(Member);
impl Spent {
    pub(crate) fn of(log: PathBuf) -> Self {
        Self(Member::new(log, 0, 0))
    }
    /// Reads what was added since the last look, and gives how much more may be read.
    pub(crate) fn read(&mut self, left: u64) -> u64 {
        let meta = fs::symlink_metadata(&self.0.path).ok();
        self.0.measure(meta.filter(fs::Metadata::is_file));
        match self.0.caught() {
            true => left,
            false => self.0.read(Path::new(""), left),
        }
    }
    pub(crate) fn caught(&self) -> bool {
        self.0.caught()
    }
    /// None while only a part of the log was read, and when a call does not name all of it.
    pub(crate) fn tokens(&self) -> Option<Tokens> {
        self.0.agent.breakdown.filter(|_| self.caught())
    }
}
