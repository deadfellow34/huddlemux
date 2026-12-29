//! What the watch shows below the line about the pull request, and the question about a merge.
use super::{Eye, Kind, Watch};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    fit,
    git::{
        Repo,
        card::{field as fact, note},
        request::{Ask, Hub},
    },
    header::flag,
    kit::{Look, pills, press, press_small, scroll, setting, setting_in, still, switch},
    theme::Ink,
    view::{El, glyph, small},
};
use huddlemux_core::{
    git::request::{Agreed, Fit, Known, Review, Seen, TRIES, Thread},
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::{Fill, Shrink},
    Padding,
    widget::{Column, column, container, row},
};

const WIDTH: f32 = 520.;
/// Widest the lines below the pull request get.
const ROOM: f32 = 900.;
/// Height of the list of comments, about three of them.
const LIST: f32 = 150.;
/// Letters of a commit id that stand for it.
const SHORT: usize = 7;

fn short(head: &str) -> &str {
    head.get(..SHORT).unwrap_or(head)
}
fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Squash => "Tek commit yap",
        Kind::Merge => "Birleştirme commit’i",
        Kind::Rebase => "Sırayla ekle",
    }
}
fn kind_does(kind: Kind) -> &'static str {
    match kind {
        Kind::Squash => "Daldaki commit’ler hedef dala tek bir commit olarak girer.",
        Kind::Merge => "Commit’ler olduğu gibi kalır, bir birleştirme commit’i eklenir.",
        Kind::Rebase => "Commit’ler hedef dalın ucuna sırayla eklenir, kimlikleri değişir.",
    }
}
/// What people have said, and what holds a merge back.
fn stands(seen: &Seen, base: &str, c: Ink) -> Vec<(&'static str, String, Color)> {
    let review = match seen.review {
        Review::Changes => Some(("warn", "İncelemede değişiklik istendi.", c.red)),
        Review::Awaited => Some(("clock", "İnceleme onayı bekleniyor.", c.gold)),
        Review::Approved => Some(("check", "İnceleme onaylandı.", c.success)),
        Review::Free => None,
    };
    let review = review.map(|(sign, words, tone)| (sign, words.to_owned(), tone));
    let fit = match seen.fit {
        Fit::Torn => Some(format!(
            "{base} dalıyla çakışıyor, önce çakışmalar çözülmeli."
        )),
        Fit::Behind => Some(format!(
            "{base} dalı ilerledi, önce oradaki commit’ler alınmalı."
        )),
        _ => None,
    };
    let fit = fit.map(|words| ("warn", words, c.gold));
    review.into_iter().chain(fit).collect()
}

impl App {
    /// The flags for the line itself.
    pub(in crate::git::request) fn eye_flags<'a>(&'a self, hub: &'a Hub, c: Ink) -> Option<El<'a>> {
        let watch = self.forge.eye_on(hub)?;
        let open = watch.seen.as_ref().map_or(0, |seen| seen.threads.len());
        let open = (open > 0 && self.git_wide()).then(|| {
            let hint = "Yanıt bekleyen inceleme yorumları".to_owned();
            flag(
                "chat",
                format!("{open} açık yorum"),
                c.gold,
                hint,
                Eye::Show.into(),
            )
        });
        let (words, tone) = match self.forge.watches(hub) {
            true => ("Bekçi açık", c.success),
            false => ("Bekçi", c.muted),
        };
        let hint = match hub.watched {
            true => "İnceleme yorumlarını ve bekçiyi gizle",
            false => "İnceleme yorumları, kendiliğinden düzeltme ve birleştirme",
        };
        let eye = flag("shield", words.into(), tone, hint.into(), Eye::Show.into());
        Some(row![open, eye].spacing(6).align_y(Center).into())
    }
    /// All about it, below the checks.
    pub(in crate::git::request) fn eye_card<'a>(&'a self, hub: &'a Hub, c: Ink) -> Option<El<'a>> {
        let watch = self.forge.eye_on(hub).filter(|_| hub.watched)?;
        let base = watch.known.request.as_ref().map_or("", |r| &r.base);
        let seen = watch.seen.as_ref();
        let stands = seen.map(|seen| stands(seen, base, c)).unwrap_or_default();
        let lines = stands
            .into_iter()
            .map(|(sign, words, tone)| told(sign, words, tone, c));
        let news = watch.news.as_ref().map(|(at, news)| {
            let (sign, tone) = match news.good {
                true => ("check", c.success),
                false => ("warn", c.gold),
            };
            let words = crate::lang::say(&news.words);
            told(sign, format!("{} · {words}", time::clock(*at)), tone, c)
        });
        let threads = seen.filter(|seen| !seen.threads.is_empty());
        let threads = threads.map(|seen| comments(&seen.threads, c));
        let all = Column::with_children(lines)
            .push(threads)
            .push(self.fix_row(watch, c))
            .push(merge_row(watch, c))
            .push(news)
            .push(foot(watch, c))
            .spacing(10);
        let all = container(all).padding(Padding::new(0.).left(14).right(12).top(4).bottom(10));
        // In a wide window the switches stay near their names.
        let all = all.max_width(ROOM);
        Some(all.into())
    }
    fn fix_row<'a>(&'a self, watch: &'a Watch, c: Ink) -> El<'a> {
        let title = "Kontroller kırılınca düzelt";
        let guard = &watch.guard;
        if guard.spent() && !guard.fix {
            let hint =
                format!("Bu pull request için {TRIES} deneme de kullanıldı. Kalanına kendin bak.");
            return setting_in(c.muted, title, hint, still(false, c), c);
        }
        let other = self.tabs.iter().find(|t| guard.fix && t.id == watch.chat);
        let other = other.filter(|t| t.id != self.current().id);
        let hint = match other {
            Some(t) => format!("Günlüğün sonu “{}” sohbetinin asistanına gider.", t.title),
            None if guard.fix && !watch.here && watch.seen.is_some() => {
                "Klasörde başka bir dal açık. Bu dal açılınca sürer.".into()
            }
            None if guard.tries > 0 => format!(
                "Günlüğün sonunu bu sohbetin asistanına gönderir. {} / {TRIES} deneme kullanıldı.",
                guard.tries
            ),
            None => format!(
                "Günlüğün sonunu bu sohbetin asistanına gönderir, en çok {TRIES} kez. Asistan kendi izinleriyle çalışır."
            ),
        };
        setting(title, hint, switch(guard.fix, Eye::Fix.into(), c), c)
    }

    /// The question before a merge, which is for one commit only.
    pub(in crate::git::request) fn merge_card<'a>(
        &'a self,
        repo: &'a Repo,
        agreed: &'a Agreed,
        c: Ink,
    ) -> Option<El<'a>> {
        let known = repo.hub.known.as_ref()?;
        let request = known.request.as_ref()?;
        let seen = self.forge.eye_on(&repo.hub)?.seen.as_ref()?;
        let kinds = seen.kinds.iter().map(|kind| {
            let chosen = *kind == agreed.kind;
            (kind_name(*kind), chosen, Eye::Choose(*kind).into())
        });
        let title = format!("#{} {}", request.number, request.title);
        let places = column![
            fact("İstek", title, c),
            fact(
                "Dal",
                format!("{} → {}", known.spot.branch, request.base),
                c
            ),
            fact("Commit", short(&agreed.head).to_owned(), c)
        ];
        let who = "Bütün kontroller geçince birleştirilir. Bunun için pencere açık kalmalı.";
        let body = column![
            places.spacing(7),
            pills(kinds, c),
            small(kind_does(agreed.kind), c.muted),
            note(who, c.muted),
            unsent(known, c),
            small(
                "Dala yeni bir commit gelirse birleştirmez, yeniden sorman gerekir.",
                c.muted
            )
        ];
        let leave = Msg::from(Ask::Answer(false));
        let yes = press("Geçince birleştir", Look::Primary, Some(Eye::Agree.into()));
        let dialog = Dialog {
            sign: glyph("merge", c.fg, 18.),
            title: "Hepsi geçince birleştirilsin mi?".into(),
            body,
            bar: row![press("Vazgeç", Look::Outline, Some(leave.clone())), yes],
            width: WIDTH,
            leave,
        };
        Some(self.dialog(dialog, c))
    }
}
/// Commits that are only here are no part of it.
fn unsent<'a>(known: &Known, c: Ink) -> Option<El<'a>> {
    let n = known.spot.unsent.filter(|n| *n > 0)?;
    let words = format!("{n} commit henüz gönderilmedi, birleştirmeye girmez.");
    Some(note(words, c.gold))
}
fn told<'a>(sign: &'static str, words: String, tone: Color, c: Ink) -> El<'a> {
    let words = text(words)
        .size(13)
        .color(c.fg)
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph);
    row![glyph(sign, tone, 15.), words]
        .spacing(9)
        .align_y(Center)
        .into()
}
fn merge_row<'a>(watch: &'a Watch, c: Ink) -> El<'a> {
    let title = "Hepsi geçince birleştir";
    let off = |hint: &str| setting_in(c.muted, title, hint, still(false, c), c);
    let Some(seen) = &watch.seen else {
        return off(match watch.trouble.is_empty() {
            true => "Okunuyor…",
            false => "GitHub’dan okununca açılabilir.",
        });
    };
    if seen.kinds.is_empty() {
        return off("Bu hesap bu depoda birleştiremiyor.");
    }
    let hint = match &watch.guard.merge {
        _ if seen.queued => {
            "GitHub, kuralları tamamlanınca kendisi birleştirecek. Pencere kapalı olsa da sürer."
                .into()
        }
        Some(_) if seen.checks.is_empty() => {
            "Bu pull request’in henüz kontrolü yok. İlki geçince birleştirilir.".into()
        }
        Some(agreed) => format!(
            "{} commit’i için onay verildi ({}).",
            short(&agreed.head),
            crate::lang::say(kind_name(agreed.kind))
        ),
        None => "Önce nasıl birleştirileceğini sorar. Yeni commit gelirse onayın düşer.".to_owned(),
    };
    setting(title, hint, switch(watch.merges(), Eye::Merge.into(), c), c)
}
fn foot<'a>(watch: &Watch, c: Ink) -> El<'a> {
    if !watch.trouble.is_empty() {
        let words = format!("GitHub’a bakılamadı. {}", crate::lang::say(&watch.trouble));
        return told("warn", words, c.gold, c);
    }
    let last = match watch.at {
        0 => String::new(),
        at => format!(" En son {} baktı.", time::clock(at)),
    };
    small(
        format!("Bekçi pencere açıkken dakikada bir bakar.{last}"),
        c.muted,
    )
}
/// Comments that nobody has settled. A press puts one into the message.
fn comments<'a>(all: &'a [Thread], c: Ink) -> El<'a> {
    let mut rows = Column::new().spacing(8);
    for (i, thread) in all.iter().enumerate() {
        let line = thread.line.map(|n| format!(":{n}")).unwrap_or_default();
        let place = format!("{} · {}{line}", thread.author, thread.path);
        let place = fit::own(place).size(12.).color(c.muted).width(Fill);
        let first = thread.text.lines().find(|l| !l.trim().is_empty());
        let words = fit::own(first.unwrap_or_default().trim().to_owned());
        let words = words.size(13.).color(c.fg).width(Fill);
        let ask = press_small("Mesaja ekle", Look::Outline, Some(Eye::Quote(i).into()));
        let bar = row![column![words, place].spacing(2).width(Fill), ask];
        rows = rows.push(bar.spacing(9).align_y(Center))
    }
    let rows = scroll(container(rows).padding(Padding::ZERO.right(12)));
    container(rows.height(Shrink)).max_height(LIST).into()
}
