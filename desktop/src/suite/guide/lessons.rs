use super::*;

pub(in crate::suite) struct Lesson {
    pub(in crate::suite) title: &'static str,
    keywords: &'static str,
    pub(in crate::suite) question: &'static str,
    pub(in crate::suite) answers: &'static [(&'static str, &'static str)],
    pub(in crate::suite) command: &'static str,
}
impl Lesson {
    pub(super) fn matches(&self, s: &str) -> bool {
        let words = plain(&format!(
            "{} {} {} {} {} {}",
            self.title,
            say(self.title),
            self.keywords,
            self.question,
            say(self.question),
            self.command
        ));
        plain(s).split_whitespace().all(|w| words.contains(w))
    }
}

pub(in crate::suite) const LESSONS: &[Lesson] = &[
    Lesson {
        title: "İlk sohbet",
        keywords: "start project assistant provider model proje ilk sohbet",
        question: "Örnek projen hazır. İlk mesajın hangi asistana gideceğini nasıl kontrol edersin?",
        answers: &[
            (
                "Model menüsü",
                "Model menüsü asistanı ve modeli gösterir. İzinleri de kontrol et, sonra mesajını gönder.",
            ),
            (
                "Çaba seçimi",
                "Çaba, modelin ne kadar düşüneceğini ayarlar. Asistanı seçmek için model menüsünü aç.",
            ),
        ],
        command: "/model",
    },
    Lesson {
        title: "Asistan değiştir",
        keywords: "kota bitti quota fallback context migrate handoff transfer",
        question: "Kotan bitti. Sırada iki mesajın var. Yeni asistana ne aktarmak istersin?",
        answers: &[
            (
                "Yalnızca bağlam",
                "Sohbetten sınırlı bir alıntı taşınır. Bekleyen iletiler eski sırada kalır.",
            ),
            (
                "Sırayı da taşı",
                "Sırayı taşımayı seç. Desteklenen oturumlarda bekleyen mesajları kontrol edip sürdürebilirsin. Aktarılan içerik yeni sağlayıcıya gider.",
            ),
        ],
        command: "/connect",
    },
    Lesson {
        title: "Yanıta müdahale",
        keywords: "queue steer force tool message mesaj bekle",
        question: "Bir komut çalışırken yeni bir talimatın var. Ne zaman işlensin?",
        answers: &[
            (
                "Sonra",
                "Sıraya ekle. Mevcut yanıt tamamlanır, sonra sıra ilerler.",
            ),
            (
                "Çalışırken",
                "Mesaj yanıtı kesmez. Asistan onu bir sonraki adımdan önce okur, bazen daha geç.",
            ),
            (
                "Hemen kes",
                "Zorla gönderme mevcut işi kesebilir. Yarım kalan dosya değişikliklerini kontrol et.",
            ),
        ],
        command: "/queue",
    },
    Lesson {
        title: "SSH kesintisi",
        keywords: "ssh connection recovery receipt retry teslim kayip",
        question: "Mesajı gönderdin, bağlantı koptu. Yanıt görünmüyor. İlk adımın ne?",
        answers: &[
            (
                "Tekrar gönder",
                "İlk istek hâlâ çalışıyor olabilir. Aynı işi iki kez başlatmamak için önce teslim durumunu kontrol et.",
            ),
            (
                "Teslimi incele",
                "Kurtarmadan sohbeti aç. Uzak görevleri ve son yanıtı kontrol et. Yalnızca gerekirse sırayı sürdür.",
            ),
        ],
        command: "/recovery",
    },
    Lesson {
        title: "Bağlam bütçesi",
        keywords: "xray file token budget dosya maliyet cost cache",
        question: "8 KB not ve 2 KB mesaj hazırladın. Daha fazla yer açmak için hangisini kısaltırsın?",
        answers: &[
            (
                "Notu yarıya indir",
                "4 KB kazanırsın. Göndermeden önce /xray ile dosya paylarını ve tekrarları kontrol et.",
            ),
            (
                "Mesajı yarıya indir",
                "1 KB kazanırsın. Uzun nottan yalnızca ilgili satırları seçmek daha çok alan açar.",
            ),
        ],
        command: "/xray",
    },
    Lesson {
        title: "Seçici geri alma",
        keywords: "history time machine selective undo git restore",
        question: "İki ajan aynı dosyayı düzenledi. Önceki değişikliği nasıl incelemek istersin?",
        answers: &[
            (
                "Önizle",
                "Kayıtlı noktadan farkı önizle. Çakışma varsa uygulamadan önce satırları karşılaştır.",
            ),
            (
                "Ayrı klasör",
                "Geri dönüş noktaları açıksa kayıtlı noktayı ayrı klasöre çıkar. Çalışma dizinin olduğu gibi kalır.",
            ),
        ],
        command: "/historypoints",
    },
];

pub(in crate::suite) fn results(filter: &str) -> Vec<usize> {
    LESSONS
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.matches(filter).then_some(i))
        .collect()
}
