//! The saved computers, how they are, and one command on the computer of this chat.
use super::prelude::*;
use iced::widget::column;
use std::time::Duration;

/// What was measured longer ago says nothing about now.
const FRESH: Duration = Duration::from_secs(300);

impl App {
    pub(in crate::suite) fn fleet_page(&self, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pro;
        let all: Vec<_> = self.ssh_profiles().into_iter().collect();
        let hosts = all.iter().map(|one| {
            let id = one.id();
            let open = |l: &crate::ssh::Link| l.profile.id() == id && !l.pipe.closed();
            let on = self.ssh.links.values().any(open);
            let (words, tone) = match on {
                true => ("Bağlı", c.success),
                false => ("Bağlı değil", c.muted),
            };
            let of = |space: &str| space.split_once('#').map_or("", |(id, _)| id) == id;
            let health = self.extra.suite.health.iter();
            let health = health.filter(|(space, (_, at))| of(space) && at.elapsed() < FRESH);
            let health = health.map(|(_, (health, _))| health.summary());
            let health = health.filter(|words| !words.is_empty()).next();
            let place = format!("{}@{}", one.user, one.host);
            let note = health.map_or(place.clone(), |health| format!("{place} · {health}"));
            Item::own(one.name.clone())
                .sign("server", c.muted)
                .own_note(note, c)
                .state(words, tone)
                .view(c)
        });
        let hosts = match all.is_empty() {
            true => {
                let words = "Henüz kayıtlı bir sunucu yok. Soldaki SSH düğmesinden ekleyebilirsin.";
                nothing("server", words, None, c)
            }
            false => part("Kayıtlı sunucular", None, hosts, c),
        };
        let command = field("Örnek: df -h", &p.fleet_cmd)
            .on_input(|s| Act::FleetCmd(s).into())
            .on_submit(Act::FleetRun.into());
        let title = match self.ssh_link() {
            Some(link) => format!("{} üzerinde komut çalıştır", link.profile.name),
            None => "Bu bilgisayarda komut çalıştır".to_owned(),
        };
        let command = form([Some(command.into())], c);
        let command = column![crate::kit::heading(title, c), command].spacing(8);
        let answer = if p.fleet_busy {
            Some(waits("Komut çalışıyor…", c))
        } else if !p.wrong.is_empty() {
            Some(trouble(p.wrong.clone(), None, c))
        } else {
            let words = crate::view::cut(&p.fleet_out, 6000);
            (!words.is_empty()).then(|| output(words, 280., c))
        };
        let ready = !p.fleet_busy && !p.fleet_cmd.trim().is_empty();
        let run = ready.then(|| Act::FleetRun.into());
        Page::new(column![hosts, command, answer]).action(press("Çalıştır", Look::Primary, run))
    }
}
