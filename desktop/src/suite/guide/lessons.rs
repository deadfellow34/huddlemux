use super::*;
use iced::widget::column;

pub(super) struct Lesson {
    title: &'static str,
    keywords: &'static str,
    question: &'static str,
    pub(super) answers: &'static [(&'static str, &'static str)],
    pub(super) command: &'static str,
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

pub(super) const LESSONS: &[Lesson] = &[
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
                "Çalışan yanıta ilet. Sağlayıcı ne zaman işleyeceğine karar verir. Her araç arasında okunması garanti edilmez.",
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

pub(super) fn results(filter: &str) -> Vec<usize> {
    LESSONS
        .iter()
        .enumerate()
        .filter_map(|(i, l)| l.matches(filter).then_some(i))
        .collect()
}

impl App {
    pub(super) fn lessons(&self, c: Ink) -> Column<'_, Msg> {
        let s = &self.extra.suite.guide;
        let compact = self.height < 600.;
        let browse = !compact || s.topics || !LESSONS[s.lesson].matches(&s.filter);
        let mut body = column![
            compact.then(|| button(
                format!("{} · {}", say("Konular"), say(LESSONS[s.lesson].title)),
                browse,
                event(Action::Topics)
            )),
            browse.then(|| searching(
                field("Konu ara · kota, SSH, token…", &s.filter)
                    .on_input(|q| event(Action::Search(q))),
                c
            ))
        ]
        .spacing(if compact { 8 } else { 12 });
        let mut tabs = row![].spacing(6);
        let matches = results(&s.filter);
        for &i in &matches {
            let mark = if self.prefs.guide.done[i] { "✓ " } else { "" };
            let title = format!("{mark}{}", say(LESSONS[i].title));
            tabs = tabs.push(button(title, s.lesson == i, event(Action::Lesson(i))));
        }
        let Some(position) = matches.iter().position(|&i| i == s.lesson) else {
            return body.push(small(
                "Konu bulunamadı. Daha kısa bir sözcük dene.",
                c.muted,
            ));
        };
        if browse {
            body = body.push(tabs.wrap());
        }
        let l = &LESSONS[s.lesson];
        body = body
            .push(small(
                format!(
                    "{} / {} · {}",
                    position + 1,
                    matches.len(),
                    say("Örnek çalışma · Mesaj gönderilmez, dosyalar değişmez.")
                ),
                c.muted,
            ))
            .push(heading(l.question, c));
        let mut answers = row![].spacing(6);
        for (i, (label, _)) in l.answers.iter().enumerate() {
            answers = answers.push(button(
                *label,
                s.choice == Some(i),
                event(Action::Choose(i)),
            ));
        }
        body = body.push(answers.wrap());
        if let Some(i) = s.choice {
            body = body.push(small(l.answers[i].1, c.fg));
        }
        if l.command == "/recovery" {
            body = body
                .push(small("1. Bağlantı kesildiyse sohbetin üstündeki Yeniden bağlan düğmesini kullan.", c.muted))
                .push(small("2. Geçmişi yenile veya sıradaki Geçmişi incele ile son isteği ara. Emin değilsen tekrar gönderme.", c.muted));
        }
        body.push(small(
            "Gerçek araç açılır. Örnek yanıtın gönderilmez.",
            c.muted,
        ))
        .push(
            row![
                button(
                    format!("{} · {}", say("Bana göster"), l.command),
                    false,
                    event(Action::Show(l.command))
                ),
                (matches.len() > 1).then(|| button(
                    if position + 1 == matches.len() {
                        "Başa dön"
                    } else {
                        "Sonraki örnek"
                    },
                    true,
                    event(Action::Lesson(matches[(position + 1) % matches.len()]))
                ))
            ]
            .spacing(8)
            .wrap(),
        )
    }
}
