//! The page on which this computer is shared: how it goes, which chats, and
//! while it is open its address, who asks to be let in and who is.
use super::{
    panel::{Control, msg},
    *,
};
use crate::lang::text;
use crate::{
    app::Msg,
    bleed::bleed,
    fit,
    kit::{
        self, Act, Look, badge, copied, fold, heading, lamp, notice, press, setting, sheet, steps,
        switch, tick,
    },
    layer::focusable,
    preferences::{pane, pinned},
    remote::Remote,
    theme::{Ink, control, surface, weight},
    view::{El, glyph, small},
};
use Control::*;
use huddlemux_core::time;
use iced::{
    Alignment::Center,
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{button, column, container, row, svg},
};
#[cfg(test)]
mod tests;

const WIDTH: f32 = 640.;
/// The end of a share is near from here on, in seconds.
const SOON: u64 = 900;
/// Side of a square of the code. Phones read it from an arm's length.
const DOT: f32 = 4.;

impl Remote {
    /// The address while this computer is shared.
    pub(crate) fn shared_at(&self) -> Option<&str> {
        #[cfg(any(test, feature = "visual-test"))]
        if let Some(sample) = self.live.sample.as_ref().filter(|s| s.open) {
            return Some(sample.url);
        }
        self.host.as_deref().map(|h| h.url.as_str())
    }
    /// The seconds until the share ends by itself.
    fn share_left(&self) -> u64 {
        #[cfg(any(test, feature = "visual-test"))]
        if let Some(sample) = &self.live.sample {
            return sample.left;
        }
        self.host.as_deref().map_or(0, |h| h.left().as_secs())
    }
}
fn title<'a>(words: &'a str, more: &'a str, c: Ink) -> El<'a> {
    let words = text(words).size(15).color(c.fg);
    let more = text(more).size(13).line_height(1.45).color(c.muted);
    column![words.font(weight(Weight::Semibold)), more]
        .spacing(4)
        .into()
}
fn act<'a>(title: &'static str, look: Look, control: Control) -> El<'a> {
    press(title, look, Some(msg(control)))
}
/// The address as a picture, on white in every theme so that a camera reads
/// it. Its squares are whole pixels of the screen.
fn code<'a>(url: &str) -> Option<El<'a>> {
    let code = qrcode::QrCode::new(url).ok()?;
    let n = code.width();
    let all = n + 8;
    let mut lines = String::new();
    for y in 0..n {
        for x in 0..n {
            if code[(x, y)] == qrcode::Color::Dark {
                lines.push_str(&format!("M{} {}h1v1h-1z", x + 4, y + 4))
            }
        }
    }
    let picture = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {all} {all}" shape-rendering="crispEdges"><path d="{lines}"/></svg>"#
    );
    let scale = crate::graphics::scale();
    let side = all as f32 * (DOT * scale).round() / scale;
    let picture = svg(svg::Handle::from_memory(picture.into_bytes()));
    let face = container(picture.width(side).height(side));
    Some(
        face.style(|_| surface(Color::WHITE, Color::WHITE, 8.))
            .into(),
    )
}
/// The six digits in two halves, as people compare them.
fn halves(code: &str) -> String {
    match code.split_at_checked(3) {
        Some((left, right)) => format!("{left} {right}"),
        None => code.into(),
    }
}
/// What a device may do, in one line.
pub(super) fn says(rights: Rights) -> String {
    let more = [
        (rights.write, "mesaj gönderir"),
        (rights.cancel, "yanıtı durdurur"),
        (rights.decide && !rights.approve, "belge izni verir"),
        (rights.approve, "izinleri onaylar"),
    ];
    let more: Vec<_> = more.iter().filter(|(on, _)| *on).map(|v| v.1).collect();
    match more.as_slice() {
        [] => "Yalnızca izler".into(),
        [one] => format!("İzler ve {one}"),
        [all @ .., last] => format!("İzler, {} ve {last}", all.join(", ")),
    }
}
/// The switches for what a device may do besides watching.
fn choices<'a>(rights: Rights, to: impl Fn(Right) -> Control, c: Ink) -> El<'a> {
    let all = [
        (
            "Mesaj göndersin",
            "Yalnızca doğrudan API sohbetlerinde. Ücret doğabilir.",
            Right::Write,
        ),
        (
            "Yanıtı durdursun",
            "Süren yanıtı telefondan keser.",
            Right::Cancel,
        ),
        (
            "Belge okumaya izin versin",
            "Yalnızca README.md gibi belgeleri okuma izni. Diğer izinler bu bilgisayarda kalır.",
            Right::Decide,
        ),
        (
            "İzinleri onaylasın",
            "İstek telefonda tam görünür: komutlar, dosya değişiklikleri, yollar. Bir kez izin verir ya da reddeder, soruları yanıtlar. Paylaşım bitene kadar bağlı kalır.",
            Right::Approve,
        ),
    ];
    let rows = all.map(|(name, hint, right)| {
        let on = switch(rights.has(right), msg(to(right)), c);
        setting(name, hint, on, c)
    });
    column(rows).spacing(12).into()
}
impl App {
    pub fn share_page(&self, c: Ink) -> El<'_> {
        let r = &self.remote;
        let ui = &r.live;
        let error = (!r.error.is_empty()).then(|| notice("warn", c.red, r.error.as_str(), c));
        if ui.working.is_none()
            && r.shared_at().is_none()
            && let Some((login, url)) = ui.offer()
        {
            let (body, bar) = self.share_choice(login, url, c);
            let body = column![error, body].spacing(18);
            return pinned(body.into(), Some(bar), WIDTH, c);
        }
        let body: El = if let Some(words) = ui.working {
            let line = row![
                glyph("clock", c.muted, 15.),
                text(words).size(13).color(c.fg)
            ];
            line.spacing(8).align_y(Center).into()
        } else if let (Some(url), Some(hub)) = (r.shared_at(), &ui.hub) {
            self.share_open_view(url, hub, c)
        } else {
            self.share_start(c)
        };
        let body = column![error, body].spacing(18).max_width(WIDTH);
        pane(body.padding(Padding::ZERO.bottom(24))).into()
    }
    fn share_start(&self, c: Ink) -> El<'_> {
        let told = &self.remote.notice;
        let told = (!told.is_empty() && !self.remote.online)
            .then(|| notice("check", c.success, told.as_str(), c));
        let about = title(
            "Sohbetlerini telefonundan izle",
            "Seçtiğin sohbetler, Tailscale ağındaki kendi cihazlarının tarayıcısında açılır. Bu bilgisayar uyanık ve Huddlemux açık kalmalı.",
            c,
        );
        let list = steps(
            [
                ("Paylaşılacak sohbetleri seç.", Act::None),
                ("Çıkan adresi telefonunda aç ya da kodunu okut.", Act::None),
                ("İki ekrandaki sayı aynıysa burada eşleştir.", Act::None),
            ],
            c,
        );
        let t = self.current();
        let go: El = if t.ssh.is_some() {
            let words = "Uzak bilgisayardaki sohbetler paylaşılmaz. Paylaşım bu bilgisayardaki bir projeden başlar.";
            let back = (!self.is_far()).then(|| {
                let back = crate::ssh::message(crate::ssh::Ui::Local);
                row![press("Bu bilgisayara dön", Look::Outline, Some(back))]
            });
            column![notice("info", c.muted, words, c), back]
                .spacing(12)
                .into()
        } else if t.chat.cwd.as_os_str().is_empty() {
            let words = "Önce bir proje klasörü seç.";
            row![
                text(words).size(13).color(c.fg),
                press("Klasör seç", Look::Primary, Some(Msg::Choose))
            ]
            .spacing(12)
            .align_y(Center)
            .into()
        } else {
            let words = "Hazırlık yalnızca Tailscale’i denetler, henüz hiçbir şey paylaşılmaz.";
            row![
                act("Paylaşımı hazırla", Look::Primary, Prepare),
                container(small(words, c.muted)).width(Fill)
            ]
            .spacing(12)
            .align_y(Center)
            .into()
        };
        column![told, about, list, go].spacing(18).into()
    }
    /// Which chats are shared is chosen every time anew.
    fn share_choice(&self, login: &str, url: &str, c: Ink) -> (El<'_>, El<'_>) {
        let ui = &self.remote.live;
        let about = "Yalnızca seçtiklerin açılır, sonradan açtığın sohbetler eklenmez. İçlerinde özel bilgi olabilir. Paylaşım en çok 8 saat sürer.";
        let list = self.share_chats(|id| (ui.selected.contains(&id), Some(Toggle(id)), None), c);
        let go = (!ui.selected.is_empty()).then(|| msg(Start));
        let count = match ui.selected.len() {
            0 => "Henüz sohbet seçilmedi".to_owned(),
            n => format!("{n} sohbet seçili"),
        };
        let acts = row![
            container(small(count, c.muted)).width(Fill),
            act("Vazgeç", Look::Outline, Stop),
            press("Paylaşımı başlat", Look::Primary, go)
        ]
        .spacing(8)
        .align_y(Center);
        let place = format!("Adres {url}\nYalnızca {login} hesabındaki cihazlar açabilir.");
        let page = column![
            title("Hangi sohbetler paylaşılsın?", about, c),
            list,
            small(place, c.muted)
        ];
        (page.spacing(18).into(), acts.into())
    }
    /// Every chat that can be shared, with a tick for the ones that are. `state` tells
    /// this of a chat, and what a press on it does.
    fn share_chats(
        &self,
        state: impl Fn(u64) -> (bool, Option<Control>, Option<String>),
        c: Ink,
    ) -> El<'_> {
        let rows = self.tabs.iter().filter(|t| shareable(t)).map(|t| {
            let (on, press, scope) = state(t.id);
            let name = fit::own(&t.title).size(14.).color(c.fg).width(Fill);
            let place = fit::own(self.project_name(t))
                .size(12.)
                .color(c.muted)
                .width(Fill);
            let face = row![
                tick(on.then_some("check"), false, c),
                kit::mark(t.chat.connection.provider(), 18., c),
                column![name, place, scope.map(|v| small(v, c.muted))]
                    .spacing(2)
                    .width(Fill)
            ];
            let press = press.map(msg);
            let face = button(face.spacing(12).align_y(Center))
                .width(Fill)
                .padding([7, 10])
                .on_press_maybe(press.clone())
                .style(|theme, status| control(theme, status, false));
            match press {
                Some(press) => focusable(face.into(), press),
                None => face.into(),
            }
        });
        sheet(rows, Padding::from(4), c)
    }
    fn share_open_view<'a>(&'a self, url: &'a str, hub: &Hub, c: Ink) -> El<'a> {
        let ui = &self.remote.live;
        let s = hub.0.lock().unwrap();
        // Told in minutes: seconds that run draw the eye.
        let left = self.remote.share_left();
        let soon = if left < SOON { c.gold } else { c.muted };
        let left = time::elapsed(left.max(60) / 60 * 60);
        let state = row![
            lamp(c.success),
            text("Paylaşım açık")
                .size(15)
                .font(weight(Weight::Semibold))
                .color(c.fg)
                .width(Fill),
            small(format!("{left} sonra kendiliğinden kapanır"), soon)
        ]
        .spacing(8)
        .align_y(Center);
        let address = copied(url, "Adresi kopyala", true, c);
        let words = format!(
            "Telefonunda bu adresi aç ya da kodu okut. Yalnızca {} hesabındaki cihazlar açabilir. Kodda gizli bilgi yoktur.",
            ui.login
        );
        let acts = row![
            act("Tarayıcıda aç", Look::Outline, Open),
            act("Paylaşımı durdur", Look::Danger, Stop)
        ];
        let words = column![state, address, small(words, c.muted), acts.spacing(8)];
        let card = row![code(url), words.spacing(10).width(Fill)].spacing(18);
        let card = container(card)
            .padding(14)
            .width(Fill)
            .style(move |_| surface(c.layer, c.edge, 12.));
        column![
            self.share_asks(&s, c),
            card,
            self.share_devices(&s, c),
            told(&s, c),
            self.share_shown(&s, c)
        ]
        .spacing(22)
        .into()
    }
    /// The devices that want in. Until one is matched it sees nothing.
    fn share_asks<'a>(&'a self, s: &State, c: Ink) -> Option<El<'a>> {
        let mut all: Vec<_> = s.waiting().collect();
        if all.is_empty() {
            return None;
        }
        all.sort_by_key(|p| p.at);
        let rows = all.into_iter().map(|p| {
            let left = PAIR.saturating_sub(p.at.elapsed()).as_secs();
            let digits = text(halves(&p.code))
                .size(26)
                .font(weight(Weight::Semibold))
                .color(c.fg);
            let more = format!("{}, {} geçerli", p.kind, time::elapsed(left));
            let open = self.remote.live.device.as_deref() == Some(&p.id);
            let told = fold(says(p.proposed), open, msg(Device(p.id.clone())), c);
            let rights = open.then(|| choices(p.proposed, |r| Grant(p.id.clone(), r), c));
            column![
                row![
                    column![digits, small(more, c.muted)].spacing(2).width(Fill),
                    act("Reddet", Look::Outline, Decide(p.id.clone(), false)),
                    act("Eşleştir", Look::Primary, Decide(p.id.clone(), true))
                ]
                .spacing(8)
                .align_y(Center),
                told,
                rights
            ]
            .spacing(6)
            .into()
        });
        let words = "Telefonundaki sayı bununla aynıysa eşleştir. Beklemediğin bir istekse reddet.";
        let body = column![
            row![
                glyph("shield", c.gold, 18.),
                title("Bir cihaz eşleşmek istiyor", words, c)
            ]
            .spacing(10),
            column(rows).spacing(12)
        ]
        .spacing(14);
        Some(
            container(body)
                .padding(14)
                .width(Fill)
                .style(move |_| surface(c.layer, c.gold.scale_alpha(0.6), 12.))
                .into(),
        )
    }
    /// The chats that are shared, or all of them with ticks while they are changed.
    fn share_shown<'a>(&'a self, s: &State, c: Ink) -> El<'a> {
        let changing = self.remote.live.changing;
        let title = if changing {
            "Bitti"
        } else {
            "Sohbetleri değiştir"
        };
        let head = row![
            container(heading("Paylaşılan sohbetler", c)).width(Fill),
            bleed(act(title, Look::Plain, Change), 8.)
        ];
        if !changing {
            return column![head.align_y(Center), chats(s, c)].spacing(8).into();
        }
        let last = s.shared().count() == 1;
        let state = |id| {
            let on = s.shared().any(|shared| shared == id);
            if let Some(slot) = s.slots.iter().find(|p| p.tab == id && p.owner.is_some()) {
                return (false, Some(Review(id)), Some(scope(s, slot)));
            }
            (
                on,
                (!(on && last)).then_some(Share(id)),
                on.then(|| all_devices(s)),
            )
        };
        let review = s
            .slots
            .iter()
            .find(|p| Some(p.tab) == self.remote.live.review && p.owner.is_some())
            .map(|p| {
                let mut devices: Vec<_> = s.devices.values().collect();
                devices.sort_by_key(|d| d.at);
                let mut list = column![
                    small(p.title.clone(), c.fg),
                    small(
                        "Bu sohbeti listedeki ve daha sonra eşleşecek tüm cihazlar görebilir.",
                        c.gold
                    )
                ]
                .spacing(6);
                for device in devices {
                    list = list.push(small(device_label(device), c.muted));
                }
                list.push(
                    row![
                        act("Vazgeç", Look::Outline, Review(p.tab)),
                        act(
                            "Tümüyle paylaş",
                            Look::Primary,
                            Widen(p.tab, p.owner.clone().unwrap(), s.audience())
                        )
                    ]
                    .spacing(6),
                )
            });
        let words = if last {
            "En az bir sohbet paylaşılır. Hepsini kapatmak için paylaşımı durdur."
        } else {
            "İşaretlediğin sohbet hemen açılır, işaretini kaldırdığın hemen kapanır."
        };
        column![
            head.align_y(Center),
            self.share_chats(state, c),
            review,
            small(words, c.muted)
        ]
        .spacing(8)
        .into()
    }
    fn share_devices<'a>(&'a self, s: &State, c: Ink) -> El<'a> {
        if s.devices.is_empty() {
            let words = "Henüz eşleşen cihaz yok. Telefonunda adresi açıp eşleştirme isteyince sayfanın başında bir sayı görünür.";
            return column![heading("Bağlı cihazlar", c), small(words, c.muted)]
                .spacing(8)
                .into();
        }
        let mut all: Vec<_> = s.devices.values().collect();
        all.sort_by_key(|d| d.at);
        let many = all.len() > 1;
        let rows = all.into_iter().map(|d| {
            let id = d.id.clone();
            let open = self.remote.live.device.as_ref() == Some(&id);
            let seen = d.last.elapsed().as_secs();
            let seen = match seen {
                0..20 => "Şu anda bağlı".to_owned(),
                n => format!("Son görülme {}", time::ago(n as i64)),
            };
            // Two of the same kind are told apart by when they came.
            let came = time::now() - d.at.elapsed().as_secs() as i64;
            let name = row![
                text(d.kind).size(14).color(c.fg),
                small(format!("Eşleşme {}", time::clock(came)), c.muted)
            ];
            let words = column![name.spacing(8).align_y(Center), small(seen, c.muted)];
            let head = row![
                glyph("phone", c.muted, 18.),
                words.spacing(2).width(Fill),
                act("Erişimi kes", Look::Remove, Remove(id.clone()))
            ]
            .spacing(12)
            .align_y(Center);
            let told = fold(says(d.rights), open, msg(Device(id.clone())), c);
            let rights = open.then(|| {
                let to = move |right| Allow(id.clone(), right);
                container(choices(d.rights, to, c)).padding(Padding::ZERO.top(6))
            });
            // Under the name, not under the sign.
            let below = container(column![told, rights]).padding(Padding::ZERO.left(30));
            column![head, below].spacing(4).into()
        });
        let list = sheet(rows, Padding::from([12, 14]), c);
        let all = many.then(|| {
            let all = act("Tüm erişimleri kes", Look::Plain, Remove(String::new()));
            bleed(all, 8.)
        });
        let head = row![container(heading("Bağlı cihazlar", c)).width(Fill), all];
        column![head.align_y(Center), list].spacing(8).into()
    }
}
/// What was answered from other devices, the newest first.
fn told<'a>(s: &State, c: Ink) -> Option<El<'a>> {
    let rows = s.told.iter().rev().take(5).map(|told| {
        let words = fit::own(told.words.clone()).size(13.).color(c.fg);
        let at = small(time::clock(told.at), c.muted);
        row![at, words.width(Fill)].spacing(12).into()
    });
    let list = (!s.told.is_empty()).then(|| sheet(rows, Padding::from([8, 14]), c))?;
    let words = "Hepsi bu bilgisayarda, Huddlemux klasöründeki share-log.txt dosyasında durur.";
    let head = heading("Telefondan verilen yanıtlar", c);
    Some(column![head, list, small(words, c.muted)].spacing(8).into())
}
fn device_label(d: &super::Device) -> String {
    let came = time::now() - d.at.elapsed().as_secs() as i64;
    format!("{} · {}", d.kind, time::clock(came))
}
fn all_devices(s: &State) -> String {
    if crate::lang::english() {
        format!("All paired devices ({})", s.devices.len())
    } else {
        format!("Tümü · {} cihaz", s.devices.len())
    }
}
fn scope(s: &State, slot: &Slot) -> String {
    let Some(owner) = &slot.owner else {
        return all_devices(s);
    };
    let device = s
        .devices
        .values()
        .find(|d| &d.id == owner)
        .map(device_label)
        .unwrap_or_default();
    if crate::lang::english() {
        format!("Only this phone · {device}")
    } else {
        format!("Yalnız bu telefon · {device}")
    }
}
fn chats<'a>(s: &State, c: Ink) -> El<'a> {
    let rows = s.slots.iter().map(|p| {
        let name = fit::own(p.title.clone()).size(14.).color(c.fg).width(Fill);
        let place = fit::own(p.project.clone())
            .size(12.)
            .color(c.muted)
            .width(Fill);
        let api = p.connection.api().then(|| badge("API", c.gold));
        row![
            kit::mark(p.connection.provider(), 18., c),
            column![name, place, small(scope(s, p), c.muted)]
                .spacing(2)
                .width(Fill),
            api
        ]
        .spacing(12)
        .align_y(Center)
        .into()
    });
    sheet(rows, Padding::from([10, 14]), c)
}
