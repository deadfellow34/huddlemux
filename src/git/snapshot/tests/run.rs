//! No command may hang Ortak, whatever it does with its pipes.
use super::*;
use crate::git::snapshot::{Fail, run};
use std::time::Instant;

fn git(lab: &Lab, args: &[&str]) -> Command {
    let mut git = Command::new("git");
    git.current_dir(&lab.repo).envs(lab.env()).args(args);
    git
}

#[test]
fn a_command_that_hangs_is_ended() {
    let lab = Lab::with_files();
    let pipe = lab.path("boru");
    let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());
    // The only part of the path that every `ps` prints as it is.
    let own = lab.root.file_name().unwrap().to_str().unwrap();
    let mine = || {
        let mut list = Command::new("ps");
        let list = list.args(["-A", "-ww", "-o", "args="]).output();
        let list = list.unwrap().stdout;
        String::from_utf8_lossy(&list).contains(own)
    };
    let waiting = || {
        // Git waits for somebody who writes, and nobody does.
        let git = git(&lab, &["hash-object", pipe.to_str().unwrap()]);
        run::start(git, Vec::new(), 100, None).unwrap()
    };
    let began = Instant::now();
    let stopped = waiting().finish(began + Duration::from_millis(300));
    assert!(matches!(stopped, Err(Fail::Skip(Skip::TooSlow))));
    assert!(began.elapsed() < Duration::from_secs(60));
    assert!(!mine());
    // Also if nobody asks for the answer.
    let running = waiting();
    while !mine() {
        assert!(began.elapsed() < Duration::from_secs(60));
    }
    drop(running);
    assert!(!mine());
}

#[test]
fn a_command_cannot_block_on_what_nobody_reads() {
    let lab = Lab::with_files();
    let until = Instant::now() + Duration::from_secs(60);
    // Far more error text than a pipe holds.
    let flood = "alias.bol=!yes hata | head -c 400000 >&2; echo tamam";
    let running = run::start(git(&lab, &["-c", flood, "bol"]), Vec::new(), 100, None);
    let reply = running.unwrap().finish(until).unwrap();
    assert_eq!(reply.out, b"tamam\n");
    assert!(reply.err.starts_with("hata") && reply.err.len() <= 4096);
    // Input that the command does not want.
    let input = vec![b'x'; 1_000_000];
    let out = run::run(git(&lab, &["--version"]), input, 100, until).unwrap();
    assert!(out.starts_with(b"git version "));
}
