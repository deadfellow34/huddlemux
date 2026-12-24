//! Pictures of the forms that open over a chat.
use super::{
    desk::home,
    showcase::{Scene, scene},
};
use crate::{
    app::{App, Doc, Msg, Popup},
    side,
    transfer::Act,
};
use huddlemux_core::connection::Connection;
use iced::{
    Task,
    widget::text_editor::{Action, Edit},
};

/// A conversation with something of everything the form has to deal with.
fn talk(app: &mut App) {
    home(app);
    app.menu = None;
    let t = app.tab();
    t.busy = false;
    t.transfer = None;
    t.chat.connection = Connection::Codex;
    t.docs.clear();
    t.reflow();
    for n in 0..18 {
        let (ask, answer) = match n % 6 {
            0 => (
                "Kargo takip sorgusu bazen boş dönüyor. Nedenini bulup düzeltir misin?",
                "Neden, her sorguda yeni bir bağlantı açılması. Sunucu yoğunken yeni bağlantı üç saniyede kurulamıyor.\n\nBağlantıları havuzda tutan `src/havuz.py` dosyasını ekledim ve iki ekranı ona taşıdım. Testlerin hepsi geçiyor.",
            ),
            1 => (
                "Havuz boyutunu nereden değiştiririm?",
                "Ortam değişkeninden: `HAVUZ_BOYU=16`. Verilmezse 8 kullanılır.",
            ),
            2 => (
                "Bunu README’ye de yaz.",
                "README’nin **Ayarlar** bölümüne ekledim.",
            ),
            3 => (
                "Canlı sunucunun adresi https://kargo.ornek.invalid, oradan dene.",
                "Denedim, yanıt 240 ms sürdü.",
            ),
            4 => (
                "Zaman aşımı üç saniye olsun, daha uzun beklemesin.",
                "Zaman aşımını `src/takip.py` içinde üç saniyeye indirdim. Süre dolunca kullanıcı “Şu an yanıt alınamıyor” yazısını görür, sorgu bir kez daha denenir.",
            ),
            _ => ("Teşekkürler, şimdilik bu kadar.", "Rica ederim."),
        };
        t.add_doc(Doc::new(true, ask.into()));
        t.add_doc(Doc::new(false, answer.into()))
    }
}
fn act(app: &mut App, act: Act) -> Task<Msg> {
    let id = app.current().id;
    app.update(Msg::Transfer(id, act))
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-switch", |app| {
        talk(app);
        let _ = app.update(Msg::Switch(Connection::Claude));
        for i in [1, 4, 5] {
            let _ = act(app, Act::Toggle(i));
        }
        Task::none()
    }),
    scene("show-switch-text", |app| act(app, Act::Exact(true))),
    scene("show-switch-paid", |app| {
        let _ = app.update(Msg::Escape);
        app.update(Msg::Switch(Connection::OpenAI))
    }),
    scene("show-switched", |app| act(app, Act::Go(true))),
    scene("show-message-menu", |app| {
        talk(app);
        let last = app.current().docs.len() - 1;
        let show = app.update(Msg::Latest);
        show.chain(app.update(Msg::Popup(Some(Popup::Message(last)))))
    }),
    scene("show-message-menu-own", |app| {
        let last = app.current().docs.len() - 1;
        app.update(Msg::Popup(Some(Popup::Message(last - 3))))
    }),
    scene("show-side", |app| {
        let _ = app.update(side::Act::Open(Some(9)).into());
        let words = "Bir kez daha denemek yerine doğrudan hata göstersek ne kaybederiz?";
        let words = std::sync::Arc::new(words.to_owned());
        app.update(side::Act::Text(Action::Edit(Edit::Paste(words))).into())
    }),
    scene("show-side-api", |app| {
        let _ = app.update(side::Act::Api(true).into());
        let more = std::sync::Arc::new(" password=1".to_owned());
        let _ = app.update(side::Act::Text(Action::Edit(Edit::Paste(more))).into());
        app.update(side::Act::Ask.into())
    }),
    scene("show-side-bare", |app| {
        let _ = app.update(Msg::Escape);
        app.update(side::Act::Open(None).into())
    }),
];
