//! A content-free input epoch. Never suppresses or records external input.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
static EPOCH: AtomicU64 = AtomicU64::new(0);
static HEALTHY: AtomicBool = AtomicBool::new(false);
static IGNORED: OnceLock<RwLock<Vec<u32>>> = OnceLock::new();
fn ignored() -> &'static RwLock<Vec<u32>> {
    IGNORED.get_or_init(|| RwLock::new(Vec::new()))
}
// Switch capture ignores both injection sources. Prediction only knows
// about edits made through scanning. Direct phone input can move the caret
// even when it uses a key currently assigned to a switch.
fn observe_input(marker: i64, key: Option<u32>) {
    use crate::input::{PHONE_EVENT_MARKER, SCAN_EVENT_MARKER};
    if marker != SCAN_EVENT_MARKER
        && (marker == PHONE_EVENT_MARKER || !key.is_some_and(ignored_key))
    {
        changed();
    }
}
/// A mouse press or scroll at `at`, in screen coordinates. One on a panel
/// that takes touches is taken by Switchify, like a switch press, and never
/// reaches the application being typed into, so it is not outside input.
#[cfg(any(target_os = "windows", target_os = "macos", test))]
fn observe_pointer(marker: i64, at: (f64, f64)) {
    if !crate::panel_clicks::touches_panel(at) {
        observe_input(marker, None);
    }
}
pub fn set_ignored(mut keys: Vec<u32>) {
    keys.sort_unstable();
    keys.dedup();
    let mut current = ignored().write().unwrap_or_else(|error| error.into_inner());
    // Clear the list as soon as handover starts so former switch keys count
    // as ordinary input until capture resumes. Settings edits end scanning.
    *current = keys;
}
fn ignored_key(code: u32) -> bool {
    ignored()
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .binary_search(&code)
        .is_ok()
}
#[cfg(any(target_os = "macos", test))]
fn first_disable(flag: &AtomicBool) -> bool {
    !flag.swap(true, Ordering::SeqCst)
}
#[cfg(any(target_os = "macos", test))]
fn needs_exit_invalidation(flag: &AtomicBool) -> bool {
    !flag.load(Ordering::SeqCst)
}
pub fn snapshot() -> (u64, bool) {
    (EPOCH.load(Ordering::SeqCst), HEALTHY.load(Ordering::SeqCst))
}
/// Whether an observer thread is starting or running.
#[cfg(any(target_os = "windows", target_os = "macos"))]
static OBSERVING: AtomicBool = AtomicBool::new(false);
/// Held by the one observer thread. A start that outlasts its caller's wait
/// still counts, so trying again never installs a second set of hooks.
#[cfg(any(target_os = "windows", target_os = "macos", test))]
struct Observing<'a>(&'a AtomicBool);
#[cfg(any(target_os = "windows", target_os = "macos", test))]
impl<'a> Observing<'a> {
    fn claim(flag: &'a AtomicBool) -> Option<Self> {
        // Built only once claimed: dropping one releases the flag.
        (!flag.swap(true, Ordering::SeqCst)).then(|| Self(flag))
    }
}
#[cfg(any(target_os = "windows", target_os = "macos", test))]
impl Drop for Observing<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
fn unavailable() {
    HEALTHY.store(false, Ordering::SeqCst);
    changed();
}
fn changed() {
    EPOCH.fetch_add(1, Ordering::SeqCst);
}

#[cfg(target_os = "windows")]
pub fn start() -> bool {
    use windows_sys::Win32::{System::LibraryLoader::GetModuleHandleW, UI::WindowsAndMessaging::*};
    unsafe extern "system" fn keyboard(code: i32, wp: usize, lp: isize) -> isize {
        if code >= 0 && matches!(wp as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
            // SAFETY: for a WH_KEYBOARD_LL hook with code >= 0, `lp` points to a
            // KBDLLHOOKSTRUCT that stays valid until this callback returns.
            let key = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
            observe_input(key.dwExtraInfo as i64, Some(key.vkCode));
        }
        // SAFETY: passes the hook arguments through unchanged; the hook handle
        // is ignored by CallNextHookEx, so null is allowed.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
    }
    unsafe extern "system" fn mouse(code: i32, wp: usize, lp: isize) -> isize {
        if code >= 0
            && matches!(
                wp as u32,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MOUSEWHEEL
            )
        {
            // SAFETY: for a WH_MOUSE_LL hook with code >= 0, `lp` points to an
            // MSLLHOOKSTRUCT that stays valid until this callback returns.
            let event = unsafe { &*(lp as *const MSLLHOOKSTRUCT) };
            observe_pointer(
                event.dwExtraInfo as i64,
                (f64::from(event.pt.x), f64::from(event.pt.y)),
            );
        }
        // SAFETY: passes the hook arguments through unchanged; the hook handle
        // is ignored by CallNextHookEx, so null is allowed.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
    }
    let Some(observing) = Observing::claim(&OBSERVING) else {
        return snapshot().1;
    };
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    // SAFETY: the hooks are installed, pumped and removed on this one thread,
    // as low-level hooks require; the callbacks are `extern "system"` functions
    // with the HOOKPROC signature, and GetModuleHandleW(null) names this
    // executable. `message` is a zeroed MSG (valid as plain data) that outlives
    // each call, and each handle is unhooked only if it was installed.
    std::thread::spawn(move || unsafe {
        let _observing = observing;
        let k = SetWindowsHookExW(
            WH_KEYBOARD_LL,
            Some(keyboard),
            GetModuleHandleW(std::ptr::null()),
            0,
        );
        let m = SetWindowsHookExW(
            WH_MOUSE_LL,
            Some(mouse),
            GetModuleHandleW(std::ptr::null()),
            0,
        );
        let ok = !k.is_null() && !m.is_null();
        changed();
        HEALTHY.store(ok, Ordering::SeqCst);
        let _ = tx.send(ok);
        if ok {
            let mut message = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        if !k.is_null() {
            UnhookWindowsHookEx(k);
        }
        if !m.is_null() {
            UnhookWindowsHookEx(m);
        }
        unavailable();
    });
    rx.recv_timeout(std::time::Duration::from_millis(500))
        .unwrap_or(false)
}
#[cfg(target_os = "macos")]
pub fn start() -> bool {
    use core_graphics::event::{
        CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
        CallbackResult,
    };
    let Some(observing) = Observing::claim(&OBSERVING) else {
        return snapshot().1;
    };
    let disabled = std::sync::Arc::new(AtomicBool::new(false));
    let callback_disabled = disabled.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _observing = observing;
        let ready = tx.clone();
        let _ = CGEventTap::with_enabled(
            CGEventTapLocation::Session,
            CGEventTapPlacement::HeadInsertEventTap,
            CGEventTapOptions::ListenOnly,
            vec![
                CGEventType::KeyDown,
                CGEventType::LeftMouseDown,
                CGEventType::RightMouseDown,
                CGEventType::OtherMouseDown,
                CGEventType::ScrollWheel,
            ],
            move |_, kind, event| {
                if matches!(
                    kind,
                    CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
                ) {
                    if first_disable(&callback_disabled) {
                        unavailable();
                    }
                    // Returning from the run loop drops this tap before a retry.
                    core_foundation::runloop::CFRunLoop::get_current().stop();
                    return CallbackResult::Keep;
                }
                let marker = event.get_integer_value_field(42);
                if matches!(kind, CGEventType::KeyDown) {
                    observe_input(marker, Some(event.get_integer_value_field(9) as u32));
                } else {
                    // Quartz measures down from the top of the primary
                    // display, as the scan engine does.
                    let at = event.location();
                    observe_pointer(marker, (at.x, at.y));
                }
                CallbackResult::Keep
            },
            || {
                changed();
                HEALTHY.store(true, Ordering::SeqCst);
                let _ = ready.send(true);
                core_foundation::runloop::CFRunLoop::run_current();
            },
        );
        let _ = tx.send(false);
        if needs_exit_invalidation(&disabled) {
            unavailable();
        }
    });
    rx.recv_timeout(std::time::Duration::from_millis(500))
        .unwrap_or(false)
}
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub fn start() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_changes_do_not_count_as_input_but_direct_phone_edits_do() {
        let mut service = super::super::tests::service("hel");
        let before = snapshot().0;
        service.epoch = Some(before);
        for keys in [vec![27, 32], vec![], vec![27], vec![], vec![27, 32]] {
            set_ignored(keys);
            observe_input(crate::input::SCAN_EVENT_MARKER, Some(65));
            assert!(!service.observe((snapshot().0, true), 1));
            assert!(service.in_word());
        }
        observe_input(0, Some(32));
        assert_eq!(snapshot().0, before);
        let phone = crate::input::phone_injection_settings();
        let marker = phone.event_source_user_data.unwrap();
        assert_eq!(phone.windows_dw_extra_info, Some(marker as usize));
        assert!(crate::input::own_input(marker));
        observe_input(marker, Some(32));
        assert!(service.observe((snapshot().0, true), 1));
        assert!(!service.in_word());
        observe_input(marker, None);
        assert!(service.observe((snapshot().0, true), 1));
        set_ignored(Vec::new());
        observe_input(0, Some(32));
        assert!(service.observe((snapshot().0, true), 1));
    }

    #[test]
    fn only_one_observer_runs_until_it_ends() {
        let flag = AtomicBool::new(false);
        let running = Observing::claim(&flag);
        assert!(running.is_some());
        // A refused claim does not release the running one.
        assert!(Observing::claim(&flag).is_none());
        assert!(Observing::claim(&flag).is_none());
        drop(running);
        assert!(Observing::claim(&flag).is_some());
    }

    #[test]
    fn disabled_tap_invalidates_once_before_its_run_loop_exits() {
        let disabled = AtomicBool::new(false);
        assert!(needs_exit_invalidation(&disabled));
        assert!(first_disable(&disabled));
        assert!(!first_disable(&disabled));
        assert!(!needs_exit_invalidation(&disabled));
    }
}
