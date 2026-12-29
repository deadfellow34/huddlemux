//! Pictures of the message that is put into clear words, and of the words that could come
//! next. Never compiled into the shipped app.
use super::*;
use crate::visual::{
    desk::home,
    showcase::{Scene, scene},
};
use huddlemux_core::connection::Connection;

const HASTY: &str = "ya su @src/takip/havuz.py deki baglanti hatasina bi bak dun aksamdan beri dusuyo galiba, POOL_SIZE i de artir testleride calistir";
const CLEAR: &str = "@src/takip/havuz.py içindeki bağlantı hatasına bak. Galiba dün akşamdan beri düşüyor. POOL_SIZE değerini de artır ve testleri de çalıştır.";
const SHORT: &str = "Takipteki bağlantı hatasına bak. Galiba dün akşamdan beri düşüyor. Havuzu da büyüt ve testleri de çalıştır.";

fn typed(app: &mut App, words: &str) {
    home(app);
    (app.menu, app.toast, app.popup) = (None, None, None);
    let t = app.tab();
    t.chat.connection = Connection::Claude;
    (t.busy, t.followups) = (false, Default::default());
    t.draft = Content::with_text(words);
}
/// The assistant has brought this.
fn brought(app: &mut App, new: &str) -> Task<Msg> {
    typed(app, HASTY);
    let id = app.current().id;
    let wait = Wait {
        n: 1,
        stop: Default::default(),
        _line: mpsc::channel().0,
    };
    app.extra.tidy.insert(id, Desk::Runs(wait));
    app.update(Act::Told(id, 1, HASTY.into(), Ok(new.into())).into())
}
pub(crate) const SCENES: &[Scene] = &[
    scene("show-tidy-button", |app| {
        typed(app, HASTY);
        focus()
    }),
    scene("show-tidy", |app| brought(app, CLEAR)),
    scene("show-tidy-lost", |app| brought(app, SHORT)),
    scene("show-tidy-taken", |app| {
        let _ = brought(app, CLEAR);
        app.update(Act::Take.into())
    }),
    scene("show-next", |app| {
        typed(app, "");
        app.extra.tidy.clear();
        let words = "Havuz boyutunu ayar dosyasından okuyacak şekilde değiştir";
        app.tab().next_told(words);
        focus()
    }),
];
