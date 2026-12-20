//! Resolve a character against one snapshot of the active keyboard layout.
use core_foundation::{
    base::{CFType, CFTypeRef, TCFType},
    data::{CFDataGetBytePtr, CFDataRef},
    string::CFStringRef,
};
use std::ffi::c_ulong;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: CFStringRef;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> CFTypeRef;
    fn TISGetInputSourceProperty(source: CFTypeRef, property: CFStringRef) -> CFDataRef;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const u8,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        capacity: c_ulong,
        length: *mut c_ulong,
        output: *mut u16,
    ) -> i32;
}

pub(super) fn resolve(character: char) -> Option<u16> {
    const DISPLAY: u16 = 3;
    const SHIFT: u32 = 2;
    const NO_DEAD_KEYS: u32 = 1;
    // SAFETY: This parameterless Copy function returns an owned input source or null.
    let source = unsafe { TISCopyCurrentKeyboardLayoutInputSource() };
    if source.is_null() {
        return None;
    }
    // SAFETY: The non-null Copy result transfers its retain to this guard.
    let source = unsafe { CFType::wrap_under_create_rule(source) };
    // SAFETY: The layout property is borrowed CFData owned by the live source.
    let data = unsafe {
        TISGetInputSourceProperty(source.as_CFTypeRef(), kTISPropertyUnicodeKeyLayoutData)
    };
    if data.is_null() {
        return None;
    }
    // SAFETY: The source keeps the non-null layout data alive through the search.
    let layout = unsafe { CFDataGetBytePtr(data) };
    if layout.is_null() {
        return None;
    }
    // SAFETY: This parameterless query reads the system keyboard type.
    let keyboard = u32::from(unsafe { LMGetKbdType() });
    super::mac_keycode(character, |code, shift| {
        let mut dead_keys = 0;
        let mut length = 0;
        let mut output = 0;
        // SAFETY: The layout comes from the retained input source. All output
        // pointers are writable and the buffer holds exactly one UTF-16 unit.
        let status = unsafe {
            UCKeyTranslate(
                layout,
                code,
                DISPLAY,
                if shift { SHIFT } else { 0 },
                keyboard,
                NO_DEAD_KEYS,
                &mut dead_keys,
                1,
                &mut length,
                &mut output,
            )
        };
        if status == 0 && length == 1 {
            char::from_u32(u32::from(output))
        } else {
            None
        }
    })
}
