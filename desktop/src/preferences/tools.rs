//! What each assistant finds in the files of this project and of the user. The files are read
//! when the page opens and after a press, and Ortak changes none of them.
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    bleed::bleed,
    fit::fit,
    kit::{Look, badge, empty, field, heading, mark, notice, press, sheet},
    navigation::tool,
    open::Open,
    platform::tilde,
    probes::programs,
    theme::{Ink, weight},
    view::{El, provider_name, short_name, small},
};
use huddlemux_core::{
    doctor::tools::{self, Kind, Origin, Places, Row},
    index::Index,
    model::{Provider, clean},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{Column, column, container, row},
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::Arc,
};
#[cfg(test)]
mod tests;

/// Rows of one kind that show before a press.
const FEW: usize = 5;
const NONE: &str = "Henüz bir şey yok";
const BELONGS: &str = "Talimat dosyaları (CLAUDE.md, AGENTS.md), beceriler, alt ajanlar, komutlar, MCP sunucuları, eklentiler ve kalıcı izinler burada listelenir.";
const NONE_HERE: &str =
    "Bu asistanın okuyacağı bir talimat, beceri, MCP sunucusu ya da kalıcı izin bulunamadı.";
const CUT: &str = "Çok fazla dosya var, hepsi listelenmedi.";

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
    RuleTyped(String),
    RuleAdd(bool),
    RuleRemove(bool, usize),
    RulesLoaded(huddlemux_core::rules::Rules),
}
impl From<Finds> for Msg {
    fn from(what: Finds) -> Self {
        Self::Tools(what)
    }
}
#[derive(Default)]
pub struct Tools {
    tries: u64,
    reading: bool,
    seen: Option<Result<Arc<Seen>, String>>,
    whole: HashSet<(Provider, Kind)>,
    rules: huddlemux_core::rules::Rules,
    rule_input: String,
    rules_loaded: bool,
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
fn line<'a>(row: &Row, c: Ink) -> El<'a> {
    let name = crate::fit::own(row.name.clone())
        .size(14.)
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
    let from = format!("{} · {}", whose(first.origin), place(&first.path, project));
    let lines = rows.iter().map(|row| line(row, c));
    let words = Column::with_children(lines).spacing(5);
    let words = words.push(fit(from).size(12.).color(c.muted).width(Fill));
    let open = Open::Own(first.path.clone()).into();
    row![
        words.width(Fill),
        tool("external", "Düzenleyicide aç", open, c)
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}

impl App {
    pub(crate) fn find_tools(&mut self, what: Finds) -> Task<Msg> {
        let page = &mut self.tools;
        match what {
            Finds::Read => {
                page.tries += 1;
                page.reading = true;
                let n = page.tries;
                let project = self.tools_project();
                let old = self.tools.seen.as_ref().and_then(|seen| seen.as_ref().ok());
                if old.is_some_and(|seen| seen.project != project) {
                    self.tools.seen = None
                }
                let looked = blocking(
                    move || look(project),
                    move |seen| Finds::Told(n, seen).into(),
                );
                let rules_task = self.load_rules();
                return Task::batch([looked, rules_task, self.find_editors()]);
            }
            Finds::Told(n, seen) if n == page.tries => {
                page.reading = false;
                page.seen = Some(seen)
            }
            Finds::Told(..) => {}
            Finds::More(of, kind) => {
                if !page.whole.remove(&(of, kind)) {
                    page.whole.insert((of, kind));
                }
            }
            Finds::RuleTyped(text) => page.rule_input = text,
            Finds::RulesLoaded(rules) => {
                page.rules = rules;
                page.rules_loaded = true;
            }
            Finds::RuleAdd(allow) => {
                let pat = page.rule_input.trim().to_owned();
                if pat.is_empty() {
                    return Task::none();
                }
                if let Some(why) = self.rules_write_blocked() {
                    return self.toast(crate::toast::Toast::error(why));
                }
                let page = &mut self.tools;
                page.rule_input.clear();
                let list = if allow {
                    &mut page.rules.allow
                } else {
                    &mut page.rules.deny
                };
                if !list.iter().any(|x| x.eq_ignore_ascii_case(&pat)) {
                    list.push(pat);
                }
                return self.save_rules();
            }
            Finds::RuleRemove(allow, idx) => {
                if let Some(why) = self.rules_write_blocked() {
                    return self.toast(crate::toast::Toast::error(why));
                }
                let page = &mut self.tools;
                let list = if allow {
                    &mut page.rules.allow
                } else {
                    &mut page.rules.deny
                };
                if idx < list.len() {
                    list.remove(idx);
                    return self.save_rules();
                }
            }
        }
        Task::none()
    }
    fn rules_write_blocked(&self) -> Option<&'static str> {
        self.current().ssh.as_ref()?;
        let Some(link) = self.ssh_link().filter(|l| !l.pipe.closed()) else {
            return Some("SSH bağlantısı kapalı. Önce yeniden bağlan.");
        };
        if !link.knows(huddlemux_core::rules::FEATURE) {
            return Some(
                "Uzak bilgisayardaki Huddlemux komut kurallarını desteklemiyor. Önce orayı güncelle.",
            );
        }
        if !link.write {
            return Some("Komut kurallarını uzak bilgisayarda değiştirmek için önce yazmayı aç.");
        }
        None
    }
    fn load_rules(&self) -> Task<Msg> {
        if self.current().ssh.is_some() {
            let Some(link) = self
                .ssh_link()
                .filter(|l| !l.pipe.closed() && l.knows(huddlemux_core::rules::FEATURE))
            else {
                return Task::done(Finds::RulesLoaded(Default::default()).into());
            };
            let pipe = link.pipe.clone();
            let project = link.root.clone();
            return blocking(
                move || {
                    use crate::remote::Channel;
                    let req = serde_json::json!({"op": huddlemux_core::rules::FEATURE, "project": project});
                    let (_, val) = pipe.exchange(req).ok()?;
                    let raw = val.to_string();
                    Some(huddlemux_core::rules::Rules::parse(raw.as_bytes()))
                },
                |res| match res {
                    Some(r) => Finds::RulesLoaded(r).into(),
                    None => Msg::Seen,
                },
            );
        }
        blocking(huddlemux_core::rules::Rules::read, |r| {
            Finds::RulesLoaded(r).into()
        })
    }
    fn save_rules(&self) -> Task<Msg> {
        let rules = self.tools.rules.clone();
        if self.current().ssh.is_some() {
            let Some(link) = self
                .ssh_link()
                .filter(|l| !l.pipe.closed() && l.write && l.knows(huddlemux_core::rules::FEATURE))
            else {
                return Task::none();
            };
            let pipe = link.pipe.clone();
            let project = link.root.clone();
            return blocking(
                move || {
                    use crate::remote::Channel;
                    let req = serde_json::json!({
                        "op": huddlemux_core::rules::FEATURE,
                        "project": project,
                        "set": true,
                        "rules": {"allow": rules.allow, "deny": rules.deny}
                    });
                    pipe.exchange(req).map(|_| ())
                },
                |res| match res {
                    Ok(()) => Msg::Seen,
                    Err(e) => Msg::Say(crate::toast::Toast::error(e)),
                },
            );
        }
        if !crate::platform::keeps() {
            return Task::none();
        }
        blocking(
            move || rules.save(),
            |res| match res {
                Ok(()) => Msg::Seen,
                Err(e) => Msg::Say(crate::toast::Toast::error(e)),
            },
        )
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
        let page = &self.tools;
        let again = tool("refresh", "Yenile", Finds::Read.into(), c);
        let words = text(self.tools_of()).size(13).color(c.muted).width(Fill);
        let head = row![words, again].spacing(8).align_y(Center);
        let seen = match &page.seen {
            None => {
                let none = container(empty("tools", "Dosyalar okunuyor…", "", None, c));
                return column![head, none.height(260)].spacing(12).into();
            }
            Some(Err(why)) => {
                return column![head, notice("warn", c.red, why.as_str(), c)]
                    .spacing(12)
                    .into();
            }
            Some(Ok(seen)) => seen,
        };
        // Before all of them were looked for, nobody knows which one is missing.
        let looked = self.diagnostics.first().is_some();
        let here = |of: Provider| {
            let mut all = programs();
            !looked || all.any(|one| one.provider() == of && self.diagnostics.installed(one))
        };
        let shown: Vec<_> = seen.all.iter().filter(|tools| here(tools.of)).collect();
        if shown.iter().all(|tools| tools.rows.is_empty()) {
            let none = container(empty("tools", NONE, BELONGS, None, c)).height(260);
            return column![head, self.rules_card(c), none, self.tools_others(c)]
                .spacing(16)
                .into();
        }
        let mut body = Column::new()
            .spacing(22)
            .push(head)
            .push(self.rules_card(c));
        for tools in shown {
            body = body.push(self.tools_card(tools, seen.project.as_deref(), c))
        }
        body.push(self.tools_others(c)).into()
    }
    /// Interactive allowlist/denylist command rules card (works locally and over SSH).
    fn rules_card(&self, c: Ink) -> El<'_> {
        let input = field("Örn: git status veya rm -rf", &self.tools.rule_input)
            .on_input(|s| Finds::RuleTyped(s).into())
            .on_submit(Finds::RuleAdd(true).into());
        let has_input = !self.tools.rule_input.trim().is_empty();
        let allow_btn = press(
            "İzin ver",
            Look::Outline,
            has_input.then(|| Finds::RuleAdd(true).into()),
        );
        let deny_btn = press(
            "Engelle",
            Look::Danger,
            has_input.then(|| Finds::RuleAdd(false).into()),
        );
        let controls = row![input, allow_btn, deny_btn].spacing(8).align_y(Center);
        let list_row = |label: &'static str, tone, allow: bool, items: &[String]| {
            let chips = items.iter().enumerate().map(|(i, pat)| {
                let rm = tool("close", "Kaldır", Finds::RuleRemove(allow, i).into(), c);
                let chip = row![
                    iced_selection::text(pat.clone())
                        .size(12)
                        .font(crate::theme::mono())
                        .style(crate::kit::ink(tone)),
                    rm
                ]
                .spacing(4)
                .align_y(Center);
                El::from(
                    container(chip)
                        .padding([2, 6])
                        .style(move |_| crate::theme::surface(c.sunken, c.edge, 6.)),
                )
            });
            let row_chips = iced::widget::Row::with_children(chips)
                .spacing(6)
                .wrap()
                .vertical_spacing(6);
            column![small(label, c.muted), row_chips].spacing(4)
        };
        let mut parts: Vec<El> = vec![
            small(
                "Engel kuralları her zaman önceliklidir. Yerel ve SSH izinlerinde geçerlidir.",
                c.muted,
            ),
            controls.into(),
        ];
        if !self.tools.rules.allow.is_empty() {
            parts.push(list_row("İzinli komutlar", c.mint, true, &self.tools.rules.allow).into());
        }
        if !self.tools.rules.deny.is_empty() {
            parts.push(list_row("Engelli komutlar", c.red, false, &self.tools.rules.deny).into());
        }
        let card = sheet(parts, Padding::from([12, 14]), c);
        let title_bar = row![
            heading("Komut kuralları", c),
            iced::widget::space().width(Fill),
            crate::kit::press_small(
                "MCP & Beceri yöneticisi",
                Look::Outline,
                Some(crate::suite::Act::Open(crate::suite::DialogKind::Mcp).into()),
            )
        ]
        .align_y(Center);
        column![title_bar, card].spacing(8).into()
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
        let name = row![mark(tools.of, 15., c), heading(provider_name(tools.of), c)];
        let kinds = Kind::ALL.iter().filter_map(|&kind| {
            let rows: Vec<_> = tools.of(kind).collect();
            (!rows.is_empty()).then(|| self.tools_kind(tools.of, kind, &rows, project, c))
        });
        let mut parts: Vec<El> = kinds.collect();
        if parts.is_empty() {
            parts.push(small(NONE_HERE, c.muted))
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
        let list = column![head, Column::with_children(files).spacing(10)].spacing(8);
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
