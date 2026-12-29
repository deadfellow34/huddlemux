//! Pictures of further accounts: their list in the settings, the menu of the models, and the
//! step under a message for which the quota was used up. Never compiled into the shipped app.
use super::*;
use crate::{
    app::{Menu, Page},
    visual::showcase::{Scene, scene},
};
use huddlemux_core::{allowance, json};

const CLAUDE: Provider = Provider::Claude;
const CODEX: Provider = Provider::Codex;

fn id(n: u8) -> Account {
    Account::parse(&format!("{n:016x}")).unwrap_or_default()
}
fn entry(p: Provider, n: u8, name: &str) -> Entry {
    Entry {
        provider: p,
        id: id(n),
        name: name.into(),
        made: i64::from(n),
        trouble: None,
    }
}
fn knows(app: &mut App) {
    app.diagnostics = crate::probes::Probes::sample("".as_ref(), time::now());
    let own = std::path::PathBuf::from("/Users/deniz/.huddlemux");
    app.extra.accounts.known = Some(Known {
        shelf: Some(Shelf::at(own, None, None)),
        all: vec![entry(CLAUDE, 1, "İş"), entry(CODEX, 2, "Kişisel")],
        trouble: String::new(),
        read: true,
    });
    app.extra.card = None;
    app.toast = None;
}
fn cards(owner: Owner, session: u32, week: u32) -> Vec<allowance::Card> {
    let now = time::now();
    let text = format!(
        r#"{{"rate_limits":{{"limits":[{{"kind":"session","percent":{session},"window_minutes":300,"resets_at":{}}},{{"kind":"weekly_all","percent":{week},"resets_at":{}}}]}}}}"#,
        now + 3 * 3600,
        now + 5 * time::DAY
    );
    let Some(limits) = json::parse(text.as_bytes()) else {
        return Vec::new();
    };
    let mut cards = allowance::claude_report(&limits, now);
    for card in &mut cards {
        (card.provider, card.whose) = owner;
        card.who = match owner.1.usual() {
            true => USUAL.into(),
            false => "İş".into(),
        }
    }
    cards
}
fn proof(found: Result<(), String>) -> Proof {
    let at = time::now() - 180;
    Proof { at, found }
}

pub(crate) const SCENES: &[Scene] = &[
    scene("show-accounts", |app| {
        knows(app);
        let own = &mut app.extra.accounts;
        let shares =
            "Talimatların, kuralların, becerilerin ve ayarların Varsayılan hesaptan gelir.";
        own.shares.insert((CLAUDE, id(1)), shares.into());
        own.proofs.insert((CODEX, id(2)), proof(Ok(())));
        own.shown = Some((CLAUDE, id(1)));
        let page = app.update(Msg::Page(Page::Connections));
        knows(app);
        page
    }),
    scene("show-accounts-end", |app| {
        knows(app);
        iced::widget::operation::snap_to_end(crate::preferences::PREFERENCES)
    }),
    scene("show-accounts-add", |app| {
        knows(app);
        let form = app.account_act(Act::Add);
        Task::batch([form, app.account_act(Act::Name("İş".into()))])
    }),
    scene("show-accounts-remove", |app| {
        knows(app);
        let _ = app.account_act(Act::Remove((CLAUDE, id(1))));
        let holds = Holds {
            chats: 42,
            bytes: 310 << 20,
        };
        app.account_act(Act::Held((CLAUDE, id(1)), holds))
    }),
    scene("show-accounts-offer", |app| {
        let _ = app.update(Msg::Page(Page::Chat));
        let full = crate::renewed::scenes::full(app);
        knows(app);
        app.asked.cards = cards((CLAUDE, id(1)), 12, 30);
        full
    }),
    Scene {
        name: "show-accounts-menu",
        setup: |app| {
            knows(app);
            app.update(Msg::Menu(Menu::Model))
        },
        ready: |app| app.menu.is_some(),
    },
    scene("show-accounts-moved", |app| {
        app.menu = None;
        let (tab, mut chat) = (app.current().id, app.current().chat.clone());
        chat.account = id(1);
        app.account_act(Act::Moved(tab, id(1), false, Ok(Some(Box::new(chat)))))
    }),
    scene("show-accounts-usage", |app| {
        let _ = app.update(Msg::Page(Page::Usage));
        knows(app);
        app.usage.report = crate::usage::sample_report(time::now(), 7);
        let mut all = cards((CLAUDE, Account::USUAL), 100, 61);
        all.extend(cards((CLAUDE, id(1)), 12, 30));
        app.usage.report.cards = all;
        app.usage.loading = false;
        app.usage.error.clear();
        Task::none()
    }),
];
