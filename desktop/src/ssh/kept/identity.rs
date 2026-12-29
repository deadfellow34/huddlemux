//! By which keys OpenSSH knows a computer: what stands for it in the files that `transport`
//! lets it trust. A connection is only made to a computer that proves to have one of them.
use super::super::{Profile, transport};
use huddlemux_core::system;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// More than the lines for one computer can be.
const MOST: u64 = 64 * 1024;

/// The files that OpenSSH looks into without a config of the user.
fn files() -> Vec<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    #[cfg(not(windows))]
    let home = huddlemux_core::model::home().map(PathBuf::from);
    #[cfg(windows)]
    let common = std::env::var_os("ProgramData").map(|dir| PathBuf::from(dir).join("ssh"));
    #[cfg(not(windows))]
    let common = Some(PathBuf::from("/etc/ssh"));
    let own = home
        .into_iter()
        .flat_map(|home| ["known_hosts", "known_hosts2"].map(|name| home.join(".ssh").join(name)));
    let common = common
        .into_iter()
        .flat_map(|dir| ["ssh_known_hosts", "ssh_known_hosts2"].map(|name| dir.join(name)));
    own.chain(common).filter(|file| file.is_file()).collect()
}
/// The names under which a computer stands there. OpenSSH also takes the key of the bare name
/// for another port.
fn names(p: &Profile) -> Vec<String> {
    let host = p.host.to_ascii_lowercase();
    match p.port.as_str() {
        "22" => vec![host],
        port => vec![format!("[{host}]:{port}"), host],
    }
}
/// The fingerprints of all keys on record for this computer. Empty when there are none, when
/// they could not be read, or when a whole authority is trusted: that one can name a new key
/// at any time, so nothing can be bound to it.
pub(super) fn keys(p: &Profile) -> Vec<String> {
    if p.validate().is_err() {
        return Vec::new();
    }
    keys_in(p, &files())
}
fn keys_in(p: &Profile, files: &[PathBuf]) -> Vec<String> {
    let mut all: Vec<Print> = Vec::new();
    for name in names(p) {
        let found: Option<Vec<_>> = files.iter().map(|file| prints(&name, file)).collect();
        let Some(found) = found else {
            return Vec::new();
        };
        let mut found = found.concat();
        found.sort_unstable();
        found.dedup();
        // Two keys of one kind under one name are those of two computers. Which one answers
        // is not known here.
        if found.windows(2).any(|two| two[0].0 == two[1].0) {
            return Vec::new();
        }
        // OpenSSH looks at the bare name only for a kind that the port has no key of.
        found.retain(|(kind, _)| all.iter().all(|(known, _)| known != kind));
        all.extend(found)
    }
    all.into_iter().map(|(_, print)| print).collect()
}
/// The kind of a key, and its fingerprint.
type Print = (String, String);
/// None: nothing can be said for sure.
fn prints(name: &str, file: &Path) -> Option<Vec<Print>> {
    let tool = transport::executable().ok()?;
    let tool = tool.with_file_name(if cfg!(windows) {
        "ssh-keygen.exe"
    } else {
        "ssh-keygen"
    });
    let mut cmd = Command::new(tool);
    cmd.args(["-l", "-F", name, "-f"]).arg(file);
    cmd.env("LC_ALL", "C");
    let cmd = system::background(&mut cmd);
    let cmd = cmd.stdin(Stdio::null()).stdout(Stdio::piped());
    let mut child = cmd.stderr(Stdio::null()).spawn().ok()?;
    let mut text = String::new();
    let read = child.stdout.take()?.take(MOST).read_to_string(&mut text);
    // It ends with an error when it finds nothing, which is an answer too.
    child.wait().ok()?;
    read.ok()?;
    parse(&text)
}
fn parse(text: &str) -> Option<Vec<Print>> {
    let mut all = Vec::new();
    for line in text.lines() {
        if let Some(about) = line.strip_prefix('#') {
            // "# Host x found: line 3 CA"
            let mark = about.split_whitespace().last();
            if mark.is_some_and(|word| word == "CA" || word == "REVOKED") {
                return None;
            }
            continue;
        }
        // "ofis ED25519 SHA256:…"
        let mut words = line.split_whitespace().skip(1);
        let (kind, print) = (words.next()?, words.next()?);
        if !print.starts_with("SHA256:") || print.len() != 50 {
            return None;
        }
        all.push((kind.to_owned(), print.to_owned()))
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    const ONE: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";
    #[cfg(unix)]
    const TWO: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAfuCHKVTjquxvt6CM6tdG4SLp1Btn/nOeHHE5UOzRdf";

    #[cfg(unix)]
    fn at(host: &str, port: &str) -> Profile {
        Profile {
            name: "Ofis".into(),
            host: host.into(),
            user: "deniz".into(),
            port: port.into(),
            ..Profile::default()
        }
    }
    #[test]
    fn a_line_with_a_mark_binds_nothing() {
        let line = "# Host ofis found: line 1 \nofis ED25519 SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU \n";
        assert_eq!(parse(line).unwrap().len(), 1);
        assert_eq!(parse(&line.replace("line 1 ", "line 1 CA")), None);
        assert_eq!(parse(&line.replace("line 1 ", "line 1 REVOKED")), None);
        assert_eq!(parse(""), Some(Vec::new()));
    }
    #[cfg(unix)]
    #[test]
    fn a_computer_is_known_by_its_keys_only() {
        let home = crate::shared::tests::Home::new("identity");
        std::fs::create_dir_all(&home.0).unwrap();
        let file = home.0.join("known_hosts");
        let write = |text: String| std::fs::write(&file, text).unwrap();
        let files = [file.clone()];
        write(format!(
            "ofis {ONE}\n[ofis]:2222 {TWO}\nev {TWO}\nev {TWO}\niki {ONE}\niki {TWO}\n"
        ));
        let ofis = keys_in(&at("Ofis", "22"), &files);
        assert_eq!(ofis.len(), 1);
        assert_eq!(keys_in(&at("ev", "22"), &files).len(), 1);
        assert_ne!(keys_in(&at("ev", "22"), &files), ofis);
        // The bare name counts for another port only when that has no key of its own.
        assert_eq!(
            keys_in(&at("ofis", "2222"), &files),
            keys_in(&at("ev", "22"), &files)
        );
        assert_eq!(keys_in(&at("ofis", "2223"), &files), ofis);
        assert!(
            keys_in(&at("iki", "22"), &files).is_empty(),
            "two computers"
        );
        assert!(keys_in(&at("baska", "22"), &files).is_empty());
        write(format!("ofis {TWO}\n"));
        assert_ne!(keys_in(&at("ofis", "22"), &files), ofis);
        write(format!("ofis {ONE}\n@cert-authority of* {TWO}\n"));
        assert!(keys_in(&at("ofis", "22"), &files).is_empty());
    }
}
