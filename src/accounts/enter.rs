//! What a program is told of the account that it works for. The variables of one account never
//! reach the program of another.
use super::{Account, Shelf, place, within};
use crate::model::Provider;
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

/// Where Claude Code finds plugins that it only reads.
const SEEDS: &str = "CLAUDE_CODE_PLUGIN_SEED_DIR";

impl Shelf {
    /// The program works for this account from here on. An account that cannot be used is an
    /// error: nothing may go to another one instead.
    pub fn enter(&self, cmd: &mut Command, p: Provider, id: Account) -> Result<(), String> {
        self.enter_from(cmd, p, id, env::vars_os())
    }
    pub(super) fn enter_from(
        &self,
        cmd: &mut Command,
        p: Provider,
        id: Account,
        vars: impl Iterator<Item = (OsString, OsString)>,
    ) -> Result<(), String> {
        let home = match id.usual() {
            true => PathBuf::new(),
            false => {
                let home = self.checked(p, id)?;
                self.open(p, id)?;
                home
            }
        };
        self.tell(cmd, p, id, home, vars);
        Ok(())
    }
    /// The same for an account in which only signing out is left to be done.
    pub(super) fn tell(
        &self,
        cmd: &mut Command,
        p: Provider,
        id: Account,
        home: PathBuf,
        vars: impl Iterator<Item = (OsString, OsString)>,
    ) {
        let accounts = self.root();
        let mut seeds = None;
        for (name, value) in vars {
            let known = name.to_string_lossy().to_ascii_uppercase();
            // Left over from an account that this program was started from.
            let left = folder(&known) && within(&accounts, Path::new(&value));
            // They would count more than the sign-in of the account.
            let signs = !id.usual() && signs_in(p, &known);
            if left || signs {
                cmd.env_remove(name);
            } else if known == SEEDS {
                seeds = Some(value)
            }
        }
        let Some((var, _)) = place(p).filter(|_| !id.usual()) else {
            return;
        };
        cmd.env(var, home);
        let plugins = self.claude.as_deref().filter(|_| p == Provider::Claude);
        if let Some(dir) = plugins.and_then(super::take::plugins) {
            let more = seeds.iter().flat_map(env::split_paths);
            let all = env::join_paths(std::iter::once(dir).chain(more));
            // A folder with the sign that parts them in its name cannot be told.
            all.into_iter().for_each(|all| _ = cmd.env(SEEDS, all));
        }
    }
}
fn folder(name: &str) -> bool {
    super::WITH
        .into_iter()
        .filter_map(place)
        .any(|(var, _)| var == name)
}
/// Whether this variable says who pays or where the sign-in is.
fn signs_in(p: Provider, name: &str) -> bool {
    match p {
        Provider::Claude => {
            name.starts_with("ANTHROPIC_") && !name.contains("_MODEL")
                || name.starts_with("CLAUDE_CODE_OAUTH_")
                || name.starts_with("CLAUDE_CODE_API_KEY_")
                || name.starts_with("CLAUDE_CODE_USE_") && name != "CLAUDE_CODE_USE_POWERSHELL_TOOL"
                // The folder of the chats would be another one than we look into.
                || name == "CLAUDE_CODE_PROJECT_DIR_NAME"
        }
        Provider::Codex => {
            name.starts_with("OPENAI_")
                || matches!(name, "CODEX_ACCESS_TOKEN" | "CODEX_SQLITE_HOME")
        }
        Provider::Acp(_) => false,
    }
}
/// For every program that Huddlemux starts: it must not take itself for one of an account.
/// `enter` tells an assistant its account after this.
pub(crate) fn leave(cmd: &mut Command) {
    let told: Vec<_> = super::WITH
        .into_iter()
        .filter_map(place)
        .filter_map(|(var, _)| Some((var, PathBuf::from(env::var_os(var)?))))
        .collect();
    if told.is_empty() {
        return;
    }
    let Ok(own) = crate::system::own() else {
        return;
    };
    let accounts = own.join("accounts");
    for (var, dir) in told {
        if within(&accounts, &dir) {
            cmd.env_remove(var);
        }
    }
}
/// `Shelf::enter` for the accounts of this computer. The ordinary account needs none of it.
pub fn enter(cmd: &mut Command, p: Provider, id: Account) -> Result<(), String> {
    match id.usual() {
        true => {
            leave(cmd);
            Ok(())
        }
        false => Shelf::here()?.enter(cmd, p, id),
    }
}
