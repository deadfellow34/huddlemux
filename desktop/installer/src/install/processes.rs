//! Graceful shutdown is scoped to the selected installation. Never kill by image
//! name or walk a process tree: a CLI may be serving an active SSH session.
use super::{LogLevel, Reporter, selection::matches_image};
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
        UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, PostMessageW, WM_CLOSE},
    },
    core::{BOOL, Owned, PWSTR},
};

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

unsafe extern "system" fn request_close(window: HWND, expected: LPARAM) -> BOOL {
    let mut owner = 0;
    // SAFETY: EnumWindows supplied the HWND. No pointers cross the process boundary.
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut owner));
        if owner != 0 && owner == expected.0 as u32 {
            let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    BOOL(1)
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
        // SAFETY: Keep the verified handle alive through enumeration. The callback
        // receives only the PID of an executable at the selected absolute path.
        unsafe {
            EnumWindows(Some(request_close), LPARAM(process.pid as isize))?;
        }
    }
    let started = Instant::now();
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
        if started.elapsed() >= Duration::from_secs(15) {
            rep.log(
                LogLevel::Warn,
                "Açık görevler korunuyor. Kilitli dosyalar değiştirilmedi.",
            );
            return Err(io::Error::from_raw_os_error(32));
        }
        thread::sleep(Duration::from_millis(150));
    }
}
