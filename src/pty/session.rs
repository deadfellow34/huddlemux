//! A program with a terminal of its own, which goes on while others read what it writes and
//! type into it. When it ends, or is ended, nothing that it has started stays behind.
use super::unix::open_pair;
mod capture;
use std::{
    ffi::{c_int, c_void},
    fs::{File, OpenOptions},
    io::{self, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{fs::OpenOptionsExt, process::CommandExt},
    },
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

#[cfg(target_env = "musl")]
type Request = c_int;
#[cfg(not(target_env = "musl"))]
type Request = std::ffi::c_ulong;

unsafe extern "C" {
    fn setsid() -> c_int;
    fn getsid(pid: c_int) -> c_int;
    fn ioctl(fd: c_int, what: Request, ...) -> c_int;
    fn tcgetpgrp(fd: c_int) -> c_int;
    fn kill(pid: c_int, signal: c_int) -> c_int;
    fn signal(which: c_int, does: Option<extern "C" fn(c_int)>) -> usize;
    fn waitpid(pid: c_int, status: *mut c_int, how: c_int) -> c_int;
    fn waitid(kind: c_int, pid: c_int, info: *mut c_void, how: c_int) -> c_int;
}
#[cfg(target_os = "macos")]
mod os {
    pub const O_NOCTTY: i32 = 0x20000;
    pub const FIONBIO: super::Request = 0x8004_667e;
    pub const TIOCSCTTY: super::Request = 0x2000_7461;
    pub const TIOCSWINSZ: super::Request = 0x8008_7467;
    pub const WNOWAIT: i32 = 0x20;
    pub const SIGCONT: i32 = 19;
}
#[cfg(not(target_os = "macos"))]
mod os {
    pub const O_NOCTTY: i32 = 0x100;
    pub const FIONBIO: super::Request = 0x5421;
    pub const TIOCSCTTY: super::Request = 0x540e;
    pub const TIOCSWINSZ: super::Request = 0x5414;
    pub const WNOWAIT: i32 = 0x0100_0000;
    pub const SIGCONT: i32 = 18;
}
const P_PID: i32 = 1;
const WEXITED: i32 = 4;
const SIGHUP: i32 = 1;
const SIGKILL: i32 = 9;
/// The last one that has a name.
const SIGNALS: i32 = 31;
/// So long a program may take to end by itself.
const GRACE: Duration = Duration::from_millis(500);
const LOOK: Duration = Duration::from_millis(10);

/// `struct winsize`.
#[repr(C)]
struct Size {
    rows: u16,
    columns: u16,
    wide: u16,
    high: u16,
}
pub struct Session {
    master: File,
    process: Process,
}

/// Kept separate from the descriptor so a timed-out capture can close
/// its end of the PTY before waiting for the child to exit.
struct Process {
    /// The first program. It leads the session, so its number is that of the session.
    leader: i32,
    /// Its number may belong to another program from then on.
    gone: Mutex<bool>,
}

fn fails(what: &str) -> String {
    format!("{what} {}", io::Error::last_os_error())
}
/// The numbers of all programs of this computer.
#[cfg(target_os = "macos")]
fn everybody() -> Vec<i32> {
    unsafe extern "C" {
        fn proc_listallpids(to: *mut c_void, bytes: c_int) -> c_int;
    }
    // SAFETY: without a buffer it only counts.
    let count = unsafe { proc_listallpids(std::ptr::null_mut(), 0) };
    // Others may start meanwhile.
    let mut all = vec![0i32; usize::try_from(count).unwrap_or(0) + 64];
    let bytes = c_int::try_from(all.len() * 4).unwrap_or(0);
    // SAFETY: the buffer has as many bytes as is said.
    let found = unsafe { proc_listallpids(all.as_mut_ptr().cast(), bytes) };
    all.truncate(usize::try_from(found).unwrap_or(0));
    all
}
#[cfg(not(target_os = "macos"))]
fn everybody() -> Vec<i32> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|one| one.file_name().to_str()?.parse().ok())
        .collect()
}

impl Session {
    /// Starts the program. Its input and output are the terminal.
    pub fn start(cmd: Command, columns: u16, rows: u16) -> Result<Self, String> {
        Self::spawn(cmd, columns, rows, false)
    }

    fn spawn(mut cmd: Command, columns: u16, rows: u16, capture: bool) -> Result<Self, String> {
        let (master, path) = open_pair()?;
        // SAFETY: the descriptor was just opened, and nobody else has it.
        let master = File::from(unsafe { OwnedFd::from_raw_fd(master) });
        let mut open = OpenOptions::new();
        // It is the terminal of the program and never that of this one.
        open.read(true).write(true).custom_flags(os::O_NOCTTY);
        let slave = open
            .open(&path)
            .map_err(|e| format!("PTY açılamadı: {e}"))?;
        // macOS knows no size as long as nobody has opened the other end.
        resize(&master, columns, rows)?;
        if capture {
            let on: c_int = 1;
            // SAFETY: this master is privately owned and FIONBIO reads one int.
            if unsafe { ioctl(master.as_raw_fd(), os::FIONBIO, &raw const on) } < 0 {
                return Err(fails("PTY açılamadı:"));
            }
        }
        let copy = || {
            slave
                .try_clone()
                .map(Stdio::from)
                .map_err(|e| e.to_string())
        };
        cmd.stdin(copy()?).stdout(copy()?).stderr(copy()?);
        let own = || {
            // Whoever has started this program may have it ignore Ctrl+C. All that runs in the
            // terminal would take that over, and nothing there could be stopped.
            for which in 1..=SIGNALS {
                // SAFETY: only concerns the new process. Two of them always stay as they are.
                unsafe { signal(which, None) };
            }
            // SAFETY: both only concern the new process and may be called there.
            match unsafe { setsid() < 0 || ioctl(0, os::TIOCSCTTY, 0 as c_int) < 0 } {
                true => Err(io::Error::last_os_error()),
                false => Ok(()),
            }
        };
        // SAFETY: nothing is allocated and no lock is taken between fork and exec.
        unsafe { cmd.pre_exec(own) };
        let child = cmd.spawn().map_err(|e| e.to_string())?;
        // Reaped in `wait` by its number.
        Ok(Self {
            master,
            process: Process {
                leader: child.id().cast_signed(),
                gone: Mutex::new(false),
            },
        })
    }
    /// What it writes. A read fails or gives nothing when nobody holds the terminal any more.
    pub fn output(&self) -> io::Result<File> {
        self.master.try_clone()
    }
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        (&self.master).write_all(bytes)
    }
    pub fn resize(&self, columns: u16, rows: u16) -> Result<(), String> {
        resize(&self.master, columns, rows)
    }
    /// Something else than the first program has the terminal.
    pub fn busy(&self) -> bool {
        // SAFETY: only asks about a descriptor that is open.
        let front = unsafe { tcgetpgrp(self.master.as_raw_fd()) };
        front > 0 && front != self.process.leader
    }
    /// Returns the exit code, 128 plus the terminating signal, or -1 if no
    /// status is available. Read output concurrently, as for wait_checked.
    pub fn wait(&self) -> i32 {
        self.wait_checked().unwrap_or(-1)
    }
    /// Only one caller may wait. Keep reading the output while it waits:
    /// a terminal may flush pending bytes as part of the child's exit.
    pub fn wait_checked(&self) -> io::Result<i32> {
        self.process.wait_checked()
    }
    /// Ask the session to stop, then end it by force if necessary. Another
    /// thread must continue reading its output and waiting for its exit.
    pub fn end(&self) {
        self.process.end()
    }
}

impl Process {
    /// The programs that it has started and that are still there.
    fn left(&self) -> Vec<i32> {
        // SAFETY: only asks about numbers.
        let ours = |pid: &i32| *pid != self.leader && unsafe { getsid(*pid) } == self.leader;
        let mut all = everybody();
        all.retain(|pid| *pid > 1 && ours(pid));
        all
    }
    fn tell(&self, signal: i32) {
        for pid in self.left() {
            // SAFETY: the session is ours as long as its leader was not reaped.
            unsafe { kill(pid, signal) };
        }
    }
    fn wait_checked(&self) -> io::Result<i32> {
        let mut about = [0u64; 32];
        let how = WEXITED | os::WNOWAIT;
        loop {
            // SAFETY: the aligned buffer is large enough for siginfo_t.
            if unsafe { waitid(P_PID, self.leader, about.as_mut_ptr().cast(), how) } == 0 {
                break;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                // No confirmation that this PID is still ours. Do not
                // send signals to a possibly unrelated session.
                *self.gone.lock().unwrap_or_else(|e| e.into_inner()) = true;
                return Err(error);
            }
        }
        self.tell(SIGHUP);
        self.tell(os::SIGCONT);
        let until = Instant::now() + GRACE;
        while !self.left().is_empty() && Instant::now() < until {
            thread::sleep(LOOK)
        }
        self.tell(SIGKILL);
        let mut gone = self
            .gone
            .lock()
            .unwrap_or_else(|broken| broken.into_inner());
        let mut status = 0;
        *gone = true;
        loop {
            // SAFETY: waitid observed this child, and status is writable.
            if unsafe { waitpid(self.leader, &mut status, 0) } == self.leader {
                break;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error);
            }
        }
        Ok(match status & 0x7f {
            0 => status >> 8 & 0xff,
            signal => 128 + signal,
        })
    }
    /// Ends it: first as a terminal does that is closed, and by force when that is not
    /// enough. Somebody has to wait for it meanwhile.
    fn end(&self) {
        let until = Instant::now() + GRACE;
        for signal in [SIGHUP, os::SIGCONT, SIGKILL] {
            loop {
                let gone = self
                    .gone
                    .lock()
                    .unwrap_or_else(|broken| broken.into_inner());
                if *gone {
                    return;
                }
                if signal != SIGKILL || Instant::now() >= until {
                    // SAFETY: the group is that of our program, which was not reaped yet.
                    unsafe { kill(-self.leader, signal) };
                    break;
                }
                drop(gone);
                thread::sleep(LOOK)
            }
        }
    }
}
fn resize(master: &File, columns: u16, rows: u16) -> Result<(), String> {
    let size = Size {
        rows: rows.max(1),
        columns: columns.max(1),
        wide: 0,
        high: 0,
    };
    // SAFETY: the descriptor is open and the struct lives during the call.
    match unsafe { ioctl(master.as_raw_fd(), os::TIOCSWINSZ, &raw const size) } {
        0 => Ok(()),
        _ => Err(fails("PTY boyutu değişmedi:")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Read,
        sync::{Arc, mpsc},
    };

    const SIGINT: i32 = 2;

    #[test]
    fn missing_exit_status_is_not_a_success() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exit 17"]);
        let session = Session::start(command, 80, 24).unwrap();
        let mut status = 0;
        // SAFETY: this test owns the child and simulates a host that has
        // already collected the exit status before Session::wait starts.
        let reaped = unsafe { waitpid(session.process.leader, &mut status, 0) };
        assert_eq!(reaped, session.process.leader);
        assert_ne!(session.wait(), 0);
        assert!(*session.process.gone.lock().unwrap());
    }

    /// A shell, what it has written so far, and the code of its end.
    struct Shell {
        own: Arc<Session>,
        told: Arc<Mutex<String>>,
        end: mpsc::Receiver<i32>,
    }
    fn shell(args: &[&str]) -> Shell {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(args).env("PS1", "hazır> ").env_remove("ENV");
        // What a test types is no history of the user.
        cmd.env("HISTFILE", "/dev/null");
        let own = Arc::new(Session::start(cmd, 90, 20).unwrap());
        let told = Arc::new(Mutex::new(String::new()));
        let (mut from, to) = (own.output().unwrap(), told.clone());
        thread::spawn(move || {
            let mut part = [0; 4096];
            while let Ok(n @ 1..) = from.read(&mut part) {
                to.lock()
                    .unwrap()
                    .push_str(&String::from_utf8_lossy(&part[..n]))
            }
        });
        let (tx, end) = mpsc::channel();
        let waits = own.clone();
        thread::spawn(move || tx.send(waits.wait()));
        Shell { own, told, end }
    }
    impl Shell {
        fn says(&self, words: &str) -> String {
            self.says_after("", words)
        }
        fn says_after(&self, earlier: &str, words: &str) -> String {
            for _ in 0..500 {
                let told = self.told.lock().unwrap().clone();
                if told
                    .split_once(earlier)
                    .is_some_and(|(_, rest)| rest.contains(words))
                {
                    return told;
                }
                thread::sleep(LOOK)
            }
            panic!("{words}: {:?}", self.told.lock().unwrap())
        }
        /// The number that was written behind this name. The line itself has none there.
        fn number(&self, name: &str) -> i32 {
            for _ in 0..500 {
                let told = self.told.lock().unwrap().clone();
                let mut after = told.split(name).skip(1);
                let found = after.find_map(|rest| rest.split_once(" .")?.0.parse().ok());
                if let Some(found) = found {
                    return found;
                }
                thread::sleep(LOOK)
            }
            panic!("{name}: {:?}", self.told.lock().unwrap())
        }
        fn ends(&self) -> i32 {
            self.end.recv_timeout(Duration::from_secs(5)).unwrap()
        }
    }
    fn lives(pid: i32) -> bool {
        // SAFETY: signal 0 only asks.
        unsafe { kill(pid, 0) == 0 }
    }

    #[test]
    fn a_shell_reads_what_is_typed_and_knows_its_size() {
        type Does = Option<extern "C" fn(c_int)>;
        // As when a script starts this program in the background: Ctrl+C is ignored.
        // SAFETY: 1 is `SIG_IGN`, and the system gives back what it takes.
        let does = |how: usize| unsafe { std::mem::transmute::<usize, Does>(how) };
        // SAFETY: no handler of ours is set, and what counted before counts again below.
        let before = unsafe { signal(SIGINT, does(1)) };
        let s = shell(&["-i"]);
        // SAFETY: as above.
        unsafe { signal(SIGINT, does(before)) };
        s.says("hazır> ");
        s.own.write(b"stty size; tty\r").unwrap();
        s.says("20 90");
        s.says("/dev/");
        s.own.resize(120, 31).unwrap();
        s.own.write(b"stty size\r").unwrap();
        // stty writes its output before the shell can reclaim the foreground.
        s.says_after("31 120", "hazır> ");
        assert!(!s.own.busy());
        // Both commands are shell builtins. A child forked after the
        // readiness line could miss Ctrl+C and keep the foreground.
        let line = b"/bin/sh -c 'echo ba\"\"kar; IFS= read -r line'\r";
        s.own.write(line).unwrap();
        s.says("bakar");
        assert!(s.own.busy());
        // Ctrl+C reaches the program in front and not the shell.
        s.own.write(b"\x03").unwrap();
        // Input sent before the interrupt is processed can be flushed by
        // the terminal. Wait for this shell's next prompt before writing.
        s.says_after("bakar", "hazır> ");
        assert!(!s.own.busy());
        s.own.write(b"exit 3\r").unwrap();
        assert_eq!(s.ends(), 3);
    }
    #[test]
    fn nothing_stays_behind() {
        for closes in [true, false] {
            let s = shell(&["-i"]);
            s.says("hazır> ");
            // One that lets itself be asked, and one that does not hear.
            let line = b"sleep 300 & echo bir=$! .; (trap '' HUP; sleep 300) & echo iki=$! .\r";
            s.own.write(line).unwrap();
            let pids = [s.number("bir="), s.number("iki=")];
            assert!(pids.iter().all(|pid| lives(*pid)));
            match closes {
                true => s.own.end(),
                false => s.own.write(b"exit\rexit\r").unwrap(),
            }
            s.ends();
            for _ in 0..200 {
                if !pids.iter().any(|pid| lives(*pid)) {
                    break;
                }
                thread::sleep(LOOK)
            }
            assert!(!pids.iter().any(|pid| lives(*pid)), "{closes}");
            // A second time does nothing to whoever has the number now.
            s.own.end();
        }
    }
    #[test]
    fn a_program_that_is_not_there_is_an_error() {
        assert!(Session::start(Command::new("/yok/yok"), 80, 24).is_err());
    }
}
