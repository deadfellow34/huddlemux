//! One-shot outbound inventory. Never read attachment contents or call the model.
use super::{Act, App, Dialog, El, Ink, Look, Msg, Task, blocking, extra, glyph, press, small};
use crate::{app::Tab, lang::pick, view::cut};
use huddlemux_core::{model::clean, secrets};
use iced::widget::{column, row};
use std::collections::HashSet;

#[derive(Default)]
pub struct State {
    tab: u64,
    sequence: u64,
    rules: Option<String>,
    parts: Vec<(String, usize)>,
    files: Vec<(String, bool)>,
    bytes: usize,
    repeated: usize,
    risks: Vec<usize>,
    reading: bool,
}
#[derive(Clone, Debug)]
pub enum Action {
    Open,
    Rules(u64, String),
}

// Index long, nontrivial lines only. Cap history work even with huge tool output.
// Equal lines count once per extra occurrence, regardless of prior frequency.
fn duplicate_bytes<'a>(draft: &'a str, previous: impl Iterator<Item = &'a str>) -> usize {
    let mut lines = HashSet::new();
    let mut room = 512 * 1024;
    for text in previous.take(128) {
        let size = room.min(text.len());
        let text = &text[..text.floor_char_boundary(size)];
        lines.extend(text.lines().map(str::trim).filter(|s| s.len() >= 32));
        room -= size;
        if room == 0 {
            break;
        }
    }
    draft
        .lines()
        .map(str::trim)
        .filter(|s| s.len() >= 32 && !lines.insert(*s))
        .map(str::len)
        .sum()
}
fn estimate(n: usize) -> String {
    format!("≈ {}–{} token", n.div_ceil(4), n.div_ceil(2))
}
impl State {
    fn inspect(t: &Tab, sequence: u64) -> Self {
        let mut message = t.written().text;
        let typed = t.draft.text().trim_end().len();
        let mut parts = t.along.text_sizes(typed);
        if typed > 0 {
            parts.insert(0, (pick("Mesaj", "Message").into(), typed))
        }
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
        let history = previous.clone().map(|d| d.raw.as_str());
        let steps = previous
            .filter_map(|d| d.attempt.as_deref())
            .flat_map(|a| a.steps.iter().rev().take(8))
            .map(|s| s.output.as_str());
        let repeated = duplicate_bytes(&message, history.chain(steps));
        let mut names = HashSet::new();
        for d in t.docs.iter().rev().take(32) {
            names.extend(d.pictures.iter().map(|p| &p.file.path));
        }
        let files = t
            .pictures
            .iter()
            .map(|p| (clean(&p.file.name()), !names.insert(&p.file.path)))
            .collect();
        let risks = secrets::scan(&message)
            .into_iter()
            .map(|f| f.line)
            .take(10)
            .collect();
        Self {
            tab: t.id,
            sequence,
            parts,
            files,
            bytes: message.len(),
            repeated,
            risks,
            reading: t.along.reads(),
            rules: None,
        }
    }
}
impl App {
    pub(super) fn xray_act(&mut self, a: Action) -> Task<Msg> {
        match a {
            Action::Open => {
                let seq = self.extra.suite.xray.sequence.wrapping_add(1);
                self.extra.suite.xray = State::inspect(self.current(), seq);
                if self.current().ssh.is_none() {
                    let dir = self.current().chat.cwd.clone();
                    if dir.is_absolute() {
                        return blocking(
                            move || {
                                [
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
                                .join(", ")
                            },
                            move |names| Act::Xray(Action::Rules(seq, names)).into(),
                        );
                    }
                }
            }
            Action::Rules(seq, names) if seq == self.extra.suite.xray.sequence => {
                self.extra.suite.xray.rules = Some(names)
            }
            _ => {}
        }
        Task::none()
    }
    pub(super) fn xray_card(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let s = &self.extra.suite.xray;
        let mut body = column![small(
            "Açılıştaki taslak · Yerel inceleme, hiçbir içerik gönderilmedi.",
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
            for (label, n) in s.parts.iter().take(30) {
                body = body.push(small(
                    format!("{} · {}", cut(label, 76), estimate(*n)),
                    c.fg,
                ))
            }
            if s.parts.len() > 30 {
                body = body.push(small("İlk 30 bölüm gösteriliyor.", c.muted))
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
            for (name, again) in &s.files {
                let label = if *again {
                    pick("Aynı dosya yolu", "Same file path")
                } else {
                    pick("Ek", "Attachment")
                };
                body = body.push(small(
                    format!("{label} · {}", cut(name, 72)),
                    if *again { c.gold } else { c.fg },
                ));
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
                title: "Context X-Ray".into(),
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
}
