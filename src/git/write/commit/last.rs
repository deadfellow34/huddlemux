//! The last commit gets other words or more files. Only while nobody else can have it: a commit
//! that was sent would be there twice, and the branch would go apart from its remote.
use super::choice::chosen;
use super::{Commit, Path, Place, Print, Result, look, named, ready, run, settled, tip, wording};

pub(super) const EMPTY: &str =
    "Bu düzeltmeyle son commit’te hiçbir değişiklik kalmazdı, bu yüzden Git onu düzeltmedi.";
const SENT: &str = "Son commit gönderilmiş. Düzeltirsen uzak depodakiyle ayrışır, bu yüzden değişikliği yeni bir commit’e koy.";
const NONE: &str = "Bu dalda henüz commit yok.";
const OTHER: &str = "Son commit bu arada değişti, bu yüzden düzeltilmedi. Yeni son commit’i düzeltmek istiyorsan yeniden seç.";
const SAME: &str = "Son commit’te değişecek bir şey yok. Mesajını değiştir ya da dosya seç.";

/// What is known about the commit that goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Last {
    pub oid: String,
    /// Its first parent. Empty for the first commit of a repository.
    pub parent: String,
    message: String,
}
impl Last {
    /// With an id it is that commit or none. Another one may have come on top since somebody
    /// read the message.
    fn read(place: &Place, wanted: Option<&str>) -> Result<Self> {
        let root = &place.root;
        let oid = tip(root, "HEAD")?.ok_or(NONE)?;
        if wanted.is_some_and(|wanted| wanted != oid) {
            return Err(OTHER.into());
        }
        // Whatever remote has it, somebody may have built on it.
        let sent = ["rev-list", "--max-count=1", &oid, "--not", "--remotes"];
        if run::text(root, &sent)?.is_empty() {
            return Err(SENT.into());
        }
        let args = ["log", "--max-count=1", "--no-show-signature"];
        let args = [&args[..], &["--encoding=UTF-8", "--format=%B", &oid, "--"]].concat();
        Ok(Self {
            parent: tip(root, &format!("{oid}^"))?.unwrap_or_default(),
            message: run::text(root, &args)?.trim().replace("\r\n", "\n"),
            oid,
        })
    }
}

impl Commit {
    /// The id and the message of the last commit, or why it has to stay as it is.
    pub fn last(dir: &Path) -> Result<(String, String)> {
        let place = Place::find(dir)?;
        settled(&place)?;
        let last = Last::read(&place, None)?;
        Ok((last.oid, last.message))
    }
    /// The last commit with this message, and with these files as they are on disk. There can
    /// be none. It is refused when `oid` from `last` is not the last one any more.
    pub fn amend(dir: &Path, oid: &str, message: &str, paths: &[String]) -> Result<Self> {
        let message = wording(message)?;
        let place = Place::find(dir)?;
        settled(&place)?;
        let last = Last::read(&place, Some(oid))?;
        if paths.is_empty() && last.message.trim() == message.trim() {
            return Err(SAME.into());
        }
        let list = match paths {
            [] => ready(&place)?,
            paths => chosen(&place, paths)?,
        };
        named(&place)?;
        let prints: Vec<Print> = look(&place.root, &list.rows)?;
        Ok(Self {
            prints,
            place,
            head: list.head,
            oid: list.oid,
            message,
            files: list.rows,
            branch: None,
            last: Some(last),
            parts: vec![],
        })
    }
}
