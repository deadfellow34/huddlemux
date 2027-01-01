//! A private job object per worker on Windows. Attach before sending its stdin task.
use std::{
    ffi::c_void,
    mem::{ManuallyDrop, size_of},
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    ptr,
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attr: *const c_void, name: *const u16) -> RawHandle;
    fn SetInformationJobObject(job: RawHandle, kind: i32, about: *const c_void, size: u32) -> i32;
    fn AssignProcessToJobObject(job: RawHandle, process: RawHandle) -> i32;
    fn TerminateJobObject(job: RawHandle, code: u32) -> i32;
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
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
}
