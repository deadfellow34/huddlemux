//! What Huddlemux uses on this computer and on those over SSH.
use super::prelude::*;
use crate::{
    preferences::Set,
    suite::resources::{Action, PREVIEW, Process, Report, msg, percent},
    theme::surface,
    view::{glyph, small},
};
use iced::widget::column;
use std::time::Duration;

/// A narrower page has no room for the bars.
const BARS: f32 = 520.;

impl App {
    pub(in crate::suite) fn resources_page(&self, c: Ink) -> Page<'_> {
        let state = &self.extra.suite.resources;
        let hosts = state.hosts.keys().filter_map(|key| self.host(key, c));
        let body = Column::with_children(hosts).push(self.resting(c));
        let words = "Yalnızca Huddlemux ve başlattığı programlar sayılır. %100 işlemci, tek çekirdeğin tamamı demektir.";
        let asked = state.hosts.values().any(Option::is_none);
        let idle = self.tabs.iter().any(|tab| tab.releasable(Duration::ZERO));
        let close = press(
            "Boştaki asistanları kapat",
            Look::Primary,
            idle.then_some(Msg::ReleaseIdle),
        );
        Page::new(body.push(hint(words, c)))
            .refresh(msg(Action::Open), asked)
            .action(close)
    }
    fn host(&self, key: &str, c: Ink) -> Option<El<'_>> {
        let state = &self.extra.suite.resources;
        let link = self.ssh.links.get(key);
        let name = match (key.is_empty(), link) {
            (true, _) => crate::lang::say("Bu bilgisayar").into_owned(),
            (_, Some(link)) => link.profile.name.clone(),
            _ => return None,
        };
        let free = link.filter(|l| l.write && l.knows("release-idle-v1") && !l.pipe.closed());
        let free = free.map(|_| {
            let release = msg(Action::Release(key.to_owned()));
            press_small("Boştakileri kapat", Look::Outline, Some(release))
        });
        let mut body = column![match state.hosts.get(key)?.as_ref() {
            None => waits("Ölçülüyor…", c),
            Some(Err(why)) => {
                let again = press_small("Yeniden dene", Look::Outline, Some(msg(Action::Open)));
                trouble(why.clone(), Some(again), c)
            }
            Some(Ok(report)) => column![figures(report, c), self.programs(key, report, c)]
                .spacing(10)
                .into(),
        }];
        let chats = self.host_chats(key, c);
        if !chats.is_empty() {
            body = body.push(rows(chats, c))
        }
        let sign = if key.is_empty() { "computer" } else { "server" };
        let title = row![
            glyph(sign, c.muted, 16.),
            container(crate::kit::heading(name, c)).width(Fill),
            free
        ];
        let title = title.spacing(8).align_y(Center);
        Some(column![title, body.spacing(10)].spacing(8).into())
    }
    fn programs(&self, key: &str, report: &Report, c: Ink) -> El<'static> {
        let all = report.rows.len();
        if all == 0 {
            return hint("Çalışan programlar okunamadı.", c);
        }
        let open = self.extra.suite.resources.expanded.contains(key);
        let bars = self.tool_room() >= BARS;
        let shown = if open { all } else { PREVIEW };
        let shown = report.rows.iter().take(shown);
        let list = shown.map(|one| program(one, report.total, bars, c));
        let words = match open {
            true => "Daha az göster".to_owned(),
            false => format!("Tüm programlar ({all})"),
        };
        let more = Msg::from(crate::suite::Act::Resources(Action::Toggle(key.to_owned())));
        let more = (all > PREVIEW).then(|| press_small(words, Look::Plain, Some(more)));
        column![rows(list, c), more].spacing(6).into()
    }
    /// The chats whose assistant runs there.
    fn host_chats(&self, key: &str, c: Ink) -> Vec<El<'_>> {
        let here = |tab: &&crate::app::Tab| match &tab.ssh {
            Some(ssh) => ssh.space == key,
            None => key.is_empty() && tab.worker.is_some(),
        };
        let line = |tab: &crate::app::Tab| {
            let (words, tone) = match (tab.waiting(), tab.busy, tab.worker_idle_since) {
                (true, ..) => ("Onay bekliyor".to_owned(), c.gold),
                (_, true, _) => ("Çalışıyor".to_owned(), c.success),
                (.., Some(at)) => match at.elapsed().as_secs() / 60 {
                    0 => ("Boşta".to_owned(), c.muted),
                    n => (format!("{n} dakikadır boşta"), c.muted),
                },
                _ => ("Boşta".to_owned(), c.muted),
            };
            let mark = crate::kit::mark(tab.chat.connection.provider(), 15., c);
            Item::own(tab.label()).lead(mark).state(words, tone).view(c)
        };
        self.tabs.iter().filter(here).map(line).collect()
    }
    /// When an assistant that nobody uses is closed. The other choices stand in the settings.
    fn resting(&self, c: Ink) -> El<'_> {
        let mode = self.prefs.idle_minutes;
        let words = crate::suite::resources::profile_hint(mode);
        let next = if mode == 0 {
            crate::suite::resources::BALANCED
        } else {
            0
        };
        let toggle = switch(mode != 0, Set::IdleMinutes(next).into(), c);
        rows(
            [setting(
                "Boştaki asistanları kendiliğinden kapat",
                words,
                toggle,
                c,
            )],
            c,
        )
    }
}

fn figures<'a>(report: &Report, c: Ink) -> Option<El<'a>> {
    let tile = |title: &'static str, value: String, tone| {
        let value = crate::lang::own(value).size(17).color(tone);
        let value = value.font(crate::theme::weight(iced::font::Weight::Medium));
        container(column![small(title, c.muted), value].spacing(3))
            .padding([9, 13])
            .width(Fill)
            .style(move |_| surface(c.layer, c.edge, 12.))
            .into()
    };
    let load = &report.load;
    let title = if load.ends_with('%') {
        "İşlemci"
    } else {
        "Yük"
    };
    let load = (!load.is_empty()).then(|| tile(title, percent(load), c.fg));
    let ram = report.ram.map(|n| {
        let tone = if n >= 85 { c.gold } else { c.fg };
        tile("Bellek", percent(&format!("{n}%")), tone)
    });
    let disk = report.disk.map(|n| {
        let tone = if n < 10 { c.red } else { c.fg };
        tile("Boş disk", format!("{n} GB"), tone)
    });
    let own = (!report.rows.is_empty())
        .then(|| tile("Huddlemux belleği", size(report.total * 1024), c.fg));
    let all: Vec<El<'a>> = [load, ram, disk, own].into_iter().flatten().collect();
    (!all.is_empty()).then(|| iced::widget::Row::with_children(all).spacing(8).into())
}
fn program<'a>(one: &Process, total: u64, bars: bool, c: Ink) -> El<'a> {
    let share = 100. * one.kib as f64 / total.max(1) as f64;
    let gauge = crate::details::gauge(share, c.mint, c.edge);
    let gauge = bars.then(|| container(gauge).width(110));
    let name = crate::fit::raw(&one.name).size(13.).color(c.fg).width(Fill);
    let name = crate::kit::tip(
        name,
        format!("PID {}", one.pid),
        iced::widget::tooltip::Position::Top,
    );
    row![
        container(name).width(Fill),
        gauge,
        container(small(size(one.kib * 1024), c.fg)).align_right(72),
        container(small(percent(&one.cpu), c.muted)).align_right(58)
    ]
    .spacing(12)
    .align_y(Center)
    .into()
}
