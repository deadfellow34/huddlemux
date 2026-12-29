//! What was answered from a page in a browser. One line for each answer, in a private file
//! on this computer, so that the user can look later what was allowed from where.
use crate::{model::clean, secrets::mask, system, time};
use std::{fs, io, path::Path, sync::Mutex};

pub const FILE: &str = "share-log.txt";
/// The file never grows over this. The oldest half goes first.
const MOST: usize = 256 * 1024;
/// Letters of one line. A long command is whole in its chat.
const LINE: usize = 400;

/// The name of this computer, as a card on another device calls it.
pub fn computer() -> String {
    let name = system_name().unwrap_or_default();
    // The rest is the network it is in.
    let name = clean(name.split('.').next().unwrap_or_default());
    let name: String = name.trim().chars().take(64).collect();
    if name.is_empty() {
        "Bu bilgisayar".into()
    } else {
        name
    }
}
#[cfg(windows)]
fn system_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}
#[cfg(unix)]
fn system_name() -> Option<String> {
    use std::ffi::{CStr, c_char, c_int};
    unsafe extern "C" {
        fn gethostname(name: *mut c_char, len: usize) -> c_int;
    }
    let mut room = [0u8; 256];
    // SAFETY: the buffer is ours and one byte longer than what may be written, so it ends in 0.
    let known = unsafe { gethostname(room.as_mut_ptr().cast(), room.len() - 1) } == 0;
    let name = CStr::from_bytes_until_nul(&room).ok()?;
    known.then(|| name.to_string_lossy().into_owned())
}

/// Adds a line. `words` may name a command: what signs somebody in is hidden first.
pub fn add(words: &str) -> Result<(), String> {
    let dir = system::own()?;
    let failed = |e: io::Error| format!("Paylaşım günlüğü yazılamadı. {e}");
    system::private(&dir).map_err(failed)?;
    add_to(&dir.join(FILE), &line(time::now(), words)).map_err(failed)
}
fn line(at: i64, words: &str) -> String {
    let words = clean(&mask(words));
    let mut short: String = words.chars().take(LINE).collect();
    if short.len() < words.len() {
        short.push('…')
    }
    format!("{} {}  {short}\n", time::calendar(at), time::clock(at))
}
fn add_to(path: &Path, line: &str) -> io::Result<()> {
    // Two answers at once would each write the file without the line of the other.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let old = match fs::read(path) {
        Ok(old) => String::from_utf8_lossy(&old).into_owned(),
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let mut kept = old.as_str();
    if kept.len() + line.len() > MOST {
        let from = kept.len().saturating_sub(MOST / 2);
        // Only whole lines stay.
        let end = kept.bytes().skip(from).position(|b| b == b'\n');
        kept = end.map_or("", |end| &kept[from + end + 1..])
    }
    system::atomic(path, format!("{kept}{line}").as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_hides_secrets_and_stays_one_line() {
        let key = format!("ghp_{}", "a1B2".repeat(9));
        let told = line(0, &format!("iPhone izin verdi: export T={key}\nrm x"));
        assert!(!told.contains(&key), "{told}");
        assert_eq!(told.matches('\n').count(), 1);
        assert!(line(0, &"a".repeat(9000)).chars().count() < LINE + 40);
    }

    #[test]
    fn the_file_is_private_and_never_grows_over_its_size() {
        let dir = std::env::temp_dir().join(format!("hdx-record-{}", std::process::id()));
        system::private(&dir).unwrap();
        let path = dir.join(FILE);
        for n in 0..700 {
            let _ = add_to(&path, &format!("{n} {}\n", "ö".repeat(200)));
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.len() <= MOST, "{}", text.len());
        assert!(text.starts_with(|c: char| c.is_ascii_digit()));
        assert!(text.lines().last().unwrap().starts_with("699 "));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn this_computer_has_a_name_of_one_word() {
        let name = computer();
        assert!(
            !name.is_empty() && !name.contains(['.', '\n', '\0']),
            "{name:?}"
        );
    }
}
