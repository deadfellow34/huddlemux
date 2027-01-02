//! What a further account has of the ordinary one: instructions, rules, skills and settings,
//! but nothing that signs in anywhere. The ordinary folder is only read. What somebody has
//! changed in the account itself stays as it is there.
use super::{Account, Shelf, small_or_large};
use crate::{
    chat::Chat,
    json::{self, Value, quote},
    model::Provider,
    system,
};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

mod codex;
mod links;
mod servers;
mod settings;

/// A file of settings that is larger is not one that somebody has written.
const LARGEST: u64 = 4 * 1024 * 1024;
/// What we have written for the account the last time, to tell our own words from others.
const TAKEN: &str = "taken.json";

/// What did not go along, for one line to the user.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Left {
    /// Tool servers that carry a key or a token.
    pub servers: Vec<String>,
    /// Settings that sign in somewhere, or have a key in them, by their names.
    pub settings: Vec<String>,
    /// Folders that this computer cannot link.
    pub folders: Vec<String>,
}
impl Left {
    pub fn told(&self) -> String {
        let mut text = format!(
            "Talimatların, kuralların, becerilerin ve ayarların {} hesaptan gelir.",
            super::USUAL
        );
        let mut left = Vec::new();
        match self.servers.len() {
            0 => {}
            1 => left.push(format!("{} sunucusu", self.servers[0])),
            n => left.push(format!("{n} MCP sunucusu")),
        }
        if !self.settings.is_empty() {
            left.push(format!("{} ayarı", self.settings.join(", ")))
        }
        if !left.is_empty() {
            text += &format!(
                " Gizli bilgi içerebileceği için alınmayan: {}.",
                left.join(", ")
            )
        }
        if !self.folders.is_empty() {
            text += &format!(" Bağlanamayan klasör: {}.", self.folders.join(", "))
        }
        text
    }
}

/// The files that we have written, and the settings as they were taken over.
#[derive(Default)]
struct Taken {
    files: BTreeMap<String, String>,
    /// As JSON, by their names.
    settings: BTreeMap<String, String>,
}
impl Taken {
    fn read(dir: &Path) -> io::Result<Self> {
        let data = match small_or_large(&dir.join(TAKEN), LARGEST) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            data => data?,
        };
        let v = json::parse(&data).unwrap_or(Value::Null);
        let mut taken = Self::default();
        if let Value::Object(all) = &v["files"] {
            let all = all
                .iter()
                .map(|(name, sum)| (name.to_string(), sum.text().to_owned()));
            taken.files = all.collect()
        }
        if let Value::Object(all) = &v["settings"] {
            let all = all
                .iter()
                .map(|(name, value)| (name.to_string(), value.encode()));
            taken.settings = all.collect()
        }
        Ok(taken)
    }
    fn encode(&self) -> String {
        let files = self.files.iter();
        let files: Vec<_> = files
            .map(|(k, v)| format!("{}:{}", quote(k), quote(v)))
            .collect();
        let all = self.settings.iter();
        let all: Vec<_> = all.map(|(k, v)| format!("{}:{v}", quote(k))).collect();
        format!(
            "{{\"files\":{{{}}},\"settings\":{{{}}}}}\n",
            files.join(","),
            all.join(",")
        )
    }
    /// Writes a file of the account, unless somebody else has changed it since we did.
    fn file(&mut self, home: &Path, name: &str, wanted: Option<&str>) -> io::Result<()> {
        let path = home.join(name);
        let now = match small_or_large(&path, LARGEST) {
            Ok(text) => Some(sum(&text)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            // A link or a folder with this name is not ours.
            Err(_) => return Ok(()),
        };
        if now.is_some() && now.as_ref() != self.files.get(name) {
            return Ok(());
        }
        match wanted {
            Some(text) if now != Some(sum(text.as_bytes())) => {
                if let Some(dir) = path.parent() {
                    system::private(dir)?
                }
                system::atomic(&path, text.as_bytes())?
            }
            None if now.is_some() => fs::remove_file(&path)?,
            _ => {}
        }
        match wanted {
            Some(text) => self.files.insert(name.into(), sum(text.as_bytes())),
            None => self.files.remove(name),
        };
        Ok(())
    }
}
/// It has to stay the same for years.
fn sum(text: &[u8]) -> String {
    let sum = text.iter().fold(0xcbf2_9ce4_8422_2325_u64, |sum, b| {
        (sum ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)
    });
    format!("{sum:016x}")
}
/// The text of a file of the ordinary folder. None when there is none, or nothing in it. One
/// that cannot be read at this moment is an error: it does not say that something is gone.
fn text(path: &Path) -> io::Result<Option<String>> {
    let meta = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.len() > LARGEST {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let text = fs::read_to_string(path)?;
    Ok((!text.is_empty()).then_some(text))
}

impl Shelf {
    /// Brings the settings of a further account up to date with the ordinary one.
    pub fn take(&self, p: Provider, id: Account) -> Result<Left, String> {
        let home = self.checked(p, id)?;
        let dir = self.dir(p, id);
        let Some(usual) = self.home(p, Account::default()) else {
            return Ok(Left::default());
        };
        let failed = |e: io::Error| format!("Hesabın ayarları hazırlanamadı. {e}");
        // Two chats can begin at the same time.
        let _lock = system::lock(&dir.join("lock"), true)?;
        // Without it our own words would count as those of somebody else from now on.
        let Ok(mut taken) = Taken::read(&dir) else {
            return Ok(Left::default());
        };
        let before = taken.encode();
        let mut left = Left::default();
        match p {
            Provider::Claude => {
                links::whole(
                    &usual,
                    &home,
                    &["agents", "commands", "rules", "output-styles"],
                    &mut left,
                );
                links::each(&usual, &home, "skills", &mut left);
                let words = usual.join("CLAUDE.md");
                if words.try_exists().is_ok() {
                    let words = words.is_file().then(|| imported(&words)).flatten();
                    taken
                        .file(&home, "CLAUDE.md", words.as_deref())
                        .map_err(failed)?
                }
                settings::take(&usual, &home, &mut taken, &mut left).map_err(failed)?;
                left.servers = servers::read(&usual, None).left
            }
            _ => {
                links::whole(&usual, &home, &["agents", "prompts"], &mut left);
                links::each(&usual, &home, "skills", &mut left);
                codex::take(&usual, &home, &mut taken, &mut left).map_err(failed)?
            }
        }
        let after = taken.encode();
        if after != before {
            system::atomic(&dir.join(TAKEN), after.as_bytes()).map_err(failed)?
        }
        Ok(left)
    }
    /// The file with the tool servers of the user for this folder, for Claude Code only. It
    /// keeps them among notes of its own, so they are told with each start.
    pub(super) fn servers(&self, id: Account, cwd: &Path) -> Result<Option<PathBuf>, String> {
        let Some(usual) = &self.claude else {
            return Ok(None);
        };
        let dir = self.dir(Provider::Claude, id).join("servers");
        let file = dir.join(format!("{}.json", sum(cwd.as_os_str().as_encoded_bytes())));
        let found = servers::read(usual, Some(cwd));
        let Some(text) = found.text else {
            // The last ones go on while nobody can say which there are.
            return Ok(Some(file).filter(|file| found.unclear && file.is_file()));
        };
        let known = small_or_large(&file, LARGEST).is_ok_and(|old| old == text.as_bytes());
        if !known {
            let done = system::private(&dir).and_then(|()| system::atomic(&file, text.as_bytes()));
            done.map_err(|e| format!("Hesabın ayarları hazırlanamadı. {e}"))?
        }
        Ok(Some(file))
    }
}
/// Claude Code reads the file that is named after this sign. In that name a space needs a
/// stroke, and folders are parted as on every other system.
fn imported(path: &Path) -> Option<String> {
    let path = path.to_str()?;
    let path = if cfg!(windows) {
        crate::editors::plain(path).replace('\\', "/")
    } else {
        path.into()
    };
    let plain = !path.contains(|c: char| c.is_control() || c == '\\');
    plain.then(|| format!("@{}\n", path.replace(' ', "\\ ")))
}

#[cfg(windows)]
#[test]
fn windows_imports_use_the_drive_or_share_without_the_verbatim_prefix() {
    for (input, expected) in [
        (
            r"\\?\D:\İş klasörü\CLAUDE.md",
            "@D:/İş\\ klasörü/CLAUDE.md\n",
        ),
        (
            r"\\?\UNC\server\share\CLAUDE.md",
            "@//server/share/CLAUDE.md\n",
        ),
        (r"D:\work\CLAUDE.md", "@D:/work/CLAUDE.md\n"),
    ] {
        assert_eq!(imported(Path::new(input)).as_deref(), Some(expected));
    }
}

/// Before a chat of a further account starts: its settings, and what the program has to be
/// told besides them.
pub(crate) fn prepare(chat: &Chat) -> Result<Vec<std::ffi::OsString>, String> {
    let p = chat.connection.provider();
    if chat.account.usual() || chat.background {
        return Ok(Vec::new());
    }
    let shelf = Shelf::here()?;
    shelf.take(p, chat.account)?;
    if p != Provider::Claude {
        return Ok(Vec::new());
    }
    let file = shelf.servers(chat.account, &chat.cwd)?;
    Ok(file.map_or_else(Vec::new, |file| vec!["--mcp-config".into(), file.into()]))
}
/// The plugins of the ordinary folder. Claude Code only reads them there.
pub(super) fn plugins(usual: &Path) -> Option<PathBuf> {
    let dir = usual.join("plugins");
    dir.join("known_marketplaces.json").is_file().then_some(dir)
}
