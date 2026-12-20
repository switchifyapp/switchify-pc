mod account;
mod ble_lifecycle;
mod builtin_panels;
mod cli_install;
mod custom_panels;
mod diagnostics;
mod dictation;
mod display_navigation;
mod dwell;
#[cfg(target_os = "windows")]
mod grid3;
mod input;
#[cfg(target_os = "windows")]
mod layered_window;
mod licence_activation;
pub mod licence_key;
pub mod licence_lease;
mod licensing;
mod outside_changes;
mod panel_cli;
mod panel_extras;
mod panel_files;
use licensing::{
    check_licence, paste_licence, redeem_licence, remove_licence, set_licence_recovery,
    transfer_licence,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod control_session;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod desktop_dispatch;
mod key_press;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_overlay_window;
#[cfg(target_os = "macos")]
mod macos_point_click;
#[cfg(target_os = "macos")]
mod macos_relaunch;
mod modifier_overlay;
mod mouse_repeat;
mod overlay;
mod panel_actions;
mod panel_position;
mod panel_theme;
mod panel_transfer;
use panel_transfer::{
    cancel_panel_transfer, confirm_panel_import, panel_file_pending, review_panel_export,
    review_panel_import, save_panel_export,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod phone_messages;
mod point_scan;
mod point_scan_activation;
mod point_scan_runtime;
mod point_workflow;
mod pointer_speed;
mod portable_settings;
mod power;
mod prediction;
mod protocol;
mod remote_scan;
mod scan_executor;
mod scan_host;
mod scan_items;
mod scan_keyboard;
mod scan_menu;
mod scan_menu_bar;
mod scan_mouse;
mod scan_panel;
mod scan_preferences;
mod scan_radar;
mod scan_sketch;
mod scan_sound;
mod scan_tile;
mod scan_tree;
mod scanning;
mod scanning_runtime;
#[cfg(test)]
mod settings_contract;
mod settings_sync;
mod state;
mod storage;
mod switch_gestures;
mod switch_input;
mod switch_practice;
mod switch_runtime;
mod switches;
mod telemetry;
mod text_size;
mod timing;
mod tray_icon;
mod updater;
mod window_placement;
#[cfg(target_os = "windows")]
mod windows_installer_launch;
#[cfg(target_os = "windows")]
mod windows_power;
#[cfg(target_os = "windows")]
mod windows_runtime;
#[cfg(target_os = "windows")]
mod windows_security;
#[cfg(target_os = "windows")]
mod windows_startup;
#[cfg(target_os = "windows")]
mod windows_worker_launch;

use protocol::{PairingIntent, PAIRING_EXPIRED, PAIRING_NOT_PENDING};
use state::{
    snapshot, ActivityKind, AppModel, AppSettings, AppState, PairedDeviceView, SwitchProfile,
};
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
#[cfg(target_os = "windows")]
use tauri::tray::{MouseButton, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State};
#[cfg(not(target_os = "windows"))]
use tauri_plugin_autostart::ManagerExt as AutostartManagerExt;
use tauri_plugin_updater::UpdaterExt;
use telemetry::TelemetryConsent;
use updater::{
    download_with_cancel, DownloadResult, Operation as UpdateOperation, ProgressCounter,
    ProgressThrottle, RetryAction, UpdateArtifact, UpdateManager, UpdateView,
};

#[tauri::command]
fn get_app_state(model: State<'_, AppModel>) -> AppState {
    model.snapshot()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProfileExitAction {
    Hide,
    Quit,
}

impl ProfileExitAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Hide => "hide",
            Self::Quit => "quit",
        }
    }
}

#[derive(Default)]
struct PendingProfileExit(Mutex<Option<ProfileExitAction>>);

impl PendingProfileExit {
    fn begin(&self, action: ProfileExitAction) -> bool {
        let mut pending = self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if pending.is_some() {
            return false;
        }
        *pending = Some(action);
        true
    }

    fn take(&self) -> Option<ProfileExitAction> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }

    fn cancel(&self) {
        self.take();
    }
}

fn request_profile_exit(app: &AppHandle, action: ProfileExitAction) {
    if !app.state::<PendingProfileExit>().begin(action) {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.emit("profile-exit-requested", action.as_str());
    }
}

const NAVIGATE_REQUESTED_EVENT: &str = "navigate-requested";

const TRAY_ID: &str = "switchify";

fn set_tray_visible(app: &AppHandle, visible: bool) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_visible(visible);
    }
}

fn show_tray_menu_on_left_click() -> bool {
    cfg!(target_os = "macos")
}

#[derive(Default)]
struct PendingNavigation(Mutex<Option<String>>);

impl PendingNavigation {
    fn set(&self, destination: &str) {
        *self
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(destination.to_owned());
    }

    fn take(&self) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take()
    }
}

pub(crate) fn show_main_window(app: &AppHandle, destination: Option<&str>) {
    // Trying a panel hides the app on macOS; the Switchify tile brings it back.
    #[cfg(target_os = "macos")]
    let _ = app.show();
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        if let Some(destination) = destination {
            app.state::<PendingNavigation>().set(destination);
            let _ = window.emit(NAVIGATE_REQUESTED_EVENT, destination);
        }
    }
}

#[tauri::command]
fn take_navigation_request(pending: State<'_, PendingNavigation>) -> Option<String> {
    pending.take()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct TraySnapshot {
    status: String,
    can_disconnect: bool,
    /// The release item names the action it will take next.
    release_label: String,
}

const RELEASE_SWITCH_KEYS_LABEL: &str = "Pause listening";
const RESUME_SWITCH_KEYS_LABEL: &str = "Resume listening";

impl TraySnapshot {
    fn from_state(state: &AppState) -> Self {
        let status = if let Some(device) = &state.connected_device_name {
            format!("Status: Connected to {device}")
        } else {
            let label = match state.bluetooth {
                state::BluetoothState::Initializing => "Starting Bluetooth",
                state::BluetoothState::Advertising => "Ready to connect",
                state::BluetoothState::Connected => "Device connected",
                state::BluetoothState::PoweredOff => "Bluetooth is off",
                state::BluetoothState::Unauthorized => "Bluetooth permission required",
                #[cfg(target_os = "windows")]
                state::BluetoothState::Conflict => "Another Switchify PC is running",
                state::BluetoothState::Unsupported => "Bluetooth unavailable",
                state::BluetoothState::Error => "Bluetooth error",
            };
            format!("Status: {label}")
        };
        let status = if state.licence.configured {
            format!("{} · {}", status, state.licence.message)
        } else {
            status
        };
        Self {
            status,
            can_disconnect: state.connected_device_name.is_some()
                || state.bluetooth == state::BluetoothState::Connected,
            release_label: if state.switch_keys_released {
                RESUME_SWITCH_KEYS_LABEL
            } else {
                RELEASE_SWITCH_KEYS_LABEL
            }
            .into(),
        }
    }
}

/// What the native tray menu is known to show. A field is recorded only after
/// its setter succeeds, so a failed call is retried on the next sync while
/// unchanged values leave the native menu alone.
#[derive(Debug, Default, PartialEq, Eq)]
struct TrayShown {
    status: Option<String>,
    can_disconnect: Option<bool>,
    release_label: Option<String>,
}

#[derive(Default)]
struct TrayCache(Mutex<TrayShown>);

impl TrayCache {
    fn shown(&self) -> std::sync::MutexGuard<'_, TrayShown> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // The lock is not held across the setters: native menu calls may
    // dispatch to the main thread.
    fn apply<E>(
        &self,
        next: TraySnapshot,
        set_status: impl FnOnce(&str) -> Result<(), E>,
        set_can_disconnect: impl FnOnce(bool) -> Result<(), E>,
        set_release_label: impl FnOnce(&str) -> Result<(), E>,
    ) {
        let (status_changed, can_disconnect_changed, release_label_changed) = {
            let shown = self.shown();
            (
                shown.status.as_deref() != Some(next.status.as_str()),
                shown.can_disconnect != Some(next.can_disconnect),
                shown.release_label.as_deref() != Some(next.release_label.as_str()),
            )
        };
        if status_changed && set_status(&next.status).is_ok() {
            self.shown().status = Some(next.status);
        }
        if can_disconnect_changed && set_can_disconnect(next.can_disconnect).is_ok() {
            self.shown().can_disconnect = Some(next.can_disconnect);
        }
        if release_label_changed && set_release_label(&next.release_label).is_ok() {
            self.shown().release_label = Some(next.release_label);
        }
    }
}

struct TrayController {
    status: MenuItem<tauri::Wry>,
    disconnect: MenuItem<tauri::Wry>,
    release: MenuItem<tauri::Wry>,
    cache: TrayCache,
}

impl TrayController {
    fn sync(&self, state: &AppState) {
        self.cache.apply(
            TraySnapshot::from_state(state),
            |status| self.status.set_text(status),
            |can_disconnect| self.disconnect.set_enabled(can_disconnect),
            |label| self.release.set_text(label),
        );
    }
}

/// Hands the switch keys back to other applications, or takes them again.
/// Local scanning stops at once and stays off until resumed; the flag lives
/// for this run only. The tray item and Home both call this.
fn set_switch_keys_released_inner(app: &AppHandle, model: &AppModel, released: bool) -> AppState {
    scanning_runtime::set_switch_keys_released(app, released);
    {
        let mut data = model
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        data.state.switch_keys_released = released;
    }
    state::set_activity(
        &model.shared,
        ActivityKind::Info,
        if released {
            "Listening paused. Your switch keys work as normal keys until you resume."
        } else {
            "Listening resumed."
        },
    );
    state::emit_state(app, &model.shared);
    model.snapshot()
}

#[tauri::command]
fn set_switch_keys_released(
    app: AppHandle,
    model: State<'_, AppModel>,
    released: bool,
) -> Result<AppState, String> {
    Ok(set_switch_keys_released_inner(&app, &model, released))
}

pub(crate) fn sync_tray_state(app: &AppHandle, state: &AppState) {
    if let Some(tray) = app.try_state::<TrayController>() {
        tray.sync(state);
    }
}

fn finish_app_exit(app: &AppHandle) {
    scanning_runtime::halt(app);
    app.state::<switch_runtime::Controller>().shutdown();
    app.state::<dwell::DwellController>().cancel(app);
    let model = app.state::<AppModel>();
    let _ = platform_disconnect_all(app, &model.shared);
    app.state::<overlay::CursorOverlay>().end_session();
    app.state::<modifier_overlay::ModifierOverlay>()
        .end_session();
    platform_shutdown(app, &model.shared);
    app.exit(0);
}

#[tauri::command]
fn complete_profile_exit(
    app: AppHandle,
    pending: State<'_, PendingProfileExit>,
) -> Result<(), String> {
    match pending
        .take()
        .ok_or_else(|| "No window action is pending.".to_string())?
    {
        ProfileExitAction::Hide => {
            // Hiding does not report a focus change on every platform, so
            // release learning and typing here rather than rely on one.
            app.state::<switch_runtime::Controller>().focus_lost(&app);
            app.get_webview_window("main")
                .ok_or_else(|| "The main window is unavailable.".to_string())?
                .hide()
                .map_err(|error| error.to_string())
        }
        ProfileExitAction::Quit => {
            finish_app_exit(&app);
            Ok(())
        }
    }
}

#[tauri::command]
fn cancel_profile_exit(pending: State<'_, PendingProfileExit>) {
    pending.cancel();
}

async fn on_main_thread<T, F>(app: AppHandle, operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = sender.send(operation());
    })
    .map_err(|error| error.to_string())?;
    receiver
        .await
        .map_err(|_| "The main-thread operation was cancelled.".to_string())?
}

#[tauri::command]
async fn check_accessibility(
    app: AppHandle,
    model: State<'_, AppModel>,
    prompt: bool,
) -> Result<AppState, String> {
    let shared = model.shared.clone();
    let operation_app = app.clone();
    on_main_thread(app, move || {
        platform_check_accessibility(&operation_app, &shared, prompt)?;
        Ok(snapshot(&shared))
    })
    .await
}

#[tauri::command]
async fn approve_pairing(
    app: AppHandle,
    model: State<'_, AppModel>,
    request_id: String,
) -> Result<AppState, String> {
    approve_pending_pairing(app, request_id, None).await?;
    Ok(model.snapshot())
}

/// Approves a pending request and saves its token. Manual and account
/// approval share this so both pair a device identically. Account approval
/// passes the intent it consumed, and only approves if the request still
/// matches it and the setting is still on when approval happens. Returns the
/// device's name.
async fn approve_pending_pairing(
    app: AppHandle,
    request_id: String,
    expected: Option<PairingIntent>,
) -> Result<String, String> {
    let model = app.state::<AppModel>();
    let pending = model
        .snapshot()
        .pending_pairings
        .into_iter()
        .find(|pending| pending.request_id == request_id)
        .ok_or_else(|| PAIRING_NOT_PENDING.to_string())?;
    let shared = model.shared.clone();
    let operation_app = app.clone();
    on_main_thread(app.clone(), move || {
        if let Some(expected) = expected {
            let data = shared
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if account_pairing_intent(&data, &request_id, state::now_ms()) != Some(expected) {
                return Err(PAIRING_NOT_PENDING.to_string());
            }
        }
        platform_approve_pairing(&operation_app, &shared, &request_id)
    })
    .await?;
    let token = {
        let data = model
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        data.engine
            .token_for(&pending.device_id)
            .ok_or_else(|| "Pairing token was not created.".to_string())?
            .to_owned()
    };
    model
        .storage
        .save_pairing_token(&pending.device_id, &token)?;
    {
        let mut data = model
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        data.state
            .paired_devices
            .retain(|device| device.device_id != pending.device_id);
        data.state.paired_devices.push(PairedDeviceView {
            device_id: pending.device_id,
            device_name: pending.device_name.clone(),
            paired_at: state::now_ms(),
            last_seen_at: None,
        });
    }
    model.persist()?;
    Ok(pending.device_name)
}

/// What a pending request must match to be approved through the account:
/// `None` when the setting is off or the request is not pending.
fn account_pairing_intent(
    data: &state::ModelData,
    request_id: &str,
    now_ms: i64,
) -> Option<PairingIntent> {
    if !data.state.settings.auto_approve_account_devices {
        return None;
    }
    data.engine.pairing_intent(request_id, now_ms)
}

/// Approves a new pairing request without the prompt when this install is
/// signed in with the setting on and a phone on the same account recorded a
/// matching intent. Otherwise the prompt stays for manual approval, which also
/// remains available while the check runs.
pub(crate) fn spawn_account_pairing(
    app: &AppHandle,
    shared: &state::SharedModel,
    request_id: String,
) {
    let intent = account_pairing_intent(
        &shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
        &request_id,
        state::now_ms(),
    );
    let Some(intent) = intent else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let account = app.state::<account::Account>();
        let was_signed_in = account.current_view().await.signed_in;
        if !account.consume_pairing_intent(&intent).await {
            // A rejected session refresh signs this install out; show it.
            let view = account.current_view().await;
            if was_signed_in && !view.signed_in {
                account::emit(&app, &view);
            }
            return;
        }
        let model = app.state::<AppModel>();
        match approve_pending_pairing(app.clone(), request_id, Some(intent)).await {
            Ok(device_name) => state::set_activity(
                &model.shared,
                ActivityKind::Success,
                format!(
                    "Paired {device_name} automatically because it is signed into your account."
                ),
            ),
            // Answered, expired, replaced or switched off during the check.
            Err(error) if error == PAIRING_NOT_PENDING || error == PAIRING_EXPIRED => return,
            Err(_) => state::set_activity(
                &model.shared,
                ActivityKind::Error,
                "Automatic pairing did not finish. Pair the phone again.",
            ),
        }
        state::emit_state(&app, &model.shared);
    });
}

#[tauri::command]
async fn reject_pairing(
    app: AppHandle,
    model: State<'_, AppModel>,
    request_id: String,
) -> Result<AppState, String> {
    let shared = model.shared.clone();
    let operation_app = app.clone();
    on_main_thread(app, move || {
        platform_reject_pairing(&operation_app, &shared, &request_id)
    })
    .await?;
    Ok(model.snapshot())
}

#[tauri::command]
async fn disconnect_all(app: AppHandle) -> Result<AppState, String> {
    disconnect_all_on_main_thread(app).await
}

async fn disconnect_all_on_main_thread(app: AppHandle) -> Result<AppState, String> {
    let shared = app.state::<AppModel>().shared.clone();
    let operation_app = app.clone();
    on_main_thread(app.clone(), move || {
        platform_disconnect_all(&operation_app, &shared)
    })
    .await?;

    let model = app.state::<AppModel>();
    let overlay = app.state::<overlay::CursorOverlay>();
    let modifier_overlay = app.state::<modifier_overlay::ModifierOverlay>();
    Ok(finish_disconnect(&app, &model, &overlay, &modifier_overlay))
}

fn disconnect_all_inner(app: &AppHandle) -> Result<AppState, String> {
    let model = app.state::<AppModel>();
    platform_disconnect_all(app, &model.shared)?;
    Ok(finish_disconnect(app, &model, &app.state(), &app.state()))
}

fn finish_disconnect(
    app: &AppHandle,
    model: &AppModel,
    overlay: &overlay::CursorOverlay,
    modifier_overlay: &modifier_overlay::ModifierOverlay,
) -> AppState {
    scanning_runtime::cancel(app);
    app.state::<dwell::DwellController>().cancel(app);
    overlay.end_session();
    modifier_overlay.end_session();
    {
        let mut data = model
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        data.state.connected_device_name = None;
    }
    state::set_activity(
        &model.shared,
        ActivityKind::Info,
        "All devices disconnected.",
    );
    state::emit_state(app, &model.shared);
    model.snapshot()
}

#[tauri::command]
fn modifier_overlay_ready(
    window: tauri::WebviewWindow,
    overlay: State<'_, modifier_overlay::ModifierOverlay>,
) -> Result<modifier_overlay::ModifierOverlaySnapshot, String> {
    overlay.ready(window.label())
}

#[tauri::command]
fn modifier_overlay_present(
    window: tauri::WebviewWindow,
    overlay: State<'_, modifier_overlay::ModifierOverlay>,
    revision: u64,
) -> Result<(), String> {
    overlay.present(window.label(), revision)
}

#[tauri::command]
fn forget_device(model: State<'_, AppModel>, device_id: String) -> Result<AppState, String> {
    {
        let mut data = model
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        data.engine.forget_device(&device_id);
        data.state
            .paired_devices
            .retain(|device| device.device_id != device_id);
    }
    model.storage.delete_pairing_token(&device_id)?;
    model.persist()?;
    Ok(model.snapshot())
}

#[tauri::command]
fn save_settings(
    app: AppHandle,
    model: State<'_, AppModel>,
    settings: AppSettings,
) -> Result<AppState, String> {
    apply_app_settings(&app, settings)?;
    state::set_activity(&model.shared, ActivityKind::Success, "Settings saved.");
    Ok(model.snapshot())
}

/// Validates, persists and applies app settings with their side effects
/// (startup registration, telemetry consent, dwell, repeats, cursor overlay).
fn apply_app_settings(app: &AppHandle, settings: AppSettings) -> Result<(), String> {
    wait_for_startup_repair();
    let model = app.state::<AppModel>();
    let overlay = app.state::<overlay::CursorOverlay>();
    let settings = settings.normalized()?;
    let (
        previous_start_with_system,
        previous_share_diagnostics,
        previous_consent,
        previous_dwell_enabled,
        previous_dwell_delay,
        previous_mouse_repeat_enabled,
        previous_key_repeat_enabled,
        previous_text_size,
        previous_update_channel,
    ) = {
        let state = &model
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .state;
        (
            state.settings.start_with_system,
            state.settings.share_diagnostics,
            state.telemetry.consent,
            state.settings.dwell_click_enabled,
            state.settings.dwell_click_delay_ms,
            state.settings.mouse_repeat_enabled,
            state.settings.key_repeat_enabled,
            state.settings.text_size_percent,
            state.settings.update_channel,
        )
    };
    if settings.start_with_system != previous_start_with_system {
        update_startup_registration(app, settings.start_with_system)?;
    }
    let next_consent = if settings.share_diagnostics != previous_share_diagnostics {
        if settings.share_diagnostics {
            TelemetryConsent::Enabled
        } else {
            TelemetryConsent::Disabled
        }
    } else {
        previous_consent
    };
    model.apply_settings_with_telemetry(settings.clone(), next_consent)?;
    if settings.dwell_click_enabled != previous_dwell_enabled
        || settings.dwell_click_delay_ms != previous_dwell_delay
    {
        app.state::<dwell::DwellController>().cancel(app);
    }
    // Turning either repeat off stops whatever is in flight, so the runtime
    // loops end deliberately instead of erroring out on their next tick. Only a
    // change stops repeats: testing the current value would cancel an active
    // mouse repeat on every unrelated save while key repeat is switched off.
    if (previous_mouse_repeat_enabled && !settings.mouse_repeat_enabled)
        || (previous_key_repeat_enabled && !settings.key_repeat_enabled)
    {
        platform_stop_mouse_repeat(app);
    }
    // Only a change rezooms, so an unrelated save keeps any Ctrl + or - zoom.
    let text_size_changed = settings.text_size_percent != previous_text_size;
    // Choosing the channel already in use, such as the build's own, is no change.
    let running = &app.package_info().version;
    let channel_changed = updater::UpdateChannel::effective(settings.update_channel, running)
        != updater::UpdateChannel::effective(previous_update_channel, running);
    overlay.apply_settings(settings);
    if text_size_changed {
        text_size::apply(app);
    }
    // A new channel checks again, so the panel shows what it offers and drops
    // anything found on the old one that it would not. A download of such an
    // update stops; it drops itself and checks when it ends. Changes made
    // while a check waits share it.
    if channel_changed {
        let manager = app.state::<UpdateManager>();
        if update_is_off_channel(app) {
            manager.cancel_download();
        }
        if !manager.request_channel_check() {
            return Ok(());
        }
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            check_for_updates_inner(&app, CheckFrom::ChannelChange).await;
        });
    }
    Ok(())
}

#[tauri::command]
fn set_telemetry_consent(model: State<'_, AppModel>, enabled: bool) -> Result<AppState, String> {
    model.apply_telemetry_choice(enabled)?;
    state::set_activity(
        &model.shared,
        ActivityKind::Success,
        if enabled {
            "Anonymous diagnostics enabled."
        } else {
            "Anonymous diagnostics disabled."
        },
    );
    Ok(model.snapshot())
}

/// Sends feedback written in Help. The text and email are not logged or
/// added to the activity line; only the outcome goes back to the form.
#[tauri::command]
async fn send_feedback(
    model: State<'_, AppModel>,
    feedback: telemetry::Feedback,
) -> Result<(), String> {
    let telemetry = model.telemetry.clone();
    telemetry
        .send_feedback(feedback)
        .await
        .map_err(|error| error.message().to_owned())
}

#[tauri::command]
fn mark_setup_shown(model: State<'_, AppModel>) -> Result<AppState, String> {
    model.mark_setup_shown()
}

#[tauri::command]
fn complete_setup(
    app: AppHandle,
    model: State<'_, AppModel>,
    start_with_system: bool,
    share_diagnostics: bool,
) -> Result<AppState, String> {
    wait_for_startup_repair();
    let mut settings = model.snapshot().settings;
    let previous_start = settings.start_with_system;
    if previous_start != start_with_system {
        update_startup_registration(&app, start_with_system)?;
    }
    settings.start_with_system = start_with_system;
    settings.share_diagnostics = share_diagnostics;
    let consent = if share_diagnostics {
        TelemetryConsent::Enabled
    } else {
        TelemetryConsent::Disabled
    };
    match model.apply_setup_completion(settings, consent) {
        Ok(state) => Ok(state),
        Err(error) => {
            if previous_start != start_with_system {
                if let Err(rollback_error) = update_startup_registration(&app, previous_start) {
                    return Err(format!(
                        "{error}; startup registration could not be restored: {rollback_error}"
                    ));
                }
            }
            Err(error)
        }
    }
}

/// The launch repair can change the startup setting, so a settings change
/// waits for it rather than reading the setting from before it.
pub(crate) fn wait_for_startup_repair() {
    #[cfg(target_os = "windows")]
    windows_startup::wait_for_repair();
}

#[cfg(target_os = "windows")]
fn update_startup_registration(_app: &AppHandle, enabled: bool) -> Result<(), String> {
    windows_startup::apply(enabled)
}

#[cfg(not(target_os = "windows"))]
fn update_startup_registration(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let autostart = app.autolaunch();
    if enabled {
        autostart.enable()
    } else {
        autostart.disable()
    }
    .map_err(|error| error.to_string())
}

#[cfg(target_os = "macos")]
fn platform_stop_mouse_repeat(app: &AppHandle) {
    macos::stop_mouse_repeat(app);
}

#[cfg(target_os = "windows")]
fn platform_stop_mouse_repeat(app: &AppHandle) {
    windows_runtime::stop_mouse_repeat(app);
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn platform_stop_mouse_repeat(_app: &AppHandle) {}

/// Clicks for a dwell armed in control `session`. macOS runs the dwell tick
/// and session ends in order on the main thread, so it needs no check.
#[cfg(target_os = "macos")]
fn platform_dwell_click(app: &AppHandle, _session: u64) -> Result<(), String> {
    macos::dwell_click(app)
}

#[cfg(target_os = "windows")]
fn platform_dwell_click(app: &AppHandle, session: u64) -> Result<(), String> {
    windows_runtime::dwell_click(app, session)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn platform_dwell_click(_app: &AppHandle, _session: u64) -> Result<(), String> {
    Err("Dwell click is unavailable on this platform.".into())
}

#[tauri::command]
fn list_custom_panels(app: AppHandle) -> Vec<custom_panels::CustomPanel> {
    custom_panels::list(&app)
}

/// Saves a panel from the editor. `expected_version` is the version the
/// editor opened, or none for a new panel, which must not exist yet, so a
/// stale editor never overwrites another app's change or makes a deleted
/// panel again.
#[tauri::command]
fn save_custom_panel(
    window: tauri::WebviewWindow,
    app: AppHandle,
    panel: custom_panels::CustomPanel,
    expected_version: Option<u32>,
) -> Result<custom_panels::EditorOutcome<Vec<custom_panels::CustomPanel>>, String> {
    require_main(&window)?;
    let id = panel.id.clone();
    let expect = expected_version.map_or(
        custom_panels::Expect::Absent,
        custom_panels::Expect::Version,
    );
    let result = custom_panels::save_expecting(&app, panel, expect).map(|_| ());
    if result.is_ok() {
        // The user's own edit: the panel no longer stands as another app left it.
        outside_changes::forget_panel(&app, &id);
    }
    custom_panels::editor_outcome(result, || custom_panels::list(&app))
}

/// Deletes a panel the editor opened at `expected_version`.
#[tauri::command]
fn delete_custom_panel(
    window: tauri::WebviewWindow,
    app: AppHandle,
    panel_id: String,
    expected_version: u32,
) -> Result<custom_panels::EditorOutcome<Vec<custom_panels::CustomPanel>>, String> {
    require_main(&window)?;
    let result = custom_panels::already_deleted_is_done(custom_panels::delete_expecting(
        &app,
        &panel_id,
        custom_panels::Expect::Version(expected_version),
    ));
    if result.is_ok() {
        outside_changes::forget_panel(&app, &panel_id);
    }
    custom_panels::editor_outcome(result, || custom_panels::list(&app))
}

/// When another app last changed each panel or menu that still stands as it
/// left it, for the Panels page.
#[tauri::command]
fn list_outside_changes(app: AppHandle) -> outside_changes::View {
    outside_changes::view(&app)
}

/// Whether this build includes the `switchify` command-line tool and
/// whether a terminal finds it. Off the main thread, like setting it:
/// checking waits while a change to PATH is being written.
#[tauri::command]
async fn get_command_line_tool() -> Result<cli_install::View, String> {
    tauri::async_runtime::spawn_blocking(cli_install::view)
        .await
        .map_err(|_| "Switchify PC could not check the command-line tool.".to_string())?
}

/// Puts the command-line tool where a terminal finds it, or takes it away.
/// Off the main thread: announcing a PATH change waits on every top-level
/// window.
#[tauri::command]
async fn set_command_line_tool(
    window: tauri::WebviewWindow,
    change: cli_install::Change,
) -> Result<cli_install::View, String> {
    require_main(&window)?;
    tauri::async_runtime::spawn_blocking(move || cli_install::set(change))
        .await
        .map_err(|_| "Switchify PC could not change the command-line tool.".to_string())?
}

/// A built-in menu as the Panels page shows it: as shipped, and as rearranged if it was.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct BuiltinPanelView {
    kind: String,
    name: String,
    /// The colour the menu shows on its band when built-in colours are on.
    color: Option<panel_theme::TileColor>,
    default: custom_panels::CustomPanel,
    #[serde(rename = "override")]
    rearranged: Option<custom_panels::CustomPanel>,
}

#[tauri::command]
fn list_builtin_panels(app: AppHandle) -> Vec<BuiltinPanelView> {
    let overrides = custom_panels::overrides(&app);
    builtin_panels::EDITABLE
        .iter()
        .map(|&kind| {
            let key = builtin_panels::key(kind);
            BuiltinPanelView {
                name: kind.label().into(),
                color: builtin_panels::menu_color(kind),
                default: builtin_panels::default_document(kind),
                // An older rearranged Home shows what it scans as.
                rearranged: overrides
                    .get(&key)
                    .map(|panel| builtin_panels::upgraded(kind, panel)),
                kind: key,
            }
        })
        .collect()
}

fn builtin_kind(kind: &str) -> Result<scan_menu::Kind, String> {
    builtin_panels::kind_from_key(kind).ok_or_else(|| "That menu cannot be changed.".into())
}

/// Saves a rearranged menu from the editor. `expected_version` is the
/// version the editor opened: the rearranged copy's, or 0 as shipped.
#[tauri::command]
fn save_builtin_panel(
    window: tauri::WebviewWindow,
    app: AppHandle,
    kind: String,
    panel: custom_panels::CustomPanel,
    expected_version: u32,
) -> Result<custom_panels::EditorOutcome<Vec<BuiltinPanelView>>, String> {
    require_main(&window)?;
    let result = custom_panels::save_override_expecting(
        &app,
        builtin_kind(&kind)?,
        panel,
        Some(expected_version),
    )
    .map(|_| ());
    if result.is_ok() {
        outside_changes::forget_menu(&app, &kind);
    }
    custom_panels::editor_outcome(result, || list_builtin_panels(app.clone()))
}

/// Puts a menu the editor opened at `expected_version` back as shipped.
#[tauri::command]
fn reset_builtin_panel(
    window: tauri::WebviewWindow,
    app: AppHandle,
    kind: String,
    expected_version: u32,
) -> Result<custom_panels::EditorOutcome<Vec<BuiltinPanelView>>, String> {
    require_main(&window)?;
    let result = custom_panels::already_shipped_is_done(custom_panels::reset_override_expecting(
        &app,
        builtin_kind(&kind)?,
        Some(expected_version),
    ));
    if result.is_ok() {
        outside_changes::forget_menu(&app, &kind);
    }
    custom_panels::editor_outcome(result, || list_builtin_panels(app.clone()))
}

/// A native panel as the Panels page shows it: its keys, and the extra
/// tiles the user added around them.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PanelExtrasView {
    target: String,
    revision: String,
    name: String,
    /// The name on the panel's band, which a picture of the panel shows.
    title: String,
    /// The colour the panel shows on its band when built-in colours are on.
    color: Option<panel_theme::TileColor>,
    fixed: Vec<Vec<panel_extras::PictureCell>>,
    rows: panel_extras::Rows,
    columns: panel_extras::Rows,
}

#[tauri::command]
fn list_panel_extras(app: AppHandle) -> Vec<PanelExtrasView> {
    let extras = custom_panels::extras(&app);
    panel_extras::ALL
        .iter()
        .map(|&target| {
            let panel = extras.get(target.key()).cloned().unwrap_or_default();
            PanelExtrasView {
                target: target.key().into(),
                revision: panel.revision(),
                name: target.label().into(),
                title: target.title().into(),
                color: builtin_panels::panel_color(match target {
                    panel_extras::Target::Mouse => panel_actions::BuiltInPanel::Mouse,
                    panel_extras::Target::Keyboard => panel_actions::BuiltInPanel::Keyboard,
                }),
                fixed: panel_extras::fixed_picture(target),
                rows: panel.rows,
                columns: panel.columns,
            }
        })
        .collect()
}

#[tauri::command]
fn save_panel_extras(
    window: tauri::WebviewWindow,
    app: AppHandle,
    target: String,
    rows: panel_extras::Rows,
    columns: Option<panel_extras::Rows>,
    expected_revision: Option<String>,
) -> Result<Vec<PanelExtrasView>, String> {
    require_main(&window)?;
    let target = panel_extras::Target::from_key(&target).ok_or("That panel cannot be changed.")?;
    // A caller that says nothing about the columns leaves them as they are.
    let columns = columns.unwrap_or_else(|| {
        custom_panels::extras(&app)
            .get(target.key())
            .map(|panel| panel.columns.clone())
            .unwrap_or_default()
    });
    custom_panels::save_extras_expecting(&app, target, panel_extras::PanelExtras { rows, columns }, expected_revision.as_deref())
        .map_err(|refusal| match refusal {
            custom_panels::Refusal::ExtrasConflict => "These extra tiles changed while you were editing. Your changes have not been saved. Reopen this panel to load the latest tiles before editing again.".into(),
            other => other.message(),
        })?;
    outside_changes::forget_extras(&app, target.key());
    Ok(list_panel_extras(app))
}

/// Opens a panel in the scanner from its editor. The window goes out of the
/// way first: the scan acts on whatever is in front, and the editor's own
/// fields must not be what the tried tiles type into.
#[tauri::command]
async fn try_panel(
    window: tauri::WebviewWindow,
    app: AppHandle,
    target: point_workflow::TrialTarget,
) -> Result<(), String> {
    require_main(&window)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let result = if switch_practice::active(&handle) {
            Err("Finish switch practice before trying a panel.".into())
        } else {
            scanning_runtime::try_panel(&handle, target)
        };
        let _ = tx.send(result);
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|e| e.to_string())??;
    // Minimising hands the foreground to the next window on Windows; on
    // macOS only hiding the app brings the previous app forward.
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        app.hide().map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    window.minimize().map_err(|e| e.to_string())
}

/// The searchable library of actions a custom panel tile can perform.
/// With a query, only entries whose name, category or keywords match every
/// word of it.
#[tauri::command]
fn get_panel_actions(query: Option<String>) -> Vec<panel_actions::CatalogueEntry> {
    panel_actions::search(query.as_deref().unwrap_or(""))
}

/// Checks a tile action the editor built from a template and returns its
/// default label. The error never echoes typed text.
#[tauri::command]
fn check_panel_action(action: panel_actions::PanelAction) -> Result<String, String> {
    action.validate()?;
    Ok(action.label())
}

#[tauri::command]
fn list_switch_profiles(model: State<'_, AppModel>) -> Vec<SwitchProfile> {
    model
        .shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .profiles
        .clone()
}

fn validate_profile(profile: &SwitchProfile) -> Result<(), String> {
    if profile.built_in {
        return Err("Custom profiles cannot be marked as built in.".into());
    }
    if profile.provider != "mapped" || uuid::Uuid::parse_str(&profile.id).is_err() {
        return Err("Custom profile identity is invalid.".into());
    }
    if profile.name.trim().is_empty() {
        return Err("Profile name is required.".into());
    }
    if profile.name.chars().count() > 50 {
        return Err("Profile name must use 50 characters or fewer.".into());
    }
    if profile.bindings.len() != 8
        || !profile
            .bindings
            .iter()
            .enumerate()
            .all(|(index, binding)| binding.switch_id as usize == index + 1)
    {
        return Err("Custom profiles must define switches 1 through 8.".into());
    }
    for binding in &profile.bindings {
        if !valid_binding(binding) {
            return Err(format!("Switch {} binding is invalid.", binding.switch_id));
        }
    }
    for (index, binding) in profile.bindings.iter().enumerate() {
        if binding.binding_type == "none" {
            continue;
        }
        if let Some(duplicate) = profile.bindings[..index]
            .iter()
            .find(|candidate| bindings_equivalent(candidate, binding))
        {
            return Err(format!(
                "Switch {} duplicates Switch {}.",
                binding.switch_id, duplicate.switch_id
            ));
        }
    }
    Ok(())
}

fn bindings_equivalent(left: &state::SwitchBinding, right: &state::SwitchBinding) -> bool {
    if left.binding_type != right.binding_type {
        return false;
    }
    match left.binding_type.as_str() {
        "shortcut" => left.keys.as_ref().is_some_and(|left_keys| {
            right.keys.as_ref().is_some_and(|right_keys| {
                left_keys.len() == right_keys.len()
                    && left_keys.iter().all(|key| right_keys.contains(key))
            })
        }),
        "mouseClick" => {
            left.value == right.value
                && left.click_count.unwrap_or(1) == right.click_count.unwrap_or(1)
        }
        _ => left.value == right.value,
    }
}

fn valid_binding(binding: &state::SwitchBinding) -> bool {
    let value = binding.value.as_deref().unwrap_or("");
    match binding.binding_type.as_str() {
        "none" => true,
        "key" => key_press::Key::parse(value).is_some(),
        "mouseButton" => matches!(value, "left" | "right" | "middle"),
        "shortcut" => binding
            .keys
            .as_ref()
            .is_some_and(|keys| key_press::KeyPress::parse(keys).is_ok()),
        "mouseClick" => {
            matches!(value, "left" | "right" | "middle")
                && matches!(binding.click_count.unwrap_or(1), 1 | 2)
        }
        "scroll" => matches!(value, "up" | "down" | "left" | "right"),
        "media" => matches!(
            value,
            "playPause" | "nextTrack" | "previousTrack" | "volumeUp" | "volumeDown" | "mute"
        ),
        _ => false,
    }
}

#[tauri::command]
fn save_switch_profile(
    model: State<'_, AppModel>,
    mut profile: SwitchProfile,
) -> Result<Vec<SwitchProfile>, String> {
    validate_profile(&profile)?;
    {
        let mut data = model
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let replacing = data
            .profiles
            .iter()
            .any(|candidate| candidate.id == profile.id && !candidate.built_in);
        if !replacing
            && data
                .profiles
                .iter()
                .filter(|candidate| !candidate.built_in)
                .count()
                >= 32
        {
            return Err("No more than 32 custom profiles can be saved.".into());
        }
        if data.profiles.iter().any(|candidate| {
            candidate.id != profile.id && candidate.name.eq_ignore_ascii_case(profile.name.trim())
        }) || state::reserved_profile_names()
            .any(|reserved| reserved.eq_ignore_ascii_case(profile.name.trim()))
        {
            return Err("Profile names must be unique.".into());
        }
        profile.name = profile.name.trim().into();
        profile.version = data
            .profiles
            .iter()
            .find(|candidate| candidate.id == profile.id && !candidate.built_in)
            .map_or(1, |candidate| candidate.version.saturating_add(1));
        data.profiles.retain(|existing| existing.id != profile.id);
        data.profiles.push(profile);
    }
    model.persist()?;
    Ok(list_switch_profiles(model))
}

#[tauri::command]
fn delete_switch_profile(
    model: State<'_, AppModel>,
    profile_id: String,
) -> Result<Vec<SwitchProfile>, String> {
    {
        let mut data = model
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if data
            .profiles
            .iter()
            .any(|profile| profile.id == profile_id && profile.built_in)
        {
            return Err("Built-in profiles cannot be deleted.".into());
        }
        data.profiles.retain(|profile| profile.id != profile_id);
    }
    model.persist()?;
    Ok(list_switch_profiles(model))
}

#[tauri::command]
async fn get_account(
    app: AppHandle,
    account: State<'_, account::Account>,
) -> Result<account::AccountView, String> {
    let view = account.view().await;
    // Opening the tab can recover a session a locked keychain hid at startup;
    // tell the rest of the UI (e.g. the sidebar) too.
    account::emit(&app, &view);
    if view.signed_in {
        if let Some(sync) = sync_engine(&app) {
            if sync.view().status == settings_sync::Status::Off {
                sync.wake();
            }
        }
    }
    Ok(view)
}

/// The account as currently known, without re-reading the keychain, for
/// views that load without the user asking (such as the sidebar).
#[tauri::command]
async fn get_account_status(
    account: State<'_, account::Account>,
) -> Result<account::AccountView, String> {
    Ok(account.current_view().await)
}

#[tauri::command]
async fn request_sign_in_code(
    app: AppHandle,
    account: State<'_, account::Account>,
    email: String,
) -> Result<account::AccountView, String> {
    let result = account.request_code(&email).await;
    // Emitted on failure too: a rejected session signs out mid-action.
    account::emit(&app, &account.current_view().await);
    result
}

#[tauri::command]
async fn verify_sign_in_code(
    app: AppHandle,
    account: State<'_, account::Account>,
    code: String,
) -> Result<account::AccountView, String> {
    let result = account.verify_code(&code).await;
    finish_sign_in(&app, &account, result).await
}

#[tauri::command]
async fn sign_in_with_google(
    app: AppHandle,
    account: State<'_, account::Account>,
) -> Result<account::AccountView, String> {
    use tauri_plugin_opener::OpenerExt;
    let browser_app = app.clone();
    let result = account
        .sign_in_with_google(
            |view| account::emit(&app, view),
            move |url| {
                browser_app
                    .opener()
                    .open_url(url, None::<&str>)
                    .map_err(|_| "Could not open your browser.".to_string())
            },
        )
        .await;
    finish_sign_in(&app, &account, result).await
}

async fn finish_sign_in(
    app: &AppHandle,
    account: &account::Account,
    result: Result<account::AccountView, String>,
) -> Result<account::AccountView, String> {
    account::emit(app, &account.current_view().await);
    if result.as_ref().is_ok_and(|view| view.signed_in) {
        if let Some(sync) = sync_engine(app) {
            sync.wake();
        }
    }
    result
}

#[tauri::command]
async fn cancel_sign_in(
    app: AppHandle,
    account: State<'_, account::Account>,
) -> Result<account::AccountView, String> {
    let view = account.cancel_sign_in().await;
    account::emit(&app, &view);
    Ok(view)
}

#[tauri::command]
async fn sign_out(
    app: AppHandle,
    account: State<'_, account::Account>,
) -> Result<account::AccountView, String> {
    let result = account.sign_out().await;
    // Emitted on failure too: a rejected session signs out mid-action.
    account::emit(&app, &account.current_view().await);
    if let Some(sync) = app.try_state::<std::sync::Arc<settings_sync::Engine>>() {
        sync.wake();
    }
    result
}

#[tauri::command]
async fn delete_account(
    app: AppHandle,
    account: State<'_, account::Account>,
) -> Result<account::AccountView, String> {
    let result = account.delete_account().await;
    // Emitted on failure too: a rejected session signs out mid-action.
    account::emit(&app, &account.current_view().await);
    if result.is_ok() {
        if let Some(sync) = sync_engine(&app) {
            sync.forget().await;
        }
    }
    result
}

fn sync_engine(app: &AppHandle) -> Option<std::sync::Arc<settings_sync::Engine>> {
    app.try_state::<std::sync::Arc<settings_sync::Engine>>()
        .map(|engine| engine.inner().clone())
}

#[tauri::command]
fn get_settings_sync(app: AppHandle) -> settings_sync::SyncView {
    sync_engine(&app).map_or_else(settings_sync::SyncView::unavailable, |engine| engine.view())
}

#[tauri::command]
async fn sync_settings_now(app: AppHandle) -> Result<settings_sync::SyncView, String> {
    let engine = sync_engine(&app).ok_or("Settings sync is unavailable in this build.")?;
    Ok(engine.sync(None).await)
}

#[tauri::command]
async fn resolve_settings_sync(
    app: AppHandle,
    choice: settings_sync::Choice,
) -> Result<settings_sync::SyncView, String> {
    let engine = sync_engine(&app).ok_or("Settings sync is unavailable in this build.")?;
    Ok(engine.sync(Some(choice)).await)
}

fn publish_update(app: &AppHandle, model: &AppModel, update: UpdateView) -> AppState {
    model
        .shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .state
        .updater = update;
    state::emit_state(app, &model.shared);
    model.snapshot()
}

fn update_failure(
    app: &AppHandle,
    model: &AppModel,
    version: Option<String>,
    retry: RetryAction,
    context: &str,
    error: &str,
) -> AppState {
    let message = format!("{context}: {error}");
    state::set_activity(&model.shared, ActivityKind::Error, &message);
    model.record_updater("failed", Some(error));
    publish_update(app, model, UpdateView::failed(version, message, retry))
}

/// What started an update check.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CheckFrom {
    /// The six-hourly schedule. Over a download waiting to install it stays
    /// quiet, so the Install button does not vanish and come back under
    /// someone using it, unless it covers a pending channel change.
    Schedule,
    /// The user, directly or through a download or install that found the
    /// update off the channel. Waits out a scheduled check.
    User,
    /// A change of channel. Waits out any operation, so a download that held
    /// the gate is still checked against the new channel.
    ChannelChange,
}

async fn check_for_updates_inner(app: &AppHandle, from: CheckFrom) -> AppState {
    let asked = from != CheckFrom::Schedule;
    let model = app.state::<AppModel>();
    let manager = app.state::<UpdateManager>();
    if !updater_is_configured(app.config().plugins.0.get("updater")) {
        state::set_activity(
            &model.shared,
            ActivityKind::Info,
            "Updates are not configured for this build.",
        );
        model.record_updater(
            "unavailable",
            Some("update endpoint or public key is missing"),
        );
        manager.take_channel_check();
        return publish_update(app, &model, UpdateView::unconfigured());
    }
    // A download waiting to install does not stop the check: a newer release
    // may have shipped since, and the waiting one would then be outdated.
    // A check the user asks for waits out a scheduled one rather than being
    // dropped while the panel, kept quiet, still offers it.
    let began = match from {
        CheckFrom::Schedule => manager.begin(UpdateOperation::Check),
        CheckFrom::User => manager.begin_after_check(UpdateOperation::Check).await,
        CheckFrom::ChannelChange => manager.begin_when_idle(UpdateOperation::Check).await,
    };
    if !began {
        return model.snapshot();
    }
    // This check reads the channel as it is now, so it covers any channel
    // check still waiting, and is then shown as a check the user asked for.
    // A channel check that an earlier one covered stops.
    let covers_channel_change = manager.take_channel_check();
    if !covers_channel_change && from == CheckFrom::ChannelChange {
        manager.finish(UpdateOperation::Check);
        return model.snapshot();
    }
    let asked = asked || covers_channel_change;
    let channel = update_channel(app);
    drop_off_channel_update(app);
    // The download waiting to install, if any, and the version it belongs to.
    // The gate is held, so no download can store or replace it meanwhile.
    let ready = manager.download_len().zip(
        manager
            .available()
            .map(|update| update.version().to_owned()),
    );
    // Quiet: shows nothing unless a newer or withdrawn release changes what
    // is waiting.
    let quiet = !asked && ready.is_some();
    if !quiet {
        publish_update(app, &model, UpdateView::checking());
    }
    // The channel picks the feed, and the stable channel never installs a
    // pre-release, whatever the feed offers.
    let builder = match channel_feed(app, channel) {
        Some(feed) => tauri::Url::parse(&feed)
            .map_err(|error| error.to_string())
            .and_then(|feed| {
                app.updater_builder()
                    .endpoints(vec![feed])
                    .map_err(|error| error.to_string())
            }),
        None => Ok(app.updater_builder()),
    };
    let updater = builder.and_then(|builder| {
        builder
            .version_comparator(move |current, release| {
                updater::accepts_update(channel, &current, &release.version)
            })
            // The plugin's default hook tears the app down before the installer
            // starts. If the installer then cannot start (its UAC prompt declined,
            // for one), the process is left running with no window and without
            // its single-instance guard. Only hide the tray icon, which
            // process::exit would otherwise leave behind; a failed start shows it
            // again. Windows ends the process right after a successful start,
            // and its workers go with their job.
            .on_before_exit({
                let app = app.clone();
                move || set_tray_visible(&app, false)
            })
            // Windows: the installer does not restart the app itself (no /R). The
            // installer hooks start it through Explorer when they see this flag,
            // so it comes back unelevated (#1560). macOS relaunches itself.
            .restart_after_install(false)
            .installer_arg("/SWITCHIFY_RELAUNCH")
            .build()
            .map_err(|error| error.to_string())
    });
    // Bounded here, not with the builder's timeout, which would also cap the
    // download. Install and asked checks can be waiting on this check.
    let result = match updater {
        Ok(updater) => match tokio::time::timeout(UPDATE_CHECK_TIMEOUT, updater.check()).await {
            Ok(result) => result.map_err(|error| error.to_string()),
            Err(_) => Err("the update server did not respond in time".to_owned()),
        },
        Err(error) => Err(error),
    };
    // The gate stays held until the outcome is recorded, so a download cannot
    // start against the update this check is about to replace.
    let outcome = check_outcome(app, &model, &manager, ready, quiet, result);
    manager.finish(UpdateOperation::Check);
    outcome
}

const UPDATE_CHECK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

fn check_outcome(
    app: &AppHandle,
    model: &AppModel,
    manager: &UpdateManager,
    ready: Option<(u64, String)>,
    quiet: bool,
    result: Result<Option<tauri_plugin_updater::Update>, String>,
) -> AppState {
    match result {
        Ok(Some(update)) => {
            let version = update.version().to_owned();
            if manager.offer(Some(update)) {
                model.record_updater("ready", None);
                // A quiet check still clears an earlier "couldn't check" note.
                if quiet && model.snapshot().updater.error.is_none() {
                    return model.snapshot();
                }
                let downloaded = ready.map_or(0, |(bytes, _)| bytes);
                if !quiet {
                    state::set_activity(
                        &model.shared,
                        ActivityKind::Success,
                        format!(
                            "Switchify PC {version} is still the latest and is ready to install."
                        ),
                    );
                }
                return publish_update(
                    app,
                    model,
                    UpdateView::ready(version, downloaded, Some(downloaded)),
                );
            }
            state::set_activity(
                &model.shared,
                ActivityKind::Info,
                format!("Switchify PC {version} is available."),
            );
            model.record_updater("available", None);
            publish_update(app, model, UpdateView::available(version))
        }
        Ok(None) => {
            manager.offer(None);
            state::set_activity(
                &model.shared,
                ActivityKind::Success,
                "Switchify PC is up to date.",
            );
            model.record_updater("current", None);
            publish_update(app, model, UpdateView::current())
        }
        // A failed check leaves an update already found where it was, ready
        // or available, and says the check failed.
        Err(error) => {
            if quiet {
                model.record_updater("failed", Some(error.as_str()));
                return model.snapshot();
            }
            let kept = match ready {
                Some((downloaded, version)) => {
                    Some(UpdateView::ready(version, downloaded, Some(downloaded)))
                }
                None => manager
                    .available()
                    .map(|update| UpdateView::available(update.version().to_owned())),
            };
            match kept {
                Some(mut view) => {
                    let message = format!("Update check failed: {error}");
                    state::set_activity(&model.shared, ActivityKind::Error, &message);
                    model.record_updater("failed", Some(error.as_str()));
                    view.error = Some(message);
                    publish_update(app, model, view)
                }
                None => update_failure(
                    app,
                    model,
                    None,
                    RetryAction::Check,
                    "Update check failed",
                    &error,
                ),
            }
        }
    }
}

#[tauri::command]
async fn check_for_updates(app: AppHandle) -> Result<AppState, String> {
    Ok(check_for_updates_inner(&app, CheckFrom::User).await)
}

#[tauri::command]
async fn download_update(app: AppHandle) -> Result<AppState, String> {
    let model = app.state::<AppModel>();
    let manager = app.state::<UpdateManager>();
    if !manager.begin(UpdateOperation::Download) {
        return Ok(model.snapshot());
    }
    if let Some(state) = recheck_if_off_channel(&app, UpdateOperation::Download).await {
        return Ok(state);
    }
    let Some(update) = manager.available() else {
        manager.finish(UpdateOperation::Download);
        return Ok(update_failure(
            &app,
            &model,
            None,
            RetryAction::Check,
            "Update download could not start",
            "check for an update first",
        ));
    };
    let version = update.version().to_owned();
    let (cancel_sender, cancel_receiver) = tokio::sync::watch::channel(false);
    manager.set_download_cancel(cancel_sender);
    state::set_activity(
        &model.shared,
        ActivityKind::Info,
        format!("Downloading Switchify PC {version}…"),
    );
    model.record_updater("downloading", None);
    publish_update(&app, &model, UpdateView::downloading(version.clone()));

    // Progress runs per network chunk, so it stays off the shared state:
    // bytes are counted atomically and only a throttled, small progress
    // event reaches the webview. Full state is emitted on transitions only.
    let counter = ProgressCounter::default();
    let mut throttle = ProgressThrottle::default();
    let progress_app = app.clone();
    let progress_counter = &counter;
    let result = download_with_cancel(&update, cancel_receiver, move |chunk, total| {
        let progress = progress_counter.add(chunk, total);
        if throttle.observe(std::time::Instant::now(), progress) {
            let _ = progress_app.emit(updater::PROGRESS_EVENT, progress);
        }
    });
    let result = result.await;
    // The channel changed while downloading: these bytes are never kept, and
    // a check shows what the new channel offers.
    if let Some(state) = recheck_if_off_channel(&app, UpdateOperation::Download).await {
        return Ok(state);
    }
    // The gate stays held until the bytes are stored and the outcome is
    // published, so a check cannot slip in between and pair these bytes with
    // a different update, or be overwritten by this "ready".
    let outcome = match result {
        DownloadResult::Complete(Ok(bytes)) => {
            let downloaded_bytes = bytes.len() as u64;
            let total_bytes = counter.current().total_bytes;
            manager.store_download(bytes);
            state::set_activity(
                &model.shared,
                ActivityKind::Success,
                format!("Switchify PC {version} is ready to install."),
            );
            model.record_updater("ready", None);
            publish_update(
                &app,
                &model,
                UpdateView::ready(version, downloaded_bytes, total_bytes),
            )
        }
        DownloadResult::Complete(Err(error)) => update_failure(
            &app,
            &model,
            Some(version),
            RetryAction::Download,
            "Update download failed",
            &error,
        ),
        DownloadResult::Cancelled => {
            state::set_activity(
                &model.shared,
                ActivityKind::Info,
                "Update download cancelled.",
            );
            model.record_updater("cancelled", None);
            publish_update(&app, &model, UpdateView::cancelled(version))
        }
    };
    manager.finish(UpdateOperation::Download);
    Ok(outcome)
}

#[tauri::command]
fn cancel_update_download(
    app: AppHandle,
    model: State<'_, AppModel>,
    manager: State<'_, UpdateManager>,
) -> AppState {
    if manager.cancel_download() {
        state::set_activity(
            &model.shared,
            ActivityKind::Info,
            "Cancelling update download…",
        );
        state::emit_state(&app, &model.shared);
    }
    model.snapshot()
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<AppState, String> {
    let model = app.state::<AppModel>();
    let manager = app.state::<UpdateManager>();
    // A scheduled check may be running unannounced; install once it ends.
    if !manager.begin_after_check(UpdateOperation::Install).await {
        return Ok(model.snapshot());
    }
    if let Some(state) = recheck_if_off_channel(&app, UpdateOperation::Install).await {
        return Ok(state);
    }
    let Some(update) = manager.available() else {
        manager.finish(UpdateOperation::Install);
        // The check this install waited out found the release withdrawn; it
        // already shows Switchify PC as up to date.
        if model.snapshot().updater.status == updater::UpdateStatus::Current {
            return Ok(model.snapshot());
        }
        return Ok(update_failure(
            &app,
            &model,
            None,
            RetryAction::Check,
            "Update installation could not start",
            "check for an update first",
        ));
    };
    let Some(bytes) = manager.take_download() else {
        manager.finish(UpdateOperation::Install);
        // The check this install waited out found a newer release and
        // dropped the old download; it already shows the newer one.
        if model.snapshot().updater.status == updater::UpdateStatus::Available {
            return Ok(model.snapshot());
        }
        return Ok(update_failure(
            &app,
            &model,
            Some(update.version().to_owned()),
            RetryAction::Download,
            "Update installation could not start",
            "download the update first",
        ));
    };
    let version = update.version().to_owned();
    let downloaded_bytes = bytes.len() as u64;
    let total_bytes = model.snapshot().updater.total_bytes;
    if let Err(error) = disconnect_all_on_main_thread(app.clone()).await {
        manager.store_download(bytes);
        manager.finish(UpdateOperation::Install);
        return Ok(update_failure(
            &app,
            &model,
            Some(version),
            RetryAction::Install,
            "Update installation failed",
            &error,
        ));
    }
    state::set_activity(
        &model.shared,
        ActivityKind::Info,
        format!("Installing Switchify PC {version}…"),
    );
    publish_update(
        &app,
        &model,
        UpdateView::applying(version.clone(), downloaded_bytes, total_bytes),
    );
    if let Err(error) = UpdateArtifact::install(&update, &bytes) {
        set_tray_visible(&app, true);
        manager.store_download(bytes);
        manager.finish(UpdateOperation::Install);
        return Ok(update_failure(
            &app,
            &model,
            Some(version),
            RetryAction::Install,
            "Update installation failed",
            &error,
        ));
    }
    model.record_updater("installed", None);
    #[cfg(target_os = "macos")]
    {
        let exit_app = app.clone();
        if let Err(error) = on_main_thread(app.clone(), move || {
            macos_relaunch::spawn_after_update(&exit_app)?;
            // Destroy the main-thread macOS runtime while Tauri and its
            // thread-local state are still available, just as normal Quit does.
            // Leaving it to process exit can panic in its destructor and abort.
            finish_app_exit(&exit_app);
            Ok(())
        })
        .await
        {
            manager.finish(UpdateOperation::Install);
            return Ok(update_failure(
                &app,
                &model,
                Some(version),
                RetryAction::Check,
                "Update installed but restart failed",
                &error,
            ));
        }
        Ok(model.snapshot())
    }
    #[cfg(not(target_os = "macos"))]
    app.restart();
}

#[cfg(test)]
fn record_update_failure(model: &AppModel, error: &str) -> String {
    state::set_activity(
        &model.shared,
        ActivityKind::Error,
        format!("Update check failed: {error}"),
    );
    model.record_updater("failed", Some(error));
    error.to_owned()
}

/// The channel the user chose, or else the running build's own.
fn update_channel(app: &AppHandle) -> updater::UpdateChannel {
    let chosen = app.state::<AppModel>().snapshot().settings.update_channel;
    updater::UpdateChannel::effective(chosen, &app.package_info().version)
}

/// Whether the channel in use would offer `offered`.
fn channel_keeper(app: &AppHandle) -> impl Fn(&str) -> bool {
    let channel = update_channel(app);
    let current = app.package_info().version.clone();
    move |offered| updater::channel_keeps(channel, &current, offered)
}

/// Whether the update found is one the channel would not offer, such as a
/// release candidate found before the user chose Stable.
fn update_is_off_channel(app: &AppHandle) -> bool {
    let keeps = channel_keeper(app);
    app.state::<UpdateManager>()
        .available()
        .is_some_and(|update| !keeps(update.version()))
}

/// Drops an update the channel would not offer, with any download of it, so
/// it is never offered or installed. Call with the update gate held. Returns
/// whether one was dropped.
fn drop_off_channel_update(app: &AppHandle) -> bool {
    app.state::<UpdateManager>()
        .discard_unless(channel_keeper(app))
}

/// Ends `operation` and checks again if the update it was about to act on
/// is off the channel, returning what the check shows. Call with the gate
/// held for `operation`.
async fn recheck_if_off_channel(app: &AppHandle, operation: UpdateOperation) -> Option<AppState> {
    if !drop_off_channel_update(app) {
        return None;
    }
    app.state::<UpdateManager>().finish(operation);
    Some(check_for_updates_inner(app, CheckFrom::User).await)
}

/// The feed `channel` reads, made from the feed this build was configured
/// with, or `None` to keep the configured feed (a custom one).
fn channel_feed(app: &AppHandle, channel: updater::UpdateChannel) -> Option<String> {
    let config = app.config();
    let configured = config
        .plugins
        .0
        .get("updater")?
        .get("endpoints")?
        .as_array()?
        .first()?
        .as_str()?;
    updater::channel_endpoint(configured, channel)
}

fn updater_is_configured(config: Option<&serde_json::Value>) -> bool {
    let has_endpoints = config
        .and_then(|config| config.get("endpoints"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|endpoints| !endpoints.is_empty());
    let has_public_key = config
        .and_then(|config| config.get("pubkey"))
        .and_then(serde_json::Value::as_str)
        .is_some_and(|key| !key.trim().is_empty());
    has_endpoints && has_public_key
}

fn start_update_scheduler(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(15)).await;
        loop {
            let _ = check_for_updates_inner(&app, CheckFrom::Schedule).await;
            tokio::time::sleep(std::time::Duration::from_secs(6 * 60 * 60)).await;
        }
    });
}

#[tauri::command]
fn export_diagnostics(model: State<'_, AppModel>) -> Result<AppState, String> {
    let events = model.diagnostics.events();
    let diagnostics = {
        let data = model
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        serde_json::json!({
            "schemaVersion": 1,
            "generatedAt": state::now_ms(),
            "appVersion": data.state.version,
            "platform": data.state.capabilities.platform,
            "bluetooth": data.state.bluetooth,
            "accessibility": data.state.accessibility,
            "pairedDeviceCount": data.state.paired_devices.len(),
            "connected": data.state.connected_device_name.is_some(),
            "customProfileCount": data.profiles.iter().filter(|profile| !profile.built_in).count(),
            "capabilities": data.state.capabilities,
            "telemetry": data.state.telemetry,
            "diagnosticHistorySchemaVersion": 1,
            "events": events,
        })
    };
    let path = model.storage.export_diagnostics(&diagnostics)?;
    state::set_activity(
        &model.shared,
        ActivityKind::Success,
        format!("Diagnostics exported to {}.", path.display()),
    );
    Ok(model.snapshot())
}

fn install_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Switchify PC", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "Open settings", true, None::<&str>)?;
    let profiles = MenuItem::with_id(
        app,
        "profiles",
        "Switch Forwarding profiles",
        true,
        None::<&str>,
    )?;
    let status = MenuItem::with_id(
        app,
        "status",
        "Status: Starting Bluetooth",
        false,
        None::<&str>,
    )?;
    let disconnect =
        MenuItem::with_id(app, "disconnect", "Disconnect devices", false, None::<&str>)?;
    let release = MenuItem::with_id(
        app,
        "release",
        RELEASE_SWITCH_KEYS_LABEL,
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let first_separator = PredefinedMenuItem::separator(app)?;
    let second_separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[
            &show,
            &settings,
            &profiles,
            &first_separator,
            &status,
            &disconnect,
            &release,
            &second_separator,
            &quit,
        ],
    )?;
    let controller = TrayController {
        status,
        disconnect,
        release,
        cache: TrayCache::default(),
    };
    controller.sync(&app.state::<AppModel>().snapshot());
    app.manage(controller);
    let icon = tray_icon::TrayIcon::new();
    let builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .show_menu_on_left_click(show_tray_menu_on_left_click())
        .tooltip("Switchify PC");
    let builder = if icon.is_template() {
        builder.icon_templated(icon.image())
    } else {
        builder.icon(icon.image())
    };
    let builder = builder.on_menu_event(|app, event| match event.id.as_ref() {
        "show" => {
            show_main_window(app, None);
        }
        "settings" => show_main_window(app, Some("settings")),
        "profiles" => show_main_window(app, Some("profiles")),
        "disconnect" => {
            if let Err(error) = disconnect_all_inner(app) {
                let model = app.state::<AppModel>();
                state::set_activity(
                    &model.shared,
                    ActivityKind::Error,
                    format!("Disconnect failed: {error}"),
                );
                state::emit_state(app, &model.shared);
            }
        }
        "release" => {
            let model = app.state::<AppModel>();
            let released = !model.snapshot().switch_keys_released;
            set_switch_keys_released_inner(app, &model, released);
        }
        "quit" => {
            request_profile_exit(app, ProfileExitAction::Quit);
        }
        _ => {}
    });
    #[cfg(target_os = "windows")]
    let builder = builder.on_tray_icon_event(|tray, event| {
        if matches!(
            event,
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            }
        ) {
            show_main_window(tray.app_handle(), None);
        }
    });
    builder.build(app)?;
    icon.follow_system(app.handle());
    Ok(())
}

// tao tracks focus with a flag flipped by WM_SETFOCUS and WM_KILLFOCUS on the
// top-level window, but keyboard focus lives in the WebView2 child, so after the
// first click inside the page `is_focused` stays false while the app is plainly
// in front. Ask the shell which window is in the foreground instead.
fn main_window_focused(window: &tauri::WebviewWindow) -> Result<bool, String> {
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        let hwnd = window.hwnd().map_err(|e| e.to_string())?;
        // SAFETY: GetForegroundWindow takes no arguments and only reads shell state.
        let foreground = unsafe { GetForegroundWindow() };
        Ok(foreground as isize == hwnd.0 as isize)
    }
    #[cfg(not(target_os = "windows"))]
    {
        window.is_focused().map_err(|e| e.to_string())
    }
}
fn require_main(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Switch settings are available only in the main window.".into());
    }
    Ok(())
}
#[tauri::command]
fn get_remote_switches(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<remote_scan::Config, String> {
    require_main(&window)?;
    Ok(remote_scan::config(&app))
}
#[tauri::command]
fn save_remote_switches(
    window: tauri::WebviewWindow,
    app: AppHandle,
    config: remote_scan::Config,
) -> Result<remote_scan::Config, String> {
    require_main(&window)?;
    if switch_practice::active(&app) {
        return Err("Finish practice before changing switches.".into());
    }
    remote_scan::save(&app, config)
}
#[tauri::command]
fn begin_switch_practice(
    window: tauri::WebviewWindow,
    app: AppHandle,
    remote: bool,
) -> Result<switch_practice::View, String> {
    require_main(&window)?;
    if !main_window_focused(&window)? {
        return Err("Focus Switchify before testing switches.".into());
    }
    switch_practice::begin(&app, remote)
}
#[tauri::command]
fn get_switch_practice(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<switch_practice::View, String> {
    require_main(&window)?;
    Ok(switch_practice::view(&app))
}
#[tauri::command]
fn end_switch_practice(window: tauri::WebviewWindow, app: AppHandle) -> Result<(), String> {
    require_main(&window)?;
    switch_practice::end(&app);
    Ok(())
}

#[tauri::command]
fn get_switches(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<switch_runtime::View, String> {
    require_main(&window)?;
    Ok(app.state::<switch_runtime::Controller>().view())
}
#[tauri::command]
fn save_switches(
    window: tauri::WebviewWindow,
    app: AppHandle,
    settings: switches::Settings,
) -> Result<switch_runtime::View, String> {
    require_main(&window)?;
    if switch_practice::active(&app) {
        return Err("Finish practice before changing switches.".into());
    }
    // Sync commands run on the main thread, which pausing the overlay needs.
    point_scan_runtime::pause(&app);
    let view = app
        .state::<switch_runtime::Controller>()
        .save(&app, settings)?;
    remote_scan::apply(&app);
    Ok(view)
}
#[tauri::command]
fn begin_switch_capture(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<switch_runtime::View, String> {
    require_main(&window)?;
    if !main_window_focused(&window)? {
        return Err("Focus Switchify PC before learning a switch.".into());
    }
    point_scan_prepare(&app)?;
    point_scan_runtime::interrupt(&app);
    app.state::<switch_runtime::Controller>()
        .begin_capture(&app)
}
#[tauri::command]
fn cancel_switch_capture(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<switch_runtime::View, String> {
    require_main(&window)?;
    let controller = app.state::<switch_runtime::Controller>();
    controller.cancel_capture(&app);
    Ok(controller.view())
}

#[tauri::command]
fn set_switch_keyboard_entry(
    window: tauri::WebviewWindow,
    app: AppHandle,
    active: bool,
) -> Result<switch_runtime::View, String> {
    require_main(&window)?;
    let switches = app.state::<switch_runtime::Controller>();
    if active {
        if switch_practice::active(&app) {
            return Err("Finish practice before typing with the keyboard.".into());
        }
        if remote_scan::active(&app) {
            return Err("Stop forwarding on Remote before typing with the keyboard.".into());
        }
        switches.begin_keyboard_entry(&app, || main_window_focused(&window))?;
    } else {
        switches.set_keyboard_entry(&app, false)?;
    }
    if active {
        point_scan_runtime::interrupt(&app);
    }
    // The controller has published any change.
    Ok(switches.view())
}

#[tauri::command]
fn get_point_scan(
    controller: State<'_, point_scan_runtime::Controller>,
) -> point_scan_runtime::View {
    controller.view()
}

#[tauri::command]
async fn configure_point_scan(
    app: AppHandle,
    config: point_scan::Config,
) -> Result<point_scan_runtime::View, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let result = if switch_practice::active(&handle) {
            Err("Finish practice before changing scanning settings.".into())
        } else {
            point_scan_runtime::configure(&handle, config)
        };
        let _ = tx.send(result);
    })
    .map_err(|e| e.to_string())?;
    rx.await
        .map_err(|_| "Point scan configuration was cancelled.".to_string())?
}

#[tauri::command]
async fn set_keyboard_layout(
    app: AppHandle,
    layout: point_scan::KeyboardLayout,
) -> Result<point_scan_runtime::View, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let handle = app.clone();
    app.run_on_main_thread(move || {
        let result = if switch_practice::active(&handle) {
            Err("Finish practice before changing scanning settings.".into())
        } else {
            scanning_runtime::update_point_setting(
                &handle,
                scan_menu::Setting::KeyboardLayout(layout),
            )
            .map(|()| handle.state::<point_scan_runtime::Controller>().view())
        };
        let _ = tx.send(result);
    })
    .map_err(|e| e.to_string())?;
    rx.await
        .map_err(|_| "Keyboard layout change was cancelled.".to_string())?
}

/// Pure environment check, safe to call every tick while scanning is off.
fn point_scan_ready(app: &AppHandle) -> Result<(), String> {
    if app.state::<switch_runtime::Controller>().keyboard_entry() {
        return Err(switch_runtime::KEYBOARD_ENTRY_MESSAGE.into());
    }
    if switch_practice::active(app) {
        return Err("Finish switch practice before scanning or editing switches.".into());
    }
    let state = app.state::<AppModel>().snapshot();
    if state.bluetooth == state::BluetoothState::Connected && !remote_scan::active(app) {
        return Err("Local scanning pauses while a mobile device is connected.".into());
    }
    if state.accessibility != state::AccessibilityState::Granted {
        return Err("Grant input access before using point scan.".into());
    }
    Ok(())
}

fn point_scan_prepare(app: &AppHandle) -> Result<(), String> {
    point_scan_ready(app)?;
    app.state::<dwell::DwellController>().cancel(app);
    platform_stop_mouse_repeat(app);
    Ok(())
}

pub fn run() {
    if prediction::worker::run_from_args() {
        return;
    }
    #[cfg(target_os = "windows")]
    if switch_input::run_worker_from_args() {
        return;
    }
    // Before anything else opens, so the elevated copy never takes the
    // single-instance lock from the one Explorer starts (#1564).
    #[cfg(target_os = "windows")]
    if windows_installer_launch::hand_off_from_installer() {
        return;
    }
    #[cfg(target_os = "macos")]
    if macos_relaunch::run_from_args() {
        return;
    }
    let model = AppModel::new();
    #[cfg(target_os = "macos")]
    if let Some(error) = macos_relaunch::take_failure() {
        state::set_activity(
            &model.shared,
            ActivityKind::Error,
            format!("The installed update could not restart automatically: {error}"),
        );
        model.record_updater("failed", Some(&error));
    }
    let shared = model.shared.clone();
    let overlay_shared = shared.clone();
    let modifier_overlay_shared = shared.clone();
    tauri::Builder::default()
        .manage(panel_files::Queue::startup())
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if panel_files::forward(app, &args, &cwd) || !has_start_hidden_argument(&args) {
                show_main_window(app, None);
            }
        }))
        .plugin(
            tauri_plugin_autostart::Builder::new()
                .args(["--start-hidden"])
                .build(),
        )
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .manage(model)
        .manage(panel_transfer::Transfers::default())
        .manage(UpdateManager::<tauri_plugin_updater::Update>::default())
        .manage(PendingProfileExit::default())
        .manage(PendingNavigation::default())
        .manage(account::Account::install())
        .setup(move |app| {
            licensing::install(app.handle());
            app.manage(switch_practice::Controller::default());
            switch_runtime::install(app.handle());
            remote_scan::install(app.handle());
            custom_panels::install(app.handle());
            outside_changes::install(app.handle());
            prediction::delete_learned_words(app.handle());
            point_scan_runtime::install(app.handle());
            settings_sync::install(app.handle());
            text_size::install(app.handle());
            // Last of the panel parts: a request may refresh the scanner.
            panel_cli::install(app.handle());
            install_tray(app)?;
            if updater_is_configured(app.config().plugins.0.get("updater")) {
                let model = app.state::<AppModel>();
                publish_update(app.handle(), &model, UpdateView::idle());
                start_update_scheduler(app.handle().clone());
            }
            {
                let model = app.state::<AppModel>();
                let state = model.snapshot();
                model.telemetry.install_panic_hook();
                model
                    .telemetry
                    .start(&state.version, &state.capabilities.platform);
            }
            if let Some(theme) = app
                .get_webview_window("main")
                .and_then(|window| window.theme().ok())
            {
                panel_theme::set_system_light(theme == tauri::Theme::Light);
            }
            app.manage(overlay::CursorOverlay::install(
                app.handle().clone(),
                overlay_shared.clone(),
            ));
            app.manage(dwell::DwellController::default());
            app.manage(
                modifier_overlay::ModifierOverlay::install(
                    app.handle().clone(),
                    modifier_overlay_shared.clone(),
                )
                .map_err(std::io::Error::other)?,
            );
            platform_install(app.handle().clone(), shared.clone())
                .map_err(std::io::Error::other)?;
            #[cfg(target_os = "windows")]
            {
                let start_with_system = shared
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .state
                    .settings
                    .start_with_system;
                // Off the main thread: it can run schtasks, which stalled
                // launch for seconds (#1663).
                let repair_app = app.handle().clone();
                let repair_shared = shared.clone();
                windows_startup::repair_in_background(start_with_system, move |result| {
                    // Settings changes wait only for this part. Emitting can
                    // wait on the main thread (tray menu updates), so it runs
                    // after they are released.
                    let changed = match result {
                        Ok(repaired_enabled) if repaired_enabled != start_with_system => {
                            let model = repair_app.state::<AppModel>();
                            if let Err(error) = model.adopt_start_with_system(repaired_enabled) {
                                state::set_activity(
                                    &repair_shared,
                                    ActivityKind::Error,
                                    format!("Startup preference could not be migrated: {error}"),
                                );
                            }
                            true
                        }
                        Err(error) => {
                            state::set_activity(
                                &repair_shared,
                                ActivityKind::Error,
                                format!("Startup registration could not be repaired: {error}"),
                            );
                            true
                        }
                        _ => false,
                    };
                    move || {
                        if changed {
                            state::emit_state(&repair_app, &repair_shared);
                        }
                    }
                });
            }
            if !panel_files::pending(app.handle())
                && std::env::args_os().any(|arg| arg == "--start-hidden")
            {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // The panels follow the computer's light or dark setting through
            // the main window, which reports the change even while hidden.
            if let tauri::WindowEvent::ThemeChanged(theme) = event {
                if window.label() == "main" {
                    panel_theme::set_system_light(*theme == tauri::Theme::Light);
                }
            }
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Focused(false)) {
                window
                    .app_handle()
                    .state::<switch_runtime::Controller>()
                    .focus_lost(window.app_handle());
            }
            #[cfg(target_os = "macos")]
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Focused(true)) {
                let model = window.app_handle().state::<AppModel>();
                let requires_access =
                    model.snapshot().accessibility == state::AccessibilityState::Required;
                if requires_access {
                    let _ = macos::check_accessibility(window.app_handle(), &model.shared, false);
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                switch_practice::end(window.app_handle());
                api.prevent_close();
                request_profile_exit(window.app_handle(), ProfileExitAction::Hide);
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_switches,
            begin_switch_practice,
            get_switch_practice,
            end_switch_practice,
            get_remote_switches,
            save_remote_switches,
            save_switches,
            begin_switch_capture,
            cancel_switch_capture,
            set_switch_keyboard_entry,
            get_point_scan,
            configure_point_scan,
            set_keyboard_layout,
            get_app_state,
            check_licence,
            transfer_licence,
            redeem_licence,
            paste_licence,
            remove_licence,
            set_licence_recovery,
            check_accessibility,
            approve_pairing,
            reject_pairing,
            disconnect_all,
            set_switch_keys_released,
            modifier_overlay_ready,
            modifier_overlay_present,
            forget_device,
            save_settings,
            set_telemetry_consent,
            send_feedback,
            mark_setup_shown,
            complete_setup,
            list_switch_profiles,
            get_panel_actions,
            check_panel_action,
            list_custom_panels,
            review_panel_export,
            save_panel_export,
            review_panel_import,
            confirm_panel_import,
            cancel_panel_transfer,
            panel_file_pending,
            save_custom_panel,
            delete_custom_panel,
            list_outside_changes,
            get_command_line_tool,
            set_command_line_tool,
            list_builtin_panels,
            save_builtin_panel,
            reset_builtin_panel,
            list_panel_extras,
            save_panel_extras,
            try_panel,
            save_switch_profile,
            delete_switch_profile,
            complete_profile_exit,
            cancel_profile_exit,
            take_navigation_request,
            check_for_updates,
            download_update,
            cancel_update_download,
            install_update,
            export_diagnostics,
            get_account,
            get_account_status,
            request_sign_in_code,
            verify_sign_in_code,
            sign_in_with_google,
            cancel_sign_in,
            sign_out,
            delete_account,
            get_settings_sync,
            sync_settings_now,
            resolve_settings_sync
        ])
        .build(tauri::generate_context!())
        .expect("error while building Switchify PC")
        .run(panel_files::on_event);
}

fn has_start_hidden_argument(args: &[String]) -> bool {
    args.iter().any(|argument| argument == "--start-hidden")
}

#[cfg(target_os = "macos")]
fn platform_install(app: AppHandle, shared: state::SharedModel) -> Result<(), String> {
    macos::install(app, shared)
}
#[cfg(target_os = "macos")]
fn platform_shutdown(app: &AppHandle, shared: &state::SharedModel) {
    macos::shutdown(app, shared);
}
#[cfg(target_os = "macos")]
fn platform_check_accessibility(
    app: &AppHandle,
    shared: &state::SharedModel,
    prompt: bool,
) -> Result<(), String> {
    macos::check_accessibility(app, shared, prompt)
}
#[cfg(target_os = "macos")]
fn platform_approve_pairing(
    app: &AppHandle,
    shared: &state::SharedModel,
    request_id: &str,
) -> Result<(), String> {
    macos::approve_pairing(app, shared, request_id)
}
#[cfg(target_os = "macos")]
fn platform_reject_pairing(
    app: &AppHandle,
    shared: &state::SharedModel,
    request_id: &str,
) -> Result<(), String> {
    macos::reject_pairing(app, shared, request_id)
}
#[cfg(target_os = "macos")]
fn platform_disconnect_all(app: &AppHandle, shared: &state::SharedModel) -> Result<(), String> {
    macos::disconnect_all(app, shared)
}

#[cfg(target_os = "windows")]
fn platform_install(app: AppHandle, shared: state::SharedModel) -> Result<(), String> {
    windows_runtime::install(app, shared)
}
#[cfg(target_os = "windows")]
fn platform_shutdown(app: &AppHandle, shared: &state::SharedModel) {
    windows_runtime::shutdown(app, shared);
}
#[cfg(target_os = "windows")]
fn platform_check_accessibility(
    app: &AppHandle,
    shared: &state::SharedModel,
    prompt: bool,
) -> Result<(), String> {
    windows_runtime::check_accessibility(app, shared, prompt)
}
#[cfg(target_os = "windows")]
fn platform_approve_pairing(
    app: &AppHandle,
    shared: &state::SharedModel,
    request_id: &str,
) -> Result<(), String> {
    windows_runtime::approve_pairing(app, shared, request_id)
}
#[cfg(target_os = "windows")]
fn platform_reject_pairing(
    app: &AppHandle,
    shared: &state::SharedModel,
    request_id: &str,
) -> Result<(), String> {
    windows_runtime::reject_pairing(app, shared, request_id)
}
#[cfg(target_os = "windows")]
fn platform_disconnect_all(app: &AppHandle, shared: &state::SharedModel) -> Result<(), String> {
    windows_runtime::disconnect_all(app, shared)
}

#[cfg(test)]
mod tests {
    use super::{
        account_pairing_intent, has_start_hidden_argument, record_update_failure,
        updater_is_configured, validate_profile, PendingNavigation, PendingProfileExit,
        ProfileExitAction, TrayCache, TrayShown, TraySnapshot, NAVIGATE_REQUESTED_EVENT,
    };
    use crate::state::{AppModel, BluetoothState, SwitchBinding, SwitchProfile};
    use crate::storage::AppStorage;
    use serde_json::json;

    fn custom_profile() -> SwitchProfile {
        SwitchProfile {
            id: "3a393675-6434-4e50-a62f-d85ac24bcdf5".into(),
            version: 1,
            name: "Accessible controls".into(),
            provider: "mapped".into(),
            built_in: false,
            bindings: (1..=8)
                .map(|switch_id| SwitchBinding {
                    switch_id,
                    binding_type: "none".into(),
                    value: None,
                    keys: None,
                    click_count: None,
                })
                .collect(),
        }
    }

    #[test]
    fn update_checks_require_a_configured_endpoint() {
        assert!(!updater_is_configured(None));
        assert!(!updater_is_configured(Some(&json!({
            "endpoints": [],
            "pubkey": ""
        }))));
        assert!(!updater_is_configured(Some(&json!({
            "endpoints": ["https://updates.example.com/latest.json"],
            "pubkey": ""
        }))));
        assert!(updater_is_configured(Some(&json!({
            "endpoints": ["https://updates.example.com/latest.json"],
            "pubkey": "test-key"
        }))));
    }

    #[test]
    fn update_failures_are_sanitized_and_persisted() {
        let root = std::env::temp_dir().join(format!("switchify-update-{}", uuid::Uuid::new_v4()));
        let model = AppModel::with_storage_for_test(AppStorage::at(root.join("state.json")));
        let error = "feed failed /Users/person/private token=secret";

        assert_eq!(record_update_failure(&model, error), error);
        let event = model
            .diagnostics
            .events()
            .into_iter()
            .rev()
            .find(|event| event.category == "updater")
            .unwrap();
        assert_eq!(event.status, "failed");
        assert_eq!(
            event.detail.as_deref(),
            Some("feed failed [redacted] [redacted]")
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn hidden_start_requires_the_exact_argument() {
        assert!(has_start_hidden_argument(&[
            "switchify-pc.exe".into(),
            "--start-hidden".into()
        ]));
        assert!(!has_start_hidden_argument(&[
            "switchify-pc.exe".into(),
            "--start-hidden-now".into()
        ]));
    }

    #[test]
    fn profile_validation_identifies_invalid_and_duplicate_switches() {
        let mut profile = custom_profile();
        profile.bindings[0].binding_type = "shortcut".into();
        profile.bindings[0].keys = Some(vec!["Ctrl".into()]);
        assert_eq!(
            validate_profile(&profile),
            Err("Switch 1 binding is invalid.".into())
        );

        profile.bindings[0].keys = Some(vec!["Ctrl".into(), "K".into()]);
        profile.bindings[1].binding_type = "shortcut".into();
        profile.bindings[1].keys = Some(vec!["K".into(), "Ctrl".into()]);
        assert_eq!(
            validate_profile(&profile),
            Err("Switch 2 duplicates Switch 1.".into())
        );
    }

    #[test]
    fn profile_validation_identifies_the_name_field() {
        let mut profile = custom_profile();
        profile.name = "  ".into();
        assert_eq!(
            validate_profile(&profile),
            Err("Profile name is required.".into())
        );
    }

    #[test]
    fn profile_exit_requests_can_be_completed_or_cancelled() {
        let pending = PendingProfileExit::default();
        assert!(pending.begin(ProfileExitAction::Hide));
        assert!(!pending.begin(ProfileExitAction::Quit));
        assert_eq!(pending.take(), Some(ProfileExitAction::Hide));
        assert_eq!(pending.take(), None);

        assert!(pending.begin(ProfileExitAction::Quit));
        pending.cancel();
        assert_eq!(pending.take(), None);
    }

    #[test]
    fn tray_snapshot_tracks_connection_status_and_disconnect_availability() {
        let root = std::env::temp_dir().join(format!("switchify-tray-{}", uuid::Uuid::new_v4()));
        let model = AppModel::with_storage_for_test(AppStorage::at(root.join("state.json")));
        assert_eq!(
            TraySnapshot::from_state(&model.snapshot()),
            TraySnapshot {
                status: "Status: Starting Bluetooth".into(),
                can_disconnect: false,
                release_label: "Pause listening".into(),
            }
        );

        {
            let mut data = model.shared.lock().unwrap();
            data.state.bluetooth = BluetoothState::Advertising;
        }
        assert_eq!(
            TraySnapshot::from_state(&model.snapshot()),
            TraySnapshot {
                status: "Status: Ready to connect".into(),
                can_disconnect: false,
                release_label: "Pause listening".into(),
            }
        );

        {
            let mut data = model.shared.lock().unwrap();
            data.state.bluetooth = BluetoothState::Connected;
            data.state.connected_device_name = Some("Pixel".into());
        }
        assert_eq!(
            TraySnapshot::from_state(&model.snapshot()),
            TraySnapshot {
                status: "Status: Connected to Pixel".into(),
                can_disconnect: true,
                release_label: "Pause listening".into(),
            }
        );

        {
            let mut data = model.shared.lock().unwrap();
            data.state.switch_keys_released = true;
        }
        assert_eq!(
            TraySnapshot::from_state(&model.snapshot()),
            TraySnapshot {
                status: "Status: Connected to Pixel".into(),
                can_disconnect: true,
                release_label: "Resume listening".into(),
            }
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn tray_sync_only_mutates_values_that_changed() {
        let snapshot = |status: &str, can_disconnect| TraySnapshot {
            status: status.into(),
            can_disconnect,
            release_label: "Pause listening".into(),
        };
        let cache = TrayCache::default();
        // Records the setter calls made for one sync; `fail` makes them error.
        let sync = |next: TraySnapshot, fail: bool| {
            let calls = std::cell::RefCell::new(Vec::new());
            let result = |call: String| {
                calls.borrow_mut().push(call);
                if fail {
                    Err(())
                } else {
                    Ok(())
                }
            };
            cache.apply(
                next,
                |status| result(format!("text {status}")),
                |enabled| result(format!("enabled {enabled}")),
                |label| result(format!("release {label}")),
            );
            calls.into_inner()
        };
        assert_eq!(
            sync(snapshot("Status: Ready to connect", false), false),
            [
                "text Status: Ready to connect",
                "enabled false",
                "release Pause listening"
            ]
        );
        assert!(sync(snapshot("Status: Ready to connect", false), false).is_empty());
        assert_eq!(
            sync(snapshot("Status: Ready to connect", true), false),
            ["enabled true"]
        );
        assert_eq!(
            sync(snapshot("Status: Connected to Pixel", true), false),
            ["text Status: Connected to Pixel"]
        );
        assert_eq!(
            sync(
                TraySnapshot {
                    release_label: "Resume listening".into(),
                    ..snapshot("Status: Connected to Pixel", true)
                },
                false
            ),
            ["release Resume listening"]
        );
    }

    #[test]
    fn tray_sync_retries_a_value_whose_setter_failed() {
        let snapshot = TraySnapshot {
            status: "Status: Bluetooth is off".into(),
            can_disconnect: true,
            release_label: "Pause listening".into(),
        };
        let cache = TrayCache::default();
        let attempts = std::cell::Cell::new(0);
        cache.apply(
            snapshot.clone(),
            |_| {
                attempts.set(attempts.get() + 1);
                Err(())
            },
            |_| Ok(()),
            |_| Ok(()),
        );
        assert_eq!(
            *cache.shown(),
            TrayShown {
                status: None,
                can_disconnect: Some(true),
                release_label: Some("Pause listening".into()),
            }
        );
        cache.apply(
            snapshot.clone(),
            |_| {
                attempts.set(attempts.get() + 1);
                Ok(())
            },
            |_| -> Result<(), ()> { panic!("unchanged value was set again") },
            |_| -> Result<(), ()> { panic!("unchanged label was set again") },
        );
        assert_eq!(attempts.get(), 2);
        assert_eq!(
            *cache.shown(),
            TrayShown {
                status: Some(snapshot.status),
                can_disconnect: Some(true),
                release_label: Some(snapshot.release_label),
            }
        );
    }

    #[test]
    fn tray_navigation_uses_the_internal_navigation_event() {
        assert_eq!(NAVIGATE_REQUESTED_EVENT, "navigate-requested");
        let pending = PendingNavigation::default();
        pending.set("settings");
        pending.set("profiles");
        assert_eq!(pending.take().as_deref(), Some("profiles"));
        assert_eq!(pending.take(), None);
    }

    #[test]
    fn account_approval_requires_the_setting_and_the_consumed_request() {
        let root = std::env::temp_dir().join(format!(
            "switchify-account-pairing-{}",
            uuid::Uuid::new_v4()
        ));
        let model = AppModel::with_storage_for_test(AppStorage::at(root.join("state.json")));
        let mut data = model.shared.lock().unwrap();
        let desktop_id = data.state.desktop_id.clone();
        let request = |device_id: &str, nonce: &str| {
            json!({
                "version": 1,
                "id": "pair-1",
                "type": "pairing.request",
                "payload": {
                    "deviceId": device_id,
                    "deviceName": "Pixel",
                    "desktopId": desktop_id,
                    "requestNonce": nonce
                }
            })
            .to_string()
        };
        let now = crate::state::now_ms();
        data.engine
            .process_message(&request("android-1", "nonce-1"), now)
            .unwrap();
        let consumed = account_pairing_intent(&data, "pair-1", now).unwrap();
        assert_eq!(consumed.device_id, "android-1");
        assert_eq!(consumed.nonce, "nonce-1");

        data.state.settings.auto_approve_account_devices = false;
        assert_eq!(account_pairing_intent(&data, "pair-1", now), None);
        data.state.settings.auto_approve_account_devices = true;

        // A request that reuses the ID after the first was cancelled does not
        // match the intent consumed for the first.
        data.engine.cancel_all_pairings();
        data.engine
            .process_message(&request("android-2", "nonce-2"), now)
            .unwrap();
        assert_ne!(
            account_pairing_intent(&data, "pair-1", now),
            Some(consumed.clone())
        );

        data.engine.approve_pairing("pair-1", now).unwrap();
        assert_eq!(account_pairing_intent(&data, "pair-1", now), None);
        drop(data);
        let _ = std::fs::remove_dir_all(root);
    }
}
