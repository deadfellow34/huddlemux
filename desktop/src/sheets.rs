//! A table of an answer goes into a file for Excel, or onto the clipboard, where Excel takes
//! it as cells.
use crate::{
    app::{App, Msg},
    export::shown,
    extra,
    prose::Place,
    story::proposal::file_name,
    toast::Toast,
};
use iced::Task;
use std::{
    fs,
    path::{Path, PathBuf},
};

type Table = Vec<Vec<String>>;
#[derive(Clone, Debug)]
pub enum Act {
    /// The table of a message with this number: into a file, or onto the clipboard.
    Take(Place, usize, bool),
    /// None: the user closed the dialog.
    Saved(Option<Result<PathBuf, String>>),
}
impl From<Act> for Msg {
    fn from(act: Act) -> Self {
        extra::Act::Sheet(act).into()
    }
}
impl App {
    pub(crate) fn sheet_act(&mut self, act: Act) -> Task<Msg> {
        match act {
            Act::Take(place, number, save) => {
                let (tab, i) = match place {
                    Place::Pair(i) => (self.other(), i),
                    Place::Chat(i) => (Some(self.current()), i),
                    _ => return Task::none(),
                };
                let table = tab.and_then(|t| Some((t.docs.get(i)?.table(number)?, &t.title)));
                let Some((table, title)) = table else {
                    return self.toast(Toast::error("Tablo okunamadı."));
                };
                if save {
                    return keep(table, title);
                }
                let line = |row: &Vec<String>| {
                    let cells = row.iter().map(|s| s.replace(['\t', '\n'], " "));
                    cells.collect::<Vec<_>>().join("\t")
                };
                let text: Vec<_> = table.iter().map(line).collect();
                let copied = crate::sidebar::act::Act::Copy("Tablo", text.join("\n"));
                self.update(copied.into())
            }
            Act::Saved(None) => Task::none(),
            Act::Saved(Some(Ok(path))) => {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                let toast = Toast::new(format!("Tablo kaydedildi: {file}"));
                self.toast(shown(toast, &path))
            }
            Act::Saved(Some(Err(e))) => {
                let words = format!("Tablo kaydedilemedi: {e} Dosya Excel’de açıksa önce kapat.");
                self.toast(Toast::error(words))
            }
        }
    }
}
fn keep(table: Table, title: &str) -> Task<Msg> {
    let name = file_name(title, "tablo");
    let name = Path::new(&name).with_extension("xlsx");
    let work = async move {
        let dialog = rfd::AsyncFileDialog::new()
            .set_title(crate::lang::say("Tabloyu kaydet"))
            .set_file_name(name.to_string_lossy())
            .add_filter("Excel", &["xlsx"]);
        let path = dialog.save_file().await?.path().to_owned();
        let write = move || match fs::write(&path, book(&table)) {
            Ok(()) => Ok(path),
            Err(e) => Err(format!("{e}.")),
        };
        let wrote = tokio::task::spawn_blocking(write).await;
        Some(wrote.unwrap_or_else(|e| Err(e.to_string())))
    };
    Task::perform(work, |done| Act::Saved(done).into())
}

/// The cells of a line of a table in Markdown.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let (mut all, mut cell) = (Vec::new(), String::new());
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' if chars.peek() == Some(&'|') => cell.extend(chars.next()),
            '|' => all.push(std::mem::take(&mut cell)),
            _ => cell.push(ch),
        }
    }
    if !cell.trim().is_empty() {
        all.push(cell)
    }
    all
}
fn ruler(line: &str) -> bool {
    let all = cells(line);
    let rule = |s: &String| {
        let s = s.trim();
        let s = s.strip_prefix(':').unwrap_or(s);
        let s = s.strip_suffix(':').unwrap_or(s);
        !s.is_empty() && s.bytes().all(|b| b == b'-')
    };
    line.contains('-') && !all.is_empty() && all.iter().all(rule)
}
/// Without the signs of Markdown.
fn plain(cell: &str) -> String {
    let cell = cell.trim();
    let cell = cell.replace("<br>", "\n").replace("<br/>", "\n");
    let mut out = String::new();
    let mut rest = cell.as_str();
    // "[words](address)" leaves its words.
    while let Some(at) = rest.find('[') {
        let link = rest[at..].split_once("](").and_then(|(words, tail)| {
            let end = tail.find(')')?;
            (!words[1..].contains(['[', ']'])).then_some((&words[1..], &tail[end + 1..]))
        });
        match link {
            Some((words, tail)) => {
                out += &rest[..at];
                out += words;
                rest = tail
            }
            None => {
                out += &rest[..=at];
                rest = &rest[at + 1..]
            }
        }
    }
    (out + rest).replace("**", "").replace('`', "")
}
/// How deep a line is quoted, and what stands in it.
fn unquoted(mut line: &str) -> (usize, &str) {
    let mut depth = 0;
    while let Some(rest) = line.trim_start_matches(' ').strip_prefix('>') {
        line = rest.strip_prefix(' ').unwrap_or(rest);
        depth += 1
    }
    (depth, line)
}
/// Every table of a text in Markdown, the head first, all rows of one length.
pub(crate) fn tables(text: &str) -> Vec<Table> {
    let mut all = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    // The window draws the tables of a quotation as well.
    let mut lines = text.lines().map(unquoted).peekable();
    while let Some((depth, line)) = lines.next() {
        let body = line.trim_start();
        let sign = ['`', '~'].into_iter().find_map(|sign| {
            let long = body.chars().take_while(|c| *c == sign).count();
            (long >= 3).then_some((sign, long))
        });
        match (fence, sign) {
            // Only as many signs as at the beginning end it, and nothing after them.
            (Some((open, least)), Some((sign, long)))
                if open == sign && long >= least && body[long..].trim().is_empty() =>
            {
                fence = None
            }
            (None, Some(sign)) => fence = Some(sign),
            _ => {}
        }
        let under = |(deep, l): &(usize, &str)| *deep == depth && ruler(l);
        if fence.is_some() || !line.contains('|') || !lines.peek().is_some_and(under) {
            continue;
        }
        let head = cells(line);
        if head.len() != cells(lines.next().unwrap_or_default().1).len() {
            continue;
        }
        let wide = head.len();
        let mut table = vec![head];
        let row = |(deep, l): &(usize, &str)| *deep == depth && l.contains('|');
        while let Some((_, row)) = lines.next_if(row) {
            let mut row = row.to_owned();
            for at in crate::markup::surplus(&row, wide).into_iter().rev() {
                row.insert(at, '\\')
            }
            table.push(cells(&row))
        }
        for row in &mut table {
            row.resize(wide, String::new());
            row.iter_mut().for_each(|cell| *cell = plain(cell))
        }
        all.push(table)
    }
    all
}

/// A number that is one in every country. "1.234" is none: it may be a thousand.
fn number(cell: &str) -> Option<String> {
    let digits = cell.strip_prefix('-').unwrap_or(cell);
    let (whole, part) = match digits.split_once(['.', ',']) {
        Some((whole, part)) => (whole, Some(part)),
        None => (digits, None),
    };
    let all = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let sure = part.is_none_or(|part| all(part) && (part.len() != 3 || whole == "0"));
    // A leading zero belongs to a code, and Excel keeps only 15 digits.
    let code = whole.len() > 1 && whole.starts_with('0');
    let fits = whole.len() + part.map_or(0, str::len) <= 15;
    (all(whole) && sure && !code && fits).then(|| cell.replace(',', "."))
}
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            '\n' | '\t' => out.push(ch),
            ch if ch.is_control() || matches!(ch, '\u{fffe}' | '\u{ffff}') => {}
            ch => out.push(ch),
        }
    }
    out
}
/// "A", "Z", "AA"
fn column(mut n: usize) -> String {
    let mut name = String::new();
    loop {
        name.insert(0, char::from(b'A' + (n % 26) as u8));
        if n < 26 {
            return name;
        }
        n = n / 26 - 1
    }
}
fn page(table: &Table) -> String {
    let wide = table.first().map_or(0, Vec::len);
    let width = |i: usize| {
        let cells = table.iter().filter_map(|row| row.get(i));
        let longest = cells.flat_map(|s| s.lines()).map(|l| l.chars().count());
        longest.max().unwrap_or(0).clamp(8, 60) + 2
    };
    let mut out = String::from(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols>"#,
    );
    for i in 0..wide {
        let (n, width) = (i + 1, width(i));
        out += &format!(r#"<col min="{n}" max="{n}" width="{width}" customWidth="1"/>"#)
    }
    out += "</cols><sheetData>";
    for (r, row) in table.iter().enumerate() {
        out += &format!(r#"<row r="{}">"#, r + 1);
        for (i, cell) in row.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
            let at = format!("{}{}", column(i), r + 1);
            // Text is written as text, so that nothing in it is taken for a formula.
            out += &match number(cell).filter(|_| r > 0) {
                Some(n) => format!(r#"<c r="{at}"><v>{n}</v></c>"#),
                None => format!(
                    r#"<c r="{at}" s="{}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,
                    if r == 0 { 1 } else { 2 },
                    escaped(cell)
                ),
            }
        }
        out += "</row>"
    }
    out + "</sheetData></worksheet>"
}
/// The bytes of an Excel file with this table.
fn book(table: &Table) -> Vec<u8> {
    const HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
    const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>"#;
    const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    const BOOK: &str = r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Tablo" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
    const PARTS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="3"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf></cellXfs></styleSheet>"#;
    let own = |s: &str| format!("{HEAD}{s}");
    zip(&[
        ("[Content_Types].xml", own(TYPES)),
        ("_rels/.rels", own(RELS)),
        ("xl/workbook.xml", own(BOOK)),
        ("xl/_rels/workbook.xml.rels", own(PARTS)),
        ("xl/styles.xml", own(STYLES)),
        ("xl/worksheets/sheet1.xml", page(table)),
    ])
}
/// An archive without compression.
fn zip(files: &[(&str, String)]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, text) in files {
        let mut sum = flate2::Crc::new();
        sum.update(text.as_bytes());
        let start = out.len() as u32;
        let mut about = Vec::new();
        // Needs version 2.0, names in UTF-8, stored, 1 January 1980.
        for n in [20u16, 0x0800, 0, 0, 0x21] {
            about.extend(n.to_le_bytes())
        }
        for n in [sum.sum(), text.len() as u32, text.len() as u32] {
            about.extend(n.to_le_bytes())
        }
        about.extend((name.len() as u16).to_le_bytes());
        about.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&about);
        out.extend(name.as_bytes());
        out.extend(text.as_bytes());
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&about);
        // No comment, first disk, no attributes.
        list.extend([0; 10]);
        list.extend(start.to_le_bytes());
        list.extend(name.as_bytes())
    }
    let (start, size, count) = (out.len() as u32, list.len() as u32, files.len() as u16);
    out.extend(list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Doc, testing::Window};

    const TEXT: &str = "Önce:\n\n```\n| a | b |\n|---|---|\n```\n\n| Ad | Tutar |\n|:---|---:|\n| **Çay** | 12,5 |\n| `a\\|b` | 1.234 |\n| [Site](https://x.y) |\n\nSonra\n\n| x |\n|---|\n| =1+1 |\n";

    #[test]
    fn the_tables_of_a_text_are_found_with_their_plain_words() {
        let all = tables(TEXT);
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!(all[0][1], ["Çay", "12,5"]);
        assert_eq!(all[0][2], ["a|b", "1.234"]);
        assert_eq!(all[0][3], ["Site", ""]);
        let numbers = ["12,5", "0.125", "-3", "1.234", "007", "a", "", "1,2,3"].map(number);
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(numbers[..3], [some("12.5"), some("0.125"), some("-3")]);
        assert!(numbers[3..].iter().all(Option::is_none), "{numbers:?}");
        assert_eq!(
            [0, 25, 26, 701, 702].map(column),
            ["A", "Z", "AA", "ZZ", "AAA"]
        );
    }
    #[test]
    fn a_quoted_table_counts_and_one_in_a_long_fence_does_not() {
        let text = "> | a | b |\n> |---|---|\n> | 1 | 2 |\n\n````\n```\n| x |\n|---|\n```\n````\n\n| Ad |\n|---|\n| Çay |\n";
        let all = tables(text);
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!((&*all[0][1][1], &*all[1][1][0]), ("2", "Çay"))
    }
    #[test]
    fn other_programs_can_read_the_file() {
        let all = tables(TEXT);
        let file = std::env::temp_dir().join(format!("ortak-{}.xlsx", std::process::id()));
        fs::write(&file, book(&all[1])).unwrap();
        // Python checks the sums and the form, where it is installed.
        let look = "import sys,zipfile,xml.dom.minidom as x\nz=zipfile.ZipFile(sys.argv[1])\nassert z.testzip() is None\n[x.parseString(z.read(n)) for n in z.namelist()]\nprint(z.read('xl/worksheets/sheet1.xml').decode())";
        let ran = std::process::Command::new("python3")
            .args(["-I", "-c", look])
            .arg(&file)
            .output();
        fs::remove_file(&file).unwrap();
        if let Ok(ran) = ran {
            let said = String::from_utf8_lossy(&ran.stdout).into_owned();
            let why = String::from_utf8_lossy(&ran.stderr);
            assert!(ran.status.success(), "{why}");
            assert!(
                said.contains(r#"t="inlineStr"><is><t xml:space="preserve">=1+1"#),
                "{said}"
            )
        }
    }
    #[test]
    fn every_table_of_an_answer_can_be_taken() {
        let mut a = App::new().0;
        a.tab().add_doc(Doc::new(true, "Tablo yap".into()));
        a.tab().add_doc(Doc::new(false, TEXT.into()));
        Window::new().texts(&a);
        let _ = a.update(Act::Take(Place::Chat(1), 1, false).into());
        assert_eq!(a.toast.as_ref().unwrap().words(), "Tablo kopyalandı.");
        let _ = a.update(Act::Take(Place::Chat(1), 2, false).into());
        assert!(a.toast.as_ref().unwrap().words().contains("okunamadı"));
    }
}
