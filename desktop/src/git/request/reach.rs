//! The way to GitHub: through its program on this computer, or on the one that has the
//! repository.
use super::{Finder, Found};
use crate::ssh::errands::Wire;
use huddlemux_core::{
    git::{
        request::{self, Brought, Check, Draft, Gh, Kind, Known, Seen, Spot, Trouble},
        write::pull_request_page,
    },
    json::{self, Value},
};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
};

const ODD: &str = "Uzak bilgisayar anlaşılmayan bir yanıt verdi. Yeniden dene.";
const GONE: &str = "gh artık yerinde değil. Yeniden kur, sonra tekrar dene.";

#[derive(Clone)]
pub(super) enum Reach {
    Here(Arc<Finder>, PathBuf),
    There(Wire),
}
impl Reach {
    fn gh(&self) -> Result<Gh, Trouble> {
        match self {
            Self::Here(find, dir) => find(dir).ok_or_else(|| GONE.into()),
            Self::There(_) => Err(ODD.into()),
        }
    }
    pub fn look(&self, cancel: &AtomicBool) -> Result<Found, Trouble> {
        let wire = match self {
            Self::There(wire) => wire,
            Self::Here(find, dir) => {
                let gh = find(dir).filter(|_| !matches!(Spot::find(dir), Ok(None)));
                let Some(gh) = gh else {
                    return Ok(Found::Web(pull_request_page(dir)));
                };
                let known = request::look(&gh, dir, cancel)?;
                return Ok(Found::Known(known.into(), request::brought(dir)));
            }
        };
        ask(wire, json!({"what":"request"}), cancel, |v| {
            if !v["known"].exists() {
                let page = Some(v["page"].text()).filter(|page| page.starts_with("https://"));
                return Some(Found::Web(page.map(Into::into)));
            }
            let brought = Brought::read(&v["brought"]);
            let why = huddlemux_core::model::clean(v["why"].text());
            let brought = match v["brought"]["total"].exists() {
                true => Ok(brought),
                false => Err(why),
            };
            Some(Found::Known(Known::read(&v["known"])?.into(), brought))
        })
    }
    pub fn create(
        &self,
        known: &Known,
        draft: &Draft,
        cancel: &AtomicBool,
    ) -> Result<Box<Known>, Trouble> {
        match self {
            Self::Here(_, dir) => {
                request::create(&self.gh()?, dir, known, draft, cancel).map(Box::new)
            }
            Self::There(wire) => {
                let sent = json!({"what":"create","known":plain(&known.write()),
                    "title":draft.title,"text":draft.text,"base":draft.base,"draft":draft.draft});
                ask(wire, sent, cancel, |v| {
                    Known::read(&v["known"]).map(Box::new)
                })
            }
        }
    }
    /// The log of a check with words around it, for a message that the user still reads.
    pub fn report(&self, known: &Known, check: &Check, cancel: &AtomicBool) -> String {
        match self {
            Self::Here(find, dir) => request::report(find(dir).as_ref(), known, check, cancel),
            Self::There(wire) => {
                let told = there_log(wire, (known, check), true, cancel);
                told.unwrap_or_else(|why| why.words)
            }
        }
    }
    /// The log alone. Empty when nobody could read it.
    pub fn log(&self, known: &Known, check: &Check, cancel: &AtomicBool) -> String {
        let told = match self {
            Self::Here(..) => self.gh().map(|gh| request::log(&gh, known, check, cancel)),
            Self::There(wire) => there_log(wire, (known, check), false, cancel),
        };
        told.unwrap_or_default()
    }
    /// What GitHub says now, and whether the branch is the one that is open.
    pub fn seen(&self, known: &Known, cancel: &AtomicBool) -> Result<(Seen, bool), Trouble> {
        match self {
            Self::Here(_, dir) => {
                let seen = request::seen(&self.gh()?, known, cancel)?;
                Ok((seen, request::stands(dir, known)))
            }
            Self::There(wire) => {
                let sent = json!({"what":"watch","known":plain(&known.write())});
                ask(wire, sent, cancel, |v| {
                    Some((Seen::read(&v["seen"])?, v["here"].yes()))
                })
            }
        }
    }
    pub fn combine(
        &self,
        known: &Known,
        (kind, head): (Kind, &str),
        cancel: &AtomicBool,
    ) -> Result<(), Trouble> {
        match self {
            Self::Here(..) => request::combine(&self.gh()?, known, (kind, head), cancel),
            Self::There(wire) => {
                let sent = json!({"what":"merge","known":plain(&known.write()),
                    "kind":kind.name(),"head":head});
                ask(wire, sent, cancel, |_| Some(()))
            }
        }
    }
    pub fn let_go(&self, known: &Known, cancel: &AtomicBool) -> Result<(), Trouble> {
        match self {
            Self::Here(..) => request::let_go(&self.gh()?, known, cancel),
            Self::There(wire) => {
                let sent = json!({"what":"let-go","known":plain(&known.write())});
                ask(wire, sent, cancel, |_| Some(()))
            }
        }
    }
}
/// JSON of the core in that of the window.
fn plain(text: &str) -> serde_json::Value {
    serde_json::from_str(text).unwrap_or_default()
}
fn there_log(
    wire: &Wire,
    (known, check): (&Known, &Check),
    whole: bool,
    cancel: &AtomicBool,
) -> Result<String, Trouble> {
    let sent = json!({"what":"log","known":plain(&known.write()),
        "check":plain(&check.write()),"whole":whole});
    ask(wire, sent, cancel, |v| {
        Some(huddlemux_core::model::safe(v["text"].text()))
    })
}
fn ask<T>(
    wire: &Wire,
    sent: serde_json::Value,
    cancel: &AtomicBool,
    read: impl FnOnce(&Value) -> Option<T>,
) -> Result<T, Trouble> {
    let told = wire.run(sent, &mut |_| (), cancel);
    let told = told.map_err(|why| Trouble::from(why.message))?;
    let v = json::parse(told.as_bytes()).ok_or(ODD)?;
    match Trouble::read(&v) {
        Some(trouble) => Err(trouble),
        None => read(&v).ok_or_else(|| ODD.into()),
    }
}
