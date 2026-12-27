//! What the palette can do. Commands with keys take their name and their keys
//! from the table of shortcuts.
use super::{End, Entry, Go, Item, Level, Sign};
use crate::{
    along,
    apart::onward,
    app::{App, Doc, Menu, Msg},
    branch,
    composer::modes,
    git::{Call, wishes},
    open::Open,
    pair, panel,
    preferences::{DEPTH, Goal, PAGES, Set},
    quote, rounds,
    seek::plain,
    shortcuts::Do,
    side,
    sidebar::act::Act,
    theme::THEMES,
    timed,
};
use huddlemux_core::{connection::Connection, editors::Editor, git::write::Source};

/// Orders that say why they cannot be given.
const NOTE: &str = "Seçili satırlara not yaz";
const NOTES: &str = "Satır notlarını göster";
const FINDS: &str = "İnceleme bulgularını farkta göster";
const QUOTE: &str = "Seçili yazıyı mesaja alıntıla";
const ABOUT: &str = "Seçili yazı için yan soru sor…";

enum Does {
    Do(Do),
    Say(&'static str, fn(&App) -> Msg),
    Into(&'static str, Level),
}
struct Order {
    sign: &'static str,
    /// Other words it is looked for with.
    words: &'static str,
    does: Does,
    /// Offered before anything is typed.
    first: bool,
}
const fn keyed(sign: &'static str, what: Do, words: &'static str) -> Order {
    Order {
        sign,
        words,
        does: Does::Do(what),
        first: false,
    }
}
const fn says(
    sign: &'static str,
    title: &'static str,
    msg: fn(&App) -> Msg,
    words: &'static str,
) -> Order {
    Order {
        sign,
        words,
        does: Does::Say(title, msg),
        first: false,
    }
}
const fn leads(sign: &'static str, title: &'static str, to: Level, words: &'static str) -> Order {
    Order {
        sign,
        words,
        does: Does::Into(title, to),
        first: false,
    }
}
impl Order {
    const fn first(self) -> Self {
        Self {
            first: true,
            ..self
        }
    }
}
fn slash(command: &str) -> Msg {
    Msg::Slash(command.into())
}

/// How freely the assistant works. An ACP agent calls it by another name.
const MODES: &str = "İzinleri değiştir";
const COPY: &str = "Projenin kopyasında yeni sohbet";
const TREE: &str = "Proje dosyalarını sohbetin yanında göster";
const SPLIT: &str = "Farkları yan yana veya alt alta göster";
const TAKE: &str = "Ana daldakileri bu dala al…";
const COMPACT: &str = "Sohbeti özetle";
const LAND: &str = "Dalı ana dala birleştir…";
const EDIT: &str = "Son mesajı düzenle ve yeniden gönder";
const AWAY: &str = "Pencereyi tepsiye gönder";
const ORDERS: &[Order] = &[
    keyed("write", Do::NewChat, "başlat aç konuşma").first(),
    leads(
        "swap",
        "Asistan seçerek yeni sohbet…",
        Level::Providers,
        "bağlantı model ajan",
    ),
    leads(
        "folder",
        "Projede yeni sohbet…",
        Level::Projects,
        "klasör değiştir geç",
    )
    .first(),
    says(
        crate::apart::SIGN,
        COPY,
        |_| crate::apart::Act::New.into(),
        "ayrı kopya dal worktree çalışma ağacı paralel",
    ),
    says(
        crate::apart::SIGN,
        onward::TITLE,
        |_| onward::Do::Ask(None).into(),
        "taşı ayrı kopya dal worktree çalışma ağacı devam commit",
    ),
    leads(
        "chat",
        "Tüm sohbetlerde ara…",
        Level::Chats,
        "geçmiş bul arşiv",
    )
    .first(),
    keyed("bolt", Do::Model, "sağlayıcı değiştir").first(),
    keyed("think", Do::Effort, "düşünme effort"),
    says(
        "shield",
        MODES,
        |_| Msg::Menu(Menu::Mode),
        "çalışma modu onay yetki",
    ),
    says(
        "list",
        "Plan modunu aç veya kapat",
        |_| modes::Act::Plan.into(),
        "önce planla",
    ),
    says(
        "eye",
        DEPTH,
        |_| Msg::Menu(Menu::Detail),
        "düşünme işlem özeti adımlar",
    ),
    keyed("search", Do::Find, "bul mesaj metin"),
    says(
        "write",
        NOTE,
        |_| along::Act::Ask.into(),
        "satır notu yorum fark diff incele",
    ),
    says(
        "list",
        NOTES,
        |_| along::Act::List(true).into(),
        "satır notu yorum fark diff",
    ),
    leads(
        "chat",
        along::talk::TITLE,
        Level::Talks,
        "an bahset referans bağlam alıntı @ geçmiş",
    ),
    leads(
        "list",
        "Mesajlarım…",
        Level::Own,
        "yazdıklarım soru git atla önceki",
    ),
    keyed("copy", Do::CopyAnswer, "pano"),
    says(
        "file",
        crate::export::TITLE,
        |_| crate::export::Act::Save.into(),
        "dışa aktar indir markdown md export",
    ),
    says(
        "less",
        COMPACT,
        |_| crate::details::Act::Compact.into(),
        "özet compact bağlam yer aç sıkıştır",
    ),
    says(
        "write",
        EDIT,
        |_| branch::Act::Last(true).into(),
        "değiştir düzelt tekrar edit",
    ),
    says(
        "branch",
        branch::HERE,
        |_| branch::Act::Last(false).into(),
        "dallan ayır kopya fork çatalla",
    ),
    keyed("stop", Do::Stop, "iptal kes"),
    keyed("rename", Do::Rename, "ad başlık değiştir"),
    says(
        "archive",
        "Sohbeti arşivle",
        |a| Act::PutAway(a.this_chat()).into(),
        "kaldır gizle",
    ),
    says(
        "external",
        crate::alone::TITLE,
        |a| crate::alone::Act::Open(a.this_chat()).into(),
        "yeni pencere ikinci taşı çıkar",
    ),
    keyed("close", Do::CloseChat, "bitir"),
    keyed("next", Do::NextChat, "geç"),
    keyed("back", Do::PreviousChat, "geç"),
    keyed(
        "bell",
        Do::Waiting,
        "izin soru onay okunmamış yanıt hazır sıradaki",
    ),
    says(
        "ask",
        "Yan soru sor…",
        |_| side::Act::Open(None).into(),
        "ayrı ikinci görüş api",
    ),
    says(
        "ask",
        side::KNOWING,
        |_| side::Act::Know.into(),
        "ayrı yan sohbet aside btw",
    ),
    says(
        "agent",
        "Aynı soruyu başka asistana da sor",
        |_| pair::Act::Ask.into(),
        "iki yanıt karşılaştır codex claude yan yana compare",
    ),
    says(
        "aside",
        "Yan sohbeti göster",
        |_| panel::Act::Show(panel::Tab::Pair).into(),
        "iki sohbet yan yana böl split",
    ),
    says(
        "clock",
        timed::TITLE,
        |_| timed::Act::Open.into(),
        "zamanla saat her gün sabah otomatik cron schedule",
    ),
    says(
        "refresh",
        rounds::TITLE,
        |_| rounds::Act::Open.into(),
        "hedef döngü zincir otomatik test geçene kadar inceleme tur goal loop",
    ),
    says(
        "eye",
        FINDS,
        |_| along::Act::ToFind(None).into(),
        "review kod incelemesi ikinci görüş satır",
    ),
    says(
        "write",
        QUOTE,
        |_| quote::Act::Add.into(),
        "seçim ekle yanıt metin quote",
    ),
    says(
        "ask",
        ABOUT,
        |_| quote::Act::Aside.into(),
        "seçim ayrı ikinci görüş api quote",
    ),
    says(
        "quote",
        "Kayıtlı istemler",
        |_| crate::shelf::Act::Open.into(),
        "prompt şablon hazır metin kaydet snippet",
    ),
    keyed("archive", Do::Aside, "stash sakla beklet"),
    says(
        "clock",
        crate::renewed::ORDER,
        |a| crate::renewed::Act::Wait(a.current().id).into(),
        "yenilenince gönder hak sınır sonra zamanla",
    ),
    says(
        "queue",
        "Mesaj sırası",
        |_| slash("/queue"),
        "bekleyen kuyruk",
    ),
    says(
        "pull",
        "Asistandaki geçmişi yükle",
        |_| slash("/load"),
        "eski mesajlar",
    ),
    says(
        "folder-plus",
        "Klasör aç…",
        |_| Msg::Choose,
        "proje ekle dizin",
    )
    .first(),
    keyed(
        "external",
        Do::Open,
        "editör editor ide kod vscode cursor zed",
    ),
    leads(
        "external",
        "Başka düzenleyicide aç…",
        Level::Editors,
        "editör editor ide kod vscode cursor zed seç",
    ),
    says(
        "folder",
        "Proje klasörünü göster",
        |a| Act::Folder(a.current().chat.cwd.clone()).into(),
        "finder gezgin explorer dizin",
    ),
    says(
        "copy",
        "Klasör yolunu kopyala",
        |a| {
            let dir = a.current().chat.cwd.display().to_string();
            Act::Copy("Klasör yolu", dir).into()
        },
        "dizin",
    ),
    says(
        "shell",
        crate::terminal::HERE,
        |_| crate::terminal::Act::Here.into(),
        "konsol komut satırı powershell cmd kabuk",
    ),
    says(
        "shell",
        crate::terminal::RESUME,
        |_| crate::terminal::Act::Resume.into(),
        "konsol codex claude resume devam",
    ),
    says(
        "chat",
        crate::digest::TITLE,
        |_| crate::digest::Act::Open.into(),
        "özet özetle uzun yeni sohbet taşı devam bağlam",
    ),
    says(
        "columns",
        crate::compare::TITLE,
        |_| crate::compare::Act::Open.into(),
        "karşılaştır fark iki yanıt yan",
    ),
    says(
        "clock",
        crate::usage::week::TITLE,
        |_| crate::usage::week::Act::Open(true).into(),
        "hafta özet rapor ne yapıldı harcandı maliyet commit",
    ),
    says(
        "columns",
        crate::board::TITLE,
        |_| crate::board::Act::Open.into(),
        "pano kanban yapılacak görev iş listesi todo board",
    ),
    says(
        "info",
        crate::suite::guide::TITLE,
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Guide).into(),
        "guide help tutorial onboarding rehber",
    ),
    says(
        "undo",
        "Oturum kurtarma merkezi",
        |_| crate::suite::guide::Page::Recovery.message(),
        "recover queue draft interrupted kurtarma taslak",
    ),
    says(
        "pulse",
        "Bağlantı sağlığı",
        |_| crate::suite::guide::Page::Health.message(),
        "health ssh latency version",
    ),
    says(
        "columns",
        "Çalışma alanı düzeni",
        |_| crate::suite::guide::Page::Layout.message(),
        "layout simple expert sade uzman",
    ),
    says(
        "bell",
        "Yenilikler",
        |_| crate::suite::guide::Page::News.message(),
        "whatsnew changes changelog updates",
    ),
    says(
        "tools",
        crate::suite::HUB_TITLE,
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Hub).into(),
        "araçlar pipeline zincir sprint gece split bölünmüş pty terminal port tünel github issue pr checkpoint anlık görüntü karar profil mcp webhook telegram discord",
    ),
    says(
        "swap",
        "Orkestratör zinciri",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Pipeline).into(),
        "pipeline çoklu ajan claude codex antigravity",
    ),
    says(
        "check",
        "Otomatik doğrulama döngüsü",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Verify).into(),
        "verify test derleme check otomatik düzelt",
    ),
    says(
        "columns",
        "Çoklu bölünmüş ekran (Split-Pane)",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Split).into(),
        "split 2x1 2x2 grid yan yana çoklu ssh",
    ),
    says(
        "shell",
        "Gömülü terminal (PTY)",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Terminal).into(),
        "term pty ansi kabuk shell",
    ),
    says(
        "globe",
        "SSH port tünelleri & canlı önizleme",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Tunnels).into(),
        "port forward localhost preview tünel",
    ),
    says(
        "branch",
        "GitHub Issue & PR",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Github).into(),
        "gh issue pull request pr çöz",
    ),
    says(
        "undo",
        "Dosya anlık görüntüleri (Checkpoint)",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Checkpoints).into(),
        "checkpoint snapshot geri al",
    ),
    says(
        "list",
        "Proje karar defteri",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Decisions).into(),
        "decisions mimari karar kayıt",
    ),
    says(
        "mic",
        "Sesli giriş ve dikte",
        |_| crate::suite::Act::VoiceStart.into(),
        "voice mikrofon konuşma dikte",
    ),
    says(
        "branch",
        "GitHub Actions CI",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Github).into(),
        "ci actions build kırmızı log pipeline",
    ),
    says(
        "bug",
        "Canlı log & hata avcısı",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Logs).into(),
        "log hata crash panic docker tail",
    ),
    says(
        "diff",
        "Blok bazlı geri alma (Hunk)",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Hunks).into(),
        "hunk diff parça geri al revert",
    ),
    says(
        "shield",
        "Gizli bilgi & sızıntı koruması",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Secrets).into(),
        "secret pii key anahtar sızıntı tarama",
    ),
    says(
        "search",
        "Akıllı bağlam araçları (@fn & @url)",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Context).into(),
        "symbol sembol url docs doküman token tasarrufu",
    ),
    says(
        "folder",
        "Dosya gezgini & aktarım (Yerel & SSH)",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Files).into(),
        "ssh dosya sftp aktar oku yaz",
    ),
    says(
        "server",
        "Docker, servisler & açık portlar",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Services).into(),
        "docker container servis port lsof",
    ),
    says(
        "server",
        "Çoklu sunucu filosu (Fleet)",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Fleet).into(),
        "fleet filo çoklu ssh sunucu bakım",
    ),
    says(
        "table",
        "Veritabanı şema & salt-okunur sorgu",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Db).into(),
        "db sql sqlite postgres şema select",
    ),
    says(
        "bars",
        "Cerrahi bağlam budama (Token tasarrufu)",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Prune).into(),
        "prune buda bağlam token azalt",
    ),
    says(
        "list",
        "Sohbet etiketleri & çalışma alanları",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Tags).into(),
        "tag etiket workspace çalışma alanı",
    ),
    says(
        "shield",
        "Şifreli ayar yedekleme & geri yükleme",
        |_| crate::suite::Act::Open(crate::suite::DialogKind::Backup).into(),
        "backup yedek şifreli aktar senkron",
    ),
    says(
        "swap",
        "Yedek asistanla sürdür (Kota devri)",
        |_| crate::suite::Act::FailoverNow.into(),
        "failover handoff kota yedek asistan geçir",
    ),
    says(
        "bell",
        "Son yanıtı sesli oku (TTS)",
        |a| {
            if a.extra.suite.pro.speaking {
                crate::suite::Act::SpeakStop.into()
            } else if let Some(idx) = a.current().docs.iter().rposition(|d| !d.user) {
                crate::suite::Act::SpeakMessage(idx).into()
            } else {
                crate::suite::Act::SpeakStop.into()
            }
        },
        "tts sesli oku konuş dinle speak",
    ),
    says(
        "file",
        crate::author::TITLE,
        |_| crate::author::Act::Open.into(),
        "satır yazar blame hangi sohbet commit kim",
    ),
    says(
        "bell",
        crate::remind::TITLE,
        |_| crate::remind::Act::Open(None).into(),
        "hatırlat hatırlatma sonra saat alarm",
    ),
    says(
        "shell",
        crate::console::ORDER,
        |_| crate::panel::Act::Show(crate::panel::Tab::Console).into(),
        "terminal konsol çalıştır run shell ssh uzak",
    ),
    keyed("branch", Do::Git, "fark diff commit dosya").first(),
    leads(
        "branch",
        "Dal değiştir veya aç…",
        Level::Branches,
        "git branch checkout switch yeni",
    ),
    leads(
        "branch",
        crate::git::below::CHOOSE,
        Level::Nested,
        "git repo depo alt klasör repository",
    ),
    says(
        "push",
        "Commit’leri gönder…",
        |_| Call::Send.into(),
        "git push yükle uzak",
    ),
    says(
        "pull",
        "Uzaktaki yenilikleri al",
        |_| Call::Pull.into(),
        "git pull çek indir",
    ),
    says(
        "pull",
        TAKE,
        |_| Call::Take(Source::Main).into(),
        "git merge main master güncelle",
    ),
    says(
        "merge",
        LAND,
        |_| Call::Land.into(),
        "git merge main master bitir",
    ),
    leads(
        "merge",
        "Başka bir dalı birleştir…",
        Level::Merge,
        "git merge branch al",
    ),
    leads(
        "folder",
        crate::free::CARRY,
        Level::Carry,
        "projesiz sohbeti taşı aktar klasör",
    ),
    says(
        "refresh",
        "Uzaktaki yenilikleri denetle",
        |_| Call::Fetch.into(),
        "git fetch getir",
    ),
    says(
        "shield",
        "Değişiklikleri denetle",
        |_| slash("/review"),
        "git review incele",
    ),
    says(
        "rename",
        wishes::AMEND,
        |_| Call::Amend.into(),
        "git commit amend mesaj değiştir",
    ),
    says(
        "trash",
        wishes::THROW,
        |_| Call::Throw(None).into(),
        "git discard checkout restore dosya sil vazgeç",
    ),
    says(
        "restore",
        wishes::BACK,
        |_| Call::Restore.into(),
        "git undo geri al değişiklik",
    ),
    says(
        "archive",
        wishes::PUT,
        |_| Call::PutAside.into(),
        "git stash sakla",
    ),
    says(
        "archive",
        wishes::RETURN,
        |_| Call::Return.into(),
        "git stash pop apply",
    ),
    says(
        "globe",
        wishes::REQUEST,
        |_| wishes::Ask::Look(true).into(),
        "git github gh pr oluştur",
    ),
    says(
        "refresh",
        wishes::STATE,
        |_| wishes::Ask::Look(false).into(),
        "git github gh pr denetim check ci",
    ),
    keyed("tasks", Do::Tasks, "arka plan iş terminal"),
    keyed("agent", Do::Agents, "subagent"),
    says(
        "agent",
        crate::aide::ORDER,
        |_| crate::aide::Act::Last.into(),
        "subagent aç izle durdur görev adım yanıt",
    ),
    keyed("aside", Do::Details, "panel bağlam işlemler"),
    keyed("diff", Do::Changes, "panel yan fark diff değişen dosyalar"),
    keyed(
        "file",
        Do::OpenFile,
        "görüntüle oku göster kaynak kod bul ara open file",
    ),
    says(
        "folder",
        TREE,
        |_| panel::Act::Show(panel::Tab::Files).into(),
        "ağaç klasör gezgin explorer panel yan",
    ),
    says(
        "diff",
        SPLIT,
        |_| panel::Act::Turnover.into(),
        "bölünmüş iki sütun split unified diff eski yeni",
    ),
    keyed("panel", Do::Sidebar, "kenar çubuğu"),
    says(
        "pulse",
        "Kota göstergelerini aç veya kapat",
        |_| slash("/hud"),
        "hak sınır",
    ),
    says(
        "refresh",
        "Sohbet listesini yenile",
        |_| Msg::Refresh,
        "tara arşiv",
    ),
    leads(
        "sun",
        "Tema değiştir…",
        Level::Themes,
        "renk koyu açık görünüm",
    ),
    keyed("plus", Do::Larger, "font punto"),
    keyed("less", Do::Smaller, "font punto"),
    keyed("undo", Do::Regular, "font punto"),
    leads(
        "server",
        "Bilgisayar değiştir…",
        Level::Computers,
        "ssh uzak bağlan",
    ),
    keyed("settings", Do::Settings, "tercih seçenek").first(),
    keyed(
        "shrink",
        Do::Mini,
        "mini üstte küçült hep üst süren pencere",
    ),
    keyed("key", Do::Keys, "tuş değiştir ata"),
    says(
        "panel",
        AWAY,
        |_| crate::shell::Event::Away.into(),
        "gizle arka plan tray sürdür kapat",
    ),
    says("close", "Huddlemux’tan çık", |_| Msg::Quit, "kapat bitir"),
];

impl App {
    /// Every command, and whether it is offered before anything is typed.
    pub(super) fn orders(&self) -> Vec<(bool, Entry)> {
        let t = self.current();
        let entry = |order: &Order| {
            let sign = Sign::Icon(order.sign);
            let item = match order.does {
                Does::Do(what) => Item {
                    end: End::Keys(what.combo()),
                    ..match self.hindrance(what) {
                        Some(why) => Item::new(sign, what.title(), Go::Not(why)),
                        None => Item::say(sign, what.title(), Msg::Do(what)),
                    }
                },
                Does::Say(title, msg) => {
                    let shown = match title {
                        MODES if t.chat.connection.profile().is_some() => "Çalışma modunu değiştir",
                        _ => title,
                    };
                    match self.missing(title) {
                        Some(why) => Item::new(sign, shown, Go::Not(why)),
                        None => Item::say(sign, shown, msg(self)),
                    }
                }
                Does::Into(title, level) => match self.empty(level) {
                    Some(why) => Item::new(sign, title, Go::Not(why)),
                    None => Item::new(sign, title, Go::Into(level)),
                },
            };
            (order.first, Entry::new(item).also(order.words, 0.6))
        };
        let pages = PAGES.iter().map(|page| {
            let item = Item {
                id: format!("page:{}", page.title),
                note: "Ayarlar".into(),
                ..Item::say(Sign::Icon(page.sign), page.title, page.open())
            };
            (false, Entry::new(item).also(page.words, 0.6))
        });
        ORDERS.iter().map(entry).chain(pages).collect()
    }
    /// The commands for the menus of the bar on top.
    pub(crate) fn bar_items(&self) -> Vec<Item> {
        let all = Do::Palette;
        let all = Item {
            end: End::Keys(all.combo()),
            ..Item::say(Sign::Icon("command"), all.title(), Msg::Do(all))
        };
        let orders = self.orders().into_iter().map(|(_, e)| e.item);
        orders.chain([all]).collect()
    }
    /// Why a command with keys would do nothing now.
    fn hindrance(&self, what: Do) -> Option<&'static str> {
        let t = self.current();
        let empty = t.welcome();
        let answered = |d: &Doc| !d.user && d.answered();
        let nowhere = t.ssh.is_none() && t.chat.cwd.as_os_str().is_empty();
        Some(match what {
            Do::Stop if !t.busy => "Çalışan yanıt yok",
            Do::CopyAnswer if !t.docs.iter().any(answered) => "Henüz yanıt yok",
            Do::Rename | Do::Find | Do::Details if empty => "Sohbet henüz boş",
            Do::Effort if self.effort_level().is_none() => "Bu modelde düzey yok",
            Do::NextChat | Do::PreviousChat if self.tabs.len() < 2 => "Başka açık sohbet yok",
            Do::Waiting if self.no_call() => "Bekleyen sohbet yok",
            Do::Git | Do::Open | Do::Changes if nowhere => "Önce klasör aç",
            Do::Git | Do::Changes if t.free() => crate::free::NO_GIT,
            Do::OpenFile => return self.no_reader(),
            Do::Open if self.editor().is_none() => "Kurulu düzenleyici bulunamadı",
            _ => return None,
        })
    }
    /// The same for a command without keys.
    fn missing(&self, title: &str) -> Option<&'static str> {
        let t = self.current();
        let nowhere = t.chat.cwd.as_os_str().is_empty();
        let far = t.ssh.is_some();
        Some(match title {
            COPY => return self.no_copy(),
            onward::TITLE => return self.no_onward(),
            title if wishes::ALL.contains(&title) => return self.wish_fails(title),
            COMPACT => return self.no_compact(),
            crate::aide::ORDER if !t.has_aides() => crate::aide::NONE,
            EDIT => return self.no_branch(true),
            branch::HERE => return self.no_branch(false),
            TREE if nowhere && !far => "Önce klasör aç",
            NOTE if !self.notable() => "Önce bir farkta satır seç",
            NOTES if t.along.written().next().is_none() => "Henüz satır notu yok",
            crate::terminal::HERE => return self.no_terminal(),
            crate::terminal::RESUME => return self.no_resume(),
            crate::renewed::ORDER => return self.no_wait(),
            crate::alone::TITLE => return self.no_window(self.this_chat()),
            AWAY if !crate::shell::HERE => "Yalnız Windows’ta yapılabilir",
            crate::export::TITLE if t.docs.is_empty() => "Sohbet henüz boş",
            "Klasör aç…" if far => "Uzak bilgisayarda yapılamaz",
            "Proje klasörünü göster" | "Klasör yolunu kopyala" if far => {
                "Uzak bilgisayarda yapılamaz"
            }
            "Proje klasörünü göster" | "Klasör yolunu kopyala" if nowhere => "Önce klasör aç",
            TAKE
            | LAND
            | "Commit’leri gönder…"
            | "Uzaktaki yenilikleri al"
            | "Uzaktaki yenilikleri denetle"
                if far =>
            {
                "Uzak bilgisayarda yapılamaz"
            }
            TAKE
            | LAND
            | "Commit’leri gönder…"
            | "Uzaktaki yenilikleri al"
            | "Uzaktaki yenilikleri denetle"
            | "Değişiklikleri denetle"
                if nowhere && !far =>
            {
                "Önce klasör aç"
            }
            TAKE
            | LAND
            | "Commit’leri gönder…"
            | "Uzaktaki yenilikleri al"
            | "Uzaktaki yenilikleri denetle"
            | "Değişiklikleri denetle"
                if t.free() =>
            {
                crate::free::NO_GIT
            }
            FINDS if self.finds().is_empty() => "Henüz satırı belli bir bulgu yok",
            QUOTE | ABOUT if self.marked().is_none() => quote::FIRST,
            QUOTE => return self.no_adding(),
            "Yan soru sor…" | ABOUT => return self.no_side(),
            rounds::TITLE => return self.no_rounds(),
            side::KNOWING => return self.no_side().or_else(|| self.side_deaf()),
            "Sohbeti arşivle" if t.busy || t.waiting() => "Yanıt sürüyor",
            "Sohbeti arşivle" if self.label_key(self.this_chat()).is_none() => "Sohbet henüz boş",
            "Asistandaki geçmişi yükle" if t.chat.remote.is_none() => {
                "Bu sohbetin asistanda kaydı yok"
            }
            "Plan modunu aç veya kapat" if t.plans() => return None,
            MODES if t.governed() || t.chat.connection.profile().is_some() => return None,
            MODES | "Plan modunu aç veya kapat" if far => "Uzak bilgisayardaki ayarlar geçerli",
            MODES => "Bu sohbette araç yok",
            "Plan modunu aç veya kapat" => "Bu asistanda yok",
            _ => return None,
        })
    }
    fn empty(&self, level: Level) -> Option<&'static str> {
        match level {
            Level::Projects if self.current().ssh.is_some() => Some("Uzak bilgisayarda yapılamaz"),
            Level::Projects if self.palette.projects.is_empty() => Some("Henüz proje yok"),
            Level::Chats if self.palette.chats.is_empty() => Some("Başka sohbet yok"),
            Level::Editors => self.hindrance(Do::Open),
            Level::Branches | Level::Merge => self.no_branches(),
            Level::Nested => self.no_nested(),
            Level::Carry if !self.current().free() => Some("Bu sohbetin projesi var"),
            Level::Carry if self.current().welcome() => Some("Sohbet henüz boş"),
            Level::Files => self.no_reader(),
            Level::Own => self.no_own(),
            Level::Talks => self.no_talk(),
            _ => None,
        }
    }

    /// Every setting. A command of the same name comes first, for it does at once what
    /// the page only offers.
    pub(super) fn setting_entries(&self) -> Vec<Entry> {
        let entry = |row: crate::preferences::Row| {
            let names = [(&*row.title, 0.8), (&row.words, 0.4), (row.page.title, 0.3)];
            let names = names.map(|(name, weight)| (plain(name), weight)).to_vec();
            let goal = Goal {
                tab: row.page.tab?,
                title: row.title.clone(),
            };
            let item = Item {
                id: format!("setting:{}:{}", row.page.title, row.title),
                note: row.page.title.into(),
                ..Item::say(Sign::Icon(row.page.sign), row.title, Msg::Setting(goal))
            };
            Some(Entry { item, names })
        };
        self.setting_rows().into_iter().filter_map(entry).collect()
    }
    pub(super) fn provider_entries(&self) -> Vec<Entry> {
        let far = self.current().ssh.is_some();
        let here = Connection::ALL
            .iter()
            .filter(|&&c| !far || self.ssh_installed(c));
        let entry = |&conn: &Connection| {
            let item = Item {
                id: format!("new:{conn}"),
                note: crate::view::pays(conn).into(),
                ..Item::say(Sign::Mark(conn.provider()), conn.label(), Msg::New(conn))
            };
            Entry::new(item).also("yeni sohbet sağlayıcı", 0.3)
        };
        here.map(entry).collect()
    }
    pub(super) fn theme_entries(&self) -> Vec<Entry> {
        let entry = |(i, name): (usize, &&str)| {
            let on = self.prefs.theme as usize == i;
            let item = Item {
                id: format!("theme:{name}"),
                end: if on { End::On } else { End::Nothing },
                ..Item::say(Sign::Theme(i as u8), *name, Set::Theme(i as u8).into())
            };
            Entry::new(item)
        };
        THEMES.iter().enumerate().map(entry).collect()
    }
    pub(super) fn editor_entries(&self) -> Vec<Entry> {
        let used = self.editor().map(|e| e.id);
        let entry = |editor: &Editor| {
            let on = used == Some(editor.id);
            let msg = Open::With(editor.id).into();
            Entry::new(Item {
                id: format!("editor:{}", editor.id),
                end: if on { End::On } else { End::Nothing },
                ..Item::say(Sign::Icon("external"), editor.name, msg)
            })
        };
        self.editors().map(entry).collect()
    }
    /// This computer, the saved ones, and where a new one is set up.
    pub(super) fn computer_entries(&self) -> Vec<Entry> {
        use crate::ssh::{Access, Ui, message, page};
        let now = self.ssh_link().map(|l| l.profile.id());
        let end = |on| if on { End::On } else { End::Nothing };
        let here = Item {
            end: end(now.is_none()),
            ..Item::say(Sign::Icon("computer"), "Bu bilgisayar", message(Ui::Local))
        };
        let saved = self.ssh.profiles.iter().map(|p| Item {
            id: p.id(),
            note: format!("{}@{}", p.user, p.host),
            end: end(now == Some(p.id())),
            ..Item::say(
                Sign::Icon("server"),
                &p.name,
                message(Ui::Test(Some(p.clone()))),
            )
        });
        let new = Item::say(Sign::Icon("plus"), "Bilgisayar ekle…", page(Access::Ssh));
        // The window of one computer has no way to this one.
        let here = (!self.is_far()).then_some(here);
        let all = here.into_iter().chain(saved).chain([new]);
        all.map(|item| {
            let note = item.note.clone();
            Entry::new(item).also(&note, 0.5)
        })
        .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_has_its_own_name() {
        let title = |o: &Order| match o.does {
            Does::Do(what) => what.title(),
            Does::Say(title, _) | Does::Into(title, _) => title,
        };
        let mut titles: Vec<_> = ORDERS.iter().map(title).collect();
        let count = titles.len();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(titles.len(), count);
        let first = ORDERS.iter().filter(|o| o.first).count();
        assert!((5..=8).contains(&first), "{first} suggestions");
    }
}
