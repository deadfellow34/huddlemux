//! Every sentence of the window, and when it is said. Nothing in here draws.
use crate::install::{Deed, EnvInfo, Failure, Found, Left, Mode, Piece, TARGET};

/// One line below the title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// Something is wrong.
    pub bad: bool,
}

fn say(text: impl Into<String>) -> Line {
    Line {
        text: text.into(),
        bad: false,
    }
}
fn warn(text: impl Into<String>) -> Line {
    Line {
        text: text.into(),
        bad: true,
    }
}

/// On the button that begins it.
pub fn button(deed: Deed) -> &'static str {
    match deed {
        Deed::Install => "Kur",
        Deed::Update => "Güncelle",
        Deed::Again => "Yeniden kur",
        Deed::Repair => "Onar",
        Deed::Downgrade => "Eski sürüme dön",
        Deed::Remove => "Kaldır",
    }
}
/// The title while it runs.
pub fn doing(deed: Deed) -> &'static str {
    match deed {
        Deed::Install => "Kuruluyor",
        Deed::Update => "Güncelleniyor",
        Deed::Again => "Yeniden kuruluyor",
        Deed::Repair => "Onarılıyor",
        Deed::Downgrade => "Eski sürüme dönülüyor",
        Deed::Remove => "Kaldırılıyor",
    }
}
/// The title when it did not work.
pub fn failed(deed: Deed) -> &'static str {
    match deed {
        Deed::Install => "Kurulamadı",
        Deed::Update => "Güncellenemedi",
        Deed::Again => "Yeniden kurulamadı",
        Deed::Repair => "Onarılamadı",
        Deed::Downgrade => "Eski sürüme dönülemedi",
        Deed::Remove => "Kaldırılamadı",
    }
}
pub fn choice(mode: Mode) -> &'static str {
    match mode {
        Mode::Both => "Masaüstü ve terminal",
        Mode::Gui => "Yalnız masaüstü",
        Mode::Cli => "Yalnız terminal",
        Mode::Repair => "Onar",
        Mode::Remove => "Kaldır",
    }
}

/// What the button is going to do, in one sentence.
fn plan(env: &EnvInfo, mode: Mode) -> String {
    let found = env.found(mode);
    match env.action(mode) {
        Deed::Remove if found == Found::Nothing && !env.has_legacy => {
            "Kurulu bir Huddlemux yok. Kalan kısayollar ve kayıtlar silinecek.".into()
        }
        Deed::Remove => "Huddlemux kaldırılacak. Sohbetlerin ve ayarların kalır.".into(),
        Deed::Repair => "Kurulu dosyalar ve kısayollar yenilenecek.".into(),
        Deed::Again => format!("{TARGET} zaten kurulu. İstersen yeniden kurabilirsin."),
        Deed::Downgrade => {
            let newer = env.newer(mode).unwrap_or_default();
            format!("Daha yeni olan {newer} kurulu. Devam edersen {TARGET} sürümüne dönersin.")
        }
        Deed::Update => match (found, mode) {
            (Found::Version(old), Mode::Gui) => {
                format!("Masaüstü uygulaması {old} sürümünden {TARGET} sürümüne güncellenecek.")
            }
            (Found::Version(old), Mode::Cli) => {
                format!("Terminal komutları {old} sürümünden {TARGET} sürümüne güncellenecek.")
            }
            (Found::Version(old), _) => {
                format!("{old} sürümünden {TARGET} sürümüne güncellenecek.")
            }
            _ => format!("Huddlemux {TARGET} sürümüne güncellenecek."),
        },
        Deed::Install => match (env.added(mode), mode) {
            (Some(piece), _) => format!("{TARGET} zaten kurulu, {} da eklenecek.", part(piece)),
            (None, Mode::Gui) => "Yalnız masaüstü uygulaması kurulacak.".into(),
            (None, Mode::Cli) => "Yalnız terminal komutları kurulacak.".into(),
            _ => "Masaüstü uygulaması ve terminal komutları bu bilgisayara kurulacak.".into(),
        },
    }
}
fn part(piece: Piece) -> &'static str {
    match piece {
        Piece::Desktop => "masaüstü uygulaması",
        Piece::Terminal => "terminal komutları",
    }
}

/// The first page: what will happen, and below it only what stands in the way.
pub fn first(env: &EnvInfo, mode: Mode) -> Vec<Line> {
    let mut lines = vec![say(plan(env, mode))];
    match (env.action(mode), env.added(mode)) {
        (Deed::Update, Some(Piece::Desktop)) => {
            lines.push(say("Masaüstü uygulaması da eklenecek."))
        }
        (Deed::Update, Some(Piece::Terminal)) => {
            lines.push(say("Terminal komutları da eklenecek."))
        }
        _ => {}
    }
    let needed = env.needed(mode);
    if let Some(free) = env.free_bytes.filter(|free| *free < needed) {
        let (needed, free) = (above(needed), below(free));
        lines.push(warn(format!(
            "Diskte yer yetmiyor: {needed} gerekiyor, {free} boş."
        )));
    }
    if env.has_legacy {
        lines.push(say(if mode == Mode::Remove {
            "Eski Ortak kurulumu da kaldırılacak."
        } else {
            "Eski Ortak kurulumu bulundu, yerine Huddlemux geçecek."
        }));
    }
    if !env.running_for(mode).is_empty() {
        lines.push(say(
            "Huddlemux açık. Başlayınca kapanması istenecek, süren işler kesilmez.",
        ));
    }
    lines
}

/// The room on the disk, behind the options. When there is not enough, `first` has said it.
pub fn space(env: &EnvInfo, mode: Mode) -> Option<String> {
    let needed = env.needed(mode);
    let free = env.free_bytes.filter(|free| *free >= needed)?;
    (needed > 0).then(|| format!("{} gerekiyor, {} boş", above(needed), below(free)))
}

/// The present step. `held`: somebody wants to close the window already.
pub fn now(label: &str, held: bool) -> Vec<Line> {
    let mut lines = vec![say(label)];
    if held {
        lines.push(say("Yarıda kesilmez, bitince bu pencereyi kapatabilirsin."));
    }
    lines
}
/// All is there, but Huddlemux does not start.
pub fn stuck() -> Vec<Line> {
    vec![
        warn("Huddlemux açılamadı."),
        say("Başlat menüsünden açmayı dene. Olmazsa Seçenekler’den Onar’ı çalıştır."),
    ]
}
pub fn done(deed: Deed, terminal: bool, opened: bool) -> Vec<Line> {
    vec![say(match (deed, opened, terminal) {
        (Deed::Remove, ..) => "Sohbetlerin ve ayarların yerinde duruyor.",
        (_, true, _) => "Huddlemux açıldı, bu pencereyi kapatabilirsin.",
        (_, _, true) => "Terminal komutları yeni açtığın terminalde çalışır.",
        _ => "Başlat menüsünde Huddlemux Desktop adıyla duruyor.",
    })]
}

/// What happened, what to do, and what is still there. `before`: something was installed.
pub fn trouble(failure: &Failure, needed: u64, before: bool, opened: bool) -> Vec<Line> {
    let (what, then) = match failure.code {
        _ if failure.left == Left::Files => (
            "Önceki dosyaların hepsi geri konamadı.".into(),
            "Huddlemux’u kapat, yedeklere dokunma ve Seçenekler’den Onar’ı çalıştır.".into(),
        ),
        _ if failure.left == Left::Entries => (
            "PATH ya da klasör menüsü kaydı yazılamadı.".into(),
            "Bu iki kayıt yarım kalmış olabilir. Yeniden dene.".into(),
        ),
        5 | 32 | 33 => (
            "Bir dosya kullanımda ya da yazma izni yok.".into(),
            "Açık Huddlemux pencerelerini kapat, süren görevler bitince yeniden dene.".into(),
        ),
        112 => (
            "Diskte yeterli yer yok.".into(),
            format!("{} yer aç ve yeniden dene.", above(needed)),
        ),
        _ => (
            format!("Şu adımda durdu: {}.", failure.phase),
            "Yeniden dene. Olmazsa kurulum dosyasını yeniden indir.".into(),
        ),
    };
    let mut lines = vec![warn(what), say(then)];
    let rest = match failure.left {
        Left::Files => None,
        _ if opened => Some("Önceki sürüm yeniden açıldı."),
        _ if !before => None,
        Left::Entries => Some("Önceki dosyalar geri kondu."),
        Left::Whole => Some("Önceki sürüm olduğu gibi duruyor."),
    };
    lines.extend(rest.map(say));
    lines
}

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

/// So much is enough.
fn above(bytes: u64) -> String {
    match bytes {
        GB.. => comma((bytes * 10).div_ceil(GB)),
        _ => format!("{} MB", bytes.div_ceil(MB)),
    }
}
/// No more than this is there.
fn below(bytes: u64) -> String {
    match bytes {
        GB.. if bytes >= 100 * GB => format!("{} GB", bytes / GB),
        GB.. => comma(bytes / (GB / 10)),
        _ => format!("{} MB", bytes / MB),
    }
}
fn comma(tenths: u64) -> String {
    format!("{},{} GB", tenths / 10, tenths % 10)
}

/// The middle of a long path gives way, so that its two ends stay readable.
pub fn short(path: &str, most: usize) -> String {
    let count = path.chars().count();
    if count <= most {
        return path.into();
    }
    let keep = most.saturating_sub(1);
    let (head, tail) = (keep / 3, keep - keep / 3);
    let head: String = path.chars().take(head).collect();
    let tail: String = path.chars().skip(count - tail).collect();
    format!("{head}…{tail}")
}

#[cfg(test)]
mod tests;
