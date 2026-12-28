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
    /// Its one name: in the tools centre, over its dialog, in the search window and in the list
    /// of the commands.
    pub(crate) const fn title(self) -> &'static str {
        match self {
            Hub => super::super::HUB_TITLE,
            Guide => super::super::guide::TITLE,
            Inbox => "Gelen kutusu",
            Resources => "Kaynaklar ve süreçler",
            History => "Geri dönüş noktaları",
            Checkpoints => "Dosya yedekleri",
            Hunks => "Değişiklik blokları",
            Pipeline => "Asistan zinciri",
            Verify => "Testi geçene kadar düzelt",
            Sprint => "İşleri sırayla yaptır",
            Ghost => "İki asistanı karşılaştır",
            Intel => "Deneme alanı ve araçlar",
            Github => "GitHub",
            Release => "Sürüm yöneticisi",
            Secrets => "Gizli bilgi taraması",
            Map => "Proje haritası",
            Timeline => "Proje zaman çizelgesi",
            Conflicts => "Dosya çakışmaları",
            Decisions => "Karar defteri",
            Xray => "Bağlamda ne var",
            Context => "Bağlam seç",
            Prune => "Sohbeti hafiflet",
            Split => "Bölünmüş ekran",
            Terminal => "Proje terminali",
            Files => "Proje dosyaları",
            Tags => "Sohbet etiketleri",
            Services => "Servisler ve portlar",
            Tunnels => "SSH portları",
            Fleet => "Sunucular",
            Db => "Veritabanı",
            Logs => "Günlüklerde hata ara",
            Profile => "Proje profili",
            Mcp => "MCP ve beceriler",
            Webhook => "Telegram ve Discord bildirimleri",
            Backup => "Ayarları yedekle",
            Continuity => "Cihazlar arası devam",
        }
    }
    /// It starts turns of an assistant, which use up quota.
    pub(super) fn asks(self) -> bool {
        matches!(self, Pipeline | Ghost | Sprint | Verify | Github | Split)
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
                "server",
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
                "Projenin eski bir halini gör veya ayrı klasöre çıkar",
                "/historypoints",
                "zaman makinesi time machine gecmis",
            ),
            tool(
                Checkpoints,
                "undo",
                "Çalışma dosyalarını kaydet ve geri al, Git geçmişi değişmez",
                "/checkpoints",
                "checkpoint anlik goruntu snapshot geri al",
            ),
            tool(
                Hunks,
                "diff",
                "Dosyanın kalanına dokunmadan tek bir değişikliği geri al",
                "/hunks",
                "hunk blok bazli geri alma diff revert parca al",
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
                "Birkaç asistan sırayla çalışır veya aynı işi birlikte değerlendirir",
                "/pipeline",
                "orkestrator zinciri ajan konseyi council pipeline orchestrator coklu claude codex antigravity",
            ),
            tool(
                Verify,
                "check",
                "Yanıt bitince test veya derleme çalışır, hata asistana geri gider",
                "/verify",
                "otomatik dogrulama dongusu verify test derleme check duzelt",
            ),
            tool(
                Sprint,
                "list",
                "İş panosundaki işler sırayla yapılır ve raporlanır",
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
                "branch",
                "Aynı iş iki ayrı Git kopyasında yapılır, sonuçlar yan yana durur",
                "/ghost",
                "ghost workspace",
            ),
            tool(
                Intel,
                "tools",
                "Deneme kopyası, hata hafızası, paket denetimi ve çalışma raporu",
                "/sandbox",
                "sandbox akilli araclar intel kural cikarici paket kalkani arena standup pano",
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
                "Sorunlar, çekme istekleri, inceleme yorumları ve CI hataları",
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
                "Anahtar ve parolaları göndermeden veya commit’ten önce bul",
                "/secrets",
                "gizli bilgi sizinti korumasi secret api anahtari .env pii key anahtar tarama",
            ),
        ],
    },
    Family {
        title: "Proje",
        icon: "folder",
        tools: &[
            tool(
                Files,
                "folder",
                "Yerel ve SSH dosyalarını oku, mesaja ekle veya yaz",
                "/files",
                "dosya gezgini aktarim explorer ssh sftp aktar oku yaz",
            ),
            tool(
                Map,
                "branch",
                "Dosyalar, semboller ve asistanların dokunduğu yerler",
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
                "Birden çok sohbetin değiştirdiği dosyalar ve yazma kilitleri",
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
        ],
    },
    Family {
        title: "Bağlam",
        icon: "eye",
        tools: &[
            tool(
                Xray,
                "eye",
                "Asistana ne gittiğini ve tekrarları gör",
                "/xray",
                "context x-ray taslak",
            ),
            tool(
                Context,
                "search",
                "Yalnızca bir işlevi veya bir web sayfasının metnini ekle",
                "/context",
                "akilli baglam araclari @fn @url sembol symbol url docs dokuman token tasarrufu",
            ),
            tool(
                Prune,
                "bars",
                "Büyük mesajları ayıkla ve hafif bir sohbetle devam et",
                "/prune",
                "cerrahi baglam budama token prune buda azalt",
            ),
        ],
    },
    Family {
        title: "Çalışma alanı",
        icon: "columns",
        tools: &[
            tool(
                Split,
                "columns",
                "İki veya dört sohbet yan yana",
                "/split",
                "coklu split pane 2x1 2x2 grid yan yana ssh",
            ),
            tool(
                Terminal,
                "shell",
                "Projenin klasöründe terminal, istersen kalıcı tmux ile",
                "/term",
                "gomulu terminal vt100 pty kabuk term ansi shell",
            ),
            tool(
                Tags,
                "list",
                "Sohbetleri etiketlerle grupla",
                "/tags",
                "etiket calisma alanlari workspace tag alani",
            ),
            tool(
                Continuity,
                "server",
                "Açık sohbetleri ve taslakları başka bilgisayara taşı",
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
                "Uzaktaki bir portu burada aç ve sayfayı denetle",
                "/ports",
                "tunel canli onizleme port forward localhost preview",
            ),
            tool(
                Fleet,
                "server",
                "Kayıtlı SSH sunucularının durumu ve bakım komutları",
                "/fleet",
                "coklu sunucu filosu makine fleet filo ssh bakim",
            ),
            tool(
                Db,
                "table",
                "SQLite veya Postgres şemasını gör ve SELECT çalıştır",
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
        ],
    },
    Family {
        title: "Proje ayarları",
        icon: "settings",
        tools: &[
            tool(
                Profile,
                "settings",
                "Projenin varsayılanları ve onaylı olay komutları (huddlemux.toml)",
                "/profile",
                "olay kancalari hooks toml",
            ),
            tool(
                Mcp,
                "tools",
                "Projenin MCP sunucularını ve becerilerini aç veya kapat",
                "/mcp",
                "mcp beceri yoneticisi skill",
            ),
            tool(
                Webhook,
                "bell",
                "Yanıt, hata ve izin isteğini Telegram, Discord veya webhook ile bildir",
                "/notify",
                "webhook telegram discord",
            ),
            tool(
                Backup,
                "shield",
                "Tema, kısayol, kural ve istemleri parolayla şifreleyip taşı",
                "/backup",
                "sifreli ayar yedekleme geri yukleme backup yedek aktar senkron",
            ),
        ],
    },
];
