//! What `huddlemux.toml` of the project sets.
use super::prelude::*;
use huddlemux_core::profile::ProjectProfile;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn profile_page(&self, c: Ink) -> Page<'_> {
        let key = self.profile_key();
        let page = |body| Page::new(body).refresh(Act::ProfileLoad, false);
        let Some(profile) = self.extra.suite.profiles.get(&key) else {
            return page(column![waits("Proje profili okunuyor…", c)]);
        };
        if !profile.present {
            let words = "Bu projenin henüz profili yok. Bir huddlemux.toml dosyası, asistanı, çabayı ve test komutunu proje için sabitler.";
            let make = Some(Act::ProfileInit.into());
            let make = press("huddlemux.toml oluştur", Look::Primary, make);
            return page(column![nothing("settings", words, Some(make), c)]);
        }
        let trusted = self.trusts_profile(&key);
        let apply = Some(Act::ProfileApply.into());
        page(column![
            defaults(profile, c),
            hooks(profile, trusted, c),
            orders(profile, c)
        ])
        .action(press("Bu sohbete uygula", Look::Primary, apply))
    }
}
/// The words of the file, as the rest of the window calls them.
fn mode_name(word: &str) -> String {
    let known = huddlemux_core::mode::Mode::picked(word);
    known.map_or_else(
        || word.to_owned(),
        |mode| crate::lang::say(mode.label()).into_owned(),
    )
}
fn effort(word: &str) -> String {
    let name = crate::composer::menu::effort_name(word);
    crate::lang::say(&name).into_owned()
}
fn defaults<'a>(p: &ProjectProfile, c: Ink) -> El<'a> {
    let mode = match p.held_mode.is_empty() {
        true => fact("İzinler", mode_name(&p.mode), c),
        false => {
            let words = "Bu izni bir dosya açamaz. Mesaj kutusundan kendin seç.";
            let mode = Item::new("İzinler").note(words, c);
            mode.state(p.held_mode.clone(), c.gold).view(c)
        }
    };
    part(
        "Varsayılanlar",
        None,
        [
            fact("Asistan", agent(&p.assistant), c),
            fact("Model", &p.model, c),
            fact("Çaba", effort(&p.effort), c),
            mode,
            command("Test komutu", &p.verify, c),
        ],
        c,
    )
}
/// The commands that the project wants to run by itself.
fn hooks<'a>(p: &ProjectProfile, trusted: bool, c: Ink) -> Option<El<'a>> {
    let all = [
        ("Yanıt bitince", &p.on_turn_done),
        ("Hata olunca", &p.on_error),
        ("Dosya yedeği alınınca", &p.on_checkpoint),
    ];
    let set = all.into_iter().filter(|(_, line)| !line.trim().is_empty());
    let set: Vec<_> = set.map(|(name, line)| command(name, line, c)).collect();
    if set.is_empty() {
        return None;
    }
    let trust = setting(
        "Bu komutlar kendiliğinden çalışsın",
        "Yalnızca bu komutları tanıyorsan aç. Dosya değişirse yeniden sorulur.",
        switch(trusted, Act::ProfileTrustHooks(!trusted).into(), c),
        c,
    );
    let rows = std::iter::once(trust).chain(set);
    Some(part("Projenin kendi komutları", None, rows, c))
}
/// What the assistants may run without a question, and what never.
fn orders<'a>(p: &ProjectProfile, c: Ink) -> Option<El<'a>> {
    if p.allow.is_empty() && p.deny.is_empty() {
        return None;
    }
    let set = |on| Some(Act::ProfileRules(on).into());
    let agree = setting(
        "Projenin komut izinleri",
        "Onaylarsan bu bilgisayarda bu proje için geçerli olurlar.",
        row![
            press_small("Onayı kaldır", Look::Plain, set(false)),
            press_small("Onayla", Look::Outline, set(true))
        ]
        .spacing(6),
        c,
    );
    let rows = [
        agree,
        command("Sorulmadan çalışır", p.allow.join(", "), c),
        command("Hiç çalışmaz", p.deny.join(", "), c),
    ];
    Some(part("Komut izinleri", None, rows, c))
}
