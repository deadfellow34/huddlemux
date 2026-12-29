//! Containers and the ports that somebody listens on.
use super::prelude::*;
use huddlemux_core::ops::{ServiceItem, Services};
use iced::widget::column;

impl App {
    pub(in crate::suite) fn services_page(&self, c: Ink) -> Page<'_> {
        let p = &self.extra.suite.pro;
        if !p.service_log.is_empty() {
            let words = crate::view::cut(&p.service_log, 6000);
            let log = output(words, self.tool_height(), c);
            let title = format!("{} · {}", p.service_log_of, crate::lang::say("Günlük"));
            let send = Some(Act::ServiceLogSend.into());
            return Page::new(column![log])
                .part(title, Act::ServiceLogShut)
                .action(press("Mesaja ekle", Look::Primary, send));
        }
        let page = |body| Page::new(body).refresh(Act::ServicesRefresh, p.services_busy);
        let mut body = column![];
        if !p.wrong.is_empty() {
            let again = press_small("Yenile", Look::Outline, Some(Act::ServicesRefresh.into()));
            body = body.push(trouble(p.wrong.clone(), Some(again), c))
        }
        let here = p.services_of.as_ref() == Some(&self.automation_project(self.current()));
        if !here || p.services == Services::default() {
            let words = "Çalışan konteyner veya dinleyen port bulunamadı.";
            return page(body.push(match p.services_busy {
                true => waits("Servisler okunuyor…", c),
                false => nothing("server", words, None, c),
            }));
        }
        let silent = p.services.docker_silent.then(|| {
            let words = "Docker yanıt vermedi. Burada yalnızca dinleyen portlar görünür.";
            told("info", c.gold, words, None, c)
        });
        let of = |docker: bool| {
            let all = p.services.items.iter();
            all.filter(move |one| (one.kind == "docker") == docker)
        };
        let boxes: Vec<_> = of(true)
            .map(|one| container_row(one, !p.services_busy, c))
            .collect();
        let boxes = (!boxes.is_empty()).then(|| {
            part(
                "Docker konteynerleri",
                Some(count(boxes.len(), c)),
                boxes,
                c,
            )
        });
        let far = self.is_far();
        let ports: Vec<_> = of(false).map(|one| port_row(one, far, c)).collect();
        let ports = (!ports.is_empty())
            .then(|| part("Dinleyen portlar", Some(count(ports.len(), c)), ports, c));
        page(body.push(silent).push(boxes).push(ports))
    }
}

fn container_row<'a>(one: &ServiceItem, ready: bool, c: Ink) -> El<'a> {
    let (words, tone, on) = match one.state.as_str() {
        "running" => ("Çalışıyor", c.success, true),
        "paused" => ("Duraklatıldı", c.gold, true),
        "restarting" => ("Yeniden başlıyor", c.gold, true),
        "created" => ("Başlatılmadı", c.muted, false),
        _ => ("Durdu", c.muted, false),
    };
    let (title, op) = if on {
        ("Durdur", "stop")
    } else {
        ("Başlat", "start")
    };
    let act = ready.then(|| Act::ServiceOp(one.name.clone(), op.into()).into());
    let log = Some(Act::ServiceLogs(one.name.clone()).into());
    let ports = ports(&one.detail);
    let note = (!ports.is_empty()).then(|| format!("Port {}", ports.join(", ")));
    Item::own(one.name.clone())
        .lead(container(crate::kit::lamp(tone)).into())
        .note(note.unwrap_or_default(), c)
        .state(words, tone)
        .act(press_small("Günlük", Look::Outline, log))
        .act(press_small(title, Look::Outline, act))
        .view(c)
}
/// A page of this computer opens at once. For one over SSH there is "SSH portları".
fn port_row<'a>(one: &ServiceItem, far: bool, c: Ink) -> El<'a> {
    let port = one.name.trim_start_matches(':');
    let known = port.parse::<u16>().ok().filter(|_| !far);
    let open = known.map(|port| Msg::OpenLink(format!("http://localhost:{port}")));
    let open =
        open.map(|open| crate::navigation::small_tool("external", "Tarayıcıda aç", open, false, c));
    let item = Item::own(port).sign("globe", c.muted);
    item.own_note(one.detail.clone(), c).maybe(open).view(c)
}
/// The ports that Docker opens to the outside: from `0.0.0.0:8080->80/tcp, :::8080->80/tcp`
/// only `8080`. Without such a list it names how long the container runs, which has none.
fn ports(detail: &str) -> Vec<String> {
    let mut all = Vec::new();
    for one in detail.split(", ") {
        let Some((from, _)) = one.split_once("->") else {
            continue;
        };
        let port = from.rsplit(':').next().unwrap_or(from).to_owned();
        let known = port.bytes().all(|b| b.is_ascii_digit() || b == b'-');
        if known && !port.is_empty() && !all.contains(&port) {
            all.push(port)
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_ports_of_a_list_of_docker_are_told() {
        let list =
            "0.0.0.0:8080->80/tcp, :::8080->80/tcp, 0.0.0.0:9000-9001->9000-9001/tcp, 443/tcp";
        assert_eq!(ports(list), ["8080", "9000-9001"]);
        assert!(ports("Up 3 hours (healthy)").is_empty());
    }
}
