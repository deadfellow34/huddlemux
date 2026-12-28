//! Texts that only mention commands: the files of this repository as here-documents and as words
//! of everyday lines, on the way that each assistant takes. None of them may be refused.
use super::{Rules, Ruling, Verdict, words};
use crate::{
    acp,
    connection::Connection,
    json::{self, quote},
    stream::Ask,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

const DENIED: [&str; 8] = [
    "rm -rf",
    "git push --force",
    "git reset --hard",
    "git clean -fd",
    "sudo",
    "curl | sh",
    "Remove-Item -Recurse",
    "chmod -R 777",
];
const KINDS: [&str; 11] = [
    "md", "txt", "json", "toml", "rs", "js", "py", "sh", "ps1", "css", "html",
];
/// So much of a file is a here-document, and so much of it one word.
const TEXT: usize = 10 * 1024;
const WORD: usize = 2 * 1024;
/// Only every so many of the other files are looked at.
const STEP: usize = 10;

/// The files below a folder, always in the same order.
fn files(dir: &Path, all: &mut Vec<PathBuf>) {
    let mut here: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().collect();
    here.sort_by_key(|entry| entry.path());
    for entry in here {
        let path = entry.path();
        let kind = path.extension().and_then(|kind| kind.to_str());
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => files(&path, all),
            Ok(_) if kind.is_some_and(|kind| KINDS.contains(&kind)) => all.push(path),
            _ => {}
        }
    }
}
/// The first lines of a text, without the rules as they are written: these are refused
/// everywhere, also within a text.
fn begin(text: &str, most: usize) -> String {
    let end = text.floor_char_boundary(most.min(text.len()));
    let end = match end < text.len() {
        true => text[..end].rfind('\n').unwrap_or(end),
        false => end,
    };
    let mut text = text[..end].to_owned();
    for rule in DENIED {
        let low = text.to_ascii_lowercase();
        for (at, found) in low.rmatch_indices(&rule.to_ascii_lowercase()) {
            text.replace_range(at..at + found.len(), "x")
        }
    }
    text
}
fn single(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}
/// A text in which a shell shall find nothing to do.
fn hidden(text: &str, signs: &[char]) -> String {
    signs.iter().fold(text.to_owned(), |text, sign| {
        text.replace(*sign, &format!("\\{sign}"))
    })
}
/// The usual lines that carry a text, and whether the program runs it.
fn lines(text: &str, word: &str) -> [(String, bool); 12] {
    let doc = format!("<<'EOF'\n{text}\nEOF");
    let plain = hidden(text, &['\\', '$', '`']);
    let double = hidden(word, &['\\', '"', '$', '`']);
    let name = r#"n="${a// /_}" && echo "${f%% *} ${CI:-"local run"}""#;
    [
        (format!("cat > a.md {doc}\nls"), false),
        (format!("cat > a.md <<EOF\n{plain}\nEOF\nls"), false),
        (format!("{name} && tee \"$n\" {doc}"), false),
        (format!("git commit -m \"$(cat {doc}\n)\" && ls"), false),
        (format!("ssh ofis 'cat > a.md' {doc}"), false),
        (
            format!("bash -lc {}", single(&format!("cat > a {doc}"))),
            false,
        ),
        (format!("{name} && git commit -m {}", single(word)), false),
        (format!("gh pr create --body \"{double}\""), false),
        (format!("printf '%s\\n' {} >> a.md", single(word)), false),
        (format!("python3 -c {}", single(word)), false),
        (format!("node -e \"{double}\" && ls"), false),
        (format!("python3 - {doc}"), true),
    ]
}

/// What came of the lines of one assistant.
#[derive(Debug, Default)]
struct Count {
    lines: usize,
    refused: usize,
    asked: usize,
}
struct Corpus {
    rules: Rules,
    deny: Vec<words::Rule>,
    counts: [(&'static str, Count); 3],
}
impl Corpus {
    /// What the assistant and then the window say to the request for this command.
    fn rulings(&self, line: &str) -> [Ruling; 3] {
        let of = |connection, action: &str, raw: &str| {
            let input = json::parse(raw.as_bytes()).unwrap();
            let window = match raw.len() < 2 * WORD {
                true => self
                    .rules
                    .check_in(Path::new("/x"), connection, &Ask::new(action, raw)),
                false => Verdict::Ask,
            };
            match window {
                Verdict::Deny => Ruling::Blocked,
                _ => self.rules.ruling_of_input(&input),
            }
        };
        let claude = format!(r#"{{"command":{},"description":"a"}}"#, quote(line));
        let shell = quote(&format!("/bin/zsh -lc {}", single(line)));
        let codex = format!(
            r#"{{"threadId":"d","turnId":"t","itemId":"c","kind":"command","command":{shell},"cwd":"/x"}}"#
        );
        [
            of(Connection::Claude, "Bash", &claude),
            of(Connection::Codex, "Komut", &codex),
            acp::asked(&self.rules, line),
        ]
    }
    fn look(&mut self, path: &Path, line: &str, runs: bool, text: &str) {
        let rulings = self.rulings(line);
        for ((who, count), ruling) in self.counts.iter_mut().zip(rulings) {
            count.lines += 1;
            count.asked += usize::from(ruling == Ruling::Unsure);
            if ruling != Ruling::Blocked {
                continue;
            }
            count.refused += 1;
            // A program may run a text, and then a line of it is a command by itself.
            let named = |line: &str| {
                let line = words::Line::new(line);
                self.deny.iter().any(|rule| line.has(rule))
            };
            let begin: String = line.chars().take(60).collect();
            assert!(
                runs && text.lines().any(named),
                "{who} refuses {} in {begin}",
                path.display()
            )
        }
    }
}

#[test]
fn a_text_that_only_mentions_commands_is_refused_for_no_assistant() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = Vec::new();
    for folder in ["src", "docs", "desktop/src", "scripts", "tests"] {
        files(&root.join(folder), &mut all)
    }
    let own = fs::read_dir(root).unwrap().flatten().map(|e| e.path());
    let own = own.filter(|path| path.extension().is_some_and(|kind| kind == "md"));
    // These say the most about commands.
    let (mut chosen, rest): (Vec<_>, Vec<_>) = all
        .into_iter()
        .partition(|path| path.starts_with(root.join("src/rules")));
    chosen.extend(own);
    let every = chosen.len();
    chosen.extend(rest.into_iter().step_by(STEP));
    let mut corpus = Corpus {
        rules: Rules {
            deny: DENIED.map(String::from).into(),
            ..Rules::default()
        },
        deny: DENIED.iter().map(|rule| words::Rule::new(rule)).collect(),
        counts: ["Claude Code", "Codex", "Antigravity"].map(|who| (who, Count::default())),
    };
    let start = std::time::Instant::now();
    for (at, path) in chosen.iter().enumerate() {
        let Ok(file) = fs::read_to_string(path) else {
            continue;
        };
        let (text, word) = (begin(&file, TEXT), begin(&file, WORD));
        for (i, (line, runs)) in lines(&text, &word).into_iter().enumerate() {
            // Of the others each file takes some of the lines.
            if at < every || i % 4 == at % 4 {
                corpus.look(path, &line, runs, &text)
            }
        }
    }
    println!("{} files, {:?}", chosen.len(), start.elapsed());
    println!("{:#?}", corpus.counts);
    // To ask about each of them would be no answer either.
    let few = |count: &Count| count.lines > 500 && count.asked * 10 < count.lines;
    assert!(corpus.counts.iter().all(|(_, count)| few(count)));
}
