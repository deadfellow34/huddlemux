//! Rust's musl metadata can omit creation time even on a filesystem that
//! records it. Never infer it from mtime: a copy can keep the original time.
use std::{
    ffi::{CString, c_char, c_int, c_uint},
    fs::Metadata,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const AT_FDCWD: c_int = -100;
const AT_SYMLINK_NOFOLLOW: c_int = 0x100;
const STATX_INO: c_uint = 0x100;
const STATX_BTIME: c_uint = 0x800;

/// Linux UAPI struct statx (linux/stat.h). All unused fields and reserved
/// bytes are included so the kernel can fill the whole 256-byte record.
#[repr(C)]
#[derive(Default)]
struct Info {
    mask: u32,
    _through_mode: [u32; 7],
    inode: u64,
    _through_atime: [u64; 5],
    birth_seconds: i64,
    birth_nanos: u32,
    _reserved: u32,
    _rest: [u64; 20],
}
const _: () = assert!(size_of::<Info>() == 256 && std::mem::offset_of!(Info, birth_seconds) == 80);

unsafe extern "C" {
    fn statx(dir: c_int, path: *const c_char, flags: c_int, mask: c_uint, out: *mut Info) -> c_int;
}

pub(super) fn birth(path: &Path, meta: &Metadata) -> Option<SystemTime> {
    let name = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut info = Info::default();
    let fields = STATX_INO | STATX_BTIME;
    // SAFETY: the terminated name and writable statx record live through the call.
    let rc = unsafe {
        statx(
            AT_FDCWD,
            name.as_ptr(),
            AT_SYMLINK_NOFOLLOW,
            fields,
            &mut info,
        )
    };
    if rc != 0 || info.mask & fields != fields || info.inode != meta.ino() {
        return None;
    }
    let seconds = u64::try_from(info.birth_seconds).ok()?;
    UNIX_EPOCH.checked_add(Duration::new(seconds, info.birth_nanos))
}
