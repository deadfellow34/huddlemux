//! Client-side assistance. No key installation or trust mutation on connection.
use super::Profile;
use std::{io::Read, path::PathBuf};

pub(super) fn trust(f: &Profile) -> Result<String, String> {
    f.validate()?;
    Ok(format!(
        "ssh -T -F none -a -x -o ClearAllForwardings=yes -o StrictHostKeyChecking=ask -o PreferredAuthentications=publickey -o HostKeyAlgorithms=ssh-ed25519 -p {} -l {} {} huddlemux --version",
        f.port, f.user, f.host
    ))
}
/// Takes the key of a computer out of the records of OpenSSH. It is only shown, for
/// somebody who set that computer up again.
pub(super) fn forget(f: &Profile) -> Result<String, String> {
    f.validate()?;
    // The records hold every name in small letters.
    let host = f.host.to_ascii_lowercase();
    Ok(match f.port.as_str() {
        "22" => format!("ssh-keygen -R {host}"),
        port => format!("ssh-keygen -R \"[{host}]:{port}\""),
    })
}
pub(super) fn public_key() -> Result<String, String> {
    let missing =
        "Bu bilgisayarda id_ed25519.pub bulunamadı. Önce ilk adımdaki komutla anahtarını oluştur.";
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home = huddlemux_core::model::home();
    let path = PathBuf::from(home.ok_or(missing)?).join(".ssh/id_ed25519.pub");
    if !path.is_absolute() || !path.is_file() || path.is_symlink() {
        return Err(missing.into());
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .map_err(|_| missing)?
        .take(4096)
        .read_to_string(&mut text)
        .map_err(|_| missing)?;
    let mut parts = text.split_whitespace();
    if parts.next() != Some("ssh-ed25519") {
        return Err("id_ed25519.pub bir ED25519 açık anahtarı değil.".into());
    }
    let data = parts.next().ok_or(missing)?;
    if !data.starts_with("AAAAC3NzaC1lZDI1NTE5AAAAI")
        || data.len() != 68
        || !data
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"+/".contains(&c))
    {
        return Err(missing.into());
    }
    Ok(format!("ssh-ed25519 {data}"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_unvalidated_clipboard_commands() {
        let mut f = Profile {
            name: "Test".into(),
            user: "test".into(),
            host: "office".into(),
            ..Default::default()
        };
        assert!(trust(&f).unwrap().contains("StrictHostKeyChecking=ask"));
        assert_eq!(forget(&f).unwrap(), "ssh-keygen -R office");
        f.port = "2222".into();
        f.host = "Office".into();
        assert_eq!(forget(&f).unwrap(), "ssh-keygen -R \"[office]:2222\"");
        for s in ["x;exit", "$(x)", "%TEMP%", "host\nbad", "-o"] {
            f.host = s.into();
            assert!(trust(&f).is_err() && forget(&f).is_err())
        }
    }
}
