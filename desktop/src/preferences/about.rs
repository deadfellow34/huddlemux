//! This installation: its version and whether there is a newer one, where it
//! keeps its files and how it draws.
use crate::lang::text;
use crate::{
    app::{App, Msg, blocking},
    bleed::bleed,
    graphics,
    kit::{Look, fold, group, notice, press, setting, sheet, switch},
    platform::tilde,
    sidebar::act::Act,
    theme::{Ink, weight},
    view::{El, glyph, small},
};
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    font::Weight,
    widget::{Column, column, container, row},
};
use std::path::Path;
mod latest;
mod load;
mod release;
mod renew;
mod setup;
use latest::{PROJECT, Version};
pub(crate) use renew::tidy;

/// Width of the names of the facts.
const NAMES: f32 = 132.;

const MAKER: &str = "Geliştirici: Aytuğ Yayman · 2026";

/// What the page shows and has learned.
#[derive(Default)]
pub struct About {
    /// The facts for the report of a problem are in view.
    facts: bool,
    safety: bool,
    asking: bool,
    checked: Option<i64>,
    /// The newest version, or why it is not known.
    latest: Option<Result<Version, String>>,
    /// Latest background measurement of the on-disk history cache.
    cache_bytes: Option<u64>,
    measuring: bool,
    measured: u64,
    renewal: renew::Renewal,
}
#[derive(Clone, Debug)]
pub enum News {
    Facts,
    Safety,
    Ask,
    /// Silent startup check: does not show an error banner if offline.
    AskSilent,
    Told(Result<Version, String>),
    ToldSilent(Result<Version, String>),
    ClearCache,
    CacheCleared(u64),
    Measured(u64, u64),
    Renew(renew::Act),
}
impl From<News> for Msg {
    fn from(news: News) -> Self {
        Self::News(news)
    }
}
#[cfg(any(test, feature = "visual-test"))]
impl About {
    /// The answer when there is a newer one.
    pub(crate) fn sample() -> Msg {
        News::Told(Ok(Version::sample(1))).into()
    }
}

impl About {
    fn needs_measurement(&mut self, revision: u64) -> bool {
        if self.measuring || self.measured == revision {
            return false;
        }
        self.measuring = true;
        true
    }
}

#[test]
fn about_measures_once_per_revision_even_across_many_redraws() {
    let mut about = About::default();
    assert!(about.needs_measurement(1));
    for _ in 0..100 {
        assert!(!about.needs_measurement(1));
    }
    assert!(!about.needs_measurement(2));
    about.measuring = false;
    about.measured = 1;
    assert!(!about.needs_measurement(1));
    assert!(about.needs_measurement(2));
}
impl App {
    pub(crate) fn cache_size_follow(&mut self) -> Task<Msg> {
        if self.page != crate::app::Page::Settings
            || self.preferences != crate::app::SettingsTab::About
        {
            self.about.measured = 0;
            return Task::none();
        }
        let revision = crate::fast_cache::revision();
        if !self.about.needs_measurement(revision) {
            return Task::none();
        }
        blocking(crate::fast_cache::total_bytes, move |bytes| {
            News::Measured(revision, bytes).into()
        })
    }
    pub(crate) fn news(&mut self, news: News) -> Task<Msg> {
        match news {
            News::Facts => self.about.facts ^= true,
            News::Safety => self.about.safety ^= true,
            News::Ask if !self.about.asking => {
                self.about.asking = true;
                self.about.latest = None;
                return blocking(latest::ask, |told| News::Told(told).into());
            }
            News::AskSilent if !self.about.asking && self.about.latest.is_none() => {
                self.about.asking = true;
                return blocking(latest::ask, |told| News::ToldSilent(told).into());
            }
            News::Ask | News::AskSilent => {}
            News::Told(told) => {
                self.about.asking = false;
                self.about.checked = Some(time::now());
                self.about.latest = Some(told);
            }
            News::ToldSilent(told) => {
                self.about.asking = false;
                self.about.checked = Some(time::now());
                if let Ok(v) = told {
                    self.about.latest = Some(Ok(v));
                    if !v.newer() || !self.prefs.auto_update {
                        return Task::none();
                    }
                    let name = match self.about.renewal.here() {
                        true => "İndir ve kur",
                        false => "İndir",
                    };
                    let toast = crate::toast::Toast::new(format!("Huddlemux {v} hazır."));
                    return self.toast(toast.action(name, renew::Act::Load.into()));
                }
            }
            News::ClearCache => {
                return blocking(crate::fast_cache::clear_all, |left| {
                    News::CacheCleared(left).into()
                });
            }
            News::Renew(act) => return self.renew(act),
            News::Measured(revision, bytes) => {
                self.about.measuring = false;
                if revision == crate::fast_cache::revision() {
                    self.about.measured = revision;
                    self.about.cache_bytes = Some(bytes);
                }
            }
            News::CacheCleared(left) => {
                if left > 0 {
                    return self.toast(crate::toast::Toast::error("Önbellekte dosyalar kaldı."));
                }
                self.about.cache_bytes = Some(left);
                return self.toast(crate::toast::Toast::new("Hızlı önbellek temizlendi."));
            }
        }
        Task::none()
    }
    pub(super) fn about(&self, c: Ink) -> El<'_> {
        let open = |url: String| Some(Msg::OpenLink(url));
        let link = |title, page: &str| {
            let url = format!("{PROJECT}/{page}");
            press(title, Look::Outline, open(url))
        };
        let latest = self.about.latest.as_ref();
        let more = match latest {
            _ if self.about.asking => ", yenisi soruluyor…".to_owned(),
            Some(Ok(version)) if version.newer() => format!(", {version} hazır"),
            Some(Ok(_)) => ", güncel".to_owned(),
            _ => String::new(),
        };
        let version = format!("Sürüm {}{more}", env!("HUDDLEMUX_VERSION"));
        let (renewal, act) = self.renewal_view(c);
        let act = act.or_else(|| {
            let ask = (!self.about.asking).then(|| News::Ask.into());
            let ask = press("Güncellemeyi denetle", Look::Outline, ask);
            renewal.is_none().then_some(ask)
        });
        let name = text("Huddlemux Desktop")
            .size(17)
            .font(weight(Weight::Semibold));
        let words = column![name, small(version, c.muted), small(MAKER, c.muted)].spacing(2);
        let head = row![
            glyph("mark", c.copper, 34.),
            words.width(Fill),
            act,
            link("Sürümler", "releases"),
            link("Sorun bildir", "issues")
        ]
        .spacing(10)
        .align_y(Center);
        let trouble = latest.and_then(|told| told.as_ref().err());
        let trouble = trouble.map(|why| notice("warn", c.red, why.as_str(), c));
        let facts = self.graphics.facts();
        let words = facts.iter().map(|(name, value)| format!("{name}: {value}"));
        let words = words.collect::<Vec<_>>().join("\n");
        let table = facts
            .into_iter()
            .fold(Column::new(), |table, (name, value)| {
                let value = iced_selection::text(crate::lang::say(&value).into_owned())
                    .size(13)
                    .style(crate::kit::ink(c.fg))
                    .width(Fill);
                table
                    .push(row![container(small(name, c.muted)).width(NAMES), value].align_y(Center))
            });
        let copy = press("Tanıyı kopyala", Look::Plain, Some(Msg::CopyText(words)));
        let title = fold("Tanı bilgileri", self.about.facts, News::Facts.into(), c);
        let title = row![container(title).width(Fill), bleed(copy, 8.)].align_y(Center);
        let table = self
            .about
            .facts
            .then(|| sheet([table.spacing(7).into()], Padding::from(16), c));
        let folder = |title, hint: &str, path: Result<std::path::PathBuf, String>| {
            let path = path.ok()?;
            let dir = if path.extension().is_some() {
                path.parent().map(Path::to_owned)?
            } else {
                path.clone()
            };
            let open = press("Klasörü aç", Look::Outline, Some(Act::Folder(dir).into()));
            Some(setting(title, format!("{hint}\n{}", tilde(&path)), open, c))
        };
        let bytes = self.about.cache_bytes.unwrap_or(0);
        let size = self
            .about
            .cache_bytes
            .map(crate::fast_cache::format_bytes)
            .unwrap_or_else(|| "…".into());
        let clear = press(
            "Önbelleği temizle",
            Look::Outline,
            (bytes > 0).then(|| News::ClearCache.into()),
        );
        let backup = press(
            "Yedekle / Geri yükle",
            Look::Outline,
            Some(crate::suite::Act::Open(crate::suite::DialogKind::Backup).into()),
        );
        let cache_row = setting(
            "Hızlı sohbet önbelleği",
            format!(
                "SSH listesi ve son sayfalar bu cihazda saklanır. Sayfalar en fazla 50 sohbet ve 25 MiB tutar. Toplam {size}"
            ),
            clear,
            c,
        );
        // The backup stands with the data that it is one of.
        let data = huddlemux_core::system::own().ok().map(|path| {
            let open = Some(Act::Folder(path.clone()).into());
            let open = press("Klasörü aç", Look::Outline, open);
            let hint = "Sohbet kayıtları ve ayarlar bu bilgisayarda durur.";
            let hint = format!("{hint}\n{}", tilde(&path));
            let ways = row![backup, open].spacing(8);
            setting("Huddlemux’un verileri", hint, ways, c)
        });
        let files = [
            Some(cache_row),
            data,
            folder(
                "Günlük",
                "Görüntüyle ilgili bir sorunda bu dosyayı ekle.",
                graphics::log_file(),
            ),
        ];
        let auto_update = setting(
            "Açılışta güncellemeyi denetle",
            "Yeni sürüm çıkınca haber verir. Sen istemeden hiçbir şey indirilmez.",
            switch(
                self.prefs.auto_update,
                super::Set::AutoUpdate(!self.prefs.auto_update).into(),
                c,
            ),
            c,
        );
        let checked = self.about.checked.filter(|_| !self.about.asking).map(|at| {
            let at = format!("{} · {}", time::calendar(at), time::clock(at));
            let result = match latest {
                Some(Ok(v)) => format!("Son kararlı sürüm {v} · Denetim {at}"),
                _ => format!("Sürüm doğrulanamadı · Son deneme {at}"),
            };
            small(result, c.muted)
        });
        let safety = fold(
            "Kurulum ve önceki sürüme dönüş",
            self.about.safety,
            News::Safety.into(),
            c,
        );
        let guide = self.about.safety.then(|| small(
            "Windows’ta “İndir ve kur” kurulumu GitHub’dan alır, SHA-256 özetini iki yerden doğrular ve programı kapatıp yenisini açar. Diğer sistemlerde sürüm sayfası açılır, dosyayı yayımlanan özetle kendin karşılaştır. Geri dönmek için Sürümler’den önceki paketi seç. Yeni verilerin eski sürümle uyumunu kontrol et.",
            c.muted
        ));
        column![
            column![
                head,
                renewal,
                trouble,
                row![
                    press(
                        crate::suite::guide::TITLE,
                        Look::Outline,
                        Some(crate::suite::Act::Open(crate::suite::DialogKind::Guide).into())
                    ),
                    press(
                        "Yenilikler",
                        Look::Outline,
                        Some(crate::suite::guide::Page::News.message())
                    )
                ]
                .spacing(8)
                .wrap()
            ]
            .spacing(12),
            group(
                "Güncellemeler",
                [checked, Some(auto_update), Some(safety), guide],
                c
            ),
            column![title, table].spacing(8),
            group("Dosyalar", files, c)
        ]
        .spacing(22)
        .into()
    }
}
