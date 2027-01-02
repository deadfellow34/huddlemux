//! Each thing that a window can ask for, made ready to run on a thread.
use super::{BAD, Outcome, Path, PathBuf, Plan, Shared, Work, open};
use crate::{
    catalog::Catalog,
    chat::Chat,
    git::{
        log::{self, Query},
        message,
        request::{self, Check, Draft, Gh, Kind, Known, Spot, Trouble},
        wire::{
            self,
            errand::{self, Face, Lying},
        },
        write::{
            Aside, Commit, Connect, Discard, Done, Failure, Fetch, Finish, GiveUp, Land, Merge,
            Pull, Push, PutAside, Source, pull_request_page, told_away,
        },
    },
    index::Index,
    json::{Value, quote},
};
use std::sync::atomic::AtomicBool;

/// Commits of one page of a search.
const PAGE: usize = 60;
const LEFT: &str = "Kenardaki değişiklikler artık yok. Listeyi yenile.";
const NOTHING: &str = "Geri getirilecek bir şey yok.";
/// Without the program there, the page of the site opens instead.
const NO_GH: &str = "Uzak bilgisayarda gh yok. Kur, sonra gh auth login ile giriş yap.";
const LOGIN: &str = "Uzak bilgisayarda gh ile GitHub’a giriş yapılmamış. O bilgisayarın terminalinde gh auth login çalıştır, sonra tekrar dene.";

fn some(v: &Value) -> Option<String> {
    Some(v.text().to_owned()).filter(|text| !text.is_empty())
}
fn told(done: Result<Done, Failure>) -> Outcome {
    let away = |why: Failure| Failure {
        message: told_away(&why.message),
        ..why
    };
    done.map(|done| errand::done(&done)).map_err(away)
}
/// What a yes would do, with the code that says it.
fn asked<T>(shared: &Shared, plan: Result<T, String>, keep: impl FnOnce(T) -> Plan) -> Outcome
where
    for<'a> &'a T: Into<Face>,
{
    let plan = plan?;
    let face = Into::<Face>::into(&plan).write();
    let code = shared.keep(keep(plan))?;
    Ok(format!(r#"{face},"code":{}}}"#, quote(&code)))
}

pub(super) fn work(v: &Value, dir: &Path, shared: &Shared) -> Result<Work, String> {
    let (dir, shared) = (dir.to_owned(), shared.clone());
    let what = v["what"].text();
    Ok(match what {
        "fetch" => Box::new(move |r, c| told(Fetch::prepare(&dir)?.run(r, c))),
        "pull" => Box::new(move |r, c| told(Pull::prepare(&dir)?.run(r, c))),
        "finish" => Box::new(move |r, c| told(Finish::prepare(&dir)?.run(r, c))),
        "tie" => {
            let address = v["address"].text().to_owned();
            Box::new(move |r, c| told(Connect::prepare(&dir, &address)?.run(r, c)))
        }
        "commit" | "review" => commit(v, dir)?,
        "last" => Box::new(move |_, _| {
            let (oid, message) = Commit::last(&dir)?;
            Ok(format!(
                r#"{{"oid":{},"message":{}}}"#,
                quote(&oid),
                quote(&message)
            ))
        }),
        "state" => Box::new(move |_, _| state(&dir, &shared)),
        "past" => {
            let (query, skip) = (Query::read(v), v["skip"].number().unwrap_or_default());
            Box::new(move |_, _| Ok(wire::found(&log::search(&dir, &query, skip, PAGE)?)))
        }
        "page" => Box::new(move |_, _| {
            let page = pull_request_page(&dir).unwrap_or_default();
            Ok(format!(r#"{{"page":{}}}"#, quote(&page)))
        }),
        "return" | "forget" => lying(v, dir),
        "restore" => Box::new(move |_, _| told(restore(&dir, &shared))),
        "go" => {
            let plan = shared.take(v["code"].text())?;
            Box::new(move |r, c| told(go(plan, &dir, &shared, r, c)))
        }
        "push" | "take" | "land" | "throw" | "aside" | "quit" => plan(v, dir, shared)?,
        "suggest" | "introduce" => write(v, dir, shared)?,
        "request" | "create" | "watch" | "log" | "merge" | "let-go" => github(v, dir, shared)?,
        _ => return Err(BAD.into()),
    })
}
fn commit(v: &Value, dir: PathBuf) -> Result<Work, String> {
    let (message, paths) = (v["message"].text().to_owned(), errand::names_of(v));
    let parts = errand::parts_of(v).ok_or(BAD)?;
    let (branch, amend) = (some(&v["branch"]), some(&v["amend"]));
    let review = v["review"].exists().then(|| v["review"].text().to_owned());
    let looks = v["what"].text() == "review";
    let on = v["on"].exists().then(|| v["on"].text().to_owned());
    Ok(Box::new(move |report, cancel| {
        let commit = match amend {
            Some(oid) => Commit::amend(&dir, &oid, &message, &paths)?,
            None => Commit::prepare(&dir, &message, &paths, branch.as_deref())?,
        };
        let commit = commit.on(on.as_deref())?.with(&parts)?;
        if looks {
            // Exactly the lines that the commit would have, for whoever reads them before.
            let (patch, cut) = commit.review()?;
            return Ok(format!(r#"{{"patch":{},"cut":{cut}}}"#, quote(&patch)));
        }
        told(commit.run_reviewed(review.as_deref(), report, cancel))
    }))
}
/// What lies aside, and what comes back next of all that was thrown away.
fn state(dir: &Path, shared: &Shared) -> Outcome {
    let aside = Aside::find(dir)?.map(|aside| Lying::from(&aside).write());
    let bin = open(&shared.bin);
    let last = bin.thrown.get(dir).and_then(|all| all.last());
    Ok(format!(
        r#"{{"aside":{},"bin":{}}}"#,
        aside.unwrap_or("null".into()),
        quote(&last.map(|t| t.title()).unwrap_or_default())
    ))
}
/// Only what the window has shown, and nothing that came on top of it since.
fn lying(v: &Value, dir: PathBuf) -> Work {
    let (id, back) = (v["lying"].text().to_owned(), v["what"].text() == "return");
    Box::new(move |report, cancel| {
        let aside = Aside::find(&dir)?.filter(|aside| aside.id() == id);
        let aside = aside.ok_or(LEFT)?;
        told(match back {
            true => aside.run(report, cancel),
            false => aside.forget().map_err(Failure::from),
        })
    })
}
fn restore(dir: &Path, shared: &Shared) -> Result<Done, Failure> {
    let mut bin = open(&shared.bin);
    let thrown = bin.thrown.get_mut(dir).and_then(Vec::pop).ok_or(NOTHING)?;
    let (done, rest) = thrown.bring_back(bin.store()?);
    if let Some(rest) = rest {
        bin.put(dir, rest)
    }
    done
}
fn plan(v: &Value, dir: PathBuf, shared: Shared) -> Result<Work, String> {
    Ok(match v["what"].text() {
        "push" => Box::new(move |_, _| asked(&shared, Push::prepare(&dir), Plan::Push)),
        "take" => {
            let from = match v["from"].text() {
                "main" => Source::Main,
                "upstream" => Source::Upstream,
                "branch" => Source::Branch(v["name"].text().into()),
                _ => return Err(BAD.into()),
            };
            Box::new(move |_, _| asked(&shared, Merge::prepare(&dir, from), Plan::Take))
        }
        "land" => Box::new(move |_, _| asked(&shared, Land::prepare(&dir), Plan::Land)),
        "throw" => {
            let paths = errand::names_of(v);
            Box::new(move |_, _| {
                let discard = {
                    let mut bin = open(&shared.bin);
                    Discard::prepare(bin.store()?, &dir, &paths)
                };
                asked(&shared, discard, Plan::Throw)
            })
        }
        "aside" => Box::new(move |_, _| asked(&shared, PutAside::prepare(&dir), Plan::Aside)),
        _ => Box::new(move |_, _| asked(&shared, GiveUp::prepare(&dir), Plan::Quit)),
    })
}
/// Somebody has said yes to it.
fn go(
    plan: Plan,
    dir: &Path,
    shared: &Shared,
    report: &mut dyn FnMut(super::Step),
    cancel: &AtomicBool,
) -> Result<Done, Failure> {
    match plan {
        Plan::Push(push) => push.run(report, cancel),
        Plan::Take(merge) => merge.run(report, cancel),
        Plan::Land(land) => land.run(report, cancel),
        Plan::Aside(aside) => aside.run(report, cancel),
        Plan::Quit(quit) => quit.run(report, cancel),
        Plan::Throw(discard) => {
            let mut bin = open(&shared.bin);
            let (mut done, thrown) = discard.run(bin.store()?)?;
            bin.put(dir, thrown);
            done.message
                .push_str(" Bağlantı kapanana kadar geri getirebilirsin.");
            Ok(done)
        }
    }
}

/// An assistant of this computer writes a message, or the text of a pull request.
fn write(v: &Value, dir: PathBuf, shared: Shared) -> Result<Work, String> {
    let connection = super::super::connection(v["provider"].text())?;
    let account = super::super::accounts::of(v)?;
    let since = match v["what"].text() {
        "introduce" => Some(v["since"].text().to_owned()),
        _ => None,
    };
    let (paths, parts) = (errand::names_of(v), errand::parts_of(v).ok_or(BAD)?);
    Ok(Box::new(move |_, cancel| {
        let provider = connection.provider();
        let catalog = Catalog::load(&Index::new()?);
        let chat = Chat::at(connection, dir.clone(), None)?;
        let wish = message::Request {
            model: message::model(&catalog, &chat, provider),
            dir,
            paths,
            parts,
            provider,
            account,
        };
        let words = (shared.tools.writer)(&wish, since.as_deref(), cancel);
        Ok(errand::suggestion(&words))
    }))
}

/// A question to GitHub. Its trouble is an answer as well: the window says what to do.
type Ask = Box<dyn FnOnce(&Gh, &Path, &AtomicBool) -> Result<String, Trouble> + Send>;
fn github(v: &Value, dir: PathBuf, shared: Shared) -> Result<Work, String> {
    let what = v["what"].text();
    if what == "request" {
        return Ok(Box::new(move |_, cancel| {
            // A remote elsewhere has a page of its own.
            let gh = (shared.tools.gh)(&dir).filter(|_| !matches!(Spot::find(&dir), Ok(None)));
            let Some(gh) = gh else {
                let page = pull_request_page(&dir).unwrap_or_default();
                return Ok(format!(r#"{{"page":{}}}"#, quote(&page)));
            };
            Ok(match request::look(&gh, &dir, cancel) {
                Ok(known) => {
                    shared.at_home(&dir, request::home_of(&known));
                    let (brought, why) = match request::brought(&dir) {
                        Ok(brought) => (brought.write(), String::new()),
                        Err(why) => ("null".into(), why),
                    };
                    let known = known.write();
                    format!(
                        r#"{{"known":{known},"brought":{brought},"why":{}}}"#,
                        quote(&why)
                    )
                }
                Err(why) => trouble(why),
            })
        }));
    }
    let known = Known::read(&v["known"]).ok_or(BAD)?;
    // `create` looks at the folder itself.
    let home = (what != "create").then(|| request::home_of(&known));
    let ask = question(v, known)?;
    Ok(Box::new(move |_, cancel| {
        let gh = (shared.tools.gh)(&dir);
        let answer = gh.ok_or_else(|| NO_GH.into());
        let answer = answer.and_then(|gh| {
            if let Some(home) = home {
                belongs(&gh, &dir, home, &shared, cancel)?
            }
            ask(&gh, &dir, cancel)
        });
        Ok(answer.unwrap_or_else(trouble))
    }))
}
/// The names come from the window. Only the repository that the open folder is from is meant,
/// not every one that the login of this computer can see.
fn belongs(
    gh: &Gh,
    dir: &Path,
    home: request::Home,
    shared: &Shared,
    cancel: &AtomicBool,
) -> Result<(), Trouble> {
    if shared.is_home(dir, &home) {
        return Ok(());
    }
    if request::home(gh, dir, cancel)? != home {
        return Err("Bu pull request açık klasörün deposunda değil.".into());
    }
    shared.at_home(dir, home);
    Ok(())
}
fn trouble(mut why: Trouble) -> String {
    if why.login {
        why.words = LOGIN.into()
    }
    why.write()
}
fn question(v: &Value, known: Known) -> Result<Ask, String> {
    Ok(match v["what"].text() {
        "watch" => Box::new(move |gh, dir, c| {
            let seen = request::seen(gh, &known, c)?.write();
            // Whether an assistant in this folder would work on it.
            let here = request::stands(dir, &known);
            Ok(format!(r#"{{"seen":{seen},"here":{here}}}"#))
        }),
        "create" => {
            let draft = Draft {
                title: v["title"].text().into(),
                text: v["text"].text().into(),
                base: v["base"].text().into(),
                draft: v["draft"].yes(),
            };
            Box::new(move |gh, dir, c| {
                let known = request::create(gh, dir, &known, &draft, c)?;
                Ok(format!(r#"{{"known":{}}}"#, known.write()))
            })
        }
        "log" => {
            let check = Check::read(&v["check"]).ok_or(BAD)?;
            // With its words around it, or alone for the guard.
            let whole = v["whole"].yes();
            Box::new(move |gh, _, c| {
                let text = match whole {
                    true => request::report(Some(gh), &known, &check, c),
                    false => request::log(gh, &known, &check, c),
                };
                Ok(format!(r#"{{"text":{}}}"#, quote(&text)))
            })
        }
        "merge" => {
            let kind = Kind::read(v["kind"].text()).ok_or(BAD)?;
            let head = v["head"].text().to_owned();
            Box::new(move |gh, _, c| {
                request::combine(gh, &known, (kind, &head), c).map(|()| "{}".into())
            })
        }
        _ => Box::new(move |gh, _, c| request::let_go(gh, &known, c).map(|()| "{}".into())),
    })
}
