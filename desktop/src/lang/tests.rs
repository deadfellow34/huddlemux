use super::{table::split, *};
use std::path::{Path, PathBuf};

/// The next texts are said in English, on this thread only.
struct English;
impl English {
    fn new() -> Self {
        choose(Language::English);
        Self
    }
}
impl Drop for English {
    fn drop(&mut self) {
        choose(Language::Turkish)
    }
}
#[track_caller]
fn told(turkish: &str, english: &str) {
    assert_eq!(say(turkish), english, "{turkish}")
}
fn files() -> [&'static str; 2] {
    [include_str!("window.txt"), include_str!("core.txt")]
}

#[test]
fn turkish_is_what_stands_in_the_program() {
    assert_eq!(say("Yeni sohbet"), "Yeni sohbet");
    assert_eq!(say("%38 kaldı"), "%38 kaldı");
}
#[test]
fn whole_texts_and_patterns_are_found() {
    let _english = English::new();
    told("Yeni sohbet", "New chat");
    told("Bildirim sesi", "Notification sound");
    told("Şu an yüksek", "Now high");
    told("Şu an çok yüksek", "Now very high");
    told("Yüksek + ultracode", "High + ultracode");
    told(
        "Çaba düzeyi: Yüksek + ultracode",
        "Effort: High + ultracode",
    );
    told("3 sohbet seni bekliyor", "3 chats wait for you");
    told("1 sohbet seni bekliyor", "1 chat waits for you");
    told("“Ekle” silinsin mi?", "Delete “Ekle”?");
    told("Kapat (Esc)", "Close (Esc)");
    told("Alt ajanlar · kapalı", "Subagents · off");
    told("Alt ajanlar · İkisi de", "Subagents · Both");
    told("Alt ajanlar · İkisi de · 5", "Subagents · Both · 5");
    told("İkisi de · 5", "Both · 5");
}
#[test]
fn texts_that_stand_one_behind_the_other_are_told_apart() {
    let _english = English::new();
    told("Yeni sohbet · Kapat", "New chat · Close");
    told("Yeni sohbet\nKapat", "New chat\nClose");
    told("Kapat, src/main.rs", "Close, src/main.rs");
    told(
        "Dosya bulunamadı. Taşınmış veya silinmiş olabilir. Yeniden dene.",
        "The file was not found. It may have been moved or deleted. Try again.",
    );
}
#[test]
fn what_stands_at_the_end_of_a_text_does_not_hide_it() {
    let _english = English::new();
    told("Yeni sohbet…", "New chat…");
    told("Yeni sohbet:", "New chat:");
    told("Satırlar açılamadı", "The lines could not be opened");
}
#[test]
fn a_name_loses_its_turkish_ending() {
    let _english = English::new();
    told("Codex’e sor", "Ask Codex");
    told(
        "Aynı soruyu Claude’a da sor",
        "Ask Claude the same question",
    );
    told("Codex’ten, az önce", "From Codex, just now");
}
#[test]
fn what_a_program_says_about_its_servers_stays_in_its_own_words() {
    let _english = English::new();
    told(
        "“depo” adlı MCP sunucusu açılamadı, araçları bu sohbette yok: No such file (os error 2)",
        "The MCP server “depo” could not be started, its tools are missing in this chat: No such file (os error 2)",
    );
    told(
        "Codex ayarlarıyla ilgili uyardı: Invalid configuration; using defaults. /home/a/.codex/config.toml:2:13: unclosed table",
        "Codex warned about its settings: Invalid configuration; using defaults. /home/a/.codex/config.toml:2:13: unclosed table",
    );
    told(
        "Claude kullanım sınırının yenilenmesini bekliyor: 24.12 14:30",
        "Claude is waiting for the usage limit to be renewed: 24.12 14:30",
    );
    told(
        "Güvenlik denetimi isteği siber güvenlik konusu sayıp durdurdu. Bu yanıt başka bir modelden geliyor: claude-b",
        "The safety check took the request for a cybersecurity topic and stopped it. Another model gives this answer: claude-b",
    );
    told(
        "Bir hook mesajını durdurdu, asistan onu okumadı: No secrets, please.",
        "A hook stopped your message, the assistant did not read it: No secrets, please.",
    );
}
#[test]
fn a_short_pattern_does_not_take_a_text_apart() {
    let _english = English::new();
    told("İzinler: Önce sor", "Permissions: Ask first");
    told("Bugün: kullanım yok", "Today: no usage");
    told("Kargo planını yaz ve gönder", "Kargo planını yaz ve gönder");
    told("Kargo planı yok", "Kargo planı yok");
}
#[test]
fn sentences_put_together_from_words_are_whole_in_english() {
    let _english = English::new();
    told(
        "Claude 2 dosya okudu ve 1 komut çalıştırdı",
        "Claude read 2 files and ran 1 command",
    );
    told(
        "Codex 3 dosya okudu, 1 komut çalıştırdı ve 1 arama yaptı",
        "Codex read 3 files, ran 1 command and ran 1 search",
    );
    told("Claude düşündü", "Claude thought");
    told(
        "Codex takip.py dosyasını değiştirmek istiyor",
        "Codex wants to change takip.py",
    );
    told(
        "Claude’un 5 saatlik kotasında %8 kaldı. 3sa 10dk sonra yenilenir.",
        "8% of the 5-hour quota of Claude is left. It resets in 3h 10m.",
    );
    told(
        "main dalından beri 1 commit, 2 dosya",
        "1 commit, 2 files since main",
    );
    told(
        "Yarım kalmış bir rebase var, 1 dosyada çakışma çözülmeli.",
        "There is an unfinished rebase, 1 file has conflicts to resolve.",
    );
}
#[test]
fn what_is_not_known_stays_as_it_is() {
    let _english = English::new();
    for own in [
        "Kargo listesi yavaş açılıyor",
        "src/lib.rs",
        "0.16.1+c00bb40",
        "192.168.100.200",
        "203.0.113.61",
        "gpt-6.3",
        "",
    ] {
        told(own, own)
    }
    assert_eq!(name("Rapor ve plan.md"), "Rapor ve plan.md");
    assert_eq!(name("Yeni sohbet"), "New chat");
}
#[test]
fn figures_are_written_the_english_way() {
    let _english = English::new();
    told("1dk 12sn", "1m 12s");
    told("2sa 5dk", "2h 5m");
    told("3g 4sa", "3d 4h");
    told("5dk önce", "5m ago");
    told("az önce", "just now");
    told("%38", "38%");
    told("↓ 2,4K token", "↓ 2.4K tokens");
    told("18,8 Mr", "18.8B");
    told("12,40 $", "$12.40");
    told("1.240 karakter", "1,240 characters");
    told("24 Aralık 2026", "24 December 2026");
    told("24 Aralık 2026 · 14:05", "24 December 2026 · 14:05");
    told("24 Ara", "24 Dec");
}
#[test]
fn what_was_said_once_is_not_said_again() {
    let _english = English::new();
    let once = |words: &str| say(words).into_owned();
    for (turkish, _) in files().into_iter().flat_map(table::lines) {
        let filled = split(&turkish).0.join("7");
        let first = once(&filled);
        // A few English words are Turkish ones too.
        let second = once(&first);
        assert_eq!(second, first, "{turkish}");
    }
}
#[test]
fn every_line_has_the_same_holes_in_both_languages() {
    let mut seen = std::collections::HashSet::new();
    for file in files() {
        for (at, line) in file.lines().enumerate() {
            assert_eq!(line.matches('\t').count(), 1, "line {}", at + 1)
        }
        for (turkish, english) in table::lines(file) {
            let holes = |line: &str| {
                let mut holes = split(line).1;
                holes.sort();
                holes
            };
            assert_eq!(holes(&turkish), holes(&english), "{turkish}");
            assert!(!english.trim().is_empty(), "{turkish}");
            assert!(seen.insert(turkish.clone()), "twice: {turkish}");
        }
    }
}
#[test]
fn a_list_shows_its_lines_in_the_chosen_language() {
    assert_eq!(Said("Otomatik").to_string(), "Otomatik");
    let _english = English::new();
    assert_eq!(Said("Otomatik").to_string(), "Automatic");
    assert_eq!(Said(Language::Turkish).to_string(), "Türkçe");
}
#[test]
fn an_unknown_language_is_turkish() {
    for one in Language::ALL {
        assert_eq!(Language::read(one.code()), one)
    }
    assert_eq!(Language::read("de"), Language::Turkish);
}

/// Files whose words go into the log or are examples, and nobody translates them.
const QUIET: [&str; 15] = [
    "graphics.rs",
    "fonts.rs",
    "typecase.rs",
    "probes.rs",
    "platform.rs",
    "remote.rs",
    "store.rs",
    "panel.rs",
    "demo.rs",
    "chats.rs",
    "own.rs",
    "acts.rs",
    "pulse.rs",
    // The one sentence for the eyes of the user has a test of its own.
    "repair.rs",
    // What an assistant reads about an element of a page.
    "element.rs",
];
/// Not for the eyes of anybody either: examples, and signs that something is looked for by.
const SIGNS: [&str; 9] = [
    "beş",
    "iş",
    "refs/heads/iş",
    "klasör.json",
    "İ",
    "TEMİZ",
    "çğıöşüÇĞİÖŞÜ",
    "Hangisi?\n- Evet\n- Hayır",
    // Goes behind `/context`, and the row has a title of its own.
    "en büyük",
];
/// How the files begin that we make for a project.
const MADE: [&str; 3] = ["# AGENTS.md\n", "@AGENTS.md\n", "# GEMINI.md\n"];
/// A file without the tests that stand in it. A line such as `mod tests;` near the top only
/// names another file, and what comes after it is for everybody.
fn shipped(file: &str) -> String {
    let (mut own, mut lines) = (String::new(), file.lines());
    while let Some(line) = lines.next() {
        let test = matches!(line, "#[test]" | "#[cfg(test)]");
        if !test && !line.starts_with("#[cfg(all(test") {
            own.push_str(line);
            own.push('\n');
            continue;
        }
        let item = lines.find(|line| !line.starts_with("#[") && !line.starts_with("//"));
        if item.is_some_and(|line| !line.ends_with([';', '}'])) {
            // It ends where its first line began, at the edge of the file.
            lines.find(|line| ["}", "};", "];", ");"].contains(line));
        }
    }
    own
}
/// So many signs `#` stand before the quote of a raw text. None when it is no raw one.
fn raw(before: &str) -> Option<usize> {
    let code = before.trim_end_matches('#');
    let word = code
        .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
        .next();
    matches!(word, Some("r" | "br")).then_some(before.len() - code.len())
}
/// The texts between quotes, without what only tests read, and without those that have their
/// English beside them.
fn quoted(file: &str) -> Vec<String> {
    let own = shipped(file);
    let (mut out, mut chars, mut open) = (vec![], own.chars().peekable(), None::<String>);
    // The code since the last text.
    let mut before = String::new();
    while let Some(c) = chars.next() {
        match (&mut open, c) {
            (None, '/') if chars.peek() == Some(&'/') => {
                while chars.next_if(|c| *c != '\n').is_some() {}
            }
            // `'"'` is a letter, and `'a` a lifetime.
            (None, '\'') => {
                let mut ahead = chars.clone();
                if ahead.next() == Some('\\') {
                    ahead.next();
                    ahead.by_ref().find(|c| matches!(c, '\'' | '\n'));
                    chars = ahead
                } else if ahead.next() == Some('\'') {
                    chars = ahead
                }
            }
            (None, '"') => match raw(&before) {
                Some(signs) => {
                    let end = format!("\"{}", "#".repeat(signs));
                    let mut words = String::new();
                    while !words.ends_with(&end) {
                        words.push(chars.next().expect("the end of a raw text"))
                    }
                    words.truncate(words.len() - end.len());
                    out.push(words);
                    before.clear()
                }
                None => open = Some(String::new()),
            },
            (None, c) => before.push(c),
            (Some(_), '"') => {
                let picked = before.trim_end().ends_with("pick(");
                out.extend(open.take().filter(|_| !picked));
                before.clear()
            }
            (Some(words), '\\') => match chars.next() {
                Some('n') => words.push('\n'),
                Some('t') => words.push('\t'),
                // The text goes on in the next line of the file.
                Some('\n') => while chars.next_if(|c| c.is_whitespace()).is_some() {},
                Some('u') => {
                    let code: String = chars.by_ref().take_while(|c| *c != '}').collect();
                    let code = u32::from_str_radix(code.trim_start_matches('{'), 16);
                    words.extend(code.ok().and_then(char::from_u32))
                }
                other => words.extend(other),
            },
            (Some(words), c) => words.push(c),
        }
    }
    out
}
#[test]
fn only_tests_within_a_file_are_left_out() {
    let file = [
        "#[cfg(test)]",
        "mod tests;",
        "f('\"', \"bir\"); // \"yorum\"",
        "pick(\"iki\", \"two\");",
        "#[test]",
        "fn own() {",
        "    f(\"üç\")",
        "}",
        "g(r#\"a \"b\" c\"#);",
        "#[cfg(test)]",
        "mod more {",
        "    f(\"dört\")",
    ];
    let texts = ["bir", "two", "a \"b\" c"];
    assert_eq!(quoted(&file.join("\n")), texts);
    assert_eq!(quoted(&file.join("\r\n")), texts);
}
/// Whatever the holes are called, the same words stand around them.
fn hollow(words: &str) -> String {
    split(words).0.join("{}")
}
fn turkish(words: &str) -> bool {
    words.contains(|c| "çğışöüÇĞİŞÖÜ".contains(c))
}
/// The Turkish side of the table, to look up what stands in the program.
struct Known(std::collections::HashSet<String>);
impl Known {
    fn read() -> Self {
        let all = files().into_iter().flat_map(table::lines);
        Self(all.map(|(turkish, _)| hollow(&turkish)).collect())
    }
    fn one(&self, words: &str) -> bool {
        let trimmed = words.trim();
        let bare = trimmed.trim_end_matches(['.', '…', ':']);
        let ends = [".", "…", ":"].map(|end| format!("{bare}{end}"));
        let mut all = [words, trimmed, bare].into_iter();
        all.any(|own| self.0.contains(own)) || ends.iter().any(|own| self.0.contains(own))
    }
    /// A text, or each of its lines: they are looked up one by one too.
    fn has(&self, words: &str) -> bool {
        self.one(words) || self.one(words.trim_start_matches([' ', '·'])) || {
            let mut lines = words.lines().filter(|line| turkish(line));
            words.contains('\n')
                && lines.all(|line| self.one(line.trim_start_matches(['#', '-', ' '])))
        }
    }
    /// A part that is put together with others. The table has the whole.
    fn holds(&self, part: &str) -> bool {
        let own = part.trim();
        let begins = |c: char| c.is_lowercase() || c == '”';
        let open = own.len() < part.len() || own.starts_with(begins);
        open && self.0.iter().any(|known| known.contains(own))
    }
}
/// The Turkish texts in the files of a folder, each behind the name of its file.
fn texts(folder: PathBuf, aside: &dyn Fn(&Path) -> bool) -> Vec<(String, String)> {
    let (mut folders, mut out) = (vec![folder], vec![]);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if aside(&path) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            if !name.ends_with(".rs") {
                continue;
            }
            for words in quoted(&std::fs::read_to_string(&path).unwrap()) {
                let words = words.replace(['\u{a0}'], " ").replace("{NBSP}", " ");
                if turkish(&words) {
                    out.push((name.clone(), hollow(&words)))
                }
            }
        }
    }
    out
}
fn name_of(path: &Path) -> &str {
    path.file_name()
        .unwrap_or_default()
        .to_str()
        .unwrap_or_default()
}
#[track_caller]
fn none(missing: impl Iterator<Item = (String, String)>) {
    let missing: Vec<_> = missing
        .map(|(name, own)| format!("{name}: {own}"))
        .collect();
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}
#[test]
fn every_text_of_the_window_has_an_english_line() {
    let known = Known::read();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let all = texts(source, &|path| {
        let name = name_of(path);
        let aside = ["test", "visual", "scene", "sample", "stub", "bench", "lang"];
        aside.iter().any(|word| name.contains(word)) || QUIET.contains(&name)
    });
    none(all.into_iter().filter(|(_, words)| {
        let made = MADE.iter().any(|begin| words.starts_with(begin));
        !known.has(words) && !SIGNS.contains(&words.trim()) && !made
    }));
}
/// Parts of the core that the window does not show: a page of the terminal program, what the
/// next assistant reads, and the page on the phone.
const ELSEWHERE: [&str; 4] = ["job_ui.rs", "handoff.rs", "handoff", "sessions"];
/// How texts of the core begin that no window shows as they are: words that are looked for,
/// what goes to an assistant or a system, and sentences that the table has with their filling.
const INNER: [&str; 15] = [
    "varsayılan",
    "sakın",
    "çalışma dizini",
    "paket yöneticisi",
    "--why=",
    "{{\"v\":1,",
    "// ... (kısaltıldı)",
    "### Referans klasör",
    "## Öğrenilen Kurallar",
    "Ortak ile kenara konan",
    "Pull request #{} için son gönderilen",
    "Günlüğü okunamadı.",
    "Günlüğünün sonu",
    "{} {} bu yüzden API’ye gönderilmedi.",
    "” adlı MCP sunucusu",
];
/// The modules that only the terminal program has.
fn terminal(source: &Path) -> Vec<String> {
    let modules = |file: &str| -> Vec<String> {
        let text = std::fs::read_to_string(source.join(file)).unwrap();
        let names = text.lines().filter_map(|line| line.split_once("mod "));
        let names = names.filter_map(|(_, name)| name.strip_suffix(';'));
        names.map(str::to_owned).collect()
    };
    let shared = modules("lib.rs");
    let own = modules("main.rs").into_iter();
    own.filter(|name| !shared.contains(name)).collect()
}
#[test]
fn every_text_of_the_core_has_an_english_line() {
    let known = Known::read();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src");
    let terminal = terminal(&source);
    assert!(terminal.iter().any(|name| name == "menu"));
    let all = texts(source.clone(), &|path| {
        let name = name_of(path);
        let aside = ["test", "fixture", "sample", "stub", "bench", "main.rs"];
        let bare = name.strip_suffix(".rs").unwrap_or(name);
        // Another module within a folder can have the same name.
        let top = path.parent() == Some(&source);
        aside.iter().any(|word| name.contains(word))
            || ELSEWHERE.contains(&name)
            || top && terminal.iter().any(|own| own == bare)
    });
    none(all.into_iter().filter(|(_, words)| {
        let inner = INNER.iter().any(|begin| words.trim().starts_with(begin));
        !known.has(words) && !known.holds(words) && !inner
    }));
}
/// What stands on a button or over a row may have no letter that gives it away as Turkish.
#[test]
fn every_label_has_an_english_line() {
    const MAKERS: [&str; 10] = [
        // The end of a sentence about an older version on the other computer.
        "behind(",
        "press(",
        "press_small(",
        "setting(",
        "toggle_row(",
        "field(",
        "Toast::info(",
        "Toast::error(",
        "Toast::success(",
        "small_tool(",
    ];
    // Names, keys and samples are the same in every language.
    const SAME: [&str; 10] = [
        "Git",
        "API",
        "Log",
        "Commit",
        "Ctrl+C",
        "SELECT * FROM … LIMIT 10",
        "Telegram Chat ID",
        "Telegram Bot Token (123456:ABC…)",
        "Context X-Ray",
        "Enter",
    ];
    let known: std::collections::HashSet<_> = files()
        .into_iter()
        .flat_map(table::lines)
        .map(|(turkish, _)| turkish)
        .collect();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut folders, mut missing) = (vec![source], vec![]);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let (path, name) = (entry.path(), entry.file_name());
            let name = name.to_string_lossy().into_owned();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let aside = [
                "test", "visual", "scene", "sample", "stub", "bench", "lang", "demo",
            ];
            if aside
                .iter()
                .any(|word| path.to_string_lossy().contains(word))
            {
                continue;
            }
            let file = std::fs::read_to_string(&path).unwrap_or_default();
            let own = shipped(&file);
            for maker in MAKERS {
                for (at, _) in own.match_indices(maker) {
                    let Some(rest) = own[at + maker.len()..].trim_start().strip_prefix('"') else {
                        continue;
                    };
                    let words = rest.split('"').next().unwrap_or_default();
                    let label = maker == "behind(" || words.starts_with(|c: char| c.is_uppercase());
                    if label && !known.contains(words) && !SAME.contains(&words) {
                        missing.push(format!("{name}: {words}"))
                    }
                }
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}
