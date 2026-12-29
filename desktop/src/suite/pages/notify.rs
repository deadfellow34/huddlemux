//! Messages that go out to Telegram, Discord or an address of one's own.
use super::prelude::*;
use iced::widget::column;

impl App {
    pub(in crate::suite) fn notify_page(&self, c: Ink) -> Page<'_> {
        let hook = &self.extra.suite.hook;
        let kinds = [
            ("Telegram", "telegram"),
            ("Discord", "discord"),
            ("Kendi adresim", "webhook"),
        ];
        let kinds = kinds.map(|(title, kind)| {
            let pick = Act::HookKind(kind.into()).into();
            (title, hook.kind == kind, pick)
        });
        let to = setting(
            "Nereye gönderilsin",
            "Bildirimde sohbetin adı ve yanıtın ilk satırları olur.",
            segmented(kinds, c),
            c,
        );
        let on = setting(
            "Bildirimleri gönder",
            "",
            switch(hook.enabled, Act::HookEnabled(!hook.enabled).into(), c),
            c,
        );
        let when = |title: &'static str, on: bool, which| {
            let turn = Act::HookTrigger(which, !on).into();
            setting(title, "", switch(on, turn, c), c)
        };
        let whens = [
            when("Yanıt bitince", hook.on_done, 0),
            when("Hata olunca", hook.on_error, 1),
            when("İzin beklenince", hook.on_approval, 2),
        ];
        let test =
            (hook.configured() && !self.extra.suite.hook_testing).then(|| Act::HookTest.into());
        let save = Some(Act::HookSave.into());
        Page::new(column![
            rows([on, to], c),
            self.notify_fields(c),
            part("Ne zaman", None, whens, c)
        ])
        .action(press("Deneme gönder", Look::Raised, test))
        .action(press("Kaydet", Look::Primary, save))
    }
    fn notify_fields(&self, c: Ink) -> El<'_> {
        let hook = &self.extra.suite.hook;
        let steps = |words: &'static str| Some(hint(words, c));
        if hook.kind == "telegram" {
            let token = field("123456:ABC…", &hook.bot_token)
                .secure(!hook.bot_token.is_empty())
                .on_input(|s| Act::HookToken(s).into());
            let chat =
                field("Örnek: 987654321", &hook.chat_id).on_input(|s| Act::HookChatId(s).into());
            let words = "Telegram’da @BotFather’a /newbot yaz, verdiği anahtarı buraya yapıştır. Sohbet numarasını @userinfobot söyler.";
            let both = vec![
                labelled("Botun anahtarı", token, None, c),
                labelled("Sohbet numarası", chat, None, c),
            ];
            return form([Some(beside(self.tool_room(), both)), steps(words)], c);
        }
        let url = field("https://…", &hook.url).on_input(|s| Act::HookUrl(s).into());
        let (title, words) = match hook.kind.as_str() {
            "discord" => (
                "Discord webhook adresi",
                "Discord’da kanal ayarları, Entegrasyonlar, Webhook’lar bölümünden kopyala.",
            ),
            _ => (
                "Adres",
                "Bildirim bu https adresine JSON olarak gönderilir.",
            ),
        };
        form([Some(labelled(title, url, None, c)), steps(words)], c)
    }
}
