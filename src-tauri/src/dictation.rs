//! Starting and stopping the system's dictation. Windows does it with
//! Windows+H, which the Dictation command presses as a shortcut. macOS has
//! no fixed shortcut: people choose Fn, Control or Command pressed twice, or
//! their own, and a synthesized Fn press does not reach dictation. So on
//! macOS the command presses the Start Dictation item AppKit adds to the
//! front app's Edit menu, which reads Stop Dictation while it listens.
//! Nothing heard or typed passes through here.
#![cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "Windows presses Windows+H instead")
)]

/// The app in front has no dictation menu item.
pub const NO_DICTATION: &str =
    "This app has no Start Dictation menu item, so Dictation can't start here.";
/// The item is there but greyed out: nothing that takes text has focus.
pub const NO_TEXT_FIELD: &str =
    "Put the text cursor where the words should go, then choose Dictation.";

/// A word a dictation menu item's title holds, in the languages macOS
/// ships. Start and Stop Dictation both match, so choosing the command
/// again stops listening. A language missing here is still found by where
/// the item sits; see [`pick`].
const TITLE_WORDS: &[&str] = &[
    "dictat",    // English, Catalan
    "dictée",    // French
    "diktat",    // German, Danish, Norwegian
    "dictado",   // Spanish
    "dettatura", // Italian
    "dicte",     // Dutch
    "ditado",    // Portuguese
    "diktering", // Swedish
    "sanelu",    // Finnish
    "dyktow",    // Polish
    "diktov",    // Czech, Slovak
    "dikte",     // Turkish, Indonesian
    "diktál",    // Hungarian
    "dictare",   // Romanian
    "diktir",    // Croatian
    "диктов",    // Russian
    "диктув",    // Ukrainian
    "υπαγόρευσ", // Greek
    "הכתבה",     // Hebrew
    "إملاء",      // Arabic
    "chính tả",  // Vietnamese
    "音声入力",  // Japanese
    "听写",      // Chinese, simplified
    "聽寫",      // Chinese, traditional
    "받아쓰기",  // Korean
];

/// Whether a menu item's title names dictation.
pub fn is_dictation_title(title: &str) -> bool {
    let title = title.to_lowercase();
    TITLE_WORDS.iter().any(|word| title.contains(word))
}

/// `kAXMenuItemModifierNone`: the shortcut is Command and the key alone.
const COMMAND: i64 = 0;
/// `kAXMenuItemModifierControl`, on top of Command.
const CONTROL_COMMAND: i64 = 1 << 2;

/// What Accessibility reports about one menu item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    pub title: String,
    pub enabled: bool,
    /// The shortcut's key, if it has one.
    pub key: Option<String>,
    /// The shortcut's `kAXMenuItemModifier` flags.
    pub modifiers: Option<i64>,
    pub submenu: bool,
}

impl Entry {
    /// Paste is Command+V in every language, which finds the Edit menu
    /// whatever its title.
    pub fn is_paste(&self) -> bool {
        self.key.as_deref() == Some("V") && self.modifiers == Some(COMMAND)
    }
    /// Emoji & Symbols, which AppKit puts right after Start Dictation, when
    /// it shows Control+Command+Space. Where it shows Globe+E instead, which
    /// Accessibility can't tell apart, only the title words find the item.
    fn is_emoji(&self) -> bool {
        self.key.as_deref() == Some(" ") && self.modifiers == Some(CONTROL_COMMAND)
    }
}

/// Which item of a menu starts dictation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Press(usize),
    /// The item is there but greyed out.
    Disabled,
    Missing,
}

/// Finds the dictation item by its title, or, in a language not listed,
/// as the plain item just before Emoji & Symbols.
pub fn pick(entries: &[Entry]) -> Pick {
    let found = entries
        .iter()
        .position(|entry| is_dictation_title(&entry.title))
        .or_else(|| {
            let emoji = entries.iter().position(Entry::is_emoji)?;
            let before = entries.get(emoji.checked_sub(1)?)?;
            (!before.submenu && !before.title.trim().is_empty() && before.key.is_none())
                .then_some(emoji - 1)
        });
    match found {
        Some(index) if entries[index].enabled => Pick::Press(index),
        Some(_) => Pick::Disabled,
        None => Pick::Missing,
    }
}

pub use platform::toggle;

#[cfg(target_os = "macos")]
mod platform {
    use super::{pick, Entry, Pick, NO_DICTATION, NO_TEXT_FIELD};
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
    /// How long each request waits for the app. This runs on the thread
    /// that scans, so a hung app gives up after a second instead of the
    /// system's six, and the first read it fails ends the search.
    const TIMEOUT: f32 = 1.0;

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

    /// An Accessibility request that the app failed to answer, or that
    /// Switchify PC is not allowed to make. Anything else reads as absent.
    struct Stop(i32);

    impl Stop {
        fn message(&self) -> String {
            match self.0 {
                API_DISABLED => {
                    "Switchify PC needs Accessibility permission to start dictation.".into()
                }
                _ => "The app in front isn't responding.".into(),
            }
        }
    }

    fn attribute(element: &CFType, name: &str) -> Result<Option<CFType>, Stop> {
        let name = CFString::new(name);
        let mut value = std::ptr::null();
        // SAFETY: `element` is a live AXUIElement owned by the caller's CFType,
        // `name` is a CFString that outlives the call, and `value` is a valid
        // out-pointer to a local that the call may set to a +1 reference.
        let result = unsafe {
            AXUIElementCopyAttributeValue(
                element.as_CFTypeRef(),
                name.as_concrete_TypeRef(),
                &mut value,
            )
        };
        if matches!(result, CANNOT_COMPLETE | API_DISABLED) {
            return Err(Stop(result));
        }
        if result != 0 || value.is_null() {
            return Ok(None);
        }
        // SAFETY: the Copy call succeeded and `value` is non-null, so it is the
        // +1 reference that call returned; the wrapper takes that ownership and
        // releases it exactly once on drop.
        Ok(Some(unsafe { CFType::wrap_under_create_rule(value) }))
    }

    /// The element's children, each set to give up after [`TIMEOUT`].
    fn children(element: &CFType) -> Result<Vec<CFType>, Stop> {
        let Some(array) = attribute(element, "AXChildren")?.and_then(|v| v.downcast::<CFArray>())
        else {
            return Ok(vec![]);
        };
        Ok(array
            .get_all_values()
            .into_iter()
            .filter(|child| !child.is_null())
            .map(|child| {
                // SAFETY: `child` is a non-null value of `array`, which keeps it
                // alive here; the get rule retains it, so the wrapper owns its
                // own reference after the array is dropped.
                let child = unsafe { CFType::wrap_under_get_rule(child as CFTypeRef) };
                // SAFETY: AXChildren values are AXUIElements, and `child` holds a
                // retained reference for the duration of the call.
                unsafe { AXUIElementSetMessagingTimeout(child.as_CFTypeRef(), TIMEOUT) };
                child
            })
            .collect())
    }

    fn text(element: &CFType, name: &str) -> Result<Option<String>, Stop> {
        Ok(attribute(element, name)?
            .and_then(|v| v.downcast::<CFString>())
            .map(|text| text.to_string()))
    }

    fn number(element: &CFType, name: &str) -> Result<Option<i64>, Stop> {
        Ok(attribute(element, name)?
            .and_then(|v| v.downcast::<CFNumber>())
            .and_then(|number| number.to_i64()))
    }

    fn press(element: &CFType, action: &str) -> Result<(), String> {
        let action = CFString::new(action);
        // SAFETY: `element` is a live AXUIElement owned by the caller and
        // `action` is a CFString; both outlive the call.
        let result = unsafe {
            AXUIElementPerformAction(element.as_CFTypeRef(), action.as_concrete_TypeRef())
        };
        match result {
            0 => Ok(()),
            CANNOT_COMPLETE | API_DISABLED => Err(Stop(result).message()),
            _ => Err(NO_DICTATION.into()),
        }
    }

    /// The items of the menu under one menu bar item.
    fn items(menu_bar_item: &CFType) -> Result<Vec<(CFType, Entry)>, Stop> {
        let mut items = vec![];
        for menu in children(menu_bar_item)? {
            for element in children(&menu)? {
                let entry = Entry {
                    title: text(&element, "AXTitle")?.unwrap_or_default(),
                    enabled: attribute(&element, "AXEnabled")?
                        .and_then(|v| v.downcast::<CFBoolean>())
                        .is_none_or(bool::from),
                    key: text(&element, "AXMenuItemCmdChar")?,
                    modifiers: number(&element, "AXMenuItemCmdModifiers")?,
                    submenu: !children(&element)?.is_empty(),
                };
                items.push((element, entry));
            }
        }
        Ok(items)
    }

    /// Presses the item `pick` finds, or says why it can't.
    fn choose(items: &[(CFType, Entry)]) -> Option<Result<(), String>> {
        let entries = items.iter().map(|(_, e)| e.clone()).collect::<Vec<_>>();
        match pick(&entries) {
            Pick::Press(index) => Some(press(&items[index].0, "AXPress")),
            Pick::Disabled => Some(Err(NO_TEXT_FIELD.into())),
            Pick::Missing => None,
        }
    }

    fn close(menu_bar_item: &CFType) {
        for menu in children(menu_bar_item).unwrap_or_default() {
            let action = CFString::new("AXCancel");
            // SAFETY: `menu` is a retained AXUIElement from `children` and
            // `action` is a CFString; both outlive the call.
            unsafe { AXUIElementPerformAction(menu.as_CFTypeRef(), action.as_concrete_TypeRef()) };
        }
    }

    pub fn toggle() -> Result<(), String> {
        search().unwrap_or_else(|stop| Err(stop.message()))
    }

    fn search() -> Result<Result<(), String>, Stop> {
        let pid = match crate::scan_host::foreground() {
            Ok(pid) => pid as i32,
            Err(error) => return Ok(Err(error)),
        };
        // SAFETY: AXUIElementCreateApplication takes any pid by value and
        // returns a +1 reference or null, which is checked below.
        let application = unsafe { AXUIElementCreateApplication(pid) };
        if application.is_null() {
            return Ok(Err(NO_DICTATION.into()));
        }
        // SAFETY: `application` is the non-null +1 reference from the Create
        // call above, so the wrapper takes ownership and releases it once.
        let application = unsafe { CFType::wrap_under_create_rule(application) };
        // SAFETY: `application` is a live AXUIElement owned by the wrapper.
        unsafe { AXUIElementSetMessagingTimeout(application.as_CFTypeRef(), TIMEOUT) };
        let Some(bar) = attribute(&application, "AXMenuBar")? else {
            return Ok(Err(NO_DICTATION.into()));
        };
        // SAFETY: the AXMenuBar value is an AXUIElement, and `bar` owns a
        // reference to it for the duration of the call.
        unsafe { AXUIElementSetMessagingTimeout(bar.as_CFTypeRef(), TIMEOUT) };
        // Look in the Edit menu first, the one that holds Paste.
        let mut others = vec![];
        let mut edit = None;
        for title in children(&bar)? {
            let found = items(&title)?;
            if found.iter().any(|(_, entry)| entry.is_paste()) {
                edit = Some((title, found));
                break;
            }
            others.push(found);
        }
        let Some((edit, found)) = edit else {
            // No Edit menu: an item titled for dictation anywhere else will do.
            return Ok(others
                .iter()
                .find_map(|items| choose(items))
                .unwrap_or_else(|| Err(NO_DICTATION.into())));
        };
        if let Some(result) = choose(&found) {
            return Ok(result);
        }
        // An app may add the item only when its Edit menu opens: open it and
        // look again. Pressing a menu bar item often answers only once the
        // menu closes, so a timeout here still looks: the menu may be open.
        // Close it unless the item was pressed, which closes it.
        let open = CFString::new("AXPress");
        // SAFETY: `edit` is a retained AXUIElement from `children` and `open`
        // is a CFString; both outlive the call.
        let opened =
            unsafe { AXUIElementPerformAction(edit.as_CFTypeRef(), open.as_concrete_TypeRef()) };
        if opened == API_DISABLED {
            return Err(Stop(opened));
        }
        let result = items(&edit).map(|now| choose(&now));
        let pressed = matches!(result, Ok(Some(Ok(()))));
        if !pressed {
            close(&edit);
        }
        Ok(result?.unwrap_or_else(|| Err(NO_DICTATION.into())))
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

    fn item(title: &str) -> Entry {
        Entry {
            title: title.into(),
            enabled: true,
            ..Entry::default()
        }
    }
    fn emoji() -> Entry {
        Entry {
            key: Some(" ".into()),
            modifiers: Some(CONTROL_COMMAND),
            ..item("Emoji & Symbols")
        }
    }
    fn submenu(title: &str) -> Entry {
        Entry {
            submenu: true,
            ..item(title)
        }
    }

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

    #[test]
    fn paste_is_command_v_and_nothing_else() {
        let paste = Entry {
            key: Some("V".into()),
            modifiers: Some(COMMAND),
            ..item("Coller")
        };
        assert!(paste.is_paste());
        let with_style = Entry {
            modifiers: Some(CONTROL_COMMAND),
            ..paste.clone()
        };
        assert!(!with_style.is_paste());
    }

    #[test]
    fn the_titled_item_is_pressed_or_reported_greyed_out() {
        let menu = [
            item("Paste"),
            submenu("AutoFill"),
            item("Start Dictation…"),
            emoji(),
        ];
        assert_eq!(pick(&menu), Pick::Press(2));
        let mut greyed = menu.clone();
        greyed[2].enabled = false;
        assert_eq!(pick(&greyed), Pick::Disabled);
    }

    #[test]
    fn an_unlisted_language_is_found_just_before_emoji_and_symbols() {
        let menu = [
            item("Paste"),
            submenu("AutoFill"),
            item("Iyalizela"),
            emoji(),
        ];
        assert_eq!(pick(&menu), Pick::Press(2));
    }

    #[test]
    fn a_submenu_separator_or_shortcut_before_emoji_is_not_dictation() {
        for before in [
            submenu("AutoFill"),
            item(""),
            Entry {
                key: Some("F".into()),
                modifiers: Some(COMMAND),
                ..item("Find")
            },
        ] {
            assert_eq!(pick(&[item("Paste"), before, emoji()]), Pick::Missing);
        }
        assert_eq!(pick(&[emoji()]), Pick::Missing);
        assert_eq!(pick(&[item("Paste")]), Pick::Missing);
    }
}
