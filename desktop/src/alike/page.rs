//! The page "Eşitleme".
use super::{Act, Kept, Link, Why, list::title, state::Items};
use crate::{
    app::{App, Msg},
    kit::{Look, group, notice, pick, press, press_as, setting, still, switch},
    ssh::Access,
    theme::Ink,
    view::{El, glyph, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{column, row},
};
use std::fmt;

const ABOUT: &str = "Huddlemux’u kullandığın bilgisayarlarda ayarların aynı kalır. Bunun için hepsinin SSH ile bağlandığı bir bilgisayarda küçük bir dosya tutulur. Hesap veya bulut gerekmez.";
const GO: [(&str, &str, &str); 3] = [
    (
        "sun",
        "Görünüm ve okuma",
        "Tema, renkler, yazı tipleri, sohbet görünümü ve uygulama dili.",
    ),
    (
        "chat",
        "Kullanım",
        "Varsayılan asistan ve model, kısayollar, bildirimler, kota ve harcama ayarları.",
    ),
    (
        "person",
        "Sana ait olanlar",
        "Kişiselleştirme, kayıtlı istemler, ortadaki bilgisayarda duran sohbetlerin adları ve sabitlemeleri.",
    ),
];
const STAY: [(&str, &str, &str); 3] = [
    (
        "key",
        "Gizli olanlar",
        "Anahtarlar, şifreler, giriş bilgileri ve SSH kayıtları.",
    ),
    (
        "shield",
        "İzinler ve silme",
        "Tam erişim tercihi, Chrome izni ve eski sohbetleri silme ayarları.",
    ),
    (
        "computer",
        "Bu bilgisayara özel olanlar",
        "Pencere düzeni, arayüz ve mesaj boyutu, klasörler, editör, uyku ve bellek ayarları.",
    ),
];
/// So many names stand in one line, the rest is a number.
const NAMES: usize = 5;

#[derive(Clone, PartialEq)]
struct Place {
    id: String,
    name: String,
}
impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}
/// "Tema ve renkler, Kısayollar ve 3 ayar daha"
fn few(names: &[String]) -> String {
    let said = |name: &String| crate::lang::say(name).into_owned();
    let first: Vec<_> = names.iter().take(NAMES).map(said).collect();
    match names.len().saturating_sub(NAMES) {
        0 => first.join(", "),
        more => format!("{} ve {more} ayar daha", first.join(", ")),
    }
}
fn names(items: &Items) -> Vec<String> {
    let all = items.iter();
    let mut all: Vec<_> = all.filter_map(|(key, v)| title(key, Some(v))).collect();
    all.dedup();
    all
}

impl App {
    pub(crate) fn alike_page(&self, c: Ink) -> El<'_> {
        let own = &self.extra.alike;
        let on = own.on();
        let asks = own.asks.as_ref().filter(|_| on);
        column![
            small(ABOUT, c.muted),
            group("Eşitleme", self.alike_rows(on, c), c),
            asks.map(|names| question(names, c)),
            self.alike_left(c),
            own.kept.as_ref().map(|kept| before(kept, c)),
            lines("Eşitlenenler", &GO, c),
            lines("Her bilgisayarda ayrı kalanlar", &STAY, c),
        ]
        .spacing(22)
        .into()
    }
    fn alike_rows(&self, on: bool, c: Ink) -> Vec<Option<El<'_>>> {
        let saved = !self.ssh.profiles.is_empty();
        let control = match saved || on {
            true => switch(on, Act::Turn(!on).into(), c),
            false => still(false, c),
        };
        let hint = "Kapatınca buradaki ayarlar olduğu gibi kalır.";
        let first = setting("Ayarları eşit tut", hint, control, c);
        if !saved {
            let add = Some(crate::ssh::page(Access::Ssh));
            let hint = "Önce bütün bilgisayarlarının SSH ile ulaştığı bir bilgisayar ekle.";
            let add = press("Bilgisayar ekle", Look::Outline, add);
            return vec![Some(first), Some(setting(MIDDLE, hint, add, c))];
        }
        let place = |p: &crate::ssh::Profile| Place {
            id: p.id(),
            name: p.name.clone(),
        };
        let all: Vec<_> = self.ssh.profiles.iter().map(place).collect();
        let chosen = match self.alike_place() {
            "" => self.alike_first(),
            id => Some(id.to_owned()),
        };
        let now = all.iter().find(|p| Some(&p.id) == chosen.as_ref()).cloned();
        let gone = on && now.is_none();
        let hint = match gone {
            true => "Seçtiğin bilgisayarın kaydı silinmiş. Başka birini seç.",
            false => "Dosya burada durur. Diğer bilgisayarlarında da aynısını seç.",
        };
        let place = pick(all, now, |p: Place| Act::Place(p.id).into(), c);
        let place = setting(MIDDLE, hint, place, c);
        vec![
            Some(first),
            Some(place),
            (on && !gone).then(|| self.alike_now_row(c)),
        ]
    }
    /// How it went, and what to do if it does not go.
    fn alike_now_row(&self, c: Ink) -> El<'_> {
        let own = &self.extra.alike;
        let last = own.state.as_ref().map_or(0, |state| state.last);
        let last = match last {
            0 => "Henüz eşitlenmedi.".to_owned(),
            at => format!("Son eşitleme {}.", time::ago(time::now() - at)),
        };
        let link = self.alike_link();
        let (words, trouble) = match &link {
            Link::None => (
                format!("{last} Şu an bağlı değil, bağlanınca kendiliğinden eşitlenir."),
                None,
            ),
            Link::Old(why) => (last, Some(why.clone())),
            Link::Ready(_) if own.asks.is_some() => ("Seçimini bekliyor.".into(), None),
            Link::Ready(_) => (last, Some(own.failure.clone())),
        };
        let trouble = trouble.filter(|why| !why.is_empty());
        let ready = matches!(link, Link::Ready(_)) && !own.runs;
        let name = if own.runs {
            "Eşitleniyor…"
        } else {
            "Şimdi eşitle"
        };
        let now = ready.then(|| Act::Now.into());
        let button = press_as(name.into(), "Eşitleniyor…", Look::Outline, now);
        let came = (!own.came.is_empty())
            .then(|| small(format!("Son gelenler: {}", few(&own.came)), c.muted));
        column![
            setting("Durum", words, button, c),
            came,
            trouble.map(|why| notice("warn", c.gold, why, c))
        ]
        .spacing(8)
        .into()
    }
    /// What would go along, but looks as if nobody else may have it.
    fn alike_left(&self, c: Ink) -> Option<El<'_>> {
        let all = |why: Why| {
            let left = self.extra.alike.left.iter().filter(|(_, own)| **own == why);
            let mut names: Vec<_> = left.filter_map(|(key, _)| self.alike_name(key)).collect();
            names.dedup();
            names
        };
        let told = [
            (
                Why::Secret,
                "Şifre veya anahtar içeriyor gibi göründüğü için gönderilmedi",
            ),
            (Why::Large, "Çok uzun olduğu için gönderilmedi"),
            (Why::Full, "Kayıtlı istemlerde yer kalmadığı için alınmadı"),
        ];
        let told = told.map(|(why, words)| (all(why), words));
        let some = told.iter().filter(|(names, _)| !names.is_empty());
        let some: Vec<_> = some
            .map(|(names, words)| format!("{words}: {}", few(names)))
            .collect();
        (!some.is_empty() && self.extra.alike.on())
            .then(|| notice("warn", c.gold, some.join("\n"), c))
    }
    fn alike_name(&self, key: &str) -> Option<String> {
        let name = key.strip_prefix("prompt/");
        match name.and_then(|name| self.prompt(name)) {
            Some(prompt) => Some(format!("/{}", prompt.name)),
            None => title(key, None),
        }
    }
}
const MIDDLE: &str = "Ortadaki bilgisayar";

/// Whose settings count, before anything changes on either side.
fn question<'a>(names: &[String], c: Ink) -> El<'a> {
    let words = format!("İki tarafta farklı olanlar: {}.", few(names));
    let hint =
        "Yalnızca bunlar değişir. Değişenlerin bir kopyası burada saklanır, geri alabilirsin.";
    let say = |here| -> Option<Msg> { Some(Act::Side(here).into()) };
    let bar = row![
        press("Bu bilgisayarın ayarları", Look::Outline, say(true)),
        press("Öbür bilgisayarın ayarları", Look::Outline, say(false)),
    ];
    let words = crate::lang::text(words).size(14).color(c.fg);
    let body = column![words, small(hint, c.muted), bar.spacing(8).wrap()];
    group(
        "Hangi ayarlar geçerli olsun?",
        [Some(body.spacing(10).into())],
        c,
    )
}
fn before<'a>(kept: &Kept, c: Ink) -> El<'a> {
    let ago = time::ago(time::now() - kept.at);
    let hint = format!("{ago} değişti: {}", few(&names(&kept.items)));
    let back = press("Geri getir", Look::Outline, Some(Act::Back.into()));
    let row = setting("Eşitlemeden önceki ayarlar", hint, back, c);
    group("Geri alma", [Some(row)], c)
}
fn lines<'a>(title: &'a str, all: &[(&'static str, &'static str, &'static str)], c: Ink) -> El<'a> {
    let one = |(sign, name, words): &(&'static str, &'static str, &'static str)| {
        let name = crate::lang::text(*name).size(14).color(c.fg);
        let words = column![name, small(*words, c.muted)].spacing(3).width(Fill);
        let sign = glyph(sign, c.muted, 16.);
        Some(row![sign, words].spacing(12).align_y(Center).into())
    };
    group(title, all.iter().map(one).collect::<Vec<_>>(), c)
}
