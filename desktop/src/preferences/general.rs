//! What Ortak does besides the chats.
use super::Set;
use crate::{
    app::App,
    kit::{self, group, setting, switch},
    lang::Language,
    open::Open,
    theme::Ink,
    view::El,
};
use iced::widget::column;

impl App {
    pub(super) fn general_settings(&self, c: Ink) -> El<'_> {
        use crate::platform::QuotaMode;
        let quota_modes = [
            (QuotaMode::Manual, "Elle"),
            (QuotaMode::Usage, "Sayfada"),
            (QuotaMode::Background, "Arka planda"),
        ]
        .map(|(mode, label)| {
            (
                label,
                self.prefs.quota_mode == mode,
                Set::QuotaMode(mode).into(),
            )
        });
        let idle =
            [(1, "1 dk"), (5, "5 dk"), (10, "10 dk"), (0, "Kapalı")].map(|(minutes, label)| {
                (
                    label,
                    self.prefs.idle_minutes == minutes,
                    Set::IdleMinutes(minutes).into(),
                )
            });
        let count = self
            .tabs
            .iter()
            .filter(|t| t.releasable(std::time::Duration::ZERO))
            .count();
        let free = match count {
            0 => "Boşta ve güvenle kapatılabilecek yerel asistan yok.".to_owned(),
            1 => "Bir yerel asistan boşta. Sohbetin ve taslağın korunur.".to_owned(),
            _ => format!("{count} yerel asistan boşta. Sohbetler ve taslaklar korunur."),
        };
        let warn = self.prefs.quota_warn_at;
        let levels = [(0, "Kapalı"), (75, "%75"), (85, "%85"), (90, "%90")]
            .map(|(n, label)| (label, warn == n, Set::QuotaWarnAt(n).into()));
        let quota = setting(
            "Kota uyarı eşiği",
            "Kullanım bu yüzdeye ulaştığında yerel ve SSH sohbetlerinde uyarır.",
            crate::kit::segmented(levels, c),
            c,
        );
        let on = self.prefs.apart;
        let apart = setting(
            "Yeni sohbeti projenin kopyasında başlat",
            "Git projelerinde her yeni sohbet, ilk mesajında kendi klasörünü ve dalını alır. Mesaj kutusunun altından o sohbet için değiştirebilirsin.",
            switch(on, Set::Apart(!on).into(), c),
            c,
        );
        let webhook = setting(
            "Dış bildirimler (Telegram / Discord / Webhook)",
            "Yanıt bittiğinde, hata oluştuğunda veya izin beklendiğinde dış kanala haber verir.",
            kit::press(
                "Ayarla",
                kit::Look::Outline,
                Some(crate::suite::Act::Open(crate::suite::DialogKind::Webhook).into()),
            ),
            c,
        );
        let profile = setting(
            "Proje profili (huddlemux.toml)",
            "Bu proje için varsayılan asistan, çaba düzeyi ve doğrulama komutunu tek dosyada tutar.",
            kit::press(
                "Aç",
                kit::Look::Outline,
                Some(crate::suite::Act::Open(crate::suite::DialogKind::Profile).into()),
            ),
            c,
        );
        let rows = [Some(apart), Some(profile), Some(self.editor_setting(c))];
        let rows = rows.into_iter().chain(self.shell_settings(c));
        column![
            group(
                "Açılış",
                [Some(self.language_setting(c)), Some(self.keep_setting(c))],
                c
            ),
            self.tray_settings(c),
            group(
                "Bildirimler",
                [
                    Some(self.alert_settings(c)),
                    self.sound_setting(c),
                    self.content_setting(c),
                    Some(quota),
                    Some(webhook)
                ],
                c
            ),
            self.cap_settings(c),
            group("Bilgisayar", [
                Some(setting(
                    "Kota yenileme",
                    "“Sayfada” yalnızca Kullanım sayfasında, “Arka planda” açılışta da sorgular. Sohbetten gelen kota bilgisi her zaman gösterilir.",
                    kit::segmented(quota_modes, c),
                    c,
                )),
                Some(setting(
                    "Bellek tasarrufu",
                    "Sürdürülebilen yerel oturumları boşta kaldığında kapatır. Dinlemedeki Claude açık kalır. Sonraki mesaj birkaç saniye gecikebilir.",
                    kit::segmented(idle, c),
                    c,
                )),
                Some(setting(
                    "Yerel kaynak profili",
                    "Tasarruf 30 sn, Dengeli 2–5 dk, Performans 10–30 dk. Otomatik, RAM kullanımına göre ayarlar.",
                    iced::widget::container(crate::suite::resources::profiles(self.prefs.idle_minutes, c)).width(220),
                    c,
                )),
                Some(setting(
                    "Kaynaklar ve süreçler",
                    "Yerel bilgisayar ve bağlı SSH sunucuları",
                    kit::press("Süreçleri göster", kit::Look::Outline, Some(crate::suite::Act::Open(crate::suite::DialogKind::Resources).into())),
                    c,
                )),
                Some(setting(
                    "Boştaki asistanlar",
                    free,
                    kit::press("Şimdi kapat", kit::Look::Outline, (count > 0).then_some(crate::app::Msg::ReleaseIdle)),
                    c,
                )),
                crate::awake::offered().then(|| self.awake_setting(c)),
            ], c),
            group("Depolama ve geçmiş", [Some(setting("Zaman Makinesi", "Proje geçmişini aç, saklama süresini ve disk sınırını ayarla.", kit::press("Geçmişi yönet", kit::Look::Outline, Some(crate::suite::Act::Open(crate::suite::DialogKind::History).into())),c))], c),
            group("Proje", rows, c)
        ]
        .spacing(22)
        .into()
    }
    /// Every language stands there by its own name.
    fn language_setting(&self, c: Ink) -> El<'_> {
        let (all, now) = (Language::ALL.to_vec(), self.prefs.language);
        let picker = kit::pick(all, Some(now), |one| Set::Language(one).into(), c);
        let hint = "Pencere, bildirimler ve Huddlemux’un asistanlara yazdıkları bu dilde olur. Yanıtların dilini Kişiselleştirme’den seçersin.";
        setting("Uygulama dili", hint, picker, c)
    }
    fn editor_setting(&self, c: Ink) -> El<'_> {
        let title = "Düzenleyici";
        let list = &self.editors.list;
        if list.is_empty() {
            let hint = "Bu bilgisayarda desteklenen bir düzenleyici bulunamadı.";
            let again = kit::press("Yeniden ara", kit::Look::Outline, Some(Open::Look.into()));
            return setting(title, hint, again, c);
        }
        let names: Vec<_> = list.iter().map(|editor| editor.name).collect();
        let chosen = list.iter().find(|editor| editor.id == self.prefs.editor);
        let chosen = chosen.or(list.first()).map(|editor| editor.name);
        let choose = move |name| {
            let id = list.iter().find(|editor| editor.name == name);
            Set::Editor(id.map_or(String::new(), |editor| editor.id.into())).into()
        };
        let picker = kit::pick(names, chosen, choose, c);
        let hint = "Projeyi ve yanıtlardaki dosya adlarını bu açar.";
        setting(title, hint, picker, c)
    }
}
