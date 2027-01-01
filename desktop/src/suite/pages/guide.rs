//! The guide: first steps, the layout, what was left unfinished, the versions, what is new.
use super::prelude::*;
use crate::{
    kit::{badge, radio, searching},
    lang::say,
    suite::guide::{
        Action, LESSONS, Layout, Page as Topic, event, reasons, release, results, skipped,
    },
    view::small,
};
use huddlemux_core::BUILD_VERSION;
use iced::widget::column;

const TOPICS: [Topic; 5] = [
    Topic::Learn,
    Topic::Layout,
    Topic::Recovery,
    Topic::Health,
    Topic::News,
];

impl App {
    pub(in crate::suite) fn guide_page_view(&self, c: Ink) -> Page<'_> {
        let s = &self.extra.suite.guide;
        if s.page == Topic::Learn && s.reads {
            return self.lesson(c);
        }
        let tabs = TOPICS.map(|topic| (topic.title(), topic == s.page, topic.message()));
        let page = match s.page {
            Topic::Learn => self.lessons(c),
            Topic::Layout => self.layouts(c),
            Topic::Recovery => self.unfinished(c),
            Topic::Health => self.versions(c),
            Topic::News => self.guide_news(c),
        };
        page.top(segmented(tabs, c))
    }

    fn lessons(&self, c: Ink) -> Page<'_> {
        let s = &self.extra.suite.guide;
        let search = field("Konu ara: kota, SSH, geri al…", &s.filter)
            .on_input(|words| event(Action::Search(words)));
        let found = results(&s.filter);
        let list = found.iter().map(|&i| {
            let lesson = &LESSONS[i];
            let done = self.prefs.guide.done[i];
            let (sign, tone) = if done {
                ("check", c.success)
            } else {
                ("info", c.muted)
            };
            Item::new(lesson.title)
                .sign(sign, tone)
                .note(lesson.question, c)
                .opens(event(Action::Lesson(i)))
                .view(c)
        });
        let list = match found.is_empty() {
            true => {
                let words = "Konu bulunamadı. Daha kısa bir sözcük dene.";
                nothing("search", words, None, c)
            }
            false => rows(list, c),
        };
        Page::new(column![searching(search, c), list])
    }
    /// One question, what each answer leads to, and the real place for it.
    fn lesson(&self, c: Ink) -> Page<'_> {
        let s = &self.extra.suite.guide;
        let lesson = &LESSONS[s.lesson];
        let question = crate::lang::text(lesson.question)
            .size(15)
            .line_height(1.45)
            .color(c.fg);
        let answers = lesson.answers.iter().enumerate();
        let answers =
            answers.map(|(i, (title, _))| (*title, s.choice == Some(i), event(Action::Choose(i))));
        let answer = s.choice.and_then(|i| lesson.answers.get(i));
        let answer = answer.map(|(_, words)| told("info", c.mint, *words, None, c));
        let steps = (lesson.command == "/recovery").then(|| {
            let steps = [
                "Bağlantı kesildiyse sohbetin üstündeki “Yeniden bağlan” düğmesini kullan.",
                "Geçmişi yenile ve son isteğini ara. Emin değilsen tekrar gönderme.",
            ];
            rows(steps.map(|words| small(words, c.fg)), c)
        });
        let words = "Bu bir alıştırma: hiçbir mesaj gönderilmez, hiçbir dosya değişmez.";
        let body = column![
            question,
            segmented(answers, c),
            answer,
            steps,
            hint(words, c)
        ];
        let found = results(&s.filter);
        let next = found
            .iter()
            .position(|&i| i == s.lesson)
            .map_or(0, |at| at + 1);
        let next = found.get(next).copied().filter(|_| found.len() > 1);
        let next =
            next.map(|i| press("Sonraki konu", Look::Raised, Some(event(Action::Lesson(i)))));
        let show = Some(event(Action::Show(lesson.command)));
        Page::new(body)
            .part(lesson.title, event(Action::Topics))
            .maybe(next)
            .action(press("Bana göster", Look::Primary, show))
    }

    fn layouts(&self, c: Ink) -> Page<'_> {
        let simple = self.prefs.simple;
        let looks = [
            ("Sade", simple, event(Action::Simple(true))),
            ("Uzman", !simple, event(Action::Simple(false))),
        ];
        let words = "Sade görünümde mesaj kutusunun çevresinde daha az düğme durur. Hepsine komutlarla yine ulaşırsın.";
        let look = setting("Arayüz", words, segmented(looks, c), c);
        let layouts = Layout::ALL.map(|layout| {
            let (title, words) = layout.info();
            let on = self.prefs.layout == Some(layout);
            let choose = Some(event(Action::Arrange(layout)));
            let choose = (!on).then(|| press_small("Uygula", Look::Outline, choose));
            let item = Item::new(title).lead(radio(on, c)).note(words, c);
            item.maybe(choose).view(c)
        });
        let order = self.extra.suite.guide.order;
        let order = order.unwrap_or_else(|| self.panel_tools());
        let order = order.into_iter().enumerate().map(|(i, tab)| {
            let first = Some(event(Action::First(tab)));
            let first = (i > 0).then(|| press_small("Öne al", Look::Outline, first));
            Item::new(tab.title()).maybe(first).view(c)
        });
        let words = "Kaydettiğinde panellerin genişliği, açık bölümler ve bu sıra yalnızca bu projede geçerli olur.";
        let body = column![
            rows([look], c),
            part("Düzen", None, layouts, c),
            part("Sağ paneldeki sekmelerin sırası", None, order, c),
            hint(words, c)
        ];
        let saved = self.workspace_saved();
        let reset = saved.then(|| event(Action::ResetLayout));
        Page::new(body)
            .maybe(reset.map(|reset| press("Sıfırla", Look::Raised, Some(reset))))
            .action(press(
                "Bu projeye kaydet",
                Look::Primary,
                Some(event(Action::SaveLayout)),
            ))
    }

    fn unfinished(&self, c: Ink) -> Page<'_> {
        let found = self.tabs.iter().filter_map(|tab| {
            let why = reasons(tab);
            let why = why.into_iter().map(say).collect::<Vec<_>>().join(" · ");
            let go = Some(event(Action::Focus(tab.id)));
            let label = if tab.pending.is_empty() {
                "Sohbete git"
            } else {
                "İsteği göster"
            };
            let item = Item::own(tab.title.clone())
                .sign("chat", c.muted)
                .own_note(why.clone(), c)
                .act(press_small(label, Look::Outline, go));
            (!why.is_empty()).then(|| item.view(c))
        });
        let found: Vec<_> = found.collect();
        let list = match found.is_empty() {
            true => {
                let words = "Yarım kalan bir şey yok. Kesilen yanıtlar, bekleyen mesajlar ve taslaklar burada toplanır.";
                nothing("check", words, None, c)
            }
            false => part("Açık sohbetlerde", None, found, c),
        };
        let words = "Bir mesajı yeniden göndermeden önce sohbetin geçmişine bak, belki ulaşmıştır.";
        let runs = self.can_open_runs().then(|| {
            let runs = Some(event(Action::Runs));
            press("Uzaktaki görevler", Look::Raised, runs)
        });
        Page::new(column![list, hint(words, c)]).maybe(runs)
    }

    /// Which Huddlemux runs here and on the other side, and what that one can do.
    fn versions(&self, c: Ink) -> Page<'_> {
        let state = &self.extra.suite.guide;
        let local = match (&state.local_cli, state.checking) {
            (_, true) => say("Bakılıyor…").into_owned(),
            (Some(Some(version)), _) => version.clone(),
            (Some(None), _) => say("Bulunamadı").into_owned(),
            (None, _) => "—".to_owned(),
        };
        let mine = [
            fact("Bu uygulama", BUILD_VERSION, c),
            fact("Terminaldeki huddlemux", local.clone(), c),
        ];
        let mut body = column![part("Bu bilgisayar", None, mine, c)];
        body = match self.ssh_link() {
            Some(link) => body.push(self.far_version(link, &local, c)),
            None => {
                let words = "Uzak bilgisayardaki sürümü görmek için bir SSH sohbeti aç.";
                body.push(nothing("server", words, None, c))
            }
        };
        let links = Some(event(Action::Show("/doctor")));
        Page::new(body)
            .refresh(event(Action::CheckCli), state.checking)
            .action(press("Bağlantıları aç", Look::Raised, links))
    }
    fn far_version<'a>(&'a self, link: &'a crate::ssh::Link, local: &str, c: Ink) -> El<'a> {
        let lost = link.pipe.closed() || self.current().ssh.as_ref().is_some_and(|s| s.lost);
        let state = match (lost, link.write) {
            (true, _) => "Bağlantı yok, son bilinenler",
            (_, true) => "Bağlı, yazma açık",
            _ => "Bağlı, salt okunur",
        };
        let speed = self.ssh_latency_ms().map(|ms| format!("{ms} ms"));
        let known = !link.version.is_empty();
        let facts = [
            fact("Durum", say(state), c),
            fact("Huddlemux", link.version.clone(), c),
            fact("Yanıt süresi", speed.unwrap_or_default(), c),
        ];
        let other = |version: &str| release(version) != release(&link.version);
        let apart = known && (other(BUILD_VERSION) || release(local).contains('.') && other(local));
        let apart = apart.then(|| {
            let words =
                "İki taraftaki sürümler farklı. Bir özellik çalışmazsa önce eski olanı güncelle.";
            told("info", c.gold, words, None, c)
        });
        let able = ABILITIES.map(|(flag, title)| {
            let (words, tone) = match link.knows(flag) {
                true => ("Var", c.success),
                false => ("Yok, güncelle", c.gold),
            };
            Item::new(title).state(words, tone).view(c)
        });
        column![
            part(link.profile.name.clone(), None, facts, c),
            apart,
            part("Uzak bilgisayarın desteklediği özellikler", None, able, c)
        ]
        .spacing(16)
        .into()
    }

    fn guide_news(&self, c: Ink) -> Page<'_> {
        let line = |(title, words, command): (&'static str, &'static str, &'static str)| {
            let show = event(Action::Show(command));
            Item::new(title).note(words, c).opens(show).view(c)
        };
        let version = badge(env!("CARGO_PKG_VERSION"), c.mint);
        let mut body = column![part("Bu sürümde dene", Some(version), NEWS.map(line), c)];
        let older: Vec<_> = skipped(&self.prefs.guide.since).collect();
        for (version, first, second) in older {
            let words = [first, second].map(|words| small(words, c.fg));
            body = body.push(part(version, None, words, c))
        }
        Page::new(body)
    }
}

const ABILITIES: [(&str, &str); 8] = [
    ("delivery-v1", "Mesajın ulaştığını doğrulama"),
    ("queue-claims-v1", "Sıradaki mesajları koruma"),
    ("queue-handoff-v1", "Sırayı başka asistana aktarma"),
    ("persistent-v1", "Pencere kapanınca devam eden sohbetler"),
    ("steer", "Süren yanıta mesaj ekleme"),
    (
        huddlemux_core::remote::bridge::STEER_IMAGES,
        "Süren yanıta görsel ekleme",
    ),
    ("history-v1", "Geri dönüş noktaları"),
    ("continuity-v1", "Cihazlar arası devam"),
];
const NEWS: [(&str, &str, &str); 5] = [
    (
        "Yarım kalanlar",
        "Kesilen yanıtlar, bekleyen taslaklar ve ulaşmayan mesajlar tek listede.",
        "/recovery",
    ),
    (
        "Pencere düzeni",
        "Dört hazır düzen, sade ve uzman görünüm.",
        "/layout",
    ),
    (
        "Bağlamda ne var",
        "Göndermeden önce neyin yer kapladığını gör.",
        "/xray",
    ),
    (
        "Asistan değiştir",
        "Değiştirirken bekleyen mesajların nerede kalacağını seç.",
        "/connect",
    ),
    ("Kullanım", "Alt ajanların ne harcadığını izle.", "/status"),
];
