//! One dialog for all preferences and connections. Only the page in view is
//! built.
use crate::lang::text;
use crate::{
    anew::anew,
    app::{App, Msg, Page, SettingsTab},
    bleed::bleed,
    kit::{Look, more_below, press, scroll, scroll_beside},
    navigation::{entry, tool},
    scroll::Scroll,
    squeeze::squeeze,
    theme::{Ink, surface, weight},
    view::{El, label},
};
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding, Size,
    advanced::widget::Id,
    border::Radius,
    font::Weight,
    widget::{Column, column, container, opaque, row, space, stack},
};
mod about;
mod colors;
mod depth;
mod fresh;
mod general;
#[cfg(any(test, feature = "visual-test"))]
mod geometry;
mod keys;
mod links;
mod look;
mod persona;
mod picture;
mod reading;
mod rows;
pub(crate) mod search;
mod set;
mod talk;
mod tools;
pub(crate) use about::{About, News, tidy};
#[cfg(test)]
pub(crate) use colors::Part;
pub(crate) use colors::{Act as ColorAct, Picker, Typed};
pub(crate) use depth::{Depth, NAME as DEPTH};
pub(crate) use fresh::{ALL as MODES, about as mode_about, unknowing};
#[cfg(any(test, feature = "visual-test"))]
pub(crate) use geometry::Geometry;
pub(crate) use links::{Versions, VersionsAct, far_programs};
pub(crate) use persona::{Act as PersonaAct, Own};
pub(crate) use reading::Reading;
pub(crate) use rows::{Goal, Row, named};
pub(crate) use search::{Act as SoughtAct, Sought, keys as sought_keys};
pub(crate) use set::{Set, ZOOMS, minimum_size};
pub(crate) use tools::{Finds, Tools};
#[cfg(test)]
mod tests;

/// Below this window width the nav moves to its own index page.
pub(crate) const NARROW: f32 = 924.;
/// Free space between the window edges and the dialog, both axes together.
const MARGIN: f32 = 48.;
/// The dialog takes this part of a large window, whatever the page or tab.
const PART: Size = Size::new(0.82, 0.9);
/// It is not smaller than this where the window has the room, and never larger than that:
/// a row of a wider one would tear its words from its switch.
const LOW: Size = Size::new(1040., 680.);
const HIGH: Size = Size::new(1520., 1080.);
/// Corners of the dialog, and the line around it.
const CORNER: f32 = 16.;
const EDGE: f32 = 1.;
/// Width of the nav column beside the page when the window is wide.
const NAV: f32 = 212.;
/// Space around the title and the body of a page.
const INSET: f32 = 24.;
/// Lane of the scrollbar of a page, taken by [`pane`].
pub(crate) const SCROLLBAR: f32 = crate::kit::SCROLL_LANE;
/// Gap between page content and its embedded scrollbar.
pub(crate) const SCROLL_GAP: f32 = 4.;
/// The dialog container, so layout checks can find it.
pub(crate) const DIALOG: Id = Id::new("settings-dialog");
/// What a page shows, without the lane beside it.
const BODY: Id = Id::new("settings-body");
/// Scrollable page bodies whose width must follow [`body_width`].
pub(crate) const PREFERENCES: &str = "preferences";
pub(crate) const USAGE: &str = "usage";
pub(crate) const INDEX: &str = "settings-index";
pub(crate) const PINNED: &str = "pinned-body";

/// Outer size of the settings dialog for a window of this logical size. A small window
/// belongs to the settings as a whole: a strip of the page around them tells nothing.
pub(crate) fn dialog_size(window: Size) -> Size {
    if window.width < NARROW {
        return window;
    }
    let side = |all: f32, part: f32, low: f32, high: f32| {
        let room = (all - MARGIN).max(0.);
        (all * part).clamp(low, high).min(room).round()
    };
    Size::new(
        side(window.width, PART.width, LOW.width, HIGH.width),
        side(window.height, PART.height, LOW.height, HIGH.height),
    )
}
/// Width of a page body inside the dialog, scrollbar lane included.
pub(crate) fn body_width(window: Size) -> f32 {
    let frame = if window.width < NARROW {
        0.
    } else {
        NAV + 2. * EDGE
    };
    dialog_size(window).width - frame - 2. * INSET
}
/// The content of a page beside the lane of its scrollbar. The lane is there on every
/// page, so all of them end at one line and the bar covers nothing.
fn beside_lane<'a>(content: impl Into<El<'a>>) -> El<'a> {
    let content = container(content).id(BODY).width(Fill);
    let lane = Padding::ZERO.right(SCROLLBAR + SCROLL_GAP);
    container(content).padding(lane).width(Fill).into()
}
/// Vertical scroller for a settings page body.
pub(crate) fn pane<'a>(content: impl Into<El<'a>>) -> Scroll<'a> {
    scroll(beside_lane(content)).height(Fill)
}
/// A page with its buttons right below what it says. In a low window that part scrolls,
/// and the buttons stay in view.
pub(crate) fn pinned<'a>(body: El<'a>, bar: Option<El<'a>>, width: f32, c: Ink) -> El<'a> {
    let body = container(container(body).max_width(width)).width(Fill);
    let body = scroll(beside_lane(body.padding(Padding::ZERO.bottom(4)))).width(Fill);
    let body = more_below(body, PINNED, 0., c.bg, c);
    let lane = Padding::ZERO.right(SCROLLBAR + SCROLL_GAP).bottom(INSET);
    let bar: El = match bar {
        Some(bar) => container(container(bar).max_width(width))
            .width(Fill)
            .padding(lane.top(16))
            .into(),
        None => space().height(INSET).into(),
    };
    squeeze([body, bar], 0, 0.)
}
/// A page of the settings.
pub(crate) struct Leaf {
    pub title: &'static str,
    pub sign: &'static str,
    pub page: Page,
    /// Pages that share `Page::Settings` are told apart by their tab.
    pub tab: Option<SettingsTab>,
    /// Other words it is looked for with.
    pub words: &'static str,
    /// Stands apart from the pages above it.
    apart: bool,
}
impl Leaf {
    const fn tab(title: &'static str, sign: &'static str, tab: SettingsTab) -> Self {
        Self {
            title,
            sign,
            page: Page::Settings,
            tab: Some(tab),
            words: "",
            apart: false,
        }
    }
    const fn page(title: &'static str, sign: &'static str, page: Page) -> Self {
        Self {
            title,
            sign,
            page,
            tab: None,
            words: "",
            apart: false,
        }
    }
    const fn words(self, words: &'static str) -> Self {
        Self { words, ..self }
    }
    const fn apart(self) -> Self {
        Self {
            apart: true,
            ..self
        }
    }
    pub fn open(&self) -> Msg {
        self.tab.map_or(Msg::Page(self.page), Msg::Preferences)
    }
}
pub(crate) static PAGES: [Leaf; 13] = [
    Leaf::tab("Genel", "settings", SettingsTab::General)
        .words("ayar açılış taslak devam bildirim ses içerik uyarı kota editör düzenleyici terminal kabuk powershell cmd bash zsh tercih uyku tepsi tray simge arka plan windows ile başla her yerden çağır tuş"),
    Leaf::tab("Görünüm", "sun", SettingsTab::Look)
        .words("ayar tema renk mod vurgu arka plan ön plan koyu açık yazı punto boyut büyüt yakınlaştır saat gösterge"),
    Leaf::tab("Sohbet", "chat", SettingsTab::Chat)
        .words("ayar özet düşünme işlem adım ayrıntı alt ajan enter gönder sıra yeni satır tarayıcı chrome"),
    Leaf::tab("Kişiselleştirme", "person", SettingsTab::Persona)
        .words("ayar üslup ton samimi coşku emoji uzunluk yanıt dili özel talimat custom instructions hakkında bellek hafıza hatırla memory not"),
    Leaf::tab("Kısayollar", "key", SettingsTab::Keys).words("ayar tuş klavye"),
    Leaf::tab("Çalışma kopyaları", "branch", SettingsTab::Copies)
        .words("ayar kopyalar worktree çalışma ağacı klasör boyut yer sil kaldır temizle"),
    Leaf::tab("Eski sohbetler", "clock", SettingsTab::Storage)
        .words("ayar silme süre gün sınır boyut gb yer disk arşiv sakla otomatik temizlik cleanup"),
    Leaf::tab("Eşitleme", "swap", SettingsTab::Sync)
        .words("ayar aynı iki bilgisayar pc senkron senkronizasyon sync taşı ortak yedek geri al"),
    Leaf::tab("Talimatlar ve bakım", "shield", SettingsTab::Tools)
        .words("ayar araçlar mcp sunucu beceri skill talimat claude.md agents.md gemini.md şablon kural kalıcı izin komut alt ajan eklenti bakım temizlik önbellek"),
    Leaf::page("Bağlantılar", "link", Page::Connections)
        .words("ayar sağlayıcı kurulum giriş hesap program api anahtar")
        .apart(),
    Leaf::page("Kullanım", "bars", Page::Usage).words("ayar kota hak sınır token ücret"),
    Leaf::page("Uzak erişim", "phone", Page::Remote).words("ayar telefon paylaşım tailscale ssh"),
    Leaf::tab("Hakkında", "info", SettingsTab::About)
        .words("ayar sürüm güncelleme tanı günlük hata bildir")
        .apart(),
];
fn leaf(tab: SettingsTab) -> &'static Leaf {
    let mut all = PAGES.iter();
    all.find(|leaf| leaf.tab == Some(tab))
        .expect("a page for every tab")
}

impl App {
    fn leaf(&self) -> &'static Leaf {
        let mut all = PAGES.iter();
        let shown = |leaf: &&Leaf| {
            leaf.page == self.page && leaf.tab.is_none_or(|tab| tab == self.preferences)
        };
        all.find(shown).unwrap_or(&PAGES[0])
    }
    pub fn settings_shell(&self, c: Ink) -> El<'_> {
        let narrow = self.width < NARROW;
        let index = narrow && self.settings_index;
        let mut layout = row![].height(Fill);
        if !narrow || index {
            layout = layout.push(anew(PAGES.len() as u64, self.settings_nav(narrow, c)))
        }
        if self.extra.sought.on() && !index {
            layout = layout.push(anew(PAGES.len() as u64 + 1, self.sought_page(c)))
        } else if !index {
            let shown = PAGES
                .iter()
                .position(|leaf| std::ptr::eq(leaf, self.leaf()));
            let page = self.settings_page(self.leaf(), narrow, c);
            layout = layout.push(anew(shown.unwrap_or(0) as u64, page))
        }
        let size = dialog_size(Size::new(self.width, self.height));
        // The page must not cover the line around the dialog.
        let (rim, line, corner) = match narrow {
            true => (0., Color::TRANSPARENT, 0.),
            false => (EDGE, c.rim(), CORNER),
        };
        let dialog = opaque(
            container(layout)
                .id(DIALOG)
                .padding(rim)
                .width(size.width)
                .height(size.height)
                .style(move |_| surface(c.panel, line, corner)),
        );
        stack![
            self.scrim(Msg::SettingsDone, true),
            container(dialog).center(Fill)
        ]
        .into()
    }
    fn settings_nav(&self, narrow: bool, c: Ink) -> El<'_> {
        let close = narrow.then(|| tool("close", "Ayarları kapat", Msg::SettingsDone, c));
        let head = row![
            text("Ayarlar")
                .color(c.fg)
                .size(18)
                .font(weight(Weight::Semibold))
                .width(Fill),
            close
        ]
        .align_y(Center)
        .height(40)
        .padding([0, 10]);
        let here = self.leaf();
        let list = PAGES.iter().fold(Column::new().spacing(2), |list, leaf| {
            let chosen = !narrow && std::ptr::eq(leaf, here);
            let gap = leaf.apart.then(|| space().height(10));
            list.push(gap)
                .push(entry(leaf.sign, leaf.title, leaf.open(), chosen, c))
        });
        let list = crate::smooth::smooth(
            scroll_beside(list, SCROLL_GAP).id(INDEX).height(Fill),
            self.moves(),
        );
        let list: El = match narrow && self.extra.sought.on() {
            true => self.sought_list(c),
            false => list,
        };
        let find = self.sought_field(c);
        container(column![head, find, list].spacing(8))
            .padding(12)
            .height(Fill)
            .width(if narrow { Fill } else { NAV.into() })
            .into()
    }
    fn settings_page(&self, leaf: &'static Leaf, narrow: bool, c: Ink) -> El<'_> {
        let reset = leaf
            .tab
            .filter(|&tab| !self.prefs.changed(tab).0.is_empty());
        let (back, title) = match self.far_head(c) {
            Some([back, title]) => (Some(back), title),
            None => {
                let index = || tool("back", "Ayar sayfaları", Msg::SettingsIndex, c);
                (narrow.then(index), title(leaf.title, c))
            }
        };
        let head = row![
            // The arrow stands on the edge of the page.
            back.map(|back| bleed(back, 9.)),
            title,
            tool("close", "Ayarları kapat", Msg::SettingsDone, c)
        ]
        .align_y(Center)
        .spacing(4);
        let error =
            (!self.settings_error.is_empty()).then(|| label(self.settings_error.as_str(), c.red));
        // Under the last card, away from the cross that closes the window.
        let reset = reset.map(|tab| {
            let words = match tab {
                SettingsTab::Keys => "Tüm kısayollarda varsayılana dön",
                _ => "Bu sayfayı ilk haline döndür",
            };
            bleed(press(words, Look::Plain, Some(Msg::Defaults(tab))), 8.)
        });
        let body = match (leaf.page, leaf.tab) {
            (Page::Remote, _) => self.ssh_settings(c),
            (Page::Usage, _) => self.usage_view(c),
            (Page::Connections, _) if self.current().ssh.is_some() => {
                form(self.far_connections(c), reset)
            }
            (Page::Connections, _) => form(self.connection_page(c), reset),
            (_, Some(SettingsTab::Look)) => form(self.look_settings(c), reset),
            (_, Some(SettingsTab::Chat)) => form(self.chat_settings(c), reset),
            (_, Some(SettingsTab::Persona)) => form(self.persona_settings(c), reset),
            (_, Some(SettingsTab::Keys)) => form(self.key_table(c), reset),
            (_, Some(SettingsTab::Copies)) => form(self.copies_page(c), reset),
            (_, Some(SettingsTab::Storage)) => form(self.storage_page(c), reset),
            (_, Some(SettingsTab::Sync)) => form(self.alike_page(c), reset),
            (_, Some(SettingsTab::Tools)) => form(self.tools_page(c), reset),
            (_, Some(SettingsTab::About)) => form(self.about(c), reset),
            _ => form(self.general_settings(c), reset),
        };
        let corners = match narrow {
            true => Radius::new(0.),
            false => Radius::new(CORNER - EDGE).top_left(0.).bottom_left(0.),
        };
        // The page keeps its place in the list, so an error that comes and
        // goes does not send it back to its top.
        let head = column![head, error].spacing(10);
        // What has been scrolled away goes under a line, not into nothing.
        let body = crate::smooth::smooth(crate::fade::ruled(body, c.edge), self.moves());
        let body = self.turns_tab(body, c);
        container(column![head, body].spacing(14))
            .padding(iced::Padding::from([16., INSET]).bottom(0))
            .height(Fill)
            .width(Fill)
            .style(move |_| {
                let mut look = surface(c.bg, Color::TRANSPARENT, 0.);
                look.border.radius = corners;
                look
            })
            .into()
    }
}
/// The name of a page.
pub(crate) fn title(words: &str, c: Ink) -> El<'_> {
    let words = crate::fit::fit(words).size(18.).color(c.fg);
    words.font(weight(Weight::Semibold)).width(Fill).into()
}
/// A page that scrolls as a whole.
fn form<'a>(content: El<'a>, last: Option<El<'a>>) -> El<'a> {
    let content = container(column![content, last].spacing(18)).width(Fill);
    pane(content.padding(iced::Padding::ZERO.top(4).bottom(INSET)))
        .id(PREFERENCES)
        .into()
}
