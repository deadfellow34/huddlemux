//! Interactive setup belongs to the target OS account. Never reachable via remote stdio.
use crate::{
    approval,
    json::quote,
    model::{clean, home},
};
use huddlemux_core::{
    remote::{bridge, ssh_devices},
    system,
};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const INVALID: &str = "SSH için güvenli kullanıcı dizini bulunamadı.";
const KEY_ERR: &str =
    "Yalnızca tek satırlık ssh-ed25519 açık anahtarı kabul edilir. Özel anahtarı girmeyin.";
/// Prints a line that stays in the chat when `/ssh` runs in one.
macro_rules! say {
    ($($part:tt)*) => {
        crate::output(&format!($($part)*))?
    };
}
fn read(prompt: &str) -> Result<String, String> {
    let line = crate::transcript::typed(&format!("{prompt} "))?;
    Ok(line.unwrap_or_default().trim().to_string())
}
fn bin(home: &Path) -> Result<PathBuf, String> {
    #[cfg(windows)]
    {
        let _ = home;
        env::var_os("LOCALAPPDATA")
            .map(|s| PathBuf::from(s).join("Programs/Huddlemux CLI/bin/huddlemux.exe"))
            .filter(|p| p.is_absolute())
            .ok_or(INVALID.into())
    }
    #[cfg(not(windows))]
    {
        Ok(home.join(".local/bin/huddlemux"))
    }
}
fn file(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if !dir.is_absolute() {
        return Err(INVALID.into());
    }
    for ancestor in dir.ancestors() {
        if ancestor.is_symlink() {
            return Err(INVALID.into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if ancestor
                .symlink_metadata()
                .is_ok_and(|m| m.file_attributes() & 0x400 != 0)
            {
                return Err(INVALID.into());
            }
        }
    }
    system::private(dir).map_err(|_| INVALID)?;
    let path = dir.join(name);
    if path.is_symlink() {
        return Err(INVALID.into());
    }
    Ok(path)
}
fn install(path: &Path) -> Result<(), String> {
    let name = path.file_name().and_then(|s| s.to_str()).ok_or(INVALID)?;
    let target = file(path.parent().ok_or(INVALID)?, name)?;
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o700);
    }
    let mut src = fs::File::open(env::current_exe().map_err(|_| INVALID)?).map_err(|_| INVALID)?;
    let mut out = opts
        .open(&target)
        .map_err(|_| "Hedef mevcut veya yazılamıyor. Mevcut kurulumun üzerine yazılmadı.")?;
    if io::copy(&mut src, &mut out)
        .and_then(|_| out.sync_all())
        .is_err()
    {
        drop(out);
        let _ = fs::remove_file(&target);
        return Err("Kopyalanamadı. Disk alanını ve izinleri kontrol et.".into());
    }
    drop(out);
    if let Some(parent) = target.parent() {
        for alias in if cfg!(windows) {
            ["hmux.exe", "ortak.exe"]
        } else {
            ["hmux", "ortak"]
        } {
            let link = parent.join(alias);
            if link.symlink_metadata().is_err() {
                let _ = fs::hard_link(&target, &link);
            }
        }
    }
    Ok(())
}
fn fingerprint(public: &str) -> Result<(String, String), String> {
    let mut parts = public.split_whitespace();
    if public.contains(['\n', '\r']) || parts.next() != Some("ssh-ed25519") {
        return Err(KEY_ERR.into());
    }
    let key = parts.next().ok_or(KEY_ERR)?;
    if key.len() != 68
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/".contains(&b))
    {
        return Err(KEY_ERR.into());
    }
    #[cfg(unix)]
    let exe = PathBuf::from("/usr/bin/ssh-keygen");
    #[cfg(windows)]
    let exe = PathBuf::from(env::var_os("SystemRoot").ok_or(INVALID)?)
        .join("System32/OpenSSH/ssh-keygen.exe");
    let mut child = Command::new(exe)
        .args(["-E", "sha256", "-lf", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Sistem ssh-keygen bulunamadı.")?;
    let line = format!("ssh-ed25519 {key}");
    let written = writeln!(child.stdin.take().ok_or(KEY_ERR)?, "{line}");
    let out = child.wait_with_output().map_err(|_| KEY_ERR)?;
    if written.is_err() || !out.status.success() {
        return Err(KEY_ERR.into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let fp = text
        .split_whitespace()
        .nth(1)
        .filter(|s| s.starts_with("SHA256:"))
        .ok_or(KEY_ERR)?;
    Ok((line, fp.into()))
}
fn add_key(home: &Path) -> Result<(), String> {
    let public = read("İstemcideki id_ed25519.pub satırını gir. Vazgeçmek için Enter.")?;
    if public.is_empty() {
        return Ok(());
    }
    let (line, fp) = fingerprint(&public)?;
    let dir = home.join(".ssh");
    let path = dir.join("authorized_keys");
    let message = format!(
        "Bu anahtar bu kullanıcı olarak TAM SSH oturumu açabilir. Huddlemux proje sınırı kabuğu sınırlamaz. Parmak izini istemcide doğrula. {fp}\n{}",
        path.display()
    );
    if !approval::ask("SSH erişimi ver", &quote(&message)) {
        return Ok(());
    }
    let path = file(&dir, "authorized_keys")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let owner = home.metadata().map_err(|_| INVALID)?.uid();
        for p in [&dir, &path] {
            if let Ok(m) = p.symlink_metadata()
                && (m.uid() != owner
                    || m.mode() & 0o022 != 0
                    || (p == &path && (!m.is_file() || m.nlink() != 1)))
            {
                return Err("SSH dosya sahibini ve yazma izinlerini kontrol et.".into());
            }
        }
    }
    let mut options = OpenOptions::new();
    options.append(true).create(true).read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path).map_err(|_| INVALID)?;
    f.try_lock().map_err(|_| "Anahtar dosyası kullanımda.")?;
    let mut data = String::new();
    use std::io::Read;
    (&mut f)
        .take(1024 * 1024 + 1)
        .read_to_string(&mut data)
        .map_err(|_| INVALID)?;
    if data.len() > 1024 * 1024 {
        return Err(INVALID.into());
    }
    // Restrictions, comments and whitespace can differ for the same key.
    let blob = line.strip_prefix("ssh-ed25519 ").ok_or(KEY_ERR)?;
    if data.split_ascii_whitespace().any(|part| part == blob) {
        say!("Anahtar zaten kayıtlı. Mevcut kısıtlar korundu.");
        return Ok(());
    }
    let sep = if data.is_empty() || data.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    f.write_all(format!("{sep}{line}\n").as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|_| INVALID)?;
    say!("Açık anahtar eklendi. Kaldırmak için yalnızca {fp} ile eşleşen satırı sil.");
    Ok(())
}
fn settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let cmd = (
        "/usr/bin/open".to_owned(),
        "x-apple.systempreferences:com.apple.Sharing-Settings.extension",
    );
    #[cfg(windows)]
    let cmd = (
        PathBuf::from(env::var_os("SystemRoot").ok_or(INVALID)?)
            .join("explorer.exe")
            .to_string_lossy()
            .into_owned(),
        "ms-settings:optionalfeatures",
    );
    #[cfg(any(target_os = "macos", windows))]
    {
        Command::new(cmd.0)
            .arg(cmd.1)
            .status()
            .map_err(|_| "Sistem ayarları açılamadı.")?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    say!("Dağıtımının OpenSSH sunucu paketini ve sshd hizmetini sistem yöneticinle kontrol et.");
    Ok(())
}
pub fn run(dir: &Path, check: bool) -> Result<(), String> {
    let home = PathBuf::from(home().ok_or(INVALID)?);
    let target = bin(&home)?;
    let user = env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
    let dir = dir.canonicalize().map_err(|_| INVALID)?;
    let interactive = !check
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && io::stderr().is_terminal();
    say!(
        "\nHuddlemux SSH · {} · {} · {}",
        env!("CARGO_PKG_VERSION"),
        env::consts::OS,
        clean(&user)
    );
    say!(
        "Bu bilgisayara bağlanmak için OpenSSH sunucusu ve özel ağ gerekir. İnternete port açmayın."
    );
    if cfg!(target_os = "macos") {
        say!(
            "Mac · Sistem Ayarları → Genel → Paylaşım → Uzaktan Oturum Açma. Yalnızca gerekli kullanıcıya izin ver."
        );
    } else if cfg!(windows) {
        say!(
            "Windows · İsteğe bağlı özellikler → OpenSSH Sunucusu. Hizmetler’de sshd durumunu kontrol et. Yönetici hesabında anahtarı sistem yöneticisi kurmalıdır."
        );
    } else {
        say!("Linux · OpenSSH sunucusunu ve sshd hizmetini kontrol et.")
    }
    #[cfg(unix)]
    let hostkey = PathBuf::from("/etc/ssh/ssh_host_ed25519_key.pub");
    #[cfg(windows)]
    let hostkey = PathBuf::from(env::var_os("ProgramData").unwrap_or_default())
        .join("ssh/ssh_host_ed25519_key.pub");
    if hostkey.is_absolute()
        && let Ok(text) = fs::read_to_string(hostkey)
        && let Ok((_, fp)) = fingerprint(text.trim())
    {
        say!("Sunucu ED25519 · {fp} · İlk bağlantıda istemciyle karşılaştır.")
    }
    if interactive {
        match ssh_devices(&dir, false) {
            Ok(names) if !names.is_empty() => {
                say!("Desktop’a yapıştırın · {}@{}", clean(&user), names[0])
            }
            _ => say!("Tailscale uygulamasından cihaz adını veya IP adresini al."),
        }
    }
    loop {
        let allowed = bridge::registered(&dir)?;
        say!(
            "\nCLI kullanıcı konumu · {} · {}",
            clean(&target.to_string_lossy()),
            if system::valid(&target) {
                "bulundu"
            } else {
                "bulunamadı"
            }
        );
        say!(
            "Proje · {} · {}",
            clean(&dir.to_string_lossy()),
            if allowed { "listede" } else { "listede yok" }
        );
        say!(
            "Anahtar dosyası · {} · Bağlantı henüz sınanmadı.",
            if home.join(".ssh/authorized_keys").is_file() {
                "var"
            } else {
                "bulunamadı"
            }
        );
        if !interactive {
            return Ok(());
        }
        say!(
            "A  Otomatik hazırla · CLI ve seçili proje\n1  {}    2  CLI’ı kullanıcı konumuna kur\n3  İstemci açık anahtarı ekle    4  SSH ayarlarını aç    Enter  Bitir",
            if allowed {
                "Projeyi listeden kaldır"
            } else {
                "Bu projeyi ekle"
            }
        );
        match read("Seçim")?.as_str() {
            "a" | "A" => {
                if !system::valid(&target) && target.symlink_metadata().is_ok() {
                    say!("Hedefte başka veya çalıştırılamayan dosya var. Otomatik kurulum durdu.");
                    continue;
                }
                let copy = !system::valid(&target);
                if !copy && allowed {
                    say!("CLI ve proje hazır. Desktop’ta bağlantıyı sınayın.");
                    continue;
                }
                let mut details = String::new();
                if copy {
                    details.push_str(&format!(
                        "Çalışan CLI kopyalanacak · {}\n",
                        target.display()
                    ))
                }
                if !allowed {
                    details.push_str(&format!(
                        "SSH proje listesine eklenecek · {}\n",
                        dir.display()
                    ))
                }
                details.push_str("SSH hizmeti, güven kayıtları ve kabuk profili korunur.");
                if approval::ask("Bu bilgisayarı hazırla", &quote(&details)) {
                    if copy {
                        install(&target)?
                    }
                    if !allowed {
                        bridge::register(&dir, true)?;
                    }
                    say!("Huddlemux hazır. SSH sunucusunu ve anahtarını Desktop’tan doğrula.")
                }
            }
            "1" if approval::ask(
                if allowed {
                    "SSH listesinden kaldır"
                } else {
                    "Bu SSH hesabına projeyi göster"
                },
                &quote(&dir.to_string_lossy()),
            ) =>
            {
                bridge::register(&dir, !allowed)?;
            }
            "2" if approval::ask(
                "Mevcut CLI’ı kopyala · Var olan dosya korunur",
                &quote(&target.to_string_lossy()),
            ) =>
            {
                install(&target)?
            }
            "3" => add_key(&home)?,
            "4" => settings()?,
            "" | "q" | "/exit" => return Ok(()),
            _ => (),
        }
    }
}
