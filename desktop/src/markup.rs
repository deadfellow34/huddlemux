//! What iced draws nothing of when it reads Markdown: tags of HTML, code that is only moved
//! in, and what stands between two lines of dashes. An answer would lose words with them, so
//! its source is written in another way before iced gets it.
use pulldown_cmark::{BrokenLink, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};
use std::{borrow::Cow, collections::HashSet, ops::Range};

mod fed;
pub(crate) use fed::{Fed, News};

/// Tags that only dress what stands between them.
const DRESS: [&str; 20] = [
    "b", "big", "center", "code", "del", "details", "em", "i", "ins", "kbd", "mark", "p", "s",
    "small", "strong", "sub", "summary", "sup", "tt", "u",
];
/// The ones that stand on lines of their own.
const PARTS: [&str; 4] = ["center", "details", "p", "summary"];
/// A new line inside of a line, where a table can stand.
const BREAK: &str = "&#10;";
const FENCE: &str = "~~~~~~~~";
/// Something can come to light in what was hidden before.
const ROUNDS: usize = 4;
/// It has no width and is no sign of Markdown. With it in front, "<" at the beginning of a
/// line is read as in the middle of one: what follows is no block of HTML, which would hide
/// where code begins and ends.
const JOINER: &str = "\u{2060}";

/// A part of the source, and what stands there instead.
type Change = (Range<usize>, String);

/// The names among `DRESS` that a text opens and closes, one bit for each. One that is only
/// opened or only closed is what the sentence is about.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Ends {
    opened: u32,
    closed: u32,
}
/// The bit of a comment that is not closed, and of the sign that would close it.
const COMMENT: u32 = 1 << 31;
/// What a part of an answer says about the parts before and behind it.
#[derive(Clone, Default)]
struct Told {
    ends: Ends,
    /// The numbers that its links ask an address for.
    links: HashSet<String>,
    /// The numbers of the sources that are shown, and whether it has other addresses.
    sources: HashSet<String>,
    addresses: bool,
}
impl Told {
    fn and(mut self, other: Self) -> Self {
        self.ends = self.ends.and(other.ends);
        self.links.extend(other.links);
        self.sources.extend(other.sources);
        self.addresses |= other.addresses;
        self
    }
}
impl Ends {
    fn and(self, other: Self) -> Self {
        Self {
            opened: self.opened | other.opened,
            closed: self.closed | other.closed,
        }
    }
    fn both(self) -> u32 {
        self.opened & self.closed
    }
    fn any(self) -> u32 {
        self.opened | self.closed
    }
}

/// The source that iced is to read, so that every word of `text` is drawn.
pub(crate) fn whole(text: &str) -> Cow<'_, str> {
    written(text, &Told::default()).0
}
/// The same for a part of an answer. Also gives what it says, but for its links.
fn written<'a>(text: &'a str, before: &Told) -> (Cow<'a, str>, Told) {
    let (mut text, mut own) = (crate::drawing::marks::written(text), Told::default());
    if text.contains("-->") {
        own.ends.closed |= COMMENT
    }
    for _ in 0..ROUNDS {
        if !may(&text) || in_code(&text) {
            break;
        }
        let Some(new) = Round::new(&text).run(before, &mut own) else {
            break;
        };
        text = Cow::Owned(new)
    }
    (text, own)
}
/// Whether something of the last part of an answer can be hidden, now that `more` came. What
/// stands before that part stays as it is.
pub(crate) fn near(before: &str, more: &str) -> bool {
    let part = before.trim_end().rfind("\n\n").unwrap_or(0);
    // The signs at the beginning of a line can come one after the other.
    let line = before.rfind('\n').map_or(0, |n| n + 1);
    let begun = Some(&before[line..]).filter(|line| line.len() < 1024);
    let line = [begun.unwrap_or_default(), more].concat();
    let pictured = fed::pictured(before) || line.contains("![");
    let formula = |text: &str| crate::drawing::marks::may(text);
    let other = pictured || formula(&before[part..]) || formula(&line);
    may(&before[part..]) || may(&line) || other
}
/// A quick look before the text is read.
fn may(text: &str) -> bool {
    let moved = |line: &str| {
        let inside = line.trim_start_matches(['>', ' ', '-', '*', '+']);
        let lead = &line[..line.len() - inside.len()];
        let address = inside.starts_with('[') && inside.contains("]:");
        let ruled = ["---", "+++"].contains(&lead.trim_end());
        let below = !lead.is_empty() && inside.starts_with(['|', '#']);
        let mut codes = inside.split('`').skip(1).step_by(2);
        let cut = inside.starts_with('|') && codes.any(|code| code.contains('|'));
        lead.contains("    ") || inside.starts_with('\t') || ruled || address || below || cut
    };
    text.contains('<') || text.lines().any(moved)
}
/// Whether all of it is one block of code that has not ended yet, so that nothing is hidden.
fn in_code(text: &str) -> bool {
    ["```", "~~~"].iter().any(|sign| {
        let line = text.find('\n').unwrap_or(text.len());
        text.starts_with(sign)
            && !text[..line].trim_start_matches(&sign[..1]).contains('`')
            && !text[line..].contains(sign)
    })
}
fn put(text: &str, mut changes: Vec<Change>) -> String {
    changes.sort_by_key(|(at, _)| (at.start, at.end));
    let mut done = String::with_capacity(text.len() + 32);
    let mut from = 0;
    for (at, new) in changes {
        if at.start < from {
            continue;
        }
        done += &text[from..at.start];
        done += &new;
        from = at.end
    }
    done + &text[from..]
}
/// The ones that iced asks for, but for the two that hide what stands between two lines of
/// dashes or pluses: `ruler` sees to these lines.
fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}
fn read(text: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>)> {
    Parser::new_ext(text, options()).into_offset_iter()
}
/// What the page of a file shows: the names and values between two lines of dashes, with
/// which it can begin, say nothing to a reader. An answer can begin like that as well, but
/// there they are its words.
pub(crate) fn page(text: &str) -> &str {
    let first = text.lines().nth(1).unwrap_or_default();
    let key = first.split_once(':').map_or("", |(key, _)| key);
    let plain = |c: char| c.is_ascii_alphanumeric() || "_-".contains(c);
    if key.is_empty() || !key.chars().all(plain) {
        return text;
    }
    let hidden = Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS;
    match Parser::new_ext(text, hidden).into_offset_iter().next() {
        Some((Event::Start(Tag::MetadataBlock(_)), at)) if at.start == 0 => &text[at.end..],
        _ => text,
    }
}

/// A tag, and what it says. The name is None for one that says more than its name.
struct Found {
    at: Range<usize>,
    name: Option<(String, bool)>,
}
/// One reading of the text, and what has to change in it.
struct Round<'a> {
    /// What came.
    plain: &'a str,
    /// The same with a joiner before each "<" at the beginning of a line.
    text: String,
    joiners: Vec<usize>,
    changes: Vec<Change>,
    /// Where a "<" is no beginning of a tag, or has been looked at already.
    known: Vec<Range<usize>>,
    tags: Vec<Found>,
    /// The ends of lines in a paragraph, and how far its first line is moved in.
    breaks: Vec<(Range<usize>, Option<usize>)>,
}
impl<'a> Round<'a> {
    fn new(plain: &'a str) -> Self {
        // Nothing closes a comment that begins after the last sign for it.
        let last = plain.rfind("-->").unwrap_or(0);
        let mut text = String::with_capacity(plain.len() + 64);
        let (mut joiners, mut at) = (Vec::new(), 0);
        for line in plain.split_inclusive('\n') {
            let inside = inside(line);
            let start = at + line.len() - inside.len();
            let comment = inside.starts_with("<!--") && start + 4 <= last;
            text += &line[..line.len() - inside.len()];
            if tagged(inside) && !comment {
                joiners.push(text.len());
                text += JOINER
            }
            text += inside;
            at += line.len()
        }
        Self {
            plain,
            text,
            joiners,
            changes: Vec::new(),
            known: Vec::new(),
            tags: Vec::new(),
            breaks: Vec::new(),
        }
    }
    /// The new text. None if it can stay as it is.
    fn run(mut self, before: &Told, told: &mut Told) -> Option<String> {
        self.look(before, told);
        let own = &mut told.ends;
        for tag in &self.tags {
            if let Some((name, closes)) = &tag.name
                && let Some(n) = DRESS.iter().position(|dress| dress == name)
            {
                let ends = if *closes {
                    &mut own.closed
                } else {
                    &mut own.opened
                };
                *ends |= 1 << n
            }
        }
        self.dress(before.ends.and(*own).both());
        let bare = self.bare(own);
        self.lines(bare);
        if self.changes.is_empty() {
            return None;
        }
        let joiners = self.joiners.iter().map(|&at| at..at + JOINER.len());
        self.changes.extend(joiners.map(|at| (at, String::new())));
        Some(put(&self.text, self.changes))
    }
    /// The place in what came.
    fn came(&self, at: usize) -> usize {
        at - self.joiners.partition_point(|joiner| *joiner < at) * JOINER.len()
    }
    fn look(&mut self, before: &Told, own: &mut Told) {
        let text = std::mem::take(&mut self.text);
        let parser = Parser::new_ext(&text, options());
        let addresses = parser.reference_definitions().iter();
        let addresses: Vec<_> = addresses
            .map(|(name, to)| (name.to_owned(), to.dest.to_string(), to.span.start))
            .collect();
        let (mut links, mut item) = (HashSet::new(), Short::default());
        let mut code: Option<Vec<Range<usize>>> = None;
        let (mut moved, mut columns) = (None, 0);
        let mut ruled = None;
        for (event, at) in parser.into_offset_iter() {
            if item.meets(&event) {
                let under = under(&text, at.start);
                self.changes
                    .push((at.start..at.start, format!("\n{under}")))
            }
            self.changes.extend(ruler(&text, &event, &at, &mut ruled));
            match event {
                Event::InlineHtml(_) => {
                    self.known.push(at.clone());
                    let name = name(&text[at.clone()]);
                    // A tag that is shown can have lines as well.
                    let ends = text[at.clone()].match_indices('\n');
                    let ends = ends.map(|(n, _)| (at.start + n..at.start + n + 1, moved));
                    self.breaks.extend(ends);
                    self.tags.push(Found { at, name })
                }
                Event::Start(Tag::HtmlBlock) => {
                    comments(&text, at.clone(), &mut self.changes);
                    self.known.push(at)
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    self.known.push(at);
                    if kind == CodeBlockKind::Indented {
                        code = Some(Vec::new())
                    }
                }
                Event::Text(_) if let Some(lines) = &mut code => lines.push(at),
                Event::End(TagEnd::CodeBlock) => {
                    if let Some(lines) = code.take() {
                        fenced(&text, &lines, &mut self.changes)
                    }
                }
                Event::Code(_) => {
                    self.joined(&text, &at);
                    self.known.push(at)
                }
                Event::Start(Tag::Link {
                    link_type: LinkType::Autolink | LinkType::Email,
                    ..
                }) => self.known.push(at),
                Event::Start(Tag::Link { id, .. } | Tag::Image { id, .. }) => {
                    links.insert(id.to_lowercase());
                }
                Event::Start(Tag::Paragraph) => {
                    let line = text[..at.start].rfind('\n').map_or(0, |n| n + 1);
                    moved = Some(at.start - line)
                }
                Event::Start(Tag::Item) => moved = None,
                Event::Start(Tag::Table(all)) => columns = all.len(),
                Event::Start(Tag::TableRow) => {
                    let pipes = surplus(&text[at.clone()], columns).into_iter();
                    let pipes = pipes.map(|n| (at.start + n..at.start + n, "\\".into()));
                    self.changes.extend(pipes)
                }
                Event::SoftBreak | Event::HardBreak => self.breaks.push((at, moved)),
                _ => {}
            }
        }
        if before.addresses || !sources(&addresses, &links, &before.links) {
            own.addresses |= !addresses.is_empty()
        } else {
            for (name, _, at) in addresses {
                own.sources.insert(name);
                self.changes.push((at..at, "\\".into()));
                let above = text[..at].strip_suffix('\n');
                if let Some(above) = above.map(|above| above.trim_end_matches('\r').len()) {
                    self.changes.push((above..above, "  ".into()))
                }
            }
        }
        self.text = text
    }
    /// Code in a sentence can have lines that begin with a tag. Without a joiner that line would
    /// be a block of HTML, and a "\\" would be drawn in code: it goes on in the line above.
    fn joined(&mut self, text: &str, code: &Range<usize>) {
        let first = self.joiners.partition_point(|at| *at < code.start);
        for at in self.joiners[first..]
            .iter()
            .take_while(|at| **at < code.end)
        {
            // The signs of a quotation, but not a number that is part of the code.
            let line = text[..*at].rfind('\n').map_or(0, |n| n + 1);
            let lead =
                text[line..*at].len() - text[line..*at].trim_start_matches([' ', '\t', '>']).len();
            let above = text[..line].trim_end_matches(['\r', '\n']).len();
            self.changes.push((above..line + lead, " ".into()))
        }
    }
    /// Takes away what only dresses a text, and lets the reader see every other tag.
    fn dress(&mut self, both: u32) {
        let first = self.changes.len();
        for tag in &self.tags {
            let source = &self.text[tag.at.clone()];
            let known = tag.name.as_ref().map_or("", |(name, _)| name);
            let dress = DRESS.iter().position(|name| *name == known);
            let new = if source.starts_with("<!--") && source.len() > 6 {
                Some("")
            } else if known == "br" {
                // At the end of a line, and inside of one.
                let ends = self.text[tag.at.end..].trim_start_matches([' ', '\r']);
                Some(match ends.is_empty() || ends.starts_with('\n') {
                    true => "  ",
                    false => BREAK,
                })
            } else {
                dress.filter(|n| both & 1 << n != 0).map(|_| "")
            };
            self.changes.push(match new {
                Some(new) => (tag.at.clone(), new.into()),
                None => (tag.at.start..tag.at.start, "\\".into()),
            })
        }
        self.apart(first)
    }
    /// "<p>Bir</p><p>İki</p>" are two lines and not one word. The changes of the tags begin at
    /// `first`.
    fn apart(&mut self, first: usize) {
        let blanks = |text: &str| text.len() - text.trim_start_matches(' ').len();
        // Something was said in this line, and a part of its own begins or has ended.
        let (mut apart, mut end) = (false, usize::MAX);
        for (n, tag) in self.tags.iter().enumerate() {
            let (new, at) = (&mut self.changes[first + n], tag.at.clone());
            let follows = end == at.start;
            let name = tag.name.as_ref();
            let own = name.filter(|(name, _)| PARTS.contains(&name.as_str()));
            apart &= follows;
            if !new.1.is_empty() {
                if apart && new.1 == "\\" {
                    new.1.insert_str(0, BREAK)
                }
                apart = false
            } else if let Some((_, closes)) = own {
                let before = self.text[..at.start].trim_end_matches(' ');
                let begins = before.is_empty() || before.ends_with(['\n', '\r', '|', '\u{2060}']);
                apart |= *closes || !follows && !begins
            }
            let rest = &self.text[at.end..];
            end = at.end + blanks(rest);
            let next = self.tags.get(n + 1).is_some_and(|tag| tag.at.start == end);
            let over = |c: char| "\n\r|".contains(c);
            if apart && !next && !self.text[end..].chars().next().is_none_or(over) {
                *new = (at.start..end, BREAK.into())
            }
        }
    }
    /// The lines of a block of HTML stay lines, and are not moved in so far that they
    /// become code.
    fn lines(&mut self, bare: bool) {
        let within = |all: &[Range<usize>], at: usize| {
            let next = all.partition_point(|range| range.start <= at);
            next > 0 && at < all[next - 1].end
        };
        let begins = |tag: &Found| {
            let joiner = tag.at.start.checked_sub(JOINER.len());
            joiner.is_some_and(|at| self.joiners.binary_search(&at).is_ok())
        };
        // Without a sign at the beginning of a line there is no block of HTML.
        if self.breaks.is_empty() || !bare && !self.tags.iter().any(begins) {
            return;
        }
        let block = |(event, at)| matches!(event, Event::Start(Tag::HtmlBlock)).then_some(at);
        let blocks: Vec<_> = read(self.plain).filter_map(block).collect();
        for (at, moved) in &self.breaks {
            if !within(&blocks, self.came(at.start)) {
                continue;
            }
            self.changes.push((at.start..at.start, "  ".into()));
            let line = &self.text[at.end..];
            let blanks = line.len() - line.trim_start_matches(' ').len();
            if let Some(moved) = moved.filter(|moved| *moved < blanks) {
                self.changes
                    .push((at.end + moved..at.end + blanks, String::new()))
            }
        }
    }
    /// A "<" at the beginning of a line that begins no whole tag would still hide the line.
    fn bare(&mut self, own: &mut Ends) -> bool {
        let known = self.changes.len();
        for joiner in &self.joiners {
            let at = joiner + JOINER.len();
            let next = self.known.partition_point(|range| range.start <= at);
            if next == 0 || self.known[next - 1].end <= at {
                self.changes.push((at..at, "\\".into()));
                if self.text[at..].starts_with("<!--") {
                    own.opened |= COMMENT
                }
            }
        }
        self.changes.len() > known
    }
}
/// The name of a tag, and whether it closes one. None for one that says more than its name.
fn name(tag: &str) -> Option<(String, bool)> {
    let inner = tag.strip_prefix('<')?.strip_suffix('>')?;
    let inner = inner.trim_end_matches('/').trim_end();
    let (name, closes) = match inner.strip_prefix('/') {
        Some(name) => (name, true),
        None => (inner, false),
    };
    let (name, more) = name.split_once(char::is_whitespace).unwrap_or((name, ""));
    let more = more.trim_start();
    (more.is_empty() || more == "open" || more.starts_with("align="))
        .then(|| (name.to_ascii_lowercase(), closes))
}
/// The text of a list item without empty lines. iced would draw it as the beginning of the
/// table or the heading that comes right below it.
#[derive(Default)]
struct Short {
    block: bool,
    text: bool,
}
impl Short {
    /// Whether such a block begins right below such a text.
    fn meets(&mut self, event: &Event) -> bool {
        let below = match event {
            Event::Start(Tag::Table(_) | Tag::Heading { .. }) => self.text,
            _ => false,
        };
        match event {
            Event::Text(_) | Event::Code(_) => self.text |= !self.block,
            Event::Start(
                Tag::Paragraph | Tag::Table(_) | Tag::Heading { .. } | Tag::CodeBlock(_),
            ) => (self.block, self.text) = (true, false),
            Event::End(
                TagEnd::Paragraph | TagEnd::Table | TagEnd::Heading(_) | TagEnd::CodeBlock,
            ) => self.block = false,
            Event::Start(Tag::Item | Tag::List(_) | Tag::BlockQuote(_))
            | Event::End(TagEnd::Item) => self.text = false,
            _ => {}
        }
        below
    }
}
/// What has to stand at the beginning of a line below this place, so that it belongs to the
/// same list or quotation.
pub(crate) fn under(text: &str, at: usize) -> String {
    let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let sign = |c: char| if c == '>' || c == '\t' { c } else { ' ' };
    text[line..at].chars().map(sign).collect()
}
/// A "|" in code ends the cell of a table as well, and what is too much for the row is not
/// drawn. Where such signs are in a row that has more cells than the table has columns.
pub(crate) fn surplus(row: &str, columns: usize) -> Vec<usize> {
    let (bytes, mut at) = (row.as_bytes(), 0);
    let (mut pipes, mut code) = (Vec::new(), None);
    while at < bytes.len() {
        let long = bytes[at..].iter().take_while(|b| **b == b'`').count();
        match (bytes[at], code) {
            (b'\\', _) if bytes.get(at + 1) == Some(&b'|') => at += 1,
            (b'\\', None) => at += 1,
            (b'|', _) => pipes.push((at, code.is_some())),
            (b'`', Some(open)) if open == long => code = None,
            (b'`', None) if row[at + long..].contains(&row[at..at + long]) => code = Some(long),
            _ => {}
        }
        at += long.max(1)
    }
    let empty = |text: &str| text.trim().is_empty();
    pipes.retain(|(at, _)| !empty(&row[..*at]) && !empty(&row[at + 1..]));
    let over = (pipes.len() + 1).saturating_sub(columns);
    let coded = pipes.iter().filter(|(_, code)| *code);
    coded.take(over).map(|(at, _)| *at).collect()
}
/// What stands in a line behind the signs of the list or the quotation that it is in.
pub(crate) fn inside(line: &str) -> &str {
    let mut rest = line;
    loop {
        rest = rest.trim_start_matches([' ', '\t', '>']);
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let sign = match digits {
            0 => rest.starts_with(['-', '*', '+']),
            _ => rest[digits..].starts_with(['.', ')']),
        };
        let mark = digits + 1;
        if sign && rest[mark..].starts_with([' ', '\t']) {
            rest = &rest[mark..]
        } else if ["[ ] ", "[x] ", "[X] "].iter().any(|t| rest.starts_with(t)) {
            rest = &rest[4..]
        } else {
            return rest;
        }
    }
}
fn tagged(text: &str) -> bool {
    let sign = |c: char| c.is_ascii_alphabetic() || "/!?".contains(c);
    text.strip_prefix('<')
        .is_some_and(|rest| rest.starts_with(sign))
}
/// "[1]: https://…" is an address for the links of the text, and is not drawn. In a list of
/// sources that no link leads to, these are words of the answer.
fn sources(
    all: &[(String, String, usize)],
    links: &HashSet<String>,
    before: &HashSet<String>,
) -> bool {
    all.iter().all(|(name, to, _)| {
        let linked = links.contains(name) || before.contains(name);
        numbered(name) && to.starts_with("http") && !linked
    })
}
/// "1" or "^1"
fn numbered(name: &str) -> bool {
    let number = name.strip_prefix('^').unwrap_or(name);
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
}
/// The numbers that the links of a text ask an address for, also those without one.
fn linked(text: &str) -> HashSet<String> {
    let mut all = HashSet::new();
    let without = |link: BrokenLink| {
        all.insert(link.reference.into_string());
        None
    };
    let events = Parser::new_with_broken_link_callback(text, options(), Some(without));
    let with: Vec<_> = events
        .filter_map(|event| match event {
            Event::Start(Tag::Link { id, .. } | Tag::Image { id, .. }) => Some(id.into_string()),
            _ => None,
        })
        .collect();
    all.extend(with);
    all.retain(|name| numbered(name));
    all
}
/// Comments in a block of HTML are no words of the answer.
fn comments(text: &str, block: Range<usize>, all: &mut Vec<Change>) {
    let source = &text[block.clone()];
    if !source.trim_start().starts_with("<!--") {
        let at = block.start + source.find('<').unwrap_or(0);
        return all.push((at..at, "\\".into()));
    }
    let (mut at, mut closes) = (block.start, true);
    while let Some(n) = text[at..block.end].find("<!--") {
        let start = at + n;
        at = start + 4;
        let end = closes.then(|| text[at..block.end].find("-->")).flatten();
        closes = end.is_some();
        match end {
            Some(n) => {
                at += n + 3;
                all.push((start..at, String::new()))
            }
            None => all.push((start..start, "\\".into())),
        }
    }
}
/// Two lines of dashes or pluses hide what stands between them, when text begins right below
/// the first one. The second one can come much later, so each such line is written with other
/// signs, or as signs that mean nothing. `last` is where the last one ends.
fn ruler(text: &str, event: &Event, at: &Range<usize>, last: &mut Option<usize>) -> Option<Change> {
    let line = |at: usize| text[at..].lines().next().unwrap_or_default();
    let empty = |line: &str| line.trim().is_empty();
    let below = |at: usize| text[at..].lines().nth(1).is_some_and(|line| !empty(line));
    let (at, new) = match event {
        // The line below the last text of such a part would make a heading of it.
        Event::End(TagEnd::Heading(_)) => {
            let from = (*last)?;
            let under = text[..at.end].trim_end().rfind('\n')? + 1;
            let one = under > from && !text[from..under].lines().skip(1).any(empty);
            (one.then_some(under)?, "***")
        }
        Event::Rule if below(at.start) => (at.start, "***"),
        Event::Start(Tag::Paragraph | Tag::Heading { .. } | Tag::Table(_)) if below(at.start) => {
            (at.start, "\\+++")
        }
        _ => return None,
    };
    let sign = if new == "***" { "---" } else { "+++" };
    if at > 0 && !text[..at].ends_with('\n') || line(at).trim_end() != sign {
        return None;
    }
    *last = Some(at + 3);
    Some((at..at + 3, new.into()))
}
/// Code that is moved in by four blanks gets a line of signs before and after it.
fn fenced(text: &str, lines: &[Range<usize>], all: &mut Vec<Change>) {
    let (Some(first), Some(last)) = (lines.first(), lines.last()) else {
        return;
    };
    // The blanks that make a line code, and what stands before them: the list or the
    // quotation that the code is in.
    let lead = |at: usize| {
        let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
        let before = &text[line..at];
        let blanks = match before.strip_suffix('\t') {
            Some(_) => 1,
            None => before.len() - before.trim_end_matches(' ').len(),
        };
        at - blanks.min(4)..at
    };
    let begin = lead(first.start);
    let under = under(text, begin.start);
    all.push((begin, format!("{FENCE}\n{under}")));
    for both in lines.windows(2) {
        // A line can come in more than one part.
        if text[..both[0].end].ends_with('\n') {
            all.push((lead(both[1].start), String::new()))
        }
    }
    let gap = if text[..last.end].ends_with('\n') {
        ""
    } else {
        "\n"
    };
    all.push((last.end..last.end, format!("{gap}{under}{FENCE}\n")))
}

#[cfg(test)]
mod tests;
