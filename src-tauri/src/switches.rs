//! Persisted switch assignments, independent of capture and scanning techniques.
use crate::scanning::Action;
use serde::{Deserialize, Serialize};

pub(crate) const MAX_LOCAL_SWITCHES: usize = 128;
pub(crate) const MAX_ANDROID_SWITCHES: usize = 8;
pub(crate) const LEGACY_REMOTE_FILE: &str = "remote-switch-settings.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Binding {
    pub id: String,
    pub name: String,
    pub key: String,
    /// Retained for settings compatibility and first-page priority on older phones.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub use_with_android: bool,
    pub press_action: Action,
    pub hold_actions: Vec<Action>,
}

impl Binding {
    pub(crate) fn from_slot(
        slot: &crate::remote_scan::Slot,
        index: usize,
        id: String,
    ) -> Option<Self> {
        Some(Self {
            id,
            name: slot.display_name(index),
            key: String::new(),
            use_with_android: false,
            press_action: slot.press_action.clone()?,
            hold_actions: slot.hold_actions.clone(),
        })
    }

    pub(crate) fn migrated_slot(&self) -> bool {
        self.id
            .strip_prefix("legacy-remote-")
            .and_then(|n| n.parse::<usize>().ok())
            .is_some_and(|n| (1..=MAX_ANDROID_SWITCHES).contains(&n))
    }

    pub(crate) fn is_local(&self) -> bool {
        !self.key.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub schema_version: u32,
    pub hold_interval_ms: u64,
    /// A press released sooner than this is ignored. Added in synced version
    /// 11; the default only fills in switch settings saved by an older build.
    /// Left out while off, so older builds still read the file.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub accept_ms: u64,
    /// A press that starts this soon after the last press that counted is
    /// ignored. The same default rule as `accept_ms`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ignore_repeat_ms: u64,
    pub bindings: Vec<Binding>,
}
fn is_zero(value: &u64) -> bool {
    *value == 0
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            hold_interval_ms: 1000,
            accept_ms: 0,
            ignore_repeat_ms: 0,
            bindings: vec![],
        }
    }
}
impl Settings {
    pub(crate) fn into_local(mut self) -> Self {
        self.bindings.retain(Binding::is_local);
        self
    }

    pub(crate) fn migrate_remote(&mut self, slots: &[crate::remote_scan::Slot]) {
        // Older versions could save the untouched presets locally or in sync.
        if slots == crate::remote_scan::Config::default().slots {
            return;
        }
        self.bindings
            .extend(slots.iter().enumerate().filter_map(|(i, slot)| {
                Binding::from_slot(slot, i, format!("legacy-remote-{}", i + 1))
            }));
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1
            || !crate::timing::HOLD_INTERVAL.within(self.hold_interval_ms)
            || !crate::timing::SWITCH_ACCEPT.contains_u64(self.accept_ms)
            || !crate::timing::SWITCH_IGNORE_REPEAT.contains_u64(self.ignore_repeat_ms)
            || self.bindings.iter().filter(|b| b.is_local()).count() > MAX_LOCAL_SWITCHES
        {
            return Err("Unsupported switch settings or switch timing.".into());
        }
        if self.bindings.iter().filter(|b| b.use_with_android).count() > MAX_ANDROID_SWITCHES {
            return Err(format!(
                "Choose up to {MAX_ANDROID_SWITCHES} switches for Android."
            ));
        }
        let mut ids = std::collections::HashSet::new();
        let mut keys = std::collections::HashSet::new();
        for b in &self.bindings {
            if b.id.is_empty()
                || b.id.len() > 128
                || !ids.insert(&b.id)
                || b.name.trim().is_empty()
                || b.name.chars().count() > 64
                || b.hold_actions.len() > 32
            {
                return Err(
                    "Each switch needs a name, a unique ID, and at most 32 hold actions.".into(),
                );
            }
            // Only imported assignments can wait for learning. They stay inactive.
            if b.is_local() || b.use_with_android || !b.migrated_slot() {
                let key = crate::switch_input::normalize_key(&b.key)
                    .ok_or("Choose a supported switch key.")?;
                if key == "Escape" || !keys.insert(key) {
                    return Err(
                        "Each switch needs a different key. Escape is reserved for disable.".into(),
                    );
                }
            }
            if std::iter::once(&b.press_action)
                .chain(&b.hold_actions)
                .any(|a| !a.valid_assignment())
            {
                return Err("Choose a scanning action for each switch.".into());
            }
        }
        Ok(())
    }
    pub fn validate_actions(&self, automatic: bool) -> Result<(), String> {
        self.validate()?;
        self.required_actions(automatic)
    }
    pub(crate) fn required_actions(&self, automatic: bool) -> Result<(), String> {
        let has = |action| {
            self.bindings
                .iter()
                .any(|b| b.press_action == action || b.hold_actions.contains(&action))
        };
        if !has(Action::Select) {
            return Err(
                "Scanning starts once a switch has the Select action. Add one in Settings → Switches."
                    .into(),
            );
        }
        if !automatic && (!has(Action::Next) || !has(Action::Back)) {
            return Err(
                "Manual scanning starts once switches cover Select, Next and Previous.".into(),
            );
        }
        Ok(())
    }
    pub fn escape_ms(&self) -> u64 {
        self.escape_for(self.bindings.iter())
    }
    pub(crate) fn local_escape_ms(&self) -> u64 {
        self.escape_for(self.bindings.iter().filter(|b| b.is_local()))
    }
    fn escape_for<'a>(&self, bindings: impl Iterator<Item = &'a Binding>) -> u64 {
        let n = bindings.map(|b| b.hold_actions.len()).max().unwrap_or(0) as u64;
        if n == 0 {
            4000
        } else {
            // Hold actions start once the press counts.
            4000.max((n + 2) * self.hold_interval_ms + self.accept_ms)
        }
    }
    pub fn migrate(config: &crate::point_scan::Config) -> Self {
        Self {
            bindings: [
                ("select", &config.select_key, Action::Select),
                ("next", &config.next_key, Action::Next),
                ("previous", &config.back_key, Action::Back),
                ("pause", &config.pause_key, Action::Pause),
            ]
            .into_iter()
            .map(|(id, key, action)| Binding {
                id: format!("legacy-{id}"),
                name: action.label().into(),
                key: key.clone(),
                use_with_android: false,
                press_action: action,
                hold_actions: vec![],
            })
            .collect(),
            ..Self::default()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_one_assignments_round_trip_with_additive_keyboard_and_mouse_actions() {
        let legacy = serde_json::json!({
            "schemaVersion": 1, "holdIntervalMs": 1000,
            "bindings": [{ "id": "one", "name": "One", "key": "Space",
                           "pressAction": "select", "holdActions": ["next", "back", "pause", "reverse", "stop"] }]
        });
        let mut settings: Settings = serde_json::from_value(legacy.clone()).unwrap();
        settings.validate_actions(false).unwrap();
        assert_eq!(serde_json::to_value(&settings).unwrap(), legacy);
        settings.bindings[0].hold_actions.push(Action::OpenKeyboard);
        settings.bindings[0].hold_actions.push(Action::OpenMouse);
        settings.bindings[0].hold_actions.push(Action::OpenPoint);
        settings.validate_actions(false).unwrap();
        let updated = serde_json::to_value(&settings).unwrap();
        assert_eq!(updated["bindings"][0]["holdActions"][5], "openKeyboard");
        assert_eq!(updated["bindings"][0]["holdActions"][6], "openMouse");
        assert_eq!(updated["bindings"][0]["holdActions"][7], "openPoint");
        assert_eq!(
            serde_json::from_value::<Settings>(updated).unwrap(),
            settings
        );
    }
    #[test]
    fn the_setting_and_pointer_actions_round_trip_as_additive_actions() {
        let mut settings = Settings::migrate(&crate::point_scan::Config::default());
        settings.bindings[0].press_action = Action::ToggleMouseBlocks;
        settings.bindings[0].hold_actions = vec![
            Action::Next,
            Action::ToggleMouseBlocks,
            Action::ToggleAutoSelect,
            Action::ClickAtPointer,
        ];
        settings.validate().unwrap();
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(value["schemaVersion"], 1);
        assert_eq!(value["bindings"][0]["pressAction"], "toggleMouseBlocks");
        assert_eq!(value["bindings"][0]["holdActions"][1], "toggleMouseBlocks");
        assert_eq!(value["bindings"][0]["holdActions"][2], "toggleAutoSelect");
        assert_eq!(value["bindings"][0]["holdActions"][3], "clickAtPointer");
        assert_eq!(serde_json::from_value::<Settings>(value).unwrap(), settings);
    }
    #[test]
    fn panel_assignments_round_trip_and_reject_invalid_targets() {
        let mut settings = Settings::migrate(&crate::point_scan::Config::default());
        settings.bindings[0].press_action = Action::OpenMenu(crate::scan_menu::Kind::Home);
        settings.bindings[0].hold_actions = vec![Action::OpenCustomPanel("greetings".into())];
        settings.validate().unwrap();
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(
            value["bindings"][0]["pressAction"],
            serde_json::json!({"openMenu":"home"})
        );
        assert_eq!(
            value["bindings"][0]["holdActions"][0],
            serde_json::json!({"openCustomPanel":"greetings"})
        );
        assert_eq!(serde_json::from_value::<Settings>(value).unwrap(), settings);
        for action in [
            Action::OpenMenu(crate::scan_menu::Kind::ConfirmDrag),
            Action::OpenCustomPanel("".into()),
            Action::OpenCustomPanel("x".repeat(65)),
        ] {
            settings.bindings[0].hold_actions = vec![action];
            assert!(settings.validate().is_err());
        }
    }

    #[test]
    fn switch_timing_is_saved_only_when_chosen_and_bounded() {
        let mut s = Settings::migrate(&crate::point_scan::Config::default());
        let off = serde_json::to_value(&s).unwrap();
        assert!(off.get("acceptMs").is_none());
        assert!(off.get("ignoreRepeatMs").is_none());
        s.accept_ms = 1000;
        s.ignore_repeat_ms = 2000;
        s.validate().unwrap();
        let on = serde_json::to_value(&s).unwrap();
        assert_eq!(on["acceptMs"], 1000);
        assert_eq!(serde_json::from_value::<Settings>(on).unwrap(), s);
        // Any twentieth of a second Settings' steppers reach, and no more.
        s.accept_ms = 150;
        s.ignore_repeat_ms = 2750;
        s.validate().unwrap();
        for accept in [125, 2050] {
            s.accept_ms = accept;
            assert!(s.validate().is_err(), "accept {accept}");
        }
        s.accept_ms = 0;
        for ignore in [260, 3050, 5000] {
            s.ignore_repeat_ms = ignore;
            assert!(s.validate().is_err(), "ignore {ignore}");
        }
    }
    #[test]
    fn the_emergency_hold_outlasts_hold_actions_after_the_hold_time() {
        let mut s = Settings::migrate(&crate::point_scan::Config::default());
        s.bindings[0].hold_actions = vec![Action::Next, Action::Back, Action::Stop];
        s.hold_interval_ms = 1000;
        s.accept_ms = 1000;
        assert_eq!(s.escape_ms(), 6000);
        s.bindings[0].hold_actions.clear();
        assert_eq!(s.escape_ms(), 4000);
    }
    #[test]
    fn legacy_bindings_migrate_without_losing_keys() {
        let c = crate::point_scan::Config::default();
        let s = Settings::migrate(&c);
        assert_eq!(s.bindings[2].key, "Backspace");
        assert_eq!(s.bindings[3].key, "F8");
        s.validate_actions(false).unwrap();
        assert_eq!(
            serde_json::from_value::<Settings>(serde_json::to_value(&s).unwrap()).unwrap(),
            s
        );
    }
    #[test]
    fn hold_actions_satisfy_requirements_and_extend_escape() {
        let mut s = Settings::migrate(&crate::point_scan::Config::default());
        s.bindings.truncate(1);
        s.bindings[0].hold_actions = vec![Action::Next, Action::Back, Action::Stop];
        s.validate_actions(false).unwrap();
        assert_eq!(s.escape_ms(), 5000);
        s.bindings[0].hold_actions.clear();
        assert!(s.validate_actions(false).is_err());
    }
    #[test]
    fn unlearned_imports_cannot_be_shared_or_enable_local_scanning() {
        let mut settings = Settings::migrate(&crate::point_scan::Config::default());
        let select = &mut settings.bindings[0];
        select.key.clear();
        select.hold_actions = vec![Action::Next; 4];
        assert!(settings.validate().is_err());
        settings.bindings[0].id = "legacy-remote-1".into();
        settings.validate().unwrap();
        settings.bindings[0].use_with_android = true;
        assert!(settings.validate().is_err());
        assert_eq!(settings.local_escape_ms(), 4000);
        assert!(settings
            .clone()
            .into_local()
            .validate_actions(true)
            .is_err());
        settings.bindings[0].key = "Space".into();
        assert_eq!(settings.local_escape_ms(), 6000);
        settings.into_local().validate_actions(false).unwrap();
    }

    #[test]
    fn legacy_android_priority_is_limited_to_one_page() {
        let mut settings = Settings::migrate(&crate::point_scan::Config::default());
        let mut remote = crate::remote_scan::Config::default();
        for slot in &mut remote.slots {
            slot.press_action = Some(Action::Select);
        }
        settings.migrate_remote(&remote.slots);
        for (index, binding) in settings
            .bindings
            .iter_mut()
            .filter(|b| b.migrated_slot())
            .enumerate()
        {
            binding.key = format!("Gamepad{}", index + 1);
            binding.use_with_android = true;
        }
        settings.validate().unwrap();
        settings.bindings[0].use_with_android = true;
        assert!(settings.validate().is_err());
    }

    #[test]
    fn duplicate_keys_and_reserved_actions_are_rejected() {
        let mut s = Settings::migrate(&crate::point_scan::Config::default());
        s.bindings[1].key = "Space".into();
        assert!(s.validate().is_err());
        s.bindings[1].key = "Escape".into();
        assert!(s.validate().is_err());
    }
    #[test]
    fn gamepad_buttons_are_switch_keys_within_schema_one() {
        let mut s = Settings::migrate(&crate::point_scan::Config::default());
        s.bindings[0].key = "Gamepad1".into();
        s.bindings[1].key = "Gamepad8".into();
        s.validate().unwrap();
        assert_eq!(s.schema_version, 1);
        let value = serde_json::to_value(&s).unwrap();
        assert_eq!(value["bindings"][0]["key"], "Gamepad1");
        assert_eq!(serde_json::from_value::<Settings>(value).unwrap(), s);
        // One button, one switch, like keys.
        s.bindings[1].key = "Gamepad1".into();
        assert!(s.validate().is_err());
        s.bindings[1].key = "Gamepad9".into();
        assert!(s.validate().is_err());
    }
}
