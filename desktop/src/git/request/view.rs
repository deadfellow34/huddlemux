//! The line about the pull request below the one about the branch, and the card that opens one.
use super::{Ask, Card, Doing, Hub, OPEN, TEXT, TITLE, open};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    fit::fit,
    git::{
        Call, Repo,
        card::{field as fact, note},
        view::{stripe, switch},
    },
    header::flag,
    kit::{Look, badge, field, labelled, mark, notice, press, press_small, scroll, tip, writing},
    navigation::tool,
    theme::{Ink, weight},
    view::{El, glyph, short_name, small, to_name},
};
use huddlemux_core::{
    git::{
        request::{Check, Outcome, Request, State},
        status::Status,
    },
    time,
};
use iced::{
    Alignment::Center,
    Color,
    Length::{Fill, Shrink},
    Padding,
    font::Weight,
    widget::{Column, column, container, row, tooltip::Position::Bottom},
};

const WIDTH: f32 = 580.;
/// Height of the list of checks.
const LIST: f32 = 190.;

fn tells(state: State, c: Ink) -> (&'static str, Color) {
    match state {
        State::Open => (crate::lang::pick("Açık", "Open"), c.success),
        State::Draft => ("Taslak", c.muted),
        State::Merged => ("Birleştirildi", c.mint),
        State::Closed => ("Kapatıldı", c.red),
    }
}
fn shows(outcome: Outcome, c: Ink) -> (&'static str, &'static str, Color) {
    match outcome {
        Outcome::Failed => ("warn", "başarısız", c.red),
        Outcome::Running => ("clock", "sürüyor", c.gold),
        Outcome::Passed => ("check", "geçti", c.success),
        Outcome::Skipped => ("minus", "atlandı", c.muted),
    }
}

impl App {
    /// None until somebody asked, and on another branch.
    pub(in crate::git) fn hub_line<'a>(
        &'a self,
        repo: &'a Repo,
        status: &Status,
        c: Ink,
    ) -> Option<El<'a>> {
        let hub = &repo.hub;
        let words = match hub.does() {
            Some(Doing::Look) => "GitHub’a soruluyor…",
            // The card says it as long as it is there.
            Some(Doing::Open) if !hub.asks() => "Pull request açılıyor…",
            _ => "",
        };
        if !words.is_empty() {
            let asks = hub.does() == Some(Doing::Look);
            let stop = asks.then(|| press("Durdur", Look::Outline, Some(Ask::Stop.into())));
            let bar = row![glyph("globe", c.muted, 16.), said(words, c), stop];
            return Some(stripe(bar.spacing(9), 14.));
        }
        let close = || tool("close", "Kapat", Ask::Dismiss.into(), c);
        let web = |msg: Msg| press("Tarayıcıda aç", Look::Outline, Some(msg));
        if let Some(why) = &hub.trouble {
            let words = text(why)
                .size(13)
                .color(c.fg)
                .width(Fill)
                .wrapping(text::Wrapping::WordOrGlyph);
            let again = press("Yenile", Look::Outline, Some(Ask::Look(false).into()));
            let bar = row![glyph("warn", c.gold, 16.), words, web(Call::Web.into())];
            return Some(stripe(bar.push(again).push(close()).spacing(9), 6.));
        }
        let known = hub.here(status)?;
        let hint = format!("Yenile. En son {} okundu.", time::clock(hub.at));
        let again = tool("refresh", hint, Ask::Look(false).into(), c);
        let new = || press(OPEN, Look::Outline, Some(Ask::Look(true).into()));
        let Some(request) = &known.request else {
            let bar = if known.spot.unsent.is_none() {
                let send = press("Gönder…", Look::Outline, Some(Call::Send.into()));
                let words = "Bu dal GitHub’da yok. Pull request için önce gönder.";
                row![glyph("info", c.muted, 16.), said(words, c), send]
            } else {
                let words = "Bu dalın pull request’i yok.";
                row![glyph("info", c.muted, 16.), said(words, c), new()]
            };
            return Some(stripe(bar.push(again).push(close()).spacing(9), 6.));
        };
        let (state, tone) = tells(request.state, c);
        let title = said(format!("#{} {}", request.number, request.title), c);
        let bar = row![glyph("merge", tone, 16.), title, badge(state, tone)];
        let bar = bar.push(summary(request, hub.listed, c));
        let alive = open(known);
        let bar = bar.push(alive.then(|| self.eye_flags(hub, c)).flatten());
        let bar = bar.push((!open(known) && self.git_wide()).then(new));
        let page = Msg::OpenLink(request.url.clone());
        let page = match self.git_wide() {
            true => web(page),
            false => tool("external", "Tarayıcıda aç", page, c),
        };
        // Whoever watches over it is not to be forgotten.
        let close = (!self.forge.watches(hub)).then(close);
        let bar = stripe(bar.push(page).push(again).push(close).spacing(9), 6.);
        let checks = request.checks.as_deref().filter(|_| hub.listed);
        let checks = checks.filter(|all| !all.is_empty());
        let checks = checks.map(|all| list(all, hub, c));
        let eye = alive.then(|| self.eye_card(hub, c)).flatten();
        Some(column![bar, checks, eye].into())
    }

    /// Everything that goes out stands here, so the card is the question as well.
    pub(in crate::git) fn request_card<'a>(&'a self, repo: &'a Repo, c: Ink) -> Option<El<'a>> {
        let hub = &repo.hub;
        if let Some(agreed) = &hub.merging {
            return self.merge_card(repo, agreed, c);
        }
        let (card, known) = (hub.card.as_ref()?, hub.known.as_ref()?);
        let free = hub.does().is_none();
        let goal = &known.goal;
        let name = match goal.fork {
            true => format!("{} (çatallandığı asıl depo)", goal.name),
            false => goal.name.clone(),
        };
        let commits = format!("{} ({} commit)", known.spot.branch, card.brought.total);
        let places = column![fact("Depo", name, c), fact("Dal", commits, c)].spacing(7);
        let mut title = field("Ne değişiyor?", &card.title).id(TITLE);
        let mut base = field("main", &card.base);
        if free {
            title = title.on_input(|s| Ask::Title(s).into());
            base = base.on_input(|s| Ask::Base(s).into())
        }
        let room = (self.height - 560.).clamp(70., 220.);
        let words = writing(&card.text, TEXT, c)
            .placeholder(crate::lang::say("Neden, nasıl? (isteğe bağlı)"))
            .on_action(|action| Ask::Text(action).into())
            .min_height(70.)
            .max_height(room);
        let name = text("Metin").size(12).font(weight(Weight::Medium));
        let words = column![name.color(c.muted), words, self.helper(card, hub, c)].spacing(6);
        let draft = switch("Taslak olarak aç", card.draft, Ask::Draft.into(), c);
        let unsent = known.spot.unsent.filter(|n| *n > 0).map(|n| {
            let words = format!("{n} commit henüz gönderilmedi, pull request’te görünmez.");
            note(words, c.gold)
        });
        let open = goal.open.then(|| {
            let words = "Bu depo herkese açık. Başlığı ve metni herkes okuyabilir.";
            note(words, c.muted)
        });
        let wrong = card.wrong.as_deref();
        let wrong = wrong.map(|words| notice("warn", c.red, words, c));
        let body = column![
            places,
            labelled("Başlık", title, None, c),
            words,
            labelled("Hedef dal", base, None, c),
            draft,
            unsent,
            open,
            wrong
        ];
        let ready = free && !card.title.trim().is_empty() && !card.base.trim().is_empty();
        let yes = match hub.does() {
            Some(Doing::Open) => "Açılıyor…",
            _ => "Pull request aç",
        };
        let leave = Msg::from(Ask::Answer(false));
        let yes = press(yes, Look::Primary, ready.then(|| Ask::Answer(true).into()));
        let dialog = Dialog {
            sign: glyph("merge", c.fg, 18.),
            title: "Pull request açılsın mı?".into(),
            body,
            bar: row![press("Vazgeç", Look::Outline, Some(leave.clone())), yes],
            width: WIDTH,
            leave,
        };
        Some(self.dialog(dialog, c))
    }
    /// Below the text: who could write it, or who does.
    fn helper<'a>(&'a self, card: &'a Card, hub: &Hub, c: Ink) -> Option<El<'a>> {
        let writer = self.writer();
        if hub.does() == Some(Doing::Write) {
            let who = writer.map_or("Asistan", short_name);
            let stop = press("Durdur", Look::Outline, Some(Ask::Stop.into()));
            let bar = row![said(format!("{who} yazıyor…"), c), stop];
            return Some(bar.spacing(8).align_y(Center).into());
        }
        let free = hub.does().is_none();
        let write = writer.map(|by| {
            let hint = format!(
                "Dalın farkları {} gönderilir.\nDalın adı ve commit başlıkları da gider.",
                to_name(by)
            );
            let msg = free.then(|| Ask::Write.into());
            let title = format!("{} yazsın", short_name(by));
            let write = press(title, Look::Outline, msg);
            let sign = mark(by.provider(), 15., c);
            tip(row![sign, write].spacing(7).align_y(Center), hint, Bottom)
        });
        let back = card.before.as_ref().map(|_| {
            let msg = free.then(|| Ask::Back.into());
            press("Önceki metne dön", Look::Plain, msg)
        });
        let any = write.is_some() || back.is_some();
        let remark = (!card.note.is_empty()).then(|| small(&card.note, c.muted));
        any.then(|| {
            let bar = row![write, back].spacing(6).align_y(Center);
            column![bar, remark].spacing(6).into()
        })
    }
}
fn said<'a>(words: impl Into<String>, c: Ink) -> El<'a> {
    fit(words.into()).size(13.).color(c.fg).width(Fill).into()
}
/// The worst of the checks in a word. A press lists them all.
fn summary<'a>(request: &Request, listed: bool, c: Ink) -> Option<El<'a>> {
    let Some(checks) = &request.checks else {
        return Some(small("Kontroller okunamadı", c.muted));
    };
    let count = |outcome| checks.iter().filter(|c| c.outcome == outcome).count();
    let all = [Outcome::Failed, Outcome::Running, Outcome::Passed];
    let (outcome, n) = all
        .into_iter()
        .map(|outcome| (outcome, count(outcome)))
        .find(|(_, n)| *n > 0)?;
    let (sign, word, tone) = shows(outcome, c);
    let hint = match listed {
        true => "Kontrolleri gizle",
        false => "Kontrolleri göster",
    };
    let words = format!("{n} kontrol {word}");
    Some(flag(sign, words, tone, hint.into(), Ask::Checks.into()))
}
fn list<'a>(all: &'a [Check], hub: &Hub, c: Ink) -> El<'a> {
    let mut rows = Column::new().spacing(2);
    for (i, check) in all.iter().enumerate() {
        let (sign, word, tone) = shows(check.outcome, c);
        let ask = (check.outcome == Outcome::Failed).then(|| {
            let (title, msg) = match hub.does() {
                Some(Doing::Report(n)) if n == i => ("Okunuyor…", None),
                Some(_) => ("Mesaja ekle", None),
                None => ("Mesaja ekle", Some(Ask::Report(i).into())),
            };
            let hint = "Günlüğünün sonunu GitHub’dan okur ve mesaj alanına ekler. Göndermeden önce bakarsın.";
            tip(press_small(title, Look::Outline, msg), hint, Bottom)
        });
        let page = (!check.page.is_empty()).then(|| {
            let msg = Msg::OpenLink(check.page.clone());
            tool("external", "Tarayıcıda aç", msg, c)
        });
        let bar = row![
            glyph(sign, tone, 15.),
            crate::fit::own(check.name.as_str())
                .size(13.)
                .color(c.fg)
                .width(Fill),
            small(word, tone),
            ask,
            page
        ];
        rows = rows.push(
            container(bar.spacing(9).align_y(Center))
                .height(34)
                .center_y(34),
        )
    }
    let rows = scroll(container(rows).padding(Padding::new(0.).left(14).right(12).bottom(6)));
    container(rows.height(Shrink)).max_height(LIST).into()
}
