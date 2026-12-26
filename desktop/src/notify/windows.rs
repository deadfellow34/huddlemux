//! Toasts of Windows 10 and 11 for a program without a package, the way
//! Microsoft's own toolkit does it: a key below HKEY_CURRENT_USER names the
//! program and the class that takes the clicks. That needs neither an
//! administrator nor a shortcut, so the copy from the ZIP works like the
//! installed one.
use super::{
    Note, State,
    chats::Chats,
    run_name,
    toast::{self, Entry, Tickets},
    worker::{Desk, System},
};
use std::{ffi::c_void, fs, path::PathBuf, sync::Arc};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::{IPropertyValue, TypedEventHandler},
    UI::{
        Notifications::{
            ToastActivatedEventArgs, ToastFailedEventArgs, ToastNotification,
            ToastNotificationHistory, ToastNotificationManager, ToastNotifier,
        },
        ViewManagement::UISettings,
    },
    Win32::{
        Foundation::{BOOL, CLASS_E_NOAGGREGATION, ERROR_FILE_NOT_FOUND, HANDLE},
        Security::{
            GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType,
            TokenElevationTypeFull,
        },
        System::{
            Com::{
                CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx,
                CoRegisterClassObject, CoRevokeClassObject, CoUninitialize, IClassFactory,
                IClassFactory_Impl, REGCLS_MULTIPLEUSE,
            },
            Registry::{
                HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
                RRF_RT_REG_SZ, RegCreateKeyExW, RegGetValueW, RegSetValueExW,
            },
            Threading::{
                CreateMutexW, GetCurrentProcess, OpenMutexW, OpenProcessToken,
                SYNCHRONIZATION_SYNCHRONIZE,
            },
        },
        UI::Notifications::{
            INotificationActivationCallback, INotificationActivationCallback_Impl,
            NOTIFICATION_USER_INPUT_DATA,
        },
    },
    core::{
        Error, GUID, HSTRING, IInspectable, IUnknown, Interface, Owned, PCWSTR, Result, implement,
    },
};

/// desktop/packaging/huddlemux.svg at 128 pixels. The program file itself has no icon
/// that Windows could show.
const ICON: &[u8] = include_bytes!("huddlemux.png");
const ELEVATED: &str = "Huddlemux yönetici olarak açık. Windows bu durumda bildirime tıklamayı Huddlemux’a iletmiyor. Bildirim almak için Huddlemux’u kapat ve yönetici olarak çalıştırmadan aç.";

pub struct Toasts {
    door: Door,
    /// The toasts of this run. Tab ids are the same in every run.
    group: HSTRING,
    /// The events of a toast end with its object.
    shown: Chats<ToastNotification>,
    notifier: ToastNotifier,
    history: ToastNotificationHistory,
    _class: Class,
    /// Shows other runs that the toasts of this one still belong to somebody.
    _alive: Option<Owned<HANDLE>>,
    /// Last, because everything above needs it until it is gone.
    _com: Com,
}
pub fn open(desk: &Arc<Desk>) -> std::result::Result<Toasts, String> {
    if elevated() {
        return Err(ELEVATED.into());
    }
    prepare(desk).map_err(|e| {
        let code = e.code().0;
        format!(
            "Windows bildirimleri hazırlanamadı (0x{code:08X}). Huddlemux’u kapatıp yeniden aç."
        )
    })
}
fn prepare(desk: &Arc<Desk>) -> Result<Toasts> {
    let com = Com::start()?;
    let program = std::env::current_exe()?;
    for entry in toast::entries(&program, icon().as_deref()) {
        remember(&entry)?
    }
    let run = run_name();
    let door = Door {
        desk: desk.clone(),
        tickets: Arc::new(Tickets::new(run.clone())),
    };
    let group = HSTRING::from(&run);
    let alive = sign_of_life(&group);
    let history = ToastNotificationManager::History()?;
    sweep(&history, &group);
    Ok(Toasts {
        _class: Class::register(door.clone())?,
        door,
        group,
        shown: Chats::default(),
        notifier: ToastNotificationManager::CreateToastNotifierWithId(&toast::ID.into())?,
        history,
        _alive: alive.ok(),
        _com: com,
    })
}
/// Windows does not tell an elevated program about a click, and would start a
/// second Huddlemux for it. This is only true for somebody who also runs programs
/// that are not elevated, not for a system without that difference.
fn elevated() -> bool {
    let mut kind = TOKEN_ELEVATION_TYPE::default();
    let mut token = HANDLE::default();
    let mut size = size_of_val(&kind) as u32;
    // SAFETY: `kind` has room for `size` bytes, and the token is closed once.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_ok_and(|()| {
            let token = Owned::new(token);
            let place = Some((&raw mut kind).cast());
            GetTokenInformation(*token, TokenElevationType, place, size, &mut size).is_ok()
        }) && kind == TokenElevationTypeFull
    }
}
/// The size of text in the accessibility settings.
#[cfg_attr(test, allow(dead_code))]
pub fn text_scale() -> f64 {
    // Nothing fits into a toast for sure when Windows does not say it.
    let scale = UISettings::new().and_then(|all| all.TextScaleFactor());
    scale.unwrap_or(f64::INFINITY)
}
/// Windows wants a file. A toast without an icon is still a toast.
fn icon() -> Option<PathBuf> {
    let file = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(toast::ICON_FILE);
    if !fs::read(&file).is_ok_and(|old| old == ICON) {
        fs::create_dir_all(file.parent()?).ok()?;
        huddlemux_core::system::atomic(&file, ICON).ok()?
    }
    Some(file)
}
/// Writes an entry unless it is there already.
fn remember(entry: &Entry) -> Result<()> {
    let (key, name) = (HSTRING::from(&entry.key), HSTRING::from(entry.name));
    if read(&key, &name).as_deref() == Some(&entry.data) {
        return Ok(());
    }
    let data = entry.data.encode_utf16().chain([0]);
    let data: Vec<u8> = data.flat_map(u16::to_le_bytes).collect();
    let mut open = HKEY::default();
    // SAFETY: the texts live through the calls, and the key is closed once.
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &key,
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut open,
            None,
        )
        .ok()?;
        let open = Owned::new(open);
        RegSetValueExW(*open, &name, 0, REG_SZ, Some(&data)).ok()
    }
}
/// A text of the registry. None as well for one that is longer than any of ours.
fn read(key: &HSTRING, name: &HSTRING) -> Option<String> {
    let mut data = [0u16; 1024];
    let mut size = size_of_val(&data) as u32;
    let place = Some(data.as_mut_ptr().cast());
    // SAFETY: `size` says how many bytes `data` has room for.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_SZ,
            None,
            place,
            Some(&mut size),
        )
    };
    // The size counts the NUL at the end.
    let length = (size as usize / 2).checked_sub(1)?;
    found.ok().ok()?;
    String::from_utf16(data.get(..length)?).ok()
}
fn mutex_name(group: &HSTRING) -> HSTRING {
    format!(r"Local\{}.{group}", toast::ID).into()
}
/// Takes back what runs left behind that could not do it themselves.
fn sweep(history: &ToastNotificationHistory, own: &HSTRING) {
    let app = toast::ID.into();
    let Ok(toasts) = history.GetHistoryWithId(&app) else {
        return;
    };
    let groups = toasts.into_iter().filter_map(|toast| toast.Group().ok());
    let left = groups.filter(|group| group != own && !alive(group));
    for group in left.collect::<Vec<_>>() {
        let _ = history.RemoveGroupWithId(&group, &app);
    }
}
/// A mutex that nobody locks. It is there as long as the run.
fn sign_of_life(group: &HSTRING) -> Result<Owned<HANDLE>> {
    // SAFETY: the handle that comes back is closed once.
    unsafe { CreateMutexW(None, false, &mutex_name(group)).map(|handle| Owned::new(handle)) }
}
/// Whether the run with these toasts is still there.
fn alive(group: &HSTRING) -> bool {
    // SAFETY: a handle that comes back is closed at once.
    let mutex = unsafe {
        OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &mutex_name(group))
            .map(|handle| Owned::new(handle))
    };
    mutex.map_or_else(|e| e.code() != ERROR_FILE_NOT_FOUND.to_hresult(), |_| true)
}

impl Toasts {
    fn raise(&mut self, note: &Note) -> Result<()> {
        let ticket = self.door.tickets.issue(note.chat, note.about);
        let xml = XmlDocument::new()?;
        xml.LoadXml(&toast::payload(note, &ticket).into())?;
        let toast = ToastNotification::CreateToastNotification(&xml)?;
        toast.SetTag(&tag(note.chat))?;
        toast.SetGroup(&self.group)?;
        // The first Windows 10 does not know this.
        let _ = toast.SetExpiresOnReboot(true);
        let door = self.door.clone();
        toast.Activated(&TypedEventHandler::<_, IInspectable>::new(
            move |_, args| {
                let args = args.as_ref().and_then(|args| args.cast().ok());
                let done = args
                    .as_ref()
                    .and_then(|a: &ToastActivatedEventArgs| a.Arguments().ok());
                // The first Windows 10 does not say more than that the toast was used.
                let done = done.map_or(ticket.clone(), |done| done.to_string());
                let words = args.as_ref().and_then(written);
                door.knock(&done, words.as_deref());
                Ok(())
            },
        ))?;
        let desk = self.door.desk.clone();
        toast.Failed(&TypedEventHandler::<_, ToastFailedEventArgs>::new(
            move |_, failure| {
                let code = failure.as_ref().map(|failure| failure.ErrorCode());
                desk.report(toast::refused(code.transpose()?.unwrap_or_default().0));
                Ok(())
            },
        ))?;
        self.notifier.Show(&toast)?;
        if let Some((chat, _)) = self.shown.put(note.chat, toast) {
            self.remove(chat)
        }
        Ok(())
    }
    /// Not ToastNotifier::Hide, which can hang for minutes on some Windows 10.
    fn remove(&self, chat: u64) {
        let app = toast::ID.into();
        let _ = self
            .history
            .RemoveGroupedTagWithId(&tag(chat), &self.group, &app);
    }
}
/// What stands in the field of a toast. None on a Windows that tells it only to the class.
fn written(args: &ToastActivatedEventArgs) -> Option<String> {
    let words = args.UserInput().ok()?.Lookup(&toast::REPLY.into()).ok()?;
    let words: IPropertyValue = words.cast().ok()?;
    words.GetString().ok().map(|words| words.to_string())
}
/// At most 16 characters, the limit of the first Windows 10.
fn tag(chat: u64) -> HSTRING {
    format!("{chat:x}").into()
}
impl System for Toasts {
    fn show(&mut self, note: Note) {
        match self.raise(&note) {
            // Windows takes a toast even if the user has switched them off.
            Ok(()) => self.check(),
            Err(e) => self.door.desk.report(toast::refused(e.code().0)),
        }
    }
    fn clear(&mut self, chat: u64) {
        self.door.tickets.void(chat);
        if self.shown.take(chat).is_some() {
            self.remove(chat)
        }
    }
    fn check(&mut self) {
        // Before its first toast Windows may not know the program yet.
        let setting = self.notifier.Setting().ok();
        let state = setting.map_or(State::Unknown, |setting| toast::state(setting.0));
        self.door.desk.report(state)
    }
    fn close(&mut self) {
        let _ = self
            .history
            .RemoveGroupWithId(&self.group, &toast::ID.into());
    }
}

/// Where a click ends, whichever way it came.
#[derive(Clone)]
struct Door {
    desk: Arc<Desk>,
    tickets: Arc<Tickets>,
}
impl Door {
    /// `words` is what stands in the field of the toast.
    fn knock(&self, arguments: &str, words: Option<&str>) {
        if let Some((ticket, act)) = toast::read(arguments, words)
            && let Some(click) = self.tickets.redeem(ticket, act)
        {
            self.desk.act(click)
        }
    }
}
/// The use of COM by this thread.
struct Com;
impl Com {
    fn start() -> Result<Self> {
        // SAFETY: the thread is new and leaves COM again when this is dropped.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
        let com = Self;
        // The windows crate keeps what it got from the system until the program
        // ends. Without this use of COM, which nobody ends, the last thread that
        // leaves would unload the code behind it, and a second Notifier would crash.
        // SAFETY: it needs nothing, not even a thread that uses COM.
        unsafe { CoIncrementMTAUsage() }.map(|_| com)
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: follows a successful start on the same thread.
        unsafe { CoUninitialize() }
    }
}
/// Windows finds the running Huddlemux by this. Its calls arrive on threads of COM.
struct Class(u32);
impl Class {
    fn register(door: Door) -> Result<Self> {
        let factory: IClassFactory = Factory(door).into();
        let class = GUID::from_u128(toast::CLASS);
        // SAFETY: COM holds the factory itself until the class is revoked.
        unsafe { CoRegisterClassObject(&class, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE) }
            .map(Self)
    }
}
impl Drop for Class {
    fn drop(&mut self) {
        // SAFETY: the number came from the registration and is used once.
        let _ = unsafe { CoRevokeClassObject(self.0) };
    }
}
#[implement(IClassFactory)]
struct Factory(Door);
impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Option<&IUnknown>,
        wanted: *const GUID,
        place: *mut *mut c_void,
    ) -> Result<()> {
        if outer.is_some() {
            return Err(Error::from_hresult(CLASS_E_NOAGGREGATION));
        }
        let receiver: INotificationActivationCallback = Receiver(self.0.clone()).into();
        // SAFETY: both pointers come from COM and are checked by the callee.
        unsafe { receiver.query(wanted, place).ok() }
    }
    fn LockServer(&self, _: BOOL) -> Result<()> {
        Ok(())
    }
}
#[implement(INotificationActivationCallback)]
struct Receiver(Door);
impl INotificationActivationCallback_Impl for Receiver_Impl {
    /// Never an error: Windows would then keep the click from the toast's event.
    fn Activate(
        &self,
        _: &PCWSTR,
        arguments: &PCWSTR,
        fields: *const NOTIFICATION_USER_INPUT_DATA,
        count: u32,
    ) -> Result<()> {
        // SAFETY: Windows hands over texts that end with NUL.
        let text = |text: &PCWSTR| (!text.is_null()).then(|| unsafe { text.to_string() }.ok());
        let fields = match fields.is_null() {
            true => &[],
            // SAFETY: Windows says how many there are.
            false => unsafe { std::slice::from_raw_parts(fields, count as usize) },
        };
        let field = |f: &&NOTIFICATION_USER_INPUT_DATA| {
            text(&f.Key).flatten().as_deref() == Some(toast::REPLY)
        };
        let words = fields.iter().find(field).and_then(|f| text(&f.Value));
        if let Some(arguments) = text(arguments).flatten() {
            self.0.knock(&arguments, words.flatten().as_deref())
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
