//! Pictures as they are seen: small squares in the message box, larger ones
//! over the message they went with, and one of them in the whole window.
use super::{Act, Shot, Source};
use crate::lang::text;
use crate::{
    app::{App, Doc, Msg},
    fit::fit,
    kit::{empty, scroll_sideways, tip},
    layer::focusable,
    navigation::tool,
    theme::{Ink, surface, weight},
    view::{El, glyph, line as rule, small},
};
use iced::{
    Alignment::Center,
    Border, Color, ContentFit, Fill, Padding, Shrink,
    alignment::Horizontal::Right,
    font::Weight,
    widget::{Row, button, column, container, image, row, space, stack, tooltip},
};

/// Side of a picture in the message box and in the queue.
const TILE: f32 = 56.;
const TINY: f32 = 22.;
/// Width of a file that is no picture.
const CHIP: f32 = 204.;
/// Height of one picture over a message, and of several.
const ALONE: f32 = 176.;
const AMONG: f32 = 112.;
/// Room between pictures, and between them and the words.
const GAP: f32 = 8.;
/// The bar over a picture in the whole window.
const HEAD: f32 = 44.;

/// What stands in the place of a picture that is read or cannot be drawn.
fn hollow<'a>(width: f32, height: f32, c: Ink) -> El<'a> {
    let sign = glyph("image", c.muted, (height * 0.4).min(26.));
    container(container(sign).center(Fill))
        .width(width)
        .height(height)
        .into()
}
/// The second child of a clipped stack is drawn in its own renderer layer.
/// tiny-skia clips to the layer, even when Cover draws a panorama much wider
/// than the tile. Share one texture with the message instead of resizing twice.
fn crop<'a>(look: &super::read::Small, width: f32, height: f32, radius: f32) -> El<'a> {
    let photo = image(look.handle.clone())
        .width(Fill)
        .height(Fill)
        .content_fit(ContentFit::Cover)
        .border_radius(radius);
    stack![space().width(width).height(height), photo]
        .clip(true)
        .into()
}
/// The middle of a picture, inside an edge of one point.
fn square<'a>(shot: &Shot, side: f32, corner: f32, c: Ink) -> El<'a> {
    let side = side - 2.;
    match shot.seen().flatten() {
        Some(look) => crop(look, side, side, corner - 1.),
        None => hollow(side, side, c),
    }
}
/// A picture that is shown in the whole window when it is pressed. Its edge keeps a
/// white picture apart from a white page.
fn opener<'a>(face: El<'a>, corner: f32, msg: Msg, c: Ink) -> El<'a> {
    let face = button(face)
        .padding(1)
        .style(move |_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(c.sunken.into()),
                border: Border::default().rounded(corner).width(1).color(if hot {
                    c.strong
                } else {
                    c.edge
                }),
                ..Default::default()
            }
        })
        .on_press(msg.clone());
    focusable(face.into(), msg)
}
/// The name of a picture and its size, as far as that is known.
fn about(shot: &Shot) -> String {
    let name = crate::view::cut(&shot.name(), 48);
    match shot.seen() {
        _ if shot.plain() => name,
        Some(Some(look)) => format!("{name}\n{} × {}", look.size.0, look.size.1),
        Some(None) => format!("{name}\nBurada gösterilemiyor."),
        None => name,
    }
}
/// A file that is no picture. On its right there can be room for a button.
fn chip<'a>(shot: &Shot, room: f32, c: Ink) -> El<'a> {
    let ending = shot.file.path.extension().unwrap_or_default();
    let ending = ending.to_string_lossy().to_uppercase();
    let kind = match ending.chars().count() {
        1..=8 => huddlemux_core::model::clean(&ending),
        _ => "Dosya".into(),
    };
    let name = crate::fit::own(shot.name())
        .size(13.)
        .color(c.fg)
        .width(Fill);
    let words = column![name, small(kind, c.muted)].spacing(2).width(Fill);
    container(
        row![glyph("file", c.muted, 20.), words]
            .spacing(9)
            .align_y(Center),
    )
    .width(CHIP)
    .center_y(TILE)
    .padding(Padding::ZERO.left(12).right(12. + room))
    .style(move |_| surface(c.sunken, c.edge, 10.))
    .into()
}
/// A small round button in a corner of a picture.
fn corner<'a>(sign: &str, msg: Msg, c: Ink) -> El<'a> {
    button(container(glyph(sign, c.fg, 11.)).center(18))
        .padding(0)
        .style(move |_, status| {
            let hot = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(if hot { c.active } else { c.layer }.into()),
                border: Border::default().rounded(9).width(1).color(c.strong),
                ..Default::default()
            }
        })
        .on_press(msg)
        .into()
}
fn tile<'a>(shot: &Shot, at: usize, c: Ink) -> El<'a> {
    let (face, width, away) = match shot.plain() {
        true => (chip(shot, 14., c), CHIP, "Dosyayı çıkar"),
        false => {
            let show = Act::Show(Source::Box, at).into();
            let face = opener(square(shot, TILE, 10., c), 10., show, c);
            (face, TILE, "Görseli çıkar")
        }
    };
    let face = tip(face, about(shot), tooltip::Position::Top);
    let msg = Msg::from(Act::Remove(shot.key));
    let off = corner("close", msg.clone(), c);
    let off = tip(focusable(off, msg), away, tooltip::Position::Top);
    let draw = (!shot.plain()).then(|| {
        let msg = Msg::from(crate::sketch::Act::Open(shot.key));
        let face = corner("draw-pen", msg.clone(), c);
        let face = tip(
            focusable(face, msg),
            "Üzerine çiz",
            tooltip::Position::Bottom,
        );
        container(face)
            .align_right(width)
            .align_bottom(TILE)
            .padding(3)
    });
    stack![face, container(off).align_right(width).padding(3)]
        .push(draw)
        .into()
}
/// The pictures of a waiting message, very small.
pub(crate) fn line<'a>(shots: &[Shot], c: Ink) -> Option<El<'a>> {
    const SHOWN: usize = 3;
    if shots.is_empty() {
        return None;
    }
    let mut row = Row::new().spacing(4).align_y(Center);
    for shot in shots.iter().take(SHOWN) {
        let face = container(square(shot, TINY, 6., c));
        row = row.push(
            face.padding(1)
                .style(move |_| surface(c.sunken, c.edge, 6.)),
        )
    }
    let more = shots.len().saturating_sub(SHOWN);
    let more = (more > 0).then(|| small(format!("+{more}"), c.muted));
    Some(row.push(more).into())
}
/// Show each attachment and its own remove button while editing a queued message.
pub(crate) fn edit_attachment_row<'a>(
    shots: &[Shot],
    remove: impl Fn(usize) -> Msg,
    c: Ink,
) -> Option<El<'a>> {
    if shots.is_empty() {
        return None;
    }
    let item = |(i, shot): (usize, &Shot)| {
        let (icon, hint) = if shot.plain() {
            (glyph("file", c.muted, 16.), "Dosyayı çıkar")
        } else {
            (square(shot, TINY, 6., c), "Görseli çıkar")
        };
        let name = small(crate::view::cut(&shot.name(), 16), c.fg);
        let face = row![icon, name].spacing(4).align_y(Center);
        let label = tip(face, about(shot), tooltip::Position::Top);
        let off = crate::navigation::small_tool("close", hint, remove(i), false, c);
        container(row![label, off].spacing(4).align_y(Center))
            .padding([2, 4])
            .style(move |_| surface(c.sunken, c.edge, 8.))
            .into()
    };
    let row = Row::with_children(shots.iter().enumerate().map(item)).spacing(6);
    let row = container(row).padding(Padding::ZERO.bottom(8));
    Some(scroll_sideways(row).width(Shrink).height(Shrink).into())
}
/// The width a picture has over its message.
fn width(shot: &Shot, height: f32, room: f32) -> f32 {
    let look = shot.seen().flatten();
    let (w, h) = look.map_or((1, 1), |look| look.size);
    let natural = height * w as f32 / h.max(1) as f32;
    natural.clamp(height * 0.5, height * 2.2).min(room - 2.)
}
/// The pictures over the words of a message, at the right edge like them. An
/// old message knows only how many there were.
pub(crate) fn band<'a>(i: usize, d: &Doc, room: f32, c: Ink) -> Option<El<'a>> {
    let note = |words: String| {
        let note = row![glyph("image", c.muted, 14.), small(words, c.muted)];
        let note = container(note.spacing(6).align_y(Center));
        note.padding(Padding::ZERO.right(6).bottom(6))
    };
    if d.pictures.is_empty() {
        return match d.unseen {
            0 => None,
            1 => Some(note("Bir görselle gönderildi".into()).into()),
            n => Some(note(format!("{n} görselle gönderildi")).into()),
        };
    }
    let lost = (d.unseen > 0).then(|| note(format!("{} görselin dosyası artık yok", d.unseen)));
    let height = if d.pictures.len() == 1 { ALONE } else { AMONG };
    let face = |(at, shot): (usize, &Shot)| {
        if shot.plain() {
            return tip(chip(shot, 0., c), about(shot), tooltip::Position::Top);
        }
        let width = width(shot, height, room);
        let face: El = match shot.seen().flatten() {
            Some(look) => crop(look, width, height, 13.),
            None => hollow(width, height, c),
        };
        let face = opener(face, 14., Act::Show(Source::Doc(i), at).into(), c);
        tip(face, about(shot), tooltip::Position::Top)
    };
    let all = Row::with_children(d.pictures.iter().enumerate().map(face));
    let all = all.spacing(GAP).wrap().vertical_spacing(GAP).align_x(Right);
    let all = container(all).max_width(room);
    let all = all.padding(Padding::ZERO.bottom(GAP));
    Some(column![all, lost].align_x(Right).into())
}
/// How high the pictures of a new message will be, before they are measured.
pub(crate) fn height(count: usize) -> f32 {
    match count {
        0 => 0.,
        1 => ALONE + GAP,
        n => n.div_ceil(4) as f32 * (AMONG + GAP),
    }
}

impl App {
    /// The pictures in the message box, and why they cannot go out.
    pub(crate) fn attached(&self, c: Ink) -> Option<El<'_>> {
        let shots = &self.current().pictures;
        if shots.is_empty() {
            return None;
        }
        let tiles = shots.iter().enumerate().map(|(at, shot)| tile(shot, at, c));
        let tiles = container(Row::with_children(tiles).spacing(GAP));
        // The bar of the scroller stands below the pictures, not on them.
        let tiles = scroll_sideways(tiles.padding(Padding::ZERO.bottom(8)))
            .width(Shrink)
            .height(Shrink);
        let why = self.no_pictures().map(|why| {
            let words = fit(format!("{why} Göndermeden önce çıkar.")).size(12.);
            let line = row![glyph("warn", c.gold, 13.), words.color(c.gold).width(Fill)];
            container(line.spacing(6).align_y(Center)).padding(Padding::ZERO.bottom(8))
        });
        let body = column![tiles, why];
        Some(container(body).padding(Padding::ZERO.horizontal(6)).into())
    }
    /// A picture in the whole window.
    pub(crate) fn viewer(&self, c: Ink) -> Option<El<'_>> {
        let v = self.current().viewer.as_ref()?;
        let shot = &v.shots[v.at];
        let count = v.shots.len();
        let steps = (count > 1).then(|| {
            let step = |sign, hint, to| tool(sign, hint, Act::Step(to).into(), c);
            row![
                step("back", "Önceki görsel (←)", false),
                step("next", "Sonraki görsel (→)", true),
                small(format!("{} / {count}", v.at + 1), c.muted),
                space().width(6)
            ]
            .align_y(Center)
        });
        let size = shot.seen().flatten().map(|look| look.size);
        let points = size.map(|(w, h)| small(format!("{w} × {h}"), c.muted));
        let name = crate::fit::own(shot.name())
            .size(13.5)
            .font(weight(Weight::Medium))
            .color(c.fg);
        // Only what was not sent yet can still be changed.
        let mine = self
            .current()
            .pictures
            .iter()
            .any(|own| own.key == shot.key);
        let draw = mine.then(|| {
            let msg = crate::sketch::Act::Open(shot.key).into();
            tool("draw-pen", "Üzerine çiz", msg, c)
        });
        let head = row![
            steps,
            container(name).max_width(self.width * 0.5),
            points,
            space().width(Fill),
            draw,
            tool("external", "Varsayılan programda aç", Act::Open.into(), c),
            tool("close", "Kapat (Esc)", Act::Close.into(), c)
        ]
        .spacing(8)
        .align_y(Center)
        .height(HEAD)
        .padding(
            Padding::ZERO
                .left(if count > 1 { 6. } else { 14. })
                .right(6),
        );
        // The small one stands in the same place until the large one is read.
        let handle = match (v.large.get(), shot.seen()) {
            (Some(Some(large)), _) => Some(large.clone()),
            (Some(None), _) | (None, Some(None)) => None,
            (None, look) => look.flatten().map(|look| look.handle.clone()),
        };
        let page: El = match (handle, size) {
            (Some(handle), Some((w, h))) => {
                let (w, h) = (w as f32, h as f32);
                let room = (self.width - 40., self.height - HEAD - 41.);
                // Never larger than one point of the screen for each of its own.
                let whole = 1. / crate::graphics::scale();
                let by = whole.min(room.0 / w).min(room.1 / h);
                let picture = image(handle)
                    .width(w * by)
                    .height(h * by)
                    .content_fit(ContentFit::Fill)
                    .border_radius(6);
                container(picture).center(Fill).into()
            }
            _ if v.large.get().is_some() => empty(
                "image",
                "Bu görsel burada gösterilemiyor",
                "Dosya taşınmış, bozulmuş ya da çok büyük olabilir.",
                None,
                c,
            ),
            _ => space().width(Fill).height(Fill).into(),
        };
        let page = container(page)
            .height(Fill)
            .style(move |_| surface(c.sunken, Color::TRANSPARENT, 0.));
        Some(
            container(column![head, rule(c), page])
                .width(Fill)
                .height(Fill)
                .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.))
                .into(),
        )
    }
    /// Says what happens to files that are held over the window.
    pub(crate) fn drop_hint(&self, c: Ink) -> Option<El<'_>> {
        if !self.held {
            return None;
        }
        let editing = self.current().followups.editing.is_some();
        let folder = !editing && self.takes_folder();
        let bare = folder && self.current().homeless();
        let title = if editing {
            "Düzenlenen mesaja eklemek için bırak"
        } else if bare {
            "Projeyi açmak için klasörünü bırak"
        } else {
            "Mesaja eklemek için bırak"
        };
        let title = text(title)
            .size(16)
            .font(weight(Weight::Medium))
            .color(c.fg);
        let far = self.current().ssh.is_some();
        let more = match self.no_pictures() {
            _ if bare => "Sohbet o projede başlar.".into(),
            Some(why) if !self.reads_files() => why,
            Some(_) => "Dosyaların adı mesaja yazılır.".into(),
            None if far => "Dosyalar mesajla birlikte uzak bilgisayara gider.".into(),
            None if folder => "Bir klasör sohbetin projesi olur, dosyalar mesaja eklenir.".into(),
            None => "Görseller mesajla gider, diğer dosyaların adı yazılır.".into(),
        };
        let words = column![
            glyph(if bare { "folder" } else { "image" }, c.fg, 26.),
            title,
            text(more).size(13).color(c.muted)
        ];
        let card = container(words.spacing(8).align_x(Center))
            .padding([22, 34])
            .style(move |_| surface(c.layer, c.strong, 16.));
        let veil = c.bg.scale_alpha(0.78);
        Some(
            container(card)
                .center(Fill)
                .style(move |_| surface(veil, Color::TRANSPARENT, 0.))
                .into(),
        )
    }
}
