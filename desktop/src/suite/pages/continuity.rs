//! The open chats and drafts of a project, kept there so that another device goes on.
use super::prelude::*;
use crate::suite::continuity::{Action, Choice, msg};
use crate::suite::guide;
use huddlemux_core::{remote::bridge::continuity, time};
use iced::widget::column;
use serde_json::Value;

/// So many chats fit into one record.
const MOST: usize = 24;

impl App {
    pub(in crate::suite) fn continuity_page(&self, c: Ink) -> Page<'_> {
        let s = &self.extra.suite.continuity;
        let mine = s.project == self.continuation_key();
        let page = |body| Page::new(body).refresh(msg(Action::Open), s.pending);
        if let Some(why) = self.continuity_problem() {
            let link = self.ssh_link().filter(|l| !l.pipe.closed());
            let old = link.is_some_and(|l| !l.knows(continuity::FEATURE));
            let look = Some(guide::Page::Health.message());
            let way = old.then(|| press("Sürümü denetle", Look::Outline, look));
            return page(column![nothing("computer", why, way, c)]);
        }
        let ready = !s.pending && mine;
        let mut body = column![];
        if !s.error.is_empty() {
            let again = press_small("Yeniden dene", Look::Outline, Some(msg(Action::Open)));
            body = body.push(trouble(s.error.clone(), Some(again), c))
        }
        body = body
            .push(self.continued(ready, c))
            .push(self.records(ready, c))
            .push(self.record_choices(ready, c));
        let fits = self.record_fits().is_none();
        let save = (ready && fits).then(|| msg(Action::Save));
        page(body).action(press("Şimdi kaydet", Look::Primary, save))
    }
    /// What became of each chat after a record was opened.
    fn continued(&self, ready: bool, c: Ink) -> Option<El<'_>> {
        let report = &self.extra.suite.continuity.report;
        let rows = report.iter().enumerate().map(|(i, one)| {
            let copy = (ready && !one.recovery.is_empty()).then(|| msg(Action::Recover(i)));
            let copy = copy.map(|copy| press_small("Taslağı kopyala", Look::Outline, Some(copy)));
            let (sign, tone) = match one.opened {
                true => ("check", c.success),
                false => ("info", c.gold),
            };
            let item = Item::own(one.name.clone()).sign(sign, tone);
            item.note(one.status, c).maybe(copy).view(c)
        });
        (!report.is_empty()).then(|| part("Açılan kayıt", None, rows, c))
    }
    fn records(&self, ready: bool, c: Ink) -> El<'_> {
        let s = &self.extra.suite.continuity;
        let all = s.versions["versions"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        if all.is_empty() {
            return match s.pending {
                true => waits("Kayıtlar okunuyor…", c),
                false => {
                    let words = "Henüz kayıt yok. Kaydettiğin sohbetler bu projeyi açan diğer cihazlarında da görünür.";
                    nothing("swap", words, None, c)
                }
            };
        }
        let rows = all.iter().filter_map(|one| self.record(one, ready, c));
        let bare = setting(
            "Taslakları da getir",
            "Kapalıyken yalnızca sohbetler açılır, yazıp göndermediğin mesajlar gelmez.",
            switch(!s.bare, msg(Action::Bare(!s.bare)), c),
            c,
        );
        part("Kayıtlar", None, rows.chain([bare]), c)
    }
    fn record<'a>(&'a self, one: &'a Value, ready: bool, c: Ink) -> Option<El<'a>> {
        let s = &self.extra.suite.continuity;
        let id = one["id"].as_str()?;
        let send = |a: Action| ready.then(|| msg(a));
        let sure = s.remove == id;
        let remove = match sure {
            true => "Eminim, sil",
            false => "Sil",
        };
        let look = if sure { Look::Danger } else { Look::Remove };
        let remove = press_small(remove, look, send(Action::Remove(id.to_owned())));
        if one["damaged"] == true {
            let item = Item::new("Bozuk kayıt").sign("warn", c.gold);
            return Some(
                item.note("Okunamıyor, silebilirsin.", c)
                    .act(remove)
                    .view(c),
            );
        }
        let device = one["device"].as_str().filter(|name| !name.is_empty());
        let at = one["at"].as_i64().unwrap_or(0);
        let when = format!("{} {}", time::calendar(at), time::clock(at));
        let note = format!("{when} · {}", held(one));
        let load = send(Action::Load(id.to_owned(), !s.bare));
        let item = Item::own(device.unwrap_or("—")).sign("computer", c.muted);
        let item = item.note(note, c).act(remove);
        Some(
            item.act(press_small("Devam et", Look::Outline, load))
                .view(c),
        )
    }
    /// Why the chosen chats cannot be kept.
    fn record_fits(&self) -> Option<&'static str> {
        let chosen = || {
            self.extra
                .suite
                .continuity
                .choices
                .iter()
                .filter(|t| t.selected)
        };
        let used = chosen().fold(1, |n: usize, t| n.saturating_add(t.size() + 1));
        match chosen().count() {
            0 => Some("Kaydetmek için en az bir sohbet seç."),
            n if n > MOST => Some("Bir kayda en çok 24 sohbet sığar."),
            _ if used > continuity::LIMIT => {
                Some("Kayıt fazla büyük. Görselleri veya bir sohbeti çıkar.")
            }
            _ => None,
        }
    }
    fn record_choices(&self, ready: bool, c: Ink) -> El<'_> {
        let s = &self.extra.suite.continuity;
        let send = |a: Action| ready.then(|| msg(a));
        let toggle = |on: bool, a: Action| match send(a) {
            Some(msg) => switch(on, msg, c),
            None => crate::kit::still(on, c),
        };
        let rows = s.choices.iter().enumerate().map(|(i, one)| {
            let item = Item::own(one.title.clone()).sign("chat", c.muted);
            item.note(contents(one), c)
                .end(toggle(one.selected, Action::Select(i)))
                .view(c)
        });
        let photos = s.choices.iter().any(|one| !one.images.is_empty());
        let photos = photos.then(|| {
            let words = "Taslaklara eklediğin görseller kayda girer.";
            let toggle = toggle(s.photos, Action::Photos);
            setting("Görselleri de kaydet", words, toggle, c)
        });
        let list = part("Kaydedilecek sohbetler", None, rows.chain(photos), c);
        let words = "Kayıt projenin olduğu bilgisayarda durur ve oraya erişebilen cihazlar onu okuyabilir. Hiçbir mesaj gönderilmez.";
        let wrong = self
            .record_fits()
            .map(|why| told("info", c.gold, why, None, c));
        column![list, wrong, hint(words, c)].spacing(10).into()
    }
}

/// What a record holds, without what it has none of.
fn held(one: &Value) -> String {
    let count = |key: &str, word: &str| {
        let n = one[key].as_u64().filter(|n| *n > 0)?;
        Some(format!("{n} {}", crate::lang::say(word)))
    };
    let parts = [
        count("tabs", "sohbet"),
        count("drafts", "taslak"),
        count("photos", "görsel"),
    ];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}
fn contents(one: &Choice) -> String {
    let edit = one
        .edit
        .then(|| crate::lang::say("Düzenlenen mesaj").into_owned());
    let photos = one.images.iter().filter(|image| image.2).count();
    let photos = (photos > 0).then(|| format!("{photos} {}", crate::lang::say("görsel")));
    let all = [edit, photos, Some(size(one.size() as u64))];
    all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}
