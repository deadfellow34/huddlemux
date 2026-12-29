//! The computers that were reached before: which are connected, and what can
//! be done with each.
use super::*;
use crate::{
    bleed::bleed,
    fit::fit,
    kit::{Look, empty, lamp, notice, press, sheet, tip},
    navigation::tool,
    preferences::pane,
    theme::Ink,
    view::{El, glyph, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding,
    widget::{column, container, row, tooltip},
};

const ABOUT: &str = "SSH ile bağlandığın bilgisayar kendi penceresinde açılır, bu pencere olduğu gibi kalır. Dosyalar, sohbetler ve asistan hesapları o bilgisayarda durur.";
const ROW: [f32; 2] = [10., 14.];

/// A name with a line about it below.
fn named<'a>(name: String, more: String, c: Ink) -> El<'a> {
    column![
        fit(name).size(14.).color(c.fg).width(Fill),
        fit(more).size(12.).color(c.muted).width(Fill)
    ]
    .spacing(2)
    .width(Fill)
    .into()
}
impl App {
    pub(super) fn computer_page(&self, c: Ink) -> El<'_> {
        let s = &self.ssh;
        let add = |look| press("Bilgisayar ekle", look, Some(page(Access::Ssh)));
        let error = (!s.error.is_empty()).then(|| notice("warn", c.red, s.error.as_str(), c));
        if s.profiles.is_empty() {
            let none = empty(
                "server",
                "Kayıtlı bilgisayar yok",
                ABOUT,
                Some(add(Look::Primary)),
                c,
            );
            return column![error, none].into();
        }
        let head = row![
            container(small(ABOUT, c.muted)).width(Fill),
            add(Look::Outline)
        ]
        .spacing(24)
        .align_y(Center);
        let rows = s.profiles.iter().map(|p| self.computer(p, c));
        let list = sheet(rows, Padding::from(ROW), c);
        let list = column![head, error, list, self.lasting_setting(c)].spacing(16);
        pane(list.padding(Padding::ZERO.bottom(24))).into()
    }
    fn computer<'a>(&'a self, p: &'a Profile, c: Ink) -> El<'a> {
        let s = &self.ssh;
        let id = p.id();
        let mut links = s.links.values();
        let link = links.find(|l| l.profile.id() == id && !l.pipe.closed());
        let sign = glyph("server", if link.is_some() { c.fg } else { c.muted }, 18.);
        let line = |words: El<'a>| row![sign, words].spacing(12).align_y(Center);
        if s.doubt.as_ref() == Some(&id) {
            let words = named(
                format!("“{}” unutulsun mu?", p.name),
                "Kayıt yalnızca burada silinir, uzak bilgisayarda hiçbir şey değişmez.".into(),
                c,
            );
            let yes = press("Unut", Look::Danger, Some(message(Ui::Forget(p.clone()))));
            let no = press("Vazgeç", Look::Outline, Some(message(Ui::Doubt(None))));
            return line(words)
                .push(row![no, yes].spacing(8).align_y(Center))
                .into();
        }
        let words = named(p.name.clone(), p.address(), c);
        if s.trying().as_ref() == Some(&id) {
            return line(words)
                .push(small("Bağlanıyor…", c.muted))
                .push(press("İptal", Look::Outline, Some(message(Ui::Abort))))
                .into();
        }
        let state = link.map(|l| {
            let hint = format!("{} projesi açık", folder(&l.dir));
            let state = row![lamp(c.success), small("Bağlı", c.success)].spacing(6);
            tip(state.align_y(Center), hint, tooltip::Position::Top)
        });
        let title = if link.is_some() { "Aç" } else { "Bağlan" };
        let open = press(
            title,
            Look::Outline,
            Some(message(Ui::Test(Some(p.clone())))),
        );
        let unfolded = s.unfolded.as_ref() == Some(&id);
        let (arrow, hint) = match unfolded {
            true => ("less", "Kapat"),
            false => ("down", "Diğer işlemler"),
        };
        let more = tool(arrow, hint, message(Ui::Unfold(id.clone())), c);
        let line = line(words).push(state).push(open).push(bleed(more, 6.));
        if !unfolded {
            return line.into();
        }
        let act = |title, look, ui| press(title, look, Some(message(ui)));
        let last = match link {
            Some(_) => act("Bağlantıyı kes", Look::Outline, Ui::Disconnect(id)),
            None => act("Unut", Look::Remove, Ui::Doubt(Some(id))),
        };
        let projects = Ui::Projects(p.clone());
        let acts = row![
            act("Başka bir proje aç", Look::Outline, projects),
            self.update_act(link),
            act("Düzenle", Look::Outline, Ui::Edit(p.clone())),
            last
        ];
        // Under the name, not under the sign.
        let kept = self.kept_rows(&p.id(), c);
        let acts = column![acts.spacing(8), kept].spacing(12);
        let acts = container(acts).padding(Padding::ZERO.left(30).bottom(4));
        column![line, acts].spacing(10).into()
    }
}
/// The name of a folder of another computer, whatever its system.
pub(super) fn folder(dir: &str) -> &str {
    let mut parts = dir.rsplit(['/', '\\']);
    parts.find(|name| !name.is_empty()).unwrap_or(dir)
}
