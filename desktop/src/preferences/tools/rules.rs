//! The rules for commands: read from and written to the computer of the chat in view.
use super::*;
use huddlemux_core::rules::{FEATURE, Rules};
use iced::widget::column;

pub(super) const RULES_UNREAD: &str = "Kurallar henüz okunmadı. Birazdan yeniden dene.";
const RULES_UNKNOWN: &str =
    "Uzak bilgisayardaki Huddlemux komut kurallarını desteklemiyor. Önce orayı güncelle.";

impl App {
    /// The computer whose rules count for the chat in view. The list is kept once
    /// for each computer, so a link that comes back still has the same one.
    pub(super) fn rules_place(&self) -> String {
        let ssh = self.current().ssh.as_ref();
        ssh.map_or_else(String::new, |s| format!("ssh:{}", s.space))
    }
    /// Says why nothing was changed, and reads the list when that was missing.
    pub(super) fn rules_refused(&mut self, why: &'static str) -> Task<Msg> {
        let toast = self.toast(crate::toast::Toast::error(why));
        if why == RULES_UNREAD {
            return Task::batch([toast, self.load_rules()]);
        }
        toast
    }
    /// Writing replaces the whole list, so it has to be the list of that computer.
    pub(super) fn rules_write_blocked(&self) -> Option<&'static str> {
        let unread = self.tools.rules_of.as_ref() != Some(&self.rules_place());
        self.rules_far_blocked()
            .or_else(|| unread.then_some(RULES_UNREAD))
    }
    fn rules_far_blocked(&self) -> Option<&'static str> {
        self.current().ssh.as_ref()?;
        let Some(link) = self.ssh_link().filter(|l| !l.pipe.closed()) else {
            return Some("SSH bağlantısı kapalı. Önce yeniden bağlan.");
        };
        if !link.knows(FEATURE) {
            return Some(RULES_UNKNOWN);
        }
        if !link.write {
            return Some("Komut kurallarını uzak bilgisayarda değiştirmek için önce yazmayı aç.");
        }
        None
    }
    pub(super) fn load_rules(&self) -> Task<Msg> {
        let of = self.rules_place();
        if self.current().ssh.is_some() {
            let link = self.ssh_link().filter(|l| !l.pipe.closed());
            let Some(link) = link else {
                let why = "SSH bağlantısı kapalı. Önce yeniden bağlan.".to_owned();
                return Task::done(Finds::RulesLoaded(of, Err(why)).into());
            };
            if !link.knows(FEATURE) {
                let why = RULES_UNKNOWN.to_owned();
                return Task::done(Finds::RulesLoaded(of, Err(why)).into());
            }
            let pipe = link.pipe.clone();
            let project = link.root.clone();
            return blocking(
                move || {
                    use crate::remote::Channel;
                    let req = serde_json::json!({"op": FEATURE, "project": project});
                    let (_, val) = pipe.exchange(req)?;
                    let raw = val.to_string();
                    Ok(Rules::parse(raw.as_bytes()))
                },
                move |res| Finds::RulesLoaded(of.clone(), res).into(),
            );
        }
        blocking(Rules::read, move |r| {
            Finds::RulesLoaded(of.clone(), Ok(r)).into()
        })
    }
    pub(super) fn save_rules(&self) -> Task<Msg> {
        let rules = self.tools.rules.clone();
        if self.current().ssh.is_some() {
            let Some(link) = self
                .ssh_link()
                .filter(|l| !l.pipe.closed() && l.write && l.knows(FEATURE))
            else {
                return Task::none();
            };
            let pipe = link.pipe.clone();
            let project = link.root.clone();
            return blocking(
                move || {
                    use crate::remote::Channel;
                    let req = serde_json::json!({
                        "op": FEATURE,
                        "project": project,
                        "set": true,
                        "rules": {"allow": rules.allow, "deny": rules.deny}
                    });
                    pipe.exchange(req).map(|_| ())
                },
                |res| match res {
                    Ok(()) => Msg::Seen,
                    Err(e) => Finds::RulesUnsaved(e).into(),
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
                Err(e) => Finds::RulesUnsaved(e).into(),
            },
        )
    }
    /// Tab 2: Spacious Allowlist / Denylist command rules with 1-click presets (local & SSH).
    pub(super) fn tools_rules_tab(&self, c: Ink) -> El<'_> {
        // Enter does nothing: it would have to guess whether to allow or to block.
        let input = field("Örn: git status veya rm -rf", &self.tools.rule_input)
            .on_input(|s| Finds::RuleTyped(s).into());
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

        // Quick-add preset pills inspired by Timujaponya/araclar.
        let safe_presets = ["git status", "git diff", "cargo test", "npm test"];
        let block_presets = ["rm -rf", "git push --force", "git reset --hard", "sudo"];
        let preset_pill = |allow: bool, pat: &'static str| {
            let tone = if allow { c.mint } else { c.red };
            let txt = format!("+ {pat}");
            El::from(
                button(
                    iced_selection::text(txt)
                        .size(11.5)
                        .font(mono())
                        .style(crate::kit::ink(tone)),
                )
                .padding([3, 8])
                .style(move |theme, status| {
                    let c = colors(theme);
                    let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: Some(if hot { c.active } else { c.sunken }.into()),
                        text_color: tone,
                        border: Border::default().rounded(6.).width(1).color(if hot {
                            tone
                        } else {
                            c.edge
                        }),
                        ..Default::default()
                    }
                })
                .on_press(Finds::RulePreset(allow, pat.to_owned()).into()),
            )
        };
        let presets_row = UiRow::with_children(
            safe_presets
                .into_iter()
                .map(|p| preset_pill(true, p))
                .chain(block_presets.into_iter().map(|p| preset_pill(false, p)))
                .collect::<Vec<_>>(),
        )
        .spacing(6)
        .wrap()
        .vertical_spacing(6);

        let top_card = sheet(
            vec![
                small(
                    "Engel kuralı izin kuralından önce gelir. Bu bilgisayarın ve bağlandığın bilgisayarların listeleri ayrıdır.",
                    c.muted,
                ),
                controls.into(),
                column![small("Hızlı kurallar", c.muted), presets_row]
                    .spacing(6)
                    .into(),
            ],
            Padding::from([12, 14]),
            c,
        );

        let rule_box = |title_str: &'static str,
                        subtitle: &'static str,
                        tone: Color,
                        allow: bool,
                        items: &[String]| {
            let head = row![
                text(title_str)
                    .size(13.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg),
                badge(items.len().to_string(), tone),
            ]
            .spacing(8)
            .align_y(Center);
            let content: El<'_> = if items.is_empty() {
                small("Henüz kural eklenmedi.", c.muted)
            } else {
                let chips = items.iter().enumerate().map(|(i, pat)| {
                    let rm = tool("close", "Kaldır", Finds::RuleRemove(allow, i).into(), c);
                    let chip = row![
                        iced_selection::text(pat.clone())
                            .size(12)
                            .font(mono())
                            .style(crate::kit::ink(tone)),
                        rm
                    ]
                    .spacing(4)
                    .align_y(Center);
                    El::from(
                        container(chip)
                            .padding([3, 7])
                            .style(move |_| surface(c.sunken, c.edge, 7.)),
                    )
                });
                UiRow::with_children(chips)
                    .spacing(6)
                    .wrap()
                    .vertical_spacing(6)
                    .into()
            };
            container(column![head, small(subtitle, c.muted), content].spacing(8))
                .padding([12, 14])
                .width(Fill)
                .style(move |_| surface(c.layer, c.line(), 10.))
        };

        let allow_card = rule_box(
            "İzinli komutlar",
            "Onay sormadan çalışmasına izin verilen komut desenleri. Komut başka bir klasörde çalışacaksa ya da dosya yazan, veri gönderen veya program başlatan bir seçenek içeriyorsa yine sorulur.",
            c.mint,
            true,
            &self.tools.rules.allow,
        );
        let deny_card = rule_box(
            "Engelli komutlar",
            "Bu komutlar, araya seçenekler girse de reddedilir. Claude Code’da her modda geçerlidir. Diğer asistanlarda yalnızca izin istedikleri komutları durdurur.",
            c.red,
            false,
            &self.tools.rules.deny,
        );
        let columns = row![allow_card, deny_card].spacing(12);
        let failed = self.tools.rules_failed.as_deref();
        let failed = failed.map(|why| notice("warn", c.gold, why, c));
        column![top_card, failed, columns].spacing(14).into()
    }
}
