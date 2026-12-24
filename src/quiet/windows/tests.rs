use super::super::{self as quiet};
use super::*;
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    time::{Duration, Instant},
};

const ROLE: &str = "ORTAK_QUIET_ROLE";
const NEW_CONSOLE: u32 = 0x10;

fn again(role: &str) -> Command {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args(["--exact", "quiet::windows::tests::played", "--nocapture"])
        .env(ROLE, role)
        .env("ORTAK_QUIET_WORD", "iki söz \"ş\"");
    cmd
}
/// Whether windows of this process can be seen.
fn seen() -> bool {
    const FLAGS: i32 = 1;
    let mut flags = [0u32; 3];
    let size = size_of_val(&flags) as u32;
    let mut needed = 0;
    // SAFETY: USEROBJECTFLAGS are three numbers, and the station of a process stays open.
    let told = unsafe {
        let own = GetProcessWindowStation();
        GetUserObjectInformationW(own, FLAGS, flags.as_mut_ptr().cast(), size, &mut needed)
    };
    assert_ne!(told, 0);
    flags[2] & 1 != 0
}
/// What the started copies of this program do. By itself this test does nothing.
#[test]
fn played() {
    match std::env::var(ROLE).as_deref() {
        Ok("below") => println!("altta {}", seen()),
        Ok("answer") => {
            let mut line = String::new();
            io::stdin().read_line(&mut line).unwrap();
            println!(
                "{} {} {}",
                line.trim(),
                std::env::var("ORTAK_QUIET_WORD").unwrap(),
                seen()
            );
            eprintln!("uyarı");
            let below = again("below").creation_flags(NEW_CONSOLE).output().unwrap();
            println!("{}", String::from_utf8_lossy(&below.stdout));
            std::process::exit(7)
        }
        Ok("wait") => std::thread::sleep(Duration::from_secs(60)),
        _ => {}
    }
}
#[test]
fn a_program_answers_unseen_together_with_what_it_starts() {
    // While the place is made, the station of the process is another one for a moment,
    // and the other test may be doing that.
    prepare();
    let before = seen();
    let mut child = quiet::spawn(&mut again("answer"), true, true).unwrap();
    assert!(matches!(child, quiet::Child::Unseen(_)));
    assert_eq!(seen(), before);
    writeln!(child.input().unwrap(), "selam").unwrap();
    let (mut output, mut errors) = (String::new(), String::new());
    child.output().unwrap().read_to_string(&mut output).unwrap();
    child.errors().unwrap().read_to_string(&mut errors).unwrap();
    child.wait().unwrap();
    assert_eq!(child.try_wait().unwrap().unwrap().code(), Some(7));
    assert!(output.contains("selam iki söz \"ş\" false"), "{output}");
    assert!(output.contains("altta false"), "{output}");
    assert!(errors.contains("uyarı"), "{errors}")
}
#[test]
fn an_unseen_program_can_be_stopped() {
    let start = Instant::now();
    let mut child = quiet::spawn(&mut again("wait"), false, false).unwrap();
    assert!(matches!(child, quiet::Child::Unseen(_)));
    assert!(child.input().is_none() && child.errors().is_none());
    assert!(child.try_wait().unwrap().is_none());
    child.kill().unwrap();
    child.wait().unwrap();
    child.kill().unwrap();
    assert!(start.elapsed() < Duration::from_secs(30))
}
