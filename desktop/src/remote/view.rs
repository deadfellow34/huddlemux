//! A computer that is opened with an address and a code: the form, the list
//! of its chats and one of them. Messages and the box to write in look as
//! they do in the chats of this computer.
use super::{ADDRESS, CODE, Remote, Ui};
use crate::lang::text;
use crate::{
    app::{App, Doc, Msg},
    composer::{CORNER, round, tint},
    fit::fit,
    kit::{
        Look, badge, empty, field, floating, labelled, mark, notice, press, searching, sends,
        sheet, tip,
    },
    layer::focusable,
    navigation::tool,
    preferences::{SCROLL_GAP, SCROLLBAR, pane, pinned},
    prose::{Page, Place},
    story::{bubble, recap},
    theme::{Ink, control, raised, weight},
    view::{El, glyph, small},
};
use huddlemux_core::{connection::Connection, remote::Session};
use iced::{
    Alignment::{Center, End},
    Border, Color,
    Length::{Fill, Shrink},
    Padding,
    font::Weight,
    widget::{Column, button, column, container, hover, row, space, stack, text_editor, tooltip},
};

#[cfg(test)]
mod tests;

/// Lines longer than this are hard to read.
const WIDTH: f32 = 640.;
/// The lane of the scroller beside the messages.
const LANE: f32 = SCROLLBAR + SCROLL_GAP;
/// What a message can lead to over there.
const PRICE: &str = "Mesaj uzak bilgisayarda çalışır, ücret doğabilir. Önceden izinli araçlar ve proje hook’ları çalışabilir, yeni araç izinleri reddedilir.";
/// Room for what can be done with an answer, below it.
const ACTIONS: f32 = 36.;

fn peer(ui: Ui) -> Msg {
    Msg::Peer(ui)
}
/// The other computer names the program in words.
fn conn_of(s: &Session) -> Option<Connection> {
    let mut all = Connection::ALL.iter().copied();
    all.find(|conn| conn.label() == s.connection)
}
fn sign<'a>(s: &Session, size: f32, c: Ink) -> El<'a> {
    match conn_of(s) {
        Some(conn) => mark(conn.provider(), size, c),
        None => glyph("chat", c.muted, size),
    }
}
fn place(dir: &str) -> &str {
    let mut parts = dir.rsplit(['/', '\\']);
    parts.find(|name| !name.is_empty()).unwrap_or(dir)
}
impl App {
    pub fn remote_view(&self, c: Ink) -> El<'_> {
        let r = &self.remote;
        match &r.selected {
            _ if !r.online => r.form(c),
            None => r.list(c),
            Some(s) => self.remote_chat(s, c),
        }
    }
    /// What is open, in place of the title of the page, and the way back.
    pub(crate) fn remote_head(&self, c: Ink) -> Option<[El<'_>; 2]> {
        let r = &self.remote;
        let s = r.selected.as_ref().filter(|_| r.online)?;
        let model = if s.model.is_empty() {
            String::new()
        } else {
            format!(", {}", s.model)
        };
        let words = column![
            crate::fit::own(&s.title)
                .size(14.)
                .font(weight(Weight::Semibold))
                .color(c.fg)
                .width(Fill),
            fit(format!("{}{model}, {}", s.connection, s.project))
                .size(12.)
                .color(c.muted)
                .width(Fill)
        ];
        let head = row![
            sign(s, 18., c),
            words.spacing(2).width(Fill),
            (!r.writable).then(|| badge("Salt okunur", c.muted)),
            tool("refresh", "Son durumu getir", peer(Ui::Refresh), c)
        ]
        .spacing(8)
        .align_y(Center);
        Some([tool("back", "Sohbetler", peer(Ui::List), c), head.into()])
    }
    fn remote_chat<'a>(&'a self, s: &'a Session, c: Ink) -> El<'a> {
        let r = &self.remote;
        let mut list = Column::new().spacing(18).width(Fill);
        if !r.before.is_empty() && !r.running {
            let older = press(
                "Önceki mesajları yükle",
                Look::Outline,
                Some(peer(Ui::Older)),
            );
            list = list.push(container(older).center_x(Fill))
        }
        if s.acp && r.writable && !r.running {
            let load = press(
                "Geçmişi asistandan yükle",
                Look::Outline,
                Some(peer(Ui::Load)),
            );
            list = list.push(container(load).center_x(Fill))
        }
        for (i, doc) in r.docs.iter().enumerate() {
            list = list.push(self.remote_message(i, doc, s, c))
        }
        let list = pane(list.padding(Padding::ZERO.top(4).bottom(12)))
            .anchor_bottom()
            .id("remote-history")
            .on_scroll(|v| peer(Ui::Follow(v.absolute_offset().y <= 8.)));
        // It lies over the end of the list, so nothing moves when it comes.
        let latest = (!r.follow).then(|| {
            let msg = peer(Ui::Latest);
            let words = row![glyph("down", c.muted, 15.), small("En sona git", c.fg)];
            let face = button(words.spacing(7).align_y(Center))
                .padding(Padding::from([6, 13]).left(10))
                .style(floating(16., c))
                .on_press(msg.clone());
            let face = container(focusable(face.into(), msg)).padding(Padding::ZERO.bottom(8));
            container(face).align_bottom(Fill).center_x(Fill)
        });
        let state = r.state();
        let state = (!state.is_empty()).then(|| small(state, c.muted));
        let foot = column![
            self.remote.trouble(c),
            state,
            r.writable.then(|| self.remote_box(c)),
            r.writable.then(|| small(PRICE, c.muted))
        ];
        // The box ends where the messages end, beside the lane of the scroller.
        let foot = foot
            .spacing(8)
            .padding(Padding::ZERO.right(LANE).bottom(16));
        column![stack![list, latest], foot]
            .spacing(10)
            .height(Fill)
            .into()
    }
    fn remote_message<'a>(&'a self, i: usize, doc: &'a Doc, s: &Session, c: Ink) -> El<'a> {
        let size = self.prefs.font as f32;
        let head = |doc: &Doc| recap::divider(doc.open, doc.at, peer(Ui::Unfold(i)), c);
        if doc.recap && !doc.open {
            return head(doc);
        }
        let hint = if doc.user {
            "Mesajı kopyala"
        } else {
            "Yanıtı kopyala"
        };
        let copy = tool("copy", hint, peer(Ui::Copy(i)), c);
        if doc.asked() {
            let tone = conn_of(s).map_or(c.fg, |conn| c.provider(conn.provider()));
            let words = tint::words(&doc.raw, size, tone, &[], c);
            let line = row![space().width(40), bubble(words, WIDTH, c)];
            let line = hover(line, container(copy).center_y(Fill));
            return container(line).align_x(End).width(Fill).into();
        }
        let page = Page::new(c, size, WIDTH, Place::Peer(i), doc);
        let mut body = Column::new().spacing(12).max_width(WIDTH);
        body = body.push(doc.recap.then(|| head(doc)));
        for (n, piece) in doc.pieces.iter().enumerate() {
            let page = page.clone().begin(crate::story::first_block(n));
            body = body.push(page.view(piece.items(&doc.raw)))
        }
        // Only the last answer to a message has something to do below it.
        let next = self.remote.docs.get(i + 1);
        if next.is_some_and(|next| !next.user) {
            return body.into();
        }
        let body = column![body, space().height(ACTIONS)];
        hover(body, container(copy).align_bottom(Fill))
    }
    /// The box to write in, as below the chats of this computer.
    fn remote_box(&self, c: Ink) -> El<'_> {
        let r = &self.remote;
        let enter = self.prefs.enter;
        let editor = text_editor(&r.draft)
            .id("remote-draft")
            .placeholder(crate::lang::say("Mesaj yaz…"))
            .size(self.prefs.font as f32)
            .line_height(1.45)
            .height(Shrink)
            .min_height(26)
            .max_height((self.height / 4. - 40.).max(32.))
            .wrapping(text::Wrapping::WordOrGlyph)
            .padding([4, 6])
            .on_action(|a| peer(Ui::Draft(a)))
            .key_binding(move |k| sends(k, enter, peer(Ui::Send)))
            .style(move |_, _| text_editor::Style {
                background: Color::TRANSPARENT.into(),
                border: Border::default(),
                placeholder: c.muted,
                value: c.fg,
                selection: c.mint.scale_alpha(0.24),
            });
        let ready = r.loaded && !r.waiting && !r.draft.text().trim().is_empty();
        let (face, hint) = if r.running {
            (
                round("stop", false, Some(peer(Ui::Cancel)), c),
                "Durdur".to_owned(),
            )
        } else {
            let send = ready.then(|| peer(Ui::Send));
            let hint = format!("Gönder ({})", self.prefs.send_keys());
            (round("up", true, send, c), hint)
        };
        let go = tip(face, hint, tooltip::Position::Top);
        container(row![editor, go].spacing(8).align_y(End))
            .width(Fill)
            .padding([8, 10])
            .style(move |_| raised(c.layer, c.edge, CORNER, false))
            .into()
    }
}
impl Remote {
    /// One line on how the chat stands.
    fn state(&self) -> &str {
        match (self.running, self.receiving) {
            _ if !self.notice.is_empty() => &self.notice,
            (true, true) => "Yanıt yazılıyor…",
            (true, false) => "Yanıt bekleniyor…",
            _ if self.waiting => "Yükleniyor…",
            _ => "",
        }
    }
    /// What went wrong, unless it stands under a field already.
    fn trouble(&self, c: Ink) -> Option<El<'_>> {
        let told = !self.error.is_empty() && self.flaw.is_none();
        told.then(|| notice("warn", c.red, self.error.as_str(), c))
    }
    fn form(&self, c: Ink) -> El<'_> {
        let about = "Uzak bilgisayardaki Huddlemux terminalde sohbetlerini paylaşıyorsa ekranında bir adres ve bir kod yazar. İki bilgisayarda da aynı Tailscale hesabı açık olmalı.";
        let title = text("Terminalde paylaşılan bir bilgisayarı aç")
            .size(15)
            .font(weight(Weight::Semibold))
            .color(c.fg);
        let about = text(about).size(13).line_height(1.45).color(c.muted);
        let address = field("https://bilgisayar.ornek.ts.net:8743", &self.address)
            .id(ADDRESS)
            .on_input(|s| peer(Ui::Address(s)))
            .on_submit(peer(Ui::Connect));
        let code = field("Paylaşım kodu", &self.code)
            .id(CODE)
            .secure(true)
            .on_input(|s| peer(Ui::Code(s)))
            .on_submit(peer(Ui::Connect));
        let go = if self.waiting {
            press("Bağlanıyor…", Look::Primary, None)
        } else {
            press("Bağlan", Look::Primary, Some(peer(Ui::Connect)))
        };
        let wrong = |id| (self.flaw == Some(id)).then_some(self.error.as_str());
        let page = column![
            self.trouble(c),
            column![title, about].spacing(4),
            column![
                labelled("Adres", address, wrong(ADDRESS), c),
                labelled("Kod", code, wrong(CODE), c)
            ]
            .spacing(14)
        ];
        let bar = row![space().width(Fill), go];
        pinned(page.spacing(18).into(), Some(bar.into()), WIDTH, c)
    }
    fn list(&self, c: Ink) -> El<'_> {
        let write = if self.writable {
            badge("Yazma açık", c.gold)
        } else {
            badge("Salt okunur", c.muted)
        };
        let head = row![
            glyph("server", c.muted, 18.),
            crate::fit::own(&self.address)
                .size(14.)
                .color(c.fg)
                .width(Fill),
            write,
            press("Bağlantıyı kes", Look::Outline, Some(peer(Ui::Disconnect)))
        ]
        .spacing(10)
        .align_y(Center);
        let search = field("Sohbet, proje veya asistan ara", &self.query)
            .on_input(|s| peer(Ui::Query(s)))
            .on_submit(peer(Ui::List));
        let search = row![
            searching(search, c),
            tool("refresh", "Yenile", peer(Ui::List), c)
        ]
        .spacing(4)
        .align_y(Center);
        let body: El = if self.sessions.is_empty() {
            let (title, more) = match self.waiting {
                true => ("Yükleniyor…", ""),
                false => (
                    "Sohbet bulunamadı",
                    "Aramayı değiştir ya da listeyi yenile.",
                ),
            };
            empty("chat", title, more, None, c)
        } else {
            let rows = self.sessions.iter().map(|s| session(s, c));
            let list = sheet(rows, Padding::from(4), c);
            pane(container(list).padding(Padding::ZERO.bottom(24))).into()
        };
        column![head, search, self.trouble(c), body]
            .spacing(14)
            .height(Fill)
            .into()
    }
}
fn session<'a>(s: &'a Session, c: Ink) -> El<'a> {
    let words = column![
        crate::fit::own(&s.title).size(14.).color(c.fg).width(Fill),
        crate::fit::own(place(&s.project))
            .size(12.)
            .color(c.muted)
            .width(Fill)
    ];
    let face = row![
        sign(s, 18., c),
        words.spacing(2).width(Fill),
        glyph("next", c.muted, 16.)
    ]
    .spacing(12)
    .align_y(Center);
    let msg = peer(Ui::Open(s.key));
    let face = button(face)
        .width(Fill)
        .padding([8, 10])
        .on_press(msg.clone())
        .style(|theme, status| control(theme, status, false));
    focusable(face.into(), msg)
}
