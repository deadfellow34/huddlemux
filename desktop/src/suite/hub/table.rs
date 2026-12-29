//! Every tool of the window once, in families of those that do similar things.
use super::super::DialogKind::{self, *};

pub(crate) struct Tool {
    pub kind: DialogKind,
    pub icon: &'static str,
    pub note: &'static str,
    pub command: &'static str,
    /// What else it is looked for with, the names that it had before among them. A search does
    /// not tell “ş” from “s”, so these stand without Turkish letters.
    pub words: &'static str,
}
pub(crate) struct Family {
    pub title: &'static str,
    pub icon: &'static str,
    pub tools: &'static [Tool],
}
const fn tool(
    kind: DialogKind,
    icon: &'static str,
    note: &'static str,
    command: &'static str,
    words: &'static str,
) -> Tool {
    Tool {
        kind,
        icon,
        note,
        command,
        words,
    }
}

impl DialogKind {
    /// Its one name: in the tools centre, in the search window and in the list of the commands.
    pub(crate) const fn title(self) -> &'static str {
        match self {
            Hub => super::super::HUB_TITLE,
            Guide => super::super::guide::TITLE,
            Inbox => "Gelen kutusu",
            Resources => "Kaynaklar ve süreçler",
            History => "Geri dönüş noktaları",
            Checkpoints => "Dosya yedekleri",
            Pipeline => "Asistan zinciri",
            Verify => "Testi geçene kadar düzelt",
            Sprint => "İşleri sırayla yaptır",
            Ghost => "İki asistanı karşılaştır",
            Intel => "Deneme kopyaları",
            Github => "GitHub",
            Release => "Sürüm yöneticisi",
            Secrets => "Gizli bilgi taraması",
            Packages => "Paket denetimi",
            Map => "Proje haritası",
            Timeline => "Proje zaman çizelgesi",
            Conflicts => "Dosya çakışmaları",
            Decisions => "Karar defteri",
            Rules => "Proje kuralları",
            Fixes => "Çözüm notları",
            Xray => "Bağlamda ne var",
            Context => "Bağlam boyutu ve alıntılar",
            Prune => "Sohbeti hafiflet",
            Tags => "Sohbet etiketleri",
            Standup => "Çalışma raporu",
            Continuity => "Cihazlar arası devam",
            Services => "Servisler ve portlar",
            Tunnels => "SSH portları",
            Fleet => "Sunucular",
            Db => "Veritabanı",
            Logs => "Günlüklerde hata ara",
            Bench => "Hız ölçümü",
            Clipboard => "Uzak pano",
            Profile => "Proje profili",
            Mcp => "MCP ve beceriler",
            Webhook => "Telegram ve Discord",
            Backup => "Ayarları yedekle",
        }
    }
    /// It starts turns of an assistant, which use up quota.
    pub(super) fn asks(self) -> bool {
        matches!(self, Pipeline | Ghost | Sprint | Verify | Github)
    }
}

pub(crate) static FAMILIES: [Family; 10] = [
    Family {
        title: "Genel",
        icon: "pulse",
        tools: &[
            tool(
                Inbox,
                "bell",
                "İzinler, hatalar ve çalışan görevler",
                "/inbox",
                "inbox bildirim onay",
            ),
            tool(
                Resources,
                "bars",
                "Bellek, işlemci ve boşta bekleme",
                "/resources",
                "ram cpu surecler ve kaynaklar process",
            ),
            tool(
                Guide,
                "info",
                "Başlangıç, düzenler, SSH, kurtarma ve yenilikler",
                "/guide",
                "yardim help guide tutorial onboarding rehber",
            ),
        ],
    },
    Family {
        title: "Geri alma",
        icon: "undo",
        tools: &[
            tool(
                History,
                "clock",
                "Projenin eski halini gör veya ayrı klasöre çıkar",
                "/historypoints",
                "zaman makinesi time machine gecmis",
            ),
            tool(
                Checkpoints,
                "archive",
                "Dosyaları şimdi kaydet, sonra tek tıkla geri al",
                "/checkpoints",
                "checkpoint anlik goruntu snapshot geri al",
            ),
        ],
    },
    Family {
        title: "Otomatik çalıştırma",
        icon: "swap",
        tools: &[
            tool(
                Pipeline,
                "swap",
                "Birkaç asistan aynı işte sırayla çalışır",
                "/pipeline",
                "orkestrator zinciri ajan konseyi council pipeline orchestrator coklu claude codex antigravity",
            ),
            tool(
                Verify,
                "check",
                "Test geçmezse hata asistana geri gider",
                "/verify",
                "otomatik dogrulama dongusu verify test derleme check duzelt",
            ),
            tool(
                Sprint,
                "list",
                "İş panosundaki işler sırayla yapılır",
                "/sprint",
                "otonom gece modu sprint night mode",
            ),
        ],
    },
    Family {
        title: "Ayrı kopyada dene",
        icon: "branch",
        tools: &[
            tool(
                Ghost,
                "columns",
                "Aynı işi iki asistan ayrı kopyalarda yapar",
                "/ghost",
                "ghost workspace",
            ),
            tool(
                Intel,
                "branch",
                "Projenin kopyasında dene, beğenirsen aktar",
                "/sandbox",
                "sandbox akilli araclar intel artik dosya orphan worktree kopya",
            ),
        ],
    },
    Family {
        title: "GitHub ve yayın",
        icon: "push",
        tools: &[
            tool(
                Github,
                "branch",
                "Sorunlar, çekme istekleri ve CI hataları",
                "/issues",
                "issue pr pull request actions ci /prs /ci gh coz build kirmizi log pipeline",
            ),
            tool(
                Release,
                "push",
                "Sürüm notlarını ve GitHub yayınını hazırla",
                "/release",
                "tag yayin changelog",
            ),
            tool(
                Secrets,
                "shield",
                "Anahtar ve parolaları commit’ten önce bul",
                "/secrets",
                "gizli bilgi sizinti korumasi secret api anahtari .env pii key anahtar tarama",
            ),
            tool(
                Packages,
                "archive",
                "Sürümü belirsiz veya riskli bağımlılıkları bul",
                "/packages",
                "paket kalkani bagimlilik dependency npm cargo pip",
            ),
        ],
    },
    Family {
        title: "Proje",
        icon: "folder",
        tools: &[
            tool(
                Map,
                "branch",
                "Dosyalar, işlevler ve asistanların dokunduğu yerler",
                "/map",
                "harita sembol",
            ),
            tool(
                Timeline,
                "clock",
                "Son olaylar, testler ve görev sonuçları",
                "/timeline",
                "zaman cizelgesi olay",
            ),
            tool(
                Conflicts,
                "merge",
                "Birden çok sohbetin değiştirdiği dosyalar",
                "/conflicts",
                "cakisma kilit",
            ),
            tool(
                Decisions,
                "list",
                "Alınan kararları sakla ve sohbetlere ekle",
                "/decisions",
                "proje karar gunlugu mimari decisions kayit",
            ),
            tool(
                Rules,
                "write",
                "Asistanların her sohbette uyacağı kurallar",
                "/rules",
                "kural cikarici agents.md claude.md hata hafizasi intel rule",
            ),
            tool(
                Fixes,
                "bug",
                "Bir hatanın çözümünü yaz, sonra yine bul",
                "/fixes",
                "hata hafizasi cozum error recall",
            ),
        ],
    },
    Family {
        title: "Bağlam",
        icon: "eye",
        tools: &[
            tool(
                Xray,
                "eye",
                "Asistana neyin gittiğini gör",
                "/xray",
                "context x-ray taslak",
            ),
            tool(
                Context,
                "columns",
                "Asistanın ne kadarını aklında tutacağını seç, mesaja alıntı ekle",
                "/context",
                "boyut kapasite pencere 200k 1m akilli baglam araclari @fn @url sembol symbol url docs dokuman token tasarrufu baska proje graft",
            ),
            tool(
                Prune,
                "bars",
                "Büyük mesajları ayıkla, hafif bir sohbetle devam et",
                "/prune",
                "cerrahi baglam budama token prune buda azalt",
            ),
        ],
    },
    Family {
        title: "Sohbetler",
        icon: "chat",
        tools: &[
            tool(
                Tags,
                "pin",
                "Sohbetleri etiketlerle grupla",
                "/tags",
                "etiket calisma alanlari workspace tag alani",
            ),
            tool(
                Standup,
                "write",
                "Son günlerin commit ve işlerinden kısa rapor",
                "/standup",
                "standup gunluk rapor ozet",
            ),
            tool(
                Continuity,
                "computer",
                "Açık sohbetleri başka bilgisayara taşı",
                "/continuity",
                "cihaz tasi",
            ),
        ],
    },
    Family {
        title: "Sunucular ve servisler",
        icon: "server",
        tools: &[
            tool(
                Services,
                "server",
                "Docker konteynerleri ve dinleyen portlar",
                "/services",
                "docker servis acik portlar container port lsof",
            ),
            tool(
                Tunnels,
                "globe",
                "Uzaktaki bir sayfayı bu bilgisayarda aç",
                "/ports",
                "tunel canli onizleme port forward localhost preview",
            ),
            tool(
                Fleet,
                "computer",
                "SSH sunucularının durumu ve bakım komutları",
                "/fleet",
                "coklu sunucu filosu makine fleet filo ssh bakim",
            ),
            tool(
                Db,
                "table",
                "SQLite veya Postgres tablolarına bak",
                "/db",
                "veritabani sema salt-okunur sorgu sql db sqlite postgres select",
            ),
            tool(
                Logs,
                "bug",
                "Proje ve Docker günlüklerindeki hataları bul",
                "/logs",
                "canli log hata avcisi error panic crash docker tail",
            ),
            tool(
                Bench,
                "bolt",
                "Derleme süreleri ve iki komutun karşılaştırması",
                "/bench",
                "hiz arena a/b benchmark sure olcum build derleme",
            ),
            tool(
                Clipboard,
                "copy",
                "Uzaktaki panoyu buraya al veya oraya gönder",
                "/clipboard",
                "pano clipboard kopyala yapistir ssh",
            ),
        ],
    },
    Family {
        title: "Ayarlar",
        icon: "settings",
        tools: &[
            tool(
                Profile,
                "settings",
                "Projenin varsayılanları (huddlemux.toml)",
                "/profile",
                "olay kancalari hooks toml",
            ),
            tool(
                Mcp,
                "tools",
                "Projenin MCP sunucularını ve becerilerini yönet",
                "/mcp",
                "mcp beceri yoneticisi skill",
            ),
            tool(
                Webhook,
                "bell",
                "Yanıt, hata ve izin isteklerini telefona bildir",
                "/notify",
                "webhook telegram discord bildirim",
            ),
            tool(
                Backup,
                "shield",
                "Ayarları parolayla şifreleyip taşı",
                "/backup",
                "sifreli ayar yedekleme geri yukleme backup yedek aktar senkron",
            ),
        ],
    },
];

/// What another part of the window does. The commands that such a tool once had lead there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Files,
    Terminal,
    Beside,
    Git,
}
impl Place {
    pub(crate) const ALL: [Self; 4] = [Self::Files, Self::Terminal, Self::Beside, Self::Git];
    /// Its sign, its name, where it is, and what else it is looked for with.
    pub(super) const fn told(self) -> [&'static str; 4] {
        match self {
            Self::Files => [
                "folder",
                "Proje dosyaları",
                "Sağ paneldeki Dosyalar sekmesinde",
                "/files dosya gezgini aktarim explorer ssh sftp aktar oku",
            ],
            Self::Terminal => [
                "shell",
                "Proje terminali",
                "Sağ panelde, projenin klasöründe açılır",
                "/term gomulu terminal vt100 tmux pty kabuk ansi shell",
            ],
            Self::Beside => [
                "columns",
                "İki sohbeti yan yana aç",
                "Sağ paneldeki Yan sohbet sekmesinde",
                "/split bolunmus ekran pane grid yan yana",
            ],
            Self::Git => [
                "diff",
                "Tek bir değişikliği geri al",
                "Git sayfasında, dosyanın farkının yanında",
                "/hunks degisiklik bloklari hunk diff revert parca",
            ],
        }
    }
}
