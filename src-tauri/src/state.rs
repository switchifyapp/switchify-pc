use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;

use crate::diagnostics::{DiagnosticHistory, DiagnosticSummary};
use crate::protocol::{PendingPairingSummary, ProtocolEngine};
use crate::storage::{AppStorage, PersistedState};
use crate::telemetry::{TelemetryConsent, TelemetryService, TelemetryView};
use crate::updater::UpdateView;

pub const APP_STATE_EVENT: &str = "app-state-changed";

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    target_os = "windows",
    allow(
        dead_code,
        reason = "Windows never reports some of these Bluetooth states"
    )
)]
pub enum BluetoothState {
    Initializing,
    Advertising,
    Connected,
    PoweredOff,
    Unauthorized,
    #[cfg(target_os = "windows")]
    Conflict,
    Unsupported,
    Error,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    target_os = "windows",
    allow(dead_code, reason = "only macOS has an Accessibility permission")
)]
pub enum AccessibilityState {
    Granted,
    Required,
    #[allow(
        dead_code,
        reason = "never constructed; kept to match the accessibility values the frontend accepts"
    )]
    Unavailable,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ActivityKind {
    Info,
    Success,
    Error,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub kind: ActivityKind,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub start_with_system: bool,
    pub pointer_scale_percent: u16,
    pub mouse_repeat_enabled: bool,
    pub move_repeat_interval_ms: u32,
    pub scroll_repeat_interval_ms: u32,
    /// Whether the scanned mouse panel's arrows glide or jump in blocks.
    #[serde(default)]
    pub mouse_movement: crate::mouse_repeat::MouseMovement,
    #[serde(default)]
    pub mouse_block_size: crate::mouse_repeat::BlockSize,
    /// Milliseconds between repeating block hops, or 0 to hop at the mouse
    /// panel's scan speed.
    #[serde(default)]
    pub mouse_block_interval_ms: u32,
    #[serde(default = "default_mouse_repeat_acceleration")]
    pub mouse_repeat_acceleration_duration_ms: u32,
    #[serde(default = "default_key_repeat_enabled")]
    pub key_repeat_enabled: bool,
    #[serde(default = "default_key_repeat_interval")]
    pub key_repeat_interval_ms: u32,
    #[serde(default = "default_key_repeat_initial_delay")]
    pub key_repeat_initial_delay_ms: u32,
    /// Navigation keys chosen on the scanned keyboard repeat until a switch
    /// stops them, at the key repeat delay and interval above.
    #[serde(default)]
    pub scan_key_repeat_enabled: bool,
    #[serde(default)]
    pub dwell_click_enabled: bool,
    #[serde(default = "default_dwell_click_delay")]
    pub dwell_click_delay_ms: u32,
    pub cursor_overlay_enabled: bool,
    pub cursor_overlay_size: String,
    pub cursor_overlay_color: String,
    #[serde(default = "default_cursor_overlay_visibility")]
    pub cursor_overlay_visibility: String,
    pub cursor_crosshairs: bool,
    pub share_diagnostics: bool,
    /// Approve pairing without the prompt when the phone proves it is signed
    /// into the same account. Local to this install, like pairing itself.
    #[serde(default = "default_auto_approve_account_devices")]
    pub auto_approve_account_devices: bool,
    /// Whether settings sync carries this computer's switches. Off for a
    /// computer with its own switch interface. Local to this install.
    #[serde(default = "default_sync_switches")]
    pub sync_switches: bool,
    /// Text size of the main window as a percentage, or 0 to match the
    /// system text size. Local to this install, since screens differ.
    #[serde(default)]
    pub text_size_percent: u16,
    /// Whether other apps on this computer, such as the `switchify`
    /// command-line tool an AI agent runs, may read and change panels and
    /// abbreviations, and pause and resume switch listening. Off until
    /// the user turns it on. Local to this install, so allowing it on one
    /// computer never opens another.
    #[serde(default)]
    pub other_apps_edit_panels: bool,
    /// Whether updates come from stable releases only or pre-releases too,
    /// or `None` to follow the running build. Local to this install, so
    /// trying a release candidate on one computer leaves the others alone.
    #[serde(default, deserialize_with = "crate::updater::deserialize_channel")]
    pub update_channel: Option<crate::updater::UpdateChannel>,
}

/// Fixed text sizes the main window offers besides matching the system.
pub const TEXT_SIZE_PERCENTS: [u16; 5] = [100, 125, 150, 175, 200];

/// A size this build does not offer, such as one saved by a newer build,
/// falls back to matching the system (0) instead of blocking saves.
pub fn offered_text_size(percent: u16) -> u16 {
    if TEXT_SIZE_PERCENTS.contains(&percent) {
        percent
    } else {
        0
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            start_with_system: false,
            pointer_scale_percent: 100,
            mouse_repeat_enabled: true,
            move_repeat_interval_ms: 250,
            scroll_repeat_interval_ms: 250,
            mouse_movement: Default::default(),
            mouse_block_size: Default::default(),
            mouse_block_interval_ms: 0,
            mouse_repeat_acceleration_duration_ms: default_mouse_repeat_acceleration(),
            key_repeat_enabled: default_key_repeat_enabled(),
            key_repeat_interval_ms: default_key_repeat_interval(),
            key_repeat_initial_delay_ms: default_key_repeat_initial_delay(),
            scan_key_repeat_enabled: false,
            dwell_click_enabled: false,
            dwell_click_delay_ms: default_dwell_click_delay(),
            cursor_overlay_enabled: true,
            cursor_overlay_size: "medium".into(),
            cursor_overlay_color: "red".into(),
            cursor_overlay_visibility: default_cursor_overlay_visibility(),
            cursor_crosshairs: false,
            share_diagnostics: false,
            auto_approve_account_devices: default_auto_approve_account_devices(),
            sync_switches: default_sync_switches(),
            text_size_percent: 0,
            other_apps_edit_panels: false,
            update_channel: None,
        }
    }
}

impl AppSettings {
    pub fn normalized(mut self) -> Result<Self, String> {
        let speed = crate::timing::POINTER_SCALE_PERCENT;
        if !speed.contains(u32::from(self.pointer_scale_percent)) {
            return Err(format!(
                "Pointer speed must be between {} and {} in steps of {}.",
                speed.min, speed.max, speed.step
            ));
        }
        if !crate::timing::MOUSE_REPEAT_INTERVAL.contains(self.move_repeat_interval_ms)
            || !crate::timing::MOUSE_REPEAT_INTERVAL.contains(self.scroll_repeat_interval_ms)
        {
            return Err("Mouse repeat interval is invalid.".into());
        }
        if !crate::timing::MOUSE_REPEAT_ACCELERATION
            .contains(self.mouse_repeat_acceleration_duration_ms)
        {
            return Err("Mouse repeat acceleration is invalid.".into());
        }
        if !crate::mouse_repeat::valid_block_interval(self.mouse_block_interval_ms) {
            return Err("Block speed is invalid.".into());
        }
        if !crate::timing::KEY_REPEAT_INTERVAL.contains(self.key_repeat_interval_ms) {
            return Err("Key repeat interval is invalid.".into());
        }
        if !crate::timing::KEY_REPEAT_INITIAL_DELAY.contains(self.key_repeat_initial_delay_ms) {
            return Err("Key repeat initial delay is invalid.".into());
        }
        if !crate::timing::DWELL_CLICK_DELAY.contains(self.dwell_click_delay_ms) {
            return Err("Dwell click delay is invalid.".into());
        }
        if !["small", "medium", "large"].contains(&self.cursor_overlay_size.as_str())
            || !["red", "green", "blue", "yellow", "white"]
                .contains(&self.cursor_overlay_color.as_str())
            || !["onInput", "whileControlling"].contains(&self.cursor_overlay_visibility.as_str())
        {
            return Err("Cursor overlay setting is invalid.".into());
        }
        self.text_size_percent = offered_text_size(self.text_size_percent);
        self.cursor_overlay_size = self.cursor_overlay_size.to_lowercase();
        self.cursor_overlay_color = self.cursor_overlay_color.to_lowercase();
        Ok(self)
    }
}

pub fn normalize_pointer_scale_percent(scale_percent: f64) -> Result<u16, String> {
    if !scale_percent.is_finite() || scale_percent <= 0.0 {
        return Err("Pointer speed is invalid.".into());
    }
    let speed = crate::timing::POINTER_SCALE_PERCENT;
    let step = f64::from(speed.step);
    Ok(
        ((scale_percent / step).round() * step).clamp(f64::from(speed.min), f64::from(speed.max))
            as u16,
    )
}

fn default_cursor_overlay_visibility() -> String {
    "whileControlling".into()
}

fn default_mouse_repeat_acceleration() -> u32 {
    1000
}

fn default_auto_approve_account_devices() -> bool {
    true
}

fn default_sync_switches() -> bool {
    true
}

fn default_key_repeat_enabled() -> bool {
    true
}

fn default_key_repeat_interval() -> u32 {
    250
}

fn default_key_repeat_initial_delay() -> u32 {
    500
}

fn default_dwell_click_delay() -> u32 {
    1000
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairedDeviceView {
    pub device_id: String,
    pub device_name: String,
    pub paired_at: i64,
    pub last_seen_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlatformCapabilities {
    pub platform: String,
    pub ui_access: bool,
    pub display_navigation: bool,
    pub cursor_overlay: bool,
}

impl PlatformCapabilities {
    fn current() -> Self {
        #[cfg(target_os = "windows")]
        return Self {
            platform: "windows".into(),
            ui_access: crate::windows_security::has_ui_access(),
            display_navigation: true,
            cursor_overlay: true,
        };
        #[cfg(target_os = "macos")]
        return Self {
            platform: "macos".into(),
            ui_access: false,
            display_navigation: true,
            cursor_overlay: true,
        };
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        Self {
            platform: "linux".into(),
            ui_access: false,
            display_navigation: false,
            cursor_overlay: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SwitchBinding {
    pub switch_id: u8,
    #[serde(rename = "type")]
    pub binding_type: String,
    pub value: Option<String>,
    pub keys: Option<Vec<String>>,
    pub click_count: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SwitchProfile {
    pub id: String,
    #[serde(default = "default_profile_version")]
    pub version: u32,
    pub name: String,
    pub provider: String,
    pub built_in: bool,
    pub bindings: Vec<SwitchBinding>,
}

fn default_profile_version() -> u32 {
    1
}

const KEYBOARD_PROFILE_NAME: &str = "Generic keyboard";

fn is_reserved_profile_name(name: &str) -> bool {
    KEYBOARD_PROFILE_NAME.eq_ignore_ascii_case(name.trim())
}

/// Renames conflicting legacy profiles to the first free "<name> (custom)",
/// "<name> (custom 2)", ... The result depends only on the list, so every
/// install renames the same profiles the same way.
/// Returns the indexes renamed.
pub fn rename_reserved_profiles(profiles: &mut [SwitchProfile]) -> Vec<usize> {
    let mut renamed = Vec::new();
    for index in 0..profiles.len() {
        if profiles[index].built_in || !is_reserved_profile_name(&profiles[index].name) {
            continue;
        }
        let base = profiles[index].name.trim().to_string();
        let name = (1..)
            .map(|n| match n {
                1 => format!("{base} (custom)"),
                n => format!("{base} (custom {n})"),
            })
            .find(|candidate| {
                !is_reserved_profile_name(candidate)
                    && !profiles
                        .iter()
                        .any(|profile| profile.name.trim().eq_ignore_ascii_case(candidate))
            })
            .expect("an unused suffix always exists");
        profiles[index].name = name;
        renamed.push(index);
    }
    renamed
}

pub fn built_in_profiles() -> Vec<SwitchProfile> {
    let none = |id| SwitchBinding {
        switch_id: id,
        binding_type: "none".into(),
        value: None,
        keys: None,
        click_count: None,
    };
    vec![SwitchProfile {
        id: "builtin.keyboard".into(),
        version: 1,
        name: KEYBOARD_PROFILE_NAME.into(),
        provider: "mapped".into(),
        built_in: true,
        bindings: (1..=8)
            .map(|id| match id {
                1 => SwitchBinding {
                    switch_id: id,
                    binding_type: "key".into(),
                    value: Some("Space".into()),
                    keys: None,
                    click_count: None,
                },
                2 => SwitchBinding {
                    switch_id: id,
                    binding_type: "key".into(),
                    value: Some("Enter".into()),
                    keys: None,
                    click_count: None,
                },
                _ => none(id),
            })
            .collect(),
    }]
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub licence: crate::licensing::View,
    pub bluetooth: BluetoothState,
    pub accessibility: AccessibilityState,
    pub desktop_id: String,
    pub pending_pairings: Vec<PendingPairingSummary>,
    pub paired_devices: Vec<PairedDeviceView>,
    pub connected_device_name: Option<String>,
    pub last_activity: Option<Activity>,
    pub settings: AppSettings,
    pub capabilities: PlatformCapabilities,
    pub version: String,
    pub diagnostics: DiagnosticSummary,
    pub telemetry: TelemetryView,
    pub setup: SetupState,
    pub updater: UpdateView,
    /// The switch keys were handed back to other applications for this run.
    pub switch_keys_released: bool,
    pub listening_resumes_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SetupState {
    pub shown: bool,
    pub completed: bool,
    pub auto_open_eligible: bool,
}

#[derive(Debug)]
pub struct ModelData {
    pub state: AppState,
    pub engine: ProtocolEngine,
    pub profiles: Vec<SwitchProfile>,
}
pub type SharedModel = Arc<Mutex<ModelData>>;

pub struct AppModel {
    pub shared: SharedModel,
    pub storage: AppStorage,
    pub diagnostics: DiagnosticHistory,
    pub telemetry: TelemetryService,
    emission_lock: Mutex<()>,
    persistence_lock: Mutex<()>,
    connection_orders: Mutex<HashMap<String, u64>>,
    preserved_paired_devices: Vec<PairedDeviceView>,
}

impl AppModel {
    pub fn new() -> Self {
        let storage = AppStorage::new();
        Self::with_storage(storage)
    }

    fn with_storage(storage: AppStorage) -> Self {
        let diagnostics = DiagnosticHistory::new(storage.diagnostic_history_path());
        let mut saved = storage.load().unwrap_or_else(|_| PersistedState::default());
        let telemetry_consent = match saved.telemetry_consent {
            Some(true) => TelemetryConsent::Enabled,
            Some(false) => TelemetryConsent::Disabled,
            None if saved.settings.share_diagnostics => TelemetryConsent::Enabled,
            None => TelemetryConsent::Undecided,
        };
        saved.settings.share_diagnostics = telemetry_consent == TelemetryConsent::Enabled;
        saved.settings.text_size_percent = offered_text_size(saved.settings.text_size_percent);
        let telemetry = TelemetryService::new(storage.telemetry_path(), telemetry_consent);
        let desktop_id = saved
            .desktop_id
            .unwrap_or_else(|| Uuid::new_v4().to_string());
        let capabilities = PlatformCapabilities::current();
        let mut profiles = built_in_profiles();
        profiles.extend(
            saved
                .profiles
                .into_iter()
                .filter(|profile| !profile.built_in),
        );
        // A renamed profile is a changed profile for connected phones.
        for index in rename_reserved_profiles(&mut profiles) {
            profiles[index].version = profiles[index].version.saturating_add(1);
        }
        let mut engine = ProtocolEngine::new(desktop_id.clone());
        let saved_pairing_count = saved.paired_devices.len();
        let saved_paired_devices = saved.paired_devices;
        let restored_devices = restore_paired_devices(
            saved_paired_devices.clone(),
            |device_id| storage.load_pairing_token(device_id),
            &mut engine,
        );
        let (paired_devices, preserved_paired_devices, pairing_storage_error) =
            match restored_devices {
                Ok(devices) => (devices, Vec::new(), None),
                Err(error) => (Vec::new(), saved_paired_devices, Some(error)),
            };
        let discarded_legacy_pairing =
            pairing_storage_error.is_none() && paired_devices.len() < saved_pairing_count;
        let setup_auto_open_eligible = pairing_storage_error.is_none()
            && saved_pairing_count == 0
            && !saved.setup_shown
            && !saved.setup_completed;
        let shared = Arc::new(Mutex::new(ModelData {
            engine,
            profiles,
            state: AppState {
                licence: crate::licensing::View::default(),
                bluetooth: BluetoothState::Initializing,
                accessibility: AccessibilityState::Required,
                desktop_id,
                pending_pairings: Vec::new(),
                paired_devices,
                connected_device_name: None,
                last_activity: pairing_storage_error
                    .map(|error| Activity {
                        kind: ActivityKind::Error,
                        message: format!("Pairing storage could not be read: {error}"),
                    })
                    .or_else(|| {
                        discarded_legacy_pairing.then(|| Activity {
                            kind: ActivityKind::Info,
                            message:
                                "Pair your mobile device again once to finish the secure-storage upgrade."
                                    .into(),
                        })
                    }),
                settings: saved.settings,
                capabilities,
                version: env!("CARGO_PKG_VERSION").into(),
                diagnostics: DiagnosticSummary::default(),
                telemetry: telemetry.view(),
                setup: SetupState {
                    shown: saved.setup_shown,
                    completed: saved.setup_completed,
                    auto_open_eligible: setup_auto_open_eligible,
                },
                updater: UpdateView::default(),
                switch_keys_released: false,
                listening_resumes_at_ms: None,
            },
        }));
        let model = Self {
            shared,
            storage,
            diagnostics,
            telemetry,
            emission_lock: Mutex::new(()),
            persistence_lock: Mutex::new(()),
            connection_orders: Mutex::new(HashMap::new()),
            preserved_paired_devices,
        };
        let _ = model.persist();
        let summary = model.diagnostics.startup(now_ms());
        model.set_diagnostic_summary(summary);
        let state = model.snapshot();
        let summary = model.diagnostics.observe(&state, now_ms());
        model.set_diagnostic_summary(summary);
        model
    }

    #[cfg(test)]
    pub(crate) fn with_storage_for_test(storage: AppStorage) -> Self {
        Self::with_storage(storage)
    }

    pub fn snapshot(&self) -> AppState {
        snapshot(&self.shared)
    }
    pub fn persist(&self) -> Result<(), String> {
        let _transaction = self
            .persistence_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.persist_unlocked()
    }
    fn persist_unlocked(&self) -> Result<(), String> {
        self.storage.save(&self.persisted_state(None, None, None))
    }
    pub fn record_authenticated_connection(
        &self,
        device_id: &str,
        device_name: Option<&str>,
        connected_at: i64,
        received_order: u64,
    ) -> Result<bool, String> {
        let _transaction = self
            .persistence_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut candidate = self.persisted_state(None, None, None);
        let Some(candidate_device) = candidate
            .paired_devices
            .iter_mut()
            .find(|device| device.device_id == device_id)
        else {
            return Ok(false);
        };
        if self
            .connection_orders
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(device_id)
            .is_some_and(|latest_order| *latest_order > received_order)
        {
            return Ok(true);
        }
        candidate_device.last_seen_at = Some(connected_at);
        if let Some(device_name) = device_name {
            candidate_device.device_name = device_name.to_owned();
        }

        self.storage.save(&candidate)?;

        let mut data = self
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let Some(device) = data
            .state
            .paired_devices
            .iter_mut()
            .find(|device| device.device_id == device_id)
        else {
            return Ok(false);
        };
        device.last_seen_at = Some(connected_at);
        if let Some(device_name) = device_name {
            device.device_name = device_name.to_owned();
            if data.state.connected_device_name.is_some() {
                data.state.connected_device_name = Some(device_name.to_owned());
            }
        }
        self.connection_orders
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(device_id.to_owned(), received_order);
        Ok(true)
    }
    #[cfg(test)]
    pub fn persist_settings(&self, settings: &AppSettings) -> Result<(), String> {
        let _transaction = self
            .persistence_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.persist_settings_unlocked(settings, None)
    }
    /// Takes on the startup choice found by the launch repair. Memory follows
    /// the registration even when saving fails, so the app shows what
    /// Windows will do.
    #[cfg_attr(
        not(target_os = "windows"),
        allow(
            dead_code,
            reason = "only the Windows launch repair adopts the startup choice"
        )
    )]
    pub fn adopt_start_with_system(&self, enabled: bool) -> Result<(), String> {
        let _transaction = self
            .persistence_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let settings = {
            let mut data = self
                .shared
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            data.state.settings.start_with_system = enabled;
            data.state.settings.clone()
        };
        self.persist_settings_unlocked(&settings, None)
    }
    fn persist_settings_unlocked(
        &self,
        settings: &AppSettings,
        consent: Option<TelemetryConsent>,
    ) -> Result<(), String> {
        self.storage
            .save(&self.persisted_state(Some(settings), consent, None))
    }
    pub fn apply_pointer_scale_percent(&self, scale_percent: u16) -> Result<(), String> {
        self.apply_setting(|settings| settings.pointer_scale_percent = scale_percent)
    }
    /// Flips the mouse panel between smooth and block movement, as its
    /// Blocks tile does, and returns the new choice.
    pub fn toggle_mouse_movement(&self) -> Result<crate::mouse_repeat::MouseMovement, String> {
        use crate::mouse_repeat::MouseMovement;
        let mut next = MouseMovement::Smooth;
        self.apply_setting(|settings| {
            next = match settings.mouse_movement {
                MouseMovement::Smooth => MouseMovement::Blocks,
                MouseMovement::Blocks => MouseMovement::Smooth,
            };
            settings.mouse_movement = next;
        })?;
        Ok(next)
    }
    fn apply_setting(&self, change: impl FnOnce(&mut AppSettings)) -> Result<(), String> {
        let _transaction = self
            .persistence_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut settings = self.snapshot().settings;
        change(&mut settings);
        let settings = settings.normalized()?;
        self.persist_settings_unlocked(&settings, None)?;
        self.shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .state
            .settings = settings;
        Ok(())
    }
    pub fn apply_settings_with_telemetry(
        &self,
        settings: AppSettings,
        consent: TelemetryConsent,
    ) -> Result<(), String> {
        // Opting out takes effect immediately even if the following save fails.
        if consent == TelemetryConsent::Disabled {
            self.set_telemetry_consent(consent);
        }
        let _transaction = self
            .persistence_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.apply_settings_with_telemetry_unlocked(settings, consent)
    }
    fn apply_settings_with_telemetry_unlocked(
        &self,
        settings: AppSettings,
        consent: TelemetryConsent,
    ) -> Result<(), String> {
        self.persist_settings_unlocked(&settings, Some(consent))?;
        self.telemetry.set_consent(consent);
        let telemetry = self.telemetry.view();
        let mut data = self
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        data.state.settings = settings;
        data.state.telemetry = telemetry;
        Ok(())
    }
    pub fn record_updater(&self, status: &str, detail: Option<&str>) {
        let _emission = self
            .emission_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let summary = self.diagnostics.updater(now_ms(), status, detail);
        self.set_diagnostic_summary(summary);
    }
    fn set_diagnostic_summary(&self, summary: DiagnosticSummary) {
        self.shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .state
            .diagnostics = summary;
    }
    pub fn set_telemetry_consent(&self, consent: TelemetryConsent) {
        self.telemetry.set_consent(consent);
        self.shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .state
            .telemetry = self.telemetry.view();
    }
    pub fn apply_telemetry_choice(&self, enabled: bool) -> Result<AppState, String> {
        let consent = if enabled {
            TelemetryConsent::Enabled
        } else {
            TelemetryConsent::Disabled
        };
        if !enabled {
            self.set_telemetry_consent(consent);
        }
        let _transaction = self
            .persistence_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut settings = self.snapshot().settings;
        settings.share_diagnostics = enabled;
        self.apply_settings_with_telemetry_unlocked(settings, consent)?;
        Ok(self.snapshot())
    }
    fn persisted_state(
        &self,
        settings: Option<&AppSettings>,
        telemetry_consent: Option<TelemetryConsent>,
        setup: Option<&SetupState>,
    ) -> PersistedState {
        let data = self
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut paired_devices = self
            .preserved_paired_devices
            .iter()
            .filter(|preserved| {
                !data
                    .state
                    .paired_devices
                    .iter()
                    .any(|active| active.device_id == preserved.device_id)
            })
            .cloned()
            .collect::<Vec<_>>();
        paired_devices.extend(data.state.paired_devices.clone());
        PersistedState {
            schema_version: 1,
            desktop_id: Some(data.state.desktop_id.clone()),
            paired_devices,
            settings: settings
                .cloned()
                .unwrap_or_else(|| data.state.settings.clone()),
            profiles: data
                .profiles
                .iter()
                .filter(|profile| !profile.built_in)
                .cloned()
                .collect(),
            telemetry_consent: match telemetry_consent.unwrap_or(data.state.telemetry.consent) {
                TelemetryConsent::Enabled => Some(true),
                TelemetryConsent::Disabled => Some(false),
                TelemetryConsent::Undecided => None,
            },
            setup_shown: setup.unwrap_or(&data.state.setup).shown,
            setup_completed: setup.unwrap_or(&data.state.setup).completed,
        }
    }

    pub fn mark_setup_shown(&self) -> Result<AppState, String> {
        let _transaction = self
            .persistence_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let previous = {
            let mut data = self
                .shared
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let previous = data.state.setup.clone();
            data.state.setup.shown = true;
            data.state.setup.auto_open_eligible = false;
            previous
        };
        if let Err(error) = self.persist_unlocked() {
            self.shared
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .state
                .setup = previous;
            return Err(error);
        }
        Ok(self.snapshot())
    }

    pub fn apply_setup_completion(
        &self,
        settings: AppSettings,
        consent: TelemetryConsent,
    ) -> Result<AppState, String> {
        let _transaction = self
            .persistence_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let completed = SetupState {
            shown: true,
            completed: true,
            auto_open_eligible: false,
        };
        self.storage.save(&self.persisted_state(
            Some(&settings),
            Some(consent),
            Some(&completed),
        ))?;
        self.telemetry.set_consent(consent);
        let mut data = self
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        data.state.settings = settings;
        data.state.telemetry = self.telemetry.view();
        data.state.setup = completed;
        Ok(data.state.clone())
    }
}

fn restore_paired_devices(
    devices: Vec<PairedDeviceView>,
    mut load_token: impl FnMut(&str) -> Result<Option<String>, String>,
    engine: &mut ProtocolEngine,
) -> Result<Vec<PairedDeviceView>, String> {
    let restored = devices
        .into_iter()
        .map(|device| {
            let Some(token) = load_token(&device.device_id)? else {
                return Ok(None);
            };
            Ok(Some((device, token)))
        })
        .filter_map(Result::transpose)
        .collect::<Result<Vec<_>, String>>()?;
    Ok(restored
        .into_iter()
        .map(|(device, token)| {
            engine.set_paired_token(device.device_id.clone(), token);
            device
        })
        .collect())
}

pub fn snapshot(shared: &SharedModel) -> AppState {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .state
        .clone()
}
pub fn emit_state(app: &AppHandle, shared: &SharedModel) {
    let model = app.try_state::<AppModel>();
    publish_state(app, shared, model.as_deref());
}

// Tray setters and webview events can wait for the main thread. A scan tick
// there can itself need emission_lock when a timed pause expires.
fn prepare_publication(
    shared: &SharedModel,
    model: Option<&AppModel>,
) -> impl FnOnce() -> AppState + 'static {
    if let Some(model) = model {
        let _emission = model
            .emission_lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = snapshot(shared);
        let summary = model.diagnostics.observe(&current, now_ms());
        model.set_diagnostic_summary(summary);
        model.telemetry.observe(&current);
    }
    // A queued update must reflect changes made before the main thread runs it.
    let shared = shared.clone();
    move || snapshot(&shared)
}

pub(crate) fn publish_state(app: &AppHandle, shared: &SharedModel, observe: Option<&AppModel>) {
    let latest = prepare_publication(shared, observe);
    let handle = app.clone();
    if let Err(error) = app.run_on_main_thread(move || {
        let state = latest();
        crate::sync_tray_state(&handle, &state);
        if let Err(error) = handle.emit(APP_STATE_EVENT, state) {
            eprintln!("Could not publish the app state: {error}");
        }
    }) {
        eprintln!("Could not schedule the app state update: {error}");
    }
}
pub fn set_activity(shared: &SharedModel, kind: ActivityKind, message: impl Into<String>) {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .state
        .last_activity = Some(Activity {
        kind,
        message: message.into(),
    });
}
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::mpsc;
    use std::thread;

    #[test]
    fn queued_bluetooth_update_leaves_expiry_free_to_publish_and_reads_the_resumed_state() {
        let root = std::env::temp_dir().join(format!("switchify-expiry-{}", uuid::Uuid::new_v4()));
        let model = AppModel::with_storage_for_test(AppStorage::at(root.join("state.json")));
        {
            let mut data = model.shared.lock().unwrap();
            data.state.switch_keys_released = true;
            data.state.listening_resumes_at_ms = Some(now_ms());
        }
        thread::scope(|scope| {
            let (send, receive) = mpsc::channel();
            let (finish, wait) = mpsc::channel();
            let model = &model;
            scope.spawn(move || {
                model.shared.lock().unwrap().state.bluetooth = BluetoothState::Connected;
                send.send(prepare_publication(&model.shared, Some(model)))
                    .unwrap();
                wait.recv().unwrap();
            });
            let queued = receive.recv().unwrap();
            assert!(model.emission_lock.try_lock().is_ok());
            {
                let mut data = model.shared.lock().unwrap();
                data.state.switch_keys_released = false;
                data.state.listening_resumes_at_ms = None;
            }
            let resumed = prepare_publication(&model.shared, Some(model))();
            assert_eq!(queued(), resumed);
            assert!(!resumed.switch_keys_released);
            finish.send(()).unwrap();
        });
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn state_updates_use_the_promoted_event_name() {
        assert_eq!(APP_STATE_EVENT, "app-state-changed");
    }

    #[test]
    fn a_saved_update_channel_survives_a_restart() {
        let root = std::env::temp_dir().join(format!("switchify-channel-{}", uuid::Uuid::new_v4()));
        let path = root.join("state.json");
        let model = AppModel::with_storage_for_test(AppStorage::at(path.clone()));
        let settings = AppSettings {
            update_channel: Some(crate::updater::UpdateChannel::Prerelease),
            ..AppSettings::default()
        };
        model.persist_settings(&settings).unwrap();

        let restored = AppModel::with_storage_for_test(AppStorage::at(path));
        assert_eq!(
            restored.snapshot().settings.update_channel,
            Some(crate::updater::UpdateChannel::Prerelease)
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn a_saved_update_channel_this_build_does_not_know_follows_the_build() {
        let mut stored = serde_json::to_value(AppSettings::default()).unwrap();
        stored["updateChannel"] = serde_json::json!("nightly");
        stored["pointerScalePercent"] = serde_json::json!(150);
        let settings: AppSettings = serde_json::from_value(stored).unwrap();
        assert_eq!(settings.update_channel, None);
        assert_eq!(settings.pointer_scale_percent, 150);
    }

    #[test]
    fn a_saved_text_size_this_build_does_not_offer_loads_as_match_system() {
        let root =
            std::env::temp_dir().join(format!("switchify-text-size-{}", uuid::Uuid::new_v4()));
        let path = root.join("state.json");
        let model = AppModel::with_storage_for_test(AppStorage::at(path.clone()));
        let settings = AppSettings {
            text_size_percent: 250,
            ..AppSettings::default()
        };
        model.persist_settings(&settings).unwrap();

        let restored = AppModel::with_storage_for_test(AppStorage::at(path));
        assert_eq!(restored.snapshot().settings.text_size_percent, 0);
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn adopting_the_startup_choice_keeps_other_settings() {
        let root = std::env::temp_dir().join(format!("switchify-startup-{}", uuid::Uuid::new_v4()));
        let path = root.join("state.json");
        let model = AppModel::with_storage_for_test(AppStorage::at(path.clone()));
        let settings = AppSettings {
            start_with_system: false,
            pointer_scale_percent: 150,
            ..AppSettings::default()
        };
        model.persist_settings(&settings).unwrap();
        model.shared.lock().unwrap().state.settings = settings.clone();

        model.adopt_start_with_system(true).unwrap();

        let expected = AppSettings {
            start_with_system: true,
            ..settings
        };
        assert_eq!(model.snapshot().settings, expected);
        let restored = AppModel::with_storage_for_test(AppStorage::at(path));
        assert_eq!(restored.snapshot().settings, expected);
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn fresh_storage_starts_with_a_new_unpaired_identity() {
        let root = std::env::temp_dir().join(format!("switchify-fresh-{}", uuid::Uuid::new_v4()));
        let model = AppModel::with_storage(AppStorage::at(root.join("state.json")));
        let state = model.snapshot();

        assert!(uuid::Uuid::parse_str(&state.desktop_id).is_ok());
        assert!(state.paired_devices.is_empty());
        assert_eq!(state.settings, AppSettings::default());
        assert_eq!(state.telemetry.consent, TelemetryConsent::Undecided);
        assert!(!model.storage.telemetry_path().exists());
        assert_eq!(
            state.setup,
            SetupState {
                shown: false,
                completed: false,
                auto_open_eligible: true
            }
        );
        let saved = model.storage.load().unwrap();
        assert_eq!(saved.desktop_id.as_deref(), Some(state.desktop_id.as_str()));
        assert!(saved.paired_devices.is_empty());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn setup_dismissal_and_completion_persist() {
        let root = std::env::temp_dir().join(format!("switchify-setup-{}", Uuid::new_v4()));
        let path = root.join("state.json");
        let model = AppModel::with_storage_for_test(AppStorage::at(path.clone()));
        assert!(model.mark_setup_shown().unwrap().setup.shown);

        let dismissed = AppModel::with_storage_for_test(AppStorage::at(path.clone()));
        assert!(dismissed.snapshot().setup.shown);
        assert!(!dismissed.snapshot().setup.completed);
        let chosen_settings = AppSettings {
            start_with_system: true,
            ..AppSettings::default()
        };
        assert!(
            dismissed
                .apply_setup_completion(chosen_settings.clone(), TelemetryConsent::Disabled)
                .unwrap()
                .setup
                .completed
        );
        let completed = AppModel::with_storage_for_test(AppStorage::at(path));
        assert!(completed.snapshot().setup.completed);
        assert_eq!(completed.snapshot().settings, chosen_settings);
        assert_eq!(
            completed.snapshot().telemetry.consent,
            TelemetryConsent::Disabled
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn setup_completion_does_not_change_memory_when_the_atomic_save_fails() {
        let root = std::env::temp_dir().join(format!("switchify-setup-fail-{}", Uuid::new_v4()));
        let state_path = root.join("state.json");
        let model = AppModel::with_storage_for_test(AppStorage::at(state_path.clone()));
        model
            .shared
            .lock()
            .unwrap()
            .state
            .paired_devices
            .push(PairedDeviceView {
                device_id: "phone-1".into(),
                device_name: "Pixel".into(),
                paired_at: 1,
                last_seen_at: None,
            });
        fs::remove_file(&state_path).unwrap();
        fs::create_dir(&state_path).unwrap();
        let chosen = AppSettings {
            start_with_system: true,
            ..AppSettings::default()
        };

        assert!(model
            .apply_setup_completion(chosen, TelemetryConsent::Disabled)
            .is_err());
        let state = model.snapshot();
        assert_eq!(state.settings, AppSettings::default());
        assert!(!state.setup.completed);
        assert_eq!(state.telemetry.consent, TelemetryConsent::Undecided);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn authenticated_connections_persist_time_and_refresh_the_remote_name() {
        let root =
            std::env::temp_dir().join(format!("switchify-last-connection-{}", Uuid::new_v4()));
        let state_path = root.join("state.json");
        let model = AppModel::with_storage_for_test(AppStorage::at(state_path.clone()));
        let device_id = format!("remote-{}", Uuid::new_v4());
        {
            let mut data = model.shared.lock().unwrap();
            data.state.paired_devices.push(PairedDeviceView {
                device_id: device_id.clone(),
                device_name: "Old name".into(),
                paired_at: 1,
                last_seen_at: None,
            });
            data.state.connected_device_name = Some("Old name".into());
        }
        model.persist().unwrap();

        assert!(model
            .record_authenticated_connection(&device_id, Some("Kitchen Remote"), 42, 1)
            .unwrap());
        let state = model.snapshot();
        assert_eq!(state.paired_devices[0].device_name, "Kitchen Remote");
        assert_eq!(state.paired_devices[0].last_seen_at, Some(42));
        assert_eq!(
            state.connected_device_name.as_deref(),
            Some("Kitchen Remote")
        );

        assert!(model
            .record_authenticated_connection(&device_id, None, 99, 2)
            .unwrap());
        let state = model.snapshot();
        assert_eq!(state.paired_devices[0].device_name, "Kitchen Remote");
        assert_eq!(state.paired_devices[0].last_seen_at, Some(99));
        assert!(!model
            .record_authenticated_connection("missing", None, 100, 3)
            .unwrap());

        model
            .storage
            .save_pairing_token(&device_id, "test-token")
            .unwrap();
        let restored = AppModel::with_storage_for_test(AppStorage::at(state_path));
        let restored_device = &restored.snapshot().paired_devices[0];
        assert_eq!(restored_device.device_name, "Kitchen Remote");
        assert_eq!(restored_device.last_seen_at, Some(99));
        restored.storage.delete_pairing_token(&device_id).unwrap();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn authenticated_connection_stays_unchanged_when_persistence_fails() {
        let root =
            std::env::temp_dir().join(format!("switchify-last-connection-fail-{}", Uuid::new_v4()));
        let state_path = root.join("state.json");
        let model = AppModel::with_storage_for_test(AppStorage::at(state_path.clone()));
        {
            let mut data = model.shared.lock().unwrap();
            data.state.paired_devices.push(PairedDeviceView {
                device_id: "remote-1".into(),
                device_name: "Old name".into(),
                paired_at: 1,
                last_seen_at: Some(7),
            });
            data.state.connected_device_name = Some("Old name".into());
        }
        model.persist().unwrap();
        fs::remove_file(&state_path).unwrap();
        fs::create_dir(&state_path).unwrap();

        assert!(model
            .record_authenticated_connection("remote-1", Some("New name"), 42, 1)
            .is_err());
        let state = model.snapshot();
        assert_eq!(state.paired_devices[0].device_name, "Old name");
        assert_eq!(state.paired_devices[0].last_seen_at, Some(7));
        assert_eq!(state.connected_device_name.as_deref(), Some("Old name"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn stale_authenticated_connection_cannot_replace_newer_metadata() {
        let root =
            std::env::temp_dir().join(format!("switchify-stale-connection-{}", Uuid::new_v4()));
        let state_path = root.join("state.json");
        let model = Arc::new(AppModel::with_storage_for_test(AppStorage::at(state_path)));
        {
            let mut data = model.shared.lock().unwrap();
            data.state.paired_devices.push(PairedDeviceView {
                device_id: "remote-1".into(),
                device_name: "Original name".into(),
                paired_at: 1,
                last_seen_at: None,
            });
        }
        model.persist().unwrap();

        let (parsed_tx, parsed_rx) = mpsc::channel();
        let (continue_tx, continue_rx) = mpsc::channel();
        let older_model = model.clone();
        let older = thread::spawn(move || {
            parsed_tx.send(()).unwrap();
            continue_rx.recv().unwrap();
            older_model.record_authenticated_connection("remote-1", Some("Stale name"), 42, 1)
        });

        parsed_rx.recv().unwrap();
        assert!(model
            .record_authenticated_connection("remote-1", Some("Current name"), 99, 2)
            .unwrap());
        continue_tx.send(()).unwrap();
        assert!(older.join().unwrap().unwrap());

        let state = model.snapshot();
        assert_eq!(state.paired_devices[0].device_name, "Current name");
        assert_eq!(state.paired_devices[0].last_seen_at, Some(99));
        let stored = model.storage.load().unwrap();
        assert_eq!(stored.paired_devices[0].device_name, "Current name");
        assert_eq!(stored.paired_devices[0].last_seen_at, Some(99));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn legacy_true_setting_becomes_explicit_opt_in_but_false_stays_undecided() {
        let root = std::env::temp_dir().join(format!("switchify-consent-{}", uuid::Uuid::new_v4()));
        let storage = AppStorage::at(root.join("state.json"));
        let mut saved = PersistedState::default();
        saved.settings.share_diagnostics = true;
        storage.save(&saved).unwrap();

        let model = AppModel::with_storage(storage);
        assert_eq!(
            model.snapshot().telemetry.consent,
            TelemetryConsent::Enabled
        );
        assert!(model.storage.telemetry_path().exists());

        let settings = AppSettings::default();
        model.set_telemetry_consent(TelemetryConsent::Disabled);
        model
            .apply_settings_with_telemetry(settings, TelemetryConsent::Disabled)
            .unwrap();
        assert!(!model.storage.telemetry_path().exists());
        let reloaded = AppModel::with_storage(AppStorage::at(root.join("state.json")));
        assert_eq!(
            reloaded.snapshot().telemetry.consent,
            TelemetryConsent::Disabled
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn paired_devices_without_accessible_tokens_are_removed_at_startup() {
        let available = PairedDeviceView {
            device_id: "available".into(),
            device_name: "Available phone".into(),
            paired_at: 1,
            last_seen_at: None,
        };
        let legacy = PairedDeviceView {
            device_id: "legacy".into(),
            device_name: "Legacy phone".into(),
            paired_at: 2,
            last_seen_at: None,
        };
        let mut engine = ProtocolEngine::new("desktop".into());
        let devices = restore_paired_devices(
            vec![available.clone(), legacy],
            |device_id| Ok((device_id == "available").then(|| "token".into())),
            &mut engine,
        )
        .unwrap();

        assert_eq!(devices, vec![available]);
        assert_eq!(engine.token_for("available"), Some("token"));
        assert_eq!(engine.token_for("legacy"), None);
    }

    #[test]
    fn pairing_restoration_is_transactional_when_storage_fails() {
        let first = PairedDeviceView {
            device_id: "first".into(),
            device_name: "First phone".into(),
            paired_at: 1,
            last_seen_at: None,
        };
        let second = PairedDeviceView {
            device_id: "second".into(),
            device_name: "Second phone".into(),
            paired_at: 2,
            last_seen_at: None,
        };
        let mut engine = ProtocolEngine::new("desktop".into());
        let result = restore_paired_devices(
            vec![first, second],
            |device_id| {
                if device_id == "first" {
                    Ok(Some("token".into()))
                } else {
                    Err("unreadable token store".into())
                }
            },
            &mut engine,
        );

        assert_eq!(result.unwrap_err(), "unreadable token store");
        assert_eq!(engine.token_for("first"), None);
        assert_eq!(engine.token_for("second"), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn startup_storage_failure_preserves_persisted_pairing_metadata() {
        let root = std::env::temp_dir().join(format!(
            "switchify-startup-pairing-error-{}",
            uuid::Uuid::new_v4()
        ));
        let state_path = root.join("state.json");
        let storage = AppStorage::at(state_path);
        let saved = PersistedState {
            paired_devices: vec![PairedDeviceView {
                device_id: "android-1".into(),
                device_name: "Android phone".into(),
                paired_at: 1,
                last_seen_at: None,
            }],
            ..PersistedState::default()
        };
        storage.save(&saved).unwrap();
        fs::write(root.join("pairing-tokens.json"), "not json").unwrap();

        let model = AppModel::with_storage(storage);

        assert!(model.snapshot().paired_devices.is_empty());
        assert!(!model.snapshot().setup.auto_open_eligible);
        model.persist_settings(&AppSettings::default()).unwrap();
        assert_eq!(model.storage.load().unwrap().paired_devices.len(), 1);

        model
            .shared
            .lock()
            .unwrap()
            .state
            .paired_devices
            .push(PairedDeviceView {
                device_id: "android-1".into(),
                device_name: "Re-paired phone".into(),
                paired_at: 2,
                last_seen_at: None,
            });
        model.persist().unwrap();
        let repaired = model.storage.load().unwrap();
        assert_eq!(repaired.paired_devices.len(), 1);
        assert_eq!(repaired.paired_devices[0].device_name, "Re-paired phone");
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn settings_reject_unsafe_values() {
        let value = AppSettings {
            pointer_scale_percent: 101,
            ..AppSettings::default()
        };
        assert!(value.normalized().is_err());
    }
    #[test]
    fn text_sizes_this_build_does_not_offer_match_the_system() {
        let normalized = |text_size_percent| {
            AppSettings {
                text_size_percent,
                ..AppSettings::default()
            }
            .normalized()
            .unwrap()
            .text_size_percent
        };
        for offered in [0, 100, 125, 150, 175, 200] {
            assert_eq!(normalized(offered), offered);
        }
        for unknown in [50, 120, 225, 300] {
            assert_eq!(normalized(unknown), 0);
        }
    }
    #[test]
    fn pointer_speed_normalization_rounds_and_clamps_to_supported_steps() {
        assert_eq!(normalize_pointer_scale_percent(1.0), Ok(5));
        assert_eq!(normalize_pointer_scale_percent(122.0), Ok(120));
        assert_eq!(normalize_pointer_scale_percent(123.0), Ok(125));
        assert_eq!(normalize_pointer_scale_percent(500.0), Ok(500));
        assert_eq!(normalize_pointer_scale_percent(2000.0), Ok(1350));
        assert!(normalize_pointer_scale_percent(0.0).is_err());
        assert!(normalize_pointer_scale_percent(f64::NAN).is_err());
    }
    #[test]
    fn pointer_speed_settings_keep_old_values_and_accept_the_new_maximum() {
        for speed in [5, 100, 225, 1350] {
            let settings = AppSettings {
                pointer_scale_percent: speed,
                ..AppSettings::default()
            };
            assert_eq!(settings.normalized().unwrap().pointer_scale_percent, speed);
        }
    }
    #[test]
    fn pointer_speed_transaction_preserves_a_serialized_settings_change() {
        let root = std::env::temp_dir().join(format!(
            "switchify-pointer-settings-race-{}",
            uuid::Uuid::new_v4()
        ));
        let state_path = root.join("state.json");
        let model = Arc::new(AppModel::with_storage_for_test(AppStorage::at(
            state_path.clone(),
        )));
        let transaction = model.persistence_lock.lock().unwrap();
        let (started_tx, started_rx) = mpsc::channel();
        let pointer_model = model.clone();
        let pointer_thread = thread::spawn(move || {
            started_tx.send(()).unwrap();
            pointer_model.apply_pointer_scale_percent(150)
        });
        started_rx.recv().unwrap();

        let mut desktop_settings = model.snapshot().settings;
        desktop_settings.cursor_crosshairs = true;
        model
            .persist_settings_unlocked(&desktop_settings, None)
            .unwrap();
        model.shared.lock().unwrap().state.settings = desktop_settings;
        drop(transaction);
        pointer_thread.join().unwrap().unwrap();

        let state = model.snapshot();
        assert_eq!(state.settings.pointer_scale_percent, 150);
        assert!(state.settings.cursor_crosshairs);
        let restored = AppModel::with_storage_for_test(AppStorage::at(state_path));
        assert_eq!(restored.snapshot().settings, state.settings);
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn the_blocks_tile_flips_and_persists_only_the_mouse_movement() {
        use crate::mouse_repeat::{BlockSize, MouseMovement};
        let root =
            std::env::temp_dir().join(format!("switchify-mouse-movement-{}", uuid::Uuid::new_v4()));
        let state_path = root.join("state.json");
        let model = AppModel::with_storage_for_test(AppStorage::at(state_path.clone()));
        let mut settings = model.snapshot().settings;
        settings.mouse_block_size = BlockSize::Large;
        settings.cursor_crosshairs = true;
        let consent = model.snapshot().telemetry.consent;
        model
            .apply_settings_with_telemetry(settings.clone(), consent)
            .unwrap();

        assert_eq!(model.toggle_mouse_movement(), Ok(MouseMovement::Blocks));
        let restored = AppModel::with_storage_for_test(AppStorage::at(state_path.clone()));
        let saved = restored.snapshot().settings;
        assert_eq!(saved.mouse_movement, MouseMovement::Blocks);
        assert_eq!(
            saved,
            AppSettings {
                mouse_movement: MouseMovement::Blocks,
                ..settings.clone()
            }
        );

        assert_eq!(model.toggle_mouse_movement(), Ok(MouseMovement::Smooth));
        let restored = AppModel::with_storage_for_test(AppStorage::at(state_path));
        assert_eq!(restored.snapshot().settings, settings);
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn telemetry_opt_in_and_pointer_speed_remain_durable_when_concurrent() {
        let root = std::env::temp_dir().join(format!(
            "switchify-telemetry-pointer-race-{}",
            uuid::Uuid::new_v4()
        ));
        let state_path = root.join("state.json");
        let model = Arc::new(AppModel::with_storage_for_test(AppStorage::at(
            state_path.clone(),
        )));
        let transaction = model.persistence_lock.lock().unwrap();
        let (started_tx, started_rx) = mpsc::channel();

        let telemetry_model = model.clone();
        let telemetry_started = started_tx.clone();
        let telemetry_thread = thread::spawn(move || {
            telemetry_started.send(()).unwrap();
            telemetry_model.apply_telemetry_choice(true)
        });
        let pointer_model = model.clone();
        let pointer_thread = thread::spawn(move || {
            started_tx.send(()).unwrap();
            pointer_model.apply_pointer_scale_percent(150)
        });
        started_rx.recv().unwrap();
        started_rx.recv().unwrap();
        drop(transaction);

        telemetry_thread.join().unwrap().unwrap();
        pointer_thread.join().unwrap().unwrap();

        let state = model.snapshot();
        assert!(state.settings.share_diagnostics);
        assert_eq!(state.settings.pointer_scale_percent, 150);
        assert_eq!(state.telemetry.consent, TelemetryConsent::Enabled);
        let restored = AppModel::with_storage_for_test(AppStorage::at(state_path));
        assert!(restored.snapshot().settings.share_diagnostics);
        assert_eq!(restored.snapshot().settings.pointer_scale_percent, 150);
        assert_eq!(
            restored.snapshot().telemetry.consent,
            TelemetryConsent::Enabled
        );
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn settings_written_before_key_repeat_still_load_with_defaults() {
        // A settings blob exactly as shipped before key repeat existed. It must
        // keep deserializing, and the new fields must take their defaults rather
        // than failing the load and resetting every other preference.
        let stored = serde_json::json!({
            "startWithSystem": true,
            "pointerScalePercent": 150,
            "mouseRepeatEnabled": true,
            "moveRepeatIntervalMs": 500,
            "scrollRepeatIntervalMs": 100,
            "mouseRepeatAccelerationDurationMs": 2000,
            "dwellClickEnabled": true,
            "dwellClickDelayMs": 1500,
            "cursorOverlayEnabled": true,
            "cursorOverlaySize": "large",
            "cursorOverlayColor": "blue",
            "cursorOverlayVisibility": "whileControlling",
            "cursorCrosshairs": true,
            "shareDiagnostics": true
        });
        let settings: AppSettings = serde_json::from_value(stored).unwrap();

        assert!(settings.key_repeat_enabled);
        assert_eq!(settings.key_repeat_interval_ms, 250);
        assert_eq!(settings.key_repeat_initial_delay_ms, 500);
        assert!(settings.auto_approve_account_devices);
        assert!(settings.sync_switches);
        assert_eq!(settings.text_size_percent, 0);
        assert_eq!(settings.update_channel, None);

        // Everything that was stored survives untouched.
        assert_eq!(settings.pointer_scale_percent, 150);
        assert_eq!(settings.move_repeat_interval_ms, 500);
        assert_eq!(settings.scroll_repeat_interval_ms, 100);
        assert_eq!(settings.cursor_overlay_size, "large");
        assert!(settings.clone().normalized().is_ok());
    }

    #[test]
    fn settings_reject_invalid_key_repeat_cadence() {
        for interval in [0, 50, 125, 1050, 2000] {
            let value = AppSettings {
                key_repeat_interval_ms: interval,
                ..AppSettings::default()
            };
            assert!(value.normalized().is_err(), "interval {interval}");
        }
        for delay in [25, 410, 2050] {
            let value = AppSettings {
                key_repeat_initial_delay_ms: delay,
                ..AppSettings::default()
            };
            assert!(value.normalized().is_err(), "delay {delay}");
        }
        for interval in [100, 150, 250, 500, 1000] {
            let value = AppSettings {
                key_repeat_interval_ms: interval,
                ..AppSettings::default()
            };
            assert!(value.normalized().is_ok(), "interval {interval}");
        }
        // Zero is a valid initial delay: it means repeat straight away.
        for delay in [0, 250, 500, 1000] {
            let value = AppSettings {
                key_repeat_initial_delay_ms: delay,
                ..AppSettings::default()
            };
            assert!(value.normalized().is_ok(), "delay {delay}");
        }
    }

    #[test]
    fn settings_reject_unknown_overlay_visibility() {
        let value = AppSettings {
            cursor_overlay_visibility: "always".into(),
            ..AppSettings::default()
        };
        assert!(value.normalized().is_err());
    }
    #[test]
    fn settings_reject_unknown_repeat_acceleration() {
        for acceleration in [50, 750, 3100] {
            let value = AppSettings {
                mouse_repeat_acceleration_duration_ms: acceleration,
                ..AppSettings::default()
            };
            assert!(value.normalized().is_err(), "acceleration {acceleration}");
        }
        for acceleration in [0, 300, 500, 1000, 2000, 3000] {
            let value = AppSettings {
                mouse_repeat_acceleration_duration_ms: acceleration,
                ..AppSettings::default()
            };
            assert!(value.normalized().is_ok(), "acceleration {acceleration}");
        }
    }
    #[test]
    fn mouse_repeat_intervals_step_by_a_twentieth_of_a_second() {
        for interval in [50, 125, 2050] {
            let move_value = AppSettings {
                move_repeat_interval_ms: interval,
                ..AppSettings::default()
            };
            assert!(move_value.normalized().is_err(), "move {interval}");
            let scroll_value = AppSettings {
                scroll_repeat_interval_ms: interval,
                ..AppSettings::default()
            };
            assert!(scroll_value.normalized().is_err(), "scroll {interval}");
        }
        for interval in [100, 150, 250, 500, 1000, 1750, 2000] {
            let value = AppSettings {
                move_repeat_interval_ms: interval,
                scroll_repeat_interval_ms: interval,
                ..AppSettings::default()
            };
            assert!(value.normalized().is_ok(), "interval {interval}");
        }
    }
    #[test]
    fn dwell_click_defaults_are_safe_and_delays_are_bounded() {
        let defaults = AppSettings::default();
        assert!(!defaults.dwell_click_enabled);
        assert_eq!(defaults.dwell_click_delay_ms, 1000);
        for delay in [500, 1000, 1500, 2000, 3000, 4000, 5000, 6000, 7000, 8000] {
            assert!(AppSettings {
                dwell_click_delay_ms: delay,
                ..AppSettings::default()
            }
            .normalized()
            .is_ok());
        }
        for delay in [0, 499, 750, 3001, 8001, u32::MAX] {
            assert!(AppSettings {
                dwell_click_delay_ms: delay,
                ..AppSettings::default()
            }
            .normalized()
            .is_err());
        }
    }
}
