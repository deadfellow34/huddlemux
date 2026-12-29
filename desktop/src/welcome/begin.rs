//! What a new chat begins with: the assistant with its model, and how freely it may work.
//! The rows for the models are those of Settings → Sohbet.
use super::frame::{Choice, choices, rows};
use crate::{
    app::App,
    composer::{begin::FIXABLE, effort_name, modes},
    dialog::Dialog,
    kit::{Look, notice, press},
    preferences::{MODES, mode_about, unknowing},
    theme::Ink,
    view::{El, glyph, short_name, small},
};
use huddlemux_core::mode::Mode;
use iced::widget::{column, row};

pub(super) fn view_model(a: &App, c: Ink) -> El<'_> {
    let fixed = a.prefs.begin.fixed;
    let one = |on: bool, sign, title, words: &str| Choice {
        on: fixed == on,
        sign,
        title,
        badge: None,
        words: words.into(),
        loud: false,
        msg: a.prefs.fix(on).into(),
    };
    let how = [
        one(
            false,
            "clock",
            "Son kullandığımla",
            "En son hangi asistanı, modeli ve çabayı kullandıysan. SSH sohbetlerinde modeli asistan seçer.",
        ),
        one(
            true,
            "pin",
            "Hep aynısıyla",
            "Her yeni sohbet aşağıda seçtiklerinle başlar, SSH ile açtıkların da.",
        ),
    ];
    let own = fixed.then(|| rows(a.begin_fixed(c).into_iter().map(Some), c));
    let much = "Asistan konuşmanın ne kadarını aklında tutsun? Büyük boyutta her mesaj daha çok kota harcar.";
    let size = column![small(much, c.muted), rows(a.usual_sizes(c), c)].spacing(8);
    column![choices(how, c), own, size].spacing(14).into()
}
pub(super) fn said_model(a: &App) -> String {
    let begin = &a.prefs.begin;
    if !begin.fixed {
        return "Son kullandığım".into();
    }
    let Some(conn) = begin.partner() else {
        return "Hep aynısı".into();
    };
    let (model, effort) = begin.choice(conn);
    let model = model.map(crate::titles::model);
    let effort = effort.map(|level| crate::lang::say(&effort_name(level)).into_owned());
    let known = FIXABLE.contains(&conn).then_some([model, effort]);
    let parts = known.into_iter().flatten().flatten();
    let all = std::iter::once(short_name(conn).to_owned()).chain(parts);
    all.collect::<Vec<_>>().join(" · ")
}

pub(super) fn view_mode(a: &App, c: Ink) -> El<'_> {
    let now = a.prefs.begin.mode;
    let all = MODES.map(|mode| Choice {
        on: mode == now,
        sign: modes::sign(mode),
        title: mode.label(),
        badge: (mode == Mode::Auto).then_some("Önerilen"),
        words: mode_about(mode).into(),
        loud: mode == Mode::Full,
        msg: a.begin_mode_msg(mode),
    });
    let others = unknowing(a, now);
    let note = (!others.is_empty()).then(|| {
        let names: Vec<_> = others.into_iter().map(short_name).collect();
        let words = format!(
            "“{}” şu asistanlarda yok, onlar kendi ayarlarıyla başlar: {}",
            now.label(),
            names.join(", ")
        );
        small(words, c.muted)
    });
    column![choices(all, c), note].spacing(12).into()
}
pub(super) fn said_mode(a: &App) -> String {
    a.prefs.begin.mode.label().into()
}

impl App {
    /// The question before every new chat gets full access.
    pub(crate) fn begin_full_card(&self, c: Ink) -> El<'_> {
        let what = "Asistan yeni sohbetlerde neredeyse hiçbir adımı sana sormaz. Projenin dışındakiler dahil her dosyayı değiştirebilir, her komutu çalıştırabilir ve internete bağlanabilir. Bu bilgisayarda ve SSH ile bağlandıklarında geçerlidir.";
        let what = crate::lang::text(what)
            .size(13.5)
            .line_height(1.5)
            .color(c.fg);
        let once =
            "Huddlemux her açıldığında, her bilgisayarda ilk mesajından önce bir kez daha sorulur.";
        let answer = |yes| crate::app::Msg::from(super::Act::Full(Some(yes)));
        let dialog = Dialog {
            sign: glyph("unlock", c.gold, 18.),
            title: "Yeni sohbetler tam yetkiyle mi başlasın?".into(),
            body: column![
                what,
                notice("warn", c.gold, "Emin değilsen “Otomatik”i seç.", c),
                small(once, c.muted)
            ],
            bar: row![
                press("Vazgeç", Look::Outline, Some(answer(false))),
                press("Tam yetkiyle başlat", Look::Danger, Some(answer(true)))
            ],
            width: 480.,
            leave: answer(false),
        };
        self.dialog(dialog, c)
    }
}
