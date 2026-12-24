//! The way to another computer: its address, the key, who it is, and the
//! project to work in. A saved one is changed with the first of these.
use super::{computers::folder, *};
use crate::lang::text;
use crate::{
    fit::fit,
    kit::{Act, Look, command, field, fold, heading, labelled, notice, press, sheet, steps},
    layer::focusable,
    preferences::{far_programs, pinned},
    theme::{Ink, control, surface, weight},
    view::{El, glyph, line, small},
};
use huddlemux_core::editors::plain;
use iced::{
    Alignment::{Center, Start},
    Color,
    Length::Fill,
    Padding,
    font::Weight,
    widget::{Row, button, column, container, row, space},
};

/// The fields of the form, by their numbers.
pub(super) const FIELDS: [&str; 4] = ["ssh-name", "ssh-title", "ssh-user", "ssh-port"];
/// Lines longer than this are hard to read.
pub(super) const WIDTH: f32 = 640.;
/// Side of the number of a step.
const NUMBER: f32 = 22.;
pub(super) const RELEASES: &str = "https://github.com/deadfellow34/huddlemux/releases";

impl State {
    /// Which of the steps is in view, the project being the last.
    pub(super) fn place(&self) -> u64 {
        match (self.hello.is_null(), self.step) {
            (false, _) => 3,
            // The computer let us in, so only the last step is left.
            _ if self.install.shows(self.testing) => 3,
            (_, Step::Device) => 0,
            (_, Step::Key) => 1,
            (_, Step::Verify) => 2,
        }
    }
}
/// The steps in one line. The ones that are behind have a tick, and each can
/// be opened again.
fn stages<'a>(s: &State, c: Ink) -> El<'a> {
    let here = s.place() as usize;
    let all = [
        ("Bilgisayar", Some(Step::Device)),
        ("Anahtar", Some(Step::Key)),
        ("Kimlik", Some(Step::Verify)),
        ("Proje", None),
    ];
    let mut bar = Row::new().spacing(4).align_y(Center);
    for (i, (name, step)) in all.into_iter().enumerate() {
        if i > 0 {
            bar = bar.push(container(line(c)).width(Fill).max_width(28))
        }
        let (fill, edge, ink) = match i.cmp(&here) {
            std::cmp::Ordering::Less => (Color::TRANSPARENT, c.strong, c.mint),
            std::cmp::Ordering::Equal => (c.fg, c.fg, c.bg),
            std::cmp::Ordering::Greater => (Color::TRANSPARENT, c.edge, c.muted),
        };
        let number: El = if i < here {
            glyph("check", ink, 12.)
        } else {
            let number = text(i + 1).size(12).color(ink);
            number.font(weight(Weight::Semibold)).into()
        };
        let number = container(number)
            .center(NUMBER)
            .style(move |_| surface(fill, edge, NUMBER / 2.));
        let (tone, strength) = if i == here {
            (c.fg, Weight::Semibold)
        } else {
            (c.muted, Weight::Normal)
        };
        let name = text(name).size(13).color(tone).font(weight(strength));
        let name = name.wrapping(text::Wrapping::None);
        let face = container(row![number, name].spacing(8).align_y(Center)).padding([4, 6]);
        let step = step.filter(|_| i != here && !s.busy());
        bar = bar.push(match step.map(|step| message(Ui::Step(step))) {
            Some(msg) => {
                let face = button(face).padding(0).on_press(msg.clone());
                let face = face.style(|theme, status| control(theme, status, false));
                focusable(face.into(), msg)
            }
            None => El::from(face),
        })
    }
    bar.into()
}
pub(super) fn title<'a>(words: impl Into<String>, more: impl Into<String>, c: Ink) -> El<'a> {
    let words = text(words.into()).size(15).color(c.fg);
    let more = text(more.into()).size(13).line_height(1.45).color(c.muted);
    column![words.font(weight(Weight::Semibold)), more]
        .spacing(4)
        .into()
}
impl App {
    /// What stands over the way: a new computer, or the one that is changed.
    pub(super) fn way_title(&self) -> &str {
        let s = &self.ssh;
        // One that has let us in is not being changed, whatever is left to do there.
        let inside = !s.hello.is_null() || s.install.shows(s.testing);
        let known = inside || s.edit.is_none();
        match known && !s.form.name.is_empty() {
            _ if s.guide && s.edit.is_none() => "Bilgisayar ekle",
            true => &s.form.name,
            false => "Bilgisayarı düzenle",
        }
    }
    pub(super) fn way_page(&self, c: Ink) -> El<'_> {
        let s = &self.ssh;
        let stages = s.guide.then(|| container(stages(s, c)).max_width(WIDTH));
        let (body, bar) = match s.place() {
            _ if s.install.shows(s.testing) => self.install_step(c),
            0 => self.device_step(c),
            1 => self.key_step(c),
            2 => self.identity_step(c),
            _ => self.project_step(c),
        };
        // Under a field it is told what is wrong with it.
        let (sign, tone) = if transport::unknown(&s.error) {
            ("info", c.gold)
        } else {
            ("warn", c.red)
        };
        let error = (!s.error.is_empty() && s.flaw.is_none()).then(|| {
            let words = transport::told(&s.error, &s.form.address());
            notice(sign, tone, words, c)
        });
        let body = column![error, body].spacing(18);
        let page = pinned(body.into(), bar, WIDTH, c);
        column![stages, page].spacing(14).height(Fill).into()
    }
    /// The buttons of a step, or how it goes while there is an answer to wait
    /// for. Both take the same room.
    pub(super) fn go<'a>(&self, acts: impl IntoIterator<Item = El<'a>>, c: Ink) -> El<'a> {
        if let Some(goes) = self.install_goes(c) {
            return goes;
        }
        if !self.ssh.testing {
            let bar = row![space().width(Fill)];
            let acts = acts.into_iter().fold(bar, Row::push);
            return acts.spacing(8).align_y(Center).into();
        }
        let words = if self.ssh.hello.is_null() {
            format!("{} bağlanıyor…", self.ssh.form.address())
        } else {
            "Proje açılıyor…".into()
        };
        row![
            glyph("clock", c.muted, 15.),
            fit(words).size(13.).color(c.fg).width(Fill),
            press("İptal", Look::Outline, Some(message(Ui::Abort)))
        ]
        .spacing(8)
        .align_y(Center)
        .into()
    }
    fn device_step(&self, c: Ink) -> (El<'_>, Option<El<'_>>) {
        let s = &self.ssh;
        let f = &s.form;
        let known = s.edit.is_some();
        let input = |i: u8, name: &'static str, hint: &str, value: &str| {
            let mut input = field(hint, value).id(FIELDS[i as usize]);
            if !s.testing {
                input = input
                    .on_input(move |v| message(Ui::Field(i, v)))
                    .on_submit(message(if known { Ui::Save } else { Ui::Next }))
            }
            let wrong = s.error.as_str();
            labelled(name, input, (s.flaw == Some(i)).then_some(wrong), c)
        };
        let guess = f.guess();
        let guess = if guess.is_empty() { "Ofis" } else { &guess };
        let form = column![
            row![
                input(HOST, "Adres", "örn. deniz@ofis.ornek.ts.net", &f.host),
                container(input(PORT, "Port", "22", &f.port)).width(96)
            ]
            .spacing(12)
            .align_y(Start),
            row![
                input(USER, "Kullanıcı", "örn. deniz", &f.user),
                input(
                    NAME,
                    "Listedeki adı (boşsa adresten alınır)",
                    guess,
                    &f.name
                )
            ]
            .spacing(12)
            .align_y(Start),
        ]
        .spacing(14);
        let go = |title, look, ui| press(title, look, Some(message(ui)));
        if known {
            let saved = s.edit.as_ref().and_then(|id| s.saved(id));
            let same = saved == Some(f);
            let keep = (!same).then(|| message(Ui::Save));
            let acts = [
                press("Kaydet", Look::Outline, keep),
                go("Bağlan", Look::Primary, Ui::Test(None)),
            ];
            let ready = s.guide.then(|| ready(s.install.stocked(), c));
            let page = column![form, ready].spacing(18);
            return (page.into(), Some(self.go(acts, c)));
        }
        let acts = [
            go("Doğrudan bağlan", Look::Outline, Ui::Test(None)),
            go("Devam", Look::Primary, Ui::Next),
        ];
        let about = "Oraya SSH ile zaten bağlanabiliyorsan doğrudan bağlan, yoksa sıradaki adımlar anahtarını ve bilgisayarın kimliğini hazırlar.";
        let page = column![
            title("Hangi bilgisayara bağlanacaksın?", about, c),
            column![form, self.devices(c)].spacing(8),
            ready(s.install.stocked(), c)
        ];
        (page.spacing(18).into(), Some(self.go(acts, c)))
    }
    /// The devices that Tailscale sees, to pick one instead of typing it.
    fn devices(&self, c: Ink) -> El<'_> {
        let s = &self.ssh;
        let open = s.listing || !s.peers.is_empty() || !s.hint.is_empty();
        let all = s.peers.iter().fold(Row::new(), |all, name| {
            let pick = message(Ui::Field(DEVICE, name.clone()));
            all.push(press(name, Look::Outline, Some(pick)))
        });
        let found = (!s.peers.is_empty()).then(|| all.spacing(6).wrap().vertical_spacing(6));
        let words = if s.listing {
            "Cihazlar okunuyor…"
        } else {
            &s.hint
        };
        let words = (!words.is_empty()).then(|| small(words, c.muted));
        let fold = fold("Tailscale cihazlarından seç", open, message(Ui::Peers), c);
        column![fold, words, found].spacing(6).into()
    }
    fn key_step(&self, c: Ink) -> (El<'_>, Option<El<'_>>) {
        let s = &self.ssh;
        let copy = press(
            "Açık anahtarı kopyala",
            Look::Outline,
            Some(message(Ui::PublicKey)),
        );
        let make = "Anahtarın yoksa bu bilgisayarın terminalinde oluştur. Önerilen konumu kabul et, var olan anahtarın üzerine yazma.";
        let list = steps(
            [
                (make, Act::Below(command("ssh-keygen -t ed25519", false, c))),
                ("Yalnızca açık anahtarı kopyala.", Act::Beside(copy)),
                (
                    "Uzak bilgisayarda bu komutu çalıştır, 3’e bas ve anahtarı yapıştır.",
                    Act::Beside(command("huddlemux ssh", false, c)),
                ),
            ],
            c,
        );
        let bare = "Orada henüz Huddlemux yoksa anahtarı oradaki hesabın ~/.ssh/authorized_keys dosyasına kendin ekle. Windows’ta yönetici hesabının dosyası C:\\ProgramData\\ssh\\administrators_authorized_keys.";
        let hint = (!s.hint.is_empty()).then(|| notice("info", c.gold, s.hint.as_str(), c));
        let full = "Eklediğin anahtar o hesaba tam SSH erişimi verir. Özel anahtarını hiçbir yere yapıştırma.";
        // Whose computer it is was checked before the key was refused.
        let (on, ui) = match transport::refused(&s.error) {
            true => ("Yeniden bağlan", Ui::Test(None)),
            false => ("Devam", Ui::Next),
        };
        let acts = [
            press("Geri", Look::Outline, Some(message(Ui::Step(Step::Device)))),
            press(on, Look::Primary, Some(message(ui))),
        ];
        let about = "SSH burada parola sormaz, anahtarla girer. Uzak bilgisayara zaten anahtarla giriyorsan bu adımı geç.";
        let page = column![
            title("Bu bilgisayarın anahtarı", about, c),
            list,
            small(bare, c.muted),
            hint,
            notice("shield", c.gold, full, c)
        ];
        (page.spacing(18).into(), Some(self.go(acts, c)))
    }
    fn identity_step(&self, c: Ink) -> (El<'_>, Option<El<'_>>) {
        let s = &self.ssh;
        let back = press("Geri", Look::Outline, Some(message(Ui::Step(Step::Key))));
        if transport::changed(&s.error) {
            let again = press("Yeniden dene", Look::Outline, Some(message(Ui::Next)));
            let about = "Bu, sistem yeniden kurulunca da olur, araya biri girince de. Değişikliği sen yapmadıysan güven kaydını silme ve bağlanma.";
            let page = column![
                title("Önce uzak bilgisayarda neyin değiştiğini öğren", about, c),
                self.moved(c)
            ];
            return (page.spacing(18).into(), Some(self.go([back, again], c)));
        }
        let about = if transport::unknown(&s.error) {
            "Gerçekten uzak bilgisayara ulaştığından emin ol."
        } else {
            "İlk bağlantıda gerçekten uzak bilgisayara ulaştığından emin ol. Daha önce bağlandıysan bu adımı geç."
        };
        let body: El = if let Ok(line) = wizard::trust(&s.form) {
            let list = steps(
                [
                    (
                        "Bu bilgisayarın terminalinde çalıştır.",
                        Act::Below(command(line, true, c)),
                    ),
                    (
                        "Gösterdiği ED25519 parmak izini uzak bilgisayarın kendi ekranındakiyle karşılaştır. Orada bu komut gösterir.",
                        Act::Beside(command("huddlemux ssh", false, c)),
                    ),
                    (
                        "Aynıysa “yes” yazıp Enter’a bas. Farklıysa dur, bağlanma.",
                        Act::None,
                    ),
                ],
                c,
            );
            let more = match s.install.stocked() {
                true => {
                    "Anahtarın parolalıysa önce ssh-agent’a ekle. Komut yalnızca huddlemux programını bulamadığını söylüyorsa devam edebilirsin, orada yoksa buradan kurulur."
                }
                false => {
                    "Anahtarın parolalıysa önce ssh-agent’a ekle. Komut yalnızca huddlemux programını bulamadığını söylüyorsa devam edebilirsin, Huddlemux kullanıcı klasöründeki kurulumu da dener."
                }
            };
            let bare = "Orada henüz Huddlemux yoksa aynı parmak izini orada bu komut gösterir. Windows’ta dosya C:\\ProgramData\\ssh klasöründedir.";
            let print = "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub";
            let bare = column![small(bare, c.muted), command(print, true, c)].spacing(8);
            column![list, bare, small(more, c.muted)].spacing(14).into()
        } else {
            let words = "Önce ilk adımda adresi ve kullanıcıyı doldur.";
            notice("info", c.gold, words, c)
        };
        let go = press("Bağlan", Look::Primary, Some(message(Ui::Next)));
        let page = column![title("Uzak bilgisayarın kimliği", about, c), body];
        (page.spacing(18).into(), Some(self.go([back, go], c)))
    }
    /// The way on for somebody who knows why the key changed. No command is in view
    /// before that was said.
    fn moved(&self, c: Ink) -> El<'_> {
        let s = &self.ssh;
        let head = fold("Sistemi ben yeniden kurdum", s.moved, message(Ui::Moved), c);
        let line = wizard::forget(&s.form).ok().filter(|_| s.moved);
        let list = line.map(|line| {
            let anew = message(Ui::Anew);
            steps(
                [
                    (
                        "Uzak bilgisayarın başında bu komutu çalıştır, yeni parmak izi orada yazar.",
                        Act::Beside(command("huddlemux ssh", false, c)),
                    ),
                    (
                        "Bu bilgisayarın terminalinde eski kimliğin kaydını sil.",
                        Act::Below(command(line, false, c)),
                    ),
                    (
                        "Yeni kimliği ilk bağlantıdaki gibi karşılaştır.",
                        Act::Beside(press("Kimliği doğrula", Look::Outline, Some(anew))),
                    ),
                ],
                c,
            )
        });
        column![head, list].spacing(12).into()
    }
    fn project_step(&self, c: Ink) -> (El<'_>, Option<El<'_>>) {
        let s = &self.ssh;
        let h = &s.hello;
        let system = match get(h, "os").as_str() {
            "macos" => "macOS".to_owned(),
            "linux" => "Linux".to_owned(),
            "windows" => "Windows".to_owned(),
            other => other.to_owned(),
        };
        let about = format!(
            "{} hesabıyla bağlandın. {system} üzerinde Huddlemux {} çalışıyor. Proje salt okunur açılır, yazmayı sen açarsın.",
            get(h, "user"),
            get(h, "version")
        );
        let user = (h["user_install"] == true).then(|| {
            let words =
                "Huddlemux bu hesabın PATH’inde yok, kullanıcı klasöründeki kurulum açıldı.";
            small(words, c.muted)
        });
        let projects = items(&h["projects"]);
        let list: El = if projects.is_empty() {
            let words = match chats::tells(h) {
                true => {
                    "Orada henüz açık bir klasör yok. Aşağıda listelenenlerden birini açman yeter."
                }
                false => "Bu hesapta henüz hazırlanmış proje yok.",
            };
            notice("folder", c.muted, words, c)
        } else {
            let rows = projects.iter().map(|p| self.project(p, c));
            sheet(rows, Padding::from(4), c)
        };
        let again = press(
            "Yenile",
            Look::Outline,
            (!s.busy()).then(|| message(Ui::Test(None))),
        );
        let other = match chats::tells(h) {
            true => {
                "Yeni bir klasörde, orada henüz sohbet yokken, uzak bilgisayarda bu komutu çalıştır ve A’ya bas."
            }
            false => {
                "Projen listede yoksa uzak bilgisayarda, proje klasöründe bu komutu çalıştır ve A’ya bas."
            }
        };
        let more = steps(
            [
                (other, Act::Beside(command("huddlemux ssh", false, c))),
                ("Sonra listeyi yenile.", Act::Beside(again)),
            ],
            c,
        );
        let waits = s.busy().then(|| self.go([], c));
        let programs = column![
            heading("Uzak bilgisayardaki programlar", c),
            far_programs(known(&h["providers"]), c)
        ];
        let page = column![
            title("Hangi projede çalışacaksın?", about, c),
            self.update_offer(c),
            list,
            self.other_folders(c),
            more,
            programs.spacing(8),
            user
        ];
        (page.spacing(18).into(), waits)
    }
    fn project<'a>(&self, p: &Value, c: Ink) -> El<'a> {
        let dir = plain(&get(p, "dir"));
        let name = crate::fit::own(folder(&dir))
            .size(14.)
            .color(c.fg)
            .width(Fill);
        let words = column![
            name,
            crate::fit::own(dir).size(12.).color(c.muted).width(Fill)
        ];
        let face = row![
            glyph("folder", c.muted, 18.),
            words.spacing(2).width(Fill),
            glyph("next", c.muted, 16.)
        ]
        .spacing(12)
        .align_y(Center);
        let msg = message(Ui::Select(get(p, "id")));
        let msg = (!self.ssh.busy()).then_some(msg);
        let face = button(face)
            .width(Fill)
            .padding([8, 10])
            .style(|theme, status| control(theme, status, false))
            .on_press_maybe(msg.clone());
        match msg {
            Some(msg) => focusable(face.into(), msg),
            None => face.into(),
        }
    }
}
/// The programs that the other computer named, and whether they are there.
pub(super) fn known(v: &Value) -> impl Iterator<Item = (Connection, bool)> + '_ {
    let all = items(v).iter();
    all.filter_map(|p| Some((provider(&get(p, "bin"))?, p["installed"] == true)))
}
/// What has to be done over there first.
fn ready<'a>(stocked: bool, c: Ink) -> El<'a> {
    let (program, folder) = match stocked {
        true => (
            "Huddlemux CLI orada yoksa ya da eskiyse bağlanınca buradan kurarsın. İstersen kendin de kurabilirsin.",
            "Orada sohbeti olan klasörleri bağlanınca buradan açarsın. Yeni bir klasör için orada, klasörde bu komutu çalıştır ve A’ya bas. Adresin de orada yazar.",
        ),
        false => (
            "Huddlemux CLI’ı kur.",
            "Proje klasöründe bu komutu çalıştır ve A’ya bas. Adresin de orada yazar.",
        ),
    };
    let list = steps(
        [
            (
                "Uzaktan girişi aç: Mac’te Paylaşım ayarındaki Uzaktan Oturum Açma, Windows’ta OpenSSH Sunucusu.",
                Act::None,
            ),
            (
                program,
                Act::Beside(press(
                    "İndirme sayfası",
                    Look::Outline,
                    Some(Msg::OpenLink(RELEASES.into())),
                )),
            ),
            (folder, Act::Beside(command("huddlemux ssh", false, c))),
        ],
        c,
    );
    let net =
        "İki bilgisayar da aynı özel ağda olmalı, örneğin Tailscale. SSH portunu internete açma.";
    column![
        heading("Uzak bilgisayar hazır değilse", c),
        container(column![list, small(net, c.muted)].spacing(14))
            .padding(14)
            .width(Fill)
            .style(move |_| surface(c.layer, c.edge, 12.))
    ]
    .spacing(8)
    .into()
}
