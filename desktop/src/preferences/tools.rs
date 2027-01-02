//! Settings → Tools: Assistant files (instructions, skills, MCP, standing rules),
//! command allow/deny rules (local & SSH), project instruction templates
//! (inspired by Timujaponya/araclar), safe read-only-first maintenance & cleanup,
//! and a visual Tools Hub launcher grid.
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    bleed::bleed,
    fit::fit,
    kit::{Look, badge, empty, field, heading, mark, notice, press, press_small, sheet},
    navigation::tool,
    open::Open,
    platform::tilde,
    probes::programs,
    seek::plain,
    suite::{Act as SuiteAct, DialogKind},
    theme::{Ink, colors, mono, surface, weight},
    view::{El, glyph, provider_name, short_name, small},
};
use huddlemux_core::{
    doctor::tools::{self, Kind, Origin, Places, Row},
    index::Index,
    model::{Provider, clean},
};
use iced::{
    Alignment::Center,
    Border, Color,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{Column, Row as UiRow, button, column, container, row, space},
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
mod line;
mod rules;
mod template;
#[cfg(test)]
mod tests;

/// Rows of one kind that show before a press.
const FEW: usize = 5;
const NONE: &str = "Henüz bir şey yok";
const BELONGS: &str = "Talimat dosyaları (CLAUDE.md, AGENTS.md), beceriler, alt ajanlar, komutlar, MCP sunucuları, eklentiler ve kalıcı izinler burada listelenir.";
const NONE_HERE: &str =
    "Bu asistanın okuyacağı bir talimat, beceri, MCP sunucusu ya da kalıcı izin bulunamadı.";
const CUT: &str = "Çok fazla dosya var, hepsi listelenmedi.";

const EXCLUDE_START: &str = "# huddlemux:templates:start";
const EXCLUDE_END: &str = "# huddlemux:templates:end";

/// Active sub-section inside Settings → Tools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolsSection {
    #[default]
    Files,
    Rules,
    Templates,
    Cleanup,
}

/// One scanned cache or build-artifact directory for safe cleanup.
#[derive(Clone, Debug)]
pub struct CleanCandidate {
    pub path: PathBuf,
    pub name: String,
    pub kind: String,
    pub bytes: u64,
    pub note: String,
    pub is_cache: bool,
}

/// Curated project instruction / config template (local & SSH installable).
struct Template {
    title: &'static str,
    rel_path: &'static str,
    summary: &'static str,
    content: &'static str,
}

const TEMPLATES: [Template; 4] = [
    Template {
        title: "AGENTS.md · Ortak kurallar",
        rel_path: "AGENTS.md",
        summary: "Claude Code, Codex ve Antigravity için ortak proje yönergesi",
        content: "# AGENTS.md\n\n\
Bu dosya bu projede çalışan tüm yapay zekâ asistanlarının ortak yönergesidir.\n\n\
## Çalışma Kuralları\n\n\
- Değişiklik yapmadan önce ilgili dosyaları ve testleri incele.\n\
- Mevcut kod stiline, diline ve mimarisine uy.\n\
- Davranış değişikliklerine test ekle ve bitirmeden doğrula.\n\
- Commit, push ve dal silme işlemlerini yalnızca açık kullanıcı isteğiyle yap.\n",
    },
    Template {
        title: "CLAUDE.md · Claude Code",
        rel_path: "CLAUDE.md",
        summary: "Claude Code’un AGENTS.md kurallarını otomatik okumasını sağlar",
        content: "@AGENTS.md\n\n\
<!-- Claude Code’a özel notları aşağıya ekleyebilirsin. -->\n",
    },
    Template {
        title: "GEMINI.md · Antigravity",
        rel_path: "GEMINI.md",
        summary: "Antigravity / Gemini için proje bağlamı ve doğrulama kuralları",
        content: "# GEMINI.md\n\n\
- Proje kuralları için `AGENTS.md` dosyasını esas al.\n\
- Gereksiz büyük dosya okumalarından kaçın, önce hedefli arama yap.\n\
- Değişiklik sonrası ilgili test ve derleme kontrolünü çalıştır.\n",
    },
    Template {
        title: "huddlemux.toml · Proje profili",
        rel_path: "huddlemux.toml",
        summary: "Varsayılan asistan, doğrulama komutu ve kancalar",
        content: "# Huddlemux proje profili\n\
assistant = \"claude\"\n\
verify = \"cargo test\"\n\n\
[hooks]\n\
# on_done = \"\"\n\
# on_error = \"\"\n",
    },
];

/// The answer of one look at the files.
#[derive(Clone, Debug)]
pub struct Seen {
    project: Option<PathBuf>,
    all: Vec<tools::Tools>,
}
#[derive(Clone, Debug)]
pub enum Finds {
    Read,
    /// The number tells the looks apart.
    Told(u64, Result<Arc<Seen>, String>),
    /// All rows of this kind, or only the first ones again.
    More(Provider, Kind),
    Section(ToolsSection),
    Query(String),
    FilterKind(Option<Kind>),
    ClearFilters,
    RuleTyped(String),
    RuleAdd(bool),
    RulePreset(bool, String),
    RuleRemove(bool, usize),
    /// The rules of a computer, or why they could not be read.
    RulesLoaded(String, Result<huddlemux_core::rules::Rules, String>),
    /// They could not be written, so the list shows again what is there.
    RulesUnsaved(String),
    SelectTemplate(usize),
    ToggleTemplateLocal,
    InstallTemplate(usize),
    ApplyTemplate(bool),
    UndoTemplate,
    LocalTemplate(Result<Option<Arc<template::Edit>>, String>),
    TemplateDone(Result<String, String>),
    ScanCleanup,
    CleanupScanned(u64, Vec<CleanCandidate>),
    AskClean(Option<usize>),
    RunClean(u64, usize),
    Cleaned(Result<String, String>),
}
impl From<Finds> for Msg {
    fn from(what: Finds) -> Self {
        Self::Tools(what)
    }
}
pub struct Tools {
    tries: u64,
    reading: bool,
    seen: Option<Result<Arc<Seen>, String>>,
    whole: HashSet<(Provider, Kind)>,
    section: ToolsSection,
    query: String,
    kind_filter: Option<Kind>,
    rules: huddlemux_core::rules::Rules,
    rule_input: String,
    /// Whose rules these are. Only those may be changed and written back.
    rules_of: Option<String>,
    rules_failed: Option<String>,
    /// What is on its way to the rules of each computer.
    rules_lines: std::collections::HashMap<String, Arc<line::Line>>,
    preview: Option<Arc<template::Edit>>,
    undo: Option<Arc<template::Edit>>,
    template_idx: usize,
    template_local_only: bool,
    project: Option<PathBuf>,
    scan: u64,
    cleanup_scanning: bool,
    cleanup_scanned: bool,
    cleanup_items: Vec<CleanCandidate>,
    cleanup_confirm: Option<usize>,
}
impl Default for Tools {
    fn default() -> Self {
        Self {
            tries: 0,
            reading: false,
            seen: None,
            whole: HashSet::new(),
            section: ToolsSection::Files,
            query: String::new(),
            kind_filter: None,
            rules: Default::default(),
            rule_input: String::new(),
            rules_of: None,
            rules_failed: None,
            rules_lines: Default::default(),
            preview: None,
            undo: None,
            template_idx: 0,
            template_local_only: true,
            project: None,
            scan: 0,
            cleanup_scanning: false,
            cleanup_scanned: false,
            cleanup_items: Vec::new(),
            cleanup_confirm: None,
        }
    }
}
#[cfg(any(test, feature = "visual-test"))]
impl Tools {
    /// The answer that the page waits for.
    pub(crate) fn told(&self, project: Option<PathBuf>, all: Vec<tools::Tools>) -> Msg {
        Finds::Told(self.tries, Ok(Arc::new(Seen { project, all }))).into()
    }
}
fn look(project: Option<PathBuf>) -> Result<Arc<Seen>, String> {
    let places = Places::here(&Index::new()?, project.clone());
    let all = Provider::ALL.iter().rev();
    let all = all.filter_map(|&of| tools::read(of, &places)).collect();
    Ok(Arc::new(Seen { project, all }))
}
fn title(kind: Kind) -> &'static str {
    match kind {
        Kind::Instructions => "Talimatlar",
        Kind::Skills => "Beceriler",
        Kind::Agents => "Alt ajanlar",
        Kind::Commands => "Komutlar",
        Kind::Servers => "MCP sunucuları",
        Kind::Plugins => "Eklentiler",
        Kind::Rules => "Kalıcı izinler",
    }
}
fn whose(origin: Origin) -> &'static str {
    match origin {
        Origin::Project => "Proje",
        Origin::Above => "Üst klasör",
        Origin::User => "Kullanıcı",
        Origin::Computer => "Bilgisayarın yöneticisi",
        Origin::Assistant => "Asistanla gelir",
    }
}
/// Inside of the project its folder says nothing new.
fn place(path: &Path, project: Option<&Path>) -> String {
    let inside = project.and_then(|project| path.strip_prefix(project).ok());
    clean(&inside.map_or_else(|| tilde(path), |path| path.display().to_string()))
}
/// The rows of a kind that one file says, together: it is opened once.
fn by_file<'a>(rows: &[&'a Row]) -> Vec<Vec<&'a Row>> {
    let mut all: Vec<Vec<&Row>> = Vec::new();
    for row in rows {
        match all.last_mut().filter(|last| last[0].path == row.path) {
            Some(last) => last.push(row),
            None => all.push(vec![row]),
        }
    }
    all
}
fn origin_tone(origin: Origin, c: Ink) -> Color {
    match origin {
        Origin::Project => c.copper,
        Origin::User => c.mint,
        Origin::Above | Origin::Computer | Origin::Assistant => c.muted,
    }
}
fn line<'a>(row: &Row, c: Ink) -> El<'a> {
    let name = crate::fit::own(row.name.clone())
        .size(13.5)
        .font(weight(Weight::Medium))
        .color(if row.off { c.muted } else { c.fg });
    let off = row.off.then(|| badge("Kapalı", c.muted));
    let about = match row.trouble {
        Some(why) => Some(fit(why).size(12.).color(c.gold)),
        None => (!row.about.is_empty()).then(|| fit(row.about.clone()).size(12.).color(c.muted)),
    };
    let about = about.map(|about| about.width(Fill));
    row![name, off, about].spacing(8).align_y(Center).into()
}
fn file<'a>(rows: &[&Row], project: Option<&Path>, c: Ink) -> El<'a> {
    let first = rows[0];
    let origin = first.origin;
    let from = format!("{} · {}", whose(origin), place(&first.path, project));
    let dot = container(space().width(6).height(6))
        .style(move |_| surface(origin_tone(origin, c), Color::TRANSPARENT, 3.));
    let lines = rows.iter().map(|row| line(row, c));
    let words = Column::with_children(lines).spacing(4);
    let meta = row![dot, fit(from).size(11.5).color(c.muted).width(Fill)]
        .spacing(6)
        .align_y(Center);
    let words = words.push(meta);
    let open = Open::Own(first.path.clone()).into();
    container(
        row![
            words.width(Fill),
            tool("external", "Düzenleyicide aç", open, c)
        ]
        .spacing(8)
        .align_y(Center),
    )
    .padding([6, 8])
    .width(Fill)
    .style(move |_| surface(c.sunken, c.line(), 8.))
    .into()
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB).replace('.', ",")
    } else if b >= MB {
        format!("{:.1} MB", b / MB).replace('.', ",")
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Bounded recursive directory size calculation (never follows symlinks).
fn dir_size(path: &Path, budget: &mut usize) -> u64 {
    if *budget == 0 {
        return 0;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_file() {
            if let Ok(m) = entry.metadata() {
                total = total.saturating_add(m.len());
            }
        } else if ft.is_dir() {
            total = total.saturating_add(dir_size(&entry.path(), budget));
        }
    }
    total
}

const ARTIFACTS: [(&str, &str, &str); 9] = [
    ("target", "Rust derleme", "cargo build ile yeniden oluşur"),
    (
        "desktop/target",
        "Rust derleme",
        "cargo build ile yeniden oluşur",
    ),
    (
        "node_modules",
        "Node paketleri",
        "npm/pnpm install ile geri gelir",
    ),
    (".next", "Next.js önbellek", "Derleme çıktısı"),
    ("dist", "Derleme çıktısı", "Paketleme çıktısı"),
    ("build", "Derleme çıktısı", "Derleme klasörü"),
    ("__pycache__", "Python önbellek", "Yeniden oluşur"),
    (".pytest_cache", "Test önbelleği", "Yeniden oluşur"),
    (
        ".venv",
        "Python sanal ortam",
        "Paket yöneticisiyle geri gelir",
    ),
];

fn valid_artifact(root: &Path, path: &Path) -> bool {
    let Ok(base) = root.canonicalize() else {
        return false;
    };
    ARTIFACTS.iter().any(|(rel, _, _)| {
        path == root.join(rel)
            && path.is_dir()
            && path
                .canonicalize()
                .is_ok_and(|actual| actual == base.join(rel))
    })
}

/// The name alone does not say that a folder can be made again. Git knows what is only built.
fn disposable(root: &Path, path: &Path) -> bool {
    let Some(rel) = path.strip_prefix(root).ok().and_then(Path::to_str) else {
        return false;
    };
    let named = !matches!(rel, "build" | "dist");
    valid_artifact(root, path) && huddlemux_core::git::only_ignored(root, rel).unwrap_or(named)
}

/// Read-only scan of Huddlemux cache and common regenerable build directories.
fn scan_cleanup(project: Option<PathBuf>) -> Vec<CleanCandidate> {
    let mut out = Vec::new();
    if let Ok(home) = huddlemux_core::system::own() {
        let cache_dir = home.join("cache");
        if cache_dir.is_dir() {
            let mut budget = 10_000;
            let bytes = dir_size(&cache_dir, &mut budget);
            if bytes > 0 {
                out.push(CleanCandidate {
                    path: cache_dir,
                    name: "Huddlemux hızlı önbellek".into(),
                    kind: "Önbellek".into(),
                    bytes,
                    note: "SSH sohbet önbelleği · yeniden oluşur".into(),
                    is_cache: true,
                });
            }
        }
    }
    let Some(root) = project.and_then(|p| p.canonicalize().ok()) else {
        return out;
    };
    for (rel, kind, note) in ARTIFACTS {
        let full = root.join(rel);
        if !disposable(&root, &full) {
            continue;
        }
        let mut budget = 25_000;
        let bytes = dir_size(&full, &mut budget);
        if bytes > 0 {
            out.push(CleanCandidate {
                path: full,
                name: rel.to_owned(),
                kind: kind.to_owned(),
                bytes,
                note: note.to_owned(),
                is_cache: false,
            });
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.bytes));
    out
}

impl App {
    pub(crate) fn find_tools(&mut self, what: Finds) -> Task<Msg> {
        let active = self.tools_project();
        let at = self.template_project();
        let place = self.rules_place();
        let page = &mut self.tools;
        if page.project != active || page.preview.as_ref().is_some_and(|e| e.project != at) {
            page.project = active.clone();
            page.preview = None;
            page.tries += 1;
            page.seen = None;
            page.kind_filter = None;
            page.whole.clear();
            page.scan += 1;
            page.cleanup_items.clear();
            page.cleanup_scanned = false;
            page.cleanup_scanning = false;
            page.cleanup_confirm = None;
        }
        match what {
            Finds::Read => {
                page.tries += 1;
                page.reading = true;
                let n = page.tries;
                let project = active;
                let scan = page.section == ToolsSection::Cleanup
                    && !page.cleanup_scanned
                    && !page.cleanup_scanning;
                let looked = blocking(
                    move || look(project),
                    move |seen| Finds::Told(n, seen).into(),
                );
                let rules_task = self.load_rules();
                let cleanup = if scan {
                    self.find_tools(Finds::ScanCleanup)
                } else {
                    Task::none()
                };
                return Task::batch([looked, rules_task, self.find_editors(), cleanup]);
            }
            Finds::Told(n, seen) if n == page.tries => {
                page.reading = false;
                if let (Some(kind), Ok(found)) = (page.kind_filter, &seen)
                    && !found
                        .all
                        .iter()
                        .any(|tools| tools.of(kind).next().is_some())
                {
                    page.kind_filter = None;
                }
                page.seen = Some(seen)
            }
            Finds::Told(..) => {}
            Finds::More(of, kind) => {
                if !page.whole.remove(&(of, kind)) {
                    page.whole.insert((of, kind));
                }
            }
            Finds::Section(sec) => {
                page.section = sec;
                page.cleanup_confirm = None;
                if sec == ToolsSection::Cleanup && !page.cleanup_scanned && !page.cleanup_scanning {
                    return self.find_tools(Finds::ScanCleanup);
                }
            }
            Finds::Query(q) => page.query = q,
            Finds::ClearFilters => {
                page.query.clear();
                page.kind_filter = None;
            }
            Finds::FilterKind(kind) => page.kind_filter = kind,
            Finds::RuleTyped(text) => page.rule_input = text,
            Finds::RulesLoaded(of, _) if of != place => {}
            Finds::RulesLoaded(of, Ok(rules)) => {
                let page = &mut self.tools;
                page.rules = rules;
                page.rules_of = Some(of);
                page.rules_failed = None;
            }
            Finds::RulesLoaded(_, Err(why)) => {
                let page = &mut self.tools;
                page.rules = Default::default();
                page.rules_of = None;
                page.rules_failed = Some(why);
            }
            Finds::RulesUnsaved(why) => {
                let toast = self.toast(crate::toast::Toast::error(why));
                return Task::batch([toast, self.load_rules()]);
            }
            Finds::RuleAdd(allow) => {
                let pat = page.rule_input.trim().to_owned();
                if pat.is_empty() {
                    return Task::none();
                }
                if !huddlemux_core::rules::Rules::fits(&pat) {
                    return self.toast(crate::toast::Toast::error(
                        "Kural en fazla 200 bayt olabilir ve tek satır olmalı.",
                    ));
                }
                if let Some(why) = self.rules_write_blocked() {
                    return self.rules_refused(why);
                }
                let page = &mut self.tools;
                let was = page.rules.clone();
                page.rule_input.clear();
                let list = if allow {
                    &mut page.rules.allow
                } else {
                    &mut page.rules.deny
                };
                if !list.iter().any(|x| x.eq_ignore_ascii_case(&pat)) {
                    list.push(pat);
                }
                return self.save_rules(was);
            }
            Finds::RulePreset(allow, pat) => {
                if let Some(why) = self.rules_write_blocked() {
                    return self.rules_refused(why);
                }
                let page = &mut self.tools;
                let was = page.rules.clone();
                let list = if allow {
                    &mut page.rules.allow
                } else {
                    &mut page.rules.deny
                };
                if !list.iter().any(|x| x.eq_ignore_ascii_case(&pat)) {
                    list.push(pat);
                    return self.save_rules(was);
                }
            }
            Finds::RuleRemove(allow, idx) => {
                if let Some(why) = self.rules_write_blocked() {
                    return self.rules_refused(why);
                }
                let page = &mut self.tools;
                let was = page.rules.clone();
                let list = if allow {
                    &mut page.rules.allow
                } else {
                    &mut page.rules.deny
                };
                if idx < list.len() {
                    list.remove(idx);
                    return self.save_rules(was);
                }
            }
            Finds::SelectTemplate(idx) => {
                page.preview = None;
                page.template_idx = idx.min(TEMPLATES.len().saturating_sub(1));
            }
            Finds::ToggleTemplateLocal => {
                page.template_local_only = !page.template_local_only;
            }
            Finds::InstallTemplate(idx) => {
                if idx >= TEMPLATES.len() {
                    return Task::none();
                }
                let local_only = page.template_local_only;
                let far = self.current().ssh.is_some();
                let place = match self.write_place() {
                    Ok(place) => place,
                    Err(why) => return self.toast(crate::toast::Toast::error(why)),
                };
                let project = self.template_project();
                return blocking(
                    move || {
                        let edit = match far {
                            true => template::Edit::preview_far(project, place, idx)?,
                            false => template::Edit::preview(project, idx)?,
                        };
                        let edit = if edit.before.is_some() {
                            edit
                        } else {
                            edit.apply(false, local_only)?
                        };
                        Ok(Some(Arc::new(edit)))
                    },
                    |res| Finds::LocalTemplate(res).into(),
                );
            }
            Finds::ApplyTemplate(merge) => {
                let Some(edit) = page
                    .preview
                    .take()
                    .filter(|e| e.project == at && e.idx == page.template_idx)
                else {
                    return Task::none();
                };
                let local = page.template_local_only;
                return blocking(
                    move || {
                        (*edit)
                            .clone()
                            .apply(merge, local)
                            .map(|edit| Some(Arc::new(edit)))
                    },
                    |res| Finds::LocalTemplate(res).into(),
                );
            }
            Finds::UndoTemplate => {
                let Some(edit) = page
                    .undo
                    .clone()
                    .filter(|e| e.project == at && e.idx == page.template_idx)
                else {
                    return Task::none();
                };
                return blocking(
                    move || edit.undo().map(|_| None),
                    |res| Finds::LocalTemplate(res).into(),
                );
            }
            Finds::LocalTemplate(Ok(Some(edit))) if !edit.applied() => {
                if edit.project == at && edit.idx == page.template_idx {
                    page.preview = Some(edit);
                }
            }
            Finds::LocalTemplate(Ok(edit)) => {
                let msg = match &edit {
                    Some(edit) => {
                        let rel = TEMPLATES[edit.idx].rel_path;
                        format!("{rel} projeye kuruldu.")
                    }
                    None => "Şablon geri alındı.".into(),
                };
                page.undo = edit;
                page.preview = None;
                return self.find_tools(Finds::TemplateDone(Ok(msg)));
            }
            Finds::LocalTemplate(Err(e)) => return self.toast(crate::toast::Toast::error(e)),
            Finds::TemplateDone(Ok(msg)) => {
                let toast = self.toast(crate::toast::Toast::new(msg));
                let reload = self.find_tools(Finds::Read);
                return Task::batch([toast, reload]);
            }
            Finds::TemplateDone(Err(e)) => {
                return self.toast(crate::toast::Toast::error(e));
            }
            Finds::ScanCleanup => {
                page.cleanup_scanning = true;
                page.cleanup_confirm = None;
                page.cleanup_items.clear();
                page.scan += 1;
                let scan = page.scan;
                return blocking(
                    move || scan_cleanup(active),
                    move |items| Finds::CleanupScanned(scan, items).into(),
                );
            }
            Finds::CleanupScanned(scan, items) => {
                if scan != page.scan || !page.cleanup_scanning {
                    return Task::none();
                }
                page.cleanup_scanning = false;
                page.cleanup_scanned = true;
                page.cleanup_items = items;
            }
            Finds::AskClean(idx) => {
                page.cleanup_confirm = idx;
            }
            Finds::RunClean(scan, idx) => {
                if scan != page.scan || page.cleanup_confirm != Some(idx) {
                    return Task::none();
                }
                page.cleanup_confirm = None;
                let Some(item) = page.cleanup_items.get(idx).cloned() else {
                    return Task::none();
                };
                return blocking(
                    move || {
                        if item.is_cache {
                            let cache = huddlemux_core::system::own()?.join("cache");
                            if cache != item.path || cache.is_symlink() {
                                return Err("Temizlik hedefi değişti. Yeniden tara.".into());
                            }
                            crate::fast_cache::clear_all();
                            if cache.try_exists().map_err(|e| e.to_string())? {
                                return Err("Önbellek silinemedi.".into());
                            }
                        } else {
                            let root = active.and_then(|p| p.canonicalize().ok());
                            if !root.is_some_and(|root| disposable(&root, &item.path)) {
                                return Err("Temizlik hedefi değişti. Yeniden tara.".into());
                            }
                            fs::remove_dir_all(&item.path).map_err(|e| e.to_string())?;
                        }
                        Ok(format!(
                            "{} temizlendi ({}).",
                            item.name,
                            format_bytes(item.bytes)
                        ))
                    },
                    |res| Finds::Cleaned(res).into(),
                );
            }
            Finds::Cleaned(Ok(msg)) => {
                let toast = self.toast(crate::toast::Toast::new(msg));
                let rescan = self.find_tools(Finds::ScanCleanup);
                return Task::batch([toast, rescan]);
            }
            Finds::Cleaned(Err(e)) => {
                return self.toast(crate::toast::Toast::error(e));
            }
        }
        Task::none()
    }
    #[cfg(test)]
    pub(crate) fn tools_open_templates(&mut self) {
        self.tools.section = ToolsSection::Templates;
        self.tools.template_local_only = false;
    }
    #[cfg(test)]
    pub(crate) fn tools_preview(&self) -> Option<String> {
        self.tools.preview.as_ref().map(|edit| edit.diff())
    }
    /// Names the project of the chat in view, wherever it is.
    fn template_project(&self) -> PathBuf {
        let t = self.current();
        match &t.ssh {
            Some(s) => format!("ssh:{}", s.space).into(),
            None => t.chat.cwd.clone(),
        }
    }
    /// The project of the chat in view, when it is on this computer.
    fn tools_project(&self) -> Option<PathBuf> {
        let t = self.current();
        let here = t.ssh.is_none() && !t.chat.cwd.as_os_str().is_empty();
        here.then(|| t.chat.cwd.clone())
    }
    /// Whose files these are, in one sentence.
    fn tools_of(&self) -> String {
        if let Some(project) = self.tools_project() {
            return format!("Proje: {}", tilde(&project));
        }
        if self.current().ssh.is_none() {
            return "Açık bir proje yok, yalnızca kendi dosyaların görünüyor.".into();
        }
        let name = self.ssh_link().map(|link| link.profile.name.as_str());
        let name = name.filter(|name| !name.is_empty());
        format!(
            "Yalnızca bu bilgisayardaki kendi dosyaların görünüyor. Sohbet {} üzerinde çalışıyor, oradakiler burada görünmez.",
            name.unwrap_or("başka bir bilgisayar")
        )
    }

    pub(super) fn tools_page(&self, c: Ink) -> El<'_> {
        let again = tool("refresh", "Yenile", Finds::Read.into(), c);
        let words = text(self.tools_of()).size(12.5).color(c.muted).width(Fill);
        let head = row![words, again].spacing(8).align_y(Center);
        let tabs = self.tools_tabs(c);
        let body = match self.tools.section {
            ToolsSection::Files => self.tools_files_tab(c),
            ToolsSection::Rules => self.tools_rules_tab(c),
            ToolsSection::Templates => self.tools_templates_tab(c),
            ToolsSection::Cleanup => self.tools_cleanup_tab(c),
        };
        column![head, tabs, body].spacing(14).into()
    }

    /// Clean segmented navigation bar across all Tools sections.
    fn tools_tabs(&self, c: Ink) -> El<'_> {
        let active = self.tools.section;
        let rules_count = self.tools.rules.allow.len() + self.tools.rules.deny.len();
        let items = [
            (ToolsSection::Files, "folder", "Dosyalar", 0usize),
            (
                ToolsSection::Rules,
                "shield",
                "Komut kuralları",
                rules_count,
            ),
            (
                ToolsSection::Templates,
                "file",
                "Şablonlar",
                TEMPLATES.len(),
            ),
            (
                ToolsSection::Cleanup,
                "trash",
                "Bakım",
                self.tools.cleanup_items.len(),
            ),
        ];
        let mut pills: Vec<El<'_>> = Vec::new();
        for (sec, icon_name, label, count) in items {
            let on = active == sec;
            let count_el = (count > 0).then(|| {
                container(small(count.to_string(), if on { c.fg } else { c.muted }))
                    .padding([1, 5])
                    .style(move |_| {
                        surface(if on { c.sunken } else { c.bg }, Color::TRANSPARENT, 99.)
                    })
            });
            let inner = row![
                glyph(icon_name, if on { c.fg } else { c.muted }, 13.),
                text(label)
                    .size(12.5)
                    .font(weight(if on { Weight::Semibold } else { Weight::Medium }))
                    .color(if on { c.fg } else { c.muted }),
                count_el,
            ]
            .spacing(6)
            .align_y(Center);
            let btn = button(inner)
                .padding([6, 10])
                .style(move |theme, status| {
                    let c = colors(theme);
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    let (bg, border) = if on {
                        (c.layer, c.strong)
                    } else if hot {
                        (c.active, Color::TRANSPARENT)
                    } else {
                        (Color::TRANSPARENT, Color::TRANSPARENT)
                    };
                    button::Style {
                        background: Some(bg.into()),
                        text_color: if on { c.fg } else { c.muted },
                        border: Border::default().rounded(8.).width(1).color(border),
                        ..Default::default()
                    }
                })
                .on_press(Finds::Section(sec).into());
            pills.push(btn.into());
        }
        container(
            UiRow::with_children(pills)
                .spacing(4)
                .wrap()
                .vertical_spacing(4),
        )
        .padding(4)
        .width(Fill)
        .style(move |_| surface(c.sunken, c.line(), 10.))
        .into()
    }

    /// Tab 1: Assistant files (Claude & Codex instructions, skills, MCP, standing rules).
    fn tools_files_tab(&self, c: Ink) -> El<'_> {
        let page = &self.tools;
        let seen = match &page.seen {
            None => {
                let none = container(empty("tools", "Dosyalar okunuyor…", "", None, c));
                return none.height(260).into();
            }
            Some(Err(why)) => {
                return notice("warn", c.red, why.as_str(), c);
            }
            Some(Ok(seen)) => seen,
        };
        let looked = self.diagnostics.first().is_some();
        let here = |of: Provider| {
            let mut all = programs();
            !looked || all.any(|one| one.provider() == of && self.diagnostics.installed(one))
        };
        let shown: Vec<_> = seen.all.iter().filter(|tools| here(tools.of)).collect();
        if shown.iter().all(|tools| tools.rows.is_empty()) {
            let none = container(empty("tools", NONE, BELONGS, None, c)).height(240);
            return column![none, self.tools_others(c)].spacing(14).into();
        }

        let mut body = Column::new().spacing(14);
        // Compact search & filter strip (only shown when files exist).
        let search_box =
            field("Dosya, beceri veya MCP ara…", &page.query).on_input(|s| Finds::Query(s).into());
        let mcp_btn = press_small(
            DialogKind::Mcp.title(),
            Look::Outline,
            Some(SuiteAct::Open(DialogKind::Mcp).into()),
        );
        body = body.push(row![search_box, mcp_btn].spacing(8).align_y(Center));

        // Category filter chips (only for categories that have items).
        let mut present_kinds = Vec::new();
        for &kind in &Kind::ALL {
            let count: usize = shown.iter().map(|t| t.of(kind).count()).sum();
            if count > 0 {
                present_kinds.push((kind, count));
            }
        }
        if present_kinds.len() > 1 || page.kind_filter.is_some() {
            let mut chips: Vec<El<'_>> = Vec::new();
            let all_on = page.kind_filter.is_none();
            chips.push(self.kind_chip("Tümü", None, all_on, c));
            for (kind, count) in present_kinds {
                let on = page.kind_filter == Some(kind);
                let label = format!("{} · {count}", title(kind));
                chips.push(self.kind_chip(&label, Some(kind), on, c));
            }
            body = body.push(
                UiRow::with_children(chips)
                    .spacing(6)
                    .wrap()
                    .vertical_spacing(6),
            );
        }

        for tools in shown {
            body = body.push(self.tools_card(tools, seen.project.as_deref(), c));
        }
        body.push(self.tools_others(c)).into()
    }

    fn kind_chip(&self, label: &str, kind: Option<Kind>, active: bool, c: Ink) -> El<'_> {
        let lbl = label.to_owned();
        button(
            crate::lang::own(lbl)
                .size(11.5)
                .font(weight(if active {
                    Weight::Semibold
                } else {
                    Weight::Normal
                }))
                .color(if active { c.fg } else { c.muted }),
        )
        .padding([3, 9])
        .style(move |theme, status| {
            let c = colors(theme);
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let (bg, border) = if active {
                (c.copper.scale_alpha(0.16), c.copper.scale_alpha(0.5))
            } else if hot {
                (c.active, c.strong)
            } else {
                (c.sunken, c.edge)
            };
            button::Style {
                background: Some(bg.into()),
                text_color: if active { c.fg } else { c.muted },
                border: Border::default().rounded(99.).width(1).color(border),
                ..Default::default()
            }
        })
        .on_press(Finds::FilterKind(kind).into())
        .into()
    }

    /// Tab 3: Project instruction templates (AGENTS.md, CLAUDE.md, GEMINI.md, huddlemux.toml).
    fn tools_templates_tab(&self, c: Ink) -> El<'_> {
        let project = self.tools_project();
        let selected = self.tools.template_idx.min(TEMPLATES.len() - 1);
        let tpl = &TEMPLATES[selected];

        let at = self.template_project();
        let mut selector: Vec<El<'_>> = Vec::new();
        for (i, item) in TEMPLATES.iter().enumerate() {
            let on = i == selected;
            let installed = project
                .as_ref()
                .is_some_and(|dir| dir.join(item.rel_path).is_file());
            let status_badge = project.as_ref().map(|_| {
                if installed {
                    badge("Kurulu", c.mint)
                } else {
                    badge("Yok", c.muted)
                }
            });
            let inner = column![
                row![
                    text(item.rel_path)
                        .size(13)
                        .font(weight(Weight::Semibold))
                        .color(c.fg),
                    space().width(Fill),
                    status_badge,
                ]
                .spacing(6)
                .align_y(Center),
                small(item.summary, c.muted),
            ]
            .spacing(4);
            let card = button(inner)
                .width(Fill)
                .padding([10, 12])
                .style(move |theme, status| {
                    let c = colors(theme);
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    let (bg, border) = if on {
                        (c.copper.scale_alpha(0.12), c.copper.scale_alpha(0.55))
                    } else if hot {
                        (c.active, c.strong)
                    } else {
                        (c.layer, c.line())
                    };
                    button::Style {
                        background: Some(bg.into()),
                        text_color: c.fg,
                        border: Border::default().rounded(10.).width(1).color(border),
                        ..Default::default()
                    }
                })
                .on_press(Finds::SelectTemplate(i).into());
            selector.push(card.into());
        }

        // 2x2 grid for templates
        let row1 = row![selector.remove(0), selector.remove(0)].spacing(10);
        let row2 = row![selector.remove(0), selector.remove(0)].spacing(10);

        let preview = container(
            iced_selection::text(tpl.content)
                .size(12)
                .font(mono())
                .style(crate::kit::ink(c.fg)),
        )
        .width(Fill)
        .padding([12, 14])
        .style(move |_| surface(c.sunken, c.line(), 9.));

        let local_label = if self.tools.template_local_only {
            "✓ Yalnızca bu bilgisayarda tut (.git/info/exclude)"
        } else {
            "○ Git’e dahil edilebilir (.git/info/exclude kapalı)"
        };
        let local_toggle = (self.current().ssh.is_none()).then(|| {
            press_small(
                local_label,
                Look::Outline,
                Some(Finds::ToggleTemplateLocal.into()),
            )
        });
        let can_install = self.tools_project().is_some() || self.current().ssh.is_some();
        let existing = project
            .as_ref()
            .is_some_and(|dir| dir.join(tpl.rel_path).exists());
        let install_btn = press(
            if existing {
                "Farkı göster"
            } else {
                "Projeye kur"
            },
            Look::Primary,
            can_install.then(|| Finds::InstallTemplate(selected).into()),
        );
        let undo = self
            .tools
            .undo
            .as_ref()
            .filter(|edit| edit.idx == selected && edit.project == at)
            .map(|_| press_small("Geri al", Look::Outline, Some(Finds::UndoTemplate.into())));
        let review = self
            .tools
            .preview
            .as_ref()
            .filter(|edit| edit.idx == selected && edit.project == at)
            .map(|edit| {
                let old = edit.before.as_deref().unwrap_or_default();
                let merge = (!tpl.rel_path.ends_with(".toml") && !old.contains(tpl.content.trim()))
                    .then(|| {
                        press_small(
                            "Sonuna ekle",
                            Look::Primary,
                            Some(Finds::ApplyTemplate(true).into()),
                        )
                    });
                column![
                    heading("Değişiklik önizlemesi", c),
                    iced_selection::text(edit.diff())
                        .size(12)
                        .font(mono())
                        .style(crate::kit::ink(c.fg)),
                    row![
                        merge,
                        press_small(
                            "Üzerine yaz",
                            Look::Danger,
                            Some(Finds::ApplyTemplate(false).into())
                        ),
                        press_small(
                            "Vazgeç",
                            Look::Outline,
                            Some(Finds::SelectTemplate(selected).into())
                        )
                    ]
                    .spacing(8)
                ]
                .spacing(8)
            });
        let action_bar = row![local_toggle, space().width(Fill), undo, install_btn]
            .spacing(10)
            .align_y(Center);

        let detail = container(
            column![
                row![
                    heading(tpl.title, c),
                    space().width(Fill),
                    badge(tpl.rel_path, c.copper_text()),
                ]
                .align_y(Center),
                preview,
                action_bar,
                review,
            ]
            .spacing(10),
        )
        .padding([14, 16])
        .width(Fill)
        .style(move |_| surface(c.layer, c.line(), 10.));

        column![
            small(
                "Var olan bir dosyayı değiştirmeden önce karşılaştır. SSH’ta da önce önizleme açılır.",
                c.muted
            ),
            row1,
            row2,
            detail,
        ]
        .spacing(12)
        .into()
    }

    /// Tab 4: Safe read-only-first Maintenance & Cleanup center (inspired by Timujaponya/araclar).
    fn tools_cleanup_tab(&self, c: Ink) -> El<'_> {
        if self.tools.project != self.tools_project() {
            return press_small(
                "Yeniden tara",
                Look::Outline,
                Some(Finds::ScanCleanup.into()),
            );
        }
        let total: u64 = self.tools.cleanup_items.iter().map(|i| i.bytes).sum();
        let scan_btn = press_small(
            if self.tools.cleanup_scanning {
                "Taranıyor…"
            } else {
                "Yeniden tara"
            },
            Look::Outline,
            (!self.tools.cleanup_scanning).then(|| Finds::ScanCleanup.into()),
        );
        let summary_banner = container(
            row![
                glyph("trash", c.copper, 16.),
                column![
                    text("Bakım ve temizlik merkezi")
                        .size(13.5)
                        .font(weight(Weight::Semibold))
                        .color(c.fg),
                    small(
                        "Tarama hiçbir şeyi silmez. Yalnızca senin seçip onayladığın önbellek veya derleme klasörleri temizlenir.",
                        c.muted
                    ),
                ]
                .spacing(2)
                .width(Fill),
                (total > 0).then(|| badge(format_bytes(total), c.copper_text())),
                scan_btn,
            ]
            .spacing(10)
            .align_y(Center),
        )
        .padding([12, 14])
        .width(Fill)
        .style(move |_| surface(c.layer, c.line(), 10.));

        if self.tools.cleanup_scanning {
            return column![
                summary_banner,
                container(empty("trash", "Klasörler taranıyor…", "", None, c)).height(200)
            ]
            .spacing(12)
            .into();
        }
        if self.tools.cleanup_items.is_empty() {
            return column![
                summary_banner,
                container(empty(
                    "check",
                    "Temizlenecek büyük önbellek bulunamadı",
                    "Proje ve Huddlemux önbelleği temiz görünüyor.",
                    None,
                    c
                ))
                .height(200)
            ]
            .spacing(12)
            .into();
        }

        let mut rows: Vec<El<'_>> = Vec::new();
        for (i, item) in self.tools.cleanup_items.iter().enumerate() {
            let confirming = self.tools.cleanup_confirm == Some(i);
            let right: El<'_> = if confirming {
                row![
                    press_small("Vazgeç", Look::Outline, Some(Finds::AskClean(None).into())),
                    press_small(
                        "Onayla ve sil",
                        Look::Danger,
                        Some(Finds::RunClean(self.tools.scan, i).into())
                    ),
                ]
                .spacing(6)
                .into()
            } else {
                press_small(
                    "Temizle",
                    Look::Outline,
                    Some(Finds::AskClean(Some(i)).into()),
                )
            };
            let line = row![
                column![
                    row![
                        text(&item.name)
                            .size(13.5)
                            .font(weight(Weight::Semibold))
                            .color(c.fg),
                        badge(&item.kind, if item.is_cache { c.mint } else { c.muted }),
                        badge(format_bytes(item.bytes), c.copper_text()),
                    ]
                    .spacing(6)
                    .align_y(Center),
                    small(format!("{} · {}", item.note, tilde(&item.path)), c.muted),
                ]
                .spacing(3)
                .width(Fill),
                right,
            ]
            .spacing(10)
            .align_y(Center);
            rows.push(line.into());
        }

        column![summary_banner, sheet(rows, Padding::from([10, 14]), c)]
            .spacing(12)
            .into()
    }

    /// The assistants whose files are not read here.
    fn tools_others(&self, c: Ink) -> Option<El<'_>> {
        let others = programs().filter(|&one| {
            matches!(one.provider(), Provider::Acp(_)) && self.diagnostics.installed(one)
        });
        let names: Vec<_> = others.map(short_name).collect();
        let words = format!(
            "Şimdilik yalnızca Claude ve Codex’in dosyaları okunuyor. Burada görünmeyenler: {}.",
            names.join(", ")
        );
        (!names.is_empty()).then(|| small(words, c.muted))
    }
    fn tools_card<'a>(&'a self, tools: &'a tools::Tools, project: Option<&Path>, c: Ink) -> El<'a> {
        let q = plain(self.tools.query.trim());
        let matches_query = |r: &&Row| {
            q.is_empty()
                || plain(&r.name).contains(&q)
                || plain(&r.about).contains(&q)
                || plain(&r.path.to_string_lossy()).contains(&q)
        };
        let total = tools.rows.len();
        let name = row![
            mark(tools.of, 15., c),
            heading(provider_name(tools.of), c),
            (total > 0).then(|| badge(total.to_string(), c.muted)),
        ];
        let kinds = Kind::ALL.iter().filter_map(|&kind| {
            if self.tools.kind_filter.is_some_and(|k| k != kind) {
                return None;
            }
            let rows: Vec<_> = tools.of(kind).filter(matches_query).collect();
            (!rows.is_empty()).then(|| self.tools_kind(tools.of, kind, &rows, project, c))
        });
        let mut parts: Vec<El> = kinds.collect();
        if parts.is_empty() {
            if !q.is_empty() || self.tools.kind_filter.is_some() {
                let kind = self.tools.kind_filter.map(title).unwrap_or("Tümü");
                parts.push(
                    column![
                        small("Filtreye uyan dosya bulunamadı.", c.muted),
                        small(format!("{} · {}", kind, self.tools.query.trim()), c.fg),
                        press_small(
                            "Filtreleri temizle",
                            Look::Outline,
                            Some(Finds::ClearFilters.into())
                        )
                    ]
                    .spacing(6)
                    .into(),
                );
            } else {
                parts.push(small(NONE_HERE, c.muted));
            }
        }
        if tools.cut {
            parts.push(small(CUT, c.gold))
        }
        let card = sheet(parts, Padding::from([12, 14]), c);
        column![name.spacing(7).align_y(Center), card]
            .spacing(8)
            .into()
    }
    fn tools_kind<'a>(
        &self,
        of: Provider,
        kind: Kind,
        rows: &[&Row],
        project: Option<&Path>,
        c: Ink,
    ) -> El<'a> {
        let whole = self.tools.whole.contains(&(of, kind));
        let some = if whole {
            rows.len()
        } else {
            FEW.min(rows.len())
        };
        let head = small(format!("{} · {}", title(kind), rows.len()), c.muted);
        let files = by_file(&rows[..some]);
        let files = files.iter().map(|rows| file(rows, project, c));
        let list = column![head, Column::with_children(files).spacing(8)].spacing(8);
        let more = match rows.len() - some {
            0 if rows.len() <= FEW => None,
            0 => Some("Daha az göster".to_owned()),
            n => Some(format!("{n} tane daha göster")),
        };
        let more = more.map(|words| {
            let press = press(words, Look::Plain, Some(Finds::More(of, kind).into()));
            bleed(press, 8.)
        });
        list.push(more).into()
    }
}
