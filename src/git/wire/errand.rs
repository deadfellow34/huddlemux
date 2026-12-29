//! What a write to a repository would do and how it went, for a window that is on another
//! computer. All that was read is untrusted: it goes into sentences and is never run.
use super::{OPERATIONS, id, named, word};
use crate::{
    git::{
        message::{self, Suggestion},
        status::Operation,
        write::{
            Aside, Discard, Done, Failure, Fate, GiveUp, Land, Merge, Part, Phase, Push, PutAside,
            Step,
        },
    },
    json::{Value, quote},
    model::clean,
};

/// So many names travel for a question. It says how many there are.
const NAMED: usize = 200;
/// Letters of one name, sentence or line.
const LONG: usize = 1000;
/// Files of one commit, and blocks of one file.
const FILES: usize = 20_000;
/// Letters of what Git and the hooks printed.
const OUTPUT: usize = 64 * 1024;
const FATES: [(Fate, &str); 4] = [
    (Fate::Old, "old"),
    (Fate::Gone, "gone"),
    (Fate::Back, "back"),
    (Fate::Name, "name"),
];

/// What the question before a write shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Face {
    Push {
        to: String,
        address: String,
        first: bool,
        default: bool,
        commits: Vec<String>,
        total: u32,
    },
    Take {
        from: String,
        to: String,
        /// The branch only moves on.
        ahead: bool,
        commits: Vec<String>,
        total: u32,
    },
    Land {
        from: String,
        to: String,
        /// The folder that has the main branch open.
        home: Option<String>,
        commits: Vec<String>,
        total: u32,
    },
    Throw {
        files: Vec<(String, Fate)>,
        total: usize,
        /// All of them are new, so they are deleted.
        new: bool,
    },
    Aside {
        files: Vec<String>,
        total: usize,
        /// The branch that opens afterwards, and the files in its way.
        target: Option<(String, Vec<String>)>,
    },
    /// What lies aside is deleted.
    Forget { files: Vec<String>, total: usize },
    Quit {
        operation: Operation,
        files: Vec<String>,
    },
}
impl From<&Lying> for Face {
    fn from(l: &Lying) -> Self {
        Self::Forget {
            files: l.files.clone(),
            total: l.total,
        }
    }
}
impl From<&Push> for Face {
    fn from(p: &Push) -> Self {
        Self::Push {
            to: p.destination.clone(),
            address: p.address.clone(),
            first: p.first,
            default: p.default,
            commits: p.commits.clone(),
            total: p.total,
        }
    }
}
impl From<&Merge> for Face {
    fn from(m: &Merge) -> Self {
        Self::Take {
            from: m.name.clone(),
            to: clean(&m.branch),
            ahead: m.moves_on(),
            commits: m.commits.clone(),
            total: m.total,
        }
    }
}
impl From<&Land> for Face {
    fn from(l: &Land) -> Self {
        Self::Land {
            from: clean(&l.branch),
            to: l.main.clone(),
            home: l.home.as_ref().map(|dir| clean(&dir.to_string_lossy())),
            commits: l.commits.clone(),
            total: l.total,
        }
    }
}
impl From<&Discard> for Face {
    fn from(d: &Discard) -> Self {
        let all: Vec<_> = d.files().collect();
        Self::Throw {
            total: all.len(),
            new: all.iter().all(|(_, fate)| *fate == Fate::Gone),
            files: (all.iter().take(NAMED))
                .map(|(path, fate)| (clean(path), *fate))
                .collect(),
        }
    }
}
impl From<&PutAside> for Face {
    fn from(p: &PutAside) -> Self {
        let (files, total) = p.files();
        Self::Aside {
            files: files.to_vec(),
            total,
            target: (p.target()).map(|(branch, stops)| (clean(branch), stops.to_vec())),
        }
    }
}
impl From<&GiveUp> for Face {
    fn from(g: &GiveUp) -> Self {
        Self::Quit {
            operation: g.operation,
            files: g.files().take(NAMED).map(clean).collect(),
        }
    }
}

fn list(all: &[String]) -> String {
    let all: Vec<_> = all.iter().take(NAMED).map(|one| quote(one)).collect();
    format!("[{}]", all.join(","))
}
fn short(v: &Value) -> String {
    clean(v.text()).chars().take(LONG).collect()
}
fn names(v: &Value) -> Vec<String> {
    v.items().iter().take(NAMED).map(short).collect()
}
impl Face {
    /// The object without its last bracket, so that more can follow.
    pub fn write(&self) -> String {
        match self {
            Self::Push {
                to,
                address,
                first,
                default,
                commits,
                total,
            } => format!(
                r#"{{"face":"push","to":{},"address":{},"first":{first},"default":{default},"commits":{},"total":{total}"#,
                quote(to),
                quote(address),
                list(commits)
            ),
            Self::Take {
                from,
                to,
                ahead,
                commits,
                total,
            } => format!(
                r#"{{"face":"take","from":{},"to":{},"ahead":{ahead},"commits":{},"total":{total}"#,
                quote(from),
                quote(to),
                list(commits)
            ),
            Self::Land {
                from,
                to,
                home,
                commits,
                total,
            } => format!(
                r#"{{"face":"land","from":{},"to":{},"home":{},"commits":{},"total":{total}"#,
                quote(from),
                quote(to),
                quote(home.as_deref().unwrap_or_default()),
                list(commits)
            ),
            Self::Throw { files, total, new } => {
                let files: Vec<_> = files.iter().take(NAMED).map(fate).collect();
                format!(
                    r#"{{"face":"throw","files":[{}],"total":{total},"new":{new}"#,
                    files.join(",")
                )
            }
            Self::Aside {
                files,
                total,
                target,
            } => {
                let (branch, stops) = target.as_ref().map_or(("", &[][..]), |(b, s)| (b, s));
                format!(
                    r#"{{"face":"aside","files":{},"total":{total},"branch":{},"stops":{}"#,
                    list(files),
                    quote(branch),
                    list(stops)
                )
            }
            Self::Forget { files, total } => format!(
                r#"{{"face":"forget","files":{},"total":{total}"#,
                list(files)
            ),
            Self::Quit { operation, files } => format!(
                r#"{{"face":"quit","operation":{},"files":{}"#,
                quote(word(&OPERATIONS, *operation).unwrap_or_default()),
                list(files)
            ),
        }
    }
    pub fn read(v: &Value) -> Option<Self> {
        let commits = || names(&v["commits"]);
        let total = v["total"].number::<u32>();
        Some(match v["face"].text() {
            "push" => Self::Push {
                to: short(&v["to"]),
                address: short(&v["address"]),
                first: v["first"].yes(),
                default: v["default"].yes(),
                commits: commits(),
                total: total?,
            },
            "take" => Self::Take {
                from: short(&v["from"]),
                to: short(&v["to"]),
                ahead: v["ahead"].yes(),
                commits: commits(),
                total: total?,
            },
            "land" => Self::Land {
                from: short(&v["from"]),
                to: short(&v["to"]),
                home: Some(short(&v["home"])).filter(|dir| !dir.is_empty()),
                commits: commits(),
                total: total?,
            },
            "throw" => Self::Throw {
                files: (v["files"].items().iter().take(NAMED))
                    .filter_map(|v| Some((short(&v["path"]), named(&FATES, v["fate"].text())?)))
                    .collect(),
                total: total? as usize,
                new: v["new"].yes(),
            },
            "aside" => Self::Aside {
                files: names(&v["files"]),
                total: total? as usize,
                target: Some((short(&v["branch"]), names(&v["stops"])))
                    .filter(|(branch, _)| !branch.is_empty()),
            },
            "forget" => Self::Forget {
                files: names(&v["files"]),
                total: total? as usize,
            },
            "quit" => Self::Quit {
                operation: named(&OPERATIONS, v["operation"].text())?,
                files: names(&v["files"]),
            },
            _ => return None,
        })
    }
}
fn fate((path, fate): &(String, Fate)) -> String {
    let fate = word(&FATES, *fate).unwrap_or_default();
    format!(r#"{{"path":{},"fate":"{fate}"}}"#, quote(path))
}

/// What lies aside there, as the page tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lying {
    /// The commit in which Git keeps it. It is asked for again before anything happens to it.
    pub id: String,
    pub branch: String,
    pub files: Vec<String>,
    pub total: usize,
    pub more: usize,
}
impl From<&Aside> for Lying {
    fn from(a: &Aside) -> Self {
        Self {
            id: a.id().into(),
            branch: clean(&a.branch),
            files: a.files.clone(),
            total: a.total,
            more: a.more,
        }
    }
}
impl Lying {
    pub fn write(&self) -> String {
        format!(
            r#"{{"id":{},"branch":{},"files":{},"total":{},"more":{}}}"#,
            quote(&self.id),
            quote(&self.branch),
            list(&self.files),
            self.total,
            self.more
        )
    }
    pub fn read(v: &Value) -> Option<Self> {
        let name = v["id"].text();
        id(name).then(|| Self {
            id: name.into(),
            branch: short(&v["branch"]),
            files: names(&v["files"]),
            total: v["total"].number().unwrap_or_default(),
            more: v["more"].number().unwrap_or_default(),
        })
    }
}

/// What goes on there right now.
pub fn step(step: &Step) -> String {
    let phase = match &step.phase {
        Phase::Prepare => "prepare",
        Phase::Hook(name) => &format!("hook:{name}"),
        Phase::Sign => "sign",
        Phase::Commit => "commit",
        Phase::Push => "push",
        Phase::Fetch => "fetch",
        Phase::Update => "update",
    };
    format!(
        r#"{{"phase":{},"line":{}}}"#,
        quote(phase),
        quote(&step.line)
    )
}
pub fn read_step(v: &Value) -> Option<Step> {
    let phase = match v["phase"].text() {
        "prepare" => Phase::Prepare,
        "sign" => Phase::Sign,
        "commit" => Phase::Commit,
        "push" => Phase::Push,
        "fetch" => Phase::Fetch,
        "update" => Phase::Update,
        other => {
            let name = other.strip_prefix("hook:")?;
            Phase::Hook(clean(name).chars().take(60).collect())
        }
    };
    Some(Step {
        phase,
        line: short(&v["line"]),
    })
}
/// The end of a long output. Its beginning says less.
fn end(output: &str) -> &str {
    let mut from = output.len().saturating_sub(OUTPUT);
    while !output.is_char_boundary(from) {
        from += 1
    }
    &output[from..]
}
pub fn done(done: &Done) -> String {
    format!(
        r#"{{"message":{},"output":{},"halted":{}}}"#,
        quote(&done.message),
        quote(end(&done.output)),
        done.halted
    )
}
pub fn failure(failure: &Failure) -> String {
    format!(
        r#"{{"message":{},"output":{}}}"#,
        quote(&failure.message),
        quote(end(&failure.output))
    )
}
/// Several lines stay several lines.
fn lines(v: &Value, most: usize) -> String {
    let text = crate::model::safe(v.text());
    text.chars().take(most).collect()
}
pub fn read_done(v: &Value) -> Done {
    Done {
        message: lines(&v["message"], LONG * 4),
        output: lines(&v["output"], OUTPUT),
        halted: v["halted"].yes(),
    }
}
pub fn read_failure(v: &Value) -> Failure {
    Failure {
        message: lines(&v["message"], LONG * 4),
        output: lines(&v["output"], OUTPUT),
    }
}

/// The fields of a request about these files, of which only some blocks may be meant.
pub fn files(paths: &[String], parts: &[Part]) -> String {
    let part = |p: &Part| {
        let blocks: Vec<_> = p.blocks.iter().map(usize::to_string).collect();
        // JSON numbers of this size are not the same everywhere.
        format!(
            r#"{{"path":{},"stamp":"{}","blocks":[{}]}}"#,
            quote(&p.path),
            p.stamp,
            blocks.join(",")
        )
    };
    let paths: Vec<_> = paths.iter().map(|p| quote(p)).collect();
    let parts: Vec<_> = parts.iter().map(part).collect();
    format!(
        r#""paths":[{}],"parts":[{}]"#,
        paths.join(","),
        parts.join(",")
    )
}
pub fn names_of(v: &Value) -> Vec<String> {
    let names = v["paths"].items().iter().take(FILES);
    let names = names.map(|p| p.text().to_owned());
    names.filter(|p| !p.is_empty()).collect()
}
/// None: a part of a file is not told whole.
pub fn parts_of(v: &Value) -> Option<Vec<Part>> {
    let part = |v: &Value| {
        let blocks = v["blocks"].items().iter().take(FILES);
        Some(Part {
            path: v["path"].text().into(),
            blocks: blocks.map(|b| b.number()).collect::<Option<_>>()?,
            stamp: v["stamp"].text().parse().ok()?,
        })
    };
    v["parts"].items().iter().take(FILES).map(part).collect()
}
/// What an assistant has written, or why it has not.
pub fn suggestion(words: &Result<Suggestion, message::Failure>) -> String {
    match words {
        Ok(words) => format!(
            r#"{{"subject":{},"body":{},"note":{},"stamp":"{}"}}"#,
            quote(&words.subject),
            quote(&words.body),
            quote(&words.note),
            words.stamp
        ),
        Err(why) => format!(
            r#"{{"unable":{},"assistant":{}}}"#,
            quote(&why.words),
            why.assistant
        ),
    }
}
pub fn read_suggestion(v: &Value) -> Result<Suggestion, message::Failure> {
    match v["unable"].exists() {
        true => Err(message::Failure {
            words: short(&v["unable"]),
            assistant: v["assistant"].yes(),
        }),
        false => Ok(Suggestion {
            subject: short(&v["subject"]),
            body: lines(&v["body"], OUTPUT),
            note: short(&v["note"]),
            stamp: v["stamp"].text().parse().unwrap_or_default(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json;

    fn back(face: &Face) -> Option<Face> {
        let text = format!("{}}}", face.write());
        Face::read(&json::parse(text.as_bytes()).unwrap())
    }

    #[test]
    fn every_question_arrives_as_it_was_asked() {
        let commits = vec!["İlk \"iş\"".to_owned()];
        let all = [
            Face::Push {
                to: "origin/iş".into(),
                address: "https://ornek.test/a".into(),
                first: true,
                default: false,
                commits: commits.clone(),
                total: 70,
            },
            Face::Take {
                from: "main".into(),
                to: "iş".into(),
                ahead: true,
                commits: commits.clone(),
                total: 1,
            },
            Face::Land {
                from: "iş".into(),
                to: "main".into(),
                home: None,
                commits,
                total: 2,
            },
            Face::Throw {
                files: vec![("a.txt".into(), Fate::Old), ("b".into(), Fate::Gone)],
                total: 900,
                new: false,
            },
            Face::Aside {
                files: vec!["a.txt".into()],
                total: 1,
                target: Some(("main".into(), vec!["a.txt".into()])),
            },
            Face::Forget {
                files: vec!["a.txt".into()],
                total: 3,
            },
            Face::Quit {
                operation: Operation::Merge,
                files: vec!["a.txt".into()],
            },
        ];
        for face in &all {
            assert_eq!(back(face).as_ref(), Some(face))
        }
    }
    #[test]
    fn files_and_their_blocks_arrive_as_they_were_chosen() {
        let part = Part {
            path: "a \"b\".txt".into(),
            blocks: [0, 2].into(),
            stamp: u64::MAX,
        };
        let paths = vec![part.path.clone(), "c".into()];
        let text = format!("{{{}}}", files(&paths, std::slice::from_ref(&part)));
        let v = json::parse(text.as_bytes()).unwrap();
        assert_eq!((names_of(&v), parts_of(&v)), (paths, Some(vec![part])));
        let odd = r#"{"parts":[{"path":"a","blocks":[-1],"stamp":"1"}]}"#;
        assert_eq!(parts_of(&json::parse(odd.as_bytes()).unwrap()), None);
    }
    #[test]
    fn what_makes_no_sense_is_no_question() {
        for odd in [
            r#"{"face":"push","to":"x"}"#,
            r#"{"face":"yeni","total":1}"#,
            r#"{"face":"quit","operation":"?"}"#,
            "{}",
        ] {
            assert_eq!(Face::read(&json::parse(odd.as_bytes()).unwrap()), None)
        }
        let odd = r#"{"id":"--exec=x","total":1}"#;
        assert_eq!(Lying::read(&json::parse(odd.as_bytes()).unwrap()), None);
    }
    #[test]
    fn a_step_and_an_end_keep_their_words() {
        for phase in [Phase::Hook("pre-commit".into()), Phase::Push, Phase::Update] {
            let one = Step {
                phase,
                line: "10 % \"bitti\"".into(),
            };
            let text = step(&one);
            assert_eq!(read_step(&json::parse(text.as_bytes()).unwrap()), Some(one));
        }
        let one = Done {
            message: "Bitti.\nİki satır".into(),
            output: format!("{}son", "ş".repeat(OUTPUT)),
            halted: true,
        };
        let text = done(&one);
        let read = read_done(&json::parse(text.as_bytes()).unwrap());
        assert_eq!((read.message, read.halted), (one.message, true));
        assert!(read.output.ends_with("son") && read.output.len() <= OUTPUT);
    }
}
