use crate::{
    catalog::Catalog,
    chat::{Chat, excerpt, validate},
    doctor, hands,
    hud::Hud,
    hud_view::HudView,
    index::{Filter, Index},
    model::{Provider, clean},
    paint, persona,
    progress_view::ProgressView,
    terminal, time,
    transcript::{self, Reply},
    ui, view,
};
use std::{
    env,
    io::{self, IsTerminal},
};
fn render_history(items: &[(bool, String)], chat: &Chat) -> Result<(), String> {
    if paint::enabled() {
        transcript::history(items, &chat.provider_name());
        Ok(())
    } else {
        for (user, text) in items {
            crate::output(&format!(
                "  {}   {text}",
                if *user {
                    "Sen".to_owned()
                } else {
                    chat.provider_name()
                }
            ))?;
        }
        Ok(())
    }
}

const HELP: &str = r#"
  /model [ad]             Model seç · Ctrl+P
  /effort [seviye]        Akıl yürütme seviyesi · Ctrl+G
  /context [boyut]        Bağlam boyutu · 800k, 1m, en büyük, otomatik · kaydet: yeni sohbetlerde de
  /options                Düşünme ve işlem özeti seçenekleri
  /thinking [seviye]      İşlem görünümü · off, on, low, medium, high, full
  /activity               Son yanıtın işlem özeti
  /connect                Asistan veya API seç
  /claude                 Claude ile yeni sohbet
  /codex                  Codex ile yeni sohbet
  /acp agy|opencode|copilot    Yerel ACP sohbeti
  /remember NOT           Bütün asistanlar her yeni sohbette bilsin
  /chrome                 Claude’un tarayıcını kullanmasını aç veya kapat
  /hud                    Kullanım çubuklarını aç veya kapat
  /sub codex              Yeni ChatGPT abonelik sohbeti
  /sub claude             Yeni Claude abonelik sohbeti
  /api openai [model]     Yeni OpenAI API sohbeti
  /api claude [model]     Yeni Anthropic API sohbeti
  /new                    Aynı bağlantı ve modelle yeni sohbet
  /resume [kimlik]        Bu dizinin konuşmaları
  /all [kimlik]           Bu makinedeki tüm konuşmalar
  /history                Son mesajların önizlemesi
  /read [arama]           Tam ekran geçmiş · Ctrl+O
  /status                 Bağlantı ve oturum kimliği
  /handoff codex|claude|agy [MODEL] Alıntıları seç ve taslağa dön
  /finding N PARAGRAF     Görev bulgusunu taslağa al · Ctrl+K taslağı korur
  /ssh [--check]          Bu projede SSH kurulumunu yönet
  /worktree AD            Onaylı, ayrı Git çalışma ağacı aç
  /queue                  Akışta Ctrl+Y sıra, desteklenen Codex’te Ctrl+R yönlendir
                          pause, resume, remove N, up N, edit N METİN
  /usage --quota          Abonelik kotaları ve yenilenme
  /usage [--all] [--api | --subscription]   Son 7 günün kullanımı
  /ask codex|claude [@dosya:ilk-son] SORU   Yan soru · API onaylı
  /ask codex|claude @output:N:ilk-son SORU   Görevden alıntı
  /agent codex|claude [--api] GÖREV    Bağımsız ajan başlat
  /subagents              Alt ajanları izle · Ctrl+B   İşlem ayrıntısı · Ctrl+T
  /subagents codex        Claude yönetsin, alt ajanlar Codex olsun · claude | ikisi [model] [seviye]
  /shells [N | stop N]    Asistanın arkada çalıştırdığı komutlar · Panelde Ctrl+X durdurur
  /agents                 Canlı görevler · Enter büyüt · x durdur
  /run [--writes DOSYA] PROGRAM [ARG...]   Onayla ve arka planda çalıştır
  /run !SATIR                              Aynısı kabukta: boru ve değişkenler çalışır
  /stop N · /output N · /wait    Durdur, çıktıya bak veya görevleri bekle
  /git [log|stat]         Git durumu, geçmişi ve özet
  /diff [--staged|--all|--branch] [dosya] Dosya farkı · n/p blok
  /undo [-h N] DOSYA · /redo       Blok veya dosyayı onayla geri al
  /review [--staged|--all|--branch] [dosya]   Yerel inceleme
  /review claude|codex --turn|--select [--staged]   Satır seç · API için ayrı onay
  /review auto on|off     Yerel otomatik inceleme
  /review codex|claude [--staged|--all|--branch] [dosya]   Onaylı ajan incelemesi
  /review codex|claude --focus=bugs|tests|speed|access …   Yalnızca buna baksın
  /doctor                 Yerel ayar kaynakları
  /back                   Oturum listesine dön
  /exit                   Huddlemux’tan çık
  //metin                 Başında / olan bir mesaj gönder
"#;

fn pick(
    data: &mut Index,
    chat: &Chat,
    all: bool,
    id: Option<&str>,
    tty: bool,
) -> Result<Option<Chat>, String> {
    let filter = Filter {
        all,
        dir: chat.cwd.canonicalize().unwrap_or_else(|_| chat.cwd.clone()),
        ..Filter::default()
    };
    if id.is_none() && tty && env::var("TERM").as_deref() != Ok("dumb") {
        return ui::pick(data, filter, 7);
    }
    data.refresh();
    let now = time::now();
    let report = data.snapshot(&filter, 7, now);
    if let Some(id) = id {
        return Chat::resume(report.resolve(id)?).map(Some);
    }
    crate::output(&view::list(&report, usize::MAX, now, &filter))?;
    Ok(None)
}

fn local_command(
    line: &str,
    chat: &Chat,
    limits: &mut Vec<huddlemux_core::allowance::Card>,
    data: &mut Index,
    tty: bool,
) -> Result<Option<Chat>, String> {
    let mut words = line.split_whitespace();
    let command = words.next().unwrap_or("");
    match command {
        "/resume" | "/all" | "/back" => {
            return pick(data, chat, command == "/all", words.next(), tty);
        }
        "/new" if words.clone().next().is_none() => {
            let mut next = Chat::new(chat.connection.provider(), chat.model.clone())?;
            next.cwd = chat.cwd.clone();
            next.effort = chat.effort.clone();
            next.connection = chat.connection;
            next.native = chat.native.clone();
            next.account = chat.account;
            return Ok(Some(next));
        }
        "/new" | "/sub" | "/api" | "/acp" | "/claude" | "/codex" => {
            let (command, name) = match command {
                "/claude" | "/codex" => ("/sub", &command[1..]),
                _ => {
                    let own = chat.connection.provider().bin();
                    (command, words.next().unwrap_or(own))
                }
            };
            let mut next = Chat::new(Provider::parse(name)?, words.next().map(String::from))?;
            if words.next().is_some() {
                return Err("Yalnızca asistan ve model adı bekleniyor.".into());
            }
            next.connection = huddlemux_core::connection::Connection::slash(command, name)?;
            next.cwd = chat.cwd.clone();
            if next.connection == chat.connection {
                next.account = chat.account
            }
            return Ok(Some(next));
        }
        "/usage" if line == "/usage --quota" => {
            data.refresh();
            crate::output(&huddlemux_core::allowance::report_with(
                data,
                &chat.cwd,
                limits,
                (!chat.connection.api() && chat.native.is_none())
                    .then_some(chat.connection.provider()),
            ))?
        }
        "/usage" => {
            let mut filter = Filter {
                dir: chat.cwd.canonicalize().unwrap_or_else(|_| chat.cwd.clone()),
                ..Filter::default()
            };
            for flag in words {
                match flag {
                    "--all" => filter.all = true,
                    "--api" | "--subscription" if filter.api.is_none() => {
                        filter.api = Some(flag == "--api")
                    }
                    _ => return Err("/usage [--all] [--api | --subscription]".into()),
                }
            }
            data.refresh();
            let now = time::now();
            let report = data.snapshot(&filter, 7, now);
            if paint::enabled() {
                view::chat_usage(&report, &filter, now)
            } else {
                crate::output(&view::usage(&report, 7, now, &filter))?
            }
        }
        "/history" | "/read" => {
            let file = chat.source.clone().or_else(|| {
                if chat.connection.api() {
                    return None;
                }
                data.transcript(chat.connection.provider(), chat.id.as_deref()?, &chat.cwd)
            });
            if command == "/read" {
                let path = file.ok_or("Bu oturumda henüz okunabilir bir kayıt yok.")?;
                return crate::reader::open(
                    &path,
                    chat,
                    line.strip_prefix("/read").unwrap_or("").trim(),
                )
                .map(|()| None);
            }
            let lines = file
                .as_deref()
                .map(|path| excerpt(path, chat.connection.api(), chat.connection.provider()))
                .unwrap_or_default();
            if !lines.is_empty() {
                render_history(&lines, chat)?
            } else {
                crate::output("Son kayıtlarda önizlenebilir mesaj yok.")?
            }
        }
        "/doctor" | "/hooks" => crate::output(
            &doctor::report(
                data,
                &chat.cwd,
                Some(chat.connection.provider()),
                chat.connection.api(),
            )
            .join("\n"),
        )?,
        "/help" | "/?" if paint::enabled() => {
            let mut lines = vec![format!("  {}", paint::style(paint::BOLD, "Komutlar"))];
            for &(key, detail) in crate::menu::COMMANDS {
                lines.push(format!(
                    "  {} {detail}",
                    paint::style(paint::SKY, format!("{key:<12}"))
                ));
            }
            lines.push(paint::style(
                paint::DIM,
                "  Ctrl+P model   Ctrl+G effort   Ctrl+R geçmiş   // düz metin",
            ));
            paint::print(&lines);
        }
        "/help" | "/?" => crate::output(HELP)?,
        _ => return Err("Bilinmeyen Huddlemux komutu. /help ile listeyi aç.".into()),
    }
    Ok(None)
}

fn change(line: &str, chat: &mut Chat, cat: &Catalog, hud: &mut Hud) -> Result<bool, String> {
    let mut args = line.split_whitespace();
    let verb = args.next().unwrap_or("");
    let Some(mut value) = args.next() else {
        if let Some(menu) = crate::menu::Menu::for_line(verb, chat, cat) {
            for option in menu.entries {
                crate::output(&format!(
                    "{} {:24}  {}",
                    if option.active { "✓" } else { " " },
                    option.value,
                    option.detail
                ))?;
            }
        }
        return Ok(false);
    };
    if verb == "/effort" {
        value = line.trim_start_matches(verb).trim()
    }
    if verb == "/connect" || verb != "/effort" && args.next().is_some() {
        return Err("Bağlantı için /connect, model için tek değer kullan.".into());
    }
    validate(value)?;
    let lower = value.replace(['İ', 'I'], "i").to_lowercase();
    let next = (!matches!(
        lower.as_str(),
        "auto" | "otomatik" | "automatic" | "default" | "varsayilan" | "varsayılan"
    ))
    .then(|| value.to_owned());
    if matches!(verb, "/thinking" | "/options") {
        let norm = match lower.as_str() {
            "kapali" | "kapalı" | "quiet" | "sade" | "dusuk" | "düşük" => "low",
            "summary" | "ozet" | "özet" | "orta" => "medium",
            "detailed" | "ayrintili" | "ayrıntılı" | "yuksek" | "yüksek" => "high",
            "all" | "tam" | "hepsi" => "full",
            _ => value,
        };
        chat.thinking = crate::progress::Detail::parse(norm)?;
        hud.progress.level = chat.thinking;
        hud.notice = format!("İşlem ayrıntısı · {}", chat.thinking.name());
        if paint::enabled() {
            crate::usual::keep_detail(chat.thinking)
        } else {
            crate::output(&hud.notice)?
        }
        return Ok(false);
    }
    if verb == "/effort" {
        let next = crate::catalog::typed(value, chat.effort.as_deref());
        let old = std::mem::replace(&mut chat.effort, next);
        if let Err(e) = cat.validate(chat) {
            chat.effort = old;
            return Err(e);
        }
    } else {
        chat.model = next;
        if cat.validate(chat).is_err() {
            chat.effort = None
        }
    }
    let m = cat.current(chat);
    if verb == "/model" {
        hud.model_changed(m.id);
        hud.capacity = m.window;
        chat.context = None;
        chat.capacity = None;
    }
    hud.effort = m.default;
    hud.notice = format!("{}  ·  effort {}", hud.model, hud.effort);
    if !paint::enabled() {
        crate::output(&hud.notice)?
    }
    Ok(true)
}

/// The prompt does not show the queue, and nothing goes out of it by itself.
/// `/chrome`: gives Claude Code the browser of the user, or takes it away again.
fn turn_chrome(chat: &Chat) -> String {
    if chat.connection != huddlemux_core::connection::Connection::Claude {
        return persona::CHROME_WHERE.into();
    }
    match persona::change(persona::Persona::turn_chrome) {
        Ok(kept) if kept.chrome == Some(true) => persona::CHROME_ON.into(),
        Ok(_) => persona::CHROME_OFF.into(),
        Err(why) => why,
    }
}
/// `/subagents codex`: who does the work that the assistant of this chat hands out. New chats
/// begin with the same.
fn hand_out(line: &str, chat: &mut Chat) -> Result<String, &'static str> {
    if chat.connection != huddlemux_core::connection::Connection::Claude {
        return Err(hands::WHERE);
    }
    let words = line.trim().strip_prefix("/subagents").unwrap_or_default();
    chat.hands = hands::Choice::read(words)?;
    crate::usual::keep_hands(&chat.hands);
    Ok(format!(
        "Alt ajanlar: {} · Sıradaki mesajla geçerli olur",
        chat.hands.label()
    ))
}
fn hands_row(chat: &Chat) -> String {
    match chat.connection {
        huddlemux_core::connection::Connection::Claude => format!(
            "  Alt ajanları yapan: {} · /subagents codex | claude | ikisi [model] [seviye]",
            chat.hands.label()
        ),
        _ => format!("  {}", hands::WHERE),
    }
}
fn tell_waiting(queue: &huddlemux_core::queue::Queue, changed: bool, hud: &mut Hud) {
    let waiting = queue.rows().len();
    if queue.paused && waiting > 0 && hud.notice.is_empty() {
        let change = if changed {
            " · Değişikliğin kaydedildi"
        } else {
            ""
        };
        hud.notice = format!("{waiting} mesaj sırada bekliyor · /queue resume{change}")
    }
}

fn engine_for_cli() -> huddlemux_core::engine::Engine {
    let mut engine = huddlemux_core::engine::Engine::default();
    engine.transport = crate::transport();
    // Only the editor looks at it between two messages.
    engine.heeds = paint::enabled();
    engine
}
/// Whether a line is for Huddlemux. A path at the beginning belongs to a message, as after a
/// file was dropped on the window.
fn ours(line: &str) -> bool {
    let path = line != "/" && huddlemux_core::queue::path_message(line);
    line.starts_with('/') && !line.starts_with("//") && !path
}
pub fn run(mut chat: Chat, data: &mut Index, dry: bool) -> Result<u8, String> {
    let mut cat = Catalog::load(data);
    cat.validate(&chat)?;
    if dry {
        crate::output(&chat.description())?;
        return Ok(0);
    }
    let rich = paint::enabled();
    let tty = io::stdin().is_terminal() && io::stdout().is_terminal();
    let mut engine = engine_for_cli();
    let mut monitor = None;
    huddlemux_core::archive::ledger::catch_up(&mut chat);
    let mut hud = Hud::new(&chat, &cat);
    let mut editor = crate::editor::Editor::start(&chat, data, &mut hud);
    let mut work = crate::work::Work::default();
    let mut queue = huddlemux_core::queue::Queue::default();
    let mut answer: Option<String> = None;
    let mut history = crate::portable::History::default();
    let mut turn = 0u64;
    let mut size = crate::context_view::Held::default();
    let mut new = true;
    if rich {
        transcript::open()
    }
    let mut leaves = false;
    // Between an answer and the box nobody reads the keys. One Ctrl+C too many would end the
    // program there, with the queue and what is being written.
    let still = || rich.then(transcript::Input::open).flatten();
    let mut keys = None;
    // Nor may it end the program during a command, which leaves the keys to the terminal.
    let mut stay = None;
    loop {
        // Codex rewrites its model cache as new models and levels arrive.
        cat.refresh();
        if new && rich {
            crate::usual::keep(chat.connection)
        }
        if new && chat.connection.profile().is_some() {
            let note = format!(
                "  {} · {} · Yerel ayarlar ve hook’lar çalışabilir, ücret doğabilir. Hesap türü bilinmiyor.",
                chat.provider_name(),
                clean(&chat.cwd.to_string_lossy())
            );
            eprintln!("{note}");
            transcript::keep_text(&note)
        }
        if new && tty {
            if !rich {
                eprintln!("\n  {}\n", chat.description())
            }
            if let Some(path) = &chat.source {
                if rich {
                    let title = format!(
                        "  {}  {}  {}  {}",
                        paint::style(paint::MINT, "HUDDLEMUX"),
                        paint::style(paint::BOLD, chat.provider_name()),
                        paint::style(paint::DIM, "·"),
                        paint::style(paint::SKY, clean(&chat.cwd.to_string_lossy()))
                    );
                    paint::print(&[String::new(), title]);
                }
                if chat.interrupted {
                    transcript::warning(
                        "Yarım kalan son API kaydı atlandı. İlk başarılı yanıtta asıl dosya .interrupted uzantısıyla korunacak.",
                    );
                }
                let items = history.open(path, &chat);
                let deep = rich && chat.thinking == crate::progress::Detail::Full;
                let story = deep.then(|| huddlemux_core::archive::story::story(path, &chat, None));
                // A log that cannot be read that way still has its messages.
                let told = story
                    .and_then(Result::ok)
                    .is_some_and(|story| transcript::retold(&story.entries, &chat.provider_name()));
                if !told {
                    render_history(&items[items.len().saturating_sub(4)..], &chat)?
                }
                hud.notice = "Konuşma açıldı  ·  Ctrl+O ile tam ekran oku".into();
            }
        }
        if std::mem::take(&mut new) {
            size.opened(&chat);
            chat.hands = crate::usual::hands()
        }
        size.follow(&mut chat, &cat, &mut hud);
        // An answer to the assistant goes before anything that waits.
        let queued = match answer.take() {
            // No answer is a command.
            Some(words) if words.starts_with('/') => Some(format!("/{words}")),
            Some(words) => Some(words),
            None => queue.next_after(true).map(|item| item.text),
        };
        let Some(line) = (if let Some(text) = queued {
            editor.remember(&text);
            Some(text)
        } else {
            drop(keys.take());
            drop(stay.take());
            editor
                .read(
                    &chat,
                    &cat,
                    &mut hud,
                    &mut work,
                    &mut engine,
                    monitor.as_ref(),
                )
                .map_err(|e| e.to_string())?
        }) else {
            break;
        };
        // The presses are counted from here on, so the one before has to end first.
        drop(stay.take());
        stay = rich.then(terminal::Stay::begin);
        let line = huddlemux_core::actions::submitted(&line);
        drop(keys.take());
        if !ours(line) {
            keys = still()
        }
        if matches!(line, "/exit" | "/q" | "/quit") {
            if !tty || leaves || queue.rows().is_empty() {
                break;
            }
            leaves = true;
            transcript::warning(
                "Sırada bekleyen mesajlar var, çıkarsan gönderilmezler. Yine de çıkmak için komutu tekrarla.",
            );
            continue;
        }
        leaves = false;
        if line != "/review auto off" {
            work.after(&chat, false);
        }
        // As after a command that it left running. Nobody has asked for this answer.
        let own = line.is_empty() && engine.speaks();
        if line.is_empty() && !own {
            continue;
        }
        hud.notice.clear();
        if ours(line) {
            let verb = line.split_whitespace().next().unwrap_or("");
            if verb == "/finding" {
                if !rich {
                    return Err("Etkileşimli terminal gerekli.".into());
                }
                let result = (|| -> Result<(), String> {
                    let mut parts = line.split_whitespace().skip(1);
                    let index = work.jobs.index(parts.next().unwrap_or(""))?;
                    let job = &work.jobs.jobs[index];
                    let at = parts
                        .next()
                        .and_then(|s| s.parse::<usize>().ok())
                        .and_then(|n| n.checked_sub(1))
                        .ok_or("/finding N PARAGRAF")?;
                    if job.dir != chat.cwd || job.child.is_some() || parts.next().is_some() {
                        return Err("Bu projede tamamlanmış bir görev seç.".into());
                    }
                    let text = job.text();
                    let part = text
                        .split("\n\n")
                        .filter(|p| !p.trim().is_empty())
                        .nth(at)
                        .ok_or("Paragraf bulunamadı.")?;
                    let staged = format!(
                        "{}\nİnceleme alıntısı · {}",
                        editor.saved(),
                        crate::json::quote(&huddlemux_core::stream::visible(part))
                    );
                    if staged.len() > 96 * 1024 {
                        return Err("Taslak sınırı aşıldı.".into());
                    }
                    editor.stage(staged);
                    Ok(())
                })();
                if let Err(e) = result {
                    transcript::warning(&e)
                }
                continue;
            }
            if verb == "/ssh" {
                if !matches!(line, "/ssh" | "/ssh --check") {
                    transcript::warning("/ssh [--check]")
                } else if let Err(e) = crate::ssh_setup::run(&chat.cwd, line.ends_with("--check")) {
                    transcript::warning(&e)
                }
                continue;
            }
            if verb == "/queue" {
                let mut args = line.splitn(4, ' ').skip(1);
                let cmd = args.next().unwrap_or("");
                let id = args
                    .next()
                    .and_then(|n| n.parse::<u64>().ok())
                    .unwrap_or_default();
                match cmd {
                    "pause" => queue.pause(),
                    "resume" => queue.paused = false,
                    "up" => queue.earlier(id),
                    "down" => queue.later(id),
                    "remove" => {
                        queue.remove(id);
                        // Nothing is held back any more, so the next one goes out by itself.
                        queue.paused &= !queue.rows().is_empty()
                    }
                    "edit" => {
                        if let Err(e) = queue.edit(id, args.next().unwrap_or("").into()) {
                            transcript::warning(&e)
                        }
                    }
                    _ => {}
                }
                crate::output(&format!(
                    "Sırada {} · /queue pause | resume | up N | remove N | edit N METİN",
                    queue.rows().len()
                ))?;
                for entry in queue.rows() {
                    crate::output(&format!("#{}  {}", entry.id, clean(&entry.text)))?
                }
                continue;
            }
            if matches!(verb, "/model" | "/effort" | "/mode") {
                queue.pause()
            }
            if chat.connection.profile().is_some()
                && matches!(verb, "/model" | "/effort" | "/mode" | "/load")
            {
                let mut reply = Reply::start(&mut hud, rich, chat.provider_name());
                editor.carry_into(&mut reply.draft);
                reply.draft.turn = turn;
                reply.draft.queue = queue;
                let result = engine
                    .open(&mut chat, verb == "/load", &mut reply)
                    .and_then(|_| {
                        if let Some((_, value)) = line.split_once(' ') {
                            engine.configure(&mut chat, &verb[1..], value.trim(), &mut reply)?;
                        }
                        Ok(())
                    });
                let mut draft = reply.finish();
                let changed = draft.end_queue();
                queue = std::mem::take(&mut draft.queue);
                // A model may still be chosen before what was written meanwhile goes out.
                queue.pause();
                editor.restore(draft);
                if let Some(c) = &engine.local {
                    cat.acp = c.settings.clone();
                }
                if let Err(e) = result {
                    if !tty {
                        return Err(e);
                    }
                    transcript::warning(&e)
                } else if !line.contains(' ') && verb != "/load" {
                    change(verb, &mut chat, &cat, &mut hud)?;
                }
                tell_waiting(&queue, changed, &mut hud);
                continue;
            }
            if matches!(
                verb,
                "/model" | "/effort" | "/connect" | "/thinking" | "/options"
            ) {
                match change(line, &mut chat, &cat, &mut hud) {
                    // The next message brings it to the assistant.
                    Ok(_) => {}
                    Err(e) if tty => transcript::warning(&e),
                    Err(e) => return Err(e),
                }
                continue;
            }
            if verb == "/subagents" && line.trim() != verb {
                hud.notice = match hand_out(line, &mut chat) {
                    Ok(notice) => notice,
                    Err(why) => why.into(),
                };
                if !rich {
                    crate::output(&hud.notice)?
                }
                continue;
            }
            if matches!(verb, "/agents" | "/subagents") {
                let agents = &hud.progress.agents.rows;
                let w = if rich { paint::cols() } else { 78 };
                if !agents.is_empty() {
                    crate::output("  Bu sohbetin alt ajanları")?;
                    for row in
                        crate::progress_view::agents(agents, w, agents.len() + 1, None, false)
                    {
                        crate::output(&row)?
                    }
                } else if verb == "/subagents" {
                    crate::output("  Asistan bu turda alt ajan bildirmedi.")?
                }
                if verb == "/subagents" {
                    crate::output(&hands_row(&chat))?;
                    continue;
                }
                if !agents.is_empty() {
                    crate::output("  Huddlemux görevleri")?
                }
            }
            if verb == "/shells" {
                editor.welcome = false;
                engine.idle(&mut hud);
                hud.left.tell(engine.chores());
                let crew = &hud.progress.agents;
                let end = |id: &str| engine.end(id, crew);
                match crate::shells_view::command(line, &mut hud.left, end) {
                    Ok(rows) => rows.iter().try_for_each(|row| crate::output(row))?,
                    Err(why) => transcript::warning(&why),
                }
                continue;
            }
            if verb == "/activity" {
                editor.welcome = false;
                let p = &hud.progress;
                if let Some(secs) = p.elapsed {
                    let w = if rich { paint::cols() } else { 100 };
                    crate::output(&format!(
                        "  İşlemler  ·  {}  ·  {secs} sn  ·  {}",
                        p.counts(),
                        p.level.name()
                    ))?;
                    for line in p.rows(w, true) {
                        crate::output(&paint::clip(&line, w))?
                    }
                } else {
                    crate::output("  Henüz bu pencerede bir işlem tamamlanmadı.")?
                }
                continue;
            }
            if verb == "/remember" {
                let note = line.trim().strip_prefix(verb).unwrap_or_default().trim();
                hud.notice = match persona::change(|p| p.remember(note)) {
                    Ok(_) => "Not alındı · Yeni sohbetlerde bütün asistanlar bilecek".into(),
                    Err(why) => why,
                };
                continue;
            }
            if verb == "/context" {
                editor.welcome = false;
                match size.command(line, &mut chat, &cat, &mut hud) {
                    Ok(rows) => rows.iter().try_for_each(|row| crate::output(row))?,
                    Err(e) if tty => transcript::warning(&e),
                    Err(e) => return Err(e),
                }
                continue;
            }
            if verb == "/chrome" {
                hud.notice = turn_chrome(&chat);
                continue;
            }
            if verb == "/hud" {
                hud.visible = !hud.visible;
                hud.notice = if hud.visible {
                    "HUD açık"
                } else {
                    "HUD kapalı · /hud ile aç"
                }
                .into();
                continue;
            }
            if matches!(
                verb,
                "/status" | "/history" | "/read" | "/usage" | "/doctor" | "/hooks" | "/help" | "/?"
            ) {
                editor.welcome = false
            }
            if verb == "/status" {
                if rich {
                    use crate::view::amount;
                    use paint::*;
                    let t = hud.stats.tokens;
                    crate::output(&format!("  İşlem ayrıntısı · {}", chat.thinking.name()))?;
                    print(&[
                        String::new(),
                        format!(
                            "  {}   {}  ·  {}  ·  {}",
                            style(MINT, chat.provider_name()),
                            style(SKY, &hud.model),
                            style(LILAC, &hud.effort),
                            chat.connection.kind()
                        ),
                        format!(
                            "  {}   {}",
                            style(DIM, "Proje "),
                            clean(&chat.cwd.to_string_lossy())
                        ),
                        format!(
                            "  {}   {}",
                            style(DIM, "Oturum"),
                            chat.id.as_deref().unwrap_or("Yeni konuşma")
                        ),
                        format!(
                            "  IN {}   OUT {}   Cache {}   Σ {}",
                            amount(t.input),
                            amount(t.output),
                            amount(t.read),
                            amount(t.total)
                        ),
                        style(DIM, "  API tutarı standart fiyatlarla tahmini karşılıktır."),
                    ]);
                } else {
                    crate::output(&chat.description())?;
                    crate::output(&hud.rows(110).join("\n"))?;
                }
                crate::output(&hud.snapshot().details(chat.connection))?;
                for row in huddlemux_core::indicators::rights_for(
                    chat.connection,
                    &hud.cards(),
                    &hud.model,
                    huddlemux_core::time::now(),
                ) {
                    let used = row.used.map_or(String::new(), |p| {
                        format!("%{} kullanıldı · ", huddlemux_core::allowance::pct(p))
                    });
                    crate::output(&format!(
                        "{} · {used}{}\n  {}",
                        row.name, row.label, row.source
                    ))?
                }
                continue;
            }
            if let Some(result) = work.command(line, &chat) {
                editor.welcome = false;
                if let Err(e) = result {
                    if !tty {
                        return Err(e);
                    }
                    transcript::warning(&e);
                }
                work.after(&chat, false);
                continue;
            }
            if !queue.rows().is_empty()
                && matches!(
                    verb,
                    "/new"
                        | "/resume"
                        | "/api"
                        | "/sub"
                        | "/claude"
                        | "/codex"
                        | "/acp"
                        | "/all"
                        | "/back"
                        | "/handoff"
                )
            {
                transcript::warning("Önce /queue ile bekleyen mesajları kaldır veya tamamla.");
                continue;
            }
            let mut staged = None;
            let result = if verb == "/handoff" {
                history
                    .select(&chat, &cat, line, &editor.saved())
                    .map(|change| {
                        change.map(|(chat, text, after)| {
                            staged = Some((text, after));
                            chat
                        })
                    })
            } else {
                local_command(line, &chat, &mut hud.limits, data, tty)
            };
            match result {
                Ok(Some(next)) => {
                    engine = engine_for_cli();
                    cat.acp = Default::default();
                    let level = chat.thinking;
                    monitor = None;
                    chat = next;
                    chat.thinking = level;
                    size = Default::default();
                    new = true;
                    let visible = hud.visible;
                    huddlemux_core::archive::ledger::catch_up(&mut chat);
                    hud = Hud::new(&chat, &cat);
                    hud.visible = visible;
                    history = Default::default();
                    let kept = editor.saved();
                    editor = crate::editor::Editor::start(&chat, data, &mut hud);
                    if let Some((text, after)) = staged {
                        history = after;
                        editor.stage(text);
                        editor.welcome = false;
                    } else if !kept.is_empty() {
                        // The message was being written when the list was opened.
                        editor.stage(kept)
                    }
                }
                Ok(None) => {}
                Err(e) if tty => transcript::warning(&e),
                Err(e) => return Err(e),
            }
            continue;
        }
        let line = if line.starts_with("//") {
            &line[1..]
        } else {
            line
        };
        if line.len() > 96 * 1024 {
            if !tty {
                return Err("Mesaj sınırı 96 KiB.".into());
            }
            transcript::warning("Mesaj sınırı 96 KiB.");
            continue;
        }
        editor.welcome = false;
        if rich && !own {
            transcript::user(line);
        }
        drop(keys.take());
        let mut reply = Reply::start(&mut hud, rich, chat.provider_name());
        turn += 1;
        editor.carry_into(&mut reply.draft);
        reply.draft.turn = turn;
        reply.draft.codex = chat.connection == huddlemux_core::connection::Connection::Codex;
        reply.draft.queue = queue;
        if (env::var("HUDDLEMUX_LIVE").as_deref() == Ok("1")
            || env::var("ORTAK_LIVE").as_deref() == Ok("1"))
            && !chat.connection.api()
        {
            if monitor.is_none() {
                match huddlemux_core::remote::live::Monitor::start() {
                    Ok(m) => monitor = Some(m),
                    Err(e) => eprintln!("Canlı izleme kapalı · {e}"),
                }
            }
            if let Some(m) = monitor.as_ref() {
                m.begin(&chat, line);
                reply.monitor = Some(m);
            }
        }
        if !own {
            size.begins(&mut chat, &cat, &reply.hud.model)
        }
        let result = if own {
            engine.listen(&mut chat, &mut reply)
        } else {
            engine.send(&mut chat, &data.own, line, &mut reply)
        };
        if let Some(m) = monitor.as_ref() {
            m.metrics(reply.hud);
            m.finish(&chat, result.is_ok())
        }
        if let Some(c) = &engine.local {
            cat.acp = c.settings.clone();
        }
        if rich {
            if !own {
                history.add(true, line)
            }
            // Between two answers a sub-agent can have asked for a permission only.
            if !own || !reply.excerpt.is_empty() {
                history.add(false, &reply.excerpt)
            }
        }
        let goes_on = result.is_ok() && !reply.cancelled;
        if goes_on {
            reply.answer_open(false)
        }
        let cancelled = reply.cancelled;
        let mut draft = reply.finish();
        answer = draft.answered(goes_on);
        keys = still();
        if !chat.connection.api() && chat.native.is_none() {
            huddlemux_core::allowance::kept::keep(hud.owner(), &hud.limits)
        }
        let changed = draft.end_queue();
        queue = std::mem::take(&mut draft.queue);
        if draft.uncertain() {
            hud.notice = "Yönlendirme doğrulanamadı. Otomatik tekrar yapılmadı.".into();
            queue.pause()
        }
        if cancelled || result.is_err() {
            queue.pause()
        }
        tell_waiting(&queue, changed, &mut hud);
        // Nothing was sent and nothing has ended. The answer has said why.
        if rich && matches!(&result, Err(e) if huddlemux_core::engine::crew_kept(e)) {
            editor.stage(line.into());
            editor.restore(draft);
            continue;
        }
        editor.restore(draft);
        work.after(&chat, true);
        if let Err(e) = result {
            engine.renew(engine_for_cli());
            if tty {
                transcript::warning(&e)
            } else {
                return Err(e);
            }
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::ours;
    #[test]
    fn git_commands_preserve_literal_spaces_in_file_names() {
        use huddlemux_core::actions::{command_parts, submitted};
        for command in ["/undo", "/diff"] {
            for sep in [" ", "\t"] {
                let input = format!(" {command}{sep} x.txt \r\n");
                assert_eq!(command_parts(submitted(&input)), (command, " x.txt "));
            }
        }
        assert_eq!(submitted("  /quit \n"), "/quit");
        assert_eq!(submitted("  hello \n"), "hello");
    }
    #[test]
    fn a_path_at_the_beginning_is_no_command() {
        for line in [
            "/model",
            "/run ls /tmp",
            "/yok",
            "/",
            "/ask codex @a.rs neden",
        ] {
            assert!(ours(line), "{line}")
        }
        for line in [
            "/tmp/a.txt oku",
            "/Users/ali/not.md",
            "//compact",
            "merhaba /model",
        ] {
            assert!(!ours(line), "{line}")
        }
    }
}
