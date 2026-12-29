//! Pages of a server that runs on the other computer, opened on this one.
use super::prelude::*;
use crate::suite::workspace::preview;
use iced::widget::column;

fn port(text: &str) -> Option<u16> {
    text.trim().parse().ok()
}

impl App {
    pub(in crate::suite) fn tunnels_page(&self, c: Ink) -> Page<'_> {
        let far = self.current().ssh.is_some();
        let suite = &self.extra.suite;
        let remote = port(&suite.tunnel_port).filter(|n| *n > 0);
        let own = suite.tunnel_local.trim();
        let local = if far && own.is_empty() {
            remote
        } else {
            port(own)
        };
        let local = local.filter(|n| *n >= 1024);
        let (title, open) = match far {
            true => {
                let both = local.zip(remote);
                let open = both.map(|(l, r)| Act::TunnelOpen(l, r).into());
                ("Bağla ve aç", open)
            }
            false => (
                "Tarayıcıda aç",
                local.map(|p| Msg::OpenLink(preview::url(p))),
            ),
        };
        Page::new(column![
            self.tunnel_form(far, c),
            self.tunnel_found(far, c),
            self.tunnel_open(far, c),
            self.tunnel_report(c)
        ])
        .action(press(title, Look::Primary, open))
    }
    fn tunnel_form(&self, far: bool, c: Ink) -> El<'_> {
        let suite = &self.extra.suite;
        let local = field("aynı", &suite.tunnel_local).on_input(|s| Act::TunnelLocal(s).into());
        if !far {
            let local =
                field("Örnek: 3000", &suite.tunnel_local).on_input(|s| Act::TunnelLocal(s).into());
            let words = "Bu bilgisayarda çalışan bir sayfayı açar veya denetler. SSH sohbetinde uzaktaki bir sayfayı buraya bağlar.";
            let name = labelled("Port", local, None, c);
            return form([Some(name), Some(hint(words, c))], c);
        }
        let remote =
            field("Örnek: 3000", &suite.tunnel_port).on_input(|s| Act::TunnelRemote(s).into());
        let both = vec![
            labelled("Uzaktaki port", remote, None, c),
            labelled("Bu bilgisayardaki port", local, None, c),
        ];
        let words = "Uzak bilgisayarda çalışan sayfa bu bilgisayarın tarayıcısında açılır. Başkası göremez.";
        form(
            [Some(beside(self.tool_room(), both)), Some(hint(words, c))],
            c,
        )
    }
    /// What can be done with a page that this computer reaches.
    fn tunnel_acts<'a>(&self, item: Item<'a>, p: u16, c: Ink) -> Item<'a> {
        let check = (!self.extra.suite.preview.pending).then(|| Act::PreviewProbe(p).into());
        let sizes = Act::Preview(preview::Action::Responsive(p)).into();
        let sizes = crate::navigation::small_tool(
            "phone",
            "Telefon ve bilgisayar genişliğinde aç",
            sizes,
            false,
            c,
        );
        item.end(sizes)
            .act(press_small("Denetle", Look::Outline, check))
            .act(press_small(
                "Aç",
                Look::Outline,
                Some(Msg::OpenLink(preview::url(p))),
            ))
    }
    fn tunnel_found(&self, far: bool, c: Ink) -> Option<El<'_>> {
        let found = self.detected_ports();
        if found.is_empty() {
            return None;
        }
        let rows = found.into_iter().take(8).map(|p| {
            let item = Item::code(format!("localhost:{p}")).sign("globe", c.muted);
            let open = Some(Act::TunnelOpen(p, p).into());
            match far {
                true => item.act(press_small("Bağla ve aç", Look::Outline, open)),
                false => self.tunnel_acts(item, p, c),
            }
            .view(c)
        });
        Some(part("Sohbette geçen adresler", None, rows, c))
    }
    fn tunnel_open(&self, far: bool, c: Ink) -> Option<El<'_>> {
        let list = self.extra.suite.tunnels.lock().ok()?;
        if list.is_empty() {
            let words = "Açık bağlantı yok. Uzaktaki portu yukarıya yaz.";
            return far.then(|| nothing("globe", words, None, c));
        }
        let rows = list.iter().enumerate().map(|(i, one)| {
            let way = format!("localhost:{} → {}", one.local_port, one.remote_port);
            let item = Item::code(way)
                .sign("globe", c.success)
                .own_note(one.host_label.clone(), c);
            let stop = press_small("Kapat", Look::Remove, Some(Act::TunnelClose(i).into()));
            let open = Some(Msg::OpenLink(preview::url(one.local_port)));
            item.act(press_small("Aç", Look::Outline, open))
                .act(stop)
                .view(c)
        });
        let rows: Vec<_> = rows.collect();
        Some(part(
            "Açık bağlantılar",
            Some(count(rows.len(), c)),
            rows,
            c,
        ))
    }
    fn tunnel_report(&self, c: Ink) -> Option<El<'_>> {
        let preview = &self.extra.suite.preview;
        if preview.project.as_ref() != Some(&self.automation_project(self.current())) {
            return None;
        }
        if preview.pending {
            return Some(waits("Sayfanın yanıtı bekleniyor…", c));
        }
        if preview.report.is_empty() {
            return None;
        }
        let add = Some(Act::PreviewSendError.into());
        let add = press_small("Mesaja ekle", Look::Outline, add);
        let report = crate::view::cut(&preview.report, 1200);
        let text = output(report, 220., c);
        let head = row![
            container(crate::kit::heading("Denetimin sonucu", c)).width(Fill),
            add
        ];
        Some(column![head.align_y(Center), text].spacing(8).into())
    }
}
