//! `huddlemux storage`: for how long the chats of Claude Code stay on this computer.
use huddlemux_core::{
    accounts::Shelf,
    model::Provider,
    storage::{self, Change, GB, Places, State, amount, settings},
};
use std::{
    collections::HashSet,
    io::{self, IsTerminal, Write},
    time::Duration,
};

const USAGE: &str = "huddlemux storage [--days GÜN|never|claude] [--limit GB|off] [--archive on|off] [--now] [--yes] [--account AD]";

#[derive(Debug, Default, PartialEq)]
struct Wish {
    change: Change,
    now: bool,
    yes: bool,
    account: Option<String>,
}
fn parse(args: &[String]) -> Result<Wish, String> {
    let mut wish = Wish::default();
    let mut args = args.iter().map(String::as_str);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(USAGE);
        match arg {
            "--days" => {
                wish.change.days = Some(match value()? {
                    "never" => Some(settings::NEVER),
                    "claude" => None,
                    days => {
                        let days = days.parse().ok();
                        let days = days.filter(|n| (1..=settings::MOST).contains(n));
                        Some(days.ok_or("Gün sayısı 1 ile 3650 arasında olmalı.")?)
                    }
                })
            }
            "--limit" => {
                wish.change.limit = Some(match value()? {
                    "off" => 0,
                    limit => {
                        let limit = limit.parse::<u64>().ok().filter(|n| *n > 0);
                        let limit = limit.and_then(|n| n.checked_mul(GB));
                        limit.ok_or("Boyut sınırını GB olarak yaz, en az 1.")?
                    }
                })
            }
            "--archive" => {
                wish.change.archive = Some(match value()? {
                    "on" => true,
                    "off" => false,
                    _ => return Err(USAGE.into()),
                })
            }
            "--account" => wish.account = Some(value()?.to_owned()),
            "--now" => wish.now = true,
            "--yes" => wish.yes = true,
            _ => return Err(USAGE.into()),
        }
    }
    Ok(wish)
}
pub fn run(args: Vec<String>) -> Result<u8, String> {
    let mut wish = parse(&args)?;
    let mut places = Places::here()?;
    if let Some(name) = &wish.account {
        let account = Shelf::here()?.find(Provider::Claude, name)?;
        places = places.of(account).ok_or("Bu hesap artık yok.")?
    }
    if wish.change != Change::default() {
        let plan = storage::plan(&places, wish.change, &HashSet::new())?;
        if !agreed(&places, &mut wish, plan)? {
            crate::output("Hiçbir şey değişmedi.")?;
            return Ok(1);
        }
        storage::apply_checked(
            &places,
            wish.change,
            HashSet::new(),
            (!wish.yes).then_some(plan),
        )?;
        // The program ends with this command, so it waits for what it has begun.
        wait(&places)?
    }
    if wish.now {
        storage::begin(&places, HashSet::new());
        wait(&places)?
    }
    let state = storage::state(&places, Duration::from_secs(600));
    crate::output(&lines(&state).join("\n"))?;
    Ok(u8::from(!state.failure.is_empty()))
}
fn agreed(places: &Places, wish: &mut Wish, plan: storage::Plan) -> Result<bool, String> {
    if plan.chats == 0 || wish.yes {
        return Ok(true);
    }
    let archive = wish
        .change
        .archive
        .unwrap_or_else(|| storage::Policy::read(places).archive);
    let end = if archive {
        wish.change.archive = Some(true);
        "sıkıştırılacak"
    } else {
        "silinecek"
    };
    let text = format!("{} eski sohbet ({}) {end}.", plan.chats, amount(plan.bytes));
    if !io::stdin().is_terminal() {
        return Err(format!("{text} Onaylamak için --yes ekle."));
    }
    print!("{text} Devam edilsin mi? [e/H] ");
    io::stdout().flush().map_err(|e| e.to_string())?;
    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    Ok(matches!(line.trim(), "e" | "E" | "evet"))
}
fn wait(places: &Places) -> Result<(), String> {
    let mut told = None;
    while let Some(step) = storage::step(places) {
        if told != Some(step) && step.all > 0 && io::stderr().is_terminal() {
            eprint!("\r{} / {} sohbet", step.done, step.all);
            told = Some(step)
        }
        std::thread::sleep(Duration::from_millis(100))
    }
    if told.is_some() {
        eprintln!()
    }
    Ok(())
}
fn lines(state: &State) -> Vec<String> {
    let mut lines = vec!["Eski sohbetler (Claude Code)".to_owned()];
    let mut row = |name: &str, text: String| lines.push(format!("  {name:<10} {text}"));
    if let Some((bytes, chats)) = state.folder {
        row("Klasör", format!("{}, {chats} sohbet", amount(bytes)))
    }
    let by = match state.source {
        settings::Source::Usual => "Claude’un kendi ayarı",
        settings::Source::User => "senin seçimin",
        settings::Source::Managed => "kuruluşun ayarı",
    };
    row(
        "Silme",
        match state.ends() {
            Some(days) => format!("{days} gün dokunulmayan sohbetler ({by})"),
            None if state.broken => "yok, Claude’un ayar dosyası okunamıyor".into(),
            None => format!("yok ({by})"),
        },
    );
    if state.soon > 0 {
        row(
            "Bu hafta",
            format!("{} sohbetin süresi doluyor", state.soon),
        )
    }
    let limit = match state.limit {
        0 => "kapalı".into(),
        limit => amount(limit),
    };
    row("Sınır", limit);
    let packed = match state.packed + state.early {
        0 => String::new(),
        n => format!(", {n} sohbet, {}", amount(state.room)),
    };
    let on = if state.archive { "açık" } else { "kapalı" };
    row("Saklama", format!("{on}{packed}"));
    if let Some(done) = state.last.as_ref().filter(|d| d.packed + d.deleted > 0) {
        let text = format!(
            "{} sohbet sıkıştırıldı, {} sohbet kaldırıldı, {} açıldı",
            done.packed,
            done.deleted,
            amount(done.freed)
        );
        row("Son düzen", text)
    }
    if let Some(done) = state.last.as_ref().filter(|d| d.failed > 0) {
        row(
            "Atlanan",
            format!("{} sohbet yerinde bırakıldı", done.failed),
        )
    }
    if !state.failure.is_empty() {
        lines.push(state.failure.clone())
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &str) -> Result<Wish, String> {
        let args: Vec<_> = args.split_whitespace().map(str::to_owned).collect();
        parse(&args)
    }
    #[test]
    fn the_choices_are_read_and_nonsense_is_refused() {
        let wish = read("--days never --limit 20 --archive on --yes").unwrap();
        let change = Change {
            days: Some(Some(settings::NEVER)),
            limit: Some(20 * GB),
            archive: Some(true),
        };
        assert_eq!((wish.change, wish.yes, wish.now), (change, true, false));
        assert_eq!(read("--days claude").unwrap().change.days, Some(None));
        assert_eq!(read("--limit off").unwrap().change.limit, Some(0));
        assert_eq!(read("").unwrap(), Wish::default());
        for bad in [
            "--days 0",
            "--days -1",
            "--days 9999",
            "--days",
            "--limit 0",
            "--limit 1.5",
            "--limit 99999999999999",
            "--archive belki",
            "--sil",
            "30",
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn the_state_is_told_in_everyday_words() {
        let state = State {
            days: 30,
            folder: Some((8 * GB, 120)),
            soon: 15,
            ..State::default()
        };
        let text = lines(&state).join("\n");
        for part in ["8,0 GB, 120 sohbet", "30 gün", "15 sohbet", "kapalı"] {
            assert!(text.contains(part), "{text}");
        }
    }
}
