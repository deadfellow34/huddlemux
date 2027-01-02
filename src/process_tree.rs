//! A private job object per worker on Windows. Attach before sending its stdin task.
use crate::process_chain::{Row, chain};
use std::{
    ffi::c_void,
    io,
    mem::{ManuallyDrop, size_of},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr,
    sync::{Mutex, MutexGuard, PoisonError},
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attr: *const c_void, name: *const u16) -> RawHandle;
    fn SetInformationJobObject(job: RawHandle, kind: i32, about: *const c_void, size: u32) -> i32;
    fn AssignProcessToJobObject(job: RawHandle, process: RawHandle) -> i32;
    fn TerminateJobObject(job: RawHandle, code: u32) -> i32;
    fn CreateToolhelp32Snapshot(what: u32, process: u32) -> RawHandle;
    fn GetSystemTimePreciseAsFileTime(now: *mut u64);
    fn Process32FirstW(list: RawHandle, entry: *mut Entry) -> i32;
    fn Process32NextW(list: RawHandle, entry: *mut Entry) -> i32;
    fn GetProcessId(process: RawHandle) -> u32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> RawHandle;
    fn GetProcessTimes(
        process: RawHandle,
        began: *mut u64,
        ended: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
    fn WaitForSingleObject(handle: RawHandle, ms: u32) -> u32;
    fn TerminateProcess(process: RawHandle, code: u32) -> i32;
}

/// `PROCESSENTRY32W`
#[repr(C)]
struct Entry {
    size: u32,
    usage: u32,
    id: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    name: [u16; 260],
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Entry>() == 568);

/// `JOBOBJECT_BASIC_LIMIT_INFORMATION`
#[repr(C)]
#[derive(Default)]
struct Basic {
    process_time: i64,
    job_time: i64,
    flags: u32,
    smallest_set: usize,
    largest_set: usize,
    processes: u32,
    affinity: usize,
    priority: u32,
    scheduling: u32,
}
/// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`
#[repr(C)]
#[derive(Default)]
struct Limits {
    basic: Basic,
    transfers: [u64; 6],
    memory: [usize; 4],
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Limits>() == 144);
/// `JobObjectExtendedLimitInformation`
const EXTENDED: i32 = 9;
/// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`
const ENDS_WITH_US: u32 = 0x2000;

fn limit(job: &OwnedHandle, flags: u32) -> bool {
    let limits = Limits {
        basic: Basic {
            flags,
            ..Basic::default()
        },
        ..Limits::default()
    };
    let (about, size) = (ptr::from_ref(&limits).cast(), size_of::<Limits>() as u32);
    // SAFETY: the job is open, and the limits live through the call and are of this size.
    unsafe { SetInformationJobObject(job.as_raw_handle(), EXTENDED, about, size) != 0 }
}

pub(crate) struct Tree(OwnedHandle);
impl Tree {
    /// For a program that works for us alone. Windows closes our handle also after a crash,
    /// and with the last one it ends all that the program has started.
    pub fn attach(child: &impl AsRawHandle) -> Option<Self> {
        let tree = Self::attach_lasting(child)?;
        // Without it the program is only left over when we crash.
        limit(&tree.0, ENDS_WITH_US);
        Some(tree)
    }
    /// A forwarded port must never outlive the process that owns it.
    pub fn tunnel(child: &impl AsRawHandle) -> Option<Self> {
        let tree = Self::attach_lasting(child)?;
        limit(&tree.0, ENDS_WITH_US).then_some(tree)
    }
    /// For a program that has to come to its own end when we do not live that long: an update
    /// half on the disk, or Git at the files of the user and the agent with a signing key that
    /// it has started.
    pub fn attach_lasting(child: &impl AsRawHandle) -> Option<Self> {
        // SAFETY: null security attributes and name create an unnamed, non-inheritable job.
        let raw = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if raw.is_null() {
            return None;
        }
        // SAFETY: this successful call returned a new handle which we own exactly once.
        let job = unsafe { OwnedHandle::from_raw_handle(raw) };
        // SAFETY: both handles remain owned and open for the duration of the call.
        let assigned =
            unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) };
        (assigned != 0).then_some(Self(job))
    }
    /// Ends the program `top` and what hangs on it, and lets go of everything else.
    fn end(self, top: u32) {
        // Nobody knows what belongs to whom then, and the job ends as a whole.
        let Some(all) = running() else {
            return;
        };
        let rows: Vec<_> = all.iter().map(|(row, _)| *row).collect();
        for id in chain(&rows, top) {
            if let Some((_, process)) = all.iter().find(|(row, _)| row.id == id) {
                // SAFETY: the handle is open and was opened with the right to do this.
                unsafe { TerminateProcess(process.as_raw_handle(), 1) };
            }
        }
        self.release()
    }
    /// Lets go without stopping anything, for a program that ended by itself. What it left
    /// running on purpose, such as an agent holding a signing key, lives on.
    pub fn release(self) {
        let tree = ManuallyDrop::new(self);
        // Else closing it would end them. If that fails, the handle stays open as long as we run.
        if limit(&tree.0, 0) {
            // SAFETY: the handle is moved out once and Tree's own drop never runs.
            drop(unsafe { ptr::read(&tree.0) })
        }
    }
}
impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: our handle references only this worker's job and remains open until after drop.
        unsafe {
            TerminateJobObject(self.0.as_raw_handle(), 1);
        }
    }
}

/// All processes that we could end. Each is held open, so that nobody else gets its id.
fn running() -> Option<Vec<(Row, OwnedHandle)>> {
    /// `TH32CS_SNAPPROCESS`
    const PROCESSES: u32 = 2;
    /// `ERROR_NO_MORE_FILES`
    const OVER: i32 = 18;
    // SAFETY: the call takes no pointers.
    let raw = unsafe { CreateToolhelp32Snapshot(PROCESSES, 0) };
    // It says -1 when it fails.
    if raw.is_null() || raw as isize == -1 {
        return None;
    }
    // SAFETY: this successful call returned a new handle which we own exactly once.
    let list = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut listed = 0;
    // SAFETY: a FILETIME is a number of eight bytes, the low half first, and can be written.
    unsafe { GetSystemTimePreciseAsFileTime(&mut listed) };
    let mut entry = Entry {
        size: size_of::<Entry>() as u32,
        usage: 0,
        id: 0,
        heap: 0,
        module: 0,
        threads: 0,
        parent: 0,
        priority: 0,
        flags: 0,
        name: [0; 260],
    };
    let mut all = Vec::new();
    // SAFETY: the list is open, and the entry can be written and tells its size.
    let mut more = unsafe { Process32FirstW(list.as_raw_handle(), &mut entry) };
    while more != 0 {
        // One that is younger than the list has the id of another one that has ended since.
        if let Some((began, process)) = open(entry.id).filter(|(began, _)| *began <= listed) {
            let (id, parent) = (entry.id, entry.parent);
            all.push((Row { id, parent, began }, process))
        }
        // SAFETY: the same.
        more = unsafe { Process32NextW(list.as_raw_handle(), &mut entry) };
    }
    // With any other error a part of the list is missing.
    let whole = io::Error::last_os_error().raw_os_error() == Some(OVER);
    whole.then_some(all)
}
/// A process that still runs, and when it was started. None also when it is not ours to end.
fn open(id: u32) -> Option<(u64, OwnedHandle)> {
    /// `PROCESS_TERMINATE`, `PROCESS_QUERY_LIMITED_INFORMATION` and `SYNCHRONIZE`
    const ACCESS: u32 = 0x1 | 0x1000 | 0x0010_0000;
    /// `WAIT_TIMEOUT`
    const RUNS: u32 = 258;
    // SAFETY: the call takes no pointers.
    let raw = unsafe { OpenProcess(ACCESS, 0, id) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: this successful call returned a new handle which we own exactly once.
    let process = unsafe { OwnedHandle::from_raw_handle(raw) };
    let (mut began, mut ended, mut kernel, mut user) = (0, 0, 0, 0);
    // SAFETY: the process is open. A FILETIME is a number of eight bytes, the low half first,
    // and each of the four can be written.
    let told = unsafe {
        GetProcessTimes(raw, &mut began, &mut ended, &mut kernel, &mut user) != 0
            // One that has ended stays in the list while somebody holds it open.
            && WaitForSingleObject(raw, 0) == RUNS
    };
    told.then_some((began, process))
}

/// The jobs of all programs that are held by an [`Apart`], by the id of their process.
static APART: Mutex<Vec<(u32, Tree)>> = Mutex::new(Vec::new());
fn held() -> MutexGuard<'static, Vec<(u32, Tree)>> {
    APART.lock().unwrap_or_else(PoisonError::into_inner)
}
/// A program whose scripts may start others as processes of their own, such as an agent that
/// works for hours. They outlive it, as they do on the other systems. Only when Huddlemux
/// crashes they end with it.
#[must_use = "one of the two ends has to be called while the process is still held open"]
pub(crate) struct Apart(u32);
impl Apart {
    pub fn new(tree: Tree, child: &impl AsRawHandle) -> Self {
        // SAFETY: the caller holds the process open.
        let id = unsafe { GetProcessId(child.as_raw_handle()) };
        held().push((id, tree));
        Self(id)
    }
    fn take(self) -> Option<Tree> {
        let mut held = held();
        let at = held.iter().position(|(id, _)| *id == self.0)?;
        Some(held.swap_remove(at).1)
    }
    /// The program has ended by itself.
    pub fn release(self) {
        if let Some(tree) = self.take() {
            tree.release()
        }
    }
    /// The program has to end now.
    pub fn end(self) {
        let top = self.0;
        if let Some(tree) = self.take() {
            tree.end(top)
        }
    }
    /// Huddlemux ends, and with our handles Windows would end everything in the jobs that are
    /// left. Whoever lets go of a process at the same time waits here, so the ids are right.
    pub fn end_all() {
        for (top, tree) in held().drain(..) {
            tree.end(top)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::Write,
        process::{Child, Command, Stdio},
        thread,
        time::{Duration, Instant},
    };

    /// Runs for half a minute.
    fn slow() -> Child {
        let mut cmd = Command::new("ping");
        cmd.args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null());
        crate::system::background(&mut cmd).spawn().unwrap()
    }
    /// Closes our handle as Windows does it after a crash.
    fn crash(tree: Tree) {
        let tree = ManuallyDrop::new(tree);
        // SAFETY: the handle is moved out once and Tree's own drop never runs.
        drop(unsafe { ptr::read(&tree.0) })
    }
    fn ends(child: &mut Child) -> bool {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            if child.try_wait().unwrap().is_some() {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = child.kill();
        let _ = child.wait();
        false
    }

    #[test]
    fn only_what_works_for_us_alone_ends_with_a_crash() {
        let mut own = slow();
        crash(Tree::attach(&own).unwrap());
        assert!(ends(&mut own));
        let mut tunnel = slow();
        crash(Tree::tunnel(&tunnel).unwrap());
        assert!(ends(&mut tunnel));
        let mut lasting = slow();
        crash(Tree::attach_lasting(&lasting).unwrap());
        assert!(!ends(&mut lasting));
    }
    #[test]
    fn what_was_let_go_lives_on_and_what_was_dropped_does_not() {
        let mut free = slow();
        Tree::attach(&free).unwrap().release();
        assert!(!ends(&mut free));
        let both: [fn(&Child) -> Option<Tree>; 2] = [Tree::attach, Tree::attach_lasting];
        for attach in both {
            let mut child = slow();
            drop(attach(&child).unwrap());
            assert!(ends(&mut child));
        }
    }
    #[test]
    fn what_a_script_has_started_apart_outlives_the_program() {
        let ways: [fn(Apart); 2] = [Apart::end, |_| Apart::end_all()];
        for (nth, end) in ways.into_iter().enumerate() {
            let dir = format!("huddlemux-apart-{}-{nth}", std::process::id());
            let dir = std::env::temp_dir().join(dir);
            fs::create_dir_all(&dir).unwrap();
            let add = |name: &str, text: &str| fs::write(dir.join(name), text).unwrap();
            let pause = "@ping -n 6 127.0.0.1 >nul\r\n";
            add("apart.cmd", &format!("{pause}@echo x>apart\r\n"));
            add(
                "below.cmd",
                &format!("@echo x>began\r\n{pause}@echo x>below\r\n"),
            );
            let mut cmd = Command::new("cmd");
            cmd.arg("/q").current_dir(&dir).stdin(Stdio::piped());
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
            let mut shell = crate::system::background(&mut cmd).spawn().unwrap();
            // For whatever is left when the test is over.
            let rest = Tree::attach_lasting(&shell).unwrap();
            let apart = Apart::new(Tree::attach(&shell).unwrap(), &shell);
            // The parent of the first one ends at once. The shell waits for the second one.
            let lines = b"cmd /c start /b cmd /c apart.cmd\r\ncmd /c below.cmd\r\n";
            let mut input = shell.stdin.take().unwrap();
            input.write_all(lines).unwrap();
            let comes = |name: &str, seconds: u64| {
                let start = Instant::now();
                while !dir.join(name).exists() && start.elapsed() < Duration::from_secs(seconds) {
                    thread::sleep(Duration::from_millis(20))
                }
                dir.join(name).exists()
            };
            assert!(comes("began", 20));
            end(apart);
            assert!(ends(&mut shell));
            assert!(comes("apart", 20), "it has lost its parent and lives on");
            assert!(!comes("below", 3), "the shell was waiting for it");
            drop(rest);
            let _ = fs::remove_dir_all(&dir);
        }
    }
}
