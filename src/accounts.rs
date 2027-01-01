//! More than one account for the same assistant. Each further one is a folder of settings of
//! its own, which Claude Code and Codex know how to use. They sign in there by themselves:
//! nothing here reads, copies, shows or keeps what they have of a sign-in.
use crate::{
    cache,
    json::{self, quote},
    model::{Provider, clean},
    system, time,
};
use std::{
    env, fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
};

mod carry;
mod enter;
mod leave;
mod take;
pub(crate) use carry::flags;
pub use carry::{carry, follow, go_on};
pub use enter::enter;
pub(crate) use enter::leave;
pub use leave::{Holds, Way, words};
pub use take::Left;
pub(crate) use take::prepare;
#[cfg(test)]
pub(crate) mod tests;

/// The abilities of this module, as a computer tells them to a window.
pub const FEATURE: &str = "accounts-v1";
/// The account of the ordinary folder. It is always there.
pub const USUAL: &str = "Varsayılan";
/// So many further accounts an assistant can have here.
const MOST: usize = 12;
const LONGEST: usize = 32;
/// What says how the account is called, beside the folder of the assistant.
const CARD: &str = "account.json";
const HOME: &str = "home";

/// Which account. Its name is only a label, so this number stands in paths and files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Account(u64);
impl Account {
    pub const USUAL: Self = Self(0);
    pub fn usual(self) -> bool {
        self == Self::USUAL
    }
    /// The number as it was written down. Nothing stands for the ordinary account.
    pub fn parse(text: &str) -> Option<Self> {
        if text.is_empty() {
            return Some(Self::default());
        }
        let hex = |c: u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
        let good = text.len() == 16 && text.bytes().all(hex);
        let id = u64::from_str_radix(text, 16).ok().filter(|_| good)?;
        (id != 0).then_some(Self(id))
    }
}
impl fmt::Display for Account {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.usual() {
            true => Ok(()),
            false => write!(f, "{:016x}", self.0),
        }
    }
}

/// A further account, as the lists show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub provider: Provider,
    pub id: Account,
    pub name: String,
    pub made: i64,
    /// Why no chat can be started with it.
    pub trouble: Option<&'static str>,
}
impl Entry {
    /// One of another computer, as that says it. None when it makes no sense.
    pub fn told(bin: &str, id: &str, name: &str, state: &str) -> Option<Self> {
        let trouble = match state {
            "" => None,
            "closed" => Some(CLOSED),
            _ => Some("Bu hesap uzak bilgisayarda kullanılamıyor."),
        };
        Some(Self {
            provider: WITH.into_iter().find(|p| p.bin() == bin)?,
            id: Account::parse(id).filter(|id| !id.usual())?,
            name: named(name).ok()?,
            made: 0,
            trouble,
        })
    }
    /// The same the other way round.
    pub(crate) fn state(&self) -> &'static str {
        match self.trouble {
            None => "",
            Some(CLOSED) => "closed",
            Some(_) => "unfit",
        }
    }
    /// Only its chats are left.
    pub fn closed(&self) -> bool {
        self.trouble == Some(CLOSED)
    }
}

const UNREADABLE: &str = "Hesabın bilgileri okunamıyor.";
const UNSAFE: &str = "Hesabın klasörü güvenli değil: başka birine ait ya da başka yere gösteriyor.";
const GONE: &str = "Bu hesap artık yok.";
const CLOSED: &str = "Bu hesap kaldırıldı, sohbetleri okunabilir.";
const SINGLE: &str = "Bu asistan için ikinci hesap eklenemiyor.";

/// The assistants that take a folder of their own for each account.
pub const WITH: [Provider; 2] = [Provider::Claude, Provider::Codex];

/// The variable with which the assistant is told its folder, and the usual name of that.
fn place(p: Provider) -> Option<(&'static str, &'static str)> {
    match p {
        Provider::Claude => Some(("CLAUDE_CONFIG_DIR", ".claude")),
        Provider::Codex => Some(("CODEX_HOME", ".codex")),
        Provider::Acp(_) => None,
    }
}

/// Where the accounts of this computer are, and the ordinary folders beside them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shelf {
    pub(crate) own: PathBuf,
    pub(crate) claude: Option<PathBuf>,
    pub(crate) codex: Option<PathBuf>,
}
impl Shelf {
    /// Tests see no account of the user, only those that they have made.
    #[cfg(test)]
    pub fn here() -> Result<Self, String> {
        let shelf = tests::SHELF.with(|shelf| shelf.borrow().clone());
        shelf.ok_or_else(|| "Bu testte hesap yok.".into())
    }
    #[cfg(not(test))]
    pub fn here() -> Result<Self, String> {
        let own = system::own()?;
        let usual = |p| ordinary_in(&own.join("accounts"), p);
        Ok(Self {
            claude: usual(Provider::Claude),
            codex: usual(Provider::Codex),
            own,
        })
    }
    /// The same in another place, for tests and pictures of the window.
    pub fn at(own: PathBuf, claude: Option<PathBuf>, codex: Option<PathBuf>) -> Self {
        Self { own, claude, codex }
    }
    fn root(&self) -> PathBuf {
        self.own.join("accounts")
    }
    /// What belongs to this account here, its folder of the assistant among it.
    pub(crate) fn dir(&self, p: Provider, id: Account) -> PathBuf {
        self.root().join(format!("{}-{id}", p.bin()))
    }
    /// The folder of the assistant, whether it is there or not. It has to be told in the same
    /// words each time: Claude Code finds its sign-in by them.
    pub fn home(&self, p: Provider, id: Account) -> Option<PathBuf> {
        place(p)?;
        match (id.usual(), p) {
            (false, _) => Some(self.dir(p, id).join(HOME)),
            (true, Provider::Claude) => self.claude.clone(),
            (true, _) => self.codex.clone(),
        }
    }
    /// The folder of a further account, if it is one that we have made and nobody has changed.
    pub(crate) fn checked(&self, p: Provider, id: Account) -> Result<PathBuf, String> {
        let dir = self.dir(p, id);
        if id.usual() || absent(&dir) {
            return Err(GONE.into());
        }
        let home = dir.join(HOME);
        let good = [&self.root(), &dir, &home].into_iter().all(|d| ours(d));
        good.then_some(home).ok_or_else(|| UNSAFE.into())
    }
    /// The account as it is written down. None when there is no such folder.
    pub fn entry(&self, p: Provider, id: Account) -> Option<Entry> {
        let dir = self.dir(p, id);
        if id.usual() || place(p).is_none() || absent(&dir) {
            return None;
        }
        let trouble = |why| Entry {
            provider: p,
            id,
            // The last letters are enough to tell two of them apart.
            name: format!("Hesap {}", id.to_string()[12..].to_uppercase()),
            made: 0,
            trouble: Some(why),
        };
        if self.checked(p, id).is_err() {
            return Some(trouble(UNSAFE));
        }
        let card = small(&dir.join(CARD)).ok();
        let card = card.as_deref().and_then(json::parse);
        let known = card.and_then(|v| {
            let name = named(v["name"].text()).ok()?;
            let made = v["made"].number::<i64>()?;
            let closed = v["closed"].yes().then_some(CLOSED);
            (v["v"].number::<u32>() == Some(1)).then_some((name, made, closed))
        });
        Some(match known {
            None => trouble(UNREADABLE),
            Some((name, made, closed)) => Entry {
                provider: p,
                id,
                name,
                made,
                trouble: closed,
            },
        })
    }
    /// The further accounts that the user has, the oldest first.
    pub fn list(&self) -> Result<Vec<Entry>, String> {
        let mut all = self.all()?;
        all.retain(|e| !e.closed());
        Ok(all)
    }
    /// Includes retired accounts whose histories were kept, even if a scan found no chats.
    pub fn all(&self) -> Result<Vec<Entry>, String> {
        let root = self.root();
        if absent(&root) {
            return Ok(Vec::new());
        }
        if !ours(&root) {
            return Err(format!("{UNSAFE} {}", root.display()));
        }
        let items = fs::read_dir(&root).map_err(|e| format!("Hesaplar okunamadı. {e}"))?;
        let mut all: Vec<_> = items
            .flatten()
            .filter_map(|item| {
                let name = item.file_name();
                let (bin, id) = name.to_str()?.split_once('-')?;
                let p = WITH.into_iter().find(|p| p.bin() == bin)?;
                self.entry(p, Account::parse(id)?)
            })
            .collect();
        all.sort_unstable_by_key(|e| (e.provider, e.made, e.id));
        Ok(all)
    }
    /// The folders of the further accounts of an assistant in which chats may lie, also of
    /// one whose name is lost.
    pub fn homes(&self, p: Provider) -> Vec<(Account, PathBuf)> {
        let all = self.all().unwrap_or_default().into_iter();
        all.filter(|e| e.provider == p)
            .filter_map(|e| Some((e.id, self.checked(p, e.id).ok()?)))
            .collect()
    }
    /// How the account is called. None when there is no such account any more.
    pub fn name(&self, p: Provider, id: Account) -> Option<String> {
        match id.usual() {
            true => Some(USUAL.into()),
            false => self.entry(p, id).map(|e| e.name),
        }
    }
    /// The account that somebody means by a name or by its number.
    pub fn find(&self, p: Provider, words: &str) -> Result<Account, String> {
        let words = words.trim();
        if words.is_empty() || folded(words) == folded(USUAL) {
            return Ok(Account::default());
        }
        let all = self.list()?;
        let found = all.iter().find(|e| {
            e.provider == p && (folded(&e.name) == folded(words) || e.id.to_string() == words)
        });
        found
            .map(|e| e.id)
            .ok_or_else(|| format!("{p} için “{}” adında bir hesap yok.", clean(words)))
    }
    /// Makes the folder of a new account. The assistant signs in there afterwards.
    pub fn add(&self, p: Provider, name: &str) -> Result<Entry, String> {
        place(p).ok_or(SINGLE)?;
        let name = self.free(p, name, Account::default())?;
        let root = self.root();
        let failed = |e: io::Error| format!("Hesabın klasörü oluşturulamadı. {e}");
        system::private(&root).map_err(failed)?;
        if !ours(&root) {
            return Err(format!("{UNSAFE} {}", root.display()));
        }
        let entry = Entry {
            provider: p,
            id: fresh(),
            name,
            made: time::now(),
            trouble: None,
        };
        let dir = self.dir(p, entry.id);
        if !absent(&dir) {
            return Err("Hesap eklenemedi, yeniden dene.".into());
        }
        let made = system::private(&dir.join(HOME)).and_then(|()| self.write(&entry));
        if let Err(e) = made {
            // Nothing is in it yet but what was just made.
            let _ = fs::remove_dir_all(&dir);
            return Err(failed(e));
        }
        Ok(entry)
    }
    /// This lock outlives the account directory. A rename must not write an
    /// active card over the one that another window has just retired.
    fn hold_account(&self, p: Provider, id: Account) -> Result<system::Lock, String> {
        system::hold(&self.own, &format!("account-{}-{id}", p.bin()))
    }
    /// The new name also repairs an account whose name could not be read.
    pub fn rename(&self, p: Provider, id: Account, name: &str) -> Result<Entry, String> {
        let _account = self.hold_account(p, id)?;
        self.checked(p, id)?;
        let name = self.free(p, name, id)?;
        let old = self.entry(p, id).ok_or(GONE)?;
        // An old rename dialog can outlive removal in another window.
        // A broken name may be repaired, a retired account must stay closed.
        if old.closed() {
            return Err(CLOSED.into());
        }
        let made = if old.made > 0 { old.made } else { time::now() };
        let entry = Entry {
            name,
            made,
            trouble: None,
            ..old
        };
        let done = self.write(&entry);
        done.map_err(|e| format!("Hesabın adı kaydedilemedi. {e}"))?;
        Ok(entry)
    }
    fn write(&self, e: &Entry) -> io::Result<()> {
        let card = self.dir(e.provider, e.id).join(CARD);
        let closed = if e.closed() { ",\"closed\":true" } else { "" };
        let text = format!(
            "{{\"v\":1,\"name\":{},\"made\":{}{closed}}}\n",
            quote(&e.name),
            e.made
        );
        system::atomic(&card, text.as_bytes())
    }
    /// A name that no other account of this assistant has.
    fn free(&self, p: Provider, name: &str, id: Account) -> Result<String, String> {
        let name = named(name)?;
        let all = self.list()?;
        let mut others = all.iter().filter(|e| e.provider == p && e.id != id);
        if id.usual() && others.clone().count() >= MOST {
            return Err(format!("Bir asistana en çok {MOST} hesap eklenebilir."));
        }
        let same = |other: &str| folded(other) == folded(&name);
        if same(USUAL) || others.any(|e| same(&e.name)) {
            return Err("Bu adda bir hesap zaten var.".into());
        }
        Ok(name)
    }
    /// The account a new chat may begin with, and what the user has to know when it is
    /// another one than wanted: only the ordinary one takes the place of one that is broken.
    pub fn usable(&self, p: Provider, id: Account) -> (Account, Option<String>) {
        if id.usual() {
            return (id, None);
        }
        let why = match self.entry(p, id) {
            Some(Entry { trouble: None, .. }) => return (id, None),
            Some(Entry { trouble, .. }) => trouble.unwrap_or(UNREADABLE),
            None => GONE,
        };
        let told = format!("{why} Yeni sohbet {USUAL} hesabıyla açıldı.");
        (Account::default(), Some(told))
    }
}

/// The ordinary folder of an assistant. The variable that Huddlemux itself has set for an
/// account does not count, as when the program was started from such a chat.
pub fn ordinary(p: Provider) -> Option<PathBuf> {
    let accounts = system::own().map(|own| own.join("accounts"));
    ordinary_in(&accounts.unwrap_or_default(), p)
}
fn ordinary_in(accounts: &Path, p: Provider) -> Option<PathBuf> {
    let (var, name) = place(p)?;
    let told = env::var_os(var).map(PathBuf::from);
    told.filter(|dir| !dir.as_os_str().is_empty() && !within(accounts, dir))
        .or_else(|| crate::model::home().map(|home| PathBuf::from(home).join(name)))
}
/// The account that Huddlemux was started from, if it was.
pub fn inherited(p: Provider) -> Account {
    let dir = place(p).and_then(|(var, _)| env::var_os(var));
    let known = dir.and_then(|dir| whose(p, Path::new(&dir)));
    known.unwrap_or_default()
}
/// The further account that this folder of an assistant is of.
pub(crate) fn whose(p: Provider, home: &Path) -> Option<Account> {
    let dir = home.parent().filter(|_| home.ends_with(HOME))?;
    let (bin, id) = dir.file_name()?.to_str()?.split_once('-')?;
    let below = dir.parent().is_some_and(|root| root.ends_with("accounts"));

    Account::parse(id).filter(|id| bin == p.bin() && below && !id.usual())
}
/// Whether a folder is that of a further account, however somebody writes it.
fn within(accounts: &Path, dir: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    !accounts.as_os_str().is_empty()
        && (dir.starts_with(accounts) || real(dir).starts_with(real(accounts)))
}

/// A name for people: short, in one line, and without signs that turn a text around.
fn named(name: &str) -> Result<String, String> {
    let name = clean(name);
    match name.chars().count() {
        0 => Err("Hesaba bir ad ver, örneğin İş ya da Kişisel.".into()),
        n if n > LONGEST => Err(format!("Hesabın adı en çok {LONGEST} harf olabilir.")),
        _ => Ok(name),
    }
}
fn folded(name: &str) -> String {
    name.replace('İ', "i").to_lowercase()
}
/// A number that nobody has had. An account that is made after another one was removed must
/// not get the chats and the quota of that.
fn fresh() -> Account {
    use std::hash::{BuildHasher, RandomState};
    let chance = RandomState::new().hash_one((time::now(), std::process::id()));
    Account(cache::hash((chance, std::time::SystemTime::now())).max(1))
}
fn absent(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(e) if e.kind() == io::ErrorKind::NotFound)
}
/// A real folder that belongs to the user and that nobody else may enter. One that was opened
/// for others is closed again.
fn ours(dir: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return false;
    };
    // A junction of Windows is no folder here either.
    if !meta.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        unsafe extern "C" {
            fn geteuid() -> u32;
        }
        // SAFETY: it takes nothing, changes nothing and cannot fail.
        if meta.uid() != unsafe { geteuid() } {
            return false;
        }
        let open = meta.permissions().mode() & 0o077 != 0;
        if open && fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).is_err() {
            return false;
        }
    }
    true
}
/// A small file of ours that is no link.
fn small(path: &Path) -> io::Result<Vec<u8>> {
    small_or_large(path, 4096)
}
fn small_or_large(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > most {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut text = Vec::new();
    fs::File::open(path)?.take(most).read_to_end(&mut text)?;
    Ok(text)
}
