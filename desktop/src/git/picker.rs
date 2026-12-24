//! The changed lines, of which some go to an API with a question. They are
//! chosen like the lines for a note.
use crate::lang::text;
use crate::{
    along::{self, Noting},
    app::Msg,
    diff::{self, File},
    kit::{Look, press, scroll},
    platform::Prefs,
    theme::{Ink, surface},
    view::{El, line, small, to_name},
};
use huddlemux_core::{connection::Connection, git::opinion::Selection, model::Provider};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    widget::{Column, column, container, row},
};

const LEFT: f32 = 14.;

pub(super) fn picker<'a>(
    s: &'a Selection,
    noting: (Option<&'a Noting>, &Prefs),
    room: f32,
    c: Ink,
) -> El<'a> {
    let mut list = Column::new().push(about(s, c));
    let mut from = 0;
    for own in s.lines.chunk_by(|a, b| a.path == b.path) {
        let path = &own[0].path;
        let name = container(diff::name(path, c))
            .center_y(34)
            .width(Fill)
            .padding([0., LEFT])
            .style(move |_| surface(c.active.scale_alpha(0.45), Color::TRANSPARENT, 0.));
        let lines = own.iter();
        let lines = lines.map(|l| (l.side, l.number.try_into().unwrap_or(u32::MAX), &*l.body));
        let file = File::changed(path, lines);
        let first = from;
        let notes =
            |_: &File, page: &diff::Page| Some(along::between((s, first), noting, page, room, c));
        let look = diff::Look {
            wrap: true,
            notes: Some(&notes),
            ..diff::Look::new(room)
        };
        list = list.push(column![name, diff::body(&file, look, c)]);
        from += own.len()
    }
    let words = match s.notes.len() {
        0 => "Sormak istediğin satırları yanlarındaki + ile seç.".to_owned(),
        n => format!("{n} satır seçildi"),
    };
    let ready = (!s.notes.is_empty()).then_some(Msg::ReviewPreview);
    let bar = row![
        container(small(words, c.muted)).width(Fill),
        press("Gönderilecek metni göster", Look::Primary, ready)
    ]
    .spacing(10)
    .align_y(Center);
    let list = list.width(Fill).padding(Padding::ZERO.bottom(12));
    column![
        scroll(list).height(Fill),
        line(c),
        container(bar).padding([10, 14])
    ]
    .into()
}
/// Where the lines go and what that costs.
fn about<'a>(s: &Selection, c: Ink) -> El<'a> {
    let conn = match s.provider {
        Provider::Codex => Connection::Codex,
        _ => Connection::Claude,
    };
    let far = if s.ticket.is_some() {
        "Uzak bilgisayardaki "
    } else {
        ""
    };
    let about = format!(
        "Yalnızca seçtiğin satırlar ve notların {} gider. {far}{} anahtarının hesabı kullanılır, aboneliğinden ayrı ücretlendirilir. Göndermeden önce metnin tamamını görürsün.",
        to_name(conn),
        s.provider.key()
    );
    let about = text(about).size(13).line_height(1.45).color(c.fg);
    let skipped = (s.skipped > 0).then(|| {
        let words = format!(
            "{} dosya listede yok: yeni, taşınan, silinen, ikili ve gizli dosyaların satırları seçilemez.",
            s.skipped
        );
        small(words, c.muted)
    });
    column![about, skipped].spacing(6).padding([12, 14]).into()
}
