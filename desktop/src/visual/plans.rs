//! Pictures of how freely an assistant may work, and of a plan it wrote.
use super::{
    desk::home,
    showcase::{Scene, scene},
    stories::{Said, begin, finish, tell},
};
use crate::{
    app::{App, Menu, Msg},
    composer::{Rights, modes},
    story::proposal::Act,
    worker::Output,
};
use huddlemux_core::{connection::Connection, mode::Mode, stream::Event};
use iced::Task;

const PLAN: &str = "# Takip sorgularına önbellek ekle

Aynı takip numarası bir dakika içinde ortalama dört kez soruluyor. Yanıtı kısa süre saklamak sunucu yükünü azaltır.

## Adımlar

1. `src/onbellek.py` dosyasına süreli bir önbellek yaz. Kayıtlar 60 saniye geçerli olsun, en fazla 5.000 numara tutulsun.
2. `src/takip.py` içindeki `getir` önce önbelleğe baksın, bulamazsa veritabanına gitsin.
3. Durum değiştiğinde kaydı sil, böylece “Teslim edildi” hemen görünür.
4. Süre dolması, sınırın aşılması ve kopan bağlantı için test yaz.

## Karar vermen gereken

- Süreyi 60 saniye seçtim. Daha uzun olursa durum geç güncellenir.
- Önbellek tek süreçte tutuluyor. Birden çok sunucu varsa Redis gerekir.

```python
class Onbellek:
    def __init__(self, omur: float = 60.0, sinir: int = 5000):
        self.omur = omur
        self.sinir = sinir
```
";

fn chat(app: &mut App, connection: Connection) {
    home(app);
    app.menu = None;
    let t = app.tab();
    t.chat.connection = connection;
    t.state.model = super::showcase::model(connection).into();
    t.rights = Rights::default();
    t.busy = false;
}
fn plan(app: &mut App) {
    let plan = Event::Proposal(PLAN.into());
    app.tab().apply_output(Output::Notice(plan))
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-mode-menu", |app| {
        chat(app, Connection::Claude);
        app.update(Msg::Menu(Menu::Mode))
    }),
    scene("show-detail-menu", |app| {
        app.update(Msg::Menu(Menu::Detail))
    }),
    scene("show-mode-full", |app| {
        chat(app, Connection::Codex);
        app.update(modes::Act::Pick(Mode::Full).into())
    }),
    scene("show-mode-on", |app| {
        chat(app, Connection::Codex);
        let _ = app.update(modes::Act::Plan.into());
        app.update(modes::Act::Pick(Mode::Edits).into())
    }),
    scene("show-mode-told", |app| {
        chat(app, Connection::Claude);
        let _ = app.update(modes::Act::Pick(Mode::Auto).into());
        app.tab().arm();
        app.tab().mode_told(Some(Mode::Ask));
        Task::none()
    }),
    scene("show-plan-wait", |app| {
        chat(app, Connection::Claude);
        let _ = app.update(modes::Act::Plan.into());
        begin(app, "Takip sorguları yavaş. Önbellek eklemeyi planla.", 64);
        tell(
            app,
            &[
                Said::Step(["read", "src/takip.py", "", "", ""], None, 40),
                Said::Step(["read", "src/depo.py", "", "", ""], None, 35),
                Said::Text("Planı hazırladım. Uygulamadan önce iki kararı sana bıraktım."),
            ],
        );
        plan(app);
        finish(app);
        Task::none()
    }),
    scene("show-plan-done", |app| {
        begin(app, "Planı uygula.", 212);
        tell(
            app,
            &[
                Said::Step(["edit", "src/onbellek.py", "", "", ""], None, 40),
                Said::Text("Önbellek eklendi, 17 testin hepsi geçti."),
            ],
        );
        finish(app);
        app.tab().rights = Rights::default();
        Task::none()
    }),
    scene("show-plan-again", |app| {
        let docs = &app.current().docs;
        let at = docs.iter().position(|d| d.proposal().is_some());
        at.map_or_else(Task::none, |i| app.update(Act::Fold(i).into()))
    }),
];
