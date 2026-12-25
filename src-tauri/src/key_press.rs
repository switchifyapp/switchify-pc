//! One key press: the keys of a chord, pressed in order and released in
//! reverse. The scanned keyboard, the built-in menus and panel tiles all press
//! keys through it, so what a key press is, which keys it may name and whether
//! it can repeat are decided in one place.
use crate::mouse_repeat::RepeatKey;

/// Most keys one chord may hold, modifiers included.
pub const MAX_KEYS: usize = 4;

/// The modifiers in the order the scanned keyboard lists them.
pub const MODIFIERS: [&str; 4] = ["Shift", "Ctrl", "Alt", "Meta"];

/// Keys a chord may name besides a letter or digit.
const NAMED: [&str; 30] = [
    "Space",
    "Enter",
    "Escape",
    "Tab",
    "Backspace",
    "Delete",
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Ctrl",
    "Alt",
    "Shift",
    "Meta",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
];

/// The keys a chord may name besides a single ASCII letter or digit.
pub fn named_keys() -> &'static [&'static str] {
    &NAMED
}

/// One key of a chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    /// A key known by its name, a modifier among them.
    Named(&'static str),
    /// The key that types this character. The scanned keyboard names letters
    /// in upper case; a saved chord keeps the case it was saved with.
    Character(char),
}

impl Key {
    /// A key a panel tile or switch binding may name: a named key or a single
    /// ASCII letter or digit.
    pub fn parse(name: &str) -> Option<Self> {
        if let Some(named) = NAMED.into_iter().find(|known| *known == name) {
            return Some(Self::Named(named));
        }
        let mut chars = name.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) if c.is_ascii_alphanumeric() => Some(Self::Character(c)),
            _ => None,
        }
    }
    pub fn is_modifier(self) -> bool {
        matches!(self, Self::Named(name) if MODIFIERS.contains(&name))
    }
    /// The name the injector presses it by.
    pub fn name(self) -> String {
        match self {
            Self::Named(name) => name.into(),
            Self::Character(c) => c.into(),
        }
    }
}

/// One to four distinct keys, at least one of which is not a modifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPress {
    keys: Vec<Key>,
}

impl KeyPress {
    /// Parses a chord as panel tiles, built-in menus and switch shortcuts
    /// store it, keeping its order.
    pub fn parse<S: AsRef<str>>(names: &[S]) -> Result<Self, String> {
        if names.is_empty() || names.len() > MAX_KEYS {
            return Err(format!("A key press uses 1 to {MAX_KEYS} keys."));
        }
        let keys = names
            .iter()
            .map(|name| Key::parse(name.as_ref()))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| "One of the keys is not a key the app can press.".to_string())?;
        Self::new(keys)
    }
    /// Checks a chord built from keys already known to be pressable.
    pub fn new(keys: Vec<Key>) -> Result<Self, String> {
        if keys.is_empty() || keys.len() > MAX_KEYS {
            return Err(format!("A key press uses 1 to {MAX_KEYS} keys."));
        }
        if keys.iter().all(|key| key.is_modifier()) {
            return Err("Add a key to press with the modifiers.".into());
        }
        if keys.iter().collect::<std::collections::HashSet<_>>().len() != keys.len() {
            return Err("Each key may appear once in a key press.".into());
        }
        Ok(Self { keys })
    }
    /// The modifiers that are on, in [`MODIFIERS`] order, then `key`, as the
    /// scanned keyboard presses a stroke. The keyboard can latch all four
    /// modifiers, so this is not held to the [`MAX_KEYS`] a saved chord is.
    pub fn with_modifiers(modifiers: [bool; 4], key: Key) -> Self {
        let keys = MODIFIERS
            .into_iter()
            .zip(modifiers)
            .filter_map(|(name, on)| on.then_some(Key::Named(name)))
            .chain([key])
            .collect();
        Self { keys }
    }
    pub(crate) fn keys(&self) -> &[Key] {
        &self.keys
    }
    /// The keys by the names the injector presses them by, in order.
    pub fn names(&self) -> Vec<String> {
        self.keys.iter().map(|key| key.name()).collect()
    }
    fn holds(&self, modifier: &'static str) -> bool {
        self.keys.contains(&Key::Named(modifier))
    }
    /// The key this press repeats, when it can. Only navigation keys repeat,
    /// never text, Space, Enter or a modifier. Shift and Ctrl may come along
    /// (selecting, deleting words), but not Alt or the Windows/Command key,
    /// whose shortcuts switch and move windows.
    pub fn repeat_key(&self) -> Option<RepeatKey> {
        if self.holds("Alt") || self.holds("Meta") {
            return None;
        }
        let mut keys = self.keys.iter().filter(|key| !key.is_modifier());
        match (keys.next(), keys.next()) {
            (Some(Key::Named(name)), None) => RepeatKey::parse(name),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing_keeps_the_order_and_names_of_every_chord_saved_today() {
        for chord in [
            &["Ctrl", "S"][..],
            &["Shift", "Tab"],
            &["Ctrl", "Alt", "Shift", "Delete"],
            &["F5"],
            &["7"],
            &["S", "Ctrl"],
            &["A", "B"],
        ] {
            assert_eq!(KeyPress::parse(chord).unwrap().names(), chord);
        }
    }

    #[test]
    fn parsing_refuses_what_validation_refused() {
        let refused = |chord: &[&str]| KeyPress::parse(chord).unwrap_err();
        assert!(refused(&[]).contains("1 to 4"));
        assert!(refused(&["Ctrl", "Alt", "Shift", "Meta", "A"]).contains("1 to 4"));
        assert!(refused(&["Ctrl", "Shift"]).contains("Add a key"));
        assert!(refused(&["A", "A"]).contains("once"));
        for unknown in ["Insert", "AB", "", "é", ";"] {
            assert!(refused(&[unknown]).contains("not a key"), "{unknown}");
        }
    }

    #[test]
    fn modifiers_come_first_in_keyboard_order() {
        let press = KeyPress::with_modifiers([true, true, false, false], Key::Character(';'));
        assert_eq!(press.names(), ["Shift", "Ctrl", ";"]);
        // The keyboard can hold every modifier at once.
        let press = KeyPress::with_modifiers([true; 4], Key::Character('F'));
        assert_eq!(press.names(), ["Shift", "Ctrl", "Alt", "Meta", "F"]);
        assert_eq!(press.repeat_key(), None);
    }

    #[test]
    fn only_a_lone_navigation_key_repeats() {
        let repeat = |chord: &[&str]| KeyPress::parse(chord).unwrap().repeat_key();
        assert_eq!(repeat(&["Tab"]), Some(RepeatKey::Tab));
        assert_eq!(repeat(&["Shift", "Tab"]), Some(RepeatKey::Tab));
        assert_eq!(repeat(&["Ctrl", "Backspace"]), Some(RepeatKey::Backspace));
        assert_eq!(repeat(&["Alt", "Tab"]), None);
        assert_eq!(repeat(&["Meta", "ArrowLeft"]), None);
        assert_eq!(repeat(&["Enter"]), None);
        assert_eq!(repeat(&["Space"]), None);
        assert_eq!(repeat(&["A"]), None);
        assert_eq!(repeat(&["ArrowUp", "ArrowDown"]), None);
    }
}
