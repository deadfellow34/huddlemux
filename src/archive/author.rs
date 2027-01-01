//! Who wrote a line: the commit that Git knows, and the chat whose assistant put these words
//! into the file. The logs of the chats tell the second, so a line without a commit has an
//! author too.
use super::{deeds::crew, lines};
use crate::{
    chat::{Chat, logged},
    git,
    index::Index,
    json::{self, Value, quote},
    model::{Provider, clean},
    remote::chats_of,
};
use std::{
    fs::{self, File},
    io::BufReader,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The word in the answer to hello, and that of the request.
pub const FEATURE: &str = "author";
/// The newest chats of the project that are looked through, and how long that may take.
const CHATS: usize = 120;
const PATIENCE: Duration = Duration::from_secs(20);
/// Fewer letters stand in many lines.
const LEAST: usize = 6;
const FILE: u64 = 8 * 1024 * 1024;
const RECORD: usize = 4 * 1024 * 1024;
/// A commit can come this long after the log has the change.
const SLACK: i64 = 60;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Author {
    pub text: String,
    pub commit: Option<Commit>,
    pub chat: Option<Wrote>,
    /// The line is too short to look for in the chats.
    pub short: bool,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Commit {
    pub id: String,
    pub name: String,
    pub at: i64,
    pub subject: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wrote {
    pub provider: String,
    pub session: String,
    pub title: String,
    pub at: i64,
}

/// `path` starts in `dir`, the folder of a project. `repo` is the repository below it that
/// the user chose, if any; Git is asked in no other one. Only chats that work in `dir` are named.
pub fn author(dir: &Path, repo: Option<&Path>, path: &str, line: usize) -> Result<Author, String> {
    let file = place(dir, path)?;
    if fs::metadata(&file).map_or(0, |m| m.len()) > FILE {
        return Err("Dosya çok büyük.".into());
    }
    let whole = fs::read(&file).map_err(|_| "Dosya okunamadı.")?;
    let whole = String::from_utf8_lossy(&whole);
    let text = line.checked_sub(1).and_then(|n| whole.lines().nth(n));
    let text = text.ok_or("Dosyada bu satır yok.")?.trim().to_owned();
    let commit = [repo, Some(dir)].into_iter().flatten().find_map(|root| {
        let root = root.canonicalize().ok()?;
        blame(&root, file.strip_prefix(&root).ok()?.to_str()?, line)
    });
    let short = text.chars().filter(|c| c.is_alphanumeric()).count() < LEAST;
    let before = commit.as_ref().map(|c| c.at + SLACK);
    let chat = if short {
        None
    } else {
        writer(dir, path, &text, before)
    };
    Ok(Author {
        text: clean(&text).chars().take(300).collect(),
        commit,
        chat,
        short,
    })
}
/// A file of this folder, also when a link leads there.
fn place(root: &Path, path: &str) -> Result<PathBuf, String> {
    const BAD: &str = "Dosya bu projede bulunamadı.";
    let own = Path::new(path);
    let plain = |c| matches!(c, std::path::Component::Normal(_));
    if path.is_empty() || !own.components().all(plain) {
        return Err(BAD.into());
    }
    let root = root.canonicalize().map_err(|_| BAD)?;
    let file = root.join(own).canonicalize().map_err(|_| BAD)?;
    let fits = file.starts_with(&root) && file.is_file();
    fits.then_some(file).ok_or_else(|| BAD.into())
}
fn blame(root: &Path, path: &str, line: usize) -> Option<Commit> {
    let told = git::blame(root, path, line).ok()?;
    let mut rows = told.lines();
    let id = rows.next()?.split(' ').next()?.to_owned();
    // Git gives a line that is in no commit an id of zeros.
    if id.bytes().all(|b| b == b'0') {
        return None;
    }
    let mut commit = Commit {
        id: id.chars().take(10).collect(),
        ..Commit::default()
    };
    for row in rows {
        match row.split_once(' ') {
            Some(("author", name)) => commit.name = clean(name),
            Some(("author-time", at)) => commit.at = at.parse().unwrap_or(0),
            Some(("summary", words)) => commit.subject = clean(words),
            _ => {}
        }
    }
    Some(commit)
}
/// The chat that wrote these words into the file last, before this moment.
fn writer(dir: &Path, path: &str, text: &str, before: Option<i64>) -> Option<Wrote> {
    let over = Instant::now() + PATIENCE;
    let mut index = Index::new().ok()?;
    index.preview();
    let all = chats_of(&index, dir);
    let mut best: Option<Wrote> = None;
    for (chat, title) in all.into_iter().take(CHATS) {
        if Instant::now() >= over {
            break;
        }
        let Some(at) = wrote(&chat, path, text, before, over) else {
            continue;
        };
        if best.as_ref().is_none_or(|b| b.at < at) {
            best = Some(Wrote {
                provider: chat.connection.provider().bin().into(),
                session: chat.id.clone().unwrap_or_default(),
                title,
                at,
            })
        }
    }
    best
}
/// When the assistant of this chat wrote the words last.
fn wrote(chat: &Chat, path: &str, text: &str, before: Option<i64>, over: Instant) -> Option<i64> {
    let log = chat.source.clone()?;
    let provider = chat.connection.provider();
    let mut logs = vec![log.clone()];
    if provider == Provider::Claude {
        logs.extend(crew(&log.with_extension("").join("subagents")))
    }
    let search = Search::new(path, text, provider == Provider::Codex);
    let times = logs.iter().filter_map(|log| search.read(log, before, over));
    times.max()
}
/// Whether both can name one file. Either can start further up in the folders.
fn same(file: &str, path: &str) -> bool {
    let file = file.trim().replace('\\', "/");
    let file = file.trim_start_matches("./");
    let ends = |long: &str, short: &str| {
        let head = long.strip_suffix(short).filter(|_| !short.is_empty());
        head.is_some_and(|head| head.is_empty() || head.ends_with('/'))
    };
    ends(file, path) || ends(path, file)
}
struct Search<'a> {
    path: &'a str,
    name: &'a str,
    text: &'a str,
    /// As a log has the words: a text in a record, and one in a text in a record.
    once: String,
    twice: String,
    codex: bool,
}
impl<'a> Search<'a> {
    fn new(path: &'a str, text: &'a str, codex: bool) -> Self {
        let inner = |s: &str| {
            let s = quote(s);
            s[1..s.len() - 1].to_owned()
        };
        let once = inner(text);
        Self {
            path,
            name: path.rsplit('/').next().unwrap_or(path),
            text,
            twice: inner(&once),
            once,
            codex,
        }
    }
    fn read(&self, log: &Path, before: Option<i64>, over: Instant) -> Option<i64> {
        let mut file = BufReader::with_capacity(1 << 20, File::open(log).ok()?);
        let (mut line, mut last) = (Vec::new(), None);
        while let Ok(Some(_)) = lines::next(&mut file, &mut line, RECORD, over) {
            let Ok(row) = std::str::from_utf8(&line) else {
                continue;
            };
            let call = if self.codex {
                "_call\""
            } else {
                "\"tool_use\""
            };
            let has = row.contains(&self.once) || row.contains(&self.twice);
            if !has || !row.contains(call) || !row.contains(self.name) {
                continue;
            }
            let Some(row) = json::parse(row.as_bytes()) else {
                continue;
            };
            let at = logged(&row);
            if self.writes(&row)
                && let Some(at) = at.filter(|at| before.is_none_or(|before| *at <= before))
            {
                last = last.max(Some(at))
            }
        }
        last
    }
    /// The record puts the words into the file. One that only reads or removes them does not.
    fn writes(&self, row: &Value<'_>) -> bool {
        if self.codex {
            let p = &row["payload"];
            let input = [p["input"].text(), p["arguments"].text()];
            return input
                .iter()
                .any(|input| self.patched(input) || self.typed(input));
        }
        row["message"]["content"].items().iter().any(|part| {
            let input = &part["input"];
            let own = same(input["file_path"].text(), self.path);
            let new = |v: &Value<'_>| {
                v["new_string"].text().contains(self.text)
                    && !v["old_string"].text().contains(self.text)
            };
            own && (input["content"].text().contains(self.text)
                || new(input)
                || input["edits"].items().iter().any(new))
                || self.typed(input["command"].text())
        })
    }
    /// A patch with the words in a line that it adds. The patch may stand in another text.
    fn patched(&self, input: &str) -> bool {
        let patch = input.replace("\\n", "\n");
        let mut own = false;
        patch.contains("*** ")
            && patch.lines().any(|line| {
                if let Some((_, file)) = line.split_once("File: ") {
                    own = same(file, self.path)
                }
                own && line
                    .strip_prefix('+')
                    .is_some_and(|l| l.contains(self.text) || l.contains(&self.once))
            })
    }
    /// A command that writes into the file.
    fn typed(&self, command: &str) -> bool {
        let writes = ["> ", ">>", "tee ", "write", "sed -i"];
        let ends = |c: char| c.is_whitespace() || "'\"`()[]{}<>|&;,=:".contains(c);
        command.split(ends).any(|word| same(word, self.path))
            && (command.contains(self.text) || command.contains(&self.once))
            && writes.iter().any(|w| command.contains(w))
            && !command.contains("*** ")
    }
}

impl Author {
    pub fn write(&self) -> String {
        let commit = self.commit.as_ref().map_or("null".into(), |c| {
            format!(
                r#"{{"id":{},"name":{},"at":{},"subject":{}}}"#,
                quote(&c.id),
                quote(&c.name),
                c.at,
                quote(&c.subject)
            )
        });
        let chat = self.chat.as_ref().map_or("null".into(), |c| {
            format!(
                r#"{{"provider":{},"session":{},"title":{},"at":{}}}"#,
                quote(&c.provider),
                quote(&c.session),
                quote(&c.title),
                c.at
            )
        });
        format!(
            r#"{{"text":{},"commit":{commit},"chat":{chat},"short":{}}}"#,
            quote(&self.text),
            self.short
        )
    }
    /// As another computer tells it.
    pub fn read(v: &Value<'_>) -> Self {
        let word = |v: &Value<'_>| clean(v.text());
        let (c, w) = (&v["commit"], &v["chat"]);
        Self {
            text: word(&v["text"]),
            commit: (!c["id"].text().is_empty()).then(|| Commit {
                id: word(&c["id"]),
                name: word(&c["name"]),
                at: c["at"].number().unwrap_or(0),
                subject: word(&c["subject"]),
            }),
            chat: (!w["session"].text().is_empty()).then(|| Wrote {
                provider: word(&w["provider"]),
                session: word(&w["session"]),
                title: word(&w["title"]),
                at: w["at"].number().unwrap_or(0),
            }),
            short: v["short"].yes(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(codex: bool, row: &str) -> bool {
        let search = Search::new("src/a.rs", "let havuz = \"iki\";", codex);
        search.writes(&json::parse(row.as_bytes()).unwrap())
    }
    #[test]
    fn only_a_call_that_puts_the_words_into_the_file_has_written_them() {
        let edit = |file: &str, old: &str, new: &str| {
            format!(
                r#"{{"message":{{"content":[{{"type":"tool_use","input":{{"file_path":{},"old_string":{},"new_string":{}}}}}]}}}}"#,
                quote(file),
                quote(old),
                quote(new)
            )
        };
        let words = "x\n    let havuz = \"iki\";\n";
        assert!(says(false, &edit("/p/src/a.rs", "x", words)));
        assert!(says(false, &edit("C:\\p\\src\\a.rs", "x", words)));
        assert!(!says(false, &edit("/p/src/b.rs", "x", words)));
        assert!(!says(false, &edit("/p/src/a.rs", words, "x")));
        assert!(
            !says(false, &edit("/p/src/a.rs", words, words)),
            "it was there"
        );
        let patch = "*** Begin Patch\n*** Update File: src/a.rs\n@@\n-eski\n+    let havuz = \"iki\";\n*** End Patch";
        let custom = format!(r#"{{"payload":{{"input":{}}}}}"#, quote(patch));
        assert!(says(true, &custom));
        let inside = format!(r#"{{"command":["apply_patch",{}]}}"#, quote(patch));
        let call = format!(r#"{{"payload":{{"arguments":{}}}}}"#, quote(&inside));
        assert!(says(true, &call));
        let gone = patch.replace("+    let", "-    let");
        assert!(!says(
            true,
            &format!(r#"{{"payload":{{"input":{}}}}}"#, quote(&gone))
        ));
        let grep = quote("grep 'let havuz = \"iki\";' src/a.rs");
        assert!(!says(true, &format!(r#"{{"payload":{{"input":{grep}}}}}"#)));
    }
    #[test]
    fn the_same_name_in_another_folder_is_another_file() {
        for file in [
            "/p/src/a/mod.rs",
            "C:\\p\\src\\a\\mod.rs",
            "./src/a/mod.rs",
            "a/mod.rs",
            "mod.rs",
        ] {
            assert!(same(file, "src/a/mod.rs"), "{file}")
        }
        for file in [
            "/p/src/b/mod.rs",
            "b/mod.rs",
            "/p/src/a/xmod.rs",
            "od.rs",
            "",
        ] {
            assert!(!same(file, "src/a/mod.rs"), "{file}")
        }
        let other =
            "*** Begin Patch\n*** Update File: src/b/mod.rs\n@@\n+let havuz = 2;\n*** End Patch";
        let search = Search::new("src/a/mod.rs", "let havuz = 2;", true);
        assert!(!search.patched(other) && search.patched(&other.replace("/b/", "/a/")));
        assert!(!search.typed("echo 'let havuz = 2;' >> src/b/mod.rs"));
        assert!(search.typed("echo 'let havuz = 2;' >>src/a/mod.rs"));
    }
    #[test]
    fn it_is_told_to_another_computer_and_no_file_outside_is_read() {
        let all = Author {
            text: "a \"b\"".into(),
            commit: Some(Commit {
                id: "abc".into(),
                name: "Deniz".into(),
                at: 5,
                subject: "İlk".into(),
            }),
            chat: Some(Wrote {
                provider: "codex".into(),
                session: "s1".into(),
                title: "Havuz".into(),
                at: 4,
            }),
            short: false,
        };
        let told = all.write();
        assert_eq!(Author::read(&json::parse(told.as_bytes()).unwrap()), all);
        let none = Author::default();
        let told = none.write();
        assert_eq!(Author::read(&json::parse(told.as_bytes()).unwrap()), none);
        let dir = std::env::temp_dir();
        for path in ["../x", "/etc/hosts", "", "a/../../x"] {
            assert!(place(&dir, path).is_err(), "{path}")
        }
    }
    #[test]
    fn the_last_change_before_the_commit_counts_and_git_is_asked_for_that() {
        let place = std::env::temp_dir().join(format!("ortak-author-{}", std::process::id()));
        let dir = place.join("proje");
        fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let own = ["-c", "user.name=Deniz", "-c", "user.email=d@example.com"];
            let done = std::process::Command::new("git")
                .args(own)
                .args(args)
                .current_dir(&dir)
                .output();
            assert!(done.unwrap().status.success(), "{args:?}")
        };
        fs::write(dir.join("a.rs"), "bir\nlet havuz = 2;\n").unwrap();
        git(&["init", "-q"]);
        let told = author(&dir, None, "a.rs", 1).unwrap();
        assert!(told.commit.is_none() && told.short);
        git(&["add", "a.rs"]);
        git(&["commit", "-q", "-m", "Havuz geldi"]);
        let told = author(&dir, None, "a.rs", 1).unwrap().commit.unwrap();
        assert_eq!((&*told.name, &*told.subject), ("Deniz", "Havuz geldi"));
        assert!(told.at > 0 && author(&dir, None, "a.rs", 9).is_err());

        let row = |at: &str, old: &str| {
            format!(
                r#"{{"timestamp":"{at}","message":{{"content":[{{"type":"tool_use","input":{{"file_path":"/p/a.rs","old_string":"{old}","new_string":"let havuz = 2;"}}}}]}}}}"#
            )
        };
        let rows = [
            row("2026-01-01T10:00:00Z", "x"),
            row("2026-01-01T12:00:00Z", "let havuz = 2;"),
            row("2026-01-02T10:00:00Z", "x"),
        ];
        let log = place.join("log");
        fs::write(&log, rows.join("\n") + "\n").unwrap();
        let search = Search::new("a.rs", "let havuz = 2;", false);
        let over = Instant::now() + PATIENCE;
        let last = search.read(&log, None, over).unwrap();
        let first = search.read(&log, Some(last - 60), over).unwrap();
        assert_eq!(last - first, 24 * 3600);
        crate::git::fixture::remove_project(&place).unwrap()
    }
}
