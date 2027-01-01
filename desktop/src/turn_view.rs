//! The end of a turn that did not finish: what happened, what helps, and the way
//! to try again.
use crate::lang::text;
use crate::{
    app::{App, Menu, Msg, Page},
    branch, broken, clock,
    details::Act,
    kit::{Look, press},
    navigation::tool,
    renewed,
    theme::{Ink, surface, weight},
    turn::Attempt,
    usage::renewal,
    view::{El, glyph, short_name, small},
};
use huddlemux_core::{
    failure::{Failure, Kind},
    fork::stuck,
    subscription::unsummed,
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{column, container, row, space},
};
use std::borrow::Cow;

/// Where the text begins, after the sign.
const INDENT: f32 = 27.;
/// Height of the title's line.
const LINE: f32 = 20.;

impl App {
    /// The turn failed with the model that would answer the next message too.
    fn same_model(&self, a: &Attempt) -> bool {
        a.model == self.current().state.model
    }
    /// What helps, in a sentence.
    fn advice(&self, a: &Attempt, f: &Failure) -> Option<String> {
        if a.refusal.as_deref().is_some_and(unsummed) {
            return None;
        }
        if a.refusal.is_some() && self.copy_gone(&self.current().chat.cwd) {
            let words =
                "Mesajın gönderilmedi. Kopya kaldırıldı, sohbeti proje klasöründe sürdürebilirsin.";
            return Some(words.into());
        }
        if a.refusal.as_deref().is_some_and(stuck) {
            let words =
                "Mesajın gönderilmedi. Önceki mesajları ona ekleyip buradan sürdürebilirsin.";
            return Some(words.into());
        }
        if a.refusal.is_some() {
            return Some("Mesajın gönderilmedi.".into());
        }
        let begun = self.current().may_go_on(a.id);
        let words = match f.kind {
            Kind::Model if self.same_model(a) => {
                "Başka bir model seç. Mesajın yalnızca yeniden denediğinde gönderilir."
            }
            Kind::Model => "Artık başka bir model seçili, yeniden deneyebilirsin.",
            Kind::Login => "Girişi Bağlantılar’da denetle, sonra yeniden dene.",
            Kind::Missing => "Aranan yerler ve kurulum adımları Bağlantılar’da.",
            Kind::Limit if a.remaining() > 0 => {
                return Some(format!(
                    "{} sn sonra yeniden deneyebilirsin.",
                    a.remaining()
                ));
            }
            Kind::Limit => "Biraz bekleyip yeniden dene.",
            Kind::Quota => {
                let Some((at, name)) = self.renews() else {
                    return Some("Ne zaman yenileneceği Kullanım sayfasında.".into());
                };
                return Some(format!(
                    "{name}: {}.",
                    renewal(at, huddlemux_core::time::now())
                ));
            }
            // Here it is the answer that was too long, thinking included.
            Kind::Length if self.current().chat.connection.api() => {
                "Yanıt, düşünmeyle birlikte sınırı aştı. Daha düşük bir çaba seç ya da soruyu böl."
            }
            Kind::Length => "Sohbeti özetlemek yer açar. Yeni bir sohbet de açabilirsin.",
            Kind::Refused if f.safety().is_some() => {
                "Denetim zararsız mesajlarda da yanılabilir. Amacını ve yetkini açıkça yaz, şifre ve hesap bilgisi ekleme, ya da başka bir model seç."
            }
            Kind::Refused if f.reviewed() => {
                "Yapılanlar yerinde duruyor. Adımlara kendin karar vermek için “Önce sor” iznini seç, sonra devam etmesini iste."
            }
            Kind::Refused => "Mesajını değiştirip yeniden gönderebilirsin.",
            Kind::Timeout => {
                "Asistanın çalıştığı bilgisayarda bağlantıyı ve oturumu denetle. Tekrar göndermeden önce sohbet geçmişini kontrol et."
            }
            Kind::Silent if begun => {
                "Yapılanlar yerinde duruyor. Uzun bir komut çalışıyorduysa önce bittiğini denetle."
            }
            Kind::Silent => "Biraz bekleyip yeniden dene.",
            Kind::Closed if begun => {
                "Yapılanlar yerinde duruyor. Devam edince program yeniden başlar."
            }
            Kind::Closed => "Yeniden deneyince program baştan başlar.",
            Kind::Garbled => {
                "Asistanın programı ya da Huddlemux eski kalmış olabilir, ikisini de güncelle."
            }
            Kind::Busy => {
                "Bu senden kaynaklanmıyor. Biraz bekleyip yeniden dene, sürerse başka bir model seç."
            }
            Kind::Offline => {
                "Asistanın çalıştığı bilgisayarın internet bağlantısını, varsa VPN’i denetle, sonra yeniden dene."
            }
            Kind::Unknown if !a.reason.is_empty() => {
                return Some(format!("Asistanın açıklaması: {}", a.reason));
            }
            Kind::Unknown => match f.number {
                Some(n) => {
                    return Some(format!(
                        "Asistan {n} kodlu bir hata bildirdi, nedenini Huddlemux tanımıyor."
                    ));
                }
                None => "Asistan bir neden bildirmedi.",
            },
            Kind::Cancelled | Kind::Interrupted => return None,
        };
        Some(words.into())
    }
    /// The step that helps most. Only the last turn offers one.
    fn remedy(&self, a: &Attempt, kind: Kind) -> Option<(Cow<'static, str>, Msg)> {
        let step = |name: &'static str, msg| Some((name.into(), msg));
        if a.refusal.as_deref().is_some_and(unsummed) {
            return None;
        }
        if a.refusal.is_some() && self.copy_gone(&self.current().chat.cwd) {
            return step("Proje klasöründe sürdür", crate::apart::Act::GoOn.into());
        }
        if a.refusal.as_deref().is_some_and(stuck) {
            return step(branch::QUOTES, branch::Act::Quotes(a.input).into());
        }
        let asked = self.current().asked_by(a.input);
        if a.refusal.is_some() {
            return step("Düzenle", Msg::EditAgain(a.input)).filter(|_| asked);
        }
        match kind {
            Kind::Model if self.same_model(a) => step("Model değiştir", Msg::Menu(Menu::Model)),
            Kind::Login | Kind::Missing => step("Bağlantıları aç", Msg::Page(Page::Connections)),
            Kind::Quota => match (self.account_offer(), self.other_assistant(a)) {
                (Some((to, whose)), _) => {
                    let go = crate::accounts::Act::GoOn(self.current().id, to);
                    Some((format!("{whose} hesabıyla devam et").into(), go.into()))
                }
                (None, Some(other)) => Some(other),
                (None, None) => step("Kullanımı aç", Msg::Page(Page::Usage)),
            },
            Kind::Length if self.may_compact() => step("Sohbeti özetle", Act::Compact.into()),
            Kind::Refused if asked => step("Düzenle", Msg::EditAgain(a.input)),
            _ => None,
        }
    }
    /// Another assistant that could go on when the quota is used up.
    fn other_assistant(&self, a: &Attempt) -> Option<(Cow<'static, str>, Msg)> {
        let (to, unknown) = self.stand_in_choice()?;
        let name = if unknown {
            format!("{} ile sürdür · kota bilinmiyor", short_name(to))
        } else {
            format!("{} ile sürdür", short_name(to))
        };
        Some((name.into(), Msg::Relieve(to, a.input)))
    }
    pub fn failure_row<'a>(&'a self, a: &'a Attempt, c: Ink, index: usize) -> El<'a> {
        let Some(f) = &a.failure else {
            return space().into();
        };
        let t = self.current();
        let last = index + 1 == t.docs.len() && !t.busy;
        // Nothing begins here while the chat waits for its copy.
        let still = last && t.making.is_none();
        let more = self.dots(index, "Seçenekler", c);
        // The same line as under a finished turn.
        let end = clock::turn_footer(a).filter(|_| self.prefs.clock && a.refusal.is_none());
        let end = end.map(|end| small(end, c.muted));
        let futile = matches!(f.kind, Kind::Length | Kind::Refused);
        let writable = t.ssh.is_none() || self.ssh_writable();
        let again = t.retries(a.id) && !futile && writable;
        let again = again.then(|| Msg::Retry(t.id, a.id));
        let onward = writable && still && t.may_go_on(a.id);
        let onward = onward.then(|| broken::Act::GoOn(t.id, a.id).into());
        let anew = match onward {
            Some(_) => broken::ANEW,
            None => "Yeniden dene",
        };
        if f.kind == Kind::Cancelled {
            // The log records the interruption, but not necessarily who requested it.
            let edit = a.observed
                && still
                && writable
                && !t.occupied()
                && !t.runs_there()
                && t.asked_by(a.input);
            let again = if edit {
                Some(press(
                    "Düzenle",
                    Look::Outline,
                    Some(Msg::EditAgain(a.input)),
                ))
            } else {
                again.map(|msg| press(anew, Look::Outline, Some(msg)))
            };
            let onward = onward.map(|msg| press(broken::TITLE, Look::Outline, Some(msg)));
            let label = if !t.docs[index].answered() {
                "Yanıt gelmeden durduruldu."
            } else {
                f.message()
            };
            let words = text(label).size(14).color(c.muted);
            let stopped = row![glyph("stop", c.muted, 16.), words]
                .spacing(7)
                .align_y(Center);
            let line = row![stopped, onward, again, more, space().width(Fill), end].spacing(8);
            return column![line.align_y(Center), self.trace(a, f, c)]
                .spacing(8)
                .into();
        }
        let tone = c.red;
        let title = text(a.refusal.as_deref().unwrap_or(f.message()))
            .size(14.5)
            .line_height(1.4)
            .font(weight(Weight::Medium))
            .color(c.fg)
            .width(Fill);
        let sign = container(glyph("warn", tone, 17.)).padding(Padding::ZERO.top(2));
        let advice = self.advice(a, f).filter(|_| last);
        let advice = advice.map(|words| text(words).size(13).line_height(1.45).color(c.muted));
        let scene = scene(a, f).filter(|_| a.refusal.is_none());
        let scene = scene.map(|words| text(words).size(12.5).line_height(1.45).color(c.muted));
        let mut words = column![title, advice, scene].spacing(3).width(Fill);
        if still && f.kind == Kind::Quota {
            let accounts = self.account_lines().into_iter();
            for line in accounts.chain(self.alternative_line()) {
                words = words.push(small(line, c.muted));
            }
        }
        let remedy = self.remedy(a, f.kind).filter(|_| still);
        let main = |taken: bool| match taken {
            true => Look::Outline,
            false => Look::Primary,
        };
        let look = main(remedy.is_some() || onward.is_some());
        let onward = onward.map(|msg| press(broken::TITLE, main(remedy.is_some()), Some(msg)));
        // An own account comes first, and the other assistant stands beside it.
        let other = (still && f.kind == Kind::Quota && self.account_offer().is_some())
            .then(|| self.other_assistant(a))
            .flatten();
        let other = other.map(|(name, msg)| press(name, Look::Outline, Some(msg)));
        let remedy = remedy.map(|(name, msg)| press(name, Look::Primary, Some(msg)));
        let again = again.map(|msg| press(anew, look, Some(msg)));
        let wait = (still && f.kind == Kind::Quota && self.no_wait().is_none()).then(|| {
            let msg = renewed::Act::Wait(t.id).into();
            press(renewed::TITLE, Look::Outline, Some(msg))
        });
        let indented = Padding::ZERO.left(INDENT);
        let trace = self.trace(a, f, c).map(|t| container(t).padding(indented));
        let head = row![sign, words].spacing(10);
        // Without a step to take, one line is enough.
        let plain = remedy.is_none() && onward.is_none() && again.is_none();
        let card = if plain {
            let end = row![end, more].spacing(6).align_y(Center);
            // The dots are taller than the line they stand in.
            let end = container(end).height(LINE).align_y(Center);
            column![head.push(end), trace]
        } else {
            let acts = row![
                remedy,
                other,
                onward,
                wait,
                again,
                more,
                space().width(Fill),
                end
            ];
            let acts = acts.spacing(6).align_y(Center);
            column![head, container(acts).padding(indented), trace]
        };
        let below = if plain { 11 } else { 8 };
        container(card.spacing(8))
            .width(Fill)
            .padding(Padding::from([11, 14]).bottom(below))
            .style(move |_| surface(tone.scale_alpha(0.08), tone.scale_alpha(0.3), 12.))
            .into()
    }
    /// What a report of the failure needs. No text of the provider is in it.
    fn trace<'a>(&'a self, a: &'a Attempt, f: &'a Failure, c: Ink) -> Option<El<'a>> {
        if !a.details {
            return None;
        }
        let mark = format!("O-{:x}-{:x}", self.current().id, a.id);
        let code = match f.number {
            Some(n) => format!("{} ({n})", f.code),
            None => f.code.into(),
        };
        let mut whole = format!("{} · {code} · {mark}", a.connection.label());
        if !a.model.is_empty() {
            whole += &format!(" · {}", a.model)
        }
        if let Some(end) = a.end {
            whole += &format!(
                " · {} sn · {} adım",
                (end - a.start).as_secs(),
                a.steps.len()
            )
        }
        let part = |name: &'static str, value: String| {
            row![small(name, c.muted), small(value, c.fg)].spacing(6)
        };
        let line = row![
            part("Asistan", a.connection.label().into()),
            part("Kod", code),
            part("Kayıt", mark),
            tool("copy", "Tanıyı kopyala", Msg::CopyText(whole), c)
        ];
        Some(line.spacing(16).align_y(Center).into())
    }
}

/// Where the work stood when an answer broke off for a reason that tells little.
fn scene(a: &Attempt, f: &Failure) -> Option<String> {
    use Kind::*;
    if !matches!(f.kind, Silent | Closed | Garbled | Interrupted | Unknown) {
        return None;
    }
    let step = a.steps.last()?;
    let line = [&step.input, &step.detail, &step.name]
        .into_iter()
        .find_map(|t| t.lines().map(str::trim).find(|l| !l.is_empty()))?;
    let mut line: String = line.chars().take(161).collect();
    if line.chars().count() > 160 {
        line.pop();
        line.push('…')
    }
    let state = match step.status.as_str() {
        "Sona erdi" => "bitmeden kesildi".into(),
        other => other.to_lowercase(),
    };
    Some(format!(
        "{} adım yapıldı. Son adım ({state}): {line}",
        a.steps.len()
    ))
}

#[cfg(test)]
mod tests;
