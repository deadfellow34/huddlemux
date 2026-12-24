//! Notification Center, through the UserNotifications framework.
use super::{
    Note, State,
    chats::Chats,
    run_name,
    worker::{Desk, System},
};
use block2::{DynBlock, RcBlock};
use objc2::{
    AnyThread, DefinedClass, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
    UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNNotificationSetting, UNNotificationSettings,
    UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::{
    ptr::NonNull,
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    time::Duration,
};

const BARE: &str = "Bildirimler yalnızca Huddlemux Desktop uygulamasında çalışır. Huddlemux’u kapatıp Uygulamalar klasöründen aç.";
const DENIED: &str = "macOS, Huddlemux’un bildirimlerini göstermiyor. Sistem Ayarları > Bildirimler > Huddlemux Desktop bölümünden izin ver.";
const MISPLACED: &str = "macOS bu klasörden açılan Huddlemux’a bildirim izni vermiyor. Huddlemux Desktop’ı Uygulamalar klasörüne taşı ve oradan aç.";
/// How long the end waits until macOS has heard that the notes are to go.
const FAREWELL: Duration = Duration::from_millis(300);

/// Notes wait here while macOS asks the user for permission.
#[derive(Default)]
struct Permission {
    asking: bool,
    refused: bool,
    waiting: Chats<Note>,
}
pub struct Center {
    desk: Arc<Desk>,
    names: Names,
    permission: Arc<Mutex<Permission>>,
    /// The centre itself keeps only a weak reference.
    _delegate: Retained<Delegate>,
}
pub fn open(desk: &Arc<Desk>) -> Result<Center, String> {
    if !bundled() {
        return Err(BARE.into());
    }
    let names = Names(run_name().into());
    let delegate = Delegate::new(desk.clone(), names.clone());
    let center = center();
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // Left by a run that could not tidy up. Its tabs are gone.
    center.removeAllDeliveredNotifications();
    Ok(Center {
        desk: desk.clone(),
        names,
        permission: Default::default(),
        _delegate: delegate,
    })
}
/// Asking for the centre outside of an app bundle ends the program inside of the
/// framework, where nothing can catch it. An identifier is not enough: a bare
/// program gets one from an Info.plist beside it and still ends.
fn bundled() -> bool {
    let bundle = NSBundle::mainBundle();
    bundle.bundleIdentifier().is_some() && bundle.bundlePath().to_string().ends_with(".app")
}
/// Only for a program that is `bundled`. Every thread may use it.
fn center() -> Retained<UNUserNotificationCenter> {
    UNUserNotificationCenter::currentNotificationCenter()
}
fn lock(permission: &Mutex<Permission>) -> MutexGuard<'_, Permission> {
    permission.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Names the note of a chat. A click can come from a note of an earlier run,
/// whose tabs had the same ids.
#[derive(Clone)]
struct Names(Arc<str>);
impl Names {
    fn of(&self, chat: u64) -> String {
        format!("{}/{chat}", self.0)
    }
    fn chat(&self, name: &str) -> Option<u64> {
        let chat = name.strip_prefix(&*self.0)?.strip_prefix('/')?;
        chat.parse().ok()
    }
}

struct Ivars {
    desk: Arc<Desk>,
    names: Names,
}
define_class!(
    // SAFETY: NSObject has no rules for its subclasses, and this one has no Drop.
    #[unsafe(super(NSObject))]
    #[name = "HuddlemuxNotificationDelegate"]
    #[ivars = Ivars]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        // Without this macOS keeps the notes of the app in front to itself.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            done.call((UNNotificationPresentationOptions::Banner
                | UNNotificationPresentationOptions::List
                | UNNotificationPresentationOptions::Sound,))
        }
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn respond(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            // SAFETY: a constant string of the framework.
            let clicked = unsafe { UNNotificationDefaultActionIdentifier };
            let name = response.notification().request().identifier();
            let Ivars { desk, names } = self.ivars();
            if &*response.actionIdentifier() == clicked
                && let Some(chat) = names.chat(&name.to_string())
            {
                desk.click(chat)
            }
            done.call(())
        }
    }
);
impl Delegate {
    fn new(desk: Arc<Desk>, names: Names) -> Retained<Self> {
        let this = Self::alloc().set_ivars(Ivars { desk, names });
        // SAFETY: the plain initializer of NSObject.
        unsafe { msg_send![super(this), init] }
    }
}

impl Center {
    /// Shows what waits as soon as the user allows it. macOS asks only once and
    /// answers every later request by itself.
    fn ask(&self) {
        let (desk, names) = (self.desk.clone(), self.names.clone());
        let permission = self.permission.clone();
        let answer = RcBlock::new(move |granted: Bool, _: *mut NSError| {
            let mut open = lock(&permission);
            open.asking = false;
            open.refused = !granted.as_bool();
            // Added under the lock, so that a `clear` comes before or after it.
            while let Some((chat, note)) = open.waiting.first() {
                if granted.as_bool() {
                    add(&names.of(chat), &note)
                }
            }
            drop(open);
            check(&desk, &permission)
        });
        let options = UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound;
        center().requestAuthorizationWithOptions_completionHandler(options, &answer)
    }
}
/// A note with the name of an older one takes its place.
fn add(name: &str, note: &Note) {
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(&note.title));
    content.setBody(&NSString::from_str(&note.body));
    content.setSound(Some(&UNNotificationSound::defaultSound()));
    let name = NSString::from_str(name);
    let request =
        UNNotificationRequest::requestWithIdentifier_content_trigger(&name, &content, None);
    // An error would mean that the notes are not allowed, which `check` tells.
    center().addNotificationRequest_withCompletionHandler(&request, None)
}
fn check(desk: &Arc<Desk>, permission: &Arc<Mutex<Permission>>) {
    let (desk, permission) = (desk.clone(), permission.clone());
    let answer = RcBlock::new(move |settings: NonNull<UNNotificationSettings>| {
        // SAFETY: macOS hands over an object that lives as long as this call.
        let settings = unsafe { settings.as_ref() };
        desk.report(state(
            settings.authorizationStatus(),
            &[
                settings.alertSetting(),
                settings.notificationCenterSetting(),
            ],
            lock(&permission).refused,
        ))
    });
    center().getNotificationSettingsWithCompletionHandler(&answer)
}
fn state(status: UNAuthorizationStatus, places: &[UNNotificationSetting], refused: bool) -> State {
    let reason = match status {
        // An answer of the user changes the status. macOS itself turns an app down
        // that it does not know, for example one in a temporary folder.
        UNAuthorizationStatus::NotDetermined if refused => MISPLACED,
        UNAuthorizationStatus::NotDetermined => return State::Unknown,
        UNAuthorizationStatus::Denied => DENIED,
        _ if places.contains(&UNNotificationSetting::Enabled) => return State::Ready,
        _ => DENIED,
    };
    State::Off(reason.into())
}
impl System for Center {
    fn show(&mut self, note: Note) {
        let mut open = lock(&self.permission);
        open.waiting.put(note.chat, note);
        let asked = std::mem::replace(&mut open.asking, true);
        drop(open);
        if !asked {
            autoreleasepool(|_| self.ask())
        }
    }
    fn clear(&mut self, chat: u64) {
        autoreleasepool(|_| {
            let mut open = lock(&self.permission);
            open.waiting.take(chat);
            let name = NSString::from_str(&self.names.of(chat));
            center()
                .removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&[name]))
        })
    }
    fn check(&mut self) {
        autoreleasepool(|_| check(&self.desk, &self.permission))
    }
    fn close(&mut self) {
        // The user can still answer the question later.
        lock(&self.permission).waiting = Chats::default();
        autoreleasepool(|_| {
            let center = center();
            center.setDelegate(None);
            center.removeAllDeliveredNotifications();
            // The order travels on its own. The answer to a later question shows
            // that it has arrived, before the program ends.
            let (tx, rx) = mpsc::channel();
            let answer = RcBlock::new(move |_: NonNull<NSArray<UNNotification>>| {
                let _ = tx.send(());
            });
            center.getDeliveredNotificationsWithCompletionHandler(&answer);
            let _ = rx.recv_timeout(FAREWELL);
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notify::Notifier;

    #[test]
    fn a_bare_program_stays_silent() {
        // The test itself is one. Reaching the framework would end it.
        assert!(!bundled());
        let notifier = Notifier::start(|_| ());
        let start = std::time::Instant::now();
        while notifier.state() == State::Unknown && start.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(5))
        }
        assert_eq!(notifier.state(), State::Off(BARE.into()));
        notifier.show(Note::new(1, crate::notify::Kind::Ready, "Görünmez", ""));
        notifier.clear(1)
    }
    #[test]
    fn only_notes_of_this_run_have_a_chat() {
        let names = Names("ab-1".into());
        assert_eq!(names.chat(&names.of(u64::MAX)), Some(u64::MAX));
        for other in ["ab-2/3", "ab-1", "ab-1/", "ab-1/x", "ab-1/3/4", "ab-13", ""] {
            assert_eq!(names.chat(other), None, "{other}")
        }
    }
    #[test]
    fn the_settings_tell_whether_a_note_appears() {
        use objc2_user_notifications::{UNAuthorizationStatus as S, UNNotificationSetting as N};
        let off = || State::Off(DENIED.into());
        assert_eq!(state(S::NotDetermined, &[], false), State::Unknown);
        // The user was never asked, so the settings have nothing to switch on.
        assert_eq!(
            state(S::NotDetermined, &[N::Enabled], true),
            State::Off(MISPLACED.into())
        );
        assert_eq!(state(S::Denied, &[N::Enabled], true), off());
        assert_eq!(state(S::Authorized, &[N::Disabled; 2], false), off());
        for places in [[N::Enabled, N::Disabled], [N::Disabled, N::Enabled]] {
            assert_eq!(state(S::Authorized, &places, false), State::Ready);
            assert_eq!(state(S::Provisional, &places, false), State::Ready)
        }
    }
}
