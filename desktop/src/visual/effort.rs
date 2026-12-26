//! HUDDLEMUX_CASE=effort-menu: the effort menu of a Claude Code chat, which has
//! ultracode beside the levels, and of a Codex chat on gpt-6.3-astra, which lists
//! persistent, first on the empty page and then in a conversation, where the
//! composer sits at the bottom. HOME is empty, so the levels come from the fixed lists
//! Ortak uses before Codex writes its model cache. Never compiled into the
//! shipped app.
use super::shot;
use crate::app::{App, Doc, Menu, Msg};
use huddlemux_core::connection::Connection;
use iced::Task;

fn check(app: &App, name: &str, want: &str, absent: &str) {
    let rows: Vec<String> = app
        .picker()
        .unwrap()
        .into_iter()
        .map(|row| row.id().to_owned())
        .collect();
    println!("effort: {name} rows={rows:?}");
    assert!(rows.iter().any(|r| r == want), "{rows:?}");
    assert!(!rows.iter().any(|r| r == absent), "{rows:?}");
}

pub fn run(app: &mut App) -> Task<Msg> {
    // A window that is still settling closes the menu.
    if matches!(app.visual.stage, 1 | 3 | 5 | 8) && app.menu.is_none() {
        return app.update(Msg::Menu(Menu::Effort));
    }
    let msg = match app.visual.stage {
        0 => {
            let t = app.tab();
            t.chat.connection = Connection::Claude;
            t.chat.model = Some("opus".into());
            Msg::Menu(Menu::Effort)
        }
        1 => {
            check(app, "effort-claude", "ultracode", "persistent");
            return shot(app, "effort-claude");
        }
        2 => {
            let _ = app.update(Msg::Pick("effort".into(), "high+ultracode".into()));
            Msg::Menu(Menu::Effort)
        }
        3 => {
            check(app, "effort-claude-both", "low+ultracode", "persistent");
            return shot(app, "effort-claude-both");
        }
        4 => {
            let _ = app.update(Msg::Escape);
            let t = app.tab();
            t.chat.connection = Connection::Codex;
            t.chat.effort = None;
            t.chat.model = Some("gpt-6.3-astra".into());
            Msg::Menu(Menu::Effort)
        }
        5 => {
            check(app, "effort-astra", "persistent", "ultracode");
            return shot(app, "effort-astra");
        }
        6 => {
            let _ = app.update(Msg::Escape);
            let t = app.tab();
            t.title = "Çaba seçimi".into();
            t.add_doc(Doc::new(true, "Bu değişikliği uzun uzun düşün.".into()));
            t.add_doc(Doc::new(
                false,
                "Tamam, en uzun akıl yürütmeyle bakacağım.".into(),
            ));
            app.visual.stage += 1;
            return Task::none();
        }
        // One tick so the composer is laid out at the bottom before the menu.
        7 => Msg::Menu(Menu::Effort),
        8 => {
            check(app, "effort-astra-chat", "persistent", "ultracode");
            return shot(app, "effort-astra-chat");
        }
        _ => return app.update(Msg::Quit),
    };
    app.visual.stage += 1;
    app.update(msg)
}
