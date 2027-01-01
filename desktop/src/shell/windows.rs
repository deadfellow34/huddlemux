//! The thread that talks to the Explorer. It has a window that nobody sees: Windows
//! tells windows, not programs, when the task bar has started anew.
use super::{
    Bar, Event, Order,
    icon::Tray,
    jump,
    summon::{Key, Refused},
};
use std::{
    sync::{
        Arc, OnceLock,
        mpsc::{Receiver, channel},
    },
    thread,
};
use windows::{
    Win32::{
        Foundation::{ERROR_HOTKEY_ALREADY_REGISTERED, HWND, LPARAM, LRESULT, WPARAM},
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            },
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Input::KeyboardAndMouse::{
                MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey,
                VK_F8, VK_O, VK_Y,
            },
            Shell::{
                ITaskbarList3, TBPF_ERROR, TBPF_INDETERMINATE, TBPF_NOPROGRESS, TBPF_PAUSED,
                TaskbarList,
            },
            WindowsAndMessaging::{
                ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
                DispatchMessageW, GetForegroundWindow, GetMessageW, IsIconic, IsWindowVisible,
                KillTimer, MSG, MSGFLT_ALLOW, PostMessageW, RegisterClassW, RegisterWindowMessageW,
                SetForegroundWindow, SetTimer, TranslateMessage, WM_APP, WM_CLOSE, WM_HOTKEY,
                WM_TIMER, WNDCLASSW, WS_EX_TOOLWINDOW, WS_OVERLAPPED,
            },
        },
    },
    core::{Error, Result, w},
};

/// An order is there.
const WAKE: u32 = WM_APP;
/// The task bar is a new one.
const ANEW: u32 = WM_APP + 1;
/// The icon beside the clock was used. The second one comes from `hear`.
const USED: u32 = WM_APP + 2;
const HEARD: u32 = WM_APP + 3;
/// Setup wants the program to end.
const LEAVE: u32 = WM_APP + 4;
const AGAIN: usize = 1;
const RETRY: usize = 2;
/// The only key, among those of this window.
const KEY: i32 = 1;
/// A window that was just shown gets its place on the task bar a moment later, and
/// what was said before that is lost.
const MOMENT: u32 = 1500;
/// Windows has no place for icons before the task bar stands, which can take a while
/// when the session has just begun. After so many tries the window comes back.
const TRIES: u32 = 40;

/// Returns at once. What it returns takes the orders.
pub fn start(tells: impl Fn(Event) + Send + 'static) -> Option<super::Line> {
    let (tx, orders) = channel();
    let place = Arc::new(OnceLock::new());
    let window = place.clone();
    let run = move || {
        if let Err(e) = run(&orders, &window, &tells) {
            log::warn!("task bar: {e}");
            tells(Event::Lost);
            // Nobody waits for an icon that will not come.
            for order in orders {
                if let Order::Icon {
                    reply: Some(request),
                    ..
                } = order
                {
                    tells(Event::Icon(request, false))
                }
            }
        }
    };
    thread::Builder::new()
        .name("shell".into())
        .spawn(run)
        .inspect_err(|e| log::warn!("task bar: {e}"))
        .ok()?;
    Some(Box::new(move |order| {
        let _ = tx.send(order);
        // Before there is a window its thread looks for orders by itself.
        if let Some(window) = place.get() {
            post(*window, WAKE)
        }
    }))
}
fn post(window: isize, message: u32) {
    let window = HWND(window as *mut _);
    // SAFETY: a window that is gone is an error, which changes nothing.
    let _ = unsafe { PostMessageW(window, message, WPARAM(0), LPARAM(0)) };
}
/// What setup asks before it replaces the program, and the answer of a version that hears it.
/// The same names stand in `desktop/installer/src/install/processes.rs`.
fn quits() -> u32 {
    static NUMBER: OnceLock<u32> = OnceLock::new();
    // SAFETY: only a text goes in.
    *NUMBER.get_or_init(|| unsafe { RegisterWindowMessageW(w!("HuddlemuxQuit")) })
}
const KNOWN: isize = 0x4855;
/// Windows sends this to all windows when the task bar has started.
fn created() -> u32 {
    static NUMBER: OnceLock<u32> = OnceLock::new();
    // SAFETY: only a text goes in.
    *NUMBER.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}
fn run(orders: &Receiver<Order>, place: &OnceLock<isize>, tells: &dyn Fn(Event)) -> Result<()> {
    // SAFETY: the thread is new, and it ends with the program.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    let window = open()?;
    let _ = place.set(window.0 as isize);
    let mut desk = Desk {
        window,
        list: None,
        app: HWND::default(),
        bar: Bar::Rests,
        tray: Tray::new(window, USED),
        tries: 0,
        tells,
        ends: false,
    };
    desk.work(orders);
    let mut message = MSG::default();
    // SAFETY: `message` is valid, and all windows of this thread are its own.
    while !desk.ends && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WAKE => desk.work(orders),
            ANEW => desk.anew(),
            LEAVE => tells(Event::Leave),
            WM_TIMER if message.wParam.0 == AGAIN => desk.again(),
            WM_TIMER if message.wParam.0 == RETRY => desk.retry(),
            WM_HOTKEY => desk.summon(),
            USED | HEARD => {
                if let Some(event) = desk.tray.used(message.wParam, message.lParam) {
                    tells(event)
                }
                // What came while the menu was open.
                desk.work(orders)
            }
            // SAFETY: as above.
            _ => unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            },
        }
    }
    drop(desk);
    // SAFETY: the window belongs to this thread.
    let _ = unsafe { DestroyWindow(window) };
    Ok(())
}
fn open() -> Result<HWND> {
    // SAFETY: the texts are constants, and `hear` keeps nothing.
    unsafe {
        let program = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(hear),
            hInstance: program.into(),
            lpszClassName: w!("HuddlemuxShell"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_win32());
        }
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("Huddlemux"),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            None,
            None,
            program,
            None,
        )?;
        // An Ortak that runs as administrator would not hear the Explorer.
        let _ = ChangeWindowMessageFilterEx(window, created(), MSGFLT_ALLOW, None);
        Ok(window)
    }
}
/// Called by Windows. What is to be done goes to the thread itself, as a message.
unsafe extern "system" fn hear(window: HWND, message: u32, wide: WPARAM, long: LPARAM) -> LRESULT {
    if message == WM_CLOSE {
        // Only the window that the user sees can be closed.
        return LRESULT(0);
    }
    if message == quits() && message != 0 {
        post(window.0 as isize, LEAVE);
        return LRESULT(KNOWN);
    }
    if message == created() && message != 0 {
        post(window.0 as isize, ANEW)
    }
    if message == USED {
        // SAFETY: as in `post`.
        let _ = unsafe { PostMessageW(window, HEARD, wide, long) };
    }
    // SAFETY: these are what Windows has given.
    unsafe { DefWindowProcW(window, message, wide, long) }
}

struct Desk<'a> {
    window: HWND,
    list: Option<ITaskbarList3>,
    /// The window that the user sees.
    app: HWND,
    bar: Bar,
    tray: Tray,
    tries: u32,
    tells: &'a dyn Fn(Event),
    ends: bool,
}
impl Desk<'_> {
    fn work(&mut self, orders: &Receiver<Order>) {
        for order in orders.try_iter() {
            match order {
                Order::Window(number) => {
                    self.app = HWND(number as *mut _);
                    self.soon()
                }
                Order::Shown => self.soon(),
                Order::Bar(bar) => {
                    self.bar = bar;
                    self.draw();
                    self.soon()
                }
                Order::Projects(projects) => {
                    if let Err(e) = jump::show(&projects) {
                        log::info!("jump list: {e}")
                    }
                }
                Order::Icon { icon, reply } => {
                    let there = self.tray.show(icon);
                    // At logon Explorer may need time. Only report a background
                    // failure after retry() has exhausted its attempts.
                    if let Some(request) = reply {
                        (self.tells)(Event::Icon(request, there))
                    }
                    self.wait_for_icon()
                }
                Order::Say(title, words) => self.tray.say(&title, &words),
                Order::Key(key) => {
                    let refused = self.listen(key).err();
                    (self.tells)(Event::Key(key, refused))
                }
                Order::End(gone) => {
                    self.tray.show(None);
                    self.bar = Bar::Rests;
                    self.draw();
                    self.ends = true;
                    drop(gone);
                    return;
                }
            }
        }
    }
    /// Takes this key in place of the last one.
    fn listen(&self, key: Key) -> std::result::Result<(), Refused> {
        // SAFETY: the window belongs to this thread. There may be no key to give back.
        let _ = unsafe { UnregisterHotKey(self.window, KEY) };
        let (keys, letter) = match key {
            Key::Off => return Ok(()),
            Key::WinO => (MOD_WIN | MOD_SHIFT, VK_O),
            Key::WinY => (MOD_WIN | MOD_SHIFT, VK_Y),
            Key::F8 => (MOD_CONTROL | MOD_SHIFT, VK_F8),
        };
        let keys = keys | MOD_NOREPEAT;
        // SAFETY: as above.
        let given = unsafe { RegisterHotKey(self.window, KEY, keys, letter.0.into()) };
        given.map_err(|e| match e.code() {
            code if code == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() => Refused::Taken,
            code => Refused::Odd(code.0),
        })
    }
    /// The key was pressed. Windows lets the program that has it to the front, and that
    /// is done at once: what iced does for it presses Alt, which together with the Shift
    /// of the user changes the layout of the keyboard.
    fn summon(&self) {
        // SAFETY: a window that is gone is an error, which changes nothing.
        let front = unsafe {
            let front = GetForegroundWindow() == self.app;
            if !front && IsWindowVisible(self.app).as_bool() && !IsIconic(self.app).as_bool() {
                let _ = SetForegroundWindow(self.app);
            }
            front
        };
        (self.tells)(Event::Summoned(front))
    }
    fn soon(&self) {
        // SAFETY: the window belongs to this thread.
        unsafe { SetTimer(self.window, AGAIN, MOMENT, None) };
    }
    fn anew(&mut self) {
        self.list = None;
        self.soon();
        self.tray.anew();
        self.wait_for_icon()
    }
    fn wait_for_icon(&mut self) {
        self.tries = 0;
        if !self.tray.stands() {
            // SAFETY: as in `soon`.
            unsafe { SetTimer(self.window, RETRY, MOMENT, None) };
        }
    }
    fn retry(&mut self) {
        self.tries += 1;
        let there = self.tray.draw();
        if !there && self.tries < TRIES {
            return;
        }
        // SAFETY: as in `soon`.
        let _ = unsafe { KillTimer(self.window, RETRY) };
        if !there {
            (self.tells)(Event::Lost)
        }
    }
    fn again(&mut self) {
        // SAFETY: as in `soon`.
        let _ = unsafe { KillTimer(self.window, AGAIN) };
        self.draw()
    }
    /// The state on the icon. It is no harm when Windows shows none.
    fn draw(&mut self) {
        if self.app.is_invalid() {
            return;
        }
        if self.list.is_none() {
            self.list = taskbar().ok()
        }
        let Some(list) = &self.list else { return };
        let state = match self.bar {
            Bar::Rests => TBPF_NOPROGRESS,
            Bar::Runs => TBPF_INDETERMINATE,
            Bar::Waits => TBPF_PAUSED,
            Bar::Failed => TBPF_ERROR,
        };
        // SAFETY: a window that is gone is an error, which changes nothing.
        unsafe {
            // Only a full bar has a colour.
            if matches!(self.bar, Bar::Waits | Bar::Failed) {
                let _ = list.SetProgressValue(self.app, 1, 1);
            }
            let _ = list.SetProgressState(self.app, state);
        }
    }
}
fn taskbar() -> Result<ITaskbarList3> {
    // SAFETY: the thread uses COM.
    unsafe {
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        list.HrInit()?;
        Ok(list)
    }
}
