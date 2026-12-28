//! Keys and passwords in what is staged for the next commit. Only added lines are read, and a
//! scan that could not read everything says so.
use super::{
    Path, Result,
    inspect::{self, header, likely_secret},
    run::{self, Place},
};
use crate::{
    json::{Value, quote},
    model::clean,
    secrets,
};

/// A host with this scans the project over there.
pub const FEATURE: &str = "staged-secrets-v1";
/// Findings that are told.
const MOST: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leak {
    pub file: String,
    pub line: usize,
    pub kind: String,
    /// Only the ends of it.
    pub hint: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Staged {
    /// Files that were looked through.
    pub files: usize,
    /// Binary files, whose contents were not read.
    pub skipped: usize,
    /// Not everything was read, or more was found than is told.
    pub cut: bool,
    pub leaks: Vec<Leak>,
}
impl Staged {
    pub fn encode(&self) -> String {
        let leaks = self.leaks.iter().map(|l| {
            let (file, kind, hint) = (quote(&l.file), quote(&l.kind), quote(&l.hint));
            let line = l.line;
            format!(r#"{{"file":{file},"line":{line},"kind":{kind},"hint":{hint}}}"#)
        });
        let leaks = leaks.collect::<Vec<_>>().join(",");
        let (files, skipped, cut) = (self.files, self.skipped, self.cut);
        format!(r#"{{"files":{files},"skipped":{skipped},"cut":{cut},"leaks":[{leaks}]}}"#)
    }
    /// An answer without the numbers is none: it must not pass for "nothing found".
    pub fn decode(v: &Value<'_>) -> Result<Self> {
        const BAD: &str = "Tarama yanıtı okunamadı.";
        let number = |key: &str| v[key].number::<usize>().ok_or(BAD);
        let leak = |l: &Value<'_>| Leak {
            file: clean(l["file"].text()),
            line: l["line"].number().unwrap_or_default(),
            kind: clean(l["kind"].text()),
            hint: clean(l["hint"].text()),
        };
        Ok(Self {
            files: number("files")?,
            skipped: number("skipped")?,
            cut: v["cut"].yes(),
            leaks: v["leaks"].items().iter().take(MOST).map(leak).collect(),
        })
    }
    fn read(&mut self, patch: &str) {
        let (mut file, mut line) = (String::new(), None);
        for row in patch.lines() {
            if row.starts_with("diff --git ") {
                self.files += 1;
                (file, line) = (String::new(), None)
            } else if row.starts_with("@@ ") {
                line = header(row)
            } else if let Some(n) = line.as_mut() {
                let Some(text) = row.strip_prefix('+') else {
                    continue;
                };
                self.look(&file, *n, text);
                *n += 1
            } else if let Some(path) = row.strip_prefix("+++ ") {
                let path = path.trim_end_matches('\t');
                file = clean(path.strip_prefix("b/").unwrap_or(path))
            } else if row.starts_with("Binary files ") {
                self.files -= 1;
                self.skipped += 1
            }
        }
    }
    fn look(&mut self, file: &str, line: usize, text: &str) {
        let mut found = secrets::scan(text);
        if found.is_empty() && likely_secret(text.trim()) {
            found.push(secrets::Finding {
                kind: inspect::SECRET,
                snippet: String::new(),
                line,
            })
        }
        for f in found {
            if self.leaks.len() == MOST {
                self.cut = true;
                return;
            }
            self.leaks.push(Leak {
                file: file.into(),
                line,
                kind: f.kind.into(),
                hint: f.snippet,
            })
        }
    }
}

/// An error means that nothing was looked at.
pub fn staged(dir: &Path) -> Result<Staged> {
    let place = Place::find(dir)?;
    let mut cmd = run::local(&place.root);
    cmd.args([
        "diff",
        "--cached",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--unified=0",
        "--",
    ]);
    let answer = run::gather(&mut cmd, vec![])?;
    if answer.code != Some(0) {
        return Err(run::explain(&answer.err));
    }
    let mut seen = Staged {
        cut: answer.cut,
        ..Default::default()
    };
    seen.read(&String::from_utf8_lossy(&answer.out));
    Ok(seen)
}

#[cfg(test)]
mod tests {
    use super::super::fixture::Repo;
    use super::*;

    #[test]
    fn staged_keys_are_found_with_their_place_and_nothing_else_is_clean() {
        let r = Repo::new();
        assert_eq!(staged(&r.dir).unwrap(), Staged::default());
        r.write(
            "a.txt",
            "bir\nTOKEN: ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ123456\nüç\n",
        );
        // It is not staged yet, so it does not go into the commit.
        assert_eq!(staged(&r.dir).unwrap(), Staged::default());
        r.write("alt/ayar ışık.py", "x = 1\npassword = \"cok-gizli-bir\"\n");
        std::fs::write(r.path("resim.bin"), [0u8, 1, 2, 0]).unwrap();
        r.git(&["add", "-A"]);
        let seen = staged(&r.path("alt")).unwrap();
        assert_eq!((seen.files, seen.skipped, seen.cut), (2, 1, false));
        let told: Vec<_> = seen.leaks.iter().map(|l| (&*l.file, l.line)).collect();
        assert_eq!(told, [("a.txt", 2), ("alt/ayar ışık.py", 2)]);
        let sent = seen.encode();
        assert!(
            !sent.contains("cok-gizli") && !sent.contains("ABCDEFGH"),
            "{sent}"
        );
        let back = Staged::decode(&crate::json::parse(sent.as_bytes()).unwrap());
        assert_eq!(back, Ok(seen));
        assert!(Staged::decode(&Value::Null).is_err());
    }

    #[test]
    fn what_cannot_be_read_is_an_error_and_too_much_is_told() {
        let none = std::env::temp_dir();
        assert!(staged(&none).is_err());
        let r = Repo::new();
        let row = "TOKEN: ghp_ABCDEFGHIJKLMNOPQRSTUVWXYZ123456\n";
        r.write("a.txt", &row.repeat(60));
        r.git(&["add", "-A"]);
        let seen = staged(&r.dir).unwrap();
        assert!(seen.cut && seen.leaks.len() == MOST);
        r.write("a.txt", &"düz satır\n".repeat(300_000));
        r.git(&["add", "-A"]);
        assert!(staged(&r.dir).unwrap().cut);
    }
}
