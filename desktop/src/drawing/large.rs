//! One drawing in the whole window.
use super::{
    Act, Kind,
    card::middle,
    store::{self, Room, Seen},
};
use crate::{
    app::{App, Msg, focus},
    extra::{self, Card},
    kit::scroll_both,
    navigation::tool,
    theme::{Ink, surface},
    view::{El, line as rule, small},
};
use iced::{
    Alignment::Center,
    Color, ContentFit, Fill, Padding, Task,
    mouse::ScrollDelta,
    widget::{column, container, image, mouse_area, opaque, row, space},
};
use std::sync::Arc;

/// The bar over it, and the room around the drawing.
const HEAD: f32 = 44.;
const AROUND: f32 = 20.;
/// One press on a button, and how small and how large it can become.
const STEP: f32 = 1.25;
const LEAST: f32 = 0.2;
const MOST: f32 = 6.;
/// So large it is at most when it only has to fit.
const FIT: f32 = 1.6;

pub struct Large {
    key: u64,
    kind: Kind,
    source: Arc<str>,
    /// None: as large as the window allows.
    zoom: Option<f32>,
}
impl App {
    pub(crate) fn drawing_act(&mut self, act: Act) -> Task<Msg> {
        let shown = match &mut self.extra.card {
            Some(Card::Drawing(large)) => Some(large),
            _ => None,
        };
        match act {
            // The view looks for it itself.
            Act::Drawn => {}
            Act::Switch(key, coded) => store::switch(key, coded),
            Act::Open(key) => {
                if let Some((kind, source)) = store::source(key) {
                    self.extra.card = Some(Card::Drawing(Large {
                        key,
                        kind,
                        source,
                        zoom: None,
                    }));
                    return focus();
                }
            }
            Act::Zoom(zoom) => {
                if let Some(large) = shown {
                    large.zoom = zoom.map(|zoom| zoom.clamp(LEAST, MOST))
                }
            }
        }
        Task::none()
    }
    pub(crate) fn drawing_card<'a>(&'a self, large: &'a Large, c: Ink) -> El<'a> {
        let (width, height) = (self.width, self.height - HEAD - 1.);
        let room = match large.zoom {
            None => Room {
                width: (width - 2. * AROUND).max(80.),
                height: (height - 2. * AROUND).max(80.),
                least: LEAST,
                most: FIT,
            },
            Some(zoom) => Room {
                width,
                height,
                least: zoom,
                most: zoom,
            },
        };
        let (page, zoom) = match store::look(large.kind, &large.source, room, &c) {
            Seen::Drawn(handle, size) => {
                let picture: El = match handle {
                    Some(handle) => image(handle)
                        .width(size.width)
                        .height(size.height)
                        .content_fit(ContentFit::Fill)
                        .into(),
                    None => space().width(size.width).height(size.height).into(),
                };
                let page: El =
                    if size.width + 2. * AROUND > width || size.height + 2. * AROUND > height {
                        let picture = container(picture).padding(AROUND);
                        scroll_both(picture).width(Fill).height(Fill).into()
                    } else {
                        let left = middle(width, size.width);
                        let top = middle(height, size.height);
                        let place = Padding::ZERO.left(left).top(top);
                        container(picture).padding(place).into()
                    };
                let zoom = large
                    .zoom
                    .or(store::size(large.key).map(|own| room.factor(own)));
                (page, zoom.unwrap_or(1.))
            }
            _ => (space().width(Fill).height(Fill).into(), 1.),
        };
        let mut page = mouse_area(
            container(page)
                .width(Fill)
                .height(Fill)
                .style(move |_| surface(c.sunken, Color::TRANSPARENT, 0.)),
        );
        // With the key held the wheel makes it larger, and without it the page moves.
        if self.picked.picks() == Some(false) {
            page = page.on_scroll(move |delta| {
                let (ScrollDelta::Lines { y, .. } | ScrollDelta::Pixels { y, .. }) = delta;
                let by = if y > 0. { 1.1 } else { 1. / 1.1 };
                Act::Zoom(Some(zoom * by)).into()
            })
        }
        let title = match large.kind {
            Kind::Diagram => "Şema",
            Kind::Formula => "Formül",
        };
        let step = |sign, hint, zoom| tool(sign, hint, Act::Zoom(zoom).into(), c);
        let head = row![
            small(title, c.fg),
            space().width(Fill),
            step("minus", "Küçült", Some(zoom / STEP)),
            container(small(format!("%{:.0}", zoom * 100.), c.muted)).center_x(48),
            step("plus", "Büyüt", Some(zoom * STEP)),
            step("shrink", "Pencereye sığdır", None),
            tool(
                "copy",
                "Kodu kopyala",
                Msg::CopyText(large.source.to_string()),
                c
            ),
            tool("close", "Kapat (Esc)", extra::Act::Leave.into(), c)
        ]
        .spacing(4)
        .align_y(Center)
        .height(HEAD)
        .padding(Padding::ZERO.left(14).right(6));
        let page = column![head, rule(c), page];
        opaque(
            container(page)
                .width(Fill)
                .height(Fill)
                .style(move |_| surface(c.bg, Color::TRANSPARENT, 0.)),
        )
    }
}
