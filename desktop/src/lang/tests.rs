use super::{table::split, *};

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
const SIGNS: [&str; 8] = [
    "beş",
    "iş",
    "refs/heads/iş",
    "klasör.json",
    "İ",
    "TEMİZ",
    "çğıöşüÇĞİÖŞÜ",
    "Hangisi?\n- Evet\n- Hayır",
];
/// The texts between quotes, without what only tests read.
fn quoted(file: &str) -> Vec<String> {
    let file = file.replace("\r\n", "\n");
    let own = file.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
    let lines = own
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"));
    let own = lines.collect::<Vec<_>>().join("\n");
    let (mut out, mut chars, mut open) = (vec![], own.chars().peekable(), None::<String>);
    while let Some(c) = chars.next() {
        match (&mut open, c) {
            (None, '\'') if chars.peek() == Some(&'"') => drop(chars.next()),
            (None, '"') => open = Some(String::new()),
            (None, _) => {}
            (Some(_), '"') => out.extend(open.take()),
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
fn every_text_of_the_window_has_an_english_line() {
    let known: std::collections::HashSet<_> = files()
        .into_iter()
        .flat_map(table::lines)
        .map(|(turkish, _)| turkish)
        .collect();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut folders, mut missing) = (vec![source], vec![]);
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let (path, name) = (entry.path(), entry.file_name());
            let name = name.to_string_lossy().into_owned();
            let aside = ["test", "visual", "scene", "sample", "stub", "bench", "lang"];
            if aside.iter().any(|word| name.contains(word)) || QUIET.contains(&&*name) {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            if !name.ends_with(".rs") {
                continue;
            }
            for words in quoted(&std::fs::read_to_string(&path).unwrap()) {
                let words = words.replace(['\u{a0}'], " ").replace("{NBSP}", " ");
                let turkish = words.contains(|c| "çğışöüÇĞİŞÖÜ".contains(c));
                let trimmed = words.trim();
                let bare = trimmed.trim_end_matches(['.', '…', ':']);
                let ends = [".", "…", ":"].map(|end| format!("{bare}{end}"));
                let found = [&words, trimmed, bare]
                    .iter()
                    .any(|own| known.contains(*own));
                if turkish
                    && !found
                    && !SIGNS.contains(&trimmed)
                    && !ends.iter().any(|own| known.contains(own))
                {
                    missing.push(format!("{name}: {words}"))
                }
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}
/// What stands on a button or over a row may have no letter that gives it away as Turkish.
#[test]
fn every_label_has_an_english_line() {
    const MAKERS: [&str; 9] = [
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
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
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
            let own = file.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
            for maker in MAKERS {
                for (at, _) in own.match_indices(maker) {
                    let Some(rest) = own[at + maker.len()..].trim_start().strip_prefix('"') else {
                        continue;
                    };
                    let words = rest.split('"').next().unwrap_or_default();
                    let label = words.starts_with(|c: char| c.is_uppercase());
                    if label && !known.contains(words) && !SAME.contains(&words) {
                        missing.push(format!("{name}: {words}"))
                    }
                }
            }
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}
