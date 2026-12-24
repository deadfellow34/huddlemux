//! Console event input with a finite wait. Reading the line-oriented stdin stream
//! here would block both provider streaming and the dashboard's refresh loop.
use super::{ahead, keys::Decoder};
use std::{
    cell::RefCell,
    io::{self, Read},
    os::windows::io::RawHandle,
};

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Record {
    kind: u16,
    padding: u16,
    down: i32,
    repeats: u16,
    key: u16,
    scan: u16,
    unit: u16,
    state: u32,
}
const _: () = assert!(size_of::<Record>() == 20);
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetStdHandle(which: u32) -> RawHandle;
    fn GetConsoleMode(handle: RawHandle, mode: *mut u32) -> i32;
    fn SetConsoleMode(handle: RawHandle, mode: u32) -> i32;
    fn GetConsoleScreenBufferInfo(handle: RawHandle, info: *mut [i16; 11]) -> i32;
    fn WaitForSingleObject(handle: RawHandle, ms: u32) -> u32;
    fn ReadConsoleInputW(handle: RawHandle, data: *mut Record, n: u32, read: *mut u32) -> i32;
    fn FlushConsoleInputBuffer(handle: RawHandle) -> i32;
}

fn handle(id: i32) -> RawHandle {
    // SAFETY: The console owns this borrowed standard handle. Calls report invalid handles.
    unsafe { GetStdHandle(id as u32) }
}
pub struct Guard(RawHandle, u32);
impl Guard {
    fn set(id: i32, clear: u32, enable: u32) -> io::Result<Self> {
        let h = handle(id);
        let mut original = 0;
        // SAFETY: original is writable and SetConsoleMode only runs after a valid read.
        if unsafe { GetConsoleMode(h, &mut original) } == 0
            || unsafe { SetConsoleMode(h, (original & !clear) | enable) } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(h, original))
    }
    pub fn output() -> io::Result<Self> {
        Self::set(-11, 0, 0x0001 | 0x0004) // processed output, VT sequences
    }
    pub fn open() -> io::Result<Self> {
        // Disable cooked input, echo, Ctrl+C signals, mouse input and Quick Edit.
        Self::set(-10, 0x0007 | 0x0010 | 0x0040, 0x0080 | 0x0200)
    }
    pub fn streaming() -> io::Result<Self> {
        Self::open()
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: restore only a handle whose original mode was saved successfully.
        unsafe {
            SetConsoleMode(self.0, self.1);
        }
    }
}
pub fn size() -> (usize, usize) {
    let mut info = [0; 11];
    // SAFETY: CONSOLE_SCREEN_BUFFER_INFO has eleven consecutive 16-bit fields.
    if unsafe { GetConsoleScreenBufferInfo(handle(-11), &mut info) } == 0 {
        return (88, 24);
    }
    let extent = |a: i16, b: i16| (i32::from(b) - i32::from(a) + 1).max(1) as usize;
    (
        extent(info[5], info[7]).min(500),
        extent(info[6], info[8]).min(200),
    )
}
/// The line of the window in which the cursor stands.
pub fn row() -> Option<usize> {
    let mut info = [0; 11];
    // SAFETY: CONSOLE_SCREEN_BUFFER_INFO has eleven consecutive 16-bit fields.
    if unsafe { GetConsoleScreenBufferInfo(handle(-11), &mut info) } == 0 {
        return None;
    }
    usize::try_from(i32::from(info[3]) - i32::from(info[6])).ok()
}
thread_local! {
    static DECODER: RefCell<Decoder> = RefCell::new(Decoder::default());
}
pub fn discard_pending() -> io::Result<()> {
    DECODER.with(|d| *d.borrow_mut() = Decoder::default());
    ahead::discard();
    // SAFETY: called only for the active console before displaying an approval.
    if unsafe { FlushConsoleInputBuffer(handle(-10)) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
struct Console(u32);
impl Read for Console {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        // Only accessed via a 4 KiB BufReader. One record produces at most 12 * 5 bytes.
        let limit = (dst.len() / 60).min(64);
        if limit == 0 {
            return Ok(0);
        }
        let h = handle(-10);
        let mut events = [Record::default(); 64];
        let mut n = 0;
        let mut bytes = Vec::new();
        // SAFETY: the only reader is the CLI thread. The requested record count is
        // bounded by events.len(). All record fields admit every possible bit pattern.
        match unsafe { WaitForSingleObject(h, self.0) } {
            0 => {}
            258 => return Ok(0),
            _ => return Err(io::Error::last_os_error()),
        }
        if unsafe { ReadConsoleInputW(h, events.as_mut_ptr(), limit as u32, &mut n) } == 0 {
            return Err(io::Error::last_os_error());
        }
        DECODER.with(|decoder| {
            let mut decoder = decoder.borrow_mut();
            for e in &events[..n as usize] {
                if e.kind == 1 && e.down != 0 {
                    for _ in 0..e.repeats.clamp(1, 12) {
                        decoder.feed(e.key, e.unit, e.state & 0x10 != 0, &mut bytes);
                    }
                }
            }
        });
        dst[..bytes.len()].copy_from_slice(&bytes);
        Ok(bytes.len())
    }
}
pub fn input(streaming: bool) -> impl io::BufRead {
    ahead::Input::new(Console(if streaming { 0 } else { 175 }))
}
