//! What a picture run that goes wrong says. The scenarios check with `assert!` and `unwrap`
//! inside the callbacks of the window system, and no panic can leave those: it aborts the
//! program, and macOS writes a crash record of an app that did not crash. So the run ends in
//! the panic hook, before anything unwinds, with a code of its own and the whole reason on
//! stderr and in `failure.txt` beside the pictures. `scripts/matrix.py` reads the same rows.
//! Never compiled into the shipped app.
use super::option;
use crate::app::{App, Msg};
use iced::Task;
use std::{
    backtrace::{Backtrace, BacktraceStatus},
    fmt::Write as _,
    fs,
    io::Write as _,
    panic::PanicHookInfo,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};

/// The exit code of a run whose scenario failed. No signal, and no code of the app itself.
pub(crate) const CODE: i32 = 86;
const FILE: &str = "failure.txt";

/// What was known when the scenario last had its turn. The hook cannot reach the app.
#[derive(Default)]
struct Seen {
    stage: usize,
    since: Option<Instant>,
    /// The last picture that was written.
    picture: Option<&'static str>,
    /// The error line of the open chat.
    error: String,
    state: String,
}
static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

/// From now on a panic of any thread ends the run. Not where the window opens to be tried by
/// hand.
pub(crate) fn watch() {
    let folder = option("SCREENSHOTS").map(PathBuf::from);
    if folder.is_none() && option("PERF").is_none() {
        return;
    }
    if let Some(old) = folder
        .as_ref()
        .map(|dir| dir.join(FILE))
        .filter(|f| f.exists())
        && let Err(e) = fs::remove_file(&old)
    {
        eprintln!("{} is of an earlier run and stays: {e}", old.display())
    }
    std::panic::set_hook(Box::new(move |info| end(info, folder.as_deref())))
}
/// Before every step of a scenario.
pub(super) fn look(app: &App) {
    let stage = app.visual.stage;
    let start = app.visual.start.filter(|(at, _)| *at == stage);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_default();
    seen.stage = stage;
    seen.since = start.map(|(_, since)| since);
    seen.error.clone_from(&app.current().error);
    seen.state = state(app)
}
pub(super) fn taken(name: &'static str) {
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    seen.get_or_insert_default().picture = Some(name)
}
/// Lengths and states only: nothing of what stands in a chat, a draft or a note.
fn state(app: &App) -> String {
    let t = app.current();
    let yes = |on: bool| if on { "yes" } else { "no" };
    format!(
        "page {:?}, tabs {}, messages {}, busy {}, loading {}, terminal at work {}, \
         waits for an answer {}, held message {}, draft {} characters, toast {}",
        app.page,
        app.tabs.len(),
        t.docs.len(),
        yes(t.busy),
        yes(t.loading),
        yes(t.runs_there()),
        yes(t.waiting()),
        yes(t.held.is_some()),
        t.draft.text().trim_end_matches('\n').chars().count(),
        yes(app.toast.is_some()),
    )
}

/// One row for each fact. A value of several lines goes on further to the right.
fn report(case: &str, seen: Option<&Seen>, panic: &Panic) -> String {
    let mut text = format!("visual-test failed: case {case}");
    if let Some(seen) = seen {
        let _ = write!(text, ", stage {}", seen.stage);
    }
    text.push('\n');
    let mut row = |name: &str, value: &str| {
        let value = value.trim_end().replace('\n', "\n    ");
        let _ = writeln!(text, "  {name}: {value}");
    };
    row("reason", &panic.reason);
    row("place", &panic.place);
    if let Some(seen) = seen {
        if let Some(since) = seen.since {
            row("waited", &format!("{} s", since.elapsed().as_secs()))
        }
        row("last picture", seen.picture.unwrap_or("none"));
        let error = Some(seen.error.as_str()).filter(|e| !e.is_empty());
        row("error in the chat", error.unwrap_or("none"));
        row("state", &seen.state)
    }
    if let Some(trace) = &panic.trace {
        row("backtrace", &format!("\n{trace}"))
    }
    text
}
struct Panic {
    reason: String,
    place: String,
    trace: Option<String>,
}
impl Panic {
    fn of(info: &PanicHookInfo<'_>) -> Self {
        let place = info.location().map_or("unknown".into(), |l| l.to_string());
        let thread = thread::current();
        let place = match thread.name() {
            Some("main") => place,
            name => format!(
                "{place}, in the thread {}",
                name.unwrap_or("without a name")
            ),
        };
        // Only with RUST_BACKTRACE, as everywhere in Rust.
        let trace = Backtrace::capture();
        let asked = trace.status() == BacktraceStatus::Captured;
        let reason = info.payload_as_str();
        Self {
            reason: reason.unwrap_or("a panic without words").to_owned(),
            place,
            trace: asked.then(|| trace.to_string()),
        }
    }
}

fn end(info: &PanicHookInfo<'_>, folder: Option<&Path>) {
    static ENDS: AtomicBool = AtomicBool::new(false);
    if ENDS.swap(true, Ordering::SeqCst) {
        // Another thread is saying why already, and this one must not unwind meanwhile.
        loop {
            thread::park()
        }
    }
    let case = super::setting("CASE").unwrap_or_default();
    let case = if case.is_empty() { "(none)" } else { &case };
    // Whoever panicked may hold the lock. Then the rest is still worth saying.
    let seen = SEEN.try_lock().ok();
    let seen = seen.as_ref().and_then(|seen| seen.as_ref());
    let mut text = report(case, seen, &Panic::of(info));
    if let Some(Err(e)) = folder.map(|dir| fs::write(dir.join(FILE), &text)) {
        let _ = writeln!(text, "  {FILE}: not written, {e}");
    }
    // Not `eprint!`, which panics when nobody reads.
    let _ = std::io::stderr().write_all(text.as_bytes());
    #[cfg(unix)]
    unix::end_family();
    leave()
}
fn leave() -> ! {
    // `exit` would run the last handlers of the graphics libraries while their threads go on.
    #[cfg(unix)]
    unix::leave(CODE);
    #[cfg(not(unix))]
    std::process::exit(CODE)
}
/// The made-up assistants need Unix, so elsewhere there is nobody to end.
#[cfg(unix)]
mod unix {
    use std::{
        io::{self, Write as _},
        process::{Command, Stdio},
    };
    unsafe extern "C" {
        fn _exit(code: i32) -> !;
        fn kill(pid: i32, signal: i32) -> i32;
    }
    const KILL: i32 = 9;
    const STOP: i32 = if cfg!(target_os = "macos") { 17 } else { 19 };

    pub fn leave(code: i32) -> ! {
        // SAFETY: ends the process and touches no memory of it.
        unsafe { _exit(code) }
    }
    /// Assistants run in process groups of their own and would go on without the window. They
    /// are stopped first, so that none starts another one between the look and the end.
    pub fn end_family() {
        let mut stopped = Vec::new();
        loop {
            let found = match table() {
                Ok(rows) => below(std::process::id() as i32, &rows),
                Err(e) => {
                    let _ = writeln!(io::stderr(), "  children: not looked for, {e}");
                    break;
                }
            };
            let new: Vec<_> = found.into_iter().filter(|p| !stopped.contains(p)).collect();
            if new.is_empty() {
                break;
            }
            new.iter().for_each(|pid| send(*pid, STOP));
            stopped.extend(new)
        }
        stopped.into_iter().for_each(|pid| send(pid, KILL))
    }
    fn send(pid: i32, signal: i32) {
        // SAFETY: plain numbers, and only of processes that this one has started. One that
        // is gone is an error, which changes nothing.
        unsafe {
            kill(pid, signal);
        }
    }
    /// Every process with its parent, without the one that lists them.
    fn table() -> io::Result<Vec<(i32, i32)>> {
        let mut ps = Command::new("/bin/ps");
        ps.args(["-axo", "pid=,ppid="])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let ps = ps.spawn()?;
        let own = ps.id() as i32;
        let out = ps.wait_with_output()?.stdout;
        let text = String::from_utf8_lossy(&out);
        let row = |line: &str| {
            let mut numbers = line.split_whitespace().map(str::parse);
            Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
        };
        Ok(text
            .lines()
            .filter_map(row)
            .filter(|(pid, _)| *pid != own)
            .collect())
    }
    /// Children, their children and so on.
    pub fn below(root: i32, rows: &[(i32, i32)]) -> Vec<i32> {
        let mut found = vec![root];
        let mut at = 0;
        while let Some(&parent) = found.get(at) {
            let children = rows
                .iter()
                .filter(|(_, p)| *p == parent)
                .map(|(pid, _)| *pid);
            let new: Vec<_> = children.filter(|pid| !found.contains(pid)).collect();
            found.extend(new);
            at += 1
        }
        found.split_off(1)
    }
}

/// HUDDLEMUX_CASE=fail-stage, fail-assert and fail-thread go wrong on purpose, with a made-up
/// assistant at work, to see that a run ends as it should.
pub(super) fn run(app: &mut App, case: &str) -> Task<Msg> {
    match app.visual.stage {
        0 => return super::shot(app, "fail-before"),
        1 => {
            #[cfg(unix)]
            helper().unwrap();
            app.visual.stage += 1
        }
        2 if case == "fail-assert" => assert_eq!(app.tabs.len(), 7, "seven chats\nare open"),
        2 if case == "fail-thread" => {
            app.visual.stage += 1;
            thread::spawn(|| panic!("a thread behind the window fails"));
        }
        _ => {}
    }
    Task::none()
}
/// A shell with a child, in a group of its own as an assistant has it.
#[cfg(unix)]
fn helper() -> std::io::Result<()> {
    use std::{os::unix::process::CommandExt, process::Command};
    let mut shell = Command::new("/bin/sh");
    shell.args(["-c", "sleep 100 & wait"]).process_group(0);
    let child = shell.spawn()?;
    println!("fail: helper {}", child.id());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::text_editor::Content;

    fn panic(reason: &str) -> Panic {
        Panic {
            reason: reason.into(),
            place: "src/visual.rs:1:2".into(),
            trace: None,
        }
    }
    #[test]
    fn a_failure_names_the_stage_and_what_was_seen_last() {
        let seen = Seen {
            stage: 11,
            since: Some(Instant::now()),
            picture: Some("live-more"),
            error: String::new(),
            state: "page Chat".into(),
        };
        let text = report("live", Some(&seen), &panic("left\nright\n"));
        let rows: Vec<_> = text.lines().collect();
        assert_eq!(
            rows,
            [
                "visual-test failed: case live, stage 11",
                "  reason: left",
                "    right",
                "  place: src/visual.rs:1:2",
                "  waited: 0 s",
                "  last picture: live-more",
                "  error in the chat: none",
                "  state: page Chat",
            ]
        );
        // Before the first step there is still a reason.
        let text = report("live", None, &panic("early"));
        assert!(text.starts_with("visual-test failed: case live\n  reason: early\n"));
    }
    #[test]
    fn the_state_tells_lengths_and_no_words() {
        let mut app = App::new().0;
        app.tab().draft = Content::with_text("gizli söz");
        app.toast = Some(crate::toast::Toast::new("gizli bildirim"));
        let text = state(&app);
        assert!(
            text.contains("page Chat, tabs 1, messages 0, busy no"),
            "{text}"
        );
        assert!(text.contains("held message no, draft 9 characters, toast yes"));
        assert!(!text.contains("gizli"));
        app.tab().hold();
        let text = state(&app);
        assert!(
            text.contains("held message yes, draft 0 characters"),
            "{text}"
        );
    }
    #[cfg(unix)]
    #[test]
    fn only_the_own_family_is_ended() {
        let rows = [
            (10, 1),
            (11, 10),
            (12, 11),
            (13, 12),
            (20, 1),
            (21, 20),
            (1, 0),
            (0, 0),
        ];
        assert_eq!(unix::below(10, &rows), [11, 12, 13]);
        assert!(unix::below(13, &rows).is_empty());
        assert_eq!(unix::below(1, &rows).len(), 6);
    }
    /// Runs only as a program of its own, for the test below: it ends its whole process.
    #[cfg(unix)]
    #[test]
    #[ignore = "ends the process"]
    fn dies() {
        if std::env::var_os("HUDDLEMUX_SCREENSHOTS").is_none() {
            return;
        }
        watch();
        helper().unwrap();
        // A thread that waits would keep an ordinary end from coming.
        let _ = thread::spawn(|| panic!("one\ntwo")).join();
        unreachable!()
    }
    #[cfg(unix)]
    #[test]
    fn a_panic_ends_the_run_with_a_code_and_leaves_nobody_behind() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), "old").unwrap();
        let start = Instant::now();
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "visual::fail::tests::dies",
                "--ignored",
                "--nocapture",
            ])
            .env("HUDDLEMUX_SCREENSHOTS", dir.path())
            .env("HUDDLEMUX_CASE", "try")
            .env_remove("RUST_BACKTRACE")
            .env_remove("RUST_LIB_BACKTRACE")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(CODE), "{out:?}");
        let text = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(text.starts_with(
            "visual-test failed: case try\n  reason: one\n    two\n  place: src/visual/fail.rs:"
        ));
        assert!(String::from_utf8_lossy(&out.stderr).contains(&text));
        // The shell and its child hold the pipes, and `output` waits for them: both are gone.
        let took = start.elapsed().as_secs();
        assert!(took < 60, "somebody went on for {took} s");
        let said = String::from_utf8_lossy(&out.stdout);
        let helper = said.lines().find_map(|l| l.split("fail: helper ").nth(1));
        let helper = helper.unwrap().trim().to_owned();
        let ps = std::process::Command::new("/bin/ps")
            .args(["-o", "stat=", "-p", &helper])
            .output();
        let state = String::from_utf8_lossy(&ps.unwrap().stdout)
            .trim()
            .to_owned();
        assert!(state.is_empty() || state.starts_with('Z'), "{state}");
    }
}
