//! Pictures of the page about other computers: the saved ones, each step to
//! a new one, access with a code, and this computer while it is shared.
use super::showcase::{Scene, scene};
use crate::{
    app::{Msg, Page},
    share::{Rights, panel::Control},
    ssh::{Access, Step, Trouble, Ui, folders, install, message, page},
};
use iced::{Task, widget::text_editor::Content};
use serde_json::json;

fn control(v: Control) -> Msg {
    Msg::Peer(crate::remote::Ui::Browser(v))
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-settings-remote-empty", |app| {
        // What the scenes before this one left open.
        for t in &mut app.tabs {
            t.pending.clear()
        }
        app.ssh.profiles.clear();
        app.update(page(Access::Connect))
    }),
    scene("show-settings-remote", |app| {
        let here = app.active;
        app.far("Ofis", "/srv/proje".into());
        app.active = here;
        app.ssh_saved();
        app.update(page(Access::Connect))
    }),
    scene("show-settings-remote-unfolded", |app| {
        let id = app.ssh.profiles[1].id();
        app.update(message(Ui::Unfold(id)))
    }),
    scene("show-settings-remote-doubt", |app| {
        let id = app.ssh.profiles[1].id();
        app.update(message(Ui::Doubt(Some(id))))
    }),
    scene("show-settings-remote-trying", |app| {
        let _ = app.update(message(Ui::Doubt(None)));
        app.ssh_trying();
        Task::none()
    }),
    scene("show-settings-remote-add", |app| {
        app.ssh.abort();
        app.update(page(Access::Ssh))
    }),
    scene("show-settings-remote-add-wrong", |app| {
        for (i, words) in [(1, "ofis bilgisayarı"), (2, "deniz")] {
            let _ = app.update(message(Ui::Field(i, words.into())));
        }
        app.update(message(Ui::Next))
    }),
    scene("show-settings-remote-add-devices", |app| {
        let _ = app.update(message(Ui::Field(1, String::new())));
        app.ssh_devices();
        Task::none()
    }),
    scene("show-settings-remote-key", |app| {
        for (i, words) in [(1, "ofis.test-lab.ts.net"), (0, "Ofis masaüstü")] {
            let _ = app.update(message(Ui::Field(i, words.into())));
        }
        app.update(message(Ui::Next))
    }),
    scene("show-settings-remote-identity", |app| {
        app.ssh_failed(Trouble::Unknown);
        Task::none()
    }),
    scene("show-settings-remote-changed", |app| {
        app.ssh_failed(Trouble::Changed);
        Task::none()
    }),
    scene("show-settings-remote-moved", |app| {
        app.update(message(Ui::Moved))
    }),
    scene("show-settings-remote-project", |app| {
        app.ssh.error.clear();
        app.ssh_hello();
        Task::none()
    }),
    scene("show-settings-remote-edit", |app| {
        let ofis = app.ssh.profiles[0].clone();
        app.update(message(Ui::Edit(ofis)))
    }),
    scene("show-settings-remote-refused", |app| {
        let _ = app.update(page(Access::Connect));
        app.ssh_trying();
        app.ssh_failed(Trouble::Refused);
        Task::none()
    }),
    scene("show-settings-remote-code", |app| {
        let _ = app.update(page(Access::Code));
        let address = "https://pc.test-lab.ts.net:8743";
        let _ = app.update(Msg::Peer(crate::remote::Ui::Address(address.into())));
        app.update(Msg::Peer(crate::remote::Ui::Connect))
    }),
    scene("show-settings-remote-list", |app| {
        let _ = app.update(Msg::Peer(crate::remote::Ui::Code(String::new())));
        app.remote.fixture(false);
        Task::none()
    }),
    scene("show-settings-remote-chat", |app| {
        app.remote.fixture(true);
        Task::none()
    }),
    scene("show-settings-share", |app| {
        let _ = app.update(Msg::Peer(crate::remote::Ui::Disconnect));
        app.update(page(Access::Share))
    }),
    scene("show-settings-share-choose", |app| {
        app.share_offer();
        for t in app.tabs.iter().take(2) {
            app.remote.live.selected.push(t.id)
        }
        Task::none()
    }),
    scene("show-settings-share-open", |app| {
        app.share_open();
        Task::none()
    }),
    scene("show-settings-share-ask", |app| {
        app.share_ask("c41e07d2", "482913", 20);
        let watches = Rights::default();
        let writes = Rights {
            write: true,
            cancel: true,
            ..watches
        };
        app.share_device("a1b2c3d4", writes, 4);
        app.share_device("9f8e7d6c", watches, 700);
        Task::none()
    }),
    scene("show-share-flag", |app| app.update(Msg::Escape)),
    scene("show-settings-share-devices", |app| {
        let _ = app.update(page(Access::Share));
        let _ = app.update(control(Control::Decide("c41e07d2".into(), false)));
        app.update(control(Control::Device("a1b2c3d4".into())))
    }),
    scene("show-settings-share-change", |app| {
        app.update(control(Control::Change))
    }),
    scene("show-share-quit", |app| {
        let _ = app.update(control(Control::Change));
        let _ = app.update(Msg::Escape);
        app.update(Msg::Quit)
    }),
    scene("show-far-chat", |app| {
        app.ask_answer(false);
        app.remote.live.clear();
        let far = app.tabs.iter().position(|t| t.ssh.is_some());
        app.active = far.expect("the chat of the office");
        app.page = Page::Chat;
        Task::none()
    }),
    scene("show-far-read-only", |app| {
        for link in app.ssh.links.values_mut() {
            link.write = false
        }
        Task::none()
    }),
    // A terminal over there is at work, and a message waits for it.
    scene("show-far-held-shut", |app| {
        app.tab().terminal_works();
        app.tab().draft = Content::with_text("Bir de sipariş ekranındaki yazıları kontrol et");
        app.update(Msg::Send)
    }),
    scene("show-far-held", |app| {
        for link in app.ssh.links.values_mut() {
            link.write = true
        }
        Task::none()
    }),
    // The window that a computer has for itself, from the start to its chats.
    scene("show-far-window", |app| {
        for link in app.ssh.links.values_mut() {
            link.write = true
        }
        app.tab().leave_terminal();
        app.tab().held = None;
        app.ssh_alone(true);
        Task::none()
    }),
    scene("show-far-window-old", |app| {
        app.far_tells(json!({"version":"0.9.2"}), None);
        Task::none()
    }),
    scene("show-far-window-chats", |app| {
        app.far_others();
        Task::none()
    }),
    scene("show-far-window-menu", |app| app.update(Msg::Projects)),
    scene("show-far-window-opens", |app| {
        let _ = app.update(Msg::Projects);
        app.tabs.retain(|t| t.ssh.is_none());
        app.active = 0;
        app.ssh.links.clear();
        let ofis = app.ssh.profiles[0].clone();
        let _ = app.update(message(Ui::Test(Some(ofis))));
        Task::none()
    }),
    scene("show-far-window-identity", |app| {
        app.ssh_failed(Trouble::Unknown);
        Task::none()
    }),
    scene("show-far-window-project", |app| {
        app.ssh.error.clear();
        app.ssh_hello();
        Task::none()
    }),
    scene("show-far-window-look", |app| {
        app.ssh_closed(false);
        Task::none()
    }),
    scene("show-far-window-folders", |app| {
        app.ssh_closed(true);
        Task::none()
    }),
    scene("show-far-window-folders-ask", |app| {
        app.update(message(Ui::Folders(folders::Event::Ask(vec![
            "0000000000000001".into(),
        ]))))
    }),
    scene("show-far-window-folders-none", |app| {
        app.ssh_all_open();
        Task::none()
    }),
    scene("show-far-window-off", |app| {
        let _ = app.update(Msg::Escape);
        Task::none()
    }),
    scene("show-far-other-window", |app| {
        app.ssh_alone(false);
        let _ = app.update(page(Access::Connect));
        let home = app.ssh.profiles[1].clone();
        app.update(message(Ui::Test(Some(home))))
    }),
    // Huddlemux is put on the other computer from here.
    scene("show-far-install", |app| {
        let _ = app.update(page(Access::Connect));
        app.toast = None;
        app.install_stock();
        app.ssh_trying();
        app.ssh_failed(Trouble::Missing);
        Task::none()
    }),
    scene("show-far-install-hand", |app| {
        app.update(message(Ui::Install(install::Event::Hand)))
    }),
    scene("show-far-install-goes", |app| {
        let _ = app.update(message(Ui::Install(install::Event::Hand)));
        let _ = app.update(message(Ui::Install(install::Event::Go)));
        app.install_at(42);
        Task::none()
    }),
    scene("show-far-install-failed", |app| {
        app.install_ends(Err("Kopya yarım kaldı ve kullanılmadı. Yeniden dene."))
    }),
    scene("show-far-install-done", |app| {
        let _ = app.update(message(Ui::Install(install::Event::Go)));
        let _ = app.install_ends(Ok(""));
        Task::none()
    }),
    scene("show-far-install-bare", |app| {
        app.toast = None;
        app.ssh_closed(true);
        app.ssh.hello["projects"] = json!([]);
        Task::none()
    }),
    scene("show-far-install-first", |app| {
        app.ssh.hello = json!(null);
        app.ssh_failed(Trouble::Missing);
        let _ = app.update(message(Ui::Install(install::Event::Go)));
        let _ = app.install_ends(Ok("/usr/local/bin/huddlemux"));
        Task::none()
    }),
    scene("show-far-install-outdated", |app| {
        app.ssh_failed(Trouble::Outdated);
        Task::none()
    }),
    scene("show-far-install-project", |app| {
        let _ = app.update(message(Ui::Step(Step::Device)));
        app.ssh_hello();
        Task::none()
    }),
    scene("show-far-install-project-goes", |app| {
        let _ = app.update(message(Ui::Install(install::Event::Go)));
        app.install_at(67);
        Task::none()
    }),
    scene("show-far-install-ready", |app| {
        app.update(page(Access::Ssh))
    }),
    scene("show-far-install-key", |app| {
        for (i, words) in [(1, "ofis.test-lab.ts.net"), (2, "deniz")] {
            let _ = app.update(message(Ui::Field(i, words.into())));
        }
        app.update(message(Ui::Next))
    }),
    scene("show-far-install-identity", |app| {
        app.update(message(Ui::Next))
    }),
    scene("show-far-install-computers", |app| {
        let _ = app.update(page(Access::Connect));
        app.far_from("Ofis", "/srv/proje".into(), true);
        let id = app.ssh.profiles[0].id();
        app.update(message(Ui::Unfold(id)))
    }),
    scene("show-far-install-chats", |app| {
        app.page = Page::Chat;
        app.far_tells(json!({"version":"0.9.3"}), None);
        Task::none()
    }),
];
