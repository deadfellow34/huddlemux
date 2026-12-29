//! `huddlemux account`: further accounts of Claude Code and Codex on this computer. The
//! assistant signs in by itself, in this terminal.
use crate::{Provider, chat::Chat, clean, output};
use huddlemux_core::accounts::{self, Account, Entry, Shelf, USUAL, WITH, Way};
use std::io::{self, IsTerminal, Write};

const USAGE: &str = "huddlemux account [add|login|logout|remove] claude|codex AD, ya da huddlemux account rename claude|codex AD YENİ-AD";

#[derive(Debug, PartialEq)]
enum Wish {
    List,
    Add(Provider, String),
    Login(Provider, String),
    Logout(Provider, String),
    Rename(Provider, String, String),
    Remove {
        p: Provider,
        name: String,
        chats: bool,
        yes: bool,
    },
}
fn parse(args: &[String]) -> Result<Wish, String> {
    let (flags, words): (Vec<_>, Vec<_>) = args.iter().partition(|arg| arg.starts_with("--"));
    let words: Vec<_> = words.iter().map(|word| word.as_str()).collect();
    let known = |name: &str| flags.iter().any(|flag| *flag == name);
    let removes = words.first() == Some(&"remove");
    let good = |flag: &&&String| removes && matches!(flag.as_str(), "--delete-chats" | "--yes");
    if flags.iter().any(|flag| !good(&flag)) {
        return Err(USAGE.into());
    }
    let of = |name: &str| {
        let p = Provider::parse(name).ok().filter(|p| WITH.contains(p));
        p.ok_or("Hesap yalnızca claude ve codex için eklenir.")
    };
    Ok(match words.as_slice() {
        [] | ["list"] => Wish::List,
        ["add", p, name] => Wish::Add(of(p)?, (*name).into()),
        ["login", p, name] => Wish::Login(of(p)?, (*name).into()),
        ["logout", p, name] => Wish::Logout(of(p)?, (*name).into()),
        ["rename", p, name, new] => Wish::Rename(of(p)?, (*name).into(), (*new).into()),
        ["remove", p, name] => Wish::Remove {
            p: of(p)?,
            name: (*name).into(),
            chats: known("--delete-chats"),
            yes: known("--yes"),
        },
        _ => return Err(USAGE.into()),
    })
}
pub fn run(args: Vec<String>) -> Result<u8, String> {
    let wish = parse(&args)?;
    let shelf = Shelf::here()?;
    match wish {
        Wish::List => output(&lines(&shelf.list()?).join("\n"))?,
        Wish::Add(p, name) => {
            let entry = shelf.add(p, &name)?;
            output(&shelf.take(p, entry.id)?.told())?;
            return sign_in(&shelf, p, entry.id);
        }
        Wish::Login(p, name) => return sign_in(&shelf, p, further(&shelf, p, &name)?),
        Wish::Logout(p, name) => {
            shelf.sign_out(p, further(&shelf, p, &name)?)?;
            output("Hesaptan çıkıldı. Sohbetleri duruyor.")?
        }
        Wish::Rename(p, name, new) => {
            let entry = shelf.rename(p, further(&shelf, p, &name)?, &new)?;
            output(&format!("Hesabın adı {} oldu.", entry.name))?
        }
        Wish::Remove {
            p,
            name,
            chats,
            yes,
        } => return remove(&shelf, p, &name, (chats, yes)),
    }
    Ok(0)
}
/// `--account` with a chat that is there already.
pub fn go_on(chat: &mut Chat, name: Option<&str>) -> Result<(), String> {
    let Some(name) = name else {
        return Ok(());
    };
    let p = chat.connection.provider();
    let to = Shelf::here()?.find(p, name)?;
    match accounts::go_on(chat, to)? {
        true => Ok(()),
        false => Err(format!(
            "Bu sohbet öbür hesapta kaldığı yerden açılamıyor. Pencerede özetle geçebilirsin, ya da huddlemux new {} --account ile yeni bir sohbet aç.",
            p.bin()
        )),
    }
}
fn further(shelf: &Shelf, p: Provider, name: &str) -> Result<Account, String> {
    let id = shelf.find(p, name)?;
    match id.usual() {
        true => Err(format!(
            "{USUAL} hesap {p} programının kendisinindir. Onu programın kendi komutuyla yönet."
        )),
        false => Ok(id),
    }
}
/// The assistant has the terminal for itself until it is done.
fn sign_in(shelf: &Shelf, p: Provider, id: Account) -> Result<u8, String> {
    let mut cmd = shelf.signing(p, id, Way::In)?;
    let ended = cmd.status();
    let ended = ended.map_err(|e| format!("{p} başlatılamadı. {e}"))?;
    if !ended.success() {
        let name = shelf.name(p, id).unwrap_or_default();
        return Err(format!(
            "Giriş tamamlanmadı. Yeniden denemek için huddlemux account login {} \"{name}\" yaz.",
            p.bin()
        ));
    }
    output("Hesap hazır.")?;
    Ok(0)
}
fn remove(
    shelf: &Shelf,
    p: Provider,
    name: &str,
    (chats, yes): (bool, bool),
) -> Result<u8, String> {
    let id = further(shelf, p, name)?;
    let holds = shelf.holds(p, id);
    let about = match (holds.chats, chats) {
        (0, _) => "Hiç sohbeti yok.".into(),
        (n, true) => format!("{n} sohbeti de kalıcı olarak silinir."),
        (n, false) => format!("{n} sohbeti okunabilir kalır."),
    };
    let text = format!(
        "{} · {}: hesaptan çıkılır, girişi ve ayarları bu bilgisayardan silinir. {about}",
        p,
        clean(name)
    );
    if !yes {
        if !io::stdin().is_terminal() {
            return Err(format!("{text} Onaylamak için --yes ekle."));
        }
        print!("{text} Devam edilsin mi? [e/H] ");
        io::stdout().flush().map_err(|e| e.to_string())?;
        let mut line = String::new();
        let read = io::stdin().read_line(&mut line);
        read.map_err(|e| e.to_string())?;
        if !matches!(line.trim(), "e" | "E" | "evet") {
            output("Hiçbir şey değişmedi.")?;
            return Ok(1);
        }
    }
    let told = shelf.remove(p, id, !chats)?;
    output(told.as_deref().unwrap_or("Hesap kaldırıldı."))?;
    Ok(0)
}
fn lines(all: &[Entry]) -> Vec<String> {
    let mut lines = Vec::new();
    for p in WITH {
        lines.push(p.to_string());
        lines.push(format!("  {USUAL}"));
        for e in all.iter().filter(|e| e.provider == p) {
            let trouble = e.trouble.map_or(String::new(), |why| format!("   {why}"));
            lines.push(format!("  {}{trouble}", e.name))
        }
    }
    lines.push(String::new());
    lines.push("Eklemek için: huddlemux account add claude|codex AD".into());
    lines.push("Kullanmak için: huddlemux new claude --account AD".into());
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    fn read(words: &[&str]) -> Result<Wish, String> {
        let words: Vec<_> = words.iter().map(|word| (*word).to_owned()).collect();
        parse(&words)
    }
    #[test]
    fn the_commands_are_read_and_nonsense_is_refused() {
        let claude = Provider::Claude;
        assert_eq!(read(&[]), Ok(Wish::List));
        assert_eq!(
            read(&["add", "claude", "İş"]),
            Ok(Wish::Add(claude, "İş".into()))
        );
        let gone = Wish::Remove {
            p: Provider::Codex,
            name: "İş".into(),
            chats: true,
            yes: false,
        };
        assert_eq!(read(&["remove", "codex", "İş", "--delete-chats"]), Ok(gone));
        for bad in [
            &["add", "claude"][..],
            &["add", "agy", "İş"],
            &["add", "claude", "İş", "--yes"],
            &["remove", "claude", "İş", "--force"],
            &["rename", "claude", "İş"],
            &["sil", "claude", "İş"],
        ] {
            assert!(read(bad).is_err(), "{bad:?}");
        }
    }
}
