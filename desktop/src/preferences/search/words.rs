//! What people type for a setting that calls itself otherwise, in Turkish and in English.
//! It is kept by words, so a new row that speaks of the same has them as well.
use crate::seek::plain;

/// A word in the name of a row that begins so has these beside it. All of it is plain:
/// small letters without the Turkish ones.
const LIKE: &[(&[&str], &str)] = &[
    (
        &["tema", "renk", "reng"],
        "koyu karanlik gece acik aydinlik gunduz theme dark light mode color colour",
    ),
    (&["vurgu"], "accent highlight"),
    (&["plan"], "zemin background foreground"),
    (&["yazi"], "font harf metin punto text typeface"),
    (
        &["boyut", "mesaj yazisi"],
        "buyut kucult buyuk kucuk zoom punto olcek size scale",
    ),
    (&["bildirim"], "uyari haber alert notification"),
    (&["ses"], "sessiz zil sound mute"),
    (&["kota"], "limit hak sinir yuzde kullanim quota usage"),
    (
        &["ucuz", "gun icin", "sohbet icin", "durdur"],
        "harcama sinir limit ucret para butce dolar fiyat maliyet cost budget spend",
    ),
    (&["tepsi"], "simge arka plan gizle kucult tray background"),
    (
        &["windows"],
        "baslangic acilis otomatik startup autostart boot login",
    ),
    (
        &["cagir", "kisayol"],
        "tus klavye global hotkey shortcut keyboard",
    ),
    (&["uyumasin", "uyku"], "guc ekran sleep awake power"),
    (
        &["bellek", "bellegi", "hatirla"],
        "hafiza not ram memory remember",
    ),
    (
        &["duzenleyici"],
        "vscode vs code cursor zed jetbrains ide editor",
    ),
    (
        &["terminal", "kabuk"],
        "powershell cmd bash zsh shell console",
    ),
    (&["dili"], "turkce ingilizce english turkish language"),
    (&["gecis"], "animasyon hareket efekt kayma animation motion"),
    (&["kaydirma"], "scroll scrollbar"),
    (&["saat"], "zaman tarih time clock timestamp"),
    (&["talimat"], "kural sistem prompt rule instruction"),
    (&["guncelleme"], "surum yeni yukselt update upgrade version"),
    (&["kopyasinda"], "worktree dal klasor git branch copy"),
    (
        &["donus"],
        "gecmis yedek geri al checkpoint history undo restore",
    ),
    (
        &["yogunlu", "araligi"],
        "bosluk sikisik ferah spacing density compact",
    ),
    (&["genislig"], "sutun dar genis width column"),
    (&["onbelleg"], "temizle yer cache clear"),
    (&["gunluk"], "hata log error"),
    (
        &["yetki", "izin"],
        "onay guven tam erisim permission bypass access",
    ),
    (&["ajan"], "paralel subagent agent parallel"),
    (
        &["ayrinti", "ozet"],
        "dusunme akil yurutme thinking reasoning summary detail",
    ),
    (
        &["esit", "ortadaki"],
        "ayni senkron pc bilgisayar sync same",
    ),
    (&["telegram"], "webhook kanal mesaj slack"),
    (
        &["surec", "bostaki"],
        "islemci cpu ram gorev kapat process task resource kill idle",
    ),
    (&["sade"], "basit minimal az dugme simple"),
    (
        &["uslup", "sicaklik", "cosku"],
        "ton kisilik karakter tone style personality",
    ),
    (&["arsiv", "sikistir"], "arsiv eski sohbet archive compress"),
];
/// Those of one row, by its name.
const OWN: &[(&str, &str)] = &[
    ("Enter", "gonder yeni satir ctrl shift send newline"),
    (
        "Yanıt sürerken yazdığın mesaj",
        "sira kuyruk araya gir ilet queue steer",
    ),
    (
        "Kaldığım yerden devam et",
        "acilis oturum sekme taslak geri yukle startup restore resume session draft",
    ),
    ("Kota yenileme", "sorgula denetle refresh"),
    ("Bağlam ve kota", "gosterge cubuk token context gauge"),
    (
        "Proje profili (huddlemux.toml)",
        "varsayilan dogrulama config profile",
    ),
    ("Bekleme sözcükleri", "spinner animasyon waiting"),
    ("Araç adımlarını göster", "komut islem arac tool step"),
    ("Huddlemux’un verileri", "klasor sil yedekle data folder"),
    (
        "Claude in Chrome",
        "tarayici eklenti site browser extension",
    ),
];

/// The other words for the row with this name.
pub fn of(title: &str) -> String {
    let own = plain(title);
    // "gun icin" stands anywhere at the beginning of a word.
    let begins = |stem: &&str| {
        let mut places = own.match_indices(*stem);
        places.any(|(at, _)| at == 0 || !own[..at].ends_with(char::is_alphanumeric))
    };
    let like = LIKE.iter().filter(|(stems, _)| stems.iter().any(&begins));
    let one = OWN.iter().filter(|(name, _)| *name == title);
    // Those that lead to the same words mean the same.
    let like = like.flat_map(|(stems, words)| stems.iter().chain([words]));
    let all = like.copied().chain(one.map(|(_, words)| *words));
    all.collect::<Vec<_>>().join(" ")
}
/// The rows that have words of their own, and all the words that are plain already.
#[cfg(test)]
pub(super) fn all() -> (Vec<&'static str>, Vec<&'static str>) {
    let stems = LIKE
        .iter()
        .flat_map(|(stems, words)| stems.iter().chain([words]));
    let words = OWN.iter().map(|(_, words)| words);
    let names = OWN.iter().map(|(name, _)| *name).collect();
    (names, stems.chain(words).copied().collect())
}
