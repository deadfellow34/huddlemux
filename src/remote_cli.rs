use crate::terminal::{Guard, input};
use huddlemux_core::{
    json::quote,
    model::clean,
    remote::{
        Client, Host, Reply, Request, WARNING,
        folders::{self, Folder},
    },
    time,
};
use std::{
    io::{self, IsTerminal, Read, Write},
    path::Path,
    thread,
    time::Duration,
};

const HELP: &str =
    "huddlemux remote allow [KLASÖR]      Bu hesabın SSH proje listesine ekle\nhuddlemux remote remove [KLASÖR]     Proje erişimini kaldır\nhuddlemux remote folders              Sohbeti olan klasörler, açık olan ve olmayan\nhuddlemux remote allow --id KİMLİK…   O listeden klasör aç\nhuddlemux remote timed [--clear]      SSH penceresinin buraya bıraktığı zamanlanmış işler\nhuddlemux remote stdio                SSH makine protokolü (-T)\nhuddlemux remote serve [--write [--approve]] [--here] [--hours SAAT]   Bütün projelerin sohbetlerini paylaş, --here ile yalnızca bu klasörünkileri (varsayılan salt okunur, 8 saat, en çok 168, 0 süresiz)
huddlemux remote connect https://cihaz.ornek.ts.net:8743   Kodu terminalde gir
Telefon için aynı adresi Tailscale açıkken tarayıcıda aç.
SSH ile bağlıysan ana bilgisayarda doğrudan huddlemux --all kullan.";
const APPROVES: &str = "Mesaj ana bilgisayardaki asistana gider. Ücret doğabilir. Asistanların izin isteklerini ve sorularını kodu bilen her cihaz telefondan yanıtlayabilir, her izin bir kez geçerlidir.";
fn flush() -> Result<(), String> {
    io::stdout().flush().map_err(|e| e.to_string())
}
fn line(prompt: &str) -> Result<String, String> {
    print!("{prompt}");
    flush()?;
    let mut s = String::new();
    if io::stdin().read_line(&mut s).map_err(|e| e.to_string())? == 0 {
        return Ok("/çık".into());
    }
    Ok(s.trim().into())
}
fn secret() -> Result<String, String> {
    let _mode = Guard::open().map_err(|e| e.to_string())?;
    print!("Paylaşım kodu › ");
    flush()?;
    let mut code = String::new();
    let mut reader = input(false);
    let mut buf = [0; 256];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        for &b in &buf[..n] {
            match b {
                3 | 4 | 27 => return Err("Vazgeçildi.".into()),
                8 | 127 => {
                    code.pop();
                }
                b'\r' | b'\n' => {
                    print!("\r\n");
                    flush()?;
                    return Ok(code);
                }
                c if c.is_ascii_hexdigit() && code.len() < 24 => code.push(c.into()),
                _ => {}
            }
        }
    }
}
/// Whether the keys end a share. An arrow key begins with the byte of Escape as well.
fn closes(keys: &[u8]) -> bool {
    keys == [27] || !keys.starts_with(&[27]) && keys.iter().any(|b| matches!(b, 3 | 4 | 10 | 13))
}
fn messages(r: &Reply) {
    for m in &r.messages {
        let speaker = if m.user { "Sen" } else { "Asistan" };
        println!("\n{speaker}  ·  {}", m.text)
    }
    if !r.notice.is_empty() {
        println!("\n{}", r.notice)
    }
}
fn watch(client: &Client, key: u64, mut reply: Reply) -> Result<Reply, String> {
    let _mode = Guard::streaming().map_err(|e| e.to_string())?;
    let mut input = input(true);
    let mut buf = [0u8; 128];
    let mut cancelling = false;
    println!("Yanıt bekleniyor  ·  Ctrl+C durdur");
    while reply.active {
        if let Ok(n) = input.read(&mut buf)
            && buf[..n].contains(&3)
            && !cancelling
        {
            client.call(&Request::Cancel(key, reply.revision))?;
            cancelling = true
        }
        reply = client.call(&Request::Poll(key, reply.revision, reply.offset))?;
        if !reply.delta.is_empty() {
            print!("{}", reply.delta);
            flush()?
        }
        if reply.active {
            thread::sleep(Duration::from_millis(140))
        }
    }
    println!();
    messages(&reply);
    Ok(reply)
}
fn connect(client: Client) -> Result<(), String> {
    let mut query = String::new();
    loop {
        let list = client.call(&Request::List(query.clone()))?;
        println!(
            "\nHUDDLEMUX  /  Uzak konuşmalar  ·  {}",
            if list.writable {
                "Yazma açık"
            } else {
                "Salt okunur"
            }
        );
        for s in &list.sessions {
            println!(
                "  {}  {}  ·  {}  ·  {}  ·  {}",
                s.key, s.title, s.connection, s.model, s.project
            )
        }
        messages(&list);
        let selection = line("Numara, /ara METİN, /çık › ")?;
        if matches!(selection.as_str(), "q" | "/exit" | "/çık") {
            return Ok(());
        }
        if let Some(q) = selection.strip_prefix("/ara") {
            query = q.trim().into();
            continue;
        }
        let Some(row) = list
            .sessions
            .iter()
            .find(|s| s.key.to_string() == selection)
        else {
            continue;
        };
        let k = row.key;
        let mut reply = client.call(&Request::Read(k, String::new()))?;
        let mut older = reply.older.clone();
        println!("\n{}  ·  {}  ·  {}", row.connection, row.project, row.model);
        messages(&reply);
        if reply.active {
            reply = watch(&client, k, reply)?
        }
        println!(
            "\n/önceki  /yenile  /liste  /çık{}",
            if row.acp && list.writable {
                "  /yükle"
            } else {
                ""
            }
        );
        if list.writable {
            println!("{WARNING}")
        }
        loop {
            let text = line("Sen › ")?;
            let req = match text.as_str() {
                "/liste" | "/list" => break,
                "/çık" | "/exit" => return Ok(()),
                "/önceki" if !older.is_empty() => {
                    let page = client.call(&Request::Read(k, older.clone()))?;
                    messages(&page);
                    older = page.older;
                    continue;
                }
                "/önceki" => {
                    println!("Daha eski mesaj yok.");
                    continue;
                }
                "/yenile" => Request::Read(k, String::new()),
                "/yükle" if row.acp && list.writable => Request::Load(k, reply.revision),
                "" => continue,
                s if s.starts_with('/') && !s.starts_with("//") => {
                    println!("Uzak komut desteklenmiyor. Düz metin için // kullan.");
                    continue;
                }
                _ if !list.writable => {
                    println!("Salt okunur paylaşım.");
                    continue;
                }
                _ => Request::Send(
                    k,
                    reply.revision,
                    if text.starts_with("//") {
                        text[1..].into()
                    } else {
                        text
                    },
                ),
            };
            match client.call(&req) {
                Ok(r) => {
                    messages(&r);
                    if matches!(req, Request::Read(..)) {
                        older = r.older.clone()
                    }
                    reply = if r.active { watch(&client, k, r)? } else { r };
                }
                Err(e) => {
                    println!("{e}");
                    break;
                }
            }
        }
    }
}
/// For people in a terminal, and in one line for the window of another computer.
fn show(all: Result<Vec<Folder>, String>) -> Result<u8, String> {
    if !io::stdout().is_terminal() {
        let (line, code) = match all {
            Ok(all) => (folders::encode(&all), 0),
            Err(e) => (format!(r#"{{"v":1,"error":{}}}"#, quote(&clean(&e))), 1),
        };
        println!("{line}");
        return Ok(code);
    }
    let all = all?;
    if all.is_empty() {
        println!("Sohbeti olan klasör yok.");
        return Ok(0);
    }
    let now = time::now();
    for f in &all {
        println!(
            "{}  {}  {} sohbet · {}  {}",
            f.id,
            if f.project.is_some() {
                "açık  "
            } else {
                "kapalı"
            },
            f.chats,
            time::ago(now - f.last),
            clean(&f.dir.to_string_lossy())
        )
    }
    println!(
        "\nAçık klasörlerin sohbetlerini, bu hesaba SSH ile Huddlemux’tan giren her cihaz görür.\nAçmak için: huddlemux remote allow --id KİMLİK…   Kapatmak için klasörde: huddlemux remote remove"
    );
    Ok(0)
}
/// What `remote serve` was asked for.
#[derive(Debug, PartialEq)]
struct Serve {
    /// The chats of all projects, or only those of this folder.
    all: bool,
    write: bool,
    /// The page may answer what an assistant asks.
    approve: bool,
    /// Zero has no end.
    hours: u64,
}
impl Serve {
    /// All projects to read for eight hours, unless something else is said.
    fn asked(args: &[String]) -> Result<Self, String> {
        const HOURS: &str = "Geçerli bir saat değeri ver (--hours 0..168).";
        let (mut all, mut here, mut write, mut hours) = (false, false, false, 8);
        let mut approve = false;
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--all" => all = true,
                "--here" => here = true,
                "--write" => write = true,
                "--approve" => approve = true,
                "--hours" => {
                    let given = args.next().and_then(|raw| raw.parse().ok());
                    hours = given.filter(|&n| n <= 168).ok_or(HOURS)?
                }
                _ => return Err(HELP.into()),
            }
        }
        if all && here {
            return Err("--all ile --here birlikte kullanılamaz. Bütün projeler için ikisini de yazma, yalnızca bu klasör için --here yaz.".into());
        }
        if approve && !write {
            return Err("--approve yalnızca --write ile birlikte kullanılır.".into());
        }
        Ok(Self {
            all: !here,
            write,
            approve,
            hours,
        })
    }
    /// Which chats the devices get to see.
    fn scope(&self, dir: &Path) -> String {
        if self.all {
            return "Bütün projelerin sohbetleri  ·  Yalnızca bu klasör için --here".into();
        }
        format!("Yalnızca bu klasör: {}", clean(&dir.to_string_lossy()))
    }
    fn life(&self) -> Duration {
        let hours = if self.hours == 0 {
            365 * 24
        } else {
            self.hours
        };
        Duration::from_secs(hours * 3600)
    }
}
/// Shares the chats until somebody ends it here or the time is up.
fn serve(asked: &Serve) -> Result<(), String> {
    let dir = std::env::current_dir().map_err(|e| e.to_string())?;
    println!("Paylaşım  ·  {}", asked.scope(&dir));
    if asked.write {
        println!(
            "Yazma açık. {}",
            if asked.approve { APPROVES } else { WARNING }
        )
    } else {
        println!("Salt okunur · Mesaj göndermek için --write kullan.")
    }
    let mode = Guard::streaming().map_err(|e| e.to_string())?;
    let life = asked.life();
    let host = Host::start_for(
        dir,
        asked.all,
        asked.write,
        asked.approve,
        crate::transport(),
        life,
    )?;
    let limit = match asked.hours {
        0 => "Süre sınırı kapalı.".to_owned(),
        hours => format!("En fazla {hours} saat."),
    };
    println!(
        "{}\nPaylaşım kodu  {}\nEnter veya Ctrl+C ile kapat. {limit}",
        host.url,
        host.code()
    );
    flush()?;
    let mut input = input(true);
    let mut buf = [0; 64];
    while host.active() {
        let n = input.read(&mut buf).map_err(|e| e.to_string())?;
        if closes(&buf[..n]) {
            break;
        }
        for line in host.told() {
            println!("{}  {}", time::clock(time::now()), clean(&line))
        }
        thread::sleep(Duration::from_millis(100))
    }
    host.shutdown();
    drop(mode);
    println!("Paylaşım kapandı.");
    Ok(())
}
pub fn run(args: Vec<String>) -> Result<u8, String> {
    let Some(command) = args.first() else {
        println!("{HELP}");
        return Ok(0);
    };
    if command == "--help" || command == "help" {
        println!("{HELP}");
        return Ok(0);
    }
    if command == "stdio" && args.len() == 1 {
        if io::stdin().is_terminal() || io::stdout().is_terminal() {
            return Err("SSH için PTY kapalı olmalı (-T).".into());
        }
        huddlemux_core::remote::bridge::serve(io::stdin(), io::stdout().lock())?;
        return Ok(0);
    }
    #[cfg(unix)]
    if command == "turn-owner" && args.len() == 1 {
        huddlemux_core::remote::bridge::persistent::serve()?;
        return Ok(0);
    }
    if command == "keep" && args.len() == 1 {
        huddlemux_core::remote::bridge::keeper::keep()?;
        return Ok(0);
    }
    if command == "timed" && args.len() <= 2 {
        use huddlemux_core::remote::bridge::keeper;
        match args.get(1).map(String::as_str) {
            None => {
                let all = keeper::told()?;
                if all.is_empty() {
                    println!("Bu bilgisayarın kendiliğinden yapacağı bir iş yok.")
                }
                all.iter().for_each(|line| println!("{line}"));
            }
            Some("--clear") => {
                keeper::clear()?;
                println!("Zamanlanmış işler silindi.")
            }
            Some(_) => return Err("huddlemux remote timed [--clear]".into()),
        }
        return Ok(0);
    }
    if command == "folders" && args.len() == 1 {
        return show(folders::list());
    }
    // The folder stands in the input: a window sends it, and no shell gets to see it.
    if command == "allow" && args.len() == 2 && args[1] == "--path" {
        return show(folders::open_path(io::stdin()));
    }
    if command == "allow" && args.get(1).is_some_and(|a| a == "--id") {
        return show(folders::open(&args[2..]));
    }
    if matches!(command.as_str(), "allow" | "remove") && args.len() <= 2 {
        let path = Path::new(args.get(1).map_or(".", String::as_str));
        let root = huddlemux_core::remote::bridge::register(path, command == "allow")?;
        println!(
            "SSH · {} · {}",
            if command == "allow" {
                "Proje eklendi"
            } else {
                "Erişim kaldırıldı"
            },
            clean(&root.display().to_string())
        );
        return Ok(0);
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("Paylaşım için etkileşimli terminal gerekli.".into());
    }
    match command.as_str() {
        "serve" => serve(&Serve::asked(&args[1..])?)?,
        "connect" if args.len() == 2 => {
            huddlemux_core::remote::endpoint(args[1].trim_end_matches('/'))?;
            connect(Client::new(&args[1], &secret()?, crate::transport())?)?
        }
        _ => return Err(HELP.into()),
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(line: &str) -> Result<Serve, String> {
        let args: Vec<_> = line.split_whitespace().map(String::from).collect();
        Serve::asked(&args)
    }
    #[test]
    fn a_share_shows_all_projects_unless_only_this_folder_is_asked_for() {
        let all = Serve {
            all: true,
            write: false,
            approve: false,
            hours: 8,
        };
        for line in ["", "--all", "--all --all"] {
            assert_eq!(asked(line).as_ref(), Ok(&all), "{line}")
        }
        let here = asked("--here --write --hours 0").unwrap();
        assert!(!here.all && here.write && here.hours == 0);
        assert!(here.life() > Duration::from_secs(300 * 24 * 3600));
        let dir = Path::new("/iş/kargo");
        assert!(
            all.scope(dir).starts_with("Bütün projelerin") && !all.scope(dir).contains("kargo")
        );
        assert_eq!(here.scope(dir), "Yalnızca bu klasör: /iş/kargo");
    }
    #[test]
    fn a_share_cannot_have_two_scopes() {
        for line in ["--all --here", "--here --write --all"] {
            let error = asked(line).unwrap_err();
            assert!(error.contains("birlikte kullanılamaz"), "{line}: {error}")
        }
        for line in ["--hours", "--hours 169", "--hours -1", "--hours x"] {
            assert!(
                asked(line).unwrap_err().contains("--hours 0..168"),
                "{line}"
            )
        }
        // Whoever may only read cannot allow anything either.
        let error = asked("--approve").unwrap_err();
        assert!(error.contains("--write ile birlikte"), "{error}");
        assert!(asked("--write --approve").unwrap().approve);
        assert!(!asked("--write").unwrap().approve);
        assert_eq!(asked("--herşey").unwrap_err(), HELP);
        assert!(HELP.contains("[--here]"));
    }

    #[test]
    fn an_arrow_key_does_not_end_a_share() {
        for keys in [&b"\x1b[A"[..], b"\x1bOP", b"\x1b[5~", b"a", b""] {
            assert!(!closes(keys), "{keys:?}")
        }
        for keys in [&b"\x1b"[..], b"\r", b"\n", b"\x03", b"\x04", b"a\r"] {
            assert!(closes(keys), "{keys:?}")
        }
    }
}
