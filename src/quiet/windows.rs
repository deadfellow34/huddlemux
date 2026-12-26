//! Programs in a window station of their own. Windows never shows what runs in one: a
//! console opened there stays unseen and is not handed over to Windows Terminal either,
//! which a second desktop beside that of the user does not prevent. Every process below
//! inherits the place. Chromium keeps its sandboxed processes in the same way.
use super::line;
#[cfg(test)]
mod tests;
use std::{
    ffi::{OsStr, c_void},
    fs::{File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
        process::ExitStatusExt,
    },
    process::{Command, ExitStatus},
    ptr::{null, null_mut},
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

#[repr(C)]
struct Startup {
    size: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    place: [u32; 7],
    flags: u32,
    show: u16,
    more: u16,
    bytes: *mut u8,
    input: RawHandle,
    output: RawHandle,
    errors: RawHandle,
    attributes: *mut c_void,
}
#[repr(C)]
struct Started {
    process: RawHandle,
    thread: RawHandle,
    ids: [u32; 2],
}
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Startup>() == 112 && size_of::<Started>() == 24);
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreatePipe(
        read: *mut RawHandle,
        write: *mut RawHandle,
        security: *const c_void,
        size: u32,
    ) -> i32;
    fn SetHandleInformation(handle: RawHandle, mask: u32, flags: u32) -> i32;
    fn InitializeProcThreadAttributeList(
        list: *mut c_void,
        count: u32,
        flags: u32,
        size: *mut usize,
    ) -> i32;
    fn UpdateProcThreadAttribute(
        list: *mut c_void,
        flags: u32,
        attribute: usize,
        value: *const c_void,
        size: usize,
        previous: *mut c_void,
        returned: *mut usize,
    ) -> i32;
    fn DeleteProcThreadAttributeList(list: *mut c_void);
    fn CreateProcessW(
        program: *const u16,
        line: *mut u16,
        process: *const c_void,
        thread: *const c_void,
        inherit: i32,
        flags: u32,
        environment: *const c_void,
        dir: *const u16,
        startup: *const Startup,
        started: *mut Started,
    ) -> i32;
    fn WaitForSingleObject(handle: RawHandle, ms: u32) -> u32;
    fn GetExitCodeProcess(process: RawHandle, code: *mut u32) -> i32;
    fn TerminateProcess(process: RawHandle, code: u32) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetProcessWindowStation() -> RawHandle;
    fn SetProcessWindowStation(station: RawHandle) -> i32;
    fn CreateWindowStationW(
        name: *const u16,
        flags: u32,
        access: u32,
        security: *const c_void,
    ) -> RawHandle;
    fn CloseWindowStation(station: RawHandle) -> i32;
    fn CreateDesktopW(
        name: *const u16,
        device: *const u16,
        mode: *const c_void,
        flags: u32,
        access: u32,
        security: *const c_void,
    ) -> RawHandle;
    fn GetUserObjectInformationW(
        object: RawHandle,
        what: i32,
        info: *mut c_void,
        size: u32,
        needed: *mut u32,
    ) -> i32;
}

/// The name of the place, "station\desktop". It lasts as long as Ortak runs.
static PLACE: OnceLock<Option<Vec<u16>>> = OnceLock::new();
/// A program could not start its libraries there. From then on the usual way is taken.
static REFUSED: AtomicBool = AtomicBool::new(false);
const DLL_INIT_FAILED: u32 = 0xC000_0142;

pub(super) fn prepare() {
    PLACE.get_or_init(open);
}
fn open() -> Option<Vec<u16>> {
    const READ_AND_CREATE_DESKTOP: u32 = 0x8000_0000 | 0x0008;
    const READ_AND_CREATE_WINDOW: u32 = 0x0002_0000 | 0x0001 | 0x0002;
    let name = wide(format!("huddlemux-{}", std::process::id()).as_ref()).ok()?;
    // SAFETY: Without a name Windows makes one from the sign-in of the user, which needs no
    // special rights. `name` ends with a zero. The handles stay open on purpose, unless
    // there is no desktop. A desktop is made in the station of the process, so that one is
    // changed for this single call and set back to the valid handle it had.
    unsafe {
        let own = GetProcessWindowStation();
        let station = CreateWindowStationW(null(), 0, READ_AND_CREATE_DESKTOP, null());
        if own.is_null() || station.is_null() {
            return None;
        }
        let mut desktop = null_mut();
        if SetProcessWindowStation(station) != 0 {
            let access = READ_AND_CREATE_WINDOW;
            desktop = CreateDesktopW(name.as_ptr(), null(), null(), 0, access, null());
            SetProcessWindowStation(own);
        }
        let place = called(station).filter(|_| !desktop.is_null());
        if place.is_none() {
            CloseWindowStation(station);
        }
        let mut place = place?;
        place.push(b'\\'.into());
        place.extend(name);
        Some(place)
    }
}
fn called(station: RawHandle) -> Option<Vec<u16>> {
    const NAME: i32 = 2;
    let mut name = [0u16; 256];
    let size = size_of_val(&name) as u32;
    let mut needed = 0;
    // SAFETY: the size of the buffer is given in bytes.
    let told = unsafe {
        GetUserObjectInformationW(station, NAME, name.as_mut_ptr().cast(), size, &mut needed)
    };
    let end = name.iter().position(|c| *c == 0)?;
    (told != 0 && end > 0).then(|| name[..end].to_vec())
}
fn wide(s: &OsStr) -> io::Result<Vec<u16>> {
    let mut all: Vec<u16> = s.encode_wide().collect();
    if all.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    all.push(0);
    Ok(all)
}
fn done(result: i32) -> io::Result<()> {
    if result == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(crate) struct Child {
    process: OwnedHandle,
    pub input: Option<File>,
    pub output: Option<File>,
    pub errors: Option<File>,
}
/// `None` if there is no such place.
pub(super) fn spawn(cmd: &Command, input: bool, errors: bool) -> Option<io::Result<Child>> {
    if REFUSED.load(Relaxed) {
        return None;
    }
    let place = PLACE.get_or_init(open).as_ref()?;
    Some(start(cmd, place, input, errors))
}
fn start(cmd: &Command, place: &[u16], input: bool, errors: bool) -> io::Result<Child> {
    let program = cmd.get_program();
    // Anything else would have to be looked for, and a script needs other quotation marks.
    let path = std::path::Path::new(program);
    let exe = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if !path.is_absolute() || !exe {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let program = wide(program)?;
    let args: Vec<_> = cmd
        .get_args()
        .map(|arg| wide(arg).map(|mut arg| (arg.pop(), arg).1))
        .collect::<io::Result<_>>()?;
    let mut line = line::command(&program[..program.len() - 1], &args);
    let units = |s: &OsStr| s.encode_wide().collect::<Vec<_>>();
    let environment = line::environment(
        std::env::vars_os().map(|(name, value)| (units(&name), units(&value))),
        cmd.get_envs()
            .map(|(name, value)| (units(name), value.map(units))),
    );
    let dir = cmd
        .get_current_dir()
        .map(|dir| wide(dir.as_os_str()))
        .transpose()?;
    let (stdin, ours_in) = if input {
        let (read, write) = pipe()?;
        (read, Some(write))
    } else {
        (File::open("NUL")?, None)
    };
    let (ours_out, stdout) = pipe()?;
    let (ours_err, stderr) = if errors {
        let (read, write) = pipe()?;
        (Some(read), write)
    } else {
        (None, OpenOptions::new().write(true).open("NUL")?)
    };
    let wires = [&stdin, &stdout, &stderr].map(|file| file.as_raw_handle());
    let process = create(
        &program,
        &mut line,
        &environment,
        dir.as_deref(),
        place,
        wires,
    )?;
    Ok(Child {
        process,
        input: ours_in,
        output: Some(ours_out),
        errors: ours_err,
    })
}
/// The end to read from and the one to write to. No process inherits them by itself.
fn pipe() -> io::Result<(File, File)> {
    let (mut read, mut write) = (null_mut(), null_mut());
    // SAFETY: on success both are new handles, and each gets one owner.
    unsafe {
        done(CreatePipe(&mut read, &mut write, null(), 0))?;
        Ok((File::from_raw_handle(read), File::from_raw_handle(write)))
    }
}
/// The only handles that the new process gets.
struct Inherited {
    list: Vec<usize>,
    _wires: Box<[RawHandle; 3]>,
}
impl Inherited {
    fn new(wires: [RawHandle; 3]) -> io::Result<Self> {
        const INHERIT: u32 = 1;
        const HANDLE_LIST: usize = 0x0002_0002;
        for wire in wires {
            // SAFETY: the caller holds these open handles.
            done(unsafe { SetHandleInformation(wire, INHERIT, INHERIT) })?
        }
        let wires = Box::new(wires);
        let mut size = 0;
        // SAFETY: the first call only tells the size. The list has that many bytes at least
        // and is aligned, and the handles it points to live in the box as long as it does.
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
            let mut list = vec![0usize; size.div_ceil(size_of::<usize>())];
            let raw = list.as_mut_ptr().cast();
            done(InitializeProcThreadAttributeList(raw, 1, 0, &mut size))?;
            let mut all = Self {
                list,
                _wires: wires,
            };
            done(UpdateProcThreadAttribute(
                all.raw(),
                0,
                HANDLE_LIST,
                all._wires.as_ptr().cast(),
                size_of::<[RawHandle; 3]>(),
                null_mut(),
                null_mut(),
            ))?;
            Ok(all)
        }
    }
    fn raw(&mut self) -> *mut c_void {
        self.list.as_mut_ptr().cast()
    }
}
impl Drop for Inherited {
    fn drop(&mut self) {
        // SAFETY: the list was set up in `new`.
        unsafe { DeleteProcThreadAttributeList(self.raw()) }
    }
}
fn create(
    program: &[u16],
    line: &mut [u16],
    environment: &[u16],
    dir: Option<&[u16]>,
    place: &[u16],
    wires: [RawHandle; 3],
) -> io::Result<OwnedHandle> {
    const USE_WIRES: u32 = 0x100;
    const UNICODE_ENVIRONMENT: u32 = 0x400;
    const ATTRIBUTES: u32 = 0x0008_0000;
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut inherited = Inherited::new(wires)?;
    let mut place = place.to_vec();
    let [input, output, errors] = wires;
    let startup = Startup {
        size: size_of::<Startup>() as u32,
        reserved: null_mut(),
        desktop: place.as_mut_ptr(),
        title: null_mut(),
        place: [0; 7],
        flags: USE_WIRES,
        show: 0,
        more: 0,
        bytes: null_mut(),
        input,
        output,
        errors,
        attributes: inherited.raw(),
    };
    let mut started = Started {
        process: null_mut(),
        thread: null_mut(),
        ids: [0; 2],
    };
    // SAFETY: all strings end with a zero, the environment with two, and everything that
    // `startup` points to lives until the call is over. Both handles are new and get one
    // owner each.
    unsafe {
        done(CreateProcessW(
            program.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            NO_WINDOW | UNICODE_ENVIRONMENT | ATTRIBUTES,
            environment.as_ptr().cast(),
            dir.map_or(null(), <[u16]>::as_ptr),
            &startup,
            &mut started,
        ))?;
        drop(OwnedHandle::from_raw_handle(started.thread));
        Ok(OwnedHandle::from_raw_handle(started.process))
    }
}
impl Child {
    /// `None` if it still runs after `ms`.
    pub fn wait(&mut self, ms: u32) -> io::Result<Option<ExitStatus>> {
        let process = self.process.as_raw_handle();
        // SAFETY: the handle of the process is ours and open.
        match unsafe { WaitForSingleObject(process, ms) } {
            0 => {}
            258 => return Ok(None),
            _ => return Err(io::Error::last_os_error()),
        }
        let mut code = 0;
        // SAFETY: the same, and `code` can be written.
        done(unsafe { GetExitCodeProcess(process, &mut code) })?;
        if code == DLL_INIT_FAILED {
            REFUSED.store(true, Relaxed)
        }
        Ok(Some(ExitStatus::from_raw(code)))
    }
    pub fn kill(&mut self) -> io::Result<()> {
        // SAFETY: the handle of the process is ours and open.
        let killed = done(unsafe { TerminateProcess(self.process.as_raw_handle(), 1) });
        match self.wait(0) {
            Ok(Some(_)) => Ok(()),
            _ => killed,
        }
    }
}
impl AsRawHandle for Child {
    fn as_raw_handle(&self) -> RawHandle {
        self.process.as_raw_handle()
    }
}
