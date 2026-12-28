//! Graceful shutdown is scoped to the selected installation. Never kill by image
//! name or walk a process tree: a CLI may be serving an active SSH session.
use super::{
    LogLevel, Reporter,
    closing::{Asked, Window},
    selection::matches_image,
};
use std::{
    ffi::OsString,
    fs, io,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, WAIT_TIMEOUT, WPARAM},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
            },
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongPtrW, GetWindowThreadProcessId,
            IsWindowVisible, PostMessageW, RegisterWindowMessageW, SMTO_ABORTIFHUNG,
            SendMessageTimeoutW, WM_CLOSE, WS_EX_TOOLWINDOW,
        },
    },
    core::{BOOL, Owned, PWSTR, w},
};

/// Long enough to read a question of the program and to answer it.
const PATIENCE: Duration = Duration::from_secs(60);

struct Running {
    path: PathBuf,
    pid: u32,
    handle: Owned<HANDLE>,
}

fn identify(pid: u32) -> Option<Running> {
    let mut path = vec![0u16; 32768];
    let mut length = path.len() as u32;
    // SAFETY: OpenProcess returns a fresh owned handle. The live buffer has
    // length writable UTF-16 code units and the API returns its used length.
    unsafe {
        let handle = Owned::new(
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )
            .ok()?,
        );
        QueryFullProcessImageNameW(
            *handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut length,
        )
        .ok()?;
        let path = OsString::from_wide(&path[..length as usize]).into();
        Some(Running { path, pid, handle })
    }
}

fn running(targets: &[PathBuf]) -> io::Result<Vec<Running>> {
    let mut matches = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: The snapshot is owned once, and entry remains valid and properly
    // sized throughout the enumeration. A basename only qualifies for a path check.
    unsafe {
        let snapshot = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        Process32FirstW(*snapshot, &mut entry)?;
        loop {
            let pid = entry.th32ProcessID;
            let end = entry
                .szExeFile
                .iter()
                .position(|u| *u == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = OsString::from_wide(&entry.szExeFile[..end]);
            if pid != std::process::id()
                && targets.iter().any(|target| {
                    target
                        .file_name()
                        .is_some_and(|file| file.eq_ignore_ascii_case(&name))
                })
                && let Some(process) = identify(pid)
                && matches_image(targets, &process.path)
            {
                matches.push(process);
            }
            if Process32NextW(*snapshot, &mut entry).is_err() {
                break;
            }
        }
    }
    Ok(matches)
}

pub(super) fn images(targets: &[PathBuf]) -> Vec<PathBuf> {
    let mut images: Vec<_> = running(targets)
        .unwrap_or_default()
        .into_iter()
        .map(|process| process.path)
        .collect();
    images.sort();
    images.dedup();
    images
}

/// The window that hears for the program, and what it answers when it knows the question. The
/// same names stand in `desktop/src/shell/windows.rs`.
const SHELL: &str = "HuddlemuxShell";
const HEARD: usize = 0x4855;

struct Found {
    pid: u32,
    windows: Vec<Window>,
}

unsafe extern "system" fn collect(window: HWND, found: LPARAM) -> BOOL {
    // SAFETY: `windows_of` waits for the enumeration, so its value is alive and not used
    // elsewhere. The buffer is written up to its length.
    unsafe {
        let found = &mut *(found.0 as *mut Found);
        let mut owner = 0;
        GetWindowThreadProcessId(window, Some(&mut owner));
        if owner == found.pid {
            let mut name = [0u16; 256];
            let length = GetClassNameW(window, &mut name).max(0) as usize;
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            found.windows.push(Window {
                id: window.0 as isize,
                class: String::from_utf16_lossy(&name[..length]),
                tool: style & WS_EX_TOOLWINDOW.0 != 0,
                visible: IsWindowVisible(window).as_bool(),
            })
        }
    }
    BOOL(1)
}
fn windows_of(pid: u32) -> io::Result<Vec<Window>> {
    let mut found = Found {
        pid,
        windows: Vec::new(),
    };
    // SAFETY: see `collect`. EnumWindows returns when all windows were told.
    unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize))? };
    Ok(found.windows)
}
/// Asks the program itself to end. It saves, and asks its user when something still runs.
/// False: this version does not know the question.
fn heard(windows: &[Window]) -> bool {
    windows.iter().filter(|w| w.class == SHELL).any(|w| {
        let mut answer = 0;
        // SAFETY: only numbers go over, and the answer has a place for as long as it waits.
        unsafe {
            let question = RegisterWindowMessageW(w!("HuddlemuxQuit"));
            SendMessageTimeoutW(
                HWND(w.id as *mut _),
                question,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                2000,
                Some(&mut answer),
            );
        }
        answer == HEARD
    })
}
fn cross(id: isize) {
    // SAFETY: a window that is gone is an error, which changes nothing.
    let _ = unsafe { PostMessageW(Some(HWND(id as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

fn unlocked(target: &Path) -> bool {
    match fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(target)
    {
        Ok(_) => true,
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

pub(super) fn close(targets: &[PathBuf], rep: &Reporter) -> io::Result<()> {
    let processes = running(targets)?;
    for process in &processes {
        rep.log(
            LogLevel::Info,
            format!(
                "Kapanması bekleniyor · {} (PID {})",
                process.path.display(),
                process.pid
            ),
        );
    }
    let mut asked = Vec::new();
    for process in &processes {
        // `running` holds the handle, so the number still belongs to this program.
        let knows = heard(&windows_of(process.pid)?);
        asked.push((process.pid, (!knows).then(Asked::default)))
    }
    let started = Instant::now();
    let mut looked: Option<Instant> = None;
    let mut told = false;
    loop {
        // SAFETY: Each owned handle is open and has PROCESS_SYNCHRONIZE access.
        let busy = processes
            .iter()
            .any(|process| unsafe { WaitForSingleObject(*process.handle, 0) == WAIT_TIMEOUT });
        if !busy && targets.iter().all(|path| unlocked(path)) {
            rep.log(
                LogLevel::Ok,
                format!(
                    "Seçili dosyalar hazır ({} ms).",
                    started.elapsed().as_millis()
                ),
            );
            return Ok(());
        }
        // A window needs a moment to go away before it is looked at again.
        if looked.is_none_or(|at| at.elapsed() >= Duration::from_secs(3)) {
            looked = Some(Instant::now());
            for (pid, asked) in &mut asked {
                let windows = windows_of(*pid)?;
                let Some(asked) = asked else {
                    continue;
                };
                asked.due(&windows).into_iter().for_each(cross);
                if !told && started.elapsed() >= Duration::from_secs(3) && asked.waits(&windows) {
                    told = true;
                    rep.log(
                        LogLevel::Info,
                        "Huddlemux bir soru soruyor olabilir. Penceresine bak.",
                    )
                }
            }
        }
        if started.elapsed() >= PATIENCE {
            rep.log(
                LogLevel::Warn,
                "Açık görevler korunuyor. Kilitli dosyalar değiştirilmedi.",
            );
            return Err(io::Error::from_raw_os_error(32));
        }
        thread::sleep(Duration::from_millis(150));
    }
}
