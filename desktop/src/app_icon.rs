//! The icon of the program in the title bar, on the taskbar and in Alt+Tab.
//! iced can only give a window one picture, for the title bar. The program
//! file has a drawing for every size, and Windows picks the right ones.
//! The installer uses this file too, with another version of `windows`, so
//! the few functions are named here.
use iced::{Task, window};
use std::{ffi::c_void, ptr};
use window::raw_window_handle::RawWindowHandle;

type Handle = *mut c_void;
#[link(name = "user32")]
unsafe extern "system" {
    fn GetSystemMetrics(index: i32) -> i32;
    fn LoadImageW(
        from: Handle,
        name: *const u16,
        kind: u32,
        width: i32,
        height: i32,
        flags: u32,
    ) -> Handle;
    fn SendMessageW(window: Handle, message: u32, wide: usize, long: isize) -> isize;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}
/// The number that desktop/packaging/stamp.rs gives the icon.
const OURS: usize = 1;
const IMAGE_ICON: u32 = 1;
/// The system keeps one copy, which nobody has to give back.
const LR_SHARED: u32 = 0x8000;
const WM_SETICON: u32 = 0x80;
/// Which icon of a window, and the measures of its width and height.
const SMALL: (usize, i32, i32) = (0, 49, 50);
const BIG: (usize, i32, i32) = (1, 11, 12);

pub fn show<T: Send + 'static>() -> Task<T> {
    window::latest()
        .and_then(|id| {
            window::run(id, |window| {
                if let Ok(handle) = window.window_handle()
                    && let RawWindowHandle::Win32(handle) = handle.as_raw()
                {
                    dress(handle.hwnd.get() as Handle)
                }
            })
        })
        .discard()
}
fn dress(window: Handle) {
    for (which, width, height) in [SMALL, BIG] {
        // SAFETY: the window lives while iced lends it, on its own thread. The
        // name is a number, and a program without the icon gets a null back.
        unsafe {
            let (width, height) = (GetSystemMetrics(width), GetSystemMetrics(height));
            let program = GetModuleHandleW(ptr::null());
            let name = ptr::without_provenance(OURS);
            let icon = LoadImageW(program, name, IMAGE_ICON, width, height, LR_SHARED);
            if !icon.is_null() {
                SendMessageW(window, WM_SETICON, which, icon as isize);
            }
        }
    }
}
