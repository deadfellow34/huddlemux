//! The page about old chats, and the question before a choice that costs some.
use super::{Act, HERE, Known, Place, Sure, days, limit, typed_days, typed_limit};
use crate::{
    app::{App, Msg},
    dialog::Dialog,
    extra,
    kit::{Look, field, notice, pick, press, setting, still, switch},
    theme::Ink,
    view::{El, glyph, small},
};
use huddlemux_core::{
    storage::{Change, GB, State, amount, settings},
    time,
};
use iced::{
    Alignment::Center,
    widget::{Column, column, row},
};
use std::fmt;

const DAYS: [u32; 5] = [30, 60, 90, 180, 365];
const SIZES: [u64; 4] = [5, 10, 20, 50];

/// An entry of a menu: what it changes, or None for a number of one's own.
#[derive(Clone, PartialEq)]
struct Entry(String, Option<Change>);
impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
const OTHER: &str = "Başka…";

/// The choices for the days, and the one that counts now.
fn day_entries(state: &State) -> (Vec<Entry>, Entry) {
    let own = Entry("Claude’un kendi ayarı".into(), Some(days(None)));
    let never = Entry("Hiç silme".into(), Some(days(Some(settings::NEVER))));
    let some = |n: u32| Entry(format!("{n} gün"), Some(days(Some(n))));
    let now = match state.wish.filter(|n| *n > 0).or(state.ends()) {
        _ if state.wish == Some(0) => own.clone(),
        _ if state.source == settings::Source::Usual && state.wish.is_none() => own.clone(),
        None => never.clone(),
        Some(n) => some(n),
    };
    let mut all = vec![own, never];
    all.extend(DAYS.map(some));
    if !all.contains(&now) {
        all.push(now.clone())
    }
    all.push(Entry(OTHER.into(), None));
    (all, now)
}
fn size_entries(state: &State) -> (Vec<Entry>, Entry) {
    let none = Entry("Kapalı".into(), Some(limit(0)));
    let some = |gb: u64| Entry(format!("{gb} GB"), Some(limit(gb * GB)));
    let now = match state.limit {
        0 => none.clone(),
        n => some(n.div_ceil(GB)),
    };
    let mut all = vec![none];
    all.extend(SIZES.map(some));
    if !all.contains(&now) {
        all.push(now.clone())
    }
    all.push(Entry(OTHER.into(), None));
    (all, now)
}

impl App {
    pub(crate) fn storage_page(&self, c: Ink) -> El<'_> {
        let words = "Claude Code uzun süre dokunulmayan sohbetleri kendiliğinden siler. Burada bunu kapatabilir, süreyi değiştirebilir veya sohbetleri sıkıştırıp saklayabilirsin. Her bilgisayarın ayarı kendinde durur.";
        let places = self.storage_places();
        let alone = places.len() == 1 && !self.ssh.profiles.is_empty();
        let more = alone.then(|| {
            small(
                "Bağlandığın diğer bilgisayarların ayarı da burada görünür.",
                c.muted,
            )
        });
        let all = places.into_iter().map(|place| self.storage_place(place, c));
        column![
            small(words, c.muted),
            Column::with_children(all).spacing(22),
            more
        ]
        .spacing(18)
        .into()
    }
    /// The computers of the page, this one first.
    pub(crate) fn storage_names(&self) -> Vec<(String, String)> {
        let all = self.storage_places().into_iter();
        all.map(|place| (place.id, place.name)).collect()
    }
    /// One of them by its place in that list.
    pub(crate) fn storage_one(&self, at: usize, c: Ink) -> Option<El<'_>> {
        let place = self.storage_places().into_iter().nth(at)?;
        Some(self.storage_place(place, c))
    }
    /// What counts on this computer, in a few words.
    pub(crate) fn storage_said(&self) -> String {
        let known = self.extra.storage.0.get(HERE);
        let Some(state) = known.and_then(|known| known.state.as_ref()) else {
            return "Claude’un kendi ayarı".into();
        };
        let say = |words: &str| crate::lang::say(words).into_owned();
        let size = (state.limit > 0).then(|| size_entries(state).1.0);
        let packs = state.archive.then(|| say("silmeden önce arşivle"));
        let all = [Some(say(&day_entries(state).1.0)), size, packs];
        all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
    fn storage_place(&self, place: Place, c: Ink) -> El<'_> {
        let title = place.name;
        if let Some(why) = place.behind {
            return group_of(title, vec![notice("warn", c.gold, why, c)], c);
        }
        let known = self.extra.storage.0.get(&place.id);
        let failure = known.filter(|known| !known.failure.is_empty());
        let failure = failure.map(|known| notice("warn", c.red, known.failure.as_str(), c));
        let Some((known, state)) = known.and_then(|k| Some((k, k.state.as_ref()?))) else {
            let words = "Sohbetler sayılıyor…";
            return group_of(title, vec![failure.unwrap_or(small(words, c.muted))], c);
        };
        let mut rows = vec![self.storage_now(state, c)];
        rows.extend(failure);
        rows.push(delete_row(&place.id, known, state, c));
        rows.push(size_row(&place.id, known, state, c));
        let on = Change {
            archive: Some(!state.archive),
            ..Change::default()
        };
        rows.push(setting(
            "Silmeden önce sıkıştırıp sakla",
            "Sohbet sıkıştırılıp saklanır. Listede ve aramada kalır, okunur. Yeniden mesaj yazınca yerine döner.",
            switch(state.archive, Act::Pick(place.id, on).into(), c),
            c,
        ));
        rows.extend(archive_row(state, c));
        group_of(title, rows, c)
    }
    /// What there is, what goes soon, and what is being done.
    fn storage_now(&self, state: &State, c: Ink) -> El<'_> {
        let words = match state.folder {
            Some((bytes, chats)) => format!("{} · {chats} sohbet", amount(bytes)),
            None => "Sohbetler sayılıyor…".into(),
        };
        let words = crate::lang::text(words).size(18).color(c.fg);
        let soon = (state.soon > 0).then(|| match state.archive {
            true => small(
                format!("{} sohbet bu hafta sıkıştırılacak.", state.soon),
                c.muted,
            ),
            false => small(format!("{} sohbet bu hafta silinecek.", state.soon), c.gold),
        });
        let broken = state.broken.then(|| {
            let words = "Claude’un ayar dosyası bozuk. Claude bu durumda sohbet silmiyor. Dosyayı düzeltmeden süre değiştirilemez.";
            small(words, c.gold)
        });
        let busy = state.busy.map(|busy| match busy.all {
            0 => small("Eski sohbetler düzenleniyor…", c.muted),
            all => small(
                format!("Eski sohbetler düzenleniyor: {} / {all}", busy.done),
                c.muted,
            ),
        });
        let last = state.last.as_ref().filter(|_| state.busy.is_none());
        let done = last.filter(|d| d.packed + d.deleted > 0).map(|d| {
            let ago = time::ago(time::now() - d.at);
            let room = amount(d.freed);
            let words = match (d.packed, d.deleted) {
                (n, 0) => format!("Son düzenleme {ago}: {n} sohbet sıkıştırıldı."),
                (0, n) => format!("Son düzenleme {ago}: {n} sohbet silindi, {room} yer açıldı."),
                (_, n) => {
                    format!("Son düzenleme {ago}: {n} sohbet sıkıştırıldı, {room} yer açıldı.")
                }
            };
            small(words, c.muted)
        });
        let left = last.filter(|d| d.failed > 0).map(|d| {
            let words = format!("{} sohbet sıkıştırılamadı ve yerinde bırakıldı.", d.failed);
            small(words, c.gold)
        });
        let over = last.filter(|d| d.over && state.limit > 0).map(|_| {
            let words = "Klasör hâlâ sınırın üstünde: kalanlar açık, çalışan, sabitlenmiş veya son 7 günde kullanılmış sohbetler.";
            small(words, c.muted)
        });
        let failure = (!state.failure.is_empty()).then(|| small(state.failure.clone(), c.red));
        column![words, soon, broken, busy, done, left, over, failure]
            .spacing(4)
            .into()
    }
    pub(crate) fn storage_card<'a>(&'a self, sure: &'a Sure, c: Ink) -> El<'a> {
        let (n, size) = (sure.plan.chats, amount(sure.plan.bytes));
        let days = sure.change.days.is_some();
        let what = match (days, sure.archive) {
            (_, true) => format!(
                "En eski {n} sohbet ({size}) sıkıştırılacak. Listede ve aramada kalırlar, mesaj yazınca yerlerine dönerler."
            ),
            (true, false) => format!(
                "Claude bir sonraki açılışında en eski {n} sohbeti ({size}) silecek. Silinen sohbet geri gelmez."
            ),
            (false, false) => {
                format!("En eski {n} sohbet ({size}) şimdi silinecek. Silinen sohbet geri gelmez.")
            }
        };
        let stays = "Açık, çalışan, sabitlenmiş ve son 7 günde kullanılmış sohbetlere dokunulmaz.";
        let over = (sure.plan.over > 0).then(|| {
            let words = format!(
                "Bunlar yüzünden klasör sınırın {} üstünde kalacak.",
                amount(sure.plan.over)
            );
            small(words, c.gold)
        });
        let leave: Msg = extra::Act::Leave.into();
        let yes = |archive| Some(Act::Sure(archive).into());
        let bar = match sure.archive {
            true => row![
                press("Vazgeç", Look::Outline, Some(leave.clone())),
                press("Sıkıştır", Look::Primary, yes(false))
            ],
            false => row![
                press("Vazgeç", Look::Outline, Some(leave.clone())),
                press("Sil", Look::Danger, yes(false)),
                press("Sıkıştır", Look::Primary, yes(true))
            ],
        };
        let title = match sure.place.as_str() {
            HERE => "Eski sohbetler".to_owned(),
            _ => format!("Eski sohbetler · {}", sure.name),
        };
        let what = crate::lang::text(what).size(14).color(c.fg);
        self.dialog(
            Dialog {
                sign: glyph("clock", c.fg, 18.),
                title,
                body: column![what, (!days).then(|| small(stays, c.muted)), over].spacing(10),
                bar,
                width: 500.,
                leave,
            },
            c,
        )
    }
}
fn group_of<'a>(title: String, rows: Vec<El<'a>>, c: Ink) -> El<'a> {
    let card = crate::kit::sheet(rows, iced::Padding::from([12, 14]), c);
    column![crate::kit::heading(title, c), card]
        .spacing(8)
        .into()
}
/// A field for a number that is not in the list, with its unit.
fn other<'a>(
    value: &str,
    unit: &'static str,
    typed: impl Fn(Option<String>) -> Msg + 'a,
    done: Option<Msg>,
    c: Ink,
) -> El<'a> {
    let leave = typed(None);
    // Enter stays in the field also while there is nothing to apply.
    let enter = done.clone().unwrap_or(typed(Some(value.into())));
    let line = field("", value)
        .width(74)
        .on_input(move |text| typed(Some(text)))
        .on_submit(enter);
    row![
        line,
        small(unit, c.muted),
        press("Uygula", Look::Primary, done),
        press("Vazgeç", Look::Plain, Some(leave))
    ]
    .spacing(8)
    .align_y(Center)
    .into()
}
fn delete_row<'a>(place: &str, known: &Known, state: &State, c: Ink) -> El<'a> {
    if state.source == settings::Source::Managed {
        let hint = match state.ends() {
            Some(days) => format!(
                "Süreyi kuruluşun yönetim ayarı belirliyor: {days} gün. Buradan değiştirilemez."
            ),
            None => "Süreyi kuruluşun yönetim ayarı belirliyor, buradan değiştirilemez.".into(),
        };
        return setting("Süre sınırı", hint, still(true, c), c);
    }
    let hint = match (state.wish.is_some(), state.ends()) {
        (true, _) => "Önce eski sohbetler sıkıştırılıyor, süre ondan sonra değişecek.".to_owned(),
        (_, Some(days)) => {
            format!("{days} gün dokunulmayan sohbetler silinir. Claude bunu her açılışında yapar.")
        }
        (_, None) => "Hiçbir sohbet süre yüzünden silinmez.".into(),
    };
    let own = place.to_owned();
    let control = match &known.days {
        Some(text) => {
            let done = typed_days(text).map(|change| Act::Pick(own.clone(), change).into());
            other(
                text,
                "gün",
                move |t| Act::Days(own.clone(), t).into(),
                done,
                c,
            )
        }
        None => {
            let (all, now) = day_entries(state);
            let picked = move |e: Entry| match e.1 {
                Some(change) => Act::Pick(own.clone(), change).into(),
                None => Act::Days(own.clone(), Some(String::new())).into(),
            };
            pick(all, Some(now), picked, c)
        }
    };
    setting("Süre sınırı", hint, control, c)
}
fn size_row<'a>(place: &str, known: &Known, state: &State, c: Ink) -> El<'a> {
    let hint = match state.archive {
        true => {
            "Klasör bundan büyükse en eski sohbetler sıkıştırılır. Açık, çalışan, sabitlenmiş ve son 7 günde kullanılmış sohbetlere dokunulmaz."
        }
        false => {
            "Klasör bundan büyükse en eski sohbetler silinir. Açık, çalışan, sabitlenmiş ve son 7 günde kullanılmış sohbetlere dokunulmaz."
        }
    };
    let own = place.to_owned();
    let control = match &known.limit {
        Some(text) => {
            let done = typed_limit(text).map(|change| Act::Pick(own.clone(), change).into());
            other(
                text,
                "GB",
                move |t| Act::Limit(own.clone(), t).into(),
                done,
                c,
            )
        }
        None => {
            let (all, now) = size_entries(state);
            let picked = move |e: Entry| match e.1 {
                Some(change) => Act::Pick(own.clone(), change).into(),
                None => Act::Limit(own.clone(), Some(String::new())).into(),
            };
            pick(all, Some(now), picked, c)
        }
    };
    setting("Boyut sınırı", hint, control, c)
}
fn archive_row<'a>(state: &State, c: Ink) -> Option<El<'a>> {
    let all = state.packed + state.early;
    let (room, raw) = (amount(state.room), amount(state.raw));
    let words = match (state.packed, state.early) {
        (0, 0) => return None,
        (_, 0) => format!(
            "Sıkıştırılmış {all} sohbet var. {room} yer tutuyor, açık hali {raw}. Boyut sınırına dahil değil."
        ),
        (0, n) => format!(
            "Süresi dolmak üzere olan {n} sohbetin sıkıştırılmış kopyası hazır. {room} yer tutuyor, açık hali {raw}. Boyut sınırına dahil değil."
        ),
        (_, n) => format!(
            "Sıkıştırılmış {all} sohbet var, {n} tanesi henüz yerinde de duruyor. {room} yer tutuyor, açık hali {raw}. Boyut sınırına dahil değil."
        ),
    };
    Some(small(words, c.muted))
}
