use super::*;
use crate::{
    app::Menu,
    composer::Choice,
    kit::{Look, heading, press, press_small},
    navigation::entry,
    theme::Ink,
    view::{El, cut, glyph, line, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{Column, column, container, row},
};

impl App {
    /// The project of a chat by the last part of its folder, on whatever computer.
    /// Empty for a chat of a computer that is no longer connected, and without a folder.
    pub(crate) fn project_name(&self, t: &Tab) -> String {
        let Some(far) = &t.ssh else {
            let name = self.home_of(&t.chat.cwd).file_name();
            return name.unwrap_or_default().to_string_lossy().into_owned();
        };
        let link = self.ssh.links.get(&far.space);
        link.map_or_else(String::new, |l| super::computers::folder(&l.dir).to_owned())
    }
    /// The connections of a chat that runs on another computer.
    pub fn far_connections(&self, c: Ink) -> El<'_> {
        let Some(l) = self.ssh_link() else {
            return small("SSH bağlantısı kapalı.", c.muted);
        };
        let name = &l.profile.name;
        let words = format!(
            "Bu sohbet {name} üzerinde çalışıyor. Programlar da orada kurulu olmalı ve orada giriş yapılmış olmalı."
        );
        let again = press(
            "Yeniden denetle",
            Look::Outline,
            Some(message(Ui::Projects(l.profile.clone()))),
        );
        let top = row![container(small(words, c.muted)).width(Fill), again];
        let list = column![
            heading(format!("{name} üzerindeki programlar"), c),
            crate::preferences::far_programs(super::way::known(&l.providers), c)
        ];
        column![top.spacing(16).align_y(Center), list.spacing(8)]
            .spacing(22)
            .into()
    }
    pub fn computers<'a>(&'a self, c: Ink) -> Column<'a, Msg> {
        let mut col = Column::new().spacing(1);
        let far = self.is_far();
        if !far && (self.current().ssh.is_some() || !self.ssh.profiles.is_empty()) {
            col = col.push(entry(
                "computer",
                "Bu bilgisayar",
                message(Ui::Local),
                self.current().ssh.is_none(),
                c,
            ))
        }
        // The own window of a computer is about that one.
        for p in self.ssh.profiles.iter().filter(|_| !far) {
            col = col.push(entry(
                "server",
                cut(&p.name, 28),
                message(Ui::Test(Some(p.clone()))),
                self.ssh_link().is_some_and(|l| l.profile.id() == p.id()),
                c,
            ))
        }
        if !far {
            col = col.push(entry(
                "plus",
                "Bilgisayar ekle…",
                page(Access::Ssh),
                false,
                c,
            ))
        }
        if let Some(l) = self.ssh_link() {
            col = col.push((!far).then(|| line(c))).push(entry(
                "folder",
                "Uzak proje seç",
                message(Ui::Projects(l.profile.clone())),
                false,
                c,
            ));
            if !l.pipe.closed() {
                col = col
                    .push(entry(
                        "refresh",
                        "Sohbetleri yenile",
                        message(Ui::Refresh),
                        false,
                        c,
                    ))
                    .push(entry(
                        "close",
                        "Bağlantıyı kes",
                        message(Ui::Disconnect(l.profile.id())),
                        false,
                        c,
                    ))
            } else {
                col = col.push(entry(
                    "refresh",
                    "Yeniden bağlan",
                    message(Ui::Reconnect),
                    false,
                    c,
                ))
            }
            col = col.push(entry(
                "settings",
                "Bilgisayarları yönet",
                page(Access::Connect),
                false,
                c,
            ))
        }
        col
    }
    /// Messages cannot be written until the user allows it above the box.
    pub(crate) fn only_read(&self) -> bool {
        let t = self.current();
        let there = t
            .ssh
            .as_ref()
            .is_some_and(|s| !s.lost && s.terminal.is_empty());
        there
            && !t.runs_there()
            && self
                .ssh_link()
                .is_some_and(|l| !l.write && !l.pipe.closed())
    }
    /// One line above the message box: how the chat stands over there, and
    /// what helps when it does not.
    pub fn ssh_status(&self, c: Ink) -> El<'_> {
        let t = self.current();
        let s = t.ssh.as_ref().unwrap();
        let Some(l) = self.ssh_link() else {
            return small("Bağlantı yok", c.muted);
        };
        let name = &l.profile.name;
        let act = |title, ui| Some((title, message(ui)));
        let quiet = act("Yazmayı kapat", Ui::Grant(false));
        let (sign, tone, words, act) = if s.lost || l.pipe.closed() {
            let words =
                format!("{name} bağlantısı kesildi. Son isteğin sonucunu geçmişten doğrula.");
            ("warn", c.red, words, act("Yeniden bağlan", Ui::Reconnect))
        } else if s.released {
            let words = "Terminaldeki oturum bitti.".into();
            ("info", c.muted, words, act("Burada devam et", Ui::Handoff))
        } else if self.takes_over() {
            let words = "Terminalde açık. Orayı kapatmadan buradan sürdürebilirsin.";
            let act = act("Burada devam et", Ui::Handoff);
            ("eye", c.muted, words.into(), act)
        } else if !s.terminal.is_empty() || t.runs_there() {
            let tone = c.provider(t.chat.connection.provider());
            let place = super::computers::folder(&l.dir);
            // Ortak itself is open there, and takes nothing from here.
            let shut = !l.write && s.terminal.is_empty();
            let words = match shut {
                true => format!(
                    "Terminalde çalışıyor. Buradan mesaj göndermek için yazmayı aç. O zaman asistan {place} klasöründe dosya değiştirebilir, komut ve hook çalıştırabilir, kullanım ücretli olabilir."
                ),
                false => "Terminalde çalışıyor, buradan izlenir.".into(),
            };
            let open = act("Yazmayı aç", Ui::Grant(true)).filter(|_| shut);
            ("eye", tone, words, open)
        } else if s.key == 0 && (t.chat.id.is_some() || s.uncertain) {
            let words = "Son isteğin sonucu bilinmiyor. Yeniden gönderilmedi.".into();
            ("warn", c.gold, words, act("Geçmişi yenile", Ui::Refresh))
        } else if !l.write {
            let words = format!(
                "Şu an yalnızca okunuyor. Yazmayı açarsan asistan {} klasöründe dosya değiştirebilir, komut ve hook çalıştırabilir, kullanım ücretli olabilir.",
                super::computers::folder(&l.dir)
            );
            ("eye", c.muted, words, act("Yazmayı aç", Ui::Grant(true)))
        } else if !self.ssh_writable() {
            let words = format!(
                "{name} üzerinde {} kurulu değil.",
                t.chat.connection.label()
            );
            let pick = Some(("Asistan seç", Msg::Menu(Menu::Providers)));
            ("warn", c.gold, words, pick)
        } else if s.uncertain {
            let words = "Son isteğin sonucunu geçmişten doğrula. Yeniden gönderilmedi.".into();
            ("info", c.gold, words, quiet)
        } else {
            let words = format!(
                "{name} üzerinde çalışıyor. Önceden izin verdiğin araçlar orada sormadan çalışır."
            );
            ("server", c.muted, words, quiet)
        };
        let act = act.map(|(title, msg)| press(title, Look::Outline, Some(msg)));
        let controls = l.write && !s.lost && !l.pipe.closed() && l.knows("persistent-v1");
        let panel = controls.then(|| self.delivery_panel(c)).flatten();
        let jobs = (controls && panel.is_none()).then(|| {
            press_small(
                if s.delivery.enabled {
                    "Kalıcı · Görevler"
                } else {
                    "Uzak görevler"
                },
                Look::Outline,
                Some(message(Ui::Delivery(delivery::Action::Open))),
            )
        });
        let words = if !s.lost
            && l.write
            && !s.delivery.label().is_empty()
            && s.terminal.is_empty()
            && !s.released
            && !l.pipe.closed()
        {
            format!("{name} · {}", s.delivery.label())
        } else {
            words
        };
        let head = row![
            glyph(sign, tone, 15.),
            container(small(words, c.muted)).width(Fill),
            jobs,
            act
        ]
        .spacing(10)
        .align_y(Center);
        column![head, panel].spacing(6).into()
    }
    pub fn ssh_models(&self) -> Vec<Choice> {
        let t = self.current();
        let Some(l) = self.ssh_link() else {
            return vec![];
        };
        let Some(p) = items(&l.providers)
            .iter()
            .find(|p| p["bin"] == t.chat.connection.provider().bin())
        else {
            return vec![];
        };
        let chat = t.next_chat();
        let models = items(&p["models"]);
        if self.menu == Some(Menu::Effort) {
            // Without a choice the host uses its own default.
            let id = chat.model.clone().unwrap_or_else(|| get(p, "default"));
            let named = models.iter().find(|m| get(m, "name") == id);
            let Some(m) = named.or_else(|| models.first().filter(|_| chat.model.is_none())) else {
                return vec![];
            };
            let (levels, both) = (get(m, "levels"), self.ssh_takes_both());
            return Choice::efforts(levels.split_whitespace(), chat.effort.as_deref(), both);
        }
        let auto = Choice::no_model().on(chat.model.is_none());
        let rows = models.iter().map(|m| {
            let id = get(m, "name");
            Choice::model(&id).on(chat.model.as_ref() == Some(&id))
        });
        // An older host knows the families of Claude and nothing more.
        let family = |m: &Value| huddlemux_core::catalog::newest(&get(m, "name"));
        let old = (!models.is_empty() && models.iter().all(family)).then(|| {
            Choice::new("Tek tek modeller", Msg::Escape)
                .about("Uzak bilgisayardaki Huddlemux güncellenince burada çıkar.")
                .off(true)
        });
        std::iter::once(auto).chain(rows).chain(old).collect()
    }
    /// Whether the host takes ultracode beside a level.
    pub fn ssh_takes_both(&self) -> bool {
        let bin = self.current().chat.connection.provider().bin();
        self.ssh_link().is_some_and(|l| {
            let own = items(&l.providers).iter().find(|p| p["bin"] == bin);
            own.is_some_and(|p| items(&p["models"]).iter().any(|m| m["both"] == true))
        })
    }
    pub fn ssh_has_effort(&self) -> bool {
        let t = self.current();
        let model = t.next_chat().model;
        self.ssh_link().is_some_and(|l| {
            items(&l.providers).iter().any(|p| {
                p["bin"] == t.chat.connection.provider().bin()
                    && items(&p["models"]).iter().any(|m| {
                        !get(m, "levels").is_empty()
                            && model.as_ref().is_none_or(|id| m["name"] == *id)
                    })
            })
        })
    }
    pub fn ssh_installed(&self, c: Connection) -> bool {
        !c.api()
            && self.ssh_link().is_some_and(|l| {
                items(&l.providers)
                    .iter()
                    .any(|v| v["bin"] == c.provider().bin() && v["installed"] == true)
            })
    }
}
