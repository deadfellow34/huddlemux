//! The file behind the shelf. Every change reads it again under a lock, so two
//! windows of Ortak never lose what the other one has written.
use crate::{
    along::Along,
    platform::keeps,
    seek::plain,
    shared::{self, hold},
};
use huddlemux_core::{
    json::{self, quote},
    model::clean,
    system,
};
use std::{
    io,
    path::{Path, PathBuf},
};

const NAME: &str = "desktop-shelf.json";
pub const PROMPTS: usize = 100;
pub const DRAFTS: usize = 50;
/// Longest name of a prompt, in letters.
const LETTERS: usize = 40;

/// A text with a name, which a typed "/name" brings.
#[derive(Clone, Debug, PartialEq)]
pub struct Prompt {
    pub name: String,
    pub text: String,
}
/// A message that was set aside before it was sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub text: String,
    pub pictures: Vec<PathBuf>,
    /// Notes on lines that go with it.
    pub along: Along,
    pub at: i64,
}
impl Draft {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.pictures.is_empty() && self.along.is_empty()
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    pub prompts: Vec<Prompt>,
    pub drafts: Vec<Draft>,
}
#[derive(Clone, Debug)]
pub enum Edit {
    /// In place of the prompt with that name, if one is given.
    Keep(Prompt, Option<String>),
    Drop(String),
    Aside(Draft),
    Take(Draft),
}

/// A name as it is typed behind "/": one word that is not a path.
pub fn word(name: &str) -> String {
    let name = clean(name);
    let apart = |c: char| c.is_whitespace() || matches!(c, '/' | '\\' | '.');
    let words: Vec<_> = name.split(apart).filter(|w| !w.is_empty()).collect();
    let name: String = words.join("-").chars().take(LETTERS).collect();
    name.trim_end_matches('-').into()
}
impl Kept {
    pub fn find(&self, name: &str) -> Option<&Prompt> {
        let name = plain(name);
        self.prompts.iter().find(|p| plain(&p.name) == name)
    }
    pub fn apply(&mut self, edit: &Edit) {
        match edit {
            Edit::Keep(prompt, old) => {
                let old = old.as_ref().map(|old| plain(old));
                let new = plain(&prompt.name);
                let goes = |p: &Prompt| Some(plain(&p.name)) == old || plain(&p.name) == new;
                self.prompts.retain(|p| !goes(p));
                self.prompts.push(prompt.clone());
                self.prompts.sort_by_cached_key(|p| plain(&p.name))
            }
            Edit::Drop(name) => {
                let name = plain(name);
                self.prompts.retain(|p| plain(&p.name) != name)
            }
            Edit::Aside(draft) => self.drafts.push(draft.clone()),
            Edit::Take(draft) => {
                if let Some(i) = self.drafts.iter().position(|d| d == draft) {
                    self.drafts.remove(i);
                }
            }
        }
    }
    /// None for something that is not such a file.
    pub fn parse(data: &[u8]) -> Option<Self> {
        let v = json::parse(data)?;
        if !v["prompts"].exists() {
            return None;
        }
        let prompts = v["prompts"].items().iter().map(|v| Prompt {
            name: word(v["name"].text()),
            text: v["text"].text().into(),
        });
        let drafts = v["drafts"].items().iter().map(|v| Draft {
            text: v["text"].text().into(),
            pictures: v["pictures"]
                .items()
                .iter()
                .map(|p| PathBuf::from(p.text()))
                .filter(|p| p.is_absolute())
                .collect(),
            along: Along::decode(&v["along"]),
            at: v["at"].number().unwrap_or(0),
        });
        Some(Self {
            prompts: prompts.filter(|p| !p.name.is_empty()).collect(),
            drafts: drafts.filter(|d| !d.is_empty()).collect(),
        })
    }
    pub fn encode(&self) -> String {
        let prompts = self.prompts.iter();
        let prompts =
            prompts.map(|p| format!(r#"{{"name":{},"text":{}}}"#, quote(&p.name), quote(&p.text)));
        let drafts = self.drafts.iter().map(|d| {
            let pictures = d.pictures.iter().map(|p| quote(&p.to_string_lossy()));
            let pictures = pictures.collect::<Vec<_>>().join(",");
            let text = quote(&d.text);
            let along = match d.along.is_empty() {
                true => String::new(),
                false => format!(r#","along":{}"#, d.along.encode()),
            };
            let at = d.at;
            format!(r#"{{"text":{text},"pictures":[{pictures}]{along},"at":{at}}}"#)
        });
        format!(
            r#"{{"prompts":[{}],"drafts":[{}]}}"#,
            prompts.collect::<Vec<_>>().join(","),
            drafts.collect::<Vec<_>>().join(",")
        )
    }
}

/// What stands in the file, None when there is none yet.
pub fn text(home: &Path) -> io::Result<Option<Vec<u8>>> {
    shared::text(&home.join(NAME))
}
pub(crate) fn read_in(home: &Path) -> Result<Kept, String> {
    match text(home).map_err(|e| format!("{NAME} okunamadı. {e}"))? {
        Some(text) => Kept::parse(&text).ok_or_else(|| {
            format!("{NAME} bozuk. Huddlemux bu dosyaya dokunmaz, düzelt ya da taşı.")
        }),
        None => Ok(Kept::default()),
    }
}
pub fn read() -> Result<Kept, String> {
    read_in(&system::own()?)
}
/// Changes the file and gives what stands in it now. None: this run keeps nothing.
pub fn store(edit: &Edit) -> Result<Option<Kept>, String> {
    if !keeps() {
        return Ok(None);
    }
    store_in(&system::own()?, edit).map(Some)
}
pub fn store_in(home: &Path, edit: &Edit) -> Result<Kept, String> {
    change_in(home, |kept| kept.apply(edit))
}
/// Changes what the file says at this moment.
pub fn change_in(home: &Path, does: impl FnOnce(&mut Kept)) -> Result<Kept, String> {
    system::private(home).map_err(|e| e.to_string())?;
    let _lock = hold(home, "desktop-shelf")?;
    let mut kept = read_in(home)?;
    does(&mut kept);
    system::atomic(&home.join(NAME), kept.encode().as_bytes()).map_err(|e| e.to_string())?;
    Ok(kept)
}
