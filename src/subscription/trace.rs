//! The way back to the settings a session had before Ortak changed its mode, as one
//! word in the lock file of the session. A provider can remember a mode for longer
//! than the process that set it. Whoever opens the session next, perhaps from afar,
//! must not get it. Only the owner of the lock reads or writes this.
use super::{codex_mode::Own, in_force::Watch};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
};

const MAX: usize = 40;

/// Leads back to what the user's own configuration says.
pub(crate) const CONFIG: &str = "config";

/// What is known of a session before it is connected.
#[derive(Clone, Default)]
pub(crate) struct Past {
    pub word: Option<String>,
    /// The user's own settings, when this window has seen them.
    pub codex: Option<Own>,
    pub claude: Option<String>,
    /// What this window was told about the mode in force.
    pub watch: Watch,
}
/// Why nothing goes on when the word cannot be written.
pub(crate) fn unsaved(end: &str, why: &io::Error) -> String {
    format!(
        "Seçtiğin mod bu bilgisayara kaydedilemedi, {end}. Diskte yer olduğundan emin olup yeniden dene. {why}"
    )
}

/// None when nothing has to be undone. What cannot be read counts as a word that
/// says nothing, so the session is put back all the same.
pub(crate) fn read(mut lock: &File) -> Option<String> {
    let mut text = Vec::new();
    let read = lock.seek(SeekFrom::Start(0)).and_then(|_| {
        let mut start = lock.take(MAX as u64);
        start.read_to_end(&mut text)
    });
    if read.is_ok() && text.is_empty() {
        return None;
    }
    let text = String::from_utf8(text).unwrap_or_default();
    Some(text.trim().to_owned())
}
pub(crate) fn write(mut lock: &File, word: Option<&str>) -> io::Result<()> {
    if read(lock).as_deref() == word {
        return Ok(());
    }
    let word = word.unwrap_or_default().as_bytes();
    lock.seek(SeekFrom::Start(0))?;
    lock.write_all(word)?;
    lock.set_len(word.len() as u64)?;
    lock.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_stays_until_it_is_taken_back() {
        let path = std::env::temp_dir().join(format!("ortak-trace-{}", std::process::id()));
        // Without the lock: a program that another test starts holds that for a moment.
        let open = || {
            let mut file = File::options();
            file.create(true).truncate(false).read(true).write(true);
            file.open(&path).unwrap()
        };
        let lock = open();
        assert_eq!(read(&lock), None);
        write(&lock, Some("workspace-write")).unwrap();
        write(&lock, Some("read-only")).unwrap();
        assert_eq!(read(&lock).as_deref(), Some("read-only"));
        // The next process finds it.
        drop(lock);
        let lock = open();
        assert_eq!(read(&lock).as_deref(), Some("read-only"));
        write(&lock, None).unwrap();
        assert_eq!(read(&lock), None);
        // Nonsense in the file is no reason to forget that something was changed.
        (&lock).write_all(&[0xff; 90]).unwrap();
        assert_eq!(read(&lock).as_deref(), Some(""));
        drop(lock);
        std::fs::remove_file(path).unwrap();
    }
}
