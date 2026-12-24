//! “Huddlemux’ta aç” in the menu that the Explorer shows for a folder, and for the empty
//! space in one. It is written for this user only, so nobody asks for an administrator.
use std::{io, path::Path};
use winreg::RegKey;

/// Below HKEY_CURRENT_USER.
const KEYS: [&str; 2] = [
    r"Software\Classes\Directory\shell\Huddlemux",
    r"Software\Classes\Directory\Background\shell\Huddlemux",
];
const LEGACY_KEYS: [&str; 2] = [
    r"Software\Classes\Directory\shell\Ortak",
    r"Software\Classes\Directory\Background\shell\Ortak",
];
const TITLE: &str = "Huddlemux’ta aç";

/// What Windows runs. It puts the folder in place of %V, as one word whatever it holds.
fn command(gui: &Path) -> String {
    format!("\"{}\" \"%V\"", gui.display())
}
pub fn offer(user: &RegKey, gui: &Path) -> io::Result<()> {
    for key in KEYS {
        let (entry, _) = user.create_subkey(key)?;
        entry.set_value("", &TITLE)?;
        entry.set_value("Icon", &gui.display().to_string())?;
        let (run, _) = entry.create_subkey("command")?;
        run.set_value("", &command(gui))?;
    }
    Ok(())
}
/// Whether the menu has it for this program.
#[cfg(test)]
fn offers(user: &RegKey, gui: &Path) -> bool {
    KEYS.iter().all(|key| {
        let run = user.open_subkey(format!(r"{key}\command"));
        let line = run.and_then(|run| run.get_value::<String, _>(""));
        line.is_ok_and(|line| line == command(gui))
    })
}
/// Not worth an error: an entry that is not there cannot go.
pub fn withdraw(user: &RegKey) {
    for key in KEYS.into_iter().chain(LEGACY_KEYS) {
        let _ = user.delete_subkey_all(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winreg::enums::HKEY_CURRENT_USER;

    #[test]
    fn a_folder_gets_its_entry_and_loses_it_again() {
        // A place of this test alone, never the menu of the user.
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let name = format!(r"Software\Huddlemux-Setup-Test-{}", std::process::id());
        let (place, _) = user.create_subkey(&name).unwrap();
        let gui = Path::new(r"C:\Users\Şule Ak\Huddlemux Desktop\huddlemux-desktop.exe");
        offer(&place, gui).unwrap();
        offer(&place, gui).unwrap();
        let there = offers(&place, gui);
        let title = place.open_subkey(KEYS[1]).unwrap();
        let title: String = title.get_value("").unwrap();
        withdraw(&place);
        let left = offers(&place, gui) || place.open_subkey(KEYS[0]).is_ok();
        // What belongs to other programs stays.
        let others = place
            .open_subkey(r"Software\Classes\Directory\shell")
            .is_ok();
        withdraw(&place);
        user.delete_subkey_all(&name).unwrap();
        assert!(there && !left && others);
        assert_eq!(title, "Huddlemux’ta aç");
        let line = r#""C:\Users\Şule Ak\Huddlemux Desktop\huddlemux-desktop.exe" "%V""#;
        assert_eq!(command(gui), line);
    }
}
