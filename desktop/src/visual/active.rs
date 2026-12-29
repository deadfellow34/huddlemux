//! Pictures of what waits for the user: the window of a computer with chats in every state,
//! the list of all windows, the projects of that computer, and the computer while it sleeps.
use super::showcase::{Scene, scene};
use crate::{
    app::{App, Msg, Page},
    ssh::{Access, Ui, message, page},
    stand::Stand,
    waiting,
};
use huddlemux_core::{model::Provider, time};
use iced::Task;
use serde_json::{Value, json};

const HOUR: i64 = 3600;

/// The chats of three projects. What goes on in them is told a second time: what was there
/// before the first look is no news.
fn told(news: bool) -> Value {
    let now = time::now();
    let row = |project: &str, id: &str, bin: &str, title: &str, age: i64, more: Value| {
        let mut row = json!({"project":project,"session":id,"provider":bin,"title":title,
            "model":"","last":now - age,"terminal":false});
        for (name, value) in more.as_object().into_iter().flatten().filter(|_| news) {
            row[name] = value.clone()
        }
        row
    };
    let agents = json!({"agents":10,"since":now - 420});
    let mut rows = vec![
        row(
            "proje",
            "m1",
            "claude",
            "Sepet toplamını düzelt",
            60,
            json!({"answered":now + 5}),
        ),
        row(
            "proje",
            "m2",
            "claude",
            "Ödeme adımını sadeleştir",
            90,
            agents,
        ),
        row(
            "kargo",
            "k1",
            "codex",
            "Kargo takip hatası",
            120,
            json!({"failed":now + 5}),
        ),
        row(
            "kargo",
            "k2",
            "claude",
            "Teslimat ekranı",
            26 * HOUR,
            json!({"waits":"permission","runs":true}),
        ),
        row(
            "not",
            "n1",
            "codex",
            "Haftalık rapor taslağı",
            2 * HOUR,
            json!({"runs":true,"since":now - 180}),
        ),
    ];
    let old = [
        "Test kapsamı",
        "Yedekleme planı",
        "Sürüm notları",
        "Stok uyarısı",
        "Arama hızı",
        "Fatura çıktısı",
        "Kur güncellemesi",
    ];
    for (i, title) in old.into_iter().enumerate() {
        let age = (30 + 24 * i as i64) * HOUR;
        rows.push(row(
            "kargo",
            &format!("o{i}"),
            "claude",
            title,
            age,
            json!({}),
        ))
    }
    json!({"projects":[
        {"id":"proje","dir":"/home/deniz/magaza"},
        {"id":"kargo","dir":"/home/deniz/projeler/kargo-takip"},
        {"id":"not","dir":"/home/deniz/notlar"}
    ],"rows":rows})
}
fn stage(app: &mut App) {
    app.close_popup();
    app.ssh_saved();
    if !app.is_far() {
        app.far("Ofis", "/home/deniz/magaza".into());
        app.ssh_alone(true)
    }
    // The chats that were open before belong to another window.
    app.far("Ofis", "/home/deniz/magaza".into());
    for link in app.ssh.links.values_mut() {
        link.write = true
    }
    app.ssh_alone(true);
    app.page = Page::Chat;
    for news in [false, true] {
        app.far_tells(
            json!({"version":"0.23.4","features":["chats"]}),
            Some(told(news)),
        )
    }
}
/// A chat of the window of this computer.
fn elsewhere() -> waiting::Row {
    waiting::Row {
        key: "tab:1".into(),
        chat: String::new(),
        stand: Stand::Waits,
        want: None,
        state: String::new(),
        agents: 0,
        since: None,
        title: "Kapıdaki yazıcıyı tanıt".into(),
        project: "ev-otomasyon".into(),
        place: String::new(),
        provider: Provider::Claude,
    }
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-active-list", |app| {
        stage(app);
        Task::none()
    }),
    scene("show-active-bell", |app| {
        stage(app);
        app.waiting_told(vec![elsewhere()]);
        app.update(waiting::Act::Bell.into())
    }),
    scene("show-active-hidden", |app| {
        stage(app);
        app.left = false;
        Task::none()
    }),
    scene("show-active-projects", |app| {
        stage(app);
        app.left = true;
        app.update(Msg::Projects)
    }),
    scene("show-active-small", |app| {
        stage(app);
        app.projects = false;
        app.update(crate::mini::Act::Seen(false, None).into())
    }),
    scene("show-active-asleep", |app| {
        let large = app.mini_ends();
        stage(app);
        app.projects = false;
        app.ssh.links.clear();
        let ofis = app.ssh.profiles[0].clone();
        let _ = app.update(message(Ui::Test(Some(ofis))));
        app.ssh_sleeps();
        app.page = Page::Remote;
        large
    }),
    scene("show-active-setting", |app| {
        stage(app);
        app.ssh_alone(false);
        app.update(page(Access::Connect))
    }),
];
