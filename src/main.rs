mod account_cli;
mod cli;
mod hud_view;
mod progress_view;
pub(crate) use huddlemux_core::{
    cache, catalog, chat, doctor, git, hands, hud, index, json, model, persona, progress, quota,
    subscription, time,
};
mod approval;
mod context_view;
mod editor;
mod inspect;
#[path = "job_ui.rs"]
mod jobs;
mod menu;
mod paint;
mod portable;
mod question;
mod reader;
mod remote_cli;
mod shells_view;
mod ssh_setup;
mod storage_cli;
mod terminal;
mod transcript;
mod ui;
mod usual;
mod view;
#[cfg(windows)]
mod winhttp;
mod work;

fn transport() -> Option<fn() -> Box<dyn huddlemux_core::http::Transport>> {
    #[cfg(windows)]
    {
        Some(|| Box::new(winhttp::Windows))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

use chat::Chat;
use index::{Filter, Index};
use model::{Provider, clean};
use std::{
    env,
    io::{self, IsTerminal, Write},
    process::ExitCode,
};

const HELP: &str = r#"HUDDLEMUX   ·   Rust sohbet istemcisi

  huddlemux                            Son kullandığın asistanla sohbet et
  huddlemux claude|codex               Bu asistanla sohbet et
  huddlemux panel                      Bu klasörün konuşmaları
  huddlemux --all                      Bu makinedeki tüm konuşmalar
  huddlemux new codex|claude           Abonelik ile Huddlemux içinde konuş
  huddlemux new openai|claude --api    Doğrudan API ile konuş
  huddlemux resume [kimlik]            Kayıtlı bağlantıyla devam et
  huddlemux list                       Konuşmaları listele
  huddlemux show <kimlik>              Oturum ve token ayrıntısı
  huddlemux usage --quota              Abonelik kotalarını yenile
  huddlemux usage [--today]            Kullanım ve kota
  huddlemux ssh [--check]              SSH kurulum sihirbazı veya salt okunur denetim
  huddlemux remote allow [KLASÖR]   SSH ile erişilebilen proje ekle
  huddlemux remote remove [KLASÖR]  SSH proje erişimini kaldır
  huddlemux remote folders           Sohbeti olan klasörler, açık olan ve olmayan
  huddlemux remote allow --id KİMLİK…  O listeden klasör aç
  huddlemux remote stdio             SSH köprüsü (-T)
  huddlemux remote serve [--write]    Sohbetleri Tailscale üzerinden paylaş, --here ile yalnızca bu klasörü
  huddlemux remote connect ADRES       Uzak konuşmaya bağlan
  huddlemux git [status|log|stat]      Git durumu ve geçmişi
  huddlemux diff [--staged|--all|--branch] [dosya]    Değişiklikleri incele
  huddlemux review [--staged|--all|--branch] [dosya]  Yerel otomatik kontroller
  huddlemux new agy|opencode|copilot   Yerel ACP sohbeti
  huddlemux sync ASİSTAN [--all]       ACP oturumlarını yenile
  huddlemux check [asistan]            Mesaj göndermeden bağlantıyı sına
  huddlemux doctor [kimlik] [--json]            Bağlantı ve hook kaynakları
  huddlemux storage                    Eski sohbetler: silme süresi, boyut sınırı, arşiv
  huddlemux storage --days <N>|never|claude  --limit <GB>|off  --archive on|off  [--now] [--yes]  [--account AD]
  huddlemux account                    Claude ve Codex hesapların
  huddlemux account add|login|logout|remove claude|codex AD    Hesap ekle, giriş yap, çık, kaldır
  huddlemux claude-status [--pass]     Claude statusLine kota kaydı
  (Kısa komut: hmux)

  --all                            Tüm klasörler
  --provider ASİSTAN               Asistan seç
  --model <ad>                     Model seç
  --effort <seviye>               Akıl yürütme seviyesini seç
  --thinking off|on|low|medium|high|full  İşlem ayrıntılarını seç
  --account AD                     Sohbeti bu hesapla başlat ya da sürdür
  --api                            API sohbeti veya yalnızca API kayıtları
  --subscription                   Abonelikle sohbet (varsayılan) veya asistan kayıtları
  --search <metin> --limit <N>     Listeyi filtrele
  --today | --days <N> | --all-time    Kullanım dönemi, takvim günü
  --dry-run                        Bağlantı açmadan seçimi göster

  Sohbet içinde /acp, /connect, /model, /effort, /thinking, /options, /activity, /subagents, /read, /resume, /all, /sub, /api, /usage, /hud, /help
  Görevler ve kod /agent, /agents, /run, /output, /stop, /git, /diff, /undo, /redo, /review
  Oturum panelinde ↑↓ seç, Enter aç, a tüm makine, u kullanım, h hook, q dön."#;

fn output(s: &str) -> Result<(), String> {
    transcript::keep_text(s);
    match writeln!(io::stdout().lock(), "{s}") {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

fn run() -> Result<u8, String> {
    let mut args = env::args().skip(1).peekable();
    let cmd = match args.peek().map(String::as_str) {
        Some("-h" | "--help" | "help" | "/help") => {
            output(HELP)?;
            for c in huddlemux_core::connection::Connection::ALL {
                output(&format!("  {:<32} {}", c.command(), c.label()))?;
            }
            return Ok(0);
        }
        Some("-V" | "--version") => {
            output(concat!("huddlemux ", env!("HUDDLEMUX_VERSION")))?;
            return Ok(0);
        }
        Some(s) if !s.starts_with('-') => args
            .next()
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_string(),
        None if io::stdin().is_terminal() && io::stdout().is_terminal() => "chat".into(),
        Some("--api" | "--subscription" | "--model" | "-m" | "--effort" | "--thinking") => {
            "chat".into()
        }
        _ => "panel".into(),
    };
    if cmd != "__worker" && !(cmd == "ssh" && args.peek().is_some_and(|arg| arg == "--check")) {
        huddlemux_core::system::enable_storage_migration();
    }
    if cmd == "ssh" {
        let check = match args.collect::<Vec<_>>().as_slice() {
            [] => false,
            [s] if s == "--check" => true,
            _ => return Err("huddlemux ssh [--check]".into()),
        };
        ssh_setup::run(&env::current_dir().map_err(|e| e.to_string())?, check)?;
        return Ok(0);
    }
    if cmd == "remote" {
        return remote_cli::run(args.collect());
    }
    if cmd == "storage" {
        return storage_cli::run(args.collect());
    }
    if cmd == "account" {
        return account_cli::run(args.collect());
    }
    if cmd == "__worker" {
        if io::stdin().is_terminal() {
            return Err("Arka plan görevi geçersiz.".into());
        }
        return huddlemux_core::jobs::worker(
            &args.collect::<Vec<_>>(),
            io::stdin().lock(),
            &mut io::stdout().lock(),
            transport(),
        );
    }
    if matches!(cmd.as_str(), "git" | "diff" | "review") {
        let cwd = env::current_dir().map_err(|e| e.to_string())?;
        let arg = args.collect::<Vec<_>>().join(" ");
        match cmd.as_str() {
            "git" => inspect::show("GIT", &git::info(&cwd, &arg)?)?,
            "review" => inspect::show("YEREL İNCELEME", &git::review(&git::diff(&cwd, &arg)?))?,
            _ => inspect::show("DOSYA FARKI", &git::diff(&cwd, &arg)?)?,
        }
        return Ok(0);
    }
    if matches!(cmd.as_str(), "check" | "sync") {
        let mut dry = false;
        let mut all = false;
        let mut filter = None;
        for a in args.by_ref() {
            match a.as_str() {
                "--dry-run" => dry = true,
                "--all" if cmd == "sync" => all = true,
                _ if filter.is_none() => filter = Some(Provider::parse(&a)?),
                _ => {
                    return Err(
                        "huddlemux check [asistan] veya huddlemux sync agy|opencode|copilot".into(),
                    );
                }
            }
        }
        if let Some(p @ Provider::Acp(profile)) = filter {
            let chat = Chat::new(p, None)?;
            if dry {
                return output(&chat.description()).map(|_| 0);
            }
            let mut sink = huddlemux_core::engine::Probe::new(&chat);
            let mut client =
                huddlemux_core::acp::Client::initialize(profile, &chat.cwd, &mut sink)?;
            if cmd == "sync" {
                let n = client.sync(all, &mut sink)?;
                output(&format!("{p} · {n} oturum yenilendi."))?
            } else {
                output(&format!("{p} · {}", client.status()))?
            }
            return Ok(0);
        }
        if cmd == "sync" {
            return Err("sync için agy, opencode veya copilot seç.".into());
        }
        let mut ok = true;
        for p in Provider::ALL {
            if filter.is_some_and(|f| p != f) {
                continue;
            }
            let current = Chat::new(p, None)?;
            if dry {
                output(&current.description())?;
                continue;
            }
            match subscription::check(&current) {
                Ok(()) => output(&format!("{p} · Abonelik bağlantısı doğrulandı."))?,
                Err(e) => {
                    eprintln!("{p} · {}", clean(&e));
                    ok = false;
                }
            }
            output(&doctor::key_status(p))?;
        }
        return Ok(if ok { 0 } else { 1 });
    }
    if cmd == "claude-status" {
        let pass = match args.next().as_deref() {
            None => false,
            Some("--pass") if args.next().is_none() => true,
            _ => return Err("huddlemux claude-status [--pass]".into()),
        };
        quota::status(pass, io::stdin().lock(), io::stdout().lock()).map_err(|e| e.to_string())?;
        return Ok(0);
    }
    // The name of an assistant is enough to talk to it.
    let named = huddlemux_core::connection::Connection::providers().find(|p| p.bin() == cmd);
    let cmd = if named.is_some() { "chat".into() } else { cmd };
    if !matches!(
        cmd.as_str(),
        "chat" | "panel" | "list" | "resume" | "new" | "usage" | "show" | "doctor"
    ) {
        return Err("Bilinmeyen komut. Yardım için huddlemux --help yaz.".into());
    }
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let mut filter = Filter {
        dir: cwd.canonicalize().unwrap_or(cwd),
        ..Filter::default()
    };
    let mut limit = None;
    let mut days = 7_u32;
    let mut quota_only = false;
    let mut arg = named.map(|p| p.bin().to_owned());
    let mut model = None;
    let mut effort = None;
    let mut thinking = None;
    let mut dry = false;
    let mut report_json = false;
    let mut native = Vec::new();
    let mut account = None;
    let mut mode = None;
    while let Some(flag) = args.next() {
        let mut next = || {
            args.next()
                .ok_or_else(|| format!("{flag} bir değer bekliyor."))
        };
        match flag.as_str() {
            "--" if matches!(cmd.as_str(), "new" | "resume") && arg.is_some() => {
                native.extend(args);
                break;
            }
            "--thinking" if matches!(cmd.as_str(), "chat" | "new" | "resume") => {
                thinking = Some(next()?)
            }
            "--api" | "--subscription" => {
                if mode.is_some() {
                    return Err("Yalnızca bir bağlantı türü seç.".into());
                }
                mode = Some(flag == "--api");
            }
            "--search" | "-s" if cmd != "new" => filter.search = next()?,
            "--provider" | "-p" if cmd != "new" => {
                filter.provider = Some(Provider::parse(&next()?)?)
            }
            "--limit" | "-n" if cmd == "list" => {
                limit = Some(
                    next()?
                        .parse::<usize>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or("Pozitif liste boyu gerekli.")?,
                )
            }
            "--quota" if cmd == "usage" => quota_only = true,
            "--today" if cmd == "usage" || cmd == "panel" => days = 1,
            "--days" if cmd == "usage" || cmd == "panel" => {
                days = next()?
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or("Pozitif gün sayısı gerekli.")?
            }
            "--all-time" if cmd == "usage" || cmd == "panel" => days = 0,
            "--all" if cmd != "new" => filter.all = true,
            "--json" if cmd == "doctor" => report_json = true,
            "--dry-run" => dry = true,
            "--model" | "-m" if matches!(cmd.as_str(), "new" | "chat") || cmd == "resume" => {
                model = Some(next()?)
            }
            "--account" if matches!(cmd.as_str(), "new" | "chat" | "resume") => {
                account = Some(next()?)
            }
            "--effort" if matches!(cmd.as_str(), "new" | "chat" | "resume") => {
                effort = Some(next()?)
            }
            s if !s.starts_with('-')
                && arg.is_none()
                && matches!(cmd.as_str(), "resume" | "show" | "new" | "chat" | "doctor") =>
            {
                arg = Some(flag)
            }
            _ => {
                return Err(format!(
                    "Geçersiz seçenek '{}'. Yardım için huddlemux --help yaz.",
                    clean(&flag)
                ));
            }
        }
    }
    let detail = if matches!(cmd.as_str(), "chat" | "new" | "resume" | "panel") {
        thinking
            .or_else(|| env::var("HUDDLEMUX_THINKING").ok())
            .or_else(|| env::var("ORTAK_THINKING").ok())
            .as_deref()
            .map(progress::Detail::parse)
            .transpose()?
            .unwrap_or_else(|| {
                // A script gets the same level every time.
                if paint::enabled() {
                    usual::detail()
                } else {
                    Default::default()
                }
            })
    } else {
        progress::Detail::default()
    };
    if report_json {
        let rows = huddlemux_core::connection::Connection::providers()
            .filter(|&p| filter.provider.is_none_or(|f| p == f))
            .map(|p| huddlemux_core::discovery::discover(p, &filter.dir).json(p))
            .collect::<Vec<_>>()
            .join(",");
        output(&format!("[{rows}]"))?;
        return Ok(0);
    }
    let mut data = Index::new()?;
    if cmd == "chat" || cmd == "new" {
        let provider = arg
            .as_deref()
            .map(Provider::parse)
            .transpose()?
            .or(filter.provider)
            .unwrap_or_else(|| {
                // A script gets the same assistant every time.
                if paint::enabled() {
                    usual::assistant(&filter.dir)
                } else {
                    Provider::Codex
                }
            });
        let mut session = Chat::new(provider, None)?;
        session.connection = huddlemux_core::connection::Connection::resolve(provider, mode)?;
        if let Some(name) = account {
            let shelf = huddlemux_core::accounts::Shelf::here()?;
            session.account = shelf.find(provider, &name)?
        }
        session.thinking = detail;
        session.select(model, effort)?;
        session.options(&native)?;
        return cli::run(session, &mut data, dry);
    }
    if cmd != "resume" || arg.is_none() {
        filter.api = mode;
    }
    if cmd == "doctor" && arg.is_none() {
        output(
            &doctor::report(&data, &filter.dir, filter.provider, mode == Some(true)).join("\n"),
        )?;
        return Ok(0);
    }
    let panel = matches!(cmd.as_str(), "panel" | "resume") && arg.is_none() && !dry;
    if panel
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && env::var("TERM").as_deref() != Ok("dumb")
    {
        return match ui::pick(&mut data, filter, days)? {
            Some(mut session) => {
                session.thinking = detail;
                session.select(model, effort)?;
                account_cli::go_on(&mut session, account.as_deref())?;
                cli::run(session, &mut data, false)
            }
            None => Ok(0),
        };
    }
    if cmd == "resume" && arg.is_none() {
        return Err("Oturum kimliği veya etkileşimli terminal gerekli.".into());
    }
    data.refresh();
    if quota_only {
        if dry {
            return Err("Kota sorgusu --dry-run ile çalışmaz.".into());
        }
        output(&huddlemux_core::allowance::report(&data, &filter.dir))?;
        return Ok(0);
    }
    let now = time::now();
    let limit = limit.unwrap_or(if filter.all { usize::MAX } else { 25 });
    let report = data.snapshot(&filter, days, now);
    if let Some(w) = report.warning() {
        eprintln!("{w}")
    }
    match cmd.as_str() {
        "show" | "resume" | "doctor" => {
            let session = report
                .resolve(&arg.ok_or("Oturum kimliği gerekli.")?)
                .map_err(|e| {
                    if !filter.all {
                        format!("{e} Tüm klasörler için --all ekle.")
                    } else {
                        e
                    }
                })?;
            if cmd == "resume" {
                let mut session = Chat::resume(session)?;
                if mode.is_some_and(|m| {
                    m != session.connection.api() || session.connection.profile().is_some()
                }) {
                    return Err(
                        "Kayıtlı bağlantı türü farklı. Ayrı bir sohbet için huddlemux new kullan."
                            .into(),
                    );
                }
                session.thinking = detail;
                session.select(model, effort)?;
                session.options(&native)?;
                if !dry {
                    account_cli::go_on(&mut session, account.as_deref())?
                }
                return cli::run(session, &mut data, dry);
            }
            if cmd == "doctor" {
                output(
                    &doctor::report(
                        &data,
                        &session.log.cwd,
                        Some(session.log.connection.provider()),
                        session.log.connection.api(),
                    )
                    .join("\n"),
                )?;
            } else {
                output(&view::detail(session, now))?;
            }
        }
        "usage" => output(&view::usage(&report, days, now, &filter))?,
        _ => output(&view::list(&report, limit, now, &filter))?,
    }
    Ok(0)
}

fn main() -> ExitCode {
    #[cfg(windows)]
    let _console = io::stdout().is_terminal().then(terminal::Guard::output);
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("huddlemux · {}", clean(&e));
            ExitCode::FAILURE
        }
    }
}
