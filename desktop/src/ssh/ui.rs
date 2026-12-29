use super::*;
use crate::{
    app::{Menu, Popup},
    composer::Choice,
    kit::{Look, heading, lamp, press, press_small, switch, tip},
    navigation::{card, entry, small_tool},
    theme::Ink,
    view::{El, cut, glyph, line, small},
};
use iced::{
    Alignment::Center,
    Length::Fill,
    widget::{Column, column, container, row, tooltip},
};

const ACCESS: &str = "ssh-access";
/// The leave to write that outlives the window.
const KEEP: &str = "Bu projede hep açık tut";

pub(crate) fn find_control() -> Task<Msg> {
    crate::beside::find(ACCESS.into()).map(Msg::PopupAt)
}

impl App {
    /// Behind the dots over the message box: how old each part of the chat is, and the leave
    /// to write.
    pub(crate) fn ssh_control_menu(&self, id: u64, c: Ink) -> El<'_> {
        let t = self.current();
        let menu = match (&t.ssh, self.ssh_link()) {
            (Some(s), Some(l)) if t.id == id && !s.lost && !l.pipe.closed() => {
                let sync = s.sync.panel(t, l, c);
                let write = l.write.then(|| self.write_menu(id, l, c));
                let both = (sync.is_some() && write.is_some()).then(|| line(c));
                let body = column![sync, both, write].spacing(10);
                Some(card(container(body).padding(6), 380., c))
            }
            _ => None,
        };
        crate::beside::above(
            menu.unwrap_or_else(|| card(small("Bağlantı yok", c.muted), 240., c)),
            self.popup_at,
        )
    }
    fn write_menu(&self, id: u64, l: &Link, c: Ink) -> El<'static> {
        let name = &l.profile.name;
        let notice = format!(
            "{name} üzerinde çalışıyor. Önceden izin verdiğin araçlar orada sormadan çalışır."
        );
        let kept = self
            .current()
            .ssh
            .as_ref()
            .is_some_and(|s| self.ssh.keeps_writing(&s.space));
        let always = row![
            column![
                small(KEEP, c.fg),
                small("Program yeniden açılınca da sorulmaz.", c.muted)
            ]
            .width(Fill),
            switch(kept, message(Ui::Kept(kept::Act::Write(!kept))), c)
        ]
        .spacing(10)
        .align_y(Center);
        column![
            small(notice, c.muted),
            always,
            small("Yazmayı kapatmak bağlı işleri durdurur.", c.gold),
            entry("eye", "Yazmayı kapat", message(Ui::Revoke(id)), false, c)
        ]
        .spacing(8)
        .into()
    }

    // Only count live persistent runs observed in this project. Opening the
    // list asks the host for all runs, including ones started elsewhere.
    fn observed_runs(&self, space: &str) -> usize {
        self.tabs
            .iter()
            .filter(|t| t.busy)
            .filter_map(|t| t.ssh.as_ref())
            .filter(|s| !s.lost && s.space == space)
            .filter_map(|s| s.delivery.live_ticket())
            .collect::<std::collections::HashSet<_>>()
            .len()
    }

    fn remote_tasks_button(&self, s: &Target, narrow: bool) -> El<'static> {
        let count = self.observed_runs(&s.space);
        let label = match count {
            0 if narrow => crate::lang::say("Görevler").into_owned(),
            0 => crate::lang::say("Uzak görevler").into_owned(),
            1 if crate::lang::english() => "1 task".into(),
            _ => crate::lang::say(&format!("{count} görev")).into_owned(),
        };
        let open = message(Ui::Delivery(delivery::Action::Open));
        tip(
            press_small(label, Look::Plain, Some(open)),
            "Bağlantı kesilse de süren yanıtlar. Bu projede uzakta çalışan ve bitenlerin hepsini görmek için aç.",
            tooltip::Position::Top,
        )
    }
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
        let versions = self.versions_view(c);
        column![top.spacing(16).align_y(Center), list.spacing(8), versions]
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
            // In the own window of the computer its projects are the list above.
            if !far {
                let choose = message(Ui::Projects(l.profile.clone()));
                let choose = entry("folder", "Uzak proje seç", choose, false, c);
                col = col.push(line(c)).push(choose)
            }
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
        let practice = || {
            press_small(
                "Teslim provası",
                Look::Outline,
                Some(crate::suite::guide::delivery_lesson()),
            )
        };
        let Some(l) = self.ssh_link() else {
            return row![small("Bağlantı yok", c.muted), practice()]
                .spacing(8)
                .into();
        };
        let name = &l.profile.name;
        let act = |title, ui| Some((title, message(ui)));
        let connected = !s.lost && !l.pipe.closed();
        let narrow = self.chat_width() < 480.;
        let compact = self.chat_width() < 365.;
        let (sign, tone, words, act) = if s.lost || l.pipe.closed() {
            let words = match s.uncertain && s.runs_on() {
                true => format!("{name} bağlantısı kesildi, yanıt orada sürüyor"),
                false => format!("{name} bağlantısı kesildi"),
            };
            let words = if let Some(why) = self.ssh.retry_errors.get(&l.profile.id()) {
                format!("{name} · {why}")
            } else if self.ssh_returns(t) && self.ssh.auto_retries.contains_key(&l.profile.id()) {
                format!("{words} · yeniden deneniyor")
            } else {
                words
            };
            let retry = if self.ssh.auto_retries.contains_key(&l.profile.id()) {
                "Şimdi yeniden bağlan"
            } else {
                "Yeniden bağlan"
            };
            ("warn", c.red, words, act(retry, Ui::Reconnect))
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
            ("info", c.gold, words, None)
        } else if s.delivery.label().starts_with('!') {
            ("warn", c.gold, s.delivery.label().to_owned(), None)
        } else {
            ("server", c.success, String::new(), None)
        };
        let grants = act
            .as_ref()
            .is_some_and(|(title, _)| *title == "Yazmayı aç");
        let controls = connected && l.knows(lasting::RUNS);
        let jobs = controls.then(|| self.remote_tasks_button(s, narrow));
        let menu = Popup::SshAccess(t.id);
        let more = (connected && (l.write || s.key != 0)).then(|| {
            container(small_tool(
                "more",
                "Eşitleme ve yazma izni",
                Msg::Popup(Some(menu)),
                self.popup == Some(menu),
                c,
            ))
            .id(ACCESS)
        });
        // While the connection is alive there is nothing to say about it.
        let stale = (connected && !compact && s.sync.stale(t)).then(|| {
            tip(
                press_small("Güncel değil", Look::Plain, Some(Msg::Popup(Some(menu)))),
                "Gördüğün sohbet eski olabilir. Ayrıntıları aç ve yenile.",
                tooltip::Position::Top,
            )
        });
        // The same leave, for every start of the program.
        let always = (connected && !l.write && grants).then(|| {
            tip(
                press_small(
                    KEEP,
                    Look::Outline,
                    Some(message(Ui::Kept(kept::Act::Write(true)))),
                ),
                "Yazmayı bu bilgisayar ve klasör için açar, program yeniden açılınca da sorulmaz. “Yazmayı kapat” geri alır.",
                tooltip::Position::Top,
            )
        });
        let receipt = s.delivery.label();
        let normal = words.is_empty();
        let status: El<'_> = if normal {
            let delay = l
                .pipe
                .latency_ms()
                .filter(|_| !narrow)
                .map_or(String::new(), |ms| format!(" · {ms} ms"));
            // Which computer it is stands over the list and in the title bar.
            let host = format!("{}{delay}", crate::lang::say("Bağlı"));
            let text = if receipt.is_empty() {
                host
            } else {
                format!("{host} · {}", crate::lang::say(receipt))
            };
            let health = self.current_health_summary();
            let health = health.map_or(String::new(), |h| format!("\n{h}"));
            let hint = format!("{}{health}", l.profile.hint());
            let light = if s.unsure || s.delivery.queue_uncertain() {
                c.gold
            } else {
                tone
            };
            let title = crate::fit::raw(text.clone())
                .size(12.)
                .color(c.muted)
                .width(Fill);
            tip(
                row![lamp(light), title].align_y(Center).spacing(8),
                hint,
                tooltip::Position::Top,
            )
        } else {
            row![
                glyph(sign, tone, 15.),
                container(small(words, c.muted)).width(Fill)
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        };
        let act = act.map(|(title, msg)| press_small(title, Look::Outline, Some(msg)));
        let actions = row![
            stale,
            jobs,
            (!s.lost
                && !l.pipe.closed()
                && l.knows("delivery-v1")
                && s.uncertain
                && s.delivery.tracked()
                && !t.busy)
                .then(|| press_small(
                    "Teslimi kontrol et",
                    Look::Outline,
                    Some(message(Ui::Delivery(delivery::Action::Check)))
                )),
            ((s.lost || l.pipe.closed())
                && self.ssh.auto_retries.contains_key(&l.profile.id())
                && !self.ssh.disconnected.contains(&l.profile.id()))
            .then(|| press_small(
                "Vazgeç",
                Look::Outline,
                Some(message(Ui::Disconnect(l.profile.id())))
            )),
            act,
            always,
            more
        ]
        .spacing(4)
        .align_y(Center);
        let head: El<'_> = if normal || (!connected && !narrow) {
            row![container(status).width(Fill), actions]
                .spacing(4)
                .align_y(Center)
                .into()
        } else {
            column![status, actions.wrap()].spacing(4).into()
        };
        let help = (connected
            && (s.unsure
                || s.uncertain
                || s.delivery.needs_recovery()
                || s.delivery.queue_uncertain()))
        .then(practice);
        let review = s
            .delivery
            .review_ready
            .as_ref()
            .filter(|(want, _)| controls && want.is(t, &s.space))
            .map(|(_, ticket)| {
                let answer = |yes| {
                    (!t.loading).then(|| {
                        message(Ui::Delivery(delivery::Action::Reviewed(
                            t.id,
                            ticket.clone(),
                            yes,
                        )))
                    })
                };
                let label = crate::lang::pick(
                    "Sonuç önceki mesajlarda olabilir",
                    "The result may be in earlier messages",
                );
                row![
                    container(small(
                        format!("#{} · {label}", ticket.get(..8).unwrap_or(ticket)),
                        c.muted
                    ))
                    .width(Fill),
                    press_small(
                        crate::lang::pick("Okundu işaretle", "Mark as read"),
                        Look::Outline,
                        answer(true)
                    ),
                    press_small(
                        crate::lang::pick("Sonra", "Later"),
                        Look::Plain,
                        answer(false)
                    )
                ]
                .align_y(Center)
                .spacing(6)
            });
        column![head, help, review].spacing(6).into()
    }
    /// Use the same model for the list of levels and its default. A pending
    /// model selection takes precedence over the model of the running turn.
    fn ssh_effort_model<'a>(t: &Tab, provider: &'a Value) -> Option<&'a Value> {
        let name = t.model_id().or_else(|| provider["default"].as_str())?;
        items(&provider["models"])
            .iter()
            .find(|m| m["name"] == name)
    }
    /// What a computer has told of an assistant there.
    pub(crate) fn ssh_provider(&self, space: &str, c: Connection) -> Option<&Value> {
        let link = self.ssh.links.get(space)?;
        let bin = c.provider().bin();
        items(&link.providers).iter().find(|p| p["bin"] == bin)
    }
    /// The computers that are connected, as the user calls them.
    pub(crate) fn ssh_names(&self) -> Vec<String> {
        let here = self.ssh.links.values().filter(|l| !l.pipe.closed());
        let mut all: Vec<_> = here
            .map(|link| match link.profile.name.trim() {
                "" => link.profile.host.clone(),
                name => name.to_owned(),
            })
            .collect();
        all.sort();
        all.dedup();
        all
    }
    /// Whether a computer that is connected has this assistant.
    pub(crate) fn ssh_has_program(&self, c: Connection) -> bool {
        let there = |space: &String| self.ssh_provider(space, c);
        let mut there = self.ssh.links.keys().filter_map(there);
        there.any(|p| p["installed"] == true)
    }
    /// The models of an assistant on the computers that are connected, with their levels.
    pub(crate) fn ssh_catalogs(
        &self,
        c: Connection,
    ) -> impl Iterator<Item = (String, Vec<String>)> + '_ {
        let all = self.ssh.links.keys();
        let all = all.filter_map(move |space| self.ssh_provider(space, c));
        let all = all.flat_map(|p| items(&p["models"]));
        all.map(|m| {
            let levels = get(m, "levels");
            let levels = levels.split_whitespace().map(str::to_owned);
            (get(m, "name"), levels.collect())
        })
    }
    /// A host may know the levels but have no default for this particular model.
    pub(crate) fn ssh_default_effort(&self, t: &Tab) -> Option<String> {
        let link = self.ssh.links.get(&t.ssh.as_ref()?.space)?;
        let bin = t.chat.connection.provider().bin();
        let provider = items(&link.providers).iter().find(|p| p["bin"] == bin)?;
        let source = match Self::ssh_effort_model(t, provider) {
            Some(model) => model,
            None if t.model_id().is_none() => provider,
            None => return None,
        };
        let level = source["default_effort"].as_str()?;
        huddlemux_core::catalog::parts(level).0.map(str::to_owned)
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
            let named = Self::ssh_effort_model(t, p);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ssh::follow::tests::app, testing::Window};

    fn open(w: &mut Window, a: &mut App, control: Popup) {
        let task = a.update(Msg::Popup(Some(control)));
        for msg in w.carry(a, task) {
            let _ = a.update(msg);
        }
        assert!(a.popup_at.is_some());
    }

    #[test]
    fn lost_pipe_releases_only_its_own_menus() {
        for menu in [Popup::SshAccess as fn(u64) -> Popup, Popup::SshRuns] {
            let (mut a, _) = app(true);
            let id = a.current().id;
            a.popup = Some(menu(id));
            a.popup_at = Some(iced::Rectangle::default());
            a.ssh_link().unwrap().pipe.close();
            let _ = a.ssh_pulse();
            assert!(a.popup.is_none() && a.popup_at.is_none());
            assert!(a.current().ssh.as_ref().unwrap().lost);
            a.popup = Some(menu(id + 1));
            let _ = a.ssh_pulse();
            assert_eq!(a.popup, Some(menu(id + 1)));
        }
    }

    #[test]
    fn ssh_menus_are_anchored_and_do_not_issue_requests() {
        let (mut a, host) = app(true);
        let id = a.current().id;
        a.ssh
            .links
            .values_mut()
            .next()
            .unwrap()
            .features
            .push("persistent-v1".into());
        let mut w = Window::new();
        w.texts(&a);
        w.settle(&mut a);
        let dots = w.place(&a, ACCESS).unwrap();
        assert!(w.spot(&a, "Yazmayı kapat").is_none());
        assert!(w.spot(&a, "Canlı akışı yenile").is_none());
        open(&mut w, &mut a, Popup::SshAccess(id));
        assert!(w.spot(&a, "Canlı akışı yenile").is_some());
        assert!(w.spot(&a, "henüz veri alınmadı").is_none());
        assert!(w.spot(&a, "İzinler ·").is_none());
        let _ = a.update(Msg::Escape);
        assert_eq!(w.place(&a, ACCESS), Some(dots));
        open(&mut w, &mut a, Popup::SshAccess(id));
        assert!(w.spot(&a, "Yazmayı kapat").is_some());
        assert!(w.spot(&a, "bağlı işleri durdurur").is_some());
        assert!(w.spot(&a, "Ofis üzerinde çalışıyor").is_some());
        let revoke = w.clicked(&a, "Yazmayı kapat");
        assert!(revoke.iter().any(
            |m| matches!(m, Msg::Ssh(ui) if matches!(ui.as_ref(),Ui::Revoke(tab) if *tab == id))
        ));
        let _ = a.update(Msg::Escape);
        let _ = a.ssh_event(Ui::Revoke(id));
        assert!(a.ssh_link().unwrap().write);
        assert!(host.asked().is_empty());
    }

    #[test]
    fn narrow_chat_keeps_controls_and_disconnection_actions_visible() {
        let (mut a, _) = app(true);
        let link = a.ssh.links.values_mut().next().unwrap();
        link.profile.name = "uzun bir ana bilgisayar adı ".repeat(10);
        link.features.push("persistent-v1".into());
        let size = iced::Size::new(440., 600.);
        let _ = a.update(Msg::Size(size));
        let mut w = Window::of(size);
        w.texts(&a);
        w.settle(&mut a);
        let dots = w.place(&a, ACCESS).unwrap();
        assert!(
            dots.x + dots.width <= size.width && dots.width > 12.,
            "{dots:?}"
        );
        a.tab().ssh.as_mut().unwrap().lost = true;
        assert!(w.place(&a, ACCESS).is_none());
        assert!(w.spot(&a, "Yeniden bağlan").is_some());
    }

    #[test]
    fn only_busy_persistent_runs_in_the_same_project_are_counted() {
        let (mut a, _) = app(true);
        let s = a.tab().ssh.as_mut().unwrap();
        let space = s.space.clone();
        s.delivery.issue(&mut json!({"op":"send"}), true).unwrap();
        assert_eq!(a.observed_runs(&space), 0);
        a.tab().busy = true;
        assert_eq!(a.observed_runs(&space), 1);
        assert_eq!(a.observed_runs("other"), 0);
        a.tab().ssh.as_mut().unwrap().lost = true;
        assert_eq!(a.observed_runs(&space), 0);
    }
}
