//! The pseudo console of Windows (ConPTY), and a job that knows every program that was
//! started in it.
use super::{One, Program, doomed, line, windowed, works};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString, c_void},
    fs::File,
    io::{self, Read, Write},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    sync::{Mutex, MutexGuard},
    thread,
    time::Duration,
};
use windows::Win32::{
    Foundation::{BOOL, HANDLE, WAIT_OBJECT_0},
    System::{
        Console::{COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole},
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        JobObjects::{
            CreateJobObjectW, IsProcessInJob, JobObjectBasicProcessIdList,
            QueryInformationJobObject,
        },
        Pipes::CreatePipe,
        Threading::{
            CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
            EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, GetProcessId, INFINITE,
            InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess,
            PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
            PROCESS_INFORMATION, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            PROCESS_TERMINATE, QueryFullProcessImageNameW, STARTF_USESTDHANDLES, STARTUPINFOEXW,
            TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
        },
    },
};
use windows_core::{PCWSTR, PWSTR};

/// So long the programs may take to end when their console closes.
const GRACE: u32 = 1500;
/// What a program has written last is still on its way through the console.
const LAST: Duration = Duration::from_millis(60);
/// Most programs of one terminal that are looked at.
const MANY: usize = 1024;

pub struct Session {
    /// None when it was closed.
    console: Mutex<Option<HPCON>>,
    input: File,
    output: File,
    process: OwnedHandle,
    job: OwnedHandle,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|broken| broken.into_inner())
}
fn raw(own: &impl AsRawHandle) -> HANDLE {
    HANDLE(own.as_raw_handle())
}
/// SAFETY: the handle is open and belongs to nobody else.
unsafe fn owned(handle: HANDLE) -> OwnedHandle {
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}
fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}
fn size(columns: u16, rows: u16) -> COORD {
    let most = |n: u16| i16::try_from(n.max(1)).unwrap_or(i16::MAX);
    COORD {
        X: most(columns),
        Y: most(rows),
    }
}
/// The end to read from and the one to write to.
fn pipe() -> Result<(OwnedHandle, OwnedHandle), windows_core::Error> {
    let (mut from, mut to) = (HANDLE::default(), HANDLE::default());
    // SAFETY: both places live during the call, and the handles are new and ours.
    unsafe {
        CreatePipe(&mut from, &mut to, None, 0)?;
        Ok((owned(from), owned(to)))
    }
}
/// What `CreateProcessW` takes beside the usual: the console and the job of the program.
struct Attributes(Vec<usize>);
impl Attributes {
    fn new(count: u32) -> Result<Self, windows_core::Error> {
        let mut bytes = 0;
        // The first call only says how much room the list needs, and always fails.
        // SAFETY: without a list only the number is written.
        let _ = unsafe { InitializeProcThreadAttributeList(Self::none(), count, 0, &mut bytes) };
        let mut own = Self(vec![0; bytes.div_ceil(size_of::<usize>()).max(1)]);
        // SAFETY: the list has as much room as was asked for.
        unsafe { InitializeProcThreadAttributeList(own.list(), count, 0, &mut bytes)? };
        Ok(own)
    }
    fn none() -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(std::ptr::null_mut())
    }
    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_mut_ptr().cast())
    }
    /// SAFETY: `value` fits the kind and lives as long as the list is used.
    unsafe fn put(
        &mut self,
        kind: u32,
        value: *const c_void,
        bytes: usize,
    ) -> Result<(), windows_core::Error> {
        let list = self.list();
        unsafe { UpdateProcThreadAttribute(list, 0, kind as usize, Some(value), bytes, None, None) }
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: only made by `new`, which leaves a list that is ready.
        unsafe { DeleteProcThreadAttributeList(self.list()) }
    }
}
/// The variables one after the other, with an empty one at the end.
fn block(vars: &BTreeMap<OsString, OsString>) -> Vec<u16> {
    let mut out = Vec::new();
    for (name, value) in vars {
        out.extend(name.encode_wide());
        out.push(u16::from(b'='));
        out.extend(value.encode_wide());
        out.push(0)
    }
    out.push(0);
    out
}
fn spawn(
    p: &Program,
    vars: &BTreeMap<OsString, OsString>,
    console: HPCON,
    job: &OwnedHandle,
) -> Result<OwnedHandle, windows_core::Error> {
    let bin = wide(p.bin.as_os_str());
    let words = std::iter::once(p.bin.as_os_str()).chain(p.args.iter().map(OsString::as_os_str));
    let words = words.map(|word| word.to_string_lossy().into_owned());
    let mut command = wide(OsStr::new(&line(words)));
    let (dir, vars) = (wide(p.dir.as_os_str()), block(vars));
    let jobs = [raw(job)];
    let mut more = Attributes::new(2)?;
    // SAFETY: the console is given itself and not its place, as Windows wants it. The list of
    // jobs lives until the end of this function.
    unsafe {
        let console = console.0 as *const c_void;
        let kind = PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE;
        more.put(kind, console, size_of::<HPCON>())?;
        let kind = PROC_THREAD_ATTRIBUTE_JOB_LIST;
        more.put(kind, jobs.as_ptr().cast(), size_of_val(&jobs))?;
    }
    let mut start = STARTUPINFOEXW::default();
    start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    // Empty places, so that it gets none of the inputs and outputs of this window.
    start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    start.lpAttributeList = more.list();
    let mut made = PROCESS_INFORMATION::default();
    // SAFETY: every text ends with a zero, and all of them live during the call.
    unsafe {
        CreateProcessW(
            PCWSTR(bin.as_ptr()),
            PWSTR(command.as_mut_ptr()),
            None,
            None,
            false,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            Some(vars.as_ptr().cast()),
            PCWSTR(dir.as_ptr()),
            &start.StartupInfo,
            &mut made,
        )?;
        drop(owned(made.hThread));
        Ok(owned(made.hProcess))
    }
}
/// The beginning of the file that a program was started from.
fn head(process: HANDLE) -> Option<Vec<u8>> {
    let mut path = [0u16; 1024];
    let mut long = path.len() as u32;
    // SAFETY: the buffer holds as many units as is said.
    unsafe {
        let to = PWSTR(path.as_mut_ptr());
        QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, to, &mut long).ok()?
    };
    let path = OsString::from_wide(path.get(..long as usize)?);
    let mut head = Vec::new();
    let file = File::open(path).ok()?;
    file.take(4096).read_to_end(&mut head).ok()?;
    Some(head)
}
/// Every program of this computer: the one that started it, and the name of its file.
fn programs() -> BTreeMap<u32, (u32, String)> {
    let mut all = BTreeMap::new();
    // SAFETY: a list of numbers, which is ours.
    let Ok(list) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return all;
    };
    let list = unsafe { owned(list) };
    let mut one = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: the entry says how large it is.
    let mut next = unsafe { Process32FirstW(raw(&list), &mut one) };
    while next.is_ok() {
        let name = one.szExeFile.split(|unit| *unit == 0).next();
        let name = String::from_utf16_lossy(name.unwrap_or_default());
        let name = name.to_ascii_lowercase();
        all.insert(one.th32ProcessID, (one.th32ParentProcessID, name));
        next = unsafe { Process32NextW(raw(&list), &mut one) }
    }
    all
}

impl Session {
    pub fn start(
        p: &Program,
        vars: &BTreeMap<OsString, OsString>,
        columns: u16,
        rows: u16,
    ) -> Result<Self, String> {
        let told = |e: windows_core::Error| e.message();
        let (theirs, input) = pipe().map_err(told)?;
        let (output, others) = pipe().map_err(told)?;
        // SAFETY: both ends are open. The console keeps copies of them.
        let console =
            unsafe { CreatePseudoConsole(size(columns, rows), raw(&theirs), raw(&others), 0) };
        let console = console.map_err(told)?;
        drop((theirs, others));
        // SAFETY: a new job without a name.
        let job = unsafe { CreateJobObjectW(None, PCWSTR::null()).map(|job| owned(job)) };
        let made = job.and_then(|job| Ok((spawn(p, vars, console, &job)?, job)));
        match made {
            Ok((process, job)) => Ok(Self {
                console: Mutex::new(Some(console)),
                input: input.into(),
                output: output.into(),
                process,
                job,
            }),
            Err(e) => {
                // Nobody reads any more, so it does not wait for a reader.
                drop(output);
                // SAFETY: it was just made and is given away here.
                unsafe { ClosePseudoConsole(console) };
                Err(told(e))
            }
        }
    }
    pub fn output(&self) -> io::Result<File> {
        self.output.try_clone()
    }
    pub fn write(&self, bytes: &[u8]) -> io::Result<()> {
        (&self.input).write_all(bytes)
    }
    pub fn resize(&self, columns: u16, rows: u16) -> Result<(), String> {
        let console = lock(&self.console);
        let Some(console) = *console else {
            return Ok(());
        };
        // SAFETY: it stays open as long as the lock is held.
        unsafe { ResizePseudoConsole(console, size(columns, rows)) }.map_err(|e| e.message())
    }
    /// The numbers of the programs in the job.
    fn members(&self) -> Vec<u32> {
        // Two numbers of four bytes stand before the list.
        let mut list = vec![0usize; 8 / size_of::<usize>() + MANY];
        let bytes = size_of_val(&list[..]) as u32;
        let to = list.as_mut_ptr().cast();
        let kind = JobObjectBasicProcessIdList;
        // When there are more it fills the list and fails, which is good enough.
        // SAFETY: the buffer has as many bytes as is said.
        let _ = unsafe { QueryInformationJobObject(raw(&self.job), kind, to, bytes, None) };
        // SAFETY: the buffer is larger than both numbers.
        let count = unsafe { *list.as_ptr().cast::<u32>().add(1) } as usize;
        let found = list.iter().skip(8 / size_of::<usize>()).take(count);
        found.filter_map(|pid| u32::try_from(*pid).ok()).collect()
    }
    /// The programs of this terminal.
    fn all(&self) -> Vec<One> {
        let known = programs();
        let one = |pid: u32| {
            let how = PROCESS_QUERY_LIMITED_INFORMATION;
            // SAFETY: the handle is closed again right away.
            let process = unsafe { OpenProcess(how, false, pid).map(|p| owned(p)) }.ok()?;
            // Nobody knows, so it is left alone.
            let window = head(raw(&process)).and_then(|head| windowed(&head));
            let (parent, name) = known.get(&pid).cloned().unwrap_or_default();
            Some(One {
                pid,
                parent,
                windowed: window.unwrap_or(true),
                name,
            })
        };
        self.members().into_iter().filter_map(one).collect()
    }
    /// The number of the shell.
    fn first(&self) -> u32 {
        // SAFETY: the handle stays open as long as `self` lives.
        unsafe { GetProcessId(raw(&self.process)) }
    }
    /// Ends what ends with the terminal.
    fn sweep(&self) {
        let all = self.all();
        for pid in doomed(&all, self.first()).into_iter().map(|one| one.pid) {
            let how = PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION;
            let mut ours = BOOL(0);
            // SAFETY: the number may be that of another program by now, so the job is asked.
            unsafe {
                let Ok(process) = OpenProcess(how, false, pid).map(|p| owned(p)) else {
                    continue;
                };
                let asked = IsProcessInJob(raw(&process), raw(&self.job), &mut ours);
                if asked.is_ok() && ours.as_bool() {
                    // One that is gone already needs nothing.
                    let _ = TerminateProcess(raw(&process), 1);
                }
            }
        }
    }
    /// More than the shell runs in it.
    pub fn busy(&self) -> bool {
        self.members().len() > 1 && works(&self.all(), self.first())
    }
    /// Closes the console, which ends whatever is still tied to it. Older Windows waits here
    /// until everything was read and every program is gone.
    fn shut(&self) {
        let console = lock(&self.console).take();
        if let Some(console) = console {
            // SAFETY: taken out, so nobody closes or uses it a second time.
            unsafe { ClosePseudoConsole(console) }
        }
    }
    /// Waits for the end of the program and gives its code. Only one may wait.
    pub fn wait_checked(&self) -> io::Result<i32> {
        let mut code = 0;
        // SAFETY: the handle stays open as long as `self` lives.
        let result = unsafe {
            if WaitForSingleObject(raw(&self.process), INFINITE) == WAIT_OBJECT_0 {
                GetExitCodeProcess(raw(&self.process), &mut code)
                    .map(|()| code.cast_signed())
                    .map_err(io::Error::other)
            } else {
                Err(io::Error::last_os_error())
            }
        };
        thread::sleep(LAST);
        // Before the console closes: it might wait for one of them.
        self.sweep();
        self.shut();
        result
    }
    /// Ends it: first as a console does that is closed, and by force when that is not
    /// enough. Somebody has to wait for it and to read meanwhile.
    pub fn end(&self) {
        thread::scope(|all| {
            all.spawn(|| self.shut());
            // SAFETY: the handle stays open as long as `self` lives.
            unsafe {
                if WaitForSingleObject(raw(&self.process), GRACE) != WAIT_OBJECT_0 {
                    let _ = TerminateProcess(raw(&self.process), 1);
                }
            }
            self.sweep()
        })
    }
}
