//! The commits that led here.
use super::{
    Call, Repo, Side,
    list::{ROW, git_rows},
    sheet::hollow,
};
use crate::{
    app::{App, Msg},
    fit,
    kit::{badge, tip},
    layer::focusable,
    sidebar::order::when,
    theme::{Ink, control},
    view::{El, cut, glyph, small},
};
use huddlemux_core::{git::log::Entry, model::clean, time};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{button, column, container, row, space, tooltip},
};

impl App {
    pub(super) fn past<'a>(&'a self, repo: &'a Repo, c: Ink) -> El<'a> {
        if repo.bare {
            return hollow(
                "commit",
                "Liste çıktı olarak geldi.",
                "Commit’lerin içini görmek için o bilgisayardaki Huddlemux’u güncelle.",
                c,
            );
        }
        use crate::kit::{Look, field, press_small};
        let input = |i: usize, label: &str| {
            field(label, &repo.filters[i])
                .on_input(move |s| Call::Filter(i, s).into())
                .on_submit(Call::SearchPast.into())
                .size(12)
                .padding(5)
        };
        let search = column![
            row![input(0, "Yazar"), input(1, "YYYY-AA-GG")].spacing(4),
            row![input(2, "Dosya yolu"), input(3, "Dal")].spacing(4),
            row![
                input(4, "Commit SHA"),
                press_small("Ara", Look::Outline, Some(Call::SearchPast.into()))
            ]
            .spacing(4)
        ]
        .spacing(4)
        .padding(5);
        if repo.past.is_empty() {
            return column![search, small("Commit bulunamadı.", c.muted)].into();
        }
        let now = time::now();
        // The last row leads to older ones.
        let count = repo.past.len() + usize::from(!repo.past_ends);
        let list = git_rows(count, repo.offset, self.height, |i| {
            match repo.past.get(i) {
                Some(entry) => commit(repo, entry, now, c),
                None => older(c),
            }
        });
        column![search, space().height(6), list].into()
    }
}
pub(super) fn commit<'a>(repo: &Repo, entry: &Entry, now: i64, c: Ink) -> El<'a> {
    let on = matches!(&repo.side, Side::Commit(id) if *id == entry.id);
    let sign = if entry.unsent {
        let sign = glyph("push", c.gold, 14.);
        tip(sign, "Henüz gönderilmedi", tooltip::Position::Bottom)
    } else {
        glyph("commit", c.muted, 14.)
    };
    // Where the branch left the main one.
    let main = repo.whole().filter(|whole| whole.base == entry.id);
    let main = main.map(|whole| {
        let name = badge(cut(&clean(&whole.main), 18), c.muted);
        tip(name, "Bu dal buradan ayrıldı", tooltip::Position::Bottom)
    });
    let words = row![
        sign,
        fit::own(&entry.subject).size(13.).color(c.fg).width(Fill),
        main,
        small(when(entry.at, now), c.muted)
    ];
    let msg = Msg::from(Call::Commit(entry.id.clone()));
    let face = button(words.spacing(9).align_y(Center).height(Fill))
        .width(Fill)
        .height(ROW)
        .padding([0, 10])
        .style(move |t, s| control(t, s, on))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
fn older<'a>(c: Ink) -> El<'a> {
    let msg = Msg::from(Call::Older);
    let face = button(container(small("Daha eskiler", c.fg)).center(Fill))
        .width(Fill)
        .height(ROW)
        .padding(0)
        .style(|t, s| control(t, s, false))
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
