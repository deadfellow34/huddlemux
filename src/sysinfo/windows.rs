//! Native counters, no PowerShell or WMI. Process names are reduced to fixed labels before export.
use super::{Process, Row};
use std::{
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::null_mut,
    time::{Duration, Instant},
};

#[repr(C)]
#[derive(Default)]
struct Memory {
    size: u32,
    load: u32,
    bytes: [u64; 7],
}
#[repr(C)]
struct Entry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    base: i32,
    flags: u32,
    name: [u16; 260],
}
#[repr(C)]
#[derive(Default)]
struct Counters {
    size: u32,
    faults: u32,
    peak: usize,
    working: usize,
    rest: [usize; 6],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Time {
    low: u32,
    high: u32,
}
impl Time {
    fn value(self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
    }
}
// Here a handle is a number. process_tree.rs has some of these with handles that are owned.
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(m: *mut Memory) -> i32;
    fn GetDiskFreeSpaceExW(
        path: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
    fn GetSystemTimes(idle: *mut Time, kernel: *mut Time, user: *mut Time) -> i32;
    fn GetProcessTimes(
        h: isize,
        created: *mut Time,
        exited: *mut Time,
        kernel: *mut Time,
        user: *mut Time,
    ) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(snapshot: isize, entry: *mut Entry) -> i32;
    fn Process32NextW(snapshot: isize, entry: *mut Entry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> std::os::windows::io::RawHandle;
    fn K32GetProcessMemoryInfo(h: isize, m: *mut Counters, size: u32) -> i32;
    fn CloseHandle(handle: isize) -> i32;
}

pub(super) fn ram() -> Option<u8> {
    let mut m = Memory {
        size: size_of::<Memory>() as u32,
        ..Default::default()
    };
    // SAFETY: Length and alignment match MEMORYSTATUSEX.
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m.load.min(100) as u8)
}
pub(super) fn disk(dir: &Path) -> Option<u64> {
    let path: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut avail = 0;
    // SAFETY: null-terminated path, writable output and two optional null outputs.
    (unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut avail, null_mut(), null_mut()) } != 0)
        .then_some(avail >> 30)
}
fn ticks() -> Option<(u64, u64)> {
    let [mut idle, mut kernel, mut user] = [Time::default(); 3];
    // SAFETY: each output is a valid FILETIME.
    (unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0)
        .then(|| (idle.value(), kernel.value() + user.value()))
}
pub(super) fn cpu() -> Option<String> {
    let start = ticks()?;
    std::thread::sleep(Duration::from_millis(100));
    utilization(start)
}
fn utilization((idle, total): (u64, u64)) -> Option<String> {
    let (end, t) = ticks()?;
    let delta = t.checked_sub(total)?;
    let pct = delta
        .saturating_sub(end.checked_sub(idle)?)
        .saturating_mul(100)
        .checked_div(delta)?;
    Some(format!("{pct}%"))
}
struct Handle(isize);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: only nonzero, successfully acquired handles are wrapped.
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn usage(h: &Handle) -> Option<u64> {
    let [mut a, mut b, mut k, mut u] = [Time::default(); 4];
    // SAFETY: valid handle and four writable FILETIMEs.
    (unsafe { GetProcessTimes(h.0, &mut a, &mut b, &mut k, &mut u) } != 0)
        .then(|| k.value() + u.value())
}

/// Use one interval for the host and its processes, including the SSH health request.
pub(super) fn sample_processes() -> (Option<String>, Vec<Process>) {
    // SAFETY: TH32CS_SNAPPROCESS takes no buffer. Entry is a plain C record
    // with its required size. Enumeration only writes to that record.
    let mut rows = Vec::new();
    unsafe {
        let h = CreateToolhelp32Snapshot(2, 0);
        if h == -1 {
            return (cpu(), Vec::new());
        }
        let snap = Handle(h);
        let mut e: Entry = std::mem::zeroed();
        e.size = size_of::<Entry>() as u32;
        let mut valid = Process32FirstW(snap.0, &mut e);
        while valid != 0 {
            let name = String::from_utf16_lossy(
                &e.name[..e.name.iter().position(|x| *x == 0).unwrap_or(260)],
            );
            rows.push(Row::new(e.pid, e.parent, &name, 0, None));
            valid = Process32NextW(snap.0, &mut e);
        }
    }
    let mut samples = Vec::new();
    for process in super::descendants(rows, std::process::id()) {
        // SAFETY: read-only handle for the sample lifetime; no mutation or termination.
        let h = unsafe { OpenProcess(0x410, 0, process.pid) } as isize;
        if h == 0 {
            continue;
        }
        let h = Handle(h);
        let Some(start) = usage(&h) else { continue };
        samples.push((process, h, start, Instant::now()));
    }
    let start = ticks();
    std::thread::sleep(Duration::from_millis(100));
    let load = start.and_then(utilization);
    let processes = samples
        .into_iter()
        .filter_map(|(mut process, h, start, at)| {
            let mut c = Counters::default();
            // SAFETY: c has the documented PROCESS_MEMORY_COUNTERS layout and size.
            if unsafe { K32GetProcessMemoryInfo(h.0, &mut c, size_of::<Counters>() as u32) } == 0 {
                return None;
            }
            process.rss_kib = (c.working / 1024) as u64;
            process.cpu = usage(&h).map(|n| {
                format!(
                    "{:.1}",
                    n.saturating_sub(start) as f64 / (at.elapsed().as_secs_f64() * 100000.)
                )
            });
            Some(process)
        })
        .collect();
    (load, processes)
}
