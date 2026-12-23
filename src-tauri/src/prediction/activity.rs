//! A content-free input epoch. Never suppresses or records external input.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
static EPOCH: AtomicU64 = AtomicU64::new(0);
static HEALTHY: AtomicBool = AtomicBool::new(false);
static IGNORED: OnceLock<RwLock<Vec<u32>>> = OnceLock::new();
fn ignored() -> &'static RwLock<Vec<u32>> {
    IGNORED.get_or_init(|| RwLock::new(Vec::new()))
}
pub fn set_ignored(mut keys: Vec<u32>) {
    keys.sort_unstable();
    keys.dedup();
    let mut current = ignored().write().unwrap_or_else(|error| error.into_inner());
    if *current != keys {
        *current = keys;
        // An assignment change makes earlier ownership claims unsafe.
        changed();
    }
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
static LAST_CHANGE: AtomicU64 = AtomicU64::new(0);
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_micros().min(u64::MAX as u128) as u64)
}
pub fn last_change() -> u64 {
    LAST_CHANGE.load(Ordering::SeqCst)
}
fn changed() {
    LAST_CHANGE.store(now(), Ordering::SeqCst);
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
            if !crate::input::own_input(key.dwExtraInfo as i64) && !ignored_key(key.vkCode) {
                changed();
            }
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
            if !crate::input::own_input(event.dwExtraInfo as i64) {
                changed();
            }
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
        // Never trust edits queued before observation was established.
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
                if !crate::input::own_input(event.get_integer_value_field(42))
                    && (!matches!(kind, CGEventType::KeyDown)
                        || !ignored_key(event.get_integer_value_field(9) as u32))
                {
                    changed();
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
    fn reassignment_updates_ignored_keys_and_invalidates_old_context() {
        set_ignored(vec![32]);
        assert!(ignored_key(32));
        let before = snapshot().0;
        set_ignored(vec![120]);
        assert!(snapshot().0 > before);
        assert!(!ignored_key(32));
        assert!(ignored_key(120));
        set_ignored(Vec::new());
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
