//! A private job object per worker on Windows. Attach before sending its stdin task.
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attr: *const std::ffi::c_void, name: *const u16) -> RawHandle;
    fn AssignProcessToJobObject(job: RawHandle, process: RawHandle) -> i32;
    fn TerminateJobObject(job: RawHandle, code: u32) -> i32;
}
pub(crate) struct Tree(OwnedHandle);
impl Tree {
    pub fn attach(child: &impl AsRawHandle) -> Option<Self> {
        // SAFETY: null security attributes and name create an unnamed, non-inheritable job.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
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
        let tree = std::mem::ManuallyDrop::new(self);
        // SAFETY: the handle is moved out once and Tree's own drop never runs.
        drop(unsafe { std::ptr::read(&tree.0) });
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
