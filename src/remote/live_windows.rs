//! Local machine pipe, one server instance. The marker is an opaque name,
//! never a path to open. A client must verify the pipe server's token before
//! reading and disallows impersonation. A restrictive ACL also protects the
//! stream from processes outside this account, including other logon sessions.
//! The steps have a pipe of their own beside it, with the same owner and the same checks.
//! A terminal waits for no reader longer than it wants to, so its ends are overlapped.
use super::*;
use std::{
    ffi::c_void,
    io::{Error, ErrorKind, Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
    },
    ptr::null_mut,
    thread,
};

#[repr(C)]
struct Attributes {
    size: u32,
    descriptor: *mut c_void,
    inherit: i32,
}
/// Where the system writes how a started reading or writing went.
#[repr(C)]
struct Overlapped {
    internal: usize,
    high: usize,
    offset: u64,
    event: RawHandle,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(attr: *const Attributes, manual: i32, set: i32, name: *const u16) -> RawHandle;
    fn WaitForSingleObject(handle: RawHandle, ms: u32) -> u32;
    fn GetOverlappedResult(pipe: RawHandle, o: *mut Overlapped, n: *mut u32, wait: i32) -> i32;
    fn CancelIoEx(pipe: RawHandle, o: *mut Overlapped) -> i32;
    fn ReadFile(
        pipe: RawHandle,
        buf: *mut c_void,
        len: u32,
        read: *mut u32,
        o: *mut Overlapped,
    ) -> i32;
    fn WriteFile(
        pipe: RawHandle,
        buf: *const c_void,
        len: u32,
        written: *mut u32,
        o: *mut Overlapped,
    ) -> i32;
    fn CreateNamedPipeW(
        path: *const u16,
        access: u32,
        mode: u32,
        count: u32,
        out: u32,
        input: u32,
        wait: u32,
        attr: *const Attributes,
    ) -> RawHandle;
    fn ConnectNamedPipe(pipe: RawHandle, overlap: *mut c_void) -> i32;
    fn DisconnectNamedPipe(pipe: RawHandle) -> i32;
    fn GetNamedPipeServerProcessId(pipe: RawHandle, id: *mut u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> RawHandle;
    fn GetCurrentProcess() -> RawHandle;
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
    fn PeekNamedPipe(
        pipe: RawHandle,
        buf: *mut c_void,
        len: u32,
        read: *mut u32,
        total: *mut u32,
        left: *mut u32,
    ) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(process: RawHandle, access: u32, token: *mut RawHandle) -> i32;
    fn GetTokenInformation(
        token: RawHandle,
        kind: u32,
        data: *mut c_void,
        len: u32,
        needed: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, string: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        s: *const u16,
        rev: u32,
        descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
}
fn sid(process: RawHandle) -> Option<String> {
    // SAFETY: a successful token query returns TOKEN_USER at the start of
    // the aligned allocation. The SID remains valid until after conversion.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(process, 8, &mut token) == 0 {
            return None;
        }
        let token = OwnedHandle::from_raw_handle(token);
        let mut buf = [0usize; 128];
        let mut n = 0;
        if GetTokenInformation(
            token.as_raw_handle(),
            1,
            buf.as_mut_ptr().cast(),
            size_of_val(&buf) as u32,
            &mut n,
        ) == 0
        {
            return None;
        }
        let mut ptr = null_mut();
        if ConvertSidToStringSidW(buf[0] as *mut c_void, &mut ptr) == 0 {
            return None;
        }
        let mut len = 0;
        while *ptr.add(len) != 0 {
            len += 1
        }
        let result = String::from_utf16(std::slice::from_raw_parts(ptr, len)).ok();
        LocalFree(ptr.cast());
        result
    }
}
// This is the live IPC address shared with already running terminals. Older
// clients derive it directly from the opaque tag, with no version negotiation.
fn name(tag: &str) -> String {
    format!(r"\\.\pipe\ortak-live-{tag}")
}
fn second(tag: &str) -> String {
    name(tag) + "-steps"
}
/// PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED
const BOTH: u32 = 0x4008_0003;
fn bind(name: &str) -> Option<OwnedHandle> {
    // SAFETY: the two input strings are NUL terminated, security attributes
    // are copied on creation and the descriptor is freed exactly once.
    unsafe {
        let user = sid(GetCurrentProcess())?;
        let acl = format!("D:P(A;;GA;;;{user})\0")
            .encode_utf16()
            .collect::<Vec<_>>();
        let mut attr = Attributes {
            size: size_of::<Attributes>() as u32,
            descriptor: null_mut(),
            inherit: 0,
        };
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            acl.as_ptr(),
            1,
            &mut attr.descriptor,
            null_mut(),
        ) == 0
        {
            return None;
        }
        let path = format!("{name}\0").encode_utf16().collect::<Vec<_>>();
        // PIPE_REJECT_REMOTE_CLIENTS
        let h = CreateNamedPipeW(path.as_ptr(), BOTH, 8, 1, 65536, 4096, 400, &attr);
        LocalFree(attr.descriptor);
        if h as isize == -1 {
            return None;
        }
        Some(OwnedHandle::from_raw_handle(h))
    }
}
/// The end of a reader. SECURITY_ANONYMOUS: the other end learns nothing of who asks.
fn open(name: &str, writes: bool) -> std::io::Result<fs::File> {
    let mut how = fs::OpenOptions::new();
    how.read(true).write(writes).custom_flags(0x100000);
    how.open(name)
}
/// The same, once whoever is being answered has gone.
fn reach(name: &str, writes: bool, until: Instant) -> std::io::Result<fs::File> {
    loop {
        match open(name, writes) {
            Err(e) if e.raw_os_error() == Some(BUSY) && Instant::now() < until => {
                thread::sleep(Duration::from_millis(5))
            }
            end => return end,
        }
    }
}
pub struct Publisher(PathBuf);
impl Publisher {
    pub fn start(dir: &Path, state: &Arc<Mutex<Turns>>) -> Result<Self, String> {
        let tag = super::super::random_code()?;
        let path = dir.join(&tag);
        let first = End::open(&name(&tag)).ok_or("Kullanıcıya özel izleme kanalı açılamadı.")?;
        // Without it the terminal is seen as one of an older Ortak. Who finds the record looks
        // for both.
        let steps = End::open(&second(&tag));
        fs::File::create_new(&path).map_err(|_| "İzleme kaydı oluşturulamadı.")?;
        let weak = Arc::downgrade(state);
        thread::spawn(move || first.serve(&weak, End::snapshot));
        if let Some(steps) = steps {
            let weak = Arc::downgrade(state);
            thread::spawn(move || steps.serve(&weak, End::steps));
        }
        Ok(Self(path))
    }
}
impl Drop for Publisher {
    fn drop(&mut self) {
        if let Some(tag) = self.0.file_name().and_then(|s| s.to_str()) {
            drop(open(&name(tag), false));
            // They would find out by themselves, but not as soon.
            drop(open(&second(tag), true))
        }
        let _ = fs::remove_file(&self.0);
    }
}

const PENDING: i32 = 997;
const CONNECTED: i32 = 535;
const BUSY: i32 = 231;
/// So often a pipe looks whether its terminal is still there.
const LOOK: Duration = Duration::from_secs(1);
/// The end of the terminal in a pipe.
struct End {
    pipe: OwnedHandle,
    event: OwnedHandle,
}
type Answer = fn(&End, &Weak<Mutex<Turns>>) -> Option<()>;
impl End {
    fn open(name: &str) -> Option<Self> {
        let pipe = bind(name)?;
        // SAFETY: an event without a name and attributes. The new handle has one owner.
        let event = unsafe {
            let event = CreateEventW(null_mut(), 1, 0, null_mut());
            if event.is_null() {
                return None;
            }
            OwnedHandle::from_raw_handle(event)
        };
        Some(Self { pipe, event })
    }
    /// Starts something and waits for its end, but not longer than until then. Gives how
    /// many bytes went over.
    fn timed(
        &self,
        until: Instant,
        start: impl FnOnce(RawHandle, *mut Overlapped) -> i32,
    ) -> Result<usize, i32> {
        let mut o = Overlapped {
            internal: 0,
            high: 0,
            offset: 0,
            event: self.event.as_raw_handle(),
        };
        let pipe = self.pipe.as_raw_handle();
        let code = || Error::last_os_error().raw_os_error().unwrap_or(0);
        if start(pipe, &mut o) == 0 {
            match code() {
                PENDING => {}
                CONNECTED => return Ok(0),
                failed => return Err(failed),
            }
        }
        let left = until.saturating_duration_since(Instant::now()).as_millis();
        let mut n = 0;
        // SAFETY: both handles live as long as `self`. The last call waits until the system
        // has let go of `o` and of the buffer of the caller, also after it was cancelled.
        let done = unsafe {
            if WaitForSingleObject(self.event.as_raw_handle(), left as u32) != 0 {
                CancelIoEx(pipe, &mut o);
            }
            GetOverlappedResult(pipe, &mut o, &mut n, 1) != 0
        };
        if done { Ok(n as usize) } else { Err(code()) }
    }
    fn receive(&self, part: &mut [u8], until: Instant) -> Option<usize> {
        let (buf, len) = (part.as_mut_ptr().cast(), part.len() as u32);
        // SAFETY: `timed` returns when nothing is written to `part` any more.
        let read = self.timed(until, |pipe, o| unsafe {
            ReadFile(pipe, buf, len, null_mut(), o)
        });
        read.ok().filter(|n| *n > 0)
    }
    fn send(&self, mut data: &[u8], until: Instant) -> Option<()> {
        while !data.is_empty() {
            let (buf, len) = (data.as_ptr().cast(), data.len().min(32 * 1024) as u32);
            // SAFETY: `timed` returns when nothing is read from `data` any more.
            let sent = self.timed(until, |pipe, o| unsafe {
                WriteFile(pipe, buf, len, null_mut(), o)
            });
            data = &data[sent.ok().filter(|n| *n > 0)?..]
        }
        Some(())
    }
    fn serve(&self, state: &Weak<Mutex<Turns>>, answer: Answer) {
        while state.strong_count() > 0 {
            // SAFETY: the pipe lives as long as `self`. A client can arrive before this call,
            // which yields ERROR_PIPE_CONNECTED.
            let came = self.timed(Instant::now() + LOOK, |pipe, o| unsafe {
                ConnectNamedPipe(pipe, o.cast())
            });
            match came {
                Ok(_) => {
                    answer(self, state);
                }
                // Nobody has asked for a while.
                Err(995) => continue,
                // Somebody came and went.
                Err(_) => thread::sleep(Duration::from_millis(10)),
            }
            // SAFETY: the pipe is still owned here.
            unsafe {
                DisconnectNamedPipe(self.pipe.as_raw_handle());
            }
        }
    }
    fn snapshot(&self, state: &Weak<Mutex<Turns>>) -> Option<()> {
        let data = hold(&*state.upgrade()?).now.encode();
        self.tell(&data)
    }
    fn steps(&self, state: &Weak<Mutex<Turns>>) -> Option<()> {
        let until = Instant::now() + PATIENCE;
        let mut question = Vec::new();
        while !question.ends_with(b"\n") {
            let mut part = [0; QUESTION];
            let room = QUESTION - question.len();
            if room == 0 {
                return None;
            }
            let n = self.receive(&mut part[..room], until)?;
            question.extend_from_slice(&part[..n])
        }
        let answer = hold(&*state.upgrade()?).answer(&question)?;
        self.tell(&answer)
    }
    /// An answer with its length before it.
    fn tell(&self, answer: &str) -> Option<()> {
        if answer.len() > ANSWER {
            return None;
        }
        let until = Instant::now() + PATIENCE;
        self.send(&(answer.len() as u32).to_le_bytes(), until)?;
        self.send(answer.as_bytes(), until)?;
        // What is not read yet is lost when the pipe is let go. The reader closes it then.
        self.receive(&mut [0], until);
        Some(())
    }
}

/// Whether the pipe is held by a program of this account.
fn trusted(pipe: &fs::File) -> Option<()> {
    // SAFETY: all input handles are valid for the call, and OpenProcess
    // returns a newly owned handle or null.
    unsafe {
        let mut pid = 0;
        if GetNamedPipeServerProcessId(pipe.as_raw_handle(), &mut pid) == 0 {
            return None;
        }
        let p = OpenProcess(0x1000, 0, pid);
        if p.is_null() {
            return None;
        }
        let p = OwnedHandle::from_raw_handle(p);
        (sid(p.as_raw_handle())? == sid(GetCurrentProcess())?).then_some(())
    }
}
/// An answer with its length before it.
fn receive(pipe: &mut fs::File, until: Instant) -> Option<Vec<u8>> {
    let mut read = |mut bytes: &mut [u8]| -> Option<()> {
        while !bytes.is_empty() {
            let mut n = 0;
            // SAFETY: PeekNamedPipe writes only the byte count, without
            // consuming data. No other reader shares this instance.
            if Instant::now() > until
                || unsafe {
                    PeekNamedPipe(
                        pipe.as_raw_handle(),
                        null_mut(),
                        0,
                        null_mut(),
                        &mut n,
                        null_mut(),
                    )
                } == 0
            {
                return None;
            }
            if n == 0 {
                thread::sleep(Duration::from_millis(2));
                continue;
            }
            let (part, rest) = bytes.split_at_mut(bytes.len().min(n as usize));
            pipe.read_exact(part).ok()?;
            bytes = rest
        }
        Some(())
    };
    let mut size = [0; 4];
    read(&mut size)?;
    let len = u32::from_le_bytes(size) as usize;
    if len > ANSWER {
        return None;
    }
    let mut data = vec![0; len];
    read(&mut data)?;
    Some(data)
}
pub fn read(_: &Path, tag: &str) -> Option<Vec<u8>> {
    let until = Instant::now() + Duration::from_millis(600);
    let mut pipe = reach(&name(tag), false, until).ok()?;
    trusted(&pipe)?;
    receive(&mut pipe, until)
}
/// A question for the steps, one line.
pub fn ask(_: &Path, tag: &str, question: &str) -> Word {
    let until = Instant::now() + WAIT;
    let mut pipe = match reach(&second(tag), true, until) {
        Ok(pipe) => pipe,
        Err(e) if e.kind() == ErrorKind::NotFound => return Word::None,
        Err(_) => return Word::Silent,
    };
    let mut answer = || {
        trusted(&pipe)?;
        // It fits into the buffer of the pipe, so this waits for nobody.
        pipe.write_all(question.as_bytes()).ok()?;
        receive(&mut pipe, until)
    };
    answer().map_or(Word::Silent, Word::Said)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    /// Comes for the snapshot and does not read it.
    pub fn look(_: &Path, tag: &str) -> fs::File {
        reach(&name(tag), false, Instant::now() + WAIT).unwrap()
    }
    /// Somebody can be there and gone before the terminal looks for the first time.
    #[test]
    fn who_is_gone_before_the_terminal_looks_does_not_end_it() {
        let tag = crate::remote::random_code().unwrap();
        let state = Arc::default();
        let pipe = End::open(&name(&tag)).unwrap();
        drop(open(&name(&tag), false).unwrap());
        let weak = Arc::downgrade(&state);
        thread::spawn(move || pipe.serve(&weak, End::snapshot));
        thread::sleep(Duration::from_millis(100));
        assert!(read(Path::new(""), &tag).is_some());
    }
    /// Says nothing. The pipe has one place, so the next one waits for it.
    pub fn mute(_: &Path, tag: &str) -> Option<fs::File> {
        open(&second(tag), true).ok()
    }
    /// Asks and does not read the answer.
    pub fn stuck(dir: &Path, tag: &str) -> Option<fs::File> {
        let mut pipe = mute(dir, tag)?;
        let ask = "{\"steps\":\"full\",\"turn\":0,\"offset\":0,\"seen\":0}\n";
        pipe.write_all(ask.as_bytes()).unwrap();
        Some(pipe)
    }
}
