//! The icon beside the clock as Windows has it, and its menu.
use super::{Event, tray::Icon};
use std::ffi::c_void;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
            ReleaseDC,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIM_ADD,
                NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT,
                NOTIFY_ICON_DATA_FLAGS, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                AppendMenuW, CreateIcon, CreatePopupMenu, DestroyIcon, DestroyMenu, GetIconInfo,
                GetSystemMetrics, HICON, ICONINFO, IMAGE_ICON, LR_SHARED, LoadImageW, MF_SEPARATOR,
                MF_STRING, PostMessageW, SM_CXSMICON, SetForegroundWindow, SetMenuDefaultItem,
                TPM_BOTTOMALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
                WM_CONTEXTMENU, WM_NULL,
            },
        },
    },
    core::{HSTRING, PCWSTR, Result},
};

/// The number that desktop/packaging/stamp.rs gives the icon of the program.
const OURS: usize = 1;
/// The dot of a chat that waits, as blue, green, red and how much it covers.
const AMBER: [u8; 4] = [0x3d, 0xb8, 0xf5, 0xff];

pub(super) struct Tray {
    window: HWND,
    /// What Windows sends to the window when the icon is used.
    message: u32,
    there: bool,
    shown: Option<Icon>,
    plain: HICON,
    /// With the dot. Drawn when it is needed for the first time.
    marked: Option<HICON>,
}
impl Tray {
    pub fn new(window: HWND, message: u32) -> Self {
        Self {
            window,
            message,
            there: false,
            shown: None,
            plain: ours(),
            marked: None,
        }
    }
    /// Whether the icon stands as it should.
    pub fn stands(&self) -> bool {
        self.there == self.shown.is_some()
    }
    pub fn show(&mut self, icon: Option<Icon>) -> bool {
        self.shown = icon;
        self.draw()
    }
    /// There is a new task bar without icons, or only another scale of the screen: Windows
    /// says the same then, and the icon has stayed.
    pub fn anew(&mut self) -> bool {
        self.there = false;
        self.draw()
    }
    pub fn draw(&mut self) -> bool {
        let Some(icon) = self.shown.clone() else {
            self.there = false;
            self.take_away();
            return true;
        };
        let mut data = self.data(NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP);
        data.uCallbackMessage = self.message;
        data.hIcon = if icon.waits {
            self.marked()
        } else {
            self.plain
        };
        write(&mut data.szTip, &icon.hint);
        let stands = self.tell(NIM_MODIFY, &data);
        if stands && self.there {
            return true;
        }
        self.there = stands || {
            // Windows adds none as long as it knows an old one.
            self.take_away();
            self.tell(NIM_ADD, &data)
        };
        if self.there {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            self.tell(NIM_SETVERSION, &data);
        }
        self.there
    }
    fn take_away(&self) {
        self.tell(NIM_DELETE, &self.data(NOTIFY_ICON_DATA_FLAGS(0)));
    }
    /// A few words beside the icon, once.
    pub fn say(&self, title: &str, words: &str) {
        let mut data = self.data(NIF_INFO);
        write(&mut data.szInfoTitle, title);
        write(&mut data.szInfo, words);
        data.dwInfoFlags = NIIF_INFO;
        self.tell(NIM_MODIFY, &data);
    }
    fn data(&self, flags: NOTIFY_ICON_DATA_FLAGS) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: flags,
            ..Default::default()
        }
    }
    fn tell(
        &self,
        what: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE,
        data: &NOTIFYICONDATAW,
    ) -> bool {
        // SAFETY: `data` says how large it is and lives through the call.
        unsafe { Shell_NotifyIconW(what, data) }.as_bool()
    }
    fn marked(&mut self) -> HICON {
        let plain = self.plain;
        *self
            .marked
            .get_or_insert_with(|| dotted(plain).unwrap_or(plain))
    }
    /// The icon was used: `long` says how, and `wide` where.
    pub fn used(&self, wide: WPARAM, long: LPARAM) -> Option<Event> {
        const BY_KEY: u32 = NIN_SELECT | 1;
        match long.0 as u32 & 0xffff {
            NIN_SELECT | BY_KEY | NIN_BALLOONUSERCLICK => Some(Event::Open),
            WM_CONTEXTMENU => {
                let part = |n: usize| i32::from((wide.0 >> n) as u16 as i16);
                self.menu(part(0), part(16)).ok().flatten()
            }
            _ => None,
        }
    }
    /// Holds this thread up until something was chosen. Orders wait that long.
    fn menu(&self, x: i32, y: i32) -> Result<Option<Event>> {
        type Row = (&'static str, fn() -> Event);
        const ROWS: [Row; 3] = [
            ("Aç", || Event::Open),
            ("Yeni sohbet", || Event::New),
            ("Çık", || Event::Quit),
        ];
        // SAFETY: the menu belongs to this call, and the window to this thread.
        unsafe {
            let menu = CreatePopupMenu()?;
            for (i, (title, _)) in ROWS.iter().enumerate() {
                if i + 1 == ROWS.len() {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                }
                let title = HSTRING::from(&*crate::lang::say(title));
                let _ = AppendMenuW(menu, MF_STRING, i + 1, &title);
            }
            let _ = SetMenuDefaultItem(menu, 1, 0);
            // Without this it would stay when the user clicks somewhere else.
            let _ = SetForegroundWindow(self.window);
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
            let chosen = TrackPopupMenu(menu, flags, x, y, 0, self.window, None);
            let _ = PostMessageW(self.window, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            let row = (chosen.0 as usize).checked_sub(1).and_then(|i| ROWS.get(i));
            Ok(row.map(|(_, event)| event()))
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        self.show(None);
        if let Some(icon) = self.marked.filter(|icon| *icon != self.plain) {
            // SAFETY: it was made here, and nobody shows it any more.
            let _ = unsafe { DestroyIcon(icon) };
        }
    }
}
/// As much of a text as there is room for, with a NUL behind it.
fn write(place: &mut [u16], text: &str) {
    let mut at = 0;
    for c in text.chars() {
        let mut pair = [0; 2];
        let units = c.encode_utf16(&mut pair);
        if at + units.len() >= place.len() {
            break;
        }
        place[at..at + units.len()].copy_from_slice(units);
        at += units.len()
    }
    place[at] = 0
}
fn ours() -> HICON {
    // SAFETY: the name is a number. Windows keeps the only copy.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON);
        let program = GetModuleHandleW(None).unwrap_or_default();
        let name = PCWSTR(std::ptr::without_provenance(OURS));
        let icon = LoadImageW(program, name, IMAGE_ICON, size, size, LR_SHARED);
        icon.map_or(HICON::default(), |icon| HICON(icon.0))
    }
}
/// The same icon with a dot in its corner.
fn dotted(icon: HICON) -> Option<HICON> {
    // SAFETY: the sizes of all pictures are the ones that are given.
    unsafe {
        let size = GetSystemMetrics(SM_CXSMICON);
        let mut dots = pixels(icon, size)?;
        dot(&mut dots, size as usize);
        // The picture itself says what of it can be seen through.
        let mask = vec![0u8; dots.len()];
        CreateIcon(None, size, size, 1, 32, mask.as_ptr(), dots.as_ptr()).ok()
    }
}
/// The dots of an icon from the upper left on, as blue, green, red and how much each covers.
unsafe fn pixels(icon: HICON, size: i32) -> Option<Vec<u8>> {
    let mut parts = ICONINFO::default();
    let mut dots = vec![0u8; (size * size * 4) as usize];
    let mut head = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: `dots` has room for all lines, and what was got is given back.
    unsafe {
        GetIconInfo(icon, &mut parts).ok()?;
        let screen = GetDC(None);
        let place = Some(dots.as_mut_ptr().cast::<c_void>());
        let lines = size as u32;
        let read = GetDIBits(
            screen,
            parts.hbmColor,
            0,
            lines,
            place,
            &mut head,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, screen);
        let _ = DeleteObject(parts.hbmColor);
        let _ = DeleteObject(parts.hbmMask);
        (read == size).then_some(dots)
    }
}
/// A dot in the lower right corner, with a line of nothing around it.
fn dot(dots: &mut [u8], size: usize) {
    let radius = size as f32 * 0.27;
    let middle = size as f32 - radius;
    for (i, pixel) in dots.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let far = |n: usize| n as f32 + 0.5 - middle;
        let far = far(i % size).hypot(far(i / size));
        if far <= radius {
            pixel.copy_from_slice(&AMBER)
        } else if far <= radius * 1.35 {
            pixel.copy_from_slice(&[0; 4])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_STYLE};

    #[test]
    fn a_long_hint_ends_with_a_whole_letter() {
        let mut place = [1u16; 6];
        write(&mut place, "Ş😀😀😀");
        let text = String::from_utf16(&place[..5]).unwrap();
        assert_eq!((text.as_str(), place[5]), ("Ş😀😀", 0));
        write(&mut place, "");
        assert_eq!(place[0], 0);
    }
    #[test]
    fn the_dot_leaves_the_rest_of_the_icon() {
        let size = 16;
        let mut dots = vec![9u8; size * size * 4];
        dot(&mut dots, size);
        let at = |x: usize, y: usize| &dots[(y * size + x) * 4..][..4];
        assert_eq!(at(12, 12), AMBER);
        assert_eq!(at(0, 0), [9; 4]);
        assert_eq!(at(3, 14), [9; 4]);
        assert_eq!(at(6, 6), [9; 4]);
    }
    #[test]
    fn an_icon_that_has_stayed_is_not_lost() {
        // SAFETY: a window of a kind that Windows has, for this test alone.
        let window = unsafe {
            let (kind, none) = (windows::core::w!("STATIC"), WINDOW_STYLE(0));
            CreateWindowExW(
                Default::default(),
                kind,
                None,
                none,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
        };
        let window = window.unwrap();
        let mut tray = Tray::new(window, 0);
        // Without a task bar there is nothing to see here.
        if tray.show(Some(Icon::default())) {
            assert!(tray.anew() && tray.stands());
            // It went without a word.
            tray.take_away();
            assert!(tray.draw() && tray.stands());
            // Nobody knows of one that stands, and it is taken away all the same.
            tray.there = false;
            assert!(tray.show(None) && tray.stands());
            assert!(!tray.tell(NIM_MODIFY, &tray.data(NOTIFY_ICON_DATA_FLAGS(0))));
        }
        drop(tray);
        // SAFETY: it was made here.
        unsafe { DestroyWindow(window) }.unwrap();
    }
    #[test]
    fn the_icon_of_the_program_can_be_marked() {
        // The test program has no icon of its own, so nothing is drawn. Nothing breaks either.
        let icon = ours();
        assert!(icon.is_invalid() || dotted(icon).is_some());
    }
}
