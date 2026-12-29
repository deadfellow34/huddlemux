//! What a new terminal begins with: a shell of this computer, or the way to another one.
use super::pty::Program;
use huddlemux_core::jobs::{shell_reader, shells};
use std::{ffi::OsString, path::PathBuf};

#[derive(Clone, Debug)]
pub(super) enum Seat {
    /// The shell of this computer, in this folder.
    Here(PathBuf),
    /// OpenSSH, and what it is given.
    There(PathBuf, Vec<String>),
}
impl Seat {
    pub fn far(&self) -> bool {
        matches!(self, Self::There(..))
    }
    /// Looks for the shell, so it runs beside the window.
    pub fn program(self) -> Result<Program, String> {
        match self {
            Self::Here(dir) => here(dir),
            // No test goes to another computer: what would run there runs here.
            Self::There(_, args) if cfg!(test) => {
                let order = args.last().map_or("", |order| order);
                let order = format!("SHELL=/bin/sh HOME=/var/empty {order}");
                Ok(Program {
                    bin: "/bin/sh".into(),
                    args: vec!["-c".into(), order.into()],
                    dir: std::env::temp_dir(),
                    blind: true,
                })
            }
            Self::There(bin, args) => {
                let root = if cfg!(windows) { "C:\\" } else { "/" };
                Ok(Program {
                    bin,
                    args: args.into_iter().map(OsString::from).collect(),
                    dir: crate::platform::home().unwrap_or_else(|| root.into()),
                    blind: true,
                })
            }
        }
    }
}
fn here(dir: PathBuf) -> Result<Program, String> {
    let dir: PathBuf = crate::terminal::usual(dir).components().collect();
    if !dir.is_absolute() || !dir.is_dir() {
        return Err("Klasör bulunamadı.".into());
    }
    if cfg!(test) {
        let (bin, args) = ("/bin/sh".into(), Vec::new());
        return Ok(Program {
            bin,
            args,
            dir,
            blind: false,
        });
    }
    let own = shells::chosen().map(|shell| (shell.id, shell.exe));
    let own = own.or_else(login).or_else(|| {
        let shell = shell_reader()?;
        Some((shell.id, shell.exe))
    });
    let (id, bin) = own.ok_or("Bu bilgisayarda kabuk bulunamadı.")?;
    let args = args(id, cfg!(windows)).iter().map(OsString::from);
    Ok(Program {
        bin,
        args: args.collect(),
        dir,
        blind: id == "wsl",
    })
}
/// The shell that the account of the user has.
fn login() -> Option<(&'static str, PathBuf)> {
    if cfg!(windows) {
        return None;
    }
    let shell = PathBuf::from(std::env::var_os("SHELL")?);
    (shell.is_absolute() && shell.is_file()).then_some(("", shell))
}
fn args(id: &str, windows: bool) -> &'static [&'static str] {
    match id {
        // It refuses every script file until somebody allows them, also those of npm.
        "pwsh" | "powershell" => &["-NoLogo", "-ExecutionPolicy", "RemoteSigned"],
        "bash" if windows => &["--login", "-i"],
        _ if windows => &[],
        // A window that was not started from a shell knows few places of programs.
        _ => &["-l"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_begins_the_way_its_user_knows_it() {
        assert_eq!(args("bash", true), ["--login", "-i"]);
        assert_eq!(args("zsh", false), ["-l"]);
        assert_eq!(args("pwsh", false)[0], "-NoLogo");
        assert!(args("cmd", true).is_empty() && args("wsl", true).is_empty());
    }
    #[test]
    fn a_folder_that_is_gone_opens_nothing() {
        assert!(Seat::Here("/yok/deneme".into()).program().is_err());
        assert!(Seat::Here("proje".into()).program().is_err());
        assert!(Seat::Here(std::env::temp_dir()).program().is_ok());
    }
}
