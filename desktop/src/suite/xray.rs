//! Local budget inspection. Read file contents only on explicit excerpt requests.
use super::{Act, App, Dialog, El, Ink, Look, Msg, Task, blocking, extra, glyph, press, small};
use crate::{app::Tab, lang::pick, view::cut};
use huddlemux_core::{handoff, model::clean};
use iced::widget::{column, row};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct State {
    tab: u64,
    sequence: u64,
    rules: Option<String>,
    parts: Vec<(String, usize)>,
    removable: usize,
    files: Vec<(String, bool, Option<usize>)>,
    bytes: usize,
    repeated: usize,
    risks: Vec<usize>,
    reading: bool,
    draft: Draft,
    undo: Vec<Draft>,
    preview: String,
    range: String,
    failed: bool,
    sources: Vec<(u64, usize)>,
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Range(String),
    Source(u64),
    Edit(u64, Change),
    Excerpt(u64, usize, Option<String>),
    Rules(u64, String, Vec<(String, Option<usize>)>),
    Sizes(u64, Vec<Option<usize>>),
}

#[derive(Clone, Debug)]
pub enum Change {
    Remove(usize),
    DropFile(usize),
    Lines(Option<usize>, bool),
    Undo,
}

#[derive(Default, Clone, PartialEq)]
struct Draft {
    text: String,
    along: crate::along::Along,
    pictures: Vec<crate::pictures::Shot>,
}
impl Draft {
    fn capture(tab: &Tab) -> Self {
        Self {
            text: tab.draft.text(),
            along: tab.along.clone(),
            pictures: tab.pictures.clone(),
        }
    }
    fn restore(self, tab: &mut Tab) {
        use iced::widget::text_editor::{Action, Content, Motion};
        if tab.draft.text() != self.text {
            tab.draft = Content::with_text(&self.text);
            tab.draft.perform(Action::Move(Motion::DocumentEnd));
        }
        tab.along = self.along;
        tab.pictures = self.pictures;
    }
    fn remove(&mut self, index: usize) -> bool {
        let typed = !self.text.trim().is_empty();
        if typed && index == 0 {
            self.text.clear();
            return true;
        }
        self.along.remove_text_part(index - usize::from(typed))
    }

    fn drop_file(&mut self, index: usize, name: &str) -> bool {
        if index < self.pictures.len() {
            self.pictures.remove(index);
            return true;
        }
        let Some(path) = name.strip_prefix('@') else {
            return false;
        };
        let quoted = format!("@\"{path}\"");
        let mut found = false;
        for needle in [quoted.as_str(), name] {
            let matches: Vec<_> = self
                .text
                .match_indices(needle)
                .filter_map(|(i, _)| {
                    let end = i + needle.len();
                    let whole = (i == 0 || self.text[..i].ends_with(char::is_whitespace))
                        && (end == self.text.len()
                            || self.text[end..].starts_with(char::is_whitespace));
                    whole.then_some(i..end)
                })
                .collect();
            for range in matches.into_iter().rev() {
                self.text.replace_range(range, "");
                found = true;
            }
        }
        found
    }
}

fn excerpt(text: &str, range: &str, error: bool) -> Option<String> {
    let (start, end) = if error {
        let start = text
            .lines()
            .enumerate()
            .filter(|(_, line)| {
                let line = line.to_lowercase();
                ["error", "failed", "panic", "exception", "hata", "fatal"]
                    .iter()
                    .any(|w| line.contains(w))
            })
            .map(|(i, _)| i + 1)
            .last()?;
        (start, start + 39)
    } else {
        let range = range.trim();
        let (a, b) = range.split_once('-').unwrap_or((range, range));
        let (a, b): (usize, usize) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
        if a == 0 || a > b || b > text.lines().count() {
            return None;
        }
        (a, b)
    };
    let selected = text
        .lines()
        .skip(start - 1)
        .take(end - start + 1)
        .collect::<Vec<_>>()
        .join("\n");
    (!selected.trim().is_empty()).then_some(selected)
}

const LIMIT: usize = 2 * 1024 * 1024;
fn read_excerpt(
    path: &std::path::Path,
    selected: Option<&huddlemux_core::picture::Picture>,
    range: &str,
    error: bool,
) -> Option<String> {
    use std::io::Read;
    if text_file_size(path)? > LIMIT {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    if let Some(pic) = selected {
        pic.verify_selection(&meta).ok()?;
    }
    let mut text = String::new();
    file.take(LIMIT as u64 + 1).read_to_string(&mut text).ok()?;
    if text.len() > LIMIT || text.contains('\0') {
        return None;
    }
    excerpt(&text, range, error)
}

// Index long, nontrivial lines only. Cap history work even with huge tool output.
// Equal lines count once per extra occurrence, regardless of prior frequency.
#[cfg(test)]
fn duplicate_bytes<'a>(draft: &'a str, previous: impl Iterator<Item = &'a str>) -> usize {
    duplicates(draft, previous.map(|text| (0, text))).0
}
fn duplicates<'a>(
    draft: &'a str,
    previous: impl Iterator<Item = (u64, &'a str)>,
) -> (usize, Vec<(u64, usize)>) {
    let mut lines = HashMap::new();
    let mut room = 512 * 1024;
    for (doc, text) in previous.take(128) {
        let size = room.min(text.len());
        let text = &text[..text.floor_char_boundary(size)];
        for line in text.lines().map(str::trim).filter(|s| s.len() >= 32) {
            lines.entry(line).or_insert(Some(doc));
        }
        room -= size;
        if room == 0 {
            break;
        }
    }
    let mut sources = Vec::new();
    let mut repeated = 0;
    let mut seen = HashSet::new();
    for (i, line) in draft
        .lines()
        .map(str::trim)
        .enumerate()
        .filter(|(_, s)| s.len() >= 32)
    {
        if let Some(doc) = lines.get(line) {
            repeated += line.len();
            if let Some(doc) = doc
                && seen.insert(*doc)
            {
                sources.push((*doc, i + 1));
            }
        } else {
            lines.insert(line, None);
        }
    }
    (repeated, sources)
}
fn estimate(n: usize) -> String {
    format!("≈ {}–{} token", n.div_ceil(4), n.div_ceil(2))
}
fn share(n: usize, total: usize) -> f64 {
    if total == 0 {
        return 0.;
    }
    (n.min(total) as f64 * 100.) / total as f64
}

// Resolve only project-relative mentions in the draft, never paths in
// quoted history or attachments. Keep even broken links out of size probes.
fn mentioned(dir: &std::path::Path, draft: &str) -> Vec<(String, Option<usize>)> {
    use std::path::{Component, Path};
    let mut rest = draft;
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    while !rest.trim_start().is_empty() && found.len() < 64 {
        let word = rest.trim_start();
        let Some(after) = word.strip_prefix('@') else {
            rest = &word[word.find(char::is_whitespace).unwrap_or(word.len())..];
            continue;
        };
        let name = if let Some(quoted) = after.strip_prefix('"') {
            let Some((name, end)) = quoted.split_once('"') else {
                break;
            };
            rest = end;
            name
        } else {
            let (name, end) =
                after.split_at(after.find(char::is_whitespace).unwrap_or(after.len()));
            rest = end;
            name
        };
        if name.len() > 1024 || Path::new(name).extension().is_none() || !seen.insert(name) {
            continue;
        }
        let mut path = dir.to_path_buf();
        let safe = Path::new(name).components().all(|part| match part {
            Component::CurDir => true,
            Component::Normal(part) => {
                path.push(part);
                path.symlink_metadata().is_ok_and(|m| !m.is_symlink())
            }
            _ => false,
        });
        found.push((
            clean(name),
            (safe && clean(name) == name)
                .then(|| text_file_size(&path))
                .flatten(),
        ));
    }
    found
}
// Only a hypothetical full-text read. Do not read or upload local attachments.
fn text_file_size(path: &std::path::Path) -> Option<usize> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "txt"
            | "md"
            | "log"
            | "rs"
            | "toml"
            | "json"
            | "jsonl"
            | "xml"
            | "html"
            | "css"
            | "yaml"
            | "yml"
            | "ts"
            | "js"
            | "tsx"
            | "jsx"
            | "py"
            | "java"
            | "csv"
            | "sql"
            | "sh"
            | "c"
            | "cpp"
            | "cs"
            | "h"
            | "go"
            | "swift"
            | "kt"
            | "rb"
            | "php"
            | "ps1"
            | "vue"
            | "diff"
            | "patch"
    ) {
        return None;
    }
    let m = path.symlink_metadata().ok()?;
    if !m.is_file() {
        return None;
    }
    usize::try_from(m.len()).ok()
}
impl State {
    fn inspect(t: &Tab, sequence: u64) -> Self {
        let mut message = t.written().text;
        let typed = t.draft.text().trim_end().len();
        let mut parts = t.along.text_sizes(typed);
        if typed > 0 {
            parts.insert(0, (pick("Mesaj", "Message").into(), typed))
        }
        let removable = parts.len();
        if let Some(prefix) = t
            .carry
            .as_ref()
            .map(|p| p.prefix.as_str())
            .filter(|s| !s.is_empty())
        {
            parts.push((
                pick("Geçmiş aktarımı", "Carried history").into(),
                prefix.len(),
            ));
            message.insert_str(0, prefix);
        }
        let previous = t.docs.iter().rev().take(32);
        let history = previous.clone().map(|d| (d.key, d.raw.as_str()));
        let steps = previous
            .filter_map(|d| d.attempt.as_deref().map(|a| (d.key, a)))
            .flat_map(|(key, a)| {
                a.steps
                    .iter()
                    .rev()
                    .take(8)
                    .map(move |s| (key, s.output.as_str()))
            });
        let (repeated, sources) = duplicates(&message, history.chain(steps));
        let mut names = HashSet::new();
        for d in t.docs.iter().rev().take(32) {
            names.extend(d.pictures.iter().map(|p| &p.file.path));
        }
        let files = t
            .pictures
            .iter()
            .map(|p| (clean(&p.file.name()), !names.insert(&p.file.path), None))
            .collect();
        let risks = handoff::scan(&message)
            .into_iter()
            .map(|f| f.line)
            .take(10)
            .collect();
        Self {
            tab: t.id,
            sequence,
            parts,
            removable,
            files,
            bytes: message.len(),
            repeated,
            risks,
            reading: t.along.reads(),
            rules: None,
            draft: Draft::capture(t),
            preview: cut(&handoff::redact(&message), 1200),
            sources,
            ..Self::default()
        }
    }
}
impl App {
    fn can_reduce(&self, seq: u64) -> bool {
        let s = &self.extra.suite.xray;
        let t = self.current();
        s.sequence == seq
            && t.id == s.tab
            && !s.reading
            && !t.brings()
            && !t.answering()
            && !t.opening.pending()
            && t.draft.text() == s.draft.text
            && t.pictures == s.draft.pictures
            && t.along == s.draft.along
    }

    fn replace_xray(&mut self, draft: Draft, record: bool) -> Task<Msg> {
        let s = &mut self.extra.suite.xray;
        let mut undo = std::mem::take(&mut s.undo);
        if record {
            undo.push(std::mem::take(&mut s.draft));
            if undo.len() > 8 {
                undo.remove(0);
            }
        }
        let range = std::mem::take(&mut s.range);
        draft.restore(self.tab());
        let task = self.xray_act(Action::Open);
        self.extra.suite.xray.undo = undo;
        self.extra.suite.xray.range = range;
        task
    }
    pub(super) fn xray_act(&mut self, a: Action) -> Task<Msg> {
        match a {
            Action::Open => {
                let seq = self.extra.suite.xray.sequence.wrapping_add(1);
                self.extra.suite.xray = State::inspect(self.current(), seq);
                let paths = crate::pictures::paths(&self.current().pictures);
                if !paths.is_empty() && self.current().ssh.is_some() {
                    return blocking(
                        move || paths.iter().map(|p| text_file_size(p)).collect(),
                        move |sizes| Act::Xray(Action::Sizes(seq, sizes)).into(),
                    );
                }
                if self.current().ssh.is_none() {
                    let dir = self.current().chat.cwd.clone();
                    if dir.is_absolute() {
                        let draft = self.current().draft.text();
                        return blocking(
                            move || {
                                let rules = [
                                    "AGENTS.md",
                                    "CLAUDE.md",
                                    "GEMINI.md",
                                    "CODEX.md",
                                    ".cursorrules",
                                    "huddlemux.toml",
                                ]
                                .into_iter()
                                .filter(|name| {
                                    dir.join(name).symlink_metadata().is_ok_and(|m| m.is_file())
                                })
                                .collect::<Vec<_>>()
                                .join(", ");
                                (rules, mentioned(&dir, &draft))
                            },
                            move |(names, files)| {
                                Act::Xray(Action::Rules(seq, names, files)).into()
                            },
                        );
                    }
                }
            }
            Action::Range(value) => self.extra.suite.xray.range = value.chars().take(24).collect(),
            Action::Source(doc) => {
                let tab = self.current().id;
                if self.extra.suite.xray.tab == tab
                    && self.current().docs.iter().any(|d| d.key == doc)
                {
                    return self
                        .update(extra::Act::Leave.into())
                        .chain(Task::done(crate::walk::Act::To(tab, doc).into()));
                }
            }
            Action::Edit(seq, change) if self.can_reduce(seq) => {
                let s = &self.extra.suite.xray;
                let mut draft = s.draft.clone();
                match change {
                    Change::Undo => {
                        if let Some(old) = self.extra.suite.xray.undo.pop() {
                            return self.replace_xray(old, false);
                        }
                    }
                    Change::Remove(i) if draft.remove(i) => return self.replace_xray(draft, true),
                    Change::DropFile(i) => {
                        if let Some((name, ..)) = s.files.get(i)
                            && draft.drop_file(i, name)
                        {
                            return self.replace_xray(draft, true);
                        }
                    }
                    Change::Lines(None, error) => {
                        if let Some(text) = excerpt(&draft.text, &s.range, error) {
                            draft.text = text;
                            return self.replace_xray(draft, true);
                        }
                    }
                    Change::Lines(Some(i), error) => {
                        let Some((name, _, Some(_))) = s.files.get(i) else {
                            return Task::none();
                        };
                        let name = name.clone();
                        let selected = draft.pictures.get(i).map(|s| s.file.clone());
                        let dir = self.current().chat.cwd.clone();
                        let range = s.range.clone();
                        return blocking(
                            move || {
                                let path = match &selected {
                                    Some(pic) => pic.path.clone(),
                                    None => {
                                        let path = name.strip_prefix('@')?;
                                        let safe = mentioned(&dir, &draft.text)
                                            .into_iter()
                                            .any(|(n, size)| n == path && size.is_some());
                                        if !safe {
                                            return None;
                                        }
                                        dir.join(path)
                                    }
                                };
                                read_excerpt(&path, selected.as_ref(), &range, error)
                            },
                            move |result| Act::Xray(Action::Excerpt(seq, i, result)).into(),
                        );
                    }
                    _ => {}
                }
                self.extra.suite.xray.failed = true;
            }
            Action::Excerpt(seq, i, result)
                if self.can_reduce(seq)
                    && matches!(
                        self.extra.card,
                        Some(super::Card::Suite(super::DialogKind::Xray))
                    ) =>
            {
                let s = &self.extra.suite.xray;
                let mut draft = s.draft.clone();
                if let Some(text) = result
                    && let Some((name, ..)) = s.files.get(i)
                    && draft.drop_file(i, name)
                {
                    let label = name.trim_start_matches('@');
                    let body = crate::git::sheet::fenced("", &text);
                    draft.text = format!("{}\n\n{label}\n{body}", draft.text.trim_end())
                        .trim_start_matches('\n')
                        .to_owned();
                    if draft.along.spoken(draft.text.clone()).len() <= crate::composer::MOST {
                        return self.replace_xray(draft, true);
                    }
                }
                self.extra.suite.xray.failed = true;
            }
            Action::Rules(seq, names, files) if seq == self.extra.suite.xray.sequence => {
                let s = &mut self.extra.suite.xray;
                s.rules = Some(names);
                s.files.extend(
                    files
                        .into_iter()
                        .map(|(name, size)| (format!("@{name}"), false, size)),
                );
            }
            Action::Sizes(seq, sizes) if seq == self.extra.suite.xray.sequence => {
                for (row, size) in self.extra.suite.xray.files.iter_mut().zip(sizes) {
                    row.2 = size;
                }
            }
            _ => {}
        }
        Task::none()
    }
    pub(super) fn xray_card(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let s = &self.extra.suite.xray;
        let mut body = column![small(
            "Yerel önizleme · Hiçbir içerik gönderilmedi.",
            c.muted
        )]
        .spacing(8);
        if s.tab != t.id {
            body = body.push(small("Sohbet değişti. Yenile.", c.gold));
        } else {
            body=body.push(small(format!("{} · {} · {}",t.chat.connection.label(),crate::lang::say(t.chat.mode.label()),estimate(s.bytes)),c.fg))
                .push(small("Metin için 2–4 bayt/token. Dosya içeriği, görseller ve sağlayıcının eklediği bağlam hariç.",c.muted));
            if s.reading {
                body = body.push(small("Ekler yükleniyor. Bitince yenile.", c.gold))
            }
            let context = t.state.context_snapshot();
            if let Some((used, capacity)) = context
                .used
                .zip(context.capacity)
                .filter(|(u, d)| u <= d && *d > 0)
            {
                let high = used.saturating_add(s.bytes.div_ceil(2) as u64);
                let color = if high >= capacity { c.gold } else { c.mint };
                body = body
                    .push(small(
                        format!(
                            "{} · {} / {} + {}",
                            crate::lang::say("Son bağlam ve taslak tahmini"),
                            used,
                            capacity,
                            estimate(s.bytes)
                        ),
                        color,
                    ))
                    .push(crate::details::gauge(
                        100. * high as f64 / capacity as f64,
                        color,
                        c.edge,
                    ));
                if high >= capacity {
                    body = body.push(small("Metin tahmini bağlam sınırına ulaşabilir.", c.gold));
                }
            }
            let seq = s.sequence;
            let enabled = self.can_reduce(seq);
            let edit = |change| enabled.then(|| Act::Xray(Action::Edit(seq, change)).into());
            let lines = |index| {
                row![
                    super::press_small(
                        "Satırları kullan",
                        Look::Outline,
                        edit(Change::Lines(index, false))
                    ),
                    super::press_small("Son hata", Look::Outline, edit(Change::Lines(index, true))),
                ]
                .spacing(5)
            };
            body = body
                .push(crate::kit::heading("Gönderilecek metin", c))
                .push(small(&s.preview, c.fg))
                .push(small("Değişiklikler taslağa uygulanır. Son hata en fazla 40 satır alır. Dosya seçimi, en çok 2 MiB UTF-8 metni yerel olarak okur ve dosyanın yerine seçili metni koyar.", c.muted))
                .push(row![
                    super::field("Satır aralığı (ör. 5-12)", &s.range)
                        .on_input(|v| Act::Xray(Action::Range(v)).into()),
                    super::press_small("Geri al", Look::Outline, if s.undo.is_empty() { None } else { edit(Change::Undo) }),
                ].spacing(6));
            if !enabled {
                body = body.push(small("Taslak değişti veya meşgul. Yenile.", c.gold));
            }
            if s.failed {
                body = body.push(small("Kesit alınamadı. Satır aralığını, hata kaydını ve dosyanın değişmediğini denetle.", c.gold));
            }
            let total = s.parts.iter().map(|(_, size)| size).sum();
            if total > 0 {
                body = body.push(crate::kit::heading("Metin payları", c));
            }
            for (i, (label, n)) in s.parts.iter().enumerate() {
                let percent = share(*n, total);
                body = body
                    .push(small(
                        format!("{} · {} · {percent:.1}%", cut(label, 76), estimate(*n)),
                        c.fg,
                    ))
                    .push(crate::details::gauge(percent, c.mint, c.edge));
                let typed = !s.draft.text.trim().is_empty();
                if i < s.removable {
                    let mut controls = row![super::press_small(
                        "Çıkar",
                        Look::Outline,
                        edit(Change::Remove(i))
                    )]
                    .spacing(5);
                    if typed && i == 0 {
                        controls = controls.push(lines(None));
                    }
                    body = body.push(controls);
                }
            }
            if !s.risks.is_empty() {
                body = body
                    .push(small(
                        "Olası gizli bilgi. Göndermeden önce şu satırları kontrol et.",
                        c.red,
                    ))
                    .push(small(format!("{:?}", s.risks), c.gold))
            }
            if s.repeated > 0 {
                body = body.push(small(
                    format!(
                        "{} · {}",
                        pick("Tekrarlanan satırlar", "Repeated lines"),
                        estimate(s.repeated)
                    ),
                    c.gold,
                ));
            }
            for &(doc, line) in &s.sources {
                body = body.push(super::press_small(
                    format!(
                        "{} · {line}",
                        crate::lang::say("Tekrarın kaynağına git · satır")
                    ),
                    Look::Outline,
                    Some(Act::Xray(Action::Source(doc)).into()),
                ));
            }
            let all = s.files.iter().filter_map(|f| f.2).sum();
            if !s.files.is_empty() {
                body=body.push(crate::kit::heading("Eklerin olası etkisi",c))
                    .push(small("Çubuklar, boyutu bilinen metin dosyalarının payını gösterir. Tamamı okunursa oluşacak tahmin üstteki toplama dahil değildir.",c.muted));
            }
            for (i, (name, again, size)) in s.files.iter().enumerate() {
                let label = if *again {
                    pick("Aynı dosya yolu", "Same file path")
                } else {
                    pick("Ek", "Attachment")
                };
                body = body.push(small(
                    format!(
                        "{label} · {} · {}",
                        cut(name, 72),
                        size.map(estimate)
                            .unwrap_or_else(
                                || crate::lang::say("Token miktarı bilinmiyor").into_owned()
                            )
                    ),
                    if *again { c.gold } else { c.fg },
                ));
                let mut controls = row![super::press_small(
                    "Çıkar",
                    Look::Outline,
                    edit(Change::DropFile(i))
                )]
                .spacing(5);
                if size.is_some_and(|n| n <= LIMIT) {
                    controls = controls.push(lines(Some(i)));
                }
                body = body.push(controls);
                if let Some(n) = size {
                    body = body.push(crate::details::gauge(share(*n, all), c.mint, c.edge));
                }
            }
            body=body.push(small("Taslakta ve son 32 iletideki metin ve araç çıktılarında en az 32 baytlık aynı satırlar aranır. Geçmiş taraması en fazla 512 KB. Eklerin yalnızca yolları karşılaştırılır.",c.muted));
            match &s.rules {
                Some(names) if !names.is_empty() => body = body
                    .push(small(
                        "Proje kökünde görülen kurallar · Ajanın bunları okuması garanti edilmez.",
                        c.muted,
                    ))
                    .push(small(names, c.fg)),
                Some(_) => {
                    body = body.push(small(
                        "Proje kökünde bilinen kural dosyası görülmedi.",
                        c.muted,
                    ))
                }
                None => body = body.push(small("Proje kuralları doğrulanmadı.", c.muted)),
            }
        }
        self.dialog(
            Dialog {
                title: super::DialogKind::Xray.title().into(),
                sign: glyph("eye", c.fg, 18.),
                body,
                bar: row![
                    super::back_to_hub(),
                    press(
                        "Yenile",
                        Look::Outline,
                        Some(Act::Xray(Action::Open).into())
                    ),
                    press("Kapat", Look::Outline, Some(extra::Act::Leave.into()))
                ],
                width: 620.,
                leave: extra::Act::Leave.into(),
            },
            c,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_mentions_use_metadata_without_leaving_the_project() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let files = mentioned(
            dir,
            r#"@"Cargo.toml" @Cargo.toml @../Cargo.toml name@example.com @"two words.txt""#,
        );
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].1, Some(include_bytes!("../../Cargo.toml").len()));
        assert_eq!(files[1].1, None);
        assert_eq!(files[2].0, "two words.txt");
    }
    #[test]
    fn text_file_shares_exclude_non_text_and_stale_results() {
        assert_eq!(share(10, 40), 25.);
        assert_eq!(share(0, 0), 0.);
        assert!(
            text_file_size(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("Cargo.toml")
                    .as_path()
            )
            .is_some()
        );
        assert_eq!(text_file_size(std::path::Path::new("pic.png")), None);
        let mut a = App::new().0;
        a.extra
            .suite
            .xray
            .files
            .push(("draft.txt".into(), false, None));
        let _ = a.xray_act(Action::Sizes(1, vec![Some(10)]));
        assert_eq!(a.extra.suite.xray.files[0].2, None);
        let _ = a.xray_act(Action::Sizes(0, vec![Some(40)]));
        assert_eq!(a.extra.suite.xray.files[0].2, Some(40));
    }
    #[test]
    fn counts_only_extra_long_lines() {
        let a = "This line belongs to a command output and repeats.";
        let b = "A second line belongs only to this new draft.";
        let text = format!("{a}\n{a}\nx\nx\n{b}\n{b}");
        assert_eq!(
            duplicate_bytes(&text, [a, a, "x"].into_iter()),
            2 * a.len() + b.len()
        );
        assert_eq!(
            duplicate_bytes(&text, std::iter::empty()),
            a.len() + b.len()
        );
    }
    #[test]
    fn no_partial_utf8_at_budget_limit() {
        let data = "熊".repeat(200_000);
        assert_eq!(duplicate_bytes("abc", [data.as_str()].into_iter()), 0);
    }

    #[test]
    fn reductions_update_the_outgoing_message_and_undo_restores_attachments() {
        let mut app = App::new().0;
        app.tab().draft = iced::widget::text_editor::Content::with_text("önce\nerror: no\nsonra");
        app.tab().along = crate::along::sample("Review line 2");
        let message = app.current().written().text;
        let _ = app.xray_act(Action::Open);
        let _ = app.xray_act(Action::Edit(1, Change::Remove(1)));
        let reduced = app.current().written().text;
        assert!(reduced.len() < message.len());
        assert_eq!(app.extra.suite.xray.bytes, reduced.len());
        let shown = huddlemux_core::secrets::redact(&reduced);
        assert_eq!(app.extra.suite.xray.preview, shown);
        let _ = app.xray_act(Action::Edit(2, Change::Lines(None, true)));
        assert_eq!(app.current().written().text.trim(), "error: no\nsonra");
        let _ = app.xray_act(Action::Edit(3, Change::Undo));
        assert_eq!(app.current().written().text, reduced);
        let _ = app.xray_act(Action::Edit(4, Change::Undo));
        assert_eq!(app.current().written().text, message);
        app.tab().draft = iced::widget::text_editor::Content::with_text("new words");
        let _ = app.xray_act(Action::Edit(5, Change::Remove(0)));
        assert_eq!(app.current().draft.text().trim(), "new words");
    }

    #[test]
    fn file_excerpt_replaces_only_the_exact_reference_and_can_be_undone() {
        let mut app = App::new().0;
        app.extra.card = Some(super::super::Card::Suite(super::super::DialogKind::Xray));
        app.tab().draft =
            iced::widget::text_editor::Content::with_text(r#"read @"two words.log" and @two.txt"#);
        let original = app.current().written().text;
        let _ = app.xray_act(Action::Open);
        let _ = app.xray_act(Action::Rules(
            1,
            String::new(),
            vec![("two words.log".into(), Some(120))],
        ));
        let _ = app.xray_act(Action::Excerpt(1, 0, Some("only this".into())));
        let text = app.current().written().text;
        assert!(
            text.contains("only this")
                && text.contains("@two.txt")
                && !text.contains("@\"two words.log\"")
        );
        assert_eq!(app.extra.suite.xray.bytes, text.len());
        let _ = app.xray_act(Action::Edit(2, Change::Undo));
        assert_eq!(app.current().written().text, original);
        let _ = app.xray_act(Action::Excerpt(1, 0, Some("late result".into())));
        assert_eq!(app.current().written().text, original);
    }

    #[test]
    fn bounded_ranges_and_duplicate_sources() {
        let text = "Error: a\r\n熊\r\nhata 2\r\ntrace";
        assert_eq!(excerpt(text, "2-3", false).as_deref(), Some("熊\nhata 2"));
        assert_eq!(excerpt(text, "", true).as_deref(), Some("hata 2\ntrace"));
        for bad in ["", "0-1", "3-2", "1-99"] {
            assert_eq!(excerpt(text, bad, false), None);
        }
        let line = "A repeated line from the previous tool output.";
        assert_eq!(
            duplicates(&format!("title\n{line}"), [(42, line)].into_iter()),
            (line.len(), vec![(42, 2)])
        );
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert_eq!(
            read_excerpt(&path, None, "1", false).as_deref(),
            Some("[package]")
        );
    }
}
