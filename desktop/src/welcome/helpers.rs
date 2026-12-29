//! The assistants that are here, and how many helpers of their own they may start.
use super::frame::{aside, rows};
use crate::{
    app::{App, Msg},
    bleed::bleed,
    kit::{Look, press, segmented, setting, sheet},
    platform::limits::SUPPORTED,
    preferences::Set,
    probes::{State, programs},
    ssh::Access,
    theme::Ink,
    view::{El, short_name, small},
};
use huddlemux_core::hands::By;
use iced::{
    Alignment::Center,
    Length::Fill,
    Padding, Task,
    widget::{Column, column, container, row},
};
use std::num::NonZeroU8;

/// The programs are asked once whether they are signed in. Later the user presses for it.
pub(super) fn enter(a: &mut App) -> Task<Msg> {
    let dir = a.current().chat.cwd.clone();
    let new = |c| a.diagnostics.state(c, &dir) == State::Here;
    // In a project its own settings and hooks would run with the program.
    match dir.as_os_str().is_empty() && programs().any(new) {
        true => a.update(Msg::CheckAll),
        false => Task::none(),
    }
}
pub(super) fn view(a: &App, c: Ink) -> El<'_> {
    let dir = &a.current().chat.cwd;
    let state = |conn| a.diagnostics.state(conn, dir);
    let (mut all, missing): (Vec<_>, Vec<_>) =
        programs().partition(|&conn| state(conn) != State::Missing);
    let none = all.is_empty();
    let looking = all.iter().any(|&conn| state(conn) == State::Looking);
    all.extend(missing);
    let all: Column<Msg> = column![sheet(
        all.into_iter().map(|conn| a.program(conn, c)),
        Padding::ZERO,
        c
    )];
    let words = match none {
        true => "Hiçbiri bulunamadı. Birini kur, SSH ile bağlan ya da böyle devam et.",
        false => "Eksik olan sorun değil, sonra da kurabilirsin.",
    };
    let again = press(
        "Yeniden ara",
        Look::Plain,
        (!looking).then_some(Msg::Repair),
    );
    let again = bleed(again, 8.);
    let note = row![container(small(words, c.muted)).width(Fill), again].align_y(Center);
    let far = a.ssh_names();
    let hint = match far.is_empty() {
        true => "Sunucundaki veya başka bir bilgisayardaki asistanlarla buradan çalışırsın.".into(),
        false => format!("Bağlı: {}", far.join(", ")),
    };
    let connect = press(
        "SSH ile bağlan",
        Look::Outline,
        Some(crate::ssh::page(Access::Connect)),
    );
    let ssh = aside(
        "server",
        "Asistanların başka bir bilgisayarda mı?",
        hint,
        connect,
        c,
    );
    column![all.push(note).spacing(4), rows([Some(ssh)], c)]
        .spacing(12)
        .into()
}
pub(super) fn said(a: &App) -> String {
    let here: Vec<_> = programs().filter(|c| a.diagnostics.installed(*c)).collect();
    let here = here.into_iter().map(short_name).collect::<Vec<_>>();
    let here = match here.is_empty() {
        true => crate::lang::say("Bu bilgisayarda yok").into_owned(),
        false => here.join(", "),
    };
    match a.ssh_names() {
        far if far.is_empty() => here,
        far => format!("{here} · SSH: {}", far.join(", ")),
    }
}

/// What the page offers, as the menu of a chat does. The settings take any number, one for each assistant.
const MOST: [(&str, u8); 5] = [("1", 1), ("3", 3), ("5", 5), ("10", 10), ("20", 20)];

/// The same number for all three, or None where they have different ones.
fn limit(a: &App, ssh: bool) -> Option<Option<NonZeroU8>> {
    let limits = &a.prefs.agent_limits;
    let first = limits.get(SUPPORTED[0], ssh);
    let same = SUPPORTED.iter().all(|c| limits.get(*c, ssh) == first);
    same.then_some(first)
}
fn picks(ssh: bool, off: bool, n: Option<NonZeroU8>) -> Msg {
    let mut all = vec![Set::AgentsOff(ssh, off)];
    if !off {
        all.extend(SUPPORTED.map(|conn| Set::AgentLimit(conn, ssh, n)))
    }
    Set::Several(all).into()
}
pub(super) fn view_agents(a: &App, c: Ink) -> El<'_> {
    let one = |ssh: bool| {
        let (off, now) = (a.prefs.agent_limits.off(ssh), limit(a, ssh));
        let none = [
            ("Kapalı", off, picks(ssh, true, None)),
            (
                "Asistan seçer",
                !off && now == Some(None),
                picks(ssh, false, None),
            ),
        ];
        let some = MOST.map(|(title, n)| {
            let n = NonZeroU8::new(n);
            (title, !off && now == Some(n), picks(ssh, false, n))
        });
        let [off_one, free] = none;
        let all = std::iter::once(off_one).chain(some).chain([free]);
        let hint = match (off, now) {
            (true, _) => "Asistan işi tek başına yapar.".to_owned(),
            (_, None) => "Asistanlara göre farklı. Sayılar Ayarlar → Sohbet’te.".into(),
            (_, Some(None)) => "Sınırı asistanın kendisi koyar.".into(),
            (_, Some(Some(n))) => format!("Aynı anda en fazla {n} alt ajan."),
        };
        let title = if ssh {
            "SSH ile bağlandığın bilgisayarlar"
        } else {
            "Bu bilgisayar"
        };
        Some(setting(title, hint, segmented(all, c), c))
    };
    let note = "Belleğin az veya kotan darsa 3 ya da 5 iyi gelir. Claude Code, Codex ve Antigravity’de geçerlidir, Antigravity sayıyı aşabilir.";
    column![
        rows([Some(a.hands_row(c)), one(false), one(true)], c),
        small(note, c.muted)
    ]
    .spacing(12)
    .into()
}
pub(super) fn said_agents(a: &App) -> String {
    let by = a.prefs.agent_limits.hands.by;
    match by {
        By::Own => said_limits(a),
        by => format!("{} · {}", crate::lang::say(by.label()), said_limits(a)),
    }
}
fn said_limits(a: &App) -> String {
    let one = |ssh: bool| match (a.prefs.agent_limits.off(ssh), limit(a, ssh)) {
        (true, _) => "kapalı".to_owned(),
        (_, None) => "asistana göre".into(),
        (_, Some(None)) => "asistan seçer".into(),
        (_, Some(Some(n))) => format!("en fazla {n}"),
    };
    let one = |ssh| crate::lang::say(&one(ssh)).into_owned();
    let (both, mut rest) = (one(false), one(true));
    if both == rest {
        // It stands alone, so it begins like a sentence.
        rest.remove(0);
        let first = both.chars().next().map(char::to_uppercase);
        return first.into_iter().flatten().chain(rest.chars()).collect();
    }
    let here = crate::lang::say("Bu bilgisayar");
    format!("{here}: {} · SSH: {}", one(false), one(true))
}
