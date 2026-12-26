//! The scripts as the shell over there gets them, and what is made of their answers.
use super::*;

#[cfg(unix)]
impl Gauge {
    fn of(all: usize) -> Self {
        Self {
            all: all.into(),
            ..Self::default()
        }
    }
}

#[test]
fn a_line_holds_nothing_but_our_own_words() {
    for system in [System::Mac, System::Linux] {
        let line = line(system, 4321);
        let (script, rest) = line
            .strip_prefix("sh -c '")
            .and_then(|l| l.split_once('\''))
            .unwrap();
        assert_eq!(rest, format!(" huddlemux-kur 4321 {OURS}"));
        // fish, csh, zsh and bash all read these signs between single quotes as they are.
        assert!(!script.contains(['\n', '!', '\'']), "{script}");
        for (at, _) in script.match_indices('\\') {
            assert_eq!(&script[at + 1..at + 2], "\"");
        }
    }
    assert!(!OURS.is_empty() && number(OURS).is_some());
    let plain = |c: u8| c.is_ascii_alphanumeric() || b".+-".contains(&c);
    assert!(OURS.bytes().all(plain), "{OURS}");
}
#[test]
fn the_line_for_windows_fits_and_says_what_the_script_says() {
    let line = line(System::Windows, 123_456_789);
    // cmd.exe takes 8191 characters with its own part.
    assert!(line.len() < 7800, "{}", line.len());
    let (options, code) = line.rsplit_once(' ').unwrap();
    assert!(options.starts_with("powershell -NoProfile -NonInteractive -InputFormat None"));
    let plain = |c: u8| c.is_ascii_alphanumeric() || b"+/=".contains(&c);
    assert!(code.bytes().all(plain));
    let script = powershell(123_456_789);
    // Two bytes for each sign, and four signs for three bytes.
    assert_eq!(code.len(), (script.len() * 2).div_ceil(3) * 4);
    // What takes the place of the old one is never put away with the copies that broke off.
    assert!(script.contains("huddlemux-old-") && !script.contains("old-*.part"));
    let front = format!("$n=123456789;$w='{OURS}';$ErrorActionPreference='Stop';");
    assert!(script.starts_with(&front), "{script}");
    assert!(script.is_ascii() && !script.contains(['\n', '#']));
}
#[test]
fn the_other_system_is_told_by_what_its_shell_answers() {
    let told = |code, out: &str, err: &str| {
        told_system(&End {
            code,
            out: out.into(),
            err: err.into(),
        })
    };
    assert_eq!(told(Some(0), "Darwin arm64\n", ""), Ok(System::Mac));
    let motd = "Welcome home\nLinux x86_64\n";
    assert_eq!(told(Some(0), motd, "perl: warning"), Ok(System::Linux));
    let git = "MINGW64_NT-10.0-22631 x86_64\n";
    assert_eq!(told(Some(0), git, ""), Ok(System::Windows));
    for shell in [
        "'uname' is not recognized as an internal or external command",
        "'uname' iç ya da dış komut, çalıştırılabilir program ya da toplu iş dosyası olarak tanınmıyor.",
        "uname : The term 'uname' is not recognized ... CommandNotFoundException",
        "Der Befehl \"uname\" ist entweder falsch geschrieben oder konnte nicht gefunden werden.",
    ] {
        assert_eq!(told(Some(1), "", shell), Ok(System::Windows), "{shell}");
    }
    // There is no program for these, and what they say is shown short and clean.
    let arm = told(Some(0), "Linux aarch64\n", "").unwrap_err();
    assert!(arm.contains("Linux aarch64"), "{arm}");
    let long = format!("Evil {}\u{1b}[31m\n", "x".repeat(900));
    let long = told(Some(0), &long, "").unwrap_err();
    assert!(long.len() < 220 && !long.contains('\u{1b}'), "{long}");
    // The bridge ran instead, or a script that lets nothing else through.
    assert_eq!(told(Some(0), "", "").unwrap_err(), BOUND);
    assert_eq!(told(Some(1), "", "not allowed").unwrap_err(), BOUND);
    // Only this one is about the way there.
    let way = told(Some(255), "", "Connection timed out").unwrap_err();
    assert!(way.contains("yanıt vermedi"), "{way}");
}
#[test]
fn a_version_is_compared_by_its_numbers() {
    assert!(
        older("0.9.3", "0.12.0")
            && older("huddlemux 0.12.0+aaa", "0.12.1+bbb")
            && older("ortak 0.12.0+aaa", "0.12.1+bbb")
    );
    assert!(older("0.22.0-rc.1+abc", "0.22.0-rc.2"));
    assert!(older("0.22.0-rc.1", "0.22.0+sha"));
    assert!(!older("huddlemux 0.22.0", "0.22.0-rc.1"));
    assert!(!older("0.12.0+aaa", "0.12.0+bbb") && !older("0.13.0", "0.12.9"));
    for odd in [
        "",
        "huddlemux",
        "ortak",
        "0.12",
        "1.2.3.4",
        "x.y.z",
        "$(id)",
    ] {
        assert!(!older(odd, "9.9.9") && !older("0.0.1", odd), "{odd}");
    }
}

/// Runs the line for Unix with this computer as the other one.
#[cfg(unix)]
mod there {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{MetadataExt, PermissionsExt, symlink},
        path::{Path, PathBuf},
        sync::atomic::AtomicU32,
    };

    /// A home folder of its own, with nothing of the real one in its reach.
    struct Home(PathBuf);
    impl Home {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("huddlemux kur-{}-{n}", std::process::id());
            let home = std::env::temp_dir().canonicalize().unwrap().join(name);
            fs::create_dir_all(&home).unwrap();
            Self(home)
        }
        fn at(&self, path: &str) -> PathBuf {
            self.0.join(path)
        }
        /// A program that says this version.
        fn program(&self, path: &str, version: &str) -> PathBuf {
            let path = self.at(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, says(version)).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        }
        fn command(&self, shell: &str, size: usize, more: &str) -> Command {
            let mut cmd = Command::new(shell);
            cmd.args(["-c", &line(System::Linux, size)])
                .env_clear()
                .env("HOME", &self.0)
                .env("PATH", format!("{more}/usr/bin:/bin"))
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            cmd
        }
        fn put(&self, program: Vec<u8>) -> Result<Done, String> {
            self.put_with(program, "")
        }
        /// `more` comes first in the PATH.
        fn put_with(&self, program: Vec<u8>, more: &str) -> Result<Done, String> {
            let cmd = self.command("/bin/sh", program.len(), more);
            let gauge = Arc::new(Gauge::of(program.len()));
            put(cmd, program, &gauge, &Cancel::default())
        }
        /// Every file below it that is a copy on its way.
        fn left(&self) -> Vec<PathBuf> {
            let mut all = Vec::new();
            let mut dirs = vec![self.0.clone()];
            while let Some(dir) = dirs.pop() {
                for entry in fs::read_dir(dir).unwrap().flatten() {
                    let path = entry.path();
                    if entry.file_type().unwrap().is_dir() {
                        dirs.push(path)
                    } else if entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(".huddlemux-")
                    {
                        all.push(path)
                    }
                }
            }
            all
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn says(version: &str) -> Vec<u8> {
        // Longer than one piece, so that it does not arrive at once.
        let mut program = format!("#!/bin/sh\necho 'huddlemux {version}'\nexit\n").into_bytes();
        program.resize(3 * PIECE + 7, b'#');
        program
    }
    const PLACE: &str = ".local/bin/huddlemux";
    fn done(first: &str) -> Result<Done, String> {
        Ok(Done {
            first: first.into(),
        })
    }

    #[test]
    fn a_missing_program_is_put_into_the_home_folder() {
        for shell in ["/bin/sh", "/bin/bash", "/bin/zsh", "/bin/dash", "/bin/tcsh"] {
            if !Path::new(shell).exists() {
                continue;
            }
            let home = Home::new();
            let program = says(OURS);
            let gauge = Arc::new(Gauge::of(program.len()));
            let cmd = home.command(shell, program.len(), "");
            let answer = put(cmd, program.clone(), &gauge, &Cancel::default());
            assert_eq!(answer, done(""), "{shell}");
            assert_eq!(fs::read(home.at(PLACE)).unwrap(), program);
            assert_eq!(fs::read(home.at(".local/bin/hmux")).unwrap(), program);
            assert!(!home.at(".local/bin/ortak").exists());
            let about = fs::metadata(home.at(PLACE)).unwrap();
            assert_eq!(about.mode() & 0o777, 0o755);
            assert!(home.left().is_empty());
            assert_eq!(gauge.sent.load(Ordering::Acquire), program.len());
        }
    }
    #[test]
    fn only_existing_legacy_aliases_of_this_program_are_updated() {
        let home = Home::new();
        let alias = home.program(".local/bin/ortak", "0.21.0");
        assert_eq!(home.put(says(OURS)), done(""));
        assert_eq!(fs::read(&alias).unwrap(), says(OURS));

        let home = Home::new();
        let alias = home.program(".local/bin/ortak", "other");
        let before = fs::read(&alias).unwrap();
        assert_eq!(home.put(says(OURS)), done(""));
        assert_eq!(fs::read(&alias).unwrap(), before);
    }
    #[test]
    fn an_older_one_is_replaced_where_it_lies() {
        // In the usual place, which the PATH does not have to name.
        let home = Home::new();
        let old = home.program(PLACE, "0.0.9+aaaaaaa");
        assert_eq!(home.put(says(OURS)), done(""));
        assert_eq!(fs::read(old).unwrap(), says(OURS));
        // Somewhere else in the home folder, where a connection finds it.
        let home = Home::new();
        let old = home.program("tools/bin/huddlemux", "0.0.9");
        let path = format!("{}:", home.at("tools/bin").display());
        assert_eq!(home.put_with(says(OURS), &path), done(""));
        assert_eq!(fs::read(old).unwrap(), says(OURS));
        assert!(!home.at(".local").exists());
        // Not in the home folder: it is left alone and named.
        let (home, other) = (Home::new(), Home::new());
        let old = other.program("huddlemux", "0.0.9");
        let path = format!("{}:", other.0.display());
        let first = home.put_with(says(OURS), &path).unwrap().first;
        assert!(old.ends_with("huddlemux") && first == old.display().to_string());
        assert_eq!(fs::read(old).unwrap(), says("0.0.9"));
        assert_eq!(fs::read(home.at(PLACE)).unwrap(), says(OURS));
    }
    #[test]
    fn a_link_to_the_usual_place_is_no_other_program() {
        let (home, other) = (Home::new(), Home::new());
        home.program(PLACE, "0.0.9");
        symlink(home.at(PLACE), other.at("huddlemux")).unwrap();
        let path = format!("{}:", other.0.display());
        assert_eq!(home.put_with(says(OURS), &path), done(""));
        assert_eq!(fs::read(home.at(PLACE)).unwrap(), says(OURS));
    }
    #[test]
    fn nothing_is_written_through_a_link() {
        let link = Err(wrong("link").to_owned());
        // The program itself, and each of the folders.
        let (home, other) = (Home::new(), Home::new());
        let theirs = other.program("huddlemux", "0.0.9");
        fs::create_dir_all(home.at(".local/bin")).unwrap();
        symlink(&theirs, home.at(PLACE)).unwrap();
        assert_eq!(home.put(says(OURS)), link);
        let path = format!("{}:", home.at(".local/bin").display());
        assert_eq!(home.put_with(says(OURS), &path), link);
        for part in [".local", ".local/bin"] {
            let home = Home::new();
            fs::create_dir_all(home.at(part).parent().unwrap()).unwrap();
            symlink(&other.0, home.at(part)).unwrap();
            assert_eq!(home.put(says(OURS)), link, "{part}");
        }
        assert_eq!(fs::read(&theirs).unwrap(), says("0.0.9"));
        assert_eq!(fs::read_dir(&other.0).unwrap().count(), 1);
        // A folder with that name is not a program.
        let home = Home::new();
        fs::create_dir_all(home.at(PLACE)).unwrap();
        assert_eq!(home.put(says(OURS)), Err(wrong("owner").to_owned()));
        // A home folder that is a link, or none at all.
        let real = Home::new();
        let home = Home(real.at("link"));
        symlink(&real.0, &home.0).unwrap();
        assert_eq!(home.put(says(OURS)), Err(wrong("home").to_owned()));
        fs::remove_file(&home.0).unwrap();
        assert_eq!(home.put(says(OURS)), Err(wrong("home").to_owned()));
    }
    #[test]
    fn a_program_of_somebody_else_is_not_replaced() {
        // Only the system has files of another owner here.
        if fs::metadata("/bin/sh").unwrap().uid()
            == fs::metadata(std::env::temp_dir()).unwrap().uid()
        {
            return;
        }
        let home = Home::new();
        fs::create_dir_all(home.at(".local/bin")).unwrap();
        if fs::hard_link("/bin/sh", home.at(PLACE)).is_err() {
            return;
        }
        assert_eq!(home.put(says(OURS)), Err(wrong("owner").to_owned()));
    }
    #[test]
    fn a_copy_that_is_not_right_is_never_used() {
        let old = says("0.0.9");
        let check = |program: Vec<u8>, size: usize, code: &str| {
            let home = Home::new();
            home.program(PLACE, "0.0.9");
            let gauge = Arc::new(Gauge::of(size));
            let cmd = home.command("/bin/sh", size, "");
            let answer = put(cmd, program, &gauge, &Cancel::default());
            assert_eq!(answer, Err(wrong(code).to_owned()));
            assert_eq!(fs::read(home.at(PLACE)).unwrap(), old);
            assert!(home.left().is_empty(), "{:?}", home.left());
        };
        check(says(OURS), says(OURS).len() + 1, "short");
        check(says("9.9.9"), says("9.9.9").len(), "runs");
        check(vec![0; 5000], 5000, "runs");
    }
    #[test]
    fn a_newer_one_is_left_alone() {
        let home = Home::new();
        home.program(PLACE, "99.0.0+abcdef0");
        let why = home.put(says(OURS)).unwrap_err();
        assert!(why.contains("daha yeni") && why.contains("99.0.0"), "{why}");
        assert_eq!(fs::read(home.at(PLACE)).unwrap(), says("99.0.0+abcdef0"));
    }
    #[test]
    fn a_newer_one_is_seen_wherever_it_lies() {
        // The first in the PATH is not the one that would be replaced.
        for (first, place) in [("0.9.0", "99.0.0"), ("99.0.0", "0.9.0")] {
            let (home, other) = (Home::new(), Home::new());
            other.program("huddlemux", first);
            home.program(PLACE, place);
            let path = format!("{}:", other.0.display());
            let why = home.put_with(says(OURS), &path).unwrap_err();
            assert!(why.contains("daha yeni") && why.contains("99.0.0"), "{why}");
            assert_eq!(fs::read(home.at(PLACE)).unwrap(), says(place));
            assert!(home.left().is_empty());
        }
    }
    #[test]
    fn unrelated_programs_are_never_overwritten() {
        let theirs = [
            "#!/bin/sh\necho 'huddlemux hesap 3'\n",
            "#!/bin/sh\necho 'gider 1.2.3'\n",
            // One that is broken, or for another system.
            "#!/bin/sh\nexit 1\n",
            "\x7fELF",
        ];
        for program in theirs {
            for place in [PLACE, "tools/bin/huddlemux"] {
                let home = Home::new();
                let old = home.program(place, "");
                fs::write(&old, program).unwrap();
                let path = format!("{}:", old.parent().unwrap().display());
                let answer = home.put_with(says(OURS), &path);
                assert_eq!(answer, Err(wrong("other").to_owned()), "{program:?}");
                assert_eq!(fs::read_to_string(&old).unwrap(), program);
                assert!(home.left().is_empty());
            }
        }
        assert!(wrong("other") != FAILED);
    }
    #[test]
    fn an_answer_in_another_code_page_is_still_an_answer() {
        let line = b"{\"v\":1,\"done\":true,\"first\":\"C:\\\\I\xfe\xfdk\\\\huddlemux.exe\"}";
        let told = listen(std::io::Cursor::new([line.as_slice(), b"\n"].concat()));
        let v = told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(v["done"], true);
        assert!(get(&v, "first").ends_with("huddlemux.exe"));
    }
    #[test]
    fn a_try_that_is_given_up_leaves_nothing_behind() {
        let home = Home::new();
        home.program(PLACE, "0.0.9");
        // Its stdin stays open, as if the line were slow: the script waits for the rest.
        let mut child = home.command("/bin/sh", 1 << 30, "");
        let mut child = child.stdin(Stdio::piped()).spawn().unwrap();
        let mut pipe = child.stdin.take().unwrap();
        let told = listen(child.stdout.take().unwrap());
        let ready = told.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(ready["ready"], "huddlemux 0.0.9");
        pipe.write_all(&[b'x'; 5000]).unwrap();
        assert_eq!(home.left().len(), 1);
        drop(pipe);
        child.wait().unwrap();
        assert!(home.left().is_empty());
        assert_eq!(fs::read(home.at(PLACE)).unwrap(), says("0.0.9"));
    }
    fn shell(line: &str) -> Command {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", line])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd
    }
    #[test]
    fn a_press_on_cancel_ends_it_while_the_line_is_full() {
        // It says that it is ready and takes nothing.
        let ready = r#"echo '{"v":1,"ready":""}'; exec sleep 30"#;
        let stop = Cancel::default();
        let quit = stop.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(400));
            quit.store(true, Ordering::Release)
        });
        let since = Instant::now();
        let gauge = Arc::new(Gauge::of(1 << 24));
        let end = put(shell(ready), vec![0; 1 << 24], &gauge, &stop);
        assert_eq!(end, Err(STOPPED.to_owned()));
        assert!(since.elapsed() < Duration::from_secs(8));
        assert!(gauge.sent.load(Ordering::Acquire) < 1 << 24);
    }
    #[test]
    fn nothing_goes_to_something_that_is_not_the_script() {
        let home = Home::new();
        let took = home.at("took");
        let end = |line: &str| {
            let gauge = Arc::new(Gauge::of(5000));
            let end = put(shell(line), vec![b'x'; 5000], &gauge, &Cancel::default());
            assert_eq!(gauge.sent.load(Ordering::Acquire), 0, "{line}");
            end.unwrap_err()
        };
        // An odd answer.
        assert_eq!(end(r#"echo '{"v":2,"ready":""}'; echo '{"v":1}'"#), BOUND);
        // The line broke before the script said a word.
        let way = end("echo 'Connection timed out' >&2; exit 255");
        assert!(way.contains("yanıt vermedi"), "{way}");
        // A computer that never stops talking is not listened to for ever.
        let since = Instant::now();
        end("yes 'x x x x x x x x x x'");
        assert!(since.elapsed() < Duration::from_secs(20));
        assert_eq!(end(r#"echo '{"v":1,"wrong":"böyle bir şey yok"}'"#), FAILED);
        // The bridge that a restricted key runs waits for a request.
        let stop = Cancel::default();
        let quit = stop.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(600));
            quit.store(true, Ordering::Release)
        });
        let bridge = shell(&format!("cat > '{}'", took.display()));
        let end = put(bridge, vec![b'x'; 5000], &Arc::new(Gauge::of(5000)), &stop);
        assert_eq!(end, Err(STOPPED.to_owned()));
        assert_eq!(fs::read(&took).unwrap(), b"");
    }
    #[test]
    fn a_line_that_breaks_on_the_way_is_told_as_that() {
        let ready = r#"echo '{"v":1,"ready":""}'; head -c 100 > /dev/null; exit 255"#;
        let gauge = Arc::new(Gauge::of(1 << 20));
        let end = put(shell(ready), vec![0; 1 << 20], &gauge, &Cancel::default());
        assert_eq!(end, Err(CUT.to_owned()));
    }
}

/// The whole way through OpenSSH to another system. scripts/install_ssh.sh starts that one
/// in a container and says with HUDDLEMUX_INSTALL_SSH where its port, key and record are.
#[cfg(unix)]
pub(in crate::ssh) mod real {
    use super::{super::super::folders, *};
    use std::path::PathBuf;

    fn folder() -> Option<PathBuf> {
        std::env::var_os("HUDDLEMUX_INSTALL_SSH").map(PathBuf::from)
    }
    /// Keeps OpenSSH away from the keys and the records of whoever runs the tests.
    pub(in crate::ssh) fn own_files(mut args: Vec<String>) -> Vec<String> {
        let Some(folder) = folder() else { return args };
        let file = |name: &str| folder.join(name).display().to_string();
        let own = [
            "-i".into(),
            file("key"),
            "-o".into(),
            format!("UserKnownHostsFile={}", file("known")),
        ];
        let fixed = [
            "GlobalKnownHostsFile=/dev/null",
            "IdentitiesOnly=yes",
            "IdentityAgent=none",
        ];
        let fixed = fixed.into_iter().flat_map(|o| ["-o".into(), o.into()]);
        args.splice(0..0, own.into_iter().chain(fixed));
        args
    }
    fn there(user: &str) -> Profile {
        let port = std::fs::read_to_string(folder().unwrap().join("port")).unwrap();
        Profile {
            name: "Deneme".into(),
            host: "127.0.0.1".into(),
            user: user.into(),
            port: port.trim().into(),
            ..Profile::default()
        }
    }
    fn connect(p: &Profile) -> Result<Value, String> {
        Pipe::connect(p, Cancel::default()).map(|(_, hello)| hello)
    }
    fn install(p: &Profile) -> Result<Done, String> {
        let gauge = Arc::default();
        let done = run(p, STOCK, &gauge, &Cancel::default());
        eprintln!("{}: {done:?}, {}", p.user, gauge.words());
        done
    }

    #[test]
    #[ignore = "needs the container of scripts/install_ssh.sh"]
    fn huddlemux_is_installed_and_updated_over_a_real_connection() {
        assert!(!STOCK.is_empty(), "build with HUDDLEMUX_FAR_DIR");
        // Nothing is there. The users have the names of their shells.
        for user in ["zsh", "bash", "fish"] {
            let p = there(user);
            assert_eq!(connect(&p).unwrap_err(), Trouble::Missing.words(), "{user}");
            let since = Instant::now();
            assert_eq!(install(&p), Ok(Done::default()), "{user}");
            eprintln!("{user}: {:.1} s", since.elapsed().as_secs_f32());
            let hello = connect(&p).unwrap();
            assert_eq!(
                (&hello["os"], &hello["version"]),
                (&json!("linux"), &json!(ours()))
            );
            assert_eq!(hello["user_install"], true);
        }
        // Somebody has an older one, and has worked there already.
        let p = there("eski");
        assert_eq!(connect(&p).unwrap_err(), Trouble::Outdated.words());
        assert_eq!(install(&p), Ok(Done::default()));
        let mut hello = connect(&p).unwrap();
        assert!(items(&hello["projects"]).is_empty() && chats::tells(&hello));
        let all = once::run(&p, &once::Order::Folders, &Cancel::default()).unwrap();
        let id = get(&items(&all["folders"])[0], "id");
        let order = once::Order::Allow(vec![id]);
        let all = once::run(&p, &order, &Cancel::default()).unwrap();
        folders::joined(&mut hello, &all);
        assert_eq!(items(&hello["projects"])[0]["dir"], "/home/eski/proje");
        // One that belongs to the system comes first, and stays as it is.
        let done = install(&there("sistem")).unwrap();
        assert_eq!(done.first, "/opt/sistem/huddlemux");
        // A key that may only run the bridge.
        assert_eq!(install(&there("bagli")).unwrap_err(), BOUND);
        // The program over there is a link, and stays one.
        assert_eq!(install(&there("link")).unwrap_err(), wrong("link"));
        // No room for it.
        let full = install(&there("dolu")).unwrap_err();
        assert!(
            [wrong("write"), wrong("short")].contains(&full.as_str()),
            "{full}"
        );
    }
}
