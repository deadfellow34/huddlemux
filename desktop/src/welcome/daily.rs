//! Small habits, each in one row: a short version of what stands in several pages of the
//! settings.
use super::frame::rows;
use crate::{
    alert::Level,
    app::{App, Msg},
    kit::{pick, segmented, setting, switch},
    platform::Prefs,
    preferences::Set,
    shell::{HERE, Outside},
    suite::resources::profile_hint,
    theme::Ink,
    view::{El, small},
};
use iced::{Alignment::Center, widget::row};
use std::fmt;

/// After how long an assistant that rests is closed, by the number in the settings.
const RESTS: [(u8, &str); 8] = [
    (251, "Tasarruf"),
    (252, "Dengeli"),
    (253, "Performans"),
    (254, "Otomatik"),
    (1, "1 dk"),
    (5, "5 dk"),
    (10, "10 dk"),
    (0, "Hiçbir zaman"),
];
#[derive(Clone, PartialEq)]
struct Rest(u8, &'static str);
impl fmt::Display for Rest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.1)
    }
}

fn flip<'a>(on: bool, msg: impl Into<Msg>, c: Ink) -> El<'a> {
    switch(on, msg.into(), c)
}
fn notes(a: &App, c: Ink) -> El<'_> {
    let now = a.prefs.alerts;
    let each = Level::EACH.map(|(l, title)| (title, l == now, Set::Alerts(l).into()));
    let own = a.prefs.outside.chosen();
    let sound = Set::Outside(Outside {
        sound: !own.sound,
        ..own
    });
    // The sound of this computer is chosen with the window only on Windows.
    let sound = (HERE && now != Level::Off)
        .then(|| row![small("Sesli", c.muted), flip(own.sound, sound, c)].spacing(8));
    let both = row![sound.map(|s| s.align_y(Center)), segmented(each, c)];
    let both = both.spacing(16).align_y(Center);
    setting("Bildirimler", now.about(), both, c)
}
fn stays(p: &Prefs, c: Ink) -> Option<El<'_>> {
    let now = p.outside.chosen();
    let set = |stays| Set::Outside(Outside { stays, ..now }).into();
    let all = [
        ("Kapatır", !now.stays, set(false)),
        ("Tepside bekletir", now.stays, set(true)),
    ];
    let hint = match now.stays {
        true => "Çalışan sohbetler durmaz. Saatin yanındaki simgeden açarsın.",
        false => "Çalışan bir sohbet varsa önce sorulur.",
    };
    HERE.then(|| setting("Pencerenin X’i", hint, segmented(all, c), c))
}
pub(super) fn view(a: &App, c: Ink) -> El<'_> {
    let p = &a.prefs;
    let warn = [(0, "Kapalı"), (75, "%75"), (85, "%85"), (90, "%90")]
        .map(|(n, title)| (title, p.quota_warn_at == n, Set::QuotaWarnAt(n).into()));
    let enter = [("Gönderir", true), ("Yeni satır açar", false)]
        .map(|(title, on)| (title, p.enter == on, Set::Enter(on).into()));
    let rest = RESTS.map(|(n, name)| Rest(n, name));
    let now = rest.iter().find(|one| one.0 == p.idle_minutes).cloned();
    let rest = pick(rest.to_vec(), now, |one| Set::IdleMinutes(one.0).into(), c);
    let save = p.auto_checkpoint;
    let mark = crate::suite::Act::CpAuto(!save);
    let all = [
        Some(notes(a, c)),
        Some(setting(
            "Kota azalınca uyar",
            "Kullanım bu yüzdeye ulaşınca.",
            segmented(warn, c),
            c,
        )),
        Some(setting(
            "Boştaki asistanları kapat",
            profile_hint(p.idle_minutes),
            rest,
            c,
        )),
        Some(setting(
            "Her mesajdan önce dosyaların kopyasını al",
            "Beğenmediğin değişikliği geri sararsın. Git geçmişine dokunmaz.",
            flip(save, mark, c),
            c,
        )),
        Some(setting(
            "Kaldığım yerden devam et",
            "Açık sohbetler ve taslaklar sonraki açılışta geri gelir.",
            flip(p.resume, Set::Resume(!p.resume), c),
            c,
        )),
        Some(setting("Enter tuşu", "", segmented(enter, c), c)),
        stays(p, c),
        Some(setting(
            "Güncellemeleri kendiliğinden denetle",
            "Yeni sürüm çıkınca haber verir, kendiliğinden kurmaz.",
            flip(p.auto_update, Set::AutoUpdate(!p.auto_update), c),
            c,
        )),
    ];
    rows(all, c)
}
pub(super) fn said(a: &App) -> String {
    let p = &a.prefs;
    let say = |words: &str| crate::lang::say(words).into_owned();
    let level = Level::EACH.iter().find(|(l, _)| *l == p.alerts);
    let notes = format!(
        "{}: {}",
        say("Bildirimler"),
        say(level.map_or("", |(_, title)| title))
    );
    let warn = match p.quota_warn_at {
        0 => say("Kapalı"),
        n => format!("%{n}"),
    };
    let warn = format!("{}: {warn}", say("Kota uyarısı"));
    let rest = RESTS.iter().find(|(n, _)| *n == p.idle_minutes);
    let rest = rest.map(|(_, name)| format!("{}: {}", say("Boştakiler"), say(name)));
    let all = [Some(notes), Some(warn), rest];
    all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}
