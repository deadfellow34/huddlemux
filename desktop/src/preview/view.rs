//! How the preview looks: its bar, the page, and what lies over the page.
use super::{Act, Card, FIELD, Leaving, Preview, WISH, Why, news, screen::Screen, size::Size};
use crate::lang::text;
use crate::{
    app::{App, Msg},
    fit,
    kit::{self, Look, press, press_small, scroll, tip},
    layer::focusable,
    navigation::small_tool,
    theme::{Ink, control, mono, raised, weight},
    view::{El, glyph, line, small},
};
use iced::{
    Alignment::Center,
    Color, ContentFit, Element,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{
        Column, Row, button, column, container, image::Image, opaque, row, space, stack, tooltip,
    },
};

/// Under this width the buttons have only their signs.
const ROOMY: f32 = 470.;

fn msg(act: Act) -> Option<Msg> {
    Some(act.into())
}
/// A small button that has nothing to do now is only faint, so that nothing jumps.
fn step<'a>(sign: &str, hint: &'a str, act: Option<Act>, c: Ink) -> El<'a> {
    match act {
        Some(act) => small_tool(sign, hint, act.into(), false, c),
        None => container(glyph(sign, c.strong, 15.))
            .center(crate::navigation::SMALL)
            .into(),
    }
}
/// A small button with a word beside its sign.
fn named<'a>(
    (sign, words): (&str, String),
    hint: &'a str,
    act: Act,
    on: bool,
    ink: Color,
) -> El<'a> {
    let words = text(words)
        .size(12.5)
        .color(ink)
        .font(weight(Weight::Medium))
        .wrapping(text::Wrapping::None);
    let act = Msg::from(act);
    let face = row![glyph(sign, ink, 15.), words]
        .spacing(6)
        .align_y(Center);
    let face = button(face)
        .padding([4, 8])
        .style(move |theme, state| control(theme, state, on))
        .on_press(act.clone());
    tip(focusable(face.into(), act), hint, tooltip::Position::Bottom)
}
/// Something that lies over the page.
fn over<'a>(content: impl Into<El<'a>>, c: Ink) -> El<'a> {
    let card = container(content)
        .padding(12)
        .width(Fill)
        .max_width(620)
        .style(move |_| raised(c.layer, c.strong, 10., true));
    container(opaque(card)).padding(10).center_x(Fill).into()
}
fn answers<'a>(all: impl IntoIterator<Item = El<'a>>) -> El<'a> {
    let all = all.into_iter().collect::<Vec<_>>();
    let bar = row![space().width(Fill)].extend(all).spacing(6);
    bar.align_y(Center).into()
}
fn sentence<'a>(words: impl Into<String>, c: Ink) -> El<'a> {
    text(words.into())
        .size(13.5)
        .line_height(1.45)
        .color(c.fg)
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into()
}

impl Preview {
    fn bar(&self, c: Ink) -> El<'_> {
        let live = &self.live;
        let open = !live.url.is_empty();
        let back = live.back.then_some(Act::Walk(false));
        let on = live.forward.then_some(Act::Walk(true));
        let again = match live.loads && open {
            true => step("close", "Yüklemeyi durdur", Some(Act::Stop), c),
            false => step(
                "refresh",
                "Yeniden yükle (F5)",
                open.then_some(Act::Reload),
                c,
            ),
        };
        let field = kit::field("localhost:5173", &self.typed)
            .id(FIELD)
            .size(13)
            .padding([6, 10])
            .on_input(|words| Act::Typed(words).into())
            .on_submit(Act::Go.into());
        let outside = step("external", "Tarayıcıda aç", open.then_some(Act::Outside), c);
        let bar = row![
            step("back", "Geri (Alt+←)", back, c),
            step("next", "İleri (Alt+→)", on, c),
            again,
            container(field).padding(Padding::ZERO.left(4).right(4)),
            outside
        ];
        let refused = self.refused.map(|why| {
            container(small(why.words(), c.gold)).padding(Padding::from([0, 12]).bottom(8))
        });
        let bar = container(bar.spacing(2).align_y(Center)).padding([6, 8]);
        column![bar, refused].into()
    }
    fn tools(&self, width: f32, c: Ink) -> El<'_> {
        let sizes = Size::ALL.map(|size| {
            let on = self.size == size;
            small_tool(size.sign(), size.title(), Act::Size(size).into(), on, c)
        });
        let count = self.live.faults.count;
        let faults = (count > 0).then(|| {
            let words = match width >= ROOMY {
                true => format!("{} hata", count.min(999)),
                false => count.min(999).to_string(),
            };
            let on = matches!(self.card, Some(Card::Faults));
            named(
                ("warn", words),
                "Sayfanın konsol hataları",
                Act::Faults,
                on,
                c.red,
            )
        });
        let pick = match self.picks {
            true => ("Vazgeç", "Öğe seçmekten vazgeç (Esc)"),
            false => ("Öğe seç", "Sayfadaki bir öğeyi mesaja ekle"),
        };
        let ink = if self.picks { c.mint } else { c.fg };
        let pick = named(
            ("pick", pick.0.into()),
            pick.1,
            Act::Pick(!self.picks),
            self.picks,
            ink,
        );
        let shot = "Ekran görüntüsünü mesaja ekle";
        let tools = Row::with_children(sizes)
            .push(space().width(Fill))
            .push(faults)
            .push(small_tool("camera", shot, Act::Shot.into(), false, c))
            .push(pick);
        let tools = tools.spacing(2).align_y(Center);
        container(tools)
            .padding(Padding::from([0, 8]).bottom(6))
            .into()
    }
    /// What the page or somebody else has to be told first. One at a time.
    fn question(&self, c: Ink) -> Option<El<'_>> {
        let live = &self.live;
        if let Some((choice, words)) = &live.asks {
            let words: El<'_> = match words.is_empty() {
                true => sentence("Sayfa bir şey soruyor.", c),
                false => fit_words(words, c),
            };
            let no = choice.then(|| press_small("Vazgeç", Look::Outline, msg(Act::Answer(false))));
            let yes = press_small("Tamam", Look::Primary, msg(Act::Answer(true)));
            let head = small("Sayfanın sorusu", c.muted);
            let bar = answers(no.into_iter().chain([yes]));
            return Some(over(column![head, words, bar].spacing(8), c));
        }
        if let Some(address) = &live.leaves {
            let words = format!(
                "{} bu bilgisayarda değil. Önizlemede açılsın mı?",
                address.place()
            );
            let hint = small("Oturumların burada açık olmaz.", c.muted);
            let leave = |what| msg(Act::Leave(what, address.url().into()));
            let bar = answers([
                press_small("Vazgeç", Look::Outline, leave(Leaving::No)),
                press_small("Tarayıcıda aç", Look::Outline, leave(Leaving::Outside)),
                press_small("Aç", Look::Primary, leave(Leaving::Here)),
            ]);
            return Some(over(column![sentence(words, c), hint, bar].spacing(8), c));
        }
        let blocked = live.blocked?;
        let shut = small_tool("close", "Kapat", Act::Quiet.into(), false, c);
        let bar = row![
            glyph("info", c.muted, 15.),
            sentence(blocked.words(), c),
            shut
        ];
        Some(over(bar.spacing(9).align_y(Center), c))
    }
    fn card(&self, height: f32, pictures: bool, c: Ink) -> Option<El<'_>> {
        let drop = |words: &'static str| press_small(words, Look::Outline, msg(Act::Drop));
        let add = || press_small("Mesaja ekle", Look::Primary, msg(Act::Add));
        Some(match self.card.as_ref()? {
            Card::Element { own, picture, wish } => {
                let seen = picture.as_ref().map(|(_, seen)| {
                    let seen = Image::new(seen.clone()).content_fit(ContentFit::ScaleDown);
                    container(seen.width(104).height(64))
                        .style(move |_| crate::theme::surface(c.sunken, c.edge, 6.))
                });
                let mark = &own.mark;
                let name = fit::own(mark.name.clone())
                    .size(13.5)
                    .font(weight(Weight::Semibold))
                    .color(c.fg);
                let size = format!("{:.0} × {:.0} piksel", mark.w, mark.h);
                let about = match pictures {
                    true => size,
                    false => format!("{size}. Bu sohbet görsel almıyor, yalnızca bilgisi eklenir."),
                };
                let about = column![name, small(about, c.muted)].spacing(3).width(Fill);
                let wish = kit::field("Ne değişsin? (isteğe bağlı)", wish)
                    .id(WISH)
                    .on_input(|words| Act::Wish(words).into())
                    .on_submit(Act::Add.into());
                let head = row![seen, about].spacing(12).align_y(Center);
                over(
                    column![head, wish, answers([drop("Vazgeç"), add()])].spacing(10),
                    c,
                )
            }
            Card::Faults => {
                let faults = &self.live.faults;
                let rows = faults.list.iter().map(|fault| {
                    let words = iced::widget::text(&fault.words)
                        .size(12.5)
                        .font(mono())
                        .color(c.fg)
                        .width(Fill)
                        .wrapping(text::Wrapping::WordOrGlyph);
                    let times = (fault.times > 1).then(|| format!("{} kez", fault.times));
                    let place = (!fault.place.is_empty()).then(|| {
                        fit::own(fault.place.clone())
                            .size(12.)
                            .color(c.muted)
                            .width(Fill)
                    });
                    let foot = (place.is_some() || times.is_some())
                        .then(|| row![place, times.map(|t| small(t, c.muted))].spacing(8));
                    column![words, foot].spacing(3).into()
                });
                let list = Column::with_children(rows).spacing(12);
                let list = container(scroll(list)).max_height((height * 0.4).max(110.));
                let head = text(format!("{} konsol hatası", faults.count))
                    .size(14)
                    .font(weight(Weight::Semibold))
                    .color(c.fg);
                let bar = answers([drop("Kapat"), add()]);
                over(column![head, list, bar].spacing(10), c)
            }
        })
    }
    /// Before there is a page: an address, or one of the servers that answer.
    fn first(&self, c: Ink) -> El<'_> {
        let found = self.near.iter().take(6).map(|port| {
            let url = format!("localhost:{port}");
            let open = msg(Act::Open(url.clone()));
            press(url, Look::Outline, open)
        });
        let list = Row::with_children(found).spacing(8).wrap();
        let list = container(list.vertical_spacing(8)).center_x(Fill);
        let look = press_small("Yeniden bak", Look::Plain, msg(Act::Look));
        let action: El<'_> = match self.near.is_empty() {
            true => look,
            false => column![list, look].spacing(8).align_x(Center).into(),
        };
        let words = match self.near.is_empty() {
            true => {
                "Çalışan sitenin adresini yukarı yaz. Sonra bir öğeyi seçip mesajına ekleyebilirsin."
            }
            false => {
                "Bu bilgisayarda yanıt verenler aşağıda. Başka bir adresi yukarı yazabilirsin."
            }
        };
        kit::empty("globe", "Sayfan burada açılsın", words, Some(action), c)
    }
    /// Why there is no page in view, and what to do then.
    fn missing(&self, c: Ink) -> Option<El<'_>> {
        let live = &self.live;
        let outside = || press("Tarayıcıda aç", Look::Outline, msg(Act::Outside));
        let again = |words: &'static str| press(words, Look::Primary, msg(Act::Reload));
        let say = |title: String, more: &'static str, again: Option<El<'static>>| {
            let bar = row![again, outside()].spacing(8);
            let title = text(title).size(16).color(c.fg).center().width(Fill);
            let more = text(more).size(13).line_height(1.5).color(c.muted);
            let words = column![
                glyph("globe", c.muted, 26.),
                title,
                more.center().width(Fill),
                container(bar).padding(Padding::ZERO.top(6))
            ];
            let words = words.spacing(9).align_x(Center).max_width(430);
            container(words).center(Fill).padding(20).into()
        };
        if self.engine.is_none() {
            let (title, more, retry) = match self.ended? {
                Why::Rested => return None,
                Why::Missing => (
                    "Önizleme için tarayıcı bulunamadı",
                    "Edge, Chrome, Brave veya Chromium kurulu olmalı. Sayfayı kendi tarayıcında açabilirsin.",
                    "Yeniden dene",
                ),
                Why::Stuck => (
                    "Önizleme başlatılamadı",
                    "Bilgisayardaki tarayıcı yanıt vermedi.",
                    "Yeniden dene",
                ),
                Why::Gone => (
                    "Önizleme kapandı",
                    "Arkasındaki tarayıcı durdu. Sayfayı yeniden açabilirsin.",
                    "Yeniden aç",
                ),
            };
            return Some(say(title.into(), more, Some(again(retry))));
        }
        if live.crashed {
            let more = "Çok bellek kullanmış veya bir hataya takılmış olabilir.";
            return Some(say(
                "Sayfa durdu".into(),
                more,
                Some(again("Yeniden yükle")),
            ));
        }
        let word = live.failed.as_ref()?;
        let place = self.address().map(|address| address.place());
        let (title, more) = news::trouble(word, &place.unwrap_or_default());
        Some(say(title, more, Some(again("Yeniden dene"))))
    }
}
/// Words of the page: nothing of them is translated, and they do not fill the window.
fn fit_words<'a>(words: &'a str, c: Ink) -> El<'a> {
    let words = iced::widget::text(words)
        .size(13.5)
        .line_height(1.45)
        .color(c.fg)
        .width(Fill)
        .wrapping(text::Wrapping::WordOrGlyph);
    container(scroll(words)).max_height(160).into()
}
impl App {
    pub(crate) fn preview_tab(&self, width: f32, c: Ink) -> El<'_> {
        let p = &self.extra.preview;
        let open = !p.live.url.is_empty();
        let missing = p.missing(c);
        // Without a page there is nothing to pick, and no size to choose.
        let tools = (open && missing.is_none()).then(|| p.tools(width, c));
        let body: El<'_> = match missing {
            _ if !open => p.first(c),
            Some(missing) => missing,
            None => self.preview_page(c),
        };
        let height = self.height;
        let hint = (p.picks && p.live.over.is_none()).then(|| {
            let words = sentence("Sayfada bir öğeye tıkla. Vazgeçmek için Esc’ye bas.", c);
            over(words, c)
        });
        let low = p.card(height, self.no_pictures().is_none(), c).or(hint);
        let low = low.map(|low| container(low).align_bottom(Fill));
        let body = stack![body].push(p.question(c)).push(low);
        column![p.bar(c), tools, line(c), body].height(Fill).into()
    }
    fn preview_page(&self, c: Ink) -> El<'_> {
        let p = &self.extra.preview;
        let screen: Element<'_, _, _, _> = Screen {
            line: p.engine.as_ref().map(|engine| &engine.line),
            picture: p.picture.as_ref(),
            size: p.size,
            shared: p.shared.clone(),
            own: &self.prefs.keys,
            picks: p.picks,
            over: p.live.over.as_ref(),
            hand: p.live.hand,
        }
        .into();
        let waits = p.picture.is_none().then(|| {
            let words = small("Sayfa açılıyor…", c.muted);
            container(words).center(Fill)
        });
        stack![screen].push(waits).into()
    }
    /// Escape: what lies over the page goes first, and then nothing is picked any more.
    pub(crate) fn preview_shuts(&mut self) -> bool {
        let there = self.preview_there();
        let p = &mut self.extra.preview;
        there && (std::mem::take(&mut p.picks) || p.card.take().is_some())
    }
}
