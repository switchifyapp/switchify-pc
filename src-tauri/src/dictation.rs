//! Starting and stopping the system's dictation. Windows does it with
//! Windows+H, which the Dictation command presses as a shortcut. macOS has
//! no fixed shortcut: people choose Fn, Control or Command pressed twice, or
//! their own, and a synthesized Fn press does not reach dictation. So on
//! macOS the command presses the Start Dictation item AppKit adds to the
//! front app's Edit menu, which reads Stop Dictation while it listens.
//! Nothing heard or typed passes through here.

/// What to do when the app in front has no dictation menu item.
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "Windows presses Windows+H instead")
)]
pub const NO_DICTATION: &str = "This app has no Start Dictation menu item. Set a dictation shortcut in System Settings, Keyboard, and add it to a panel as a key tile.";

/// A word every dictation menu item title holds, in the languages macOS
/// ships. Start and Stop Dictation both match, so choosing the command
/// again stops listening.
const TITLE_WORDS: &[&str] = &[
    "dictation", // English
    "dictée",    // French
    "diktat",    // German, Danish, Norwegian
    "dictado",   // Spanish
    "dettatura", // Italian
    "dicte",     // Dutch
    "ditado",    // Portuguese
    "diktering", // Swedish
    "sanelu",    // Finnish
    "dyktowani", // Polish
    "диктов",    // Russian
    "音声入力",  // Japanese
    "听写",      // Chinese, simplified
    "聽寫",      // Chinese, traditional
    "받아쓰기",  // Korean
];

/// Whether a menu item's title names dictation.
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "Windows presses Windows+H instead")
)]
pub fn is_dictation_title(title: &str) -> bool {
    let title = title.to_lowercase();
    TITLE_WORDS.iter().any(|word| title.contains(word))
}

pub use platform::toggle;

#[cfg(target_os = "macos")]
mod platform {
    use super::{is_dictation_title, NO_DICTATION};
    use core_foundation::{
        array::CFArray,
        base::{CFType, CFTypeRef, TCFType},
        boolean::CFBoolean,
        number::CFNumber,
        string::{CFString, CFStringRef},
    };

    /// `kAXErrorCannotComplete`: among other things, the app did not answer in time.
    const CANNOT_COMPLETE: i32 = -25204;
    /// `kAXErrorAPIDisabled`: Switchify PC is not trusted for Accessibility.
    const API_DISABLED: i32 = -25211;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
        fn AXUIElementCopyAttributeValue(
            element: CFTypeRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> i32;
        fn AXUIElementPerformAction(element: CFTypeRef, action: CFStringRef) -> i32;
        fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
    }

    fn why(code: i32) -> String {
        match code {
            CANNOT_COMPLETE => "The app in front isn't responding.".into(),
            API_DISABLED => {
                "Switchify PC needs Accessibility permission to start dictation.".into()
            }
            _ => NO_DICTATION.into(),
        }
    }

    fn copy(element: &CFType, name: &str) -> Result<CFType, i32> {
        let name = CFString::new(name);
        let mut value = std::ptr::null();
        let result = unsafe {
            AXUIElementCopyAttributeValue(
                element.as_CFTypeRef(),
                name.as_concrete_TypeRef(),
                &mut value,
            )
        };
        if result != 0 {
            return Err(result);
        }
        if value.is_null() {
            return Err(0);
        }
        Ok(unsafe { CFType::wrap_under_create_rule(value) })
    }

    fn children(element: &CFType) -> Vec<CFType> {
        copy(element, "AXChildren")
            .ok()
            .and_then(|value| value.downcast::<CFArray>())
            .map(|array| {
                array
                    .get_all_values()
                    .into_iter()
                    .filter(|child| !child.is_null())
                    .map(|child| unsafe { CFType::wrap_under_get_rule(child as CFTypeRef) })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn text(element: &CFType, name: &str) -> Option<String> {
        copy(element, name)
            .ok()?
            .downcast::<CFString>()
            .map(|text| text.to_string())
    }

    fn press(element: &CFType, action: &str) -> Result<(), String> {
        let action = CFString::new(action);
        let result = unsafe {
            AXUIElementPerformAction(element.as_CFTypeRef(), action.as_concrete_TypeRef())
        };
        if result != 0 {
            return Err(why(result));
        }
        Ok(())
    }

    /// The items of the menu under one menu bar item.
    fn items(menu_bar_item: &CFType) -> Vec<CFType> {
        children(menu_bar_item).iter().flat_map(children).collect()
    }

    fn dictation_item(items: &[CFType]) -> Option<&CFType> {
        items.iter().find(|item| {
            let enabled = copy(item, "AXEnabled")
                .ok()
                .and_then(|value| value.downcast::<CFBoolean>())
                .is_none_or(bool::from);
            enabled && text(item, "AXTitle").is_some_and(|title| is_dictation_title(&title))
        })
    }

    /// Paste is Command+V in every language, which finds the Edit menu
    /// whatever its title.
    fn is_paste(item: &CFType) -> bool {
        text(item, "AXMenuItemCmdChar").as_deref() == Some("V")
            && copy(item, "AXMenuItemCmdModifiers")
                .ok()
                .and_then(|value| value.downcast::<CFNumber>())
                .and_then(|number| number.to_i64())
                == Some(0)
    }

    pub fn toggle() -> Result<(), String> {
        let pid = crate::scan_host::foreground()? as i32;
        let application = unsafe { AXUIElementCreateApplication(pid) };
        if application.is_null() {
            return Err(NO_DICTATION.into());
        }
        let application = unsafe { CFType::wrap_under_create_rule(application) };
        // This runs on the thread that scans: a hung app gives up after a
        // second instead of the system's six.
        unsafe { AXUIElementSetMessagingTimeout(application.as_CFTypeRef(), 1.0) };
        let bar = copy(&application, "AXMenuBar").map_err(why)?;
        let menus: Vec<(CFType, Vec<CFType>)> = children(&bar)
            .into_iter()
            .map(|title| {
                let items = items(&title);
                (title, items)
            })
            .collect();
        if let Some(item) = menus.iter().find_map(|(_, items)| dictation_item(items)) {
            return press(item, "AXPress");
        }
        // An app may add the item only when its Edit menu opens: open it,
        // look again, and close it if the item is still missing.
        let Some((edit, _)) = menus.iter().find(|(_, items)| items.iter().any(is_paste)) else {
            return Err(NO_DICTATION.into());
        };
        press(edit, "AXPress")?;
        let opened = items(edit);
        if let Some(item) = dictation_item(&opened) {
            return press(item, "AXPress");
        }
        for menu in children(edit) {
            let _ = press(&menu, "AXCancel");
        }
        Err(NO_DICTATION.into())
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    /// Windows presses Windows+H as a shortcut and never reaches here.
    pub fn toggle() -> Result<(), String> {
        Err("Action is unavailable on this platform.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_and_stop_dictation_match_in_the_languages_macos_ships() {
        for title in [
            "Start Dictation…",
            "Stop Dictation",
            "Démarrer la dictée…",
            "Diktat starten …",
            "Iniciar dictado…",
            "Avvia dettatura…",
            "音声入力を開始…",
            "开始听写…",
            "받아쓰기 시작…",
        ] {
            assert!(is_dictation_title(title), "{title}");
        }
    }

    #[test]
    fn other_edit_menu_items_do_not_match() {
        for title in [
            "Paste",
            "Emoji & Symbols",
            "AutoFill",
            "Speech",
            "Start Speaking",
            "Find",
            "",
        ] {
            assert!(!is_dictation_title(title), "{title}");
        }
    }
}
