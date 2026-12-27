use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use enigo::Enigo;
use tauri::{AppHandle, Manager};
use windows::core::{IInspectable, Ref, GUID, HSTRING};
use windows::Devices::Bluetooth::BluetoothError;
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristicProperties, GattCommunicationStatus, GattLocalCharacteristic,
    GattLocalCharacteristicParameters, GattProtectionLevel, GattReadRequestedEventArgs,
    GattServiceProvider, GattServiceProviderAdvertisementStatus,
    GattServiceProviderAdvertisementStatusChangedEventArgs,
    GattServiceProviderAdvertisingParameters, GattSubscribedClient, GattWriteOption,
    GattWriteRequestedEventArgs,
};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Foundation::{Deferral, TypedEventHandler};
use windows::Security::Cryptography::CryptographicBuffer;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

use crate::ble_lifecycle::{RecoveryCoordinator, RECOVERY_DEADLINE, RECOVERY_DELAYS};
use crate::desktop_dispatch::{DesktopHost, Dispatched};
use crate::display_navigation::{self, NavigationError};
use crate::dwell::DwellController;
use crate::input::{execute_dwell_click, DesktopInput, MobileTypingRoute, PointerFeedback};
use crate::modifier_overlay::ModifierOverlay;
use crate::mouse_repeat::{
    self, ActiveRepeat, MouseRepeatController, RepeatCommand, RepeatInput, RepeatKey, RepeatStop,
    StartPlan, TickOutcome,
};
use crate::overlay::CursorOverlay;
use crate::phone_messages::SubscriberChange;
use crate::protocol::{
    bluetooth_status_payload, create_notification_frames, AuthenticatedConnection, DesktopCommand,
    MouseButton, NotificationTarget, OutboundDelivery, OutboundMessage, OutboundQueue,
    PairingCentralRegistry, PointerProfile,
};
use crate::state::{
    emit_state, set_activity, AccessibilityState, ActivityKind, AppModel, BluetoothState,
    SharedModel,
};
use crate::windows_power::{PowerCycle, PowerMonitor, PowerSignal};

const SERVICE_UUID: GUID = GUID::from_u128(0x7a78f7e8_1d6d_4d92_9ef0_1f89d3db21f4);
const RX_UUID: GUID = GUID::from_u128(0x7a78f7e9_1d6d_4d92_9ef0_1f89d3db21f4);
const TX_UUID: GUID = GUID::from_u128(0x7a78f7ea_1d6d_4d92_9ef0_1f89d3db21f4);
const STATUS_UUID: GUID = GUID::from_u128(0x7a78f7eb_1d6d_4d92_9ef0_1f89d3db21f4);
const NOTIFICATION_BYTES: usize = 160;
const NOTIFICATION_DELIVERY_ERROR: &str = "Bluetooth notification could not be delivered.";
const ADVERTISEMENT_STARTUP_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
struct NotificationQueueState {
    subscribed: bool,
    subscriber_count: u32,
    queue: OutboundQueue,
    shutdown: bool,
}

#[derive(Debug, Default)]
struct NotificationQueueInner {
    state: Mutex<NotificationQueueState>,
    ready: tokio::sync::Notify,
}

#[derive(Clone, Debug, Default)]
struct NotificationDispatcher {
    inner: Arc<NotificationQueueInner>,
}

impl NotificationDispatcher {
    #[cfg(test)]
    fn subscribers_changed(&self, subscriber_count: u32, maximum_encoded_bytes: usize) {
        self.update_subscribers(
            subscriber_count,
            maximum_encoded_bytes,
            HashMap::new(),
            true,
        );
    }

    #[cfg(test)]
    fn subscribers_refreshed(&self, subscriber_count: u32, maximum_encoded_bytes: usize) {
        self.update_subscribers(
            subscriber_count,
            maximum_encoded_bytes,
            HashMap::new(),
            false,
        );
    }

    /// Records the subscribed clients. `centrals` holds the clients whose
    /// transport identity is known, with each one's notification size.
    fn update_subscribers(
        &self,
        subscriber_count: u32,
        maximum_encoded_bytes: usize,
        centrals: HashMap<String, usize>,
        subscriber_list_changed: bool,
    ) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if subscriber_count == 0 {
            Self::invalidate_locked(&mut state);
        } else {
            // When a client's identity briefly cannot be read and no client
            // left, keep the identities already known so a queued reply to
            // that client, such as a pairing approval, is not discarded. Its
            // size is unknown too, so it gets no more than the smallest size.
            let mut centrals = centrals;
            if (centrals.len() as u64) < u64::from(subscriber_count)
                && subscriber_count >= state.subscriber_count
            {
                for (central_id, &size) in state.queue.centrals() {
                    centrals
                        .entry(central_id.clone())
                        .or_insert(size.min(maximum_encoded_bytes));
                }
            }
            // A client may have joined even when its identity is unknown:
            // treat a growing or reshuffled list as a join.
            let joined = !state.subscribed
                || subscriber_count > state.subscriber_count
                || (subscriber_list_changed && subscriber_count == state.subscriber_count);
            state
                .queue
                .update_subscribers(maximum_encoded_bytes, centrals, joined);
            state.subscribed = true;
            state.subscriber_count = subscriber_count;
        }
    }

    fn disconnect(&self) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::invalidate_locked(&mut state);
    }

    fn shutdown(&self) {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Self::invalidate_locked(&mut state);
        state.shutdown = true;
        drop(state);
        self.inner.ready.notify_waiters();
    }

    fn invalidate_locked(state: &mut NotificationQueueState) {
        state.queue.invalidate();
        state.subscribed = false;
        state.subscriber_count = 0;
    }

    fn enqueue(&self, message: &str, target: NotificationTarget) -> Result<(), String> {
        let delivery = {
            let state = self
                .inner
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !state.subscribed {
                return Err("No mobile device is subscribed for notifications.".into());
            }
            state.queue.delivery()
        };
        let frames = create_notification_frames(message, delivery.maximum_encoded_bytes)?;
        self.enqueue_frames_for(Some(delivery), frames, target)
    }

    #[cfg(test)]
    fn enqueue_frames(&self, frames: Vec<Vec<u8>>) -> Result<(), String> {
        self.enqueue_frames_for(None, frames, NotificationTarget::AllSubscribers)
    }

    fn enqueue_frames_for(
        &self,
        expected_delivery: Option<OutboundDelivery>,
        frames: Vec<Vec<u8>>,
        target: NotificationTarget,
    ) -> Result<(), String> {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !state.subscribed {
            return Err("No mobile device is subscribed for notifications.".into());
        }
        state.queue.push_frames(expected_delivery, frames, target)?;
        drop(state);
        self.inner.ready.notify_one();
        Ok(())
    }

    async fn next_message(&self) -> Option<OutboundMessage> {
        loop {
            let notified = self.inner.ready.notified();
            let (message, shutdown) = {
                let mut state = self
                    .inner
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                (state.queue.pop_message(), state.shutdown)
            };
            if let Some(message) = message {
                return Some(message);
            }
            if shutdown {
                return None;
            }
            notified.await;
        }
    }

    fn is_current(&self, delivery: &OutboundDelivery, target: &NotificationTarget) -> bool {
        let state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.subscribed && state.queue.is_current(delivery, target)
    }

    #[cfg(test)]
    fn delivery(&self) -> OutboundDelivery {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .queue
            .delivery()
    }

    fn has_central(&self, central_id: &str) -> bool {
        let state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.subscribed && state.queue.centrals().contains_key(central_id)
    }

    #[cfg(test)]
    fn queued_frames(&self) -> usize {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .queue
            .queued_frames()
    }
}

fn select_notification_bytes(
    subscriber_limits: impl IntoIterator<Item = Option<u16>>,
) -> Option<usize> {
    subscriber_limits
        .into_iter()
        .map(effective_notification_bytes)
        .min()
}

/// A client's notification size, falling back to the protocol frame size
/// when Windows does not report one.
fn effective_notification_bytes(limit: Option<u16>) -> usize {
    match limit {
        Some(limit) if limit > 0 => usize::from(limit),
        _ => NOTIFICATION_BYTES,
    }
}

/// One read of the subscribed clients.
struct SubscriptionRead {
    count: u32,
    /// The smallest notification size among the clients.
    notification_bytes: usize,
    /// The identities that could be read. Partial when Windows could not
    /// report one; compare its length with `count`.
    ids: HashSet<String>,
}

fn refresh_notification_subscription(
    tx: &GattLocalCharacteristic,
    notifications: &NotificationDispatcher,
    subscriber_list_changed: bool,
) -> Result<SubscriptionRead, String> {
    let clients = tx.SubscribedClients().map_err(|error| error.to_string())?;
    let subscriber_count = clients.Size().map_err(|error| error.to_string())?;
    let mut limits = Vec::with_capacity(subscriber_count as usize);
    let mut centrals = HashMap::with_capacity(subscriber_count as usize);
    for index in 0..subscriber_count {
        let client = clients.GetAt(index).ok();
        let limit = client
            .as_ref()
            .and_then(|client| client.MaxNotificationSize().ok());
        limits.push(limit);
        if let Some(central_id) = client.as_ref().and_then(subscribed_client_id) {
            centrals.insert(central_id, effective_notification_bytes(limit));
        }
    }
    let maximum_encoded_bytes = select_notification_bytes(limits).unwrap_or(NOTIFICATION_BYTES);
    let ids = centrals.keys().cloned().collect();
    notifications.update_subscribers(
        subscriber_count,
        maximum_encoded_bytes,
        centrals,
        subscriber_list_changed,
    );
    Ok(SubscriptionRead {
        count: subscriber_count,
        notification_bytes: maximum_encoded_bytes,
        ids,
    })
}

async fn run_notification_worker<SendFrame, SendFuture, ReportError>(
    dispatcher: NotificationDispatcher,
    mut send_frame: SendFrame,
    mut report_error: ReportError,
) where
    SendFrame: FnMut(Vec<u8>, NotificationTarget) -> SendFuture,
    SendFuture: Future<Output = Result<(), String>>,
    ReportError: FnMut(&str),
{
    while let Some(message) = dispatcher.next_message().await {
        let (delivery, frames, target) = message.into_parts();
        let frame_count = frames.len();
        let mut cut_off = false;
        for (index, frame) in frames.into_iter().enumerate() {
            if !dispatcher.is_current(&delivery, &target) {
                cut_off = index > 0;
                break;
            }
            let result = send_frame(frame, target.clone()).await;
            if !dispatcher.is_current(&delivery, &target) {
                cut_off = index + 1 < frame_count;
                break;
            }
            if result.is_err() {
                report_error(NOTIFICATION_DELIVERY_ERROR);
                break;
            }
        }
        // A message for one phone, such as a pairing approval, that was cut
        // off mid-send while the phone is still connected is reported. A
        // phone that left needs no report.
        if let NotificationTarget::Central(central_id) = &target {
            if cut_off && dispatcher.has_central(central_id) {
                report_error(NOTIFICATION_DELIVERY_ERROR);
            }
        }
    }
}

fn validate_notification_statuses(
    statuses: impl IntoIterator<Item = GattCommunicationStatus>,
) -> Result<(), String> {
    let mut statuses = statuses.into_iter().peekable();
    if statuses.peek().is_none()
        || statuses.any(|status| status != GattCommunicationStatus::Success)
    {
        return Err(NOTIFICATION_DELIVERY_ERROR.into());
    }
    Ok(())
}

/// The transport identity of a subscribed client: its GATT session's device id.
fn subscribed_client_id(client: &GattSubscribedClient) -> Option<String> {
    client
        .Session()
        .and_then(|session| session.DeviceId())
        .and_then(|device| device.Id())
        .ok()
        .map(|id| id.to_string_lossy())
}

fn subscribed_client_ids(tx: &GattLocalCharacteristic) -> Result<HashSet<String>, String> {
    let clients = tx.SubscribedClients().map_err(|error| error.to_string())?;
    let count = clients.Size().map_err(|error| error.to_string())?;
    let mut ids = HashSet::with_capacity(count as usize);
    for index in 0..count {
        if let Some(id) = clients
            .GetAt(index)
            .ok()
            .as_ref()
            .and_then(subscribed_client_id)
        {
            ids.insert(id);
        }
    }
    Ok(ids)
}

fn find_subscribed_client(
    tx: &GattLocalCharacteristic,
    central_id: &str,
) -> Result<GattSubscribedClient, String> {
    let clients = tx.SubscribedClients().map_err(|error| error.to_string())?;
    let count = clients.Size().map_err(|error| error.to_string())?;
    (0..count)
        .filter_map(|index| clients.GetAt(index).ok())
        .find(|client| subscribed_client_id(client).as_deref() == Some(central_id))
        .ok_or_else(|| "The device that asked to pair is no longer connected.".to_string())
}

async fn send_notification_frame(
    tx: &GattLocalCharacteristic,
    frame: Vec<u8>,
    target: NotificationTarget,
) -> Result<(), String> {
    let buffer = CryptographicBuffer::CreateFromByteArray(&frame)
        .map_err(|_| NOTIFICATION_DELIVERY_ERROR.to_string())?;
    if let NotificationTarget::Central(central_id) = &target {
        // Pairing responses carry the token, so they go to the requesting
        // central only and are never widened to a broadcast.
        let client = find_subscribed_client(tx, central_id)?;
        let status = tx
            .NotifyValueForSubscribedClientAsync(&buffer, &client)
            .map_err(|_| NOTIFICATION_DELIVERY_ERROR.to_string())?
            .await
            .and_then(|result| result.Status())
            .map_err(|_| NOTIFICATION_DELIVERY_ERROR.to_string())?;
        return validate_notification_statuses([status]);
    }
    let results = tx
        .NotifyValueAsync(&buffer)
        .map_err(|_| NOTIFICATION_DELIVERY_ERROR.to_string())?
        .await
        .map_err(|_| NOTIFICATION_DELIVERY_ERROR.to_string())?;
    let result_count = results
        .Size()
        .map_err(|_| NOTIFICATION_DELIVERY_ERROR.to_string())?;
    let mut statuses = Vec::with_capacity(result_count as usize);
    for index in 0..result_count {
        statuses.push(
            results
                .GetAt(index)
                .and_then(|result| result.Status())
                .map_err(|_| NOTIFICATION_DELIVERY_ERROR.to_string())?,
        );
    }
    validate_notification_statuses(statuses)
}

struct WindowsRuntime {
    generation: u64,
    provider: GattServiceProvider,
    _rx: GattLocalCharacteristic,
    _tx: GattLocalCharacteristic,
    notifications: NotificationDispatcher,
    _status: GattLocalCharacteristic,
    input: DesktopInput<Enigo>,
    repeats: MouseRepeatController,
}

struct NotificationWorkerGuard(Option<NotificationDispatcher>);

impl NotificationWorkerGuard {
    fn new(dispatcher: NotificationDispatcher) -> Self {
        Self(Some(dispatcher))
    }

    fn disarm(&mut self) {
        self.0 = None;
    }
}

impl Drop for NotificationWorkerGuard {
    fn drop(&mut self) {
        if let Some(dispatcher) = self.0.take() {
            dispatcher.shutdown();
        }
    }
}

impl Drop for WindowsRuntime {
    fn drop(&mut self) {
        self.notifications.shutdown();
        let _ = self.provider.StopAdvertising();
        let _ = self.input.release_all();
        self.input.end_control_session();
    }
}

static RUNTIME: OnceLock<Mutex<Option<WindowsRuntime>>> = OnceLock::new();
fn runtime() -> &'static Mutex<Option<WindowsRuntime>> {
    RUNTIME.get_or_init(|| Mutex::new(None))
}

struct RadioSubscription {
    radio: Radio,
    token: i64,
}

impl Drop for RadioSubscription {
    fn drop(&mut self) {
        let _ = self.radio.RemoveStateChanged(self.token);
    }
}

struct WindowsPlatform {
    lifecycle: Arc<Mutex<RecoveryCoordinator>>,
    _power_monitor: PowerMonitor,
    radio: Option<RadioSubscription>,
}

static PLATFORM: OnceLock<Mutex<Option<WindowsPlatform>>> = OnceLock::new();

fn platform() -> &'static Mutex<Option<WindowsPlatform>> {
    PLATFORM.get_or_init(|| Mutex::new(None))
}

fn generation_is_current(lifecycle: &Arc<Mutex<RecoveryCoordinator>>, generation: u64) -> bool {
    lifecycle
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .is_current(generation)
}

fn runtime_generation_is_current(generation: u64) -> bool {
    runtime()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .is_some_and(|runtime| runtime.generation == generation)
}

fn take_runtime() {
    let old = runtime()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take();
    drop(old);
}

/// Whether a process named like the frozen C# app, other than this one, is
/// among `processes` (image name and process id).
fn has_other_switchify_process(processes: &[(String, u32)], current_pid: u32) -> bool {
    processes.iter().any(|(image_name, process_id)| {
        image_name.eq_ignore_ascii_case("Switchify PC.exe") && *process_id != current_pid
    })
}

/// Image names and process ids of the running processes, read from a
/// snapshot in this process rather than by starting `tasklist`.
fn running_processes() -> std::io::Result<Vec<(String, u32)>> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    // SAFETY: CreateToolhelp32Snapshot takes only values; the result is checked
    // against INVALID_HANDLE_VALUE below and closed at the end of this function.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(std::io::Error::last_os_error());
    }
    let mut processes = Vec::new();
    // SAFETY: PROCESSENTRY32W is a plain C struct of integers and arrays, for which
    // all zeros is a valid value.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: `snapshot` is the valid snapshot handle opened above, and `entry` is a
    // live local whose `dwSize` is set, so the call writes within it.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        let name = &entry.szExeFile;
        let length = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        processes.push((
            String::from_utf16_lossy(&name[..length]),
            entry.th32ProcessID,
        ));
        // SAFETY: same as Process32FirstW: `snapshot` stays open until after the loop,
        // and `entry` is a live local with `dwSize` set.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: `snapshot` is the valid handle opened above, no longer used and closed
    // only here.
    unsafe { CloseHandle(snapshot) };
    Ok(processes)
}

/// Held by the copy of Switchify PC that runs Bluetooth. It is in the
/// global namespace so a copy in another session, including another
/// user's, sees it. The app's own workers never open it.
const BLUETOOTH_OWNER: &str = r"Global\com.enaboapps.switchify.pc.bluetooth";

/// An open handle to a named mutex that no other process had open.
struct Owner(windows_sys::Win32::Foundation::HANDLE);
// SAFETY: `Owner` alone owns a mutex handle and only closes it; kernel handles may
// be closed from any thread, and named-mutex ownership here is by the open handle, not
// by acquiring the mutex on a particular thread.
unsafe impl Send for Owner {}
// SAFETY: `Owner` exposes no methods that use the handle, so shared references
// cannot touch it.
unsafe impl Sync for Owner {}
impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: `self.0` is the mutex handle this `Owner` was given by `own`, which
        // owns it alone; `Drop` closes it exactly once.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

enum Own {
    Mine(Owner),
    /// Another process has it open, even one whose security keeps this
    /// process from opening it.
    Taken,
    /// It could not be checked. Bluetooth is never blocked for this.
    Unknown,
}

fn own(name: &str) -> Own {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 name that outlives the call; null
    // security attributes give the default descriptor.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    // SAFETY: GetLastError only reads this thread's last error value, here set by
    // CreateMutexW just above.
    let error = unsafe { GetLastError() };
    if handle.is_null() {
        return if error == ERROR_ACCESS_DENIED {
            Own::Taken
        } else {
            Own::Unknown
        };
    }
    if error == ERROR_ALREADY_EXISTS {
        // SAFETY: `handle` is the non-null mutex handle CreateMutexW just returned; it is
        // not wrapped in `Owner`, so it is closed only here.
        unsafe { CloseHandle(handle) };
        return Own::Taken;
    }
    Own::Mine(Owner(handle))
}

/// Claims Bluetooth for this copy until it exits. False when another copy
/// of Switchify PC, in any session, already has it.
fn claim_bluetooth() -> bool {
    static CLAIM: Mutex<Option<Owner>> = Mutex::new(None);
    let mut claim = CLAIM.lock().unwrap_or_else(|p| p.into_inner());
    if claim.is_some() {
        return true;
    }
    match own(BLUETOOTH_OWNER) {
        Own::Mine(owner) => {
            *claim = Some(owner);
            true
        }
        Own::Taken => false,
        Own::Unknown => true,
    }
}

/// The frozen C# app, which also serves the Switchify Bluetooth service.
/// Starting `tasklist` here made Windows create a console for it, which
/// could hold the main thread for seconds at launch (#1663).
fn another_switchify_app_is_running() -> bool {
    running_processes()
        .is_ok_and(|processes| has_other_switchify_process(&processes, std::process::id()))
}

pub fn install(app: AppHandle, shared: SharedModel) -> Result<(), String> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .state
        .accessibility = AccessibilityState::Granted;
    if another_switchify_app_is_running() || !claim_bluetooth() {
        shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .state
            .bluetooth = BluetoothState::Conflict;
        set_activity(
            &shared,
            ActivityKind::Info,
            "Close the other Switchify PC app to use Bluetooth.",
        );
        emit_state(&app, &shared);
        return Ok(());
    }
    let lifecycle = Arc::new(Mutex::new(RecoveryCoordinator::default()));
    let generation = lifecycle
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .begin_initial();
    let (power_sender, mut power_receiver) = tokio::sync::mpsc::unbounded_channel();
    let power_monitor = PowerMonitor::spawn(power_sender)?;
    *platform()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(WindowsPlatform {
        lifecycle: lifecycle.clone(),
        _power_monitor: power_monitor,
        radio: None,
    });

    let power_app = app.clone();
    let power_shared = shared.clone();
    let power_lifecycle = lifecycle.clone();
    tauri::async_runtime::spawn(async move {
        // Radio callbacks mutate the Bluetooth coordinator independently of
        // sleep. They must never suppress local switch wake recovery.
        let mut power_cycle = PowerCycle::default();
        while let Some(signal) = power_receiver.recv().await {
            let new_cycle = power_cycle.accept(signal);
            handle_power_signal(
                power_app.clone(),
                power_shared.clone(),
                power_lifecycle.clone(),
                signal,
                new_cycle,
            );
        }
    });
    tauri::async_runtime::spawn(register_radio_monitor(
        app.clone(),
        shared.clone(),
        lifecycle.clone(),
    ));
    spawn_recovery(app, shared, lifecycle, generation);
    Ok(())
}

fn bluetooth_resume_generation(
    lifecycle: &mut RecoveryCoordinator,
    new_cycle: bool,
    now: Instant,
) -> Option<u64> {
    if new_cycle {
        lifecycle.resume(now)
    } else {
        // A later interactive wake must leave healthy/in-flight recovery
        // alone, but retry a failed unattended wake when the user returns.
        lifecycle.recover_from_terminal()
    }
}

fn handle_power_signal(
    app: AppHandle,
    shared: SharedModel,
    lifecycle: Arc<Mutex<RecoveryCoordinator>>,
    signal: PowerSignal,
    new_cycle: bool,
) {
    match signal {
        PowerSignal::DisplayOn => {
            // Modern Standby may bypass classic suspend/resume broadcasts.
            // Only refresh local input: a monitor power cycle alone should
            // not discard a healthy phone connection or restart Bluetooth.
            if let Some(switches) = app.try_state::<crate::switch_runtime::Controller>() {
                switches.display_returned();
            }
        }
        PowerSignal::Suspend => {
            lifecycle
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .suspend();
            reset_transport(&app, &shared, BluetoothState::Initializing);
            set_activity(
                &shared,
                ActivityKind::Info,
                "Bluetooth paused while the PC sleeps.",
            );
            emit_state(&app, &shared);
            // Last: this may wait on the main thread finishing a capture
            // start, and Bluetooth must already be paused by then.
            if let Some(switches) = app.try_state::<crate::switch_runtime::Controller>() {
                switches.suspend();
            }
        }
        PowerSignal::ResumeAutomatic | PowerSignal::ResumeInteractive => {
            if new_cycle {
                if let Some(switches) = app.try_state::<crate::switch_runtime::Controller>() {
                    switches.resume();
                }
            }
            let generation = bluetooth_resume_generation(
                &mut lifecycle
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
                new_cycle,
                Instant::now(),
            );
            if let Some(generation) = generation {
                reset_transport(&app, &shared, BluetoothState::Initializing);
                spawn_recovery(app, shared, lifecycle, generation);
            }
        }
    }
}

fn spawn_recovery(
    app: AppHandle,
    shared: SharedModel,
    lifecycle: Arc<Mutex<RecoveryCoordinator>>,
    generation: u64,
) {
    tauri::async_runtime::spawn(async move {
        let recovery = async {
            let mut last_error = "Bluetooth did not become ready.".to_string();
            let started_at = tokio::time::Instant::now();
            for delay in RECOVERY_DELAYS {
                if !generation_is_current(&lifecycle, generation) {
                    return None;
                }
                if !delay.is_zero() {
                    tokio::time::sleep_until(started_at + delay).await;
                }
                if !generation_is_current(&lifecycle, generation) {
                    return None;
                }
                if let Some(RadioState::Off) = current_bluetooth_radio_state() {
                    lifecycle
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .mark_terminal(generation);
                    set_bluetooth_state(
                        &app,
                        &shared,
                        BluetoothState::PoweredOff,
                        ActivityKind::Info,
                        "Bluetooth is off. Switch it on to resume advertising.",
                    );
                    return None;
                }
                match start_gatt(app.clone(), shared.clone(), lifecycle.clone(), generation).await {
                    Ok(()) => return None,
                    Err(error) => {
                        last_error = error;
                        take_runtime();
                    }
                }
            }
            Some(last_error)
        };
        let last_error = match tokio::time::timeout(RECOVERY_DEADLINE, recovery).await {
            Ok(Some(error)) => error,
            Ok(None) => return,
            Err(_) => {
                if generation_is_current(&lifecycle, generation) {
                    take_runtime();
                }
                format!(
                    "Bluetooth recovery exceeded the {}-second deadline.",
                    RECOVERY_DEADLINE.as_secs()
                )
            }
        };
        if lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .mark_terminal(generation)
        {
            set_bluetooth_state(
                &app,
                &shared,
                BluetoothState::Error,
                ActivityKind::Error,
                format!("Bluetooth could not recover after resume: {last_error}"),
            );
        }
    });
}

async fn register_radio_monitor(
    app: AppHandle,
    shared: SharedModel,
    lifecycle: Arc<Mutex<RecoveryCoordinator>>,
) {
    let Ok(operation) = Radio::GetRadiosAsync() else {
        return;
    };
    let Ok(radios) = operation.await else {
        return;
    };
    let Ok(count) = radios.Size() else {
        return;
    };
    for index in 0..count {
        let Ok(radio) = radios.GetAt(index) else {
            continue;
        };
        if radio.Kind().ok() != Some(RadioKind::Bluetooth) {
            continue;
        }
        let callback_app = app.clone();
        let callback_shared = shared.clone();
        let callback_lifecycle = lifecycle.clone();
        let token = match radio.StateChanged(&TypedEventHandler::<Radio, IInspectable>::new(
            move |radio, _| {
                if let Some(radio) = radio.as_ref() {
                    handle_radio_state(
                        callback_app.clone(),
                        callback_shared.clone(),
                        callback_lifecycle.clone(),
                        radio.State()?,
                    );
                }
                Ok(())
            },
        )) {
            Ok(token) => token,
            Err(_) => return,
        };
        let state = radio.State().unwrap_or(RadioState::Unknown);
        if let Some(platform) = platform()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_mut()
        {
            platform.radio = Some(RadioSubscription { radio, token });
        }
        handle_radio_state(app, shared, lifecycle, state);
        return;
    }
}

fn handle_radio_state(
    app: AppHandle,
    shared: SharedModel,
    lifecycle: Arc<Mutex<RecoveryCoordinator>>,
    state: RadioState,
) {
    if state == RadioState::Off {
        lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .interrupt_terminal();
        reset_transport(&app, &shared, BluetoothState::PoweredOff);
        set_activity(
            &shared,
            ActivityKind::Info,
            "Bluetooth is off. Switch it on to resume advertising.",
        );
        emit_state(&app, &shared);
    } else if state == RadioState::On {
        let generation = lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .recover_from_terminal();
        if let Some(generation) = generation {
            reset_transport(&app, &shared, BluetoothState::Initializing);
            spawn_recovery(app, shared, lifecycle, generation);
        }
    }
}

fn current_bluetooth_radio_state() -> Option<RadioState> {
    platform()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|platform| platform.radio.as_ref())
        .and_then(|subscription| subscription.radio.State().ok())
}

fn set_bluetooth_state(
    app: &AppHandle,
    shared: &SharedModel,
    bluetooth: BluetoothState,
    kind: ActivityKind,
    message: impl Into<String>,
) {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .state
        .bluetooth = bluetooth;
    set_activity(shared, kind, message);
    emit_state(app, shared);
}

async fn create_characteristic(
    provider: &GattServiceProvider,
    uuid: GUID,
    properties: GattCharacteristicProperties,
    read: GattProtectionLevel,
    write: GattProtectionLevel,
    description: &str,
) -> Result<GattLocalCharacteristic, String> {
    let parameters = GattLocalCharacteristicParameters::new().map_err(|error| error.to_string())?;
    parameters
        .SetCharacteristicProperties(properties)
        .map_err(|error| error.to_string())?;
    parameters
        .SetReadProtectionLevel(read)
        .map_err(|error| error.to_string())?;
    parameters
        .SetWriteProtectionLevel(write)
        .map_err(|error| error.to_string())?;
    parameters
        .SetUserDescription(&HSTRING::from(description))
        .map_err(|error| error.to_string())?;
    let result = provider
        .Service()
        .map_err(|error| error.to_string())?
        .CreateCharacteristicAsync(uuid, &parameters)
        .map_err(|error| error.to_string())?
        .await
        .map_err(|error| error.to_string())?;
    if result.Error().map_err(|error| error.to_string())? != BluetoothError::Success {
        return Err(format!("Could not create {description}."));
    }
    result.Characteristic().map_err(|error| error.to_string())
}

async fn start_gatt(
    app: AppHandle,
    shared: SharedModel,
    lifecycle: Arc<Mutex<RecoveryCoordinator>>,
    generation: u64,
) -> Result<(), String> {
    let result = GattServiceProvider::CreateAsync(SERVICE_UUID)
        .map_err(|error| error.to_string())?
        .await
        .map_err(|error| error.to_string())?;
    if result.Error().map_err(|error| error.to_string())? != BluetoothError::Success {
        return Err("The Bluetooth adapter does not support the peripheral role.".into());
    }
    let provider = result
        .ServiceProvider()
        .map_err(|error| error.to_string())?;
    let rx = create_characteristic(
        &provider,
        RX_UUID,
        GattCharacteristicProperties::Write | GattCharacteristicProperties::WriteWithoutResponse,
        GattProtectionLevel::Plain,
        GattProtectionLevel::Plain,
        "Switchify RX",
    )
    .await?;
    let tx = create_characteristic(
        &provider,
        TX_UUID,
        GattCharacteristicProperties::Notify,
        GattProtectionLevel::Plain,
        GattProtectionLevel::Plain,
        "Switchify TX",
    )
    .await?;
    let status = create_characteristic(
        &provider,
        STATUS_UUID,
        GattCharacteristicProperties::Read,
        GattProtectionLevel::Plain,
        GattProtectionLevel::Plain,
        "Switchify status",
    )
    .await?;

    let notifications = NotificationDispatcher::default();
    let mut worker_guard = NotificationWorkerGuard::new(notifications.clone());
    let worker_notifications = notifications.clone();
    let worker_tx = tx.clone();
    let worker_app = app.clone();
    let worker_shared = shared.clone();
    let worker_lifecycle = lifecycle.clone();
    std::thread::Builder::new()
        .name("switchify-ble-notifications".into())
        .spawn(move || {
            // SAFETY: RoInitialize takes only a value and initialises the Windows Runtime
            // for this new thread, which has not initialised COM in any other mode.
            let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            let worker_runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            match (initialized, worker_runtime) {
                (Ok(()), Ok(worker_runtime)) => worker_runtime.block_on(run_notification_worker(
                    worker_notifications,
                    move |frame, target| {
                        let tx = worker_tx.clone();
                        async move { send_notification_frame(&tx, frame, target).await }
                    },
                    move |message| {
                        if generation_is_current(&worker_lifecycle, generation)
                            && runtime_generation_is_current(generation)
                        {
                            set_activity(&worker_shared, ActivityKind::Error, message);
                            emit_state(&worker_app, &worker_shared);
                        }
                    },
                )),
                _ => {
                    set_activity(
                        &worker_shared,
                        ActivityKind::Error,
                        "Bluetooth notification worker could not start.",
                    );
                    emit_state(&worker_app, &worker_shared);
                }
            }
        })
        .map_err(|_| "Bluetooth notification worker could not start.".to_string())?;

    let write_app = app.clone();
    let write_shared = shared.clone();
    let write_lifecycle = lifecycle.clone();
    rx.WriteRequested(&TypedEventHandler::new(
        move |_: Ref<'_, GattLocalCharacteristic>, args: Ref<'_, GattWriteRequestedEventArgs>| {
            if !generation_is_current(&write_lifecycle, generation)
                || !runtime_generation_is_current(generation)
            {
                return Ok(());
            }
            if let Some(args) = args.cloned() {
                // The session the phone wrote in. A session end on the
                // subscription thread can land before this frame reaches the
                // main thread, and the frame must not start a repeat or arm
                // dwell for the session after it.
                let session = crate::control_session::SESSION.current();
                let deferral = args.GetDeferral()?;
                let callback_app = write_app.clone();
                let callback_shared = write_shared.clone();
                let callback_lifecycle = write_lifecycle.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = handle_write(
                        callback_app.clone(),
                        callback_shared.clone(),
                        callback_lifecycle,
                        generation,
                        session,
                        args,
                        deferral,
                    )
                    .await
                    {
                        set_activity(
                            &callback_shared,
                            ActivityKind::Error,
                            format!("Bluetooth write failed: {error}"),
                        );
                        emit_state(&callback_app, &callback_shared);
                    }
                });
            }
            Ok(())
        },
    ))
    .map_err(|error| error.to_string())?;

    let subscribe_app = app.clone();
    let subscribe_shared = shared.clone();
    let subscribe_notifications = notifications.clone();
    let subscribe_lifecycle = lifecycle.clone();
    let subscribe_seen = Arc::new(Mutex::new(SeenSubscribers::default()));
    tx.SubscribedClientsChanged(
        &TypedEventHandler::<GattLocalCharacteristic, IInspectable>::new(move |sender, _| {
            if !generation_is_current(&subscribe_lifecycle, generation)
                || !runtime_generation_is_current(generation)
            {
                return Ok(());
            }
            let subscription = sender.as_ref().and_then(|value| {
                refresh_notification_subscription(value, &subscribe_notifications, true).ok()
            });
            let Some(SubscriptionRead {
                count: subscriber_count,
                notification_bytes,
                ids,
            }) = subscription
            else {
                eprintln!(
                    "Switchify BLE subscriber count was unavailable; preserving connection state."
                );
                return Ok(());
            };
            // The count and identities come from one read, taken before the
            // lock. Comparing with and replacing the last list this handler
            // saw happens in one step, so overlapping events never mix one
            // event's count with another's identities.
            let connected_ids = Some(ids);
            let (change, ends_session) = {
                let mut seen = subscribe_seen
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let change = classify_subscriber_change(
                    &seen,
                    subscriber_count,
                    connected_ids.as_ref(),
                    notification_bytes,
                );
                let ends_session =
                    subscriber_change_ends_session(&seen, subscriber_count, connected_ids.as_ref());
                *seen = SeenSubscribers::new(subscriber_count, connected_ids.as_ref());
                (change, ends_session)
            };
            // A pairing request belongs to the central that sent it; drop it
            // as soon as that central is gone, like the macOS adapter does.
            // Only a complete list can show a central is gone; otherwise the
            // final-leave clear and expiry end the request.
            let orphaned_request_ids =
                ids_for_orphan_sweep(subscriber_count, connected_ids.as_ref())
                    .map(|connected_ids| {
                        pairing_centrals()
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .take_disconnected(connected_ids)
                    })
                    .unwrap_or_default();
            let cancelled = {
                let mut model = subscribe_shared
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let cancelled = if should_cancel_pending_pairings(Some(subscriber_count)) {
                    pairing_centrals()
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .clear();
                    model.engine.cancel_all_pairings()
                } else {
                    orphaned_request_ids
                        .iter()
                        .filter(|request_id| model.engine.cancel_pairing(request_id))
                        .count()
                };
                if cancelled > 0 {
                    model.state.pending_pairings = model.engine.pending_pairings();
                }
                cancelled
            };
            // End the session before recording the change, as macOS does.
            if ends_session {
                let _ = end_control_session(&subscribe_app);
            }
            crate::phone_messages::subscribers_changed(
                &subscribe_shared,
                change,
                subscriber_count as usize,
                cancelled,
            );
            emit_state(&subscribe_app, &subscribe_shared);
            Ok(())
        }),
    )
    .map_err(|error| error.to_string())?;

    let read_shared = shared.clone();
    let read_lifecycle = lifecycle.clone();
    status
        .ReadRequested(&TypedEventHandler::new(
            move |_: Ref<'_, GattLocalCharacteristic>,
                  args: Ref<'_, GattReadRequestedEventArgs>| {
                if !generation_is_current(&read_lifecycle, generation)
                    || !runtime_generation_is_current(generation)
                {
                    return Ok(());
                }
                if let Some(args) = args.cloned() {
                    let deferral = args.GetDeferral()?;
                    let status_shared = read_shared.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(error) = handle_status_read(status_shared, args, deferral).await
                        {
                            eprintln!("Switchify BLE status read failed: {error}");
                        }
                    });
                }
                Ok(())
            },
        ))
        .map_err(|error| error.to_string())?;

    let status_app = app.clone();
    let status_shared = shared.clone();
    let status_lifecycle = lifecycle.clone();
    let (advertising_sender, advertising_receiver) = tokio::sync::oneshot::channel();
    let advertising_sender = Arc::new(Mutex::new(Some(advertising_sender)));
    let callback_advertising_sender = advertising_sender.clone();
    provider
        .AdvertisementStatusChanged(&TypedEventHandler::<
            GattServiceProvider,
            GattServiceProviderAdvertisementStatusChangedEventArgs,
        >::new(move |_, args| {
            if !generation_is_current(&status_lifecycle, generation)
                || !runtime_generation_is_current(generation)
            {
                return Ok(());
            }
            if let Some(args) = args.cloned() {
                let status = args.Status()?;
                let error = args.Error()?;
                let (recovering, active) = {
                    let lifecycle = status_lifecycle
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    (
                        lifecycle.should_retry(generation),
                        lifecycle.is_active(generation),
                    )
                };
                if recovering {
                    let decision = advertisement_startup_decision(status, error);
                    update_startup_advertisement_status(
                        &status_app,
                        &status_shared,
                        status,
                        error,
                        decision,
                    );
                    let startup_result = match decision {
                        AdvertisementStartupDecision::Ready => Some(Ok(())),
                        AdvertisementStartupDecision::Pending => None,
                        AdvertisementStartupDecision::Failed => Some(Err(format!(
                            "Bluetooth advertising failed to start ({status:?}, {error:?})."
                        ))),
                    };
                    if let Some(startup_result) = startup_result {
                        if let Some(sender) = callback_advertising_sender
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .take()
                        {
                            let _ = sender.send(startup_result);
                        }
                    }
                } else {
                    update_advertisement_status(&status_app, &status_shared, status, error);
                    if advertisement_status_needs_recovery(status) && active {
                        let recovery_app = status_app.clone();
                        let recovery_shared = status_shared.clone();
                        let recovery_lifecycle = status_lifecycle.clone();
                        tauri::async_runtime::spawn(async move {
                            tokio::task::yield_now().await;
                            recover_after_advertising_stopped(
                                recovery_app,
                                recovery_shared,
                                recovery_lifecycle,
                                generation,
                            );
                        });
                    }
                }
            }
            Ok(())
        }))
        .map_err(|error| error.to_string())?;

    let input = Enigo::new(&crate::input::phone_injection_settings())
        .map_err(|_| "Windows input injection could not initialize.".to_string())?;
    if !generation_is_current(&lifecycle, generation) {
        notifications.shutdown();
        return Err("Bluetooth recovery was superseded.".into());
    }
    *runtime()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(WindowsRuntime {
        generation,
        provider: provider.clone(),
        _rx: rx,
        _tx: tx,
        notifications,
        _status: status,
        input: DesktopInput::with_modifier_overlay(
            input,
            app.state::<ModifierOverlay>().notifier(),
        ),
        repeats: MouseRepeatController::default(),
    });
    worker_guard.disarm();
    let advertising =
        GattServiceProviderAdvertisingParameters::new().map_err(|error| error.to_string())?;
    advertising
        .SetIsConnectable(true)
        .map_err(|error| error.to_string())?;
    advertising
        .SetIsDiscoverable(true)
        .map_err(|error| error.to_string())?;
    provider
        .StartAdvertisingWithParameters(&advertising)
        .map_err(|error| error.to_string())?;
    let status = provider
        .AdvertisementStatus()
        .map_err(|error| error.to_string())?;
    let decision = advertisement_startup_decision(status, BluetoothError::Success);
    update_startup_advertisement_status(&app, &shared, status, BluetoothError::Success, decision);
    match decision {
        AdvertisementStartupDecision::Ready => {
            advertising_sender
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
        }
        AdvertisementStartupDecision::Failed => {
            advertising_sender
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
            return Err(format!(
                "Bluetooth advertising did not start completely ({status:?})."
            ));
        }
        AdvertisementStartupDecision::Pending => {
            wait_for_advertising_readiness(
                advertising_receiver,
                ADVERTISEMENT_STARTUP_TIMEOUT,
                || {
                    provider
                        .AdvertisementStatus()
                        .map_err(|error| error.to_string())
                },
            )
            .await?;
            advertising_sender
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .take();
        }
    }
    let mut lifecycle = lifecycle
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let current_status = provider
        .AdvertisementStatus()
        .map_err(|error| error.to_string())?;
    if current_status != GattServiceProviderAdvertisementStatus::Started {
        return Err(format!(
            "Bluetooth advertising did not remain active ({current_status:?})."
        ));
    }
    if !lifecycle.mark_active(generation) {
        return Err("Bluetooth recovery was superseded before advertising became active.".into());
    }
    update_advertisement_status(&app, &shared, current_status, BluetoothError::Success);
    Ok(())
}

fn advertisement_status_needs_recovery(status: GattServiceProviderAdvertisementStatus) -> bool {
    status != GattServiceProviderAdvertisementStatus::Started
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdvertisementStartupDecision {
    Ready,
    Pending,
    Failed,
}

fn advertisement_startup_decision(
    status: GattServiceProviderAdvertisementStatus,
    error: BluetoothError,
) -> AdvertisementStartupDecision {
    if status == GattServiceProviderAdvertisementStatus::Started {
        AdvertisementStartupDecision::Ready
    } else if status == GattServiceProviderAdvertisementStatus::StartedWithoutAllAdvertisementData
        || (status == GattServiceProviderAdvertisementStatus::Aborted
            && error != BluetoothError::Success)
    {
        AdvertisementStartupDecision::Failed
    } else {
        AdvertisementStartupDecision::Pending
    }
}

async fn wait_for_advertising_readiness<F>(
    receiver: tokio::sync::oneshot::Receiver<Result<(), String>>,
    timeout: Duration,
    final_status: F,
) -> Result<(), String>
where
    F: FnOnce() -> Result<GattServiceProviderAdvertisementStatus, String>,
{
    match tokio::time::timeout(timeout, receiver).await {
        Ok(Ok(result)) => result,
        Ok(Err(_cancelled)) => Err("Bluetooth advertising readiness was cancelled.".into()),
        Err(_elapsed) => {
            let status = final_status()?;
            if status == GattServiceProviderAdvertisementStatus::Started {
                Ok(())
            } else {
                Err(format!(
                    "Bluetooth advertising did not report readiness in time ({status:?})."
                ))
            }
        }
    }
}

fn update_startup_advertisement_status(
    app: &AppHandle,
    shared: &SharedModel,
    status: GattServiceProviderAdvertisementStatus,
    error: BluetoothError,
    decision: AdvertisementStartupDecision,
) {
    match decision {
        AdvertisementStartupDecision::Ready | AdvertisementStartupDecision::Failed => {
            update_advertisement_status(app, shared, status, error);
        }
        AdvertisementStartupDecision::Pending => {
            shared
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .state
                .bluetooth = BluetoothState::Initializing;
            set_activity(
                shared,
                ActivityKind::Info,
                "Waiting for Bluetooth advertising to become ready.",
            );
            emit_state(app, shared);
        }
    }
}

fn recover_after_advertising_stopped(
    app: AppHandle,
    shared: SharedModel,
    lifecycle: Arc<Mutex<RecoveryCoordinator>>,
    generation: u64,
) {
    let next_generation = {
        let mut lifecycle = lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if !lifecycle.is_active(generation) {
            return;
        }
        lifecycle.interrupt_terminal();
        lifecycle.recover_from_terminal()
    };
    if let Some(next_generation) = next_generation {
        reset_transport(&app, &shared, BluetoothState::Initializing);
        spawn_recovery(app, shared, lifecycle, next_generation);
    }
}

/// The subscriber list the last subscription event saw. `ids` is `None` when
/// Windows could not report every identity.
#[derive(Debug, Default)]
struct SeenSubscribers {
    count: u32,
    ids: Option<HashSet<String>>,
}

impl SeenSubscribers {
    /// Records an event, keeping identities only when every one was read.
    fn new(count: u32, ids: Option<&HashSet<String>>) -> Self {
        Self {
            count,
            ids: complete_ids(count, ids).cloned(),
        }
    }
}

/// `ids` when it names every subscribed client. Windows leaves out a client
/// whose identity cannot be read, and a partial list would make a phone that
/// is still connected look gone.
fn complete_ids(count: u32, ids: Option<&HashSet<String>>) -> Option<&HashSet<String>> {
    ids.filter(|ids| ids.len() as u64 == u64::from(count))
}

/// Both lists' identities, when both are complete.
fn known_lists<'a>(
    previous: &'a SeenSubscribers,
    count: u32,
    ids: Option<&'a HashSet<String>>,
) -> Option<(&'a HashSet<String>, &'a HashSet<String>)> {
    let before = complete_ids(previous.count, previous.ids.as_ref())?;
    let now = complete_ids(count, ids)?;
    Some((before, now))
}

/// Classifies a subscription event. Windows reports only the new list.
///
/// An empty list is `Left`. With both lists complete: a known phone missing
/// while a new one appeared is `Replaced`, whatever the counts; a known phone
/// missing with none new is `Left`; otherwise it is `Joined`, including the
/// same set reported again. Otherwise, a count that did not fall is `Joined`,
/// as the notification queue treats it.
fn classify_subscriber_change(
    previous: &SeenSubscribers,
    count: u32,
    ids: Option<&HashSet<String>>,
    notification_bytes: usize,
) -> SubscriberChange {
    if count == 0 {
        return SubscriberChange::Left;
    }
    if let Some((before, now)) = known_lists(previous, count, ids) {
        let one_left = before.iter().any(|id| !now.contains(id));
        let one_joined = now.iter().any(|id| !before.contains(id));
        return match (one_left, one_joined) {
            (true, true) => SubscriberChange::Replaced { notification_bytes },
            (true, false) => SubscriberChange::Left,
            (false, _) => SubscriberChange::Joined { notification_bytes },
        };
    }
    if count >= previous.count {
        SubscriberChange::Joined { notification_bytes }
    } else {
        SubscriberChange::Left
    }
}

/// The identities the pairing orphan sweep may use: only a complete list can
/// show that a request's central is gone. With a partial list the sweep is
/// skipped, and the final-leave clear and expiry end the request instead, so
/// a still-connected phone whose identity could not be read keeps it.
fn ids_for_orphan_sweep(count: u32, ids: Option<&HashSet<String>>) -> Option<&HashSet<String>> {
    complete_ids(count, ids)
}

/// Whether a subscription event ends the phone's control session: the last
/// phone left, or no phone known from the previous complete list can still be
/// read. Windows can report a swap of phones as a single change, and no known
/// phone is then left to carry the session across.
///
/// This leans towards ending. The current list may be partial, so a known
/// phone that is still connected but unreadable also ends its session. That
/// only releases held input, while missing a real swap would hand one phone's
/// drag, modifiers or repeats to another. Classification, and so the activity
/// line, still needs both lists complete, so a still-connected phone is never
/// logged as disconnected. With nothing known before, or no read at all, only
/// an empty list ends the session.
fn subscriber_change_ends_session(
    previous: &SeenSubscribers,
    count: u32,
    ids: Option<&HashSet<String>>,
) -> bool {
    if count == 0 {
        return true;
    }
    let Some(before) = complete_ids(previous.count, previous.ids.as_ref()) else {
        return false;
    };
    ids.is_some_and(|now| !before.is_empty() && before.is_disjoint(now))
}

fn should_cancel_pending_pairings(subscriber_count: Option<u32>) -> bool {
    subscriber_count == Some(0)
}

fn update_advertisement_status(
    app: &AppHandle,
    shared: &SharedModel,
    status: GattServiceProviderAdvertisementStatus,
    error: BluetoothError,
) {
    eprintln!("Switchify BLE advertisement status: {status:?}, error: {error:?}");
    let (bluetooth, kind, message) = if status == GattServiceProviderAdvertisementStatus::Started {
        (
            BluetoothState::Advertising,
            ActivityKind::Info,
            "Advertising to nearby Switchify mobile devices.".to_string(),
        )
    } else if status == GattServiceProviderAdvertisementStatus::StartedWithoutAllAdvertisementData {
        (
            BluetoothState::Error,
            ActivityKind::Error,
            "Bluetooth started without the Switchify service identifier. Restart Bluetooth and try again."
                .to_string(),
        )
    } else if status == GattServiceProviderAdvertisementStatus::Aborted {
        (
            BluetoothState::Error,
            ActivityKind::Error,
            format!("Bluetooth advertising stopped: {error:?}"),
        )
    } else {
        (
            BluetoothState::Initializing,
            ActivityKind::Info,
            "Starting Bluetooth advertising...".to_string(),
        )
    };
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .state
        .bluetooth = bluetooth;
    set_activity(shared, kind, message);
    emit_state(app, shared);
}

async fn handle_write(
    app: AppHandle,
    shared: SharedModel,
    lifecycle: Arc<Mutex<RecoveryCoordinator>>,
    generation: u64,
    session: u64,
    args: GattWriteRequestedEventArgs,
    deferral: Deferral,
) -> Result<(), String> {
    let result = async {
        static DISPATCH_SLOTS: OnceLock<Arc<tokio::sync::Semaphore>> = OnceLock::new();
        let _permit = DISPATCH_SLOTS
            .get_or_init(|| Arc::new(tokio::sync::Semaphore::new(64)))
            .clone()
            .try_acquire_owned()
            .map_err(|_| "Bluetooth command queue is full.".to_string())?;

        let request = args
            .GetRequestAsync()
            .map_err(|error| error.to_string())?
            .await
            .map_err(|error| error.to_string())?;
        let central_id = args
            .Session()
            .and_then(|session| session.DeviceId())
            .and_then(|device| device.Id())
            .ok()
            .map(|id| id.to_string_lossy());
        let bytes = {
            let lifecycle_guard = lifecycle
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !lifecycle_guard.is_current(generation) || !runtime_generation_is_current(generation)
            {
                if request.Option().map_err(|error| error.to_string())?
                    == GattWriteOption::WriteWithResponse
                {
                    request
                        .RespondWithProtocolError(0x0e)
                        .map_err(|error| error.to_string())?;
                }
                return Ok(());
            }
            let mut bytes = windows::core::Array::<u8>::new();
            CryptographicBuffer::CopyToByteArray(
                &request.Value().map_err(|error| error.to_string())?,
                &mut bytes,
            )
            .map_err(|error| error.to_string())?;
            if request.Option().map_err(|error| error.to_string())?
                == GattWriteOption::WriteWithResponse
            {
                request.Respond().map_err(|error| error.to_string())?;
            }
            bytes.to_vec()
        };
        // Scanner input and overlays are thread-local main-thread resources.
        // Serialize command dispatch with scan ticks and recheck transport ownership.
        let (tx, rx) = tokio::sync::oneshot::channel();
        let handle = app.clone();
        app.run_on_main_thread(move || {
            let guard = lifecycle.lock().unwrap_or_else(|p| p.into_inner());
            if guard.is_current(generation) && runtime_generation_is_current(generation) {
                // Rejected frames and failed replies are reported as activity
                // by the shared handler.
                process_frame(&handle, &shared, session, &bytes, central_id.as_deref());
            }
            let _ = tx.send(Ok::<(), String>(()));
        })
        .map_err(|e| e.to_string())?;
        rx.await
            .map_err(|_| "Bluetooth command dispatch cancelled.".to_string())?
    }
    .await;
    deferral.Complete().map_err(|error| error.to_string())?;
    result
}

async fn handle_status_read(
    shared: SharedModel,
    args: GattReadRequestedEventArgs,
    deferral: Deferral,
) -> Result<(), String> {
    eprintln!("Switchify BLE status read requested.");
    let result = async {
        let request = args
            .GetRequestAsync()
            .map_err(|error| error.to_string())?
            .await
            .map_err(|error| error.to_string())?;
        let model = shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let payload = bluetooth_status_payload(
            "Switchify PC",
            &model.state.desktop_id,
            &model.state.capabilities.platform,
        )?;
        drop(model);
        let buffer = CryptographicBuffer::CreateFromByteArray(&payload)
            .map_err(|error| error.to_string())?;
        request
            .RespondWithValue(&buffer)
            .map_err(|error| error.to_string())?;
        eprintln!("Switchify BLE status read completed.");
        Ok(())
    }
    .await;
    deferral.Complete().map_err(|error| error.to_string())?;
    result
}

fn process_frame(
    app: &AppHandle,
    shared: &SharedModel,
    session: u64,
    bytes: &[u8],
    central_id: Option<&str>,
) {
    crate::phone_messages::handle_frame(
        &mut Host {
            app,
            shared,
            session,
        },
        central_id,
        bytes,
    );
}

fn with_runtime_input<T>(
    operation: impl FnOnce(&mut DesktopInput<Enigo>) -> Result<T, String>,
) -> Result<T, String> {
    let mut guard = runtime()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let runtime = guard
        .as_mut()
        .ok_or_else(|| "Bluetooth runtime is not ready.".to_string())?;
    operation(&mut runtime.input)
}

/// Runs phone input from `session` under the runtime lock, unless that
/// session has ended. The session end advances the generation before it
/// takes this lock to release input, so input either runs before that
/// release, which then frees whatever it holds, or is refused. A queued
/// mouse-down or modifier hold can never re-take input after the release.
fn with_session_input<T>(
    session: u64,
    operation: impl FnOnce(&mut DesktopInput<Enigo>) -> Result<T, String>,
) -> Result<T, String> {
    with_runtime_input(|input| {
        crate::control_session::SESSION.start_if_current(session, || operation(input))
    })
}

/// The Windows transport and input steps for
/// [`crate::phone_messages::handle_frame`]. Input lives behind the global
/// runtime lock, which each method takes and releases itself.
impl crate::phone_messages::PhoneHost for Host<'_> {
    fn model(&self) -> &SharedModel {
        self.shared
    }

    fn publish_state(&self) {
        emit_state(self.app, self.shared);
    }

    fn send_to_phone(&mut self, message: &str, target: NotificationTarget) -> Result<(), String> {
        notify(message.to_owned(), target)
    }

    fn with_pairing_centrals<T>(
        &mut self,
        operation: impl FnOnce(&mut PairingCentralRegistry) -> T,
    ) -> T {
        operation(
            &mut pairing_centrals()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        )
    }

    fn phone_is_subscribed(&mut self, central_id: &str) -> Result<bool, String> {
        let tx = runtime()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .map(|runtime| runtime._tx.clone())
            .ok_or_else(|| "Bluetooth runtime is not ready.".to_string())?;
        Ok(subscribed_client_ids(&tx)?.contains(central_id))
    }

    fn expire_pairing_after(&self, request_id: String, delay_ms: u64) {
        schedule_pairing_expiration(self.app, self.shared, request_id, delay_ms);
    }

    fn begin_account_pairing(&self, request_id: String) {
        crate::spawn_account_pairing(self.app, self.shared, request_id);
    }

    fn save_connection(&self, connection: &AuthenticatedConnection) -> bool {
        self.app
            .state::<AppModel>()
            .record_authenticated_connection(
                &connection.device_id,
                connection.device_name.as_deref(),
                connection.connected_at,
                connection.received_order,
            )
            .unwrap_or(false)
    }

    fn phone_pointer_profile(&mut self) -> PointerProfile {
        current_pointer_profile(self.app)
    }

    fn phone_move_pointer(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        let app = self.app;
        // Before stopping repeats, so a stale frame leaves the next phone's.
        crate::control_session::SESSION.check(self.session)?;
        stop_all_repeats(app);
        let scale = self
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .state
            .settings
            .pointer_scale_percent;
        let feedback = with_session_input(self.session, |input| {
            crate::remote_scan::allow_direct(app)?;
            input.set_pointer_scale_percent(scale);
            input.move_pointer(dx, dy)?;
            Ok(input.pointer_feedback_for_move())
        })?;
        show_session_overlay(app, self.shared, self.session, feedback);
        arm_dwell_for(app, self.session);
        Ok(())
    }

    fn phone_click(&mut self, button: MouseButton, count: u8) -> Result<(), String> {
        let app = self.app;
        // Before cancelling dwell or stopping repeats, which may be the
        // next phone's.
        crate::control_session::SESSION.check(self.session)?;
        app.state::<DwellController>().cancel(app);
        stop_all_repeats(app);
        with_session_input(self.session, |input| {
            crate::remote_scan::allow_direct(app)?;
            input.click_pointer(button, count)
        })?;
        show_session_overlay(
            app,
            self.shared,
            self.session,
            PointerFeedback::Click { button, count },
        );
        Ok(())
    }

    fn phone_type_text(&mut self, text: &str) -> Result<(), String> {
        let app = self.app;
        let typing_route = MobileTypingRoute::for_text(text);
        // Before the prepare step cancels dwell and stops repeats.
        crate::control_session::SESSION.check(self.session)?;
        typing_route.prepare(
            || app.state::<DwellController>().cancel(app),
            || stop_all_repeats(app),
        );
        let result = with_session_input(self.session, |input| {
            crate::remote_scan::allow_direct(app)?;
            input.type_text(text)
        });
        typing_route.finish(result.is_ok(), || {
            app.state::<CursorOverlay>().hide_for_typing()
        });
        result
    }

    fn phone_desktop_command(&mut self, command: DesktopCommand) -> Dispatched {
        crate::desktop_dispatch::dispatch(self, command)
    }

    /// A frame checked here can still meet an end partway through, so the
    /// input, repeat and dwell steps check again under their own locks.
    fn session_ended(&self) -> bool {
        crate::control_session::SESSION.check(self.session).is_err()
    }
}

/// The Windows steps for [`crate::desktop_dispatch::dispatch`] and
/// [`crate::phone_messages`]. Input and repeats live behind the global runtime
/// lock, which each method takes and releases itself.
struct Host<'a> {
    app: &'a AppHandle,
    shared: &'a SharedModel,
    /// The control session this host's phone input belongs to. Once it has
    /// ended, the input neither starts repeats nor arms dwell.
    session: u64,
}

impl<'a> Host<'a> {
    /// A host for work that is not a queued phone frame, such as pairing.
    fn now(app: &'a AppHandle, shared: &'a SharedModel) -> Self {
        Self {
            app,
            shared,
            session: crate::control_session::SESSION.current(),
        }
    }
}

/// Arms dwell for phone input from `session`, unless that session ended.
fn arm_dwell_for(app: &AppHandle, session: u64) {
    let dwell = app.state::<DwellController>();
    crate::control_session::SESSION.arm_dwell(
        session,
        || dwell.arm(app),
        |armed| dwell.cancel_if(app, armed),
    );
}

impl DesktopHost for Host<'_> {
    fn app(&self) -> &AppHandle {
        self.app
    }

    fn shared(&self) -> &SharedModel {
        self.shared
    }

    fn settings(&self) -> crate::state::AppSettings {
        overlay_settings(self.shared)
    }

    fn stop_repeats(&mut self) {
        stop_all_repeats(self.app);
    }

    fn release_input(&mut self) -> Result<(), String> {
        with_runtime_input(|input| input.release_all())
    }

    fn end_session(&mut self) -> Result<(), String> {
        // The phone used to hear this error when there was no runtime to
        // release, so it still does, after the cleanup has run.
        let ready = runtime()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_some();
        let release = end_control_session(self.app);
        if ready {
            release
        } else {
            Err("Bluetooth runtime is not ready.".into())
        }
    }

    fn start_repeat(&mut self, command: &DesktopCommand) -> Result<(), String> {
        begin_phone_repeat(self.app, self.shared, self.session, command)
    }

    fn stop_repeat(&mut self, command: &DesktopCommand) -> Result<(), String> {
        end_phone_repeat(self.app, self.session, command);
        Ok(())
    }

    fn arm_dwell(&mut self) {
        arm_dwell_for(self.app, self.session);
    }

    fn move_to_display(&mut self, direction: &str) -> Result<PointerFeedback, NavigationError> {
        navigate_display(self.app, self.session, direction)
    }

    fn with_input<T>(
        &mut self,
        operation: impl FnOnce(&mut DesktopInput<Enigo>) -> Result<T, String>,
    ) -> Result<T, String> {
        with_session_input(self.session, operation)
    }

    fn check_session(&self) -> Result<(), String> {
        crate::control_session::SESSION.check(self.session)
    }
}

fn navigate_display(
    app: &AppHandle,
    session: u64,
    direction: &str,
) -> Result<PointerFeedback, NavigationError> {
    let mut guard = runtime()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // Under the runtime lock, as in `with_session_input`.
    crate::control_session::SESSION
        .check(session)
        .map_err(|message| NavigationError {
            code: "input_failed",
            message,
        })?;
    let input = &mut guard
        .as_mut()
        .ok_or_else(|| NavigationError {
            code: "adapter_failure",
            message: "Bluetooth runtime is not ready.".into(),
        })?
        .input;
    if input.has_active_switch_session() {
        return Err(NavigationError {
            code: "input_failed",
            message: "Stop Switch Forwarding before using other PC control commands.".into(),
        });
    }
    if input.has_active_drag() {
        return Err(NavigationError {
            code: "drag_active",
            message: "End the active drag before moving to another monitor.".into(),
        });
    }
    let (cursor, displays) = display_navigation::displays(app)?;
    let source =
        display_navigation::current_display(cursor, &displays).ok_or_else(|| NavigationError {
            code: "adapter_failure",
            message: "The active monitor could not be resolved.".into(),
        })?;
    let (x, y) = display_navigation::target_center(source, &displays, direction)?;
    display_navigation::map_injection(input.move_pointer_absolute(x, y))
}

fn begin_phone_repeat(
    app: &AppHandle,
    shared: &SharedModel,
    session: u64,
    command: &DesktopCommand,
) -> Result<(), String> {
    crate::control_session::SESSION.check(session)?;
    app.state::<DwellController>().cancel(app);
    let settings = overlay_settings(shared);
    let repeat_command = RepeatCommand::parse(&command.payload);
    repeat_command.and_then(|repeat_command| {
        let plan = mouse_repeat::start_plan(repeat_command, &settings);
        stop_repeat_for_device(app, &command.device_id);
        match plan {
            StartPlan::Stationary => return Ok(()),
            StartPlan::Disabled(message) => return Err(message.to_string()),
            StartPlan::Start => {}
        }
        let started = {
            let mut guard = runtime()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let runtime = guard
                .as_mut()
                .ok_or_else(|| "Bluetooth runtime is not ready.".to_string())?;
            // Checked under the runtime lock, which the session end takes to
            // stop repeats after advancing the generation: this start either
            // runs before that stop, which then ends it, or is refused.
            crate::control_session::SESSION.start_if_current(session, || {
                mouse_repeat::check_switch_forwarding(
                    repeat_command,
                    runtime.input.has_active_switch_session(),
                )?;
                mouse_repeat::start_repeat(
                    &mut runtime.repeats,
                    &command.device_id,
                    repeat_command,
                    &settings,
                    Instant::now(),
                    &mut WindowsRepeatInput {
                        input: &mut runtime.input,
                    },
                )
            })?
        };
        // The old repeat's loop may have stopped at a screen edge and armed
        // dwell after the cancel above. Cancelling again once this repeat
        // exists pairs with the check in `finish_repeat`: whichever runs
        // second clears that arm.
        app.state::<DwellController>().cancel(app);
        match started.feedback {
            Some(feedback) => app.state::<CursorOverlay>().begin_repeat(
                started.active.generation,
                repeat_command,
                settings.mouse_repeat_acceleration_duration_ms > 0,
                matches!(feedback, PointerFeedback::Drag),
                settings,
            ),
            None => app.state::<CursorOverlay>().hide_for_typing(),
        }
        // The session may have ended after this repeat started. Its end
        // either has stopped the repeat and ended the overlay already,
        // before this overlay was drawn, or is about to. Stop the repeat
        // here and end the overlay session, not only the repeat.
        let generation = started.active.generation;
        crate::control_session::SESSION.keep_started_repeat(
            session,
            || {
                stop_repeat_if_current(app, &command.device_id, generation);
            },
            || app.state::<CursorOverlay>().end_session(),
        )?;
        if let Some(delay_ms) = started.delay_ms {
            spawn_repeat_loop(
                app.clone(),
                shared.clone(),
                RepeatOwner {
                    device_id: command.device_id.clone(),
                    generation: started.active.generation,
                    session,
                },
                delay_ms,
            );
        }
        Ok(())
    })
}

fn end_phone_repeat(app: &AppHandle, session: u64, command: &DesktopCommand) {
    let stopped = stop_repeat_for_device(app, &command.device_id);
    if stopped.is_some_and(|active| matches!(active.command, RepeatCommand::Move { .. })) {
        arm_dwell_for(app, session);
    }
}

/// The repeat a loop drives, and the control session that started it.
struct RepeatOwner {
    device_id: String,
    generation: u64,
    session: u64,
}

/// Repeat injection on Windows. Every read goes straight to the system, so a
/// tick runs entirely under the runtime lock without the app's event loop.
struct WindowsRepeatInput<'a> {
    input: &'a mut DesktopInput<Enigo>,
}

impl RepeatInput for WindowsRepeatInput<'_> {
    fn cursor(&mut self) -> Result<(f64, f64), String> {
        display_navigation::cursor_position().map_err(|error| error.message)
    }

    fn displays(&mut self) -> Result<Vec<display_navigation::Display>, String> {
        display_navigation::monitor_bounds().map_err(|error| error.message)
    }

    /// One cursor read serves as both the step's origin and its base; Windows
    /// keeps the target on the desktop itself.
    fn move_pointer(&mut self, dx: i32, dy: i32) -> Result<((f64, f64), PointerFeedback), String> {
        let before = self.cursor()?;
        let x = (before.0 as i32).saturating_add(dx);
        let y = (before.1 as i32).saturating_add(dy);
        let feedback = self.input.move_pointer_pixels_absolute(x, y)?;
        Ok((before, feedback))
    }

    fn move_feedback(&mut self) -> Result<PointerFeedback, String> {
        Ok(self.input.pointer_feedback_for_move())
    }

    fn scroll(&mut self, dx: i32, dy: i32) -> Result<PointerFeedback, String> {
        self.input.execute_repeat_scroll(dx, dy)
    }

    fn tap_key(&mut self, key: RepeatKey) -> Result<(), String> {
        self.input.execute_repeat_key(key)
    }

    fn release_keys(&mut self) {
        let _ = self.input.release_repeat_keys();
    }
}

fn spawn_repeat_loop(app: AppHandle, shared: SharedModel, owner: RepeatOwner, first_delay_ms: u64) {
    tauri::async_runtime::spawn(async move {
        let device_id = &owner.device_id;
        let generation = owner.generation;
        let mut delay_ms = first_delay_ms;
        loop {
            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
            let settings = overlay_settings(&shared);
            let outcome = {
                let mut guard = runtime()
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let Some(runtime) = guard.as_mut() else {
                    return;
                };
                mouse_repeat::run_tick(
                    &mut runtime.repeats,
                    device_id,
                    generation,
                    &settings,
                    Instant::now(),
                    &mut WindowsRepeatInput {
                        input: &mut runtime.input,
                    },
                )
            };
            match outcome {
                TickOutcome::Continue(next_delay_ms) => delay_ms = next_delay_ms,
                TickOutcome::Ended => return,
                TickOutcome::Stop(stop) => {
                    finish_repeat(&app, &shared, &owner, &stop);
                    return;
                }
            }
        }
    });
}

/// Ends a repeat its own tick decided to stop. Runs without the runtime lock.
fn finish_repeat(app: &AppHandle, shared: &SharedModel, owner: &RepeatOwner, stop: &RepeatStop) {
    let device_id = owner.device_id.as_str();
    if !stop_repeat_if_current(app, device_id, owner.generation) {
        return;
    }
    if stop.arms_dwell() {
        let dwell = app.state::<DwellController>();
        // A session end that stops this repeat first is caught above; one
        // that lands after it is caught here, so dwell is not left armed
        // for whoever controls the PC next.
        arm_dwell_for(app, owner.session);
        // The phone may have started a new repeat while this one stopped. Its
        // start cancels dwell once the repeat exists; if one exists now, this
        // arm may have come after that cancel, so clear it here.
        let replaced = runtime()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .is_some_and(|runtime| runtime.repeats.has_repeat(device_id));
        if replaced {
            dwell.cancel(app);
        }
    }
    if let Some(message) = stop.message() {
        set_activity(shared, ActivityKind::Error, message);
        emit_state(app, shared);
    }
}

fn stop_repeat_if_current(app: &AppHandle, device_id: &str, generation: u64) -> bool {
    let stopped = {
        let mut guard = runtime()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.as_mut() {
            Some(runtime) => {
                let stopped = runtime.repeats.stop_if_current(device_id, generation);
                // Unconditional: a key whose retry also failed is still pending
                // with no active repeat, and nothing else would ever free it.
                let _ = runtime.input.release_repeat_keys();
                stopped
            }
            None => false,
        }
    };
    if stopped {
        app.state::<CursorOverlay>().end_repeat(generation);
    }
    stopped
}

fn stop_repeat_for_device(app: &AppHandle, device_id: &str) -> Option<ActiveRepeat> {
    let active = {
        let mut guard = runtime()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.as_mut() {
            Some(runtime) => {
                let active = runtime.repeats.stop(device_id);
                let _ = runtime.input.release_repeat_keys();
                active
            }
            None => None,
        }
    };
    if let Some(active) = active {
        app.state::<CursorOverlay>().end_repeat(active.generation);
    }
    active
}

fn stop_all_repeats(app: &AppHandle) {
    let active = {
        let mut guard = runtime()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.as_mut() {
            Some(runtime) => {
                let active = runtime.repeats.stop_all();
                let _ = runtime.input.release_repeat_keys();
                active
            }
            None => Vec::new(),
        }
    };
    for repeat in active {
        app.state::<CursorOverlay>().end_repeat(repeat.generation);
    }
}

pub fn stop_mouse_repeat(app: &AppHandle) {
    stop_all_repeats(app);
}

/// Clicks for a dwell armed in control `session`. Checks the session before
/// stopping repeats, which may be the next phone's, and again under the
/// runtime lock, so the click never goes out after the session's release.
pub fn dwell_click(app: &AppHandle, session: u64) -> Result<(), String> {
    if !crate::licensing::allowed(app) {
        return Err(crate::licensing::LOCKED.into());
    }
    crate::control_session::SESSION.check(session)?;
    stop_all_repeats(app);
    with_session_input(session, execute_dwell_click).map(|_| ())
}

fn overlay_settings(shared: &SharedModel) -> crate::state::AppSettings {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .state
        .settings
        .clone()
}

fn show_overlay(app: &AppHandle, shared: &SharedModel, feedback: PointerFeedback) {
    let settings = overlay_settings(shared);
    let overlay = app.state::<CursorOverlay>();
    overlay.show(feedback, settings);
}

/// Shows feedback for phone input from `session`, then takes the overlay
/// down again if that session ended while it was drawn.
fn show_session_overlay(
    app: &AppHandle,
    shared: &SharedModel,
    session: u64,
    feedback: PointerFeedback,
) {
    show_overlay(app, shared, feedback);
    crate::control_session::end_overlay_if_ended(
        crate::control_session::SESSION.check(session),
        || app.state::<CursorOverlay>().end_session(),
    );
}

fn current_pointer_profile(app: &AppHandle) -> PointerProfile {
    let Ok((cursor, displays)) = display_navigation::displays(app) else {
        return fallback_pointer_profile();
    };
    let Some(display) = display_navigation::current_display(cursor, &displays) else {
        return fallback_pointer_profile();
    };
    pointer_profile_for_display(display, display_navigation::display_count(displays.len()))
}

fn pointer_profile_for_display(
    display: &display_navigation::Display,
    display_count: u8,
) -> PointerProfile {
    let scale_factor = if display.scale_factor.is_finite() && display.scale_factor > 0.0 {
        display.scale_factor
    } else {
        1.0
    };
    let x = (f64::from(display.x) / scale_factor).round() as i32;
    let y = (f64::from(display.y) / scale_factor).round() as i32;
    let width = (f64::from(display.width) / scale_factor)
        .round()
        .clamp(1.0, f64::from(u32::MAX)) as u32;
    let height = (f64::from(display.height) / scale_factor)
        .round()
        .clamp(1.0, f64::from(u32::MAX)) as u32;
    let short_edge = width.min(height);
    let delta = |fraction: f64| {
        (f64::from(short_edge) * fraction)
            .round()
            .clamp(1.0, crate::protocol::MAX_POINTER_DELTA) as u32
    };
    PointerProfile {
        display_id: format!("{}:{x}:{y}:{width}:{height}:{scale_factor}", display.name),
        scale_factor,
        x,
        y,
        width,
        height,
        small_delta: delta(0.0225),
        medium_delta: delta(0.06),
        large_delta: delta(0.13),
        display_navigation_supported: true,
        display_count,
    }
}

fn fallback_pointer_profile() -> PointerProfile {
    pointer_profile_for_display(
        &display_navigation::Display {
            name: "fallback".into(),
            scale_factor: 1.0,
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        },
        1,
    )
}

fn notify(message: String, target: NotificationTarget) -> Result<(), String> {
    let (tx, notifications) = {
        let guard = runtime()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let runtime = guard
            .as_ref()
            .ok_or_else(|| "Bluetooth runtime is not ready.".to_string())?;
        (runtime._tx.clone(), runtime.notifications.clone())
    };
    refresh_notification_subscription(&tx, &notifications, false)?;
    notifications.enqueue(&message, target)
}

static PAIRING_CENTRALS: OnceLock<Mutex<PairingCentralRegistry>> = OnceLock::new();
fn pairing_centrals() -> &'static Mutex<PairingCentralRegistry> {
    PAIRING_CENTRALS.get_or_init(|| Mutex::new(PairingCentralRegistry::default()))
}

pub fn check_accessibility(
    app: &AppHandle,
    shared: &SharedModel,
    _prompt: bool,
) -> Result<(), String> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .state
        .accessibility = AccessibilityState::Granted;
    emit_state(app, shared);
    Ok(())
}

pub fn approve_pairing(
    app: &AppHandle,
    shared: &SharedModel,
    request_id: &str,
) -> Result<(), String> {
    crate::phone_messages::approve_pairing(&mut Host::now(app, shared), request_id)
}

pub fn reject_pairing(
    app: &AppHandle,
    shared: &SharedModel,
    request_id: &str,
) -> Result<(), String> {
    crate::phone_messages::reject_pairing(&mut Host::now(app, shared), request_id)
}

fn schedule_pairing_expiration(
    app: &AppHandle,
    shared: &SharedModel,
    request_id: String,
    delay_ms: u64,
) {
    let app = app.clone();
    let shared = shared.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
        let callback_app = app.clone();
        let _ = app.run_on_main_thread(move || {
            let _ = crate::phone_messages::expire_pairing(
                &mut Host::now(&callback_app, &shared),
                &request_id,
            );
        });
    });
}

pub fn disconnect_all(app: &AppHandle, shared: &SharedModel) -> Result<(), String> {
    let release = end_control_session(app);
    let notifications = runtime()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .map(|runtime| runtime.notifications.clone());
    if let Some(notifications) = notifications {
        notifications.disconnect();
    }
    pairing_centrals()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    let mut model = shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    model.engine.cancel_all_pairings();
    model.state.pending_pairings.clear();
    model.state.bluetooth = BluetoothState::Advertising;
    model.state.connected_device_name = None;
    drop(model);
    emit_state(app, shared);
    release
}

fn reset_transport(app: &AppHandle, shared: &SharedModel, bluetooth: BluetoothState) {
    // Dropping the runtime releases input as it stops the transport.
    let _ = crate::control_session::end(
        app,
        crate::control_session::EndReason::TransportReset,
        &mut crate::control_session::With(
            || stop_all_repeats(app),
            || {
                take_runtime();
                Ok(())
            },
        ),
    );
    pairing_centrals()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
    let mut model = shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    model.engine.reset_transport_session();
    model.state.pending_pairings.clear();
    model.state.connected_device_name = None;
    model.state.bluetooth = bluetooth;
}

pub fn shutdown(app: &AppHandle, shared: &SharedModel) {
    if let Some(mut platform) = platform()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .take()
    {
        platform
            .lifecycle
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .suspend();
        platform.radio.take();
    }
    reset_transport(app, shared, BluetoothState::Initializing);
}

fn release_input_session() -> Result<(), String> {
    if let Some(runtime) = runtime()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_mut()
    {
        let release = runtime.input.release_all();
        runtime.input.end_control_session();
        release
    } else {
        Ok(())
    }
}

/// Ends the phone's control session in the shared order, keeping the
/// transport. Returns whether held input was released.
fn end_control_session(app: &AppHandle) -> Result<(), String> {
    crate::control_session::end(
        app,
        crate::control_session::EndReason::PhoneDisconnected,
        &mut crate::control_session::With(|| stop_all_repeats(app), release_input_session),
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn interactive_wake_retries_failed_bluetooth_without_restarting_switch_capture() {
        use super::{bluetooth_resume_generation, PowerCycle, PowerSignal, RecoveryCoordinator};
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let mut bluetooth = RecoveryCoordinator::default();
        let mut cycle = PowerCycle::default();
        cycle.accept(PowerSignal::Suspend);
        bluetooth.suspend();
        let automatic = cycle.accept(PowerSignal::ResumeAutomatic);
        assert!(automatic);
        let generation = bluetooth_resume_generation(&mut bluetooth, automatic, now).unwrap();
        assert!(bluetooth.mark_terminal(generation));
        // The user returns after unattended recovery exhausted its retries.
        let interactive = cycle.accept(PowerSignal::ResumeInteractive);
        assert!(
            !interactive,
            "the replacement switch listener must stay intact"
        );
        let retry =
            bluetooth_resume_generation(&mut bluetooth, interactive, now + Duration::from_secs(60))
                .unwrap();
        assert_ne!(generation, retry);
        // More interactive notifications cannot interrupt in-flight recovery
        // or reset a healthy connection and its new mobile session.
        assert!(
            bluetooth_resume_generation(&mut bluetooth, false, now + Duration::from_secs(61))
                .is_none()
        );
        assert!(bluetooth.mark_active(retry));
        assert!(
            bluetooth_resume_generation(&mut bluetooth, false, now + Duration::from_secs(62))
                .is_none()
        );
        assert!(bluetooth.is_active(retry));
    }
    #[test]
    fn radio_recovery_during_sleep_cannot_suppress_switch_resume_or_duplicate_it() {
        use super::{PowerCycle, PowerSignal, RecoveryCoordinator};
        use std::time::Instant;
        let now = Instant::now();
        let mut bluetooth = RecoveryCoordinator::default();
        let mut power_cycle = PowerCycle::default();
        bluetooth.suspend();
        assert!(power_cycle.accept(PowerSignal::Suspend));
        // The real radio-Off callback interrupts the transport, and radio-On
        // starts recovery before Windows delivers its resume notification.
        bluetooth.interrupt_terminal();
        assert!(bluetooth.recover_from_terminal().is_some());
        assert!(bluetooth.resume(now).is_none());
        // This independent gate still delivers resume to local switches.
        assert!(power_cycle.accept(PowerSignal::ResumeAutomatic));
        assert!(!power_cycle.accept(PowerSignal::ResumeInteractive));
        power_cycle.accept(PowerSignal::Suspend);
        assert!(power_cycle.accept(PowerSignal::ResumeAutomatic));
    }
    use super::{
        advertisement_startup_decision, advertisement_status_needs_recovery,
        has_other_switchify_process, pointer_profile_for_display, run_notification_worker,
        running_processes, select_notification_bytes, should_cancel_pending_pairings,
        validate_notification_statuses, wait_for_advertising_readiness,
        AdvertisementStartupDecision, NotificationDispatcher, NOTIFICATION_BYTES,
        NOTIFICATION_DELIVERY_ERROR,
    };
    use crate::display_navigation::Display;
    use crate::phone_messages::SubscriberChange;
    use crate::protocol::{
        create_notification_frames, pointer_profile_response, BluetoothFrame, EngineEvent,
        FrameReassembler, NotificationTarget, PointerProfile, ProtocolEngine,
        MAX_QUEUED_NOTIFICATION_FRAMES,
    };
    use crate::state::AppSettings;
    use serde_json::json;
    use std::collections::{HashMap, HashSet};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    use tokio::sync::oneshot;
    use windows::Devices::Bluetooth::BluetoothError;
    use windows::Devices::Bluetooth::GenericAttributeProfile::{
        GattCommunicationStatus, GattServiceProviderAdvertisementStatus,
    };

    async fn wait_for_frame_count(frames: &Arc<Mutex<Vec<Vec<u8>>>>, expected: usize) {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if frames
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .len()
                    >= expected
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("notification worker did not make progress");
    }

    fn reassemble_messages(frames: &[Vec<u8>]) -> Vec<String> {
        let mut reassembler = FrameReassembler::default();
        let mut messages = Vec::new();
        for (index, frame) in frames.iter().enumerate() {
            let frame: BluetoothFrame = serde_json::from_slice(frame).unwrap();
            if let Some(message) = reassembler.accept(frame, index as i64).unwrap() {
                messages.push(message);
            }
        }
        messages
    }

    fn receive_engine_message(engine: &mut ProtocolEngine, message: &str) -> EngineEvent {
        create_notification_frames(message, NOTIFICATION_BYTES)
            .unwrap()
            .into_iter()
            .find_map(|frame| engine.receive_frame(&frame, 1_724_000_000_000).unwrap())
            .expect("complete protocol message")
    }

    fn seen(count: u32, ids: Option<&[&str]>) -> super::SeenSubscribers {
        super::SeenSubscribers {
            count,
            ids: ids.map(id_set),
        }
    }

    fn id_set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    fn classify(
        previous: super::SeenSubscribers,
        count: u32,
        ids: Option<&[&str]>,
    ) -> SubscriberChange {
        super::classify_subscriber_change(&previous, count, ids.map(id_set).as_ref(), 160)
    }

    const JOINED: SubscriberChange = SubscriberChange::Joined {
        notification_bytes: 160,
    };
    const REPLACED: SubscriberChange = SubscriberChange::Replaced {
        notification_bytes: 160,
    };

    #[test]
    fn a_first_subscriber_without_known_identities_joins() {
        assert_eq!(classify(seen(0, None), 1, Some(&["a"])), JOINED);
        assert_eq!(classify(super::SeenSubscribers::default(), 1, None), JOINED);
    }

    #[test]
    fn the_same_set_reported_again_or_reordered_is_a_join() {
        assert_eq!(
            classify(seen(2, Some(&["a", "b"])), 2, Some(&["b", "a"])),
            JOINED
        );
    }

    #[test]
    fn a_phone_swapped_for_another_is_replaced() {
        assert_eq!(classify(seen(1, Some(&["a"])), 1, Some(&["b"])), REPLACED);
        assert_eq!(
            classify(seen(1, Some(&["a"])), 2, Some(&["b", "c"])),
            REPLACED
        );
    }

    #[test]
    fn a_phone_added_to_a_known_one_joins() {
        assert_eq!(
            classify(seen(1, Some(&["a"])), 2, Some(&["a", "b"])),
            JOINED
        );
    }

    #[test]
    fn two_phones_swapped_for_one_new_one_is_replaced() {
        assert_eq!(
            classify(seen(2, Some(&["a", "b"])), 1, Some(&["c"])),
            REPLACED
        );
    }

    fn ends_session(previous: super::SeenSubscribers, count: u32, ids: Option<&[&str]>) -> bool {
        super::subscriber_change_ends_session(&previous, count, ids.map(id_set).as_ref())
    }

    #[test]
    fn the_session_ends_when_no_known_phone_remains() {
        // The last phone left.
        assert!(ends_session(seen(1, Some(&["a"])), 0, Some(&[])));
        assert!(ends_session(seen(2, None), 0, None));
        // Every known phone was swapped for new ones in one event.
        assert!(ends_session(seen(1, Some(&["a"])), 1, Some(&["b"])));
        assert!(ends_session(seen(2, Some(&["a", "b"])), 1, Some(&["c"])));
        assert!(ends_session(seen(1, Some(&["a"])), 2, Some(&["b", "c"])));
    }

    #[test]
    fn partial_lists_end_the_session_but_never_log_a_disconnect() {
        // Phone a's identity could no longer be read. Releasing its input is
        // safer than handing it on, but it is not logged as gone.
        assert!(ends_session(seen(1, Some(&["a"])), 1, Some(&[])));
        assert_eq!(classify(seen(1, Some(&["a"])), 1, Some(&[])), JOINED);
        // Only b is readable among two phones: a cannot be seen, so the
        // session ends, while classification falls back to the counts.
        assert!(ends_session(seen(1, Some(&["a"])), 2, Some(&["b"])));
        assert_eq!(classify(seen(1, Some(&["a"])), 2, Some(&["b"])), JOINED);
        // A known phone still readable keeps the session, even in a partial
        // list.
        assert!(!ends_session(seen(1, Some(&["a"])), 2, Some(&["a"])));
        // A partial previous list is not known: two phones, only a readable,
        // then b (already there) and c.
        assert!(!ends_session(seen(2, Some(&["a"])), 2, Some(&["b", "c"])));
        assert_eq!(
            classify(seen(2, Some(&["a"])), 2, Some(&["b", "c"])),
            JOINED
        );
        // A partial list is not stored as known.
        let stored = super::SeenSubscribers::new(2, Some(&id_set(&["a"])));
        assert_eq!(stored.count, 2);
        assert!(stored.ids.is_none());
        let stored = super::SeenSubscribers::new(1, Some(&id_set(&["a"])));
        assert_eq!(stored.ids, Some(id_set(&["a"])));
    }

    #[test]
    fn the_orphan_sweep_runs_only_on_a_complete_list() {
        let complete = id_set(&["a", "b"]);
        assert_eq!(
            super::ids_for_orphan_sweep(2, Some(&complete)),
            Some(&complete)
        );
        // A connected phone whose identity could not be read keeps its
        // pairing request.
        let partial = id_set(&["b"]);
        assert_eq!(super::ids_for_orphan_sweep(2, Some(&partial)), None);
        assert_eq!(super::ids_for_orphan_sweep(1, Some(&HashSet::new())), None);
        assert_eq!(super::ids_for_orphan_sweep(1, None), None);
    }

    #[test]
    fn the_session_continues_while_a_known_phone_remains() {
        assert!(!ends_session(seen(1, Some(&["a"])), 2, Some(&["a", "b"])));
        assert!(!ends_session(
            seen(2, Some(&["a", "b"])),
            2,
            Some(&["b", "c"])
        ));
        assert!(!ends_session(seen(2, Some(&["a", "b"])), 1, Some(&["b"])));
        // A first subscriber, or identities that cannot be read, cannot show
        // a swap.
        assert!(!ends_session(seen(0, Some(&[])), 1, Some(&["a"])));
        assert!(!ends_session(
            super::SeenSubscribers::default(),
            1,
            Some(&["a"])
        ));
        assert!(!ends_session(seen(1, Some(&["a"])), 1, None));
        assert!(!ends_session(seen(1, None), 1, Some(&["b"])));
    }

    #[test]
    fn a_known_phone_leaving_without_a_new_one_is_left() {
        assert_eq!(
            classify(seen(2, Some(&["a", "b"])), 1, Some(&["b"])),
            SubscriberChange::Left
        );
    }

    #[test]
    fn a_drop_to_zero_is_left() {
        assert_eq!(
            classify(seen(1, Some(&["a"])), 0, Some(&[])),
            SubscriberChange::Left
        );
        assert_eq!(classify(seen(2, None), 0, None), SubscriberChange::Left);
    }

    #[test]
    fn unreadable_identities_fall_back_to_the_count() {
        assert_eq!(classify(seen(1, Some(&["a"])), 1, None), JOINED);
        assert_eq!(classify(seen(1, None), 2, Some(&["a", "b"])), JOINED);
        assert_eq!(
            classify(seen(2, Some(&["a", "b"])), 1, None),
            SubscriberChange::Left
        );
    }

    #[test]
    fn pending_pairings_clear_only_after_the_final_subscriber_leaves() {
        assert!(should_cancel_pending_pairings(Some(0)));
        assert!(!should_cancel_pending_pairings(Some(1)));
        assert!(!should_cancel_pending_pairings(Some(2)));
        assert!(!should_cancel_pending_pairings(None));
    }

    #[test]
    fn only_fully_started_advertising_is_terminally_successful() {
        assert!(!advertisement_status_needs_recovery(
            GattServiceProviderAdvertisementStatus::Started
        ));
        assert!(advertisement_status_needs_recovery(
            GattServiceProviderAdvertisementStatus::Aborted
        ));
        assert!(advertisement_status_needs_recovery(
            GattServiceProviderAdvertisementStatus::StartedWithoutAllAdvertisementData
        ));
        assert!(advertisement_status_needs_recovery(
            GattServiceProviderAdvertisementStatus::Stopped
        ));
    }

    #[test]
    fn transient_startup_statuses_wait_for_windows_to_settle() {
        for status in [
            GattServiceProviderAdvertisementStatus::Created,
            GattServiceProviderAdvertisementStatus::Stopped,
            GattServiceProviderAdvertisementStatus::Aborted,
        ] {
            assert_eq!(
                advertisement_startup_decision(status, BluetoothError::Success),
                AdvertisementStartupDecision::Pending
            );
        }
        assert_eq!(
            advertisement_startup_decision(
                GattServiceProviderAdvertisementStatus::Started,
                BluetoothError::Success,
            ),
            AdvertisementStartupDecision::Ready
        );
    }

    #[test]
    fn real_abort_errors_and_incomplete_advertising_fail_startup() {
        assert_eq!(
            advertisement_startup_decision(
                GattServiceProviderAdvertisementStatus::Aborted,
                BluetoothError::OtherError,
            ),
            AdvertisementStartupDecision::Failed
        );
        assert_eq!(
            advertisement_startup_decision(
                GattServiceProviderAdvertisementStatus::StartedWithoutAllAdvertisementData,
                BluetoothError::Success,
            ),
            AdvertisementStartupDecision::Failed
        );
    }

    #[tokio::test]
    async fn transient_abort_can_be_followed_by_started() {
        let (sender, receiver) = oneshot::channel();
        sender.send(Ok(())).unwrap();
        wait_for_advertising_readiness(receiver, Duration::from_secs(1), || {
            panic!("a ready callback must avoid the timeout status check")
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn persistent_abort_fails_after_the_settling_window() {
        let (_sender, receiver) = oneshot::channel();
        assert_eq!(
            wait_for_advertising_readiness(receiver, Duration::ZERO, || {
                Ok(GattServiceProviderAdvertisementStatus::Aborted)
            })
            .await,
            Err(format!(
                "Bluetooth advertising did not report readiness in time ({:?}).",
                GattServiceProviderAdvertisementStatus::Aborted
            ))
        );
    }

    #[tokio::test]
    async fn cancelled_startup_stops_waiting_for_readiness() {
        let (sender, receiver) = oneshot::channel();
        drop(sender);
        assert_eq!(
            wait_for_advertising_readiness(receiver, Duration::from_secs(1), || {
                panic!("a cancelled callback must avoid the timeout status check")
            })
            .await,
            Err("Bluetooth advertising readiness was cancelled.".into())
        );
    }

    #[test]
    fn notification_size_uses_the_smallest_current_subscriber_limit() {
        assert_eq!(select_notification_bytes([Some(514)]), Some(514));
        assert_eq!(
            select_notification_bytes([Some(514), Some(247), Some(380)]),
            Some(247)
        );
        assert_eq!(select_notification_bytes([Some(514), None]), Some(160));
        assert_eq!(select_notification_bytes([Some(0)]), Some(160));
        assert_eq!(select_notification_bytes([]), None);
    }

    #[test]
    fn notification_queue_rejects_messages_without_a_subscriber() {
        let dispatcher = NotificationDispatcher::default();
        assert_eq!(
            dispatcher.enqueue("response", NotificationTarget::AllSubscribers),
            Err("No mobile device is subscribed for notifications.".into())
        );
    }

    #[tokio::test]
    async fn notification_queue_uses_the_latest_reported_limit_for_each_message() {
        let dispatcher = NotificationDispatcher::default();
        let message = "pointer-profile".repeat(80);

        dispatcher.subscribers_changed(1, 514);
        dispatcher
            .enqueue(&message, NotificationTarget::AllSubscribers)
            .unwrap();
        let (_, wide, _) = dispatcher.next_message().await.unwrap().into_parts();
        assert!(wide.iter().all(|frame| frame.len() <= 514));

        dispatcher.subscribers_changed(1, 247);
        dispatcher
            .enqueue(&message, NotificationTarget::AllSubscribers)
            .unwrap();
        let (_, narrow, _) = dispatcher.next_message().await.unwrap().into_parts();
        assert!(narrow.iter().all(|frame| frame.len() <= 247));
        assert!(narrow.len() > wide.len());
    }

    #[test]
    fn subscriber_change_rejects_frames_built_for_the_previous_limit() {
        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, 514);
        let delivery = dispatcher.delivery();
        let frames = create_notification_frames(&"pointer-profile".repeat(80), 514).unwrap();

        dispatcher.subscribers_changed(2, 247);

        assert_eq!(
            dispatcher.enqueue_frames_for(
                Some(delivery),
                frames,
                NotificationTarget::AllSubscribers
            ),
            Err("Bluetooth notification subscription changed.".into())
        );
        assert!(!dispatcher.is_current(&delivery, &NotificationTarget::AllSubscribers));
        assert_eq!(dispatcher.queued_frames(), 0);
    }

    #[test]
    fn unchanged_preflight_refresh_preserves_the_current_generation() {
        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, 514);
        let delivery = dispatcher.delivery();

        dispatcher.subscribers_refreshed(1, 514);

        assert!(dispatcher.is_current(&delivery, &NotificationTarget::AllSubscribers));
    }

    #[tokio::test]
    async fn queued_reply_to_one_client_survives_another_client_joining_and_leaving() {
        let dispatcher = NotificationDispatcher::default();
        let phone_a = HashMap::from([("central-a".to_string(), NOTIFICATION_BYTES)]);
        let both = HashMap::from([
            ("central-a".to_string(), NOTIFICATION_BYTES),
            ("central-b".to_string(), NOTIFICATION_BYTES),
        ]);
        dispatcher.update_subscribers(1, NOTIFICATION_BYTES, phone_a.clone(), true);
        dispatcher
            .enqueue("approved", NotificationTarget::Central("central-a".into()))
            .unwrap();
        dispatcher
            .enqueue("broadcast", NotificationTarget::AllSubscribers)
            .unwrap();
        let queued = dispatcher.queued_frames();

        dispatcher.update_subscribers(2, NOTIFICATION_BYTES, both, true);
        assert_eq!(dispatcher.queued_frames(), queued);
        dispatcher.update_subscribers(1, NOTIFICATION_BYTES, phone_a, true);
        assert_eq!(dispatcher.queued_frames(), queued);

        let (delivery, _, target) = dispatcher.next_message().await.unwrap().into_parts();
        assert_eq!(target, NotificationTarget::Central("central-a".into()));
        assert!(dispatcher.is_current(&delivery, &target));
        let (delivery, _, target) = dispatcher.next_message().await.unwrap().into_parts();
        assert_eq!(target, NotificationTarget::AllSubscribers);
        assert!(dispatcher.is_current(&delivery, &target));
    }

    #[test]
    fn unreadable_client_identity_keeps_a_queued_reply() {
        let dispatcher = NotificationDispatcher::default();
        let phone_a = HashMap::from([("central-a".to_string(), NOTIFICATION_BYTES)]);
        dispatcher.update_subscribers(1, NOTIFICATION_BYTES, phone_a.clone(), true);
        dispatcher
            .enqueue("approved", NotificationTarget::Central("central-a".into()))
            .unwrap();
        let queued = dispatcher.queued_frames();

        // The identity cannot be read during a refresh, but no client left.
        dispatcher.update_subscribers(1, NOTIFICATION_BYTES, HashMap::new(), false);
        assert_eq!(dispatcher.queued_frames(), queued);
        // A second client joins whose identity cannot be read.
        dispatcher.update_subscribers(2, NOTIFICATION_BYTES, phone_a, true);
        assert_eq!(dispatcher.queued_frames(), queued);

        // When a client really leaves, the unreadable ones are not kept.
        dispatcher.update_subscribers(1, NOTIFICATION_BYTES, HashMap::new(), true);
        assert_eq!(dispatcher.queued_frames(), 0);
    }

    /// Starts sending a reply to central A, applies `change` after its first
    /// frame, then sends a broadcast and returns the reported errors.
    async fn errors_after_cutting_off_a_reply(
        change: impl FnOnce(&NotificationDispatcher),
    ) -> Vec<String> {
        let dispatcher = NotificationDispatcher::default();
        dispatcher.update_subscribers(
            2,
            300,
            HashMap::from([
                ("central-a".to_string(), 300),
                ("central-b".to_string(), 300),
            ]),
            true,
        );
        let errors = Arc::new(Mutex::new(Vec::new()));
        let worker_errors = errors.clone();
        let sent = Arc::new(Mutex::new(Vec::new()));
        let worker_sent = sent.clone();
        let (sent_tx, sent_rx) = oneshot::channel::<()>();
        let (release_tx, release_rx) = oneshot::channel::<()>();
        let gates = Arc::new(Mutex::new(Some((sent_tx, release_rx))));
        let worker = tokio::spawn(run_notification_worker(
            dispatcher.clone(),
            move |_frame, target| {
                worker_sent
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(target);
                let gate = gates
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .take();
                async move {
                    if let Some((sent, release)) = gate {
                        let _ = sent.send(());
                        let _ = release.await;
                    }
                    Ok(())
                }
            },
            move |error| {
                worker_errors
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(error.to_string());
            },
        ));

        dispatcher
            .enqueue(
                &"token".repeat(100),
                NotificationTarget::Central("central-a".into()),
            )
            .unwrap();
        sent_rx.await.unwrap();
        change(&dispatcher);
        release_tx.send(()).unwrap();
        dispatcher
            .enqueue("done", NotificationTarget::AllSubscribers)
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while !sent
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .contains(&NotificationTarget::AllSubscribers)
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        worker.abort();
        let errors = errors
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        errors
    }

    #[tokio::test]
    async fn a_reply_cut_off_while_its_client_stays_reports_a_delivery_error() {
        // Central A now takes smaller notifications than the reply was cut
        // for, so the rest of the reply is not sent.
        let errors = errors_after_cutting_off_a_reply(|dispatcher| {
            dispatcher.update_subscribers(
                2,
                200,
                HashMap::from([
                    ("central-a".to_string(), 200),
                    ("central-b".to_string(), 300),
                ]),
                false,
            );
        })
        .await;
        assert_eq!(errors, [NOTIFICATION_DELIVERY_ERROR.to_string()]);
    }

    #[tokio::test]
    async fn a_reply_to_a_client_that_left_is_dropped_without_an_error() {
        let errors = errors_after_cutting_off_a_reply(|dispatcher| {
            dispatcher.update_subscribers(
                1,
                300,
                HashMap::from([("central-b".to_string(), 300)]),
                true,
            );
        })
        .await;
        assert!(errors.is_empty());
    }

    #[test]
    fn a_smaller_client_size_drops_a_queued_reply_cut_for_a_larger_one() {
        let dispatcher = NotificationDispatcher::default();
        dispatcher.update_subscribers(
            1,
            300,
            HashMap::from([("central-a".to_string(), 300)]),
            true,
        );
        dispatcher
            .enqueue("approved", NotificationTarget::Central("central-a".into()))
            .unwrap();

        // Another client joining at a smaller size keeps it: it was cut for
        // central A, which still takes it.
        dispatcher.update_subscribers(
            2,
            200,
            HashMap::from([
                ("central-a".to_string(), 300),
                ("central-b".to_string(), 200),
            ]),
            true,
        );
        assert_eq!(dispatcher.queued_frames(), 1);

        // A smaller size for central A itself drops it.
        dispatcher.update_subscribers(
            2,
            200,
            HashMap::from([
                ("central-a".to_string(), 200),
                ("central-b".to_string(), 200),
            ]),
            false,
        );
        assert_eq!(dispatcher.queued_frames(), 0);

        // So does an unreadable identity whose size fell back to the
        // smallest one.
        dispatcher.update_subscribers(
            1,
            300,
            HashMap::from([("central-a".to_string(), 300)]),
            true,
        );
        dispatcher
            .enqueue("approved", NotificationTarget::Central("central-a".into()))
            .unwrap();
        dispatcher.update_subscribers(1, NOTIFICATION_BYTES, HashMap::new(), false);
        assert_eq!(dispatcher.queued_frames(), 0);
    }

    #[tokio::test]
    async fn notification_worker_awaits_each_frame_before_submitting_the_next() {
        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, NOTIFICATION_BYTES);
        let message = "pointer-profile".repeat(80);
        let expected = create_notification_frames(&message, NOTIFICATION_BYTES).unwrap();
        assert!(expected.len() > 1);

        let submitted = Arc::new(Mutex::new(Vec::new()));
        let (release_tx, release_rx) = oneshot::channel();
        let first_gate = Arc::new(Mutex::new(Some(release_rx)));
        let worker_submitted = submitted.clone();
        let worker_gate = first_gate.clone();
        let worker = tokio::spawn(run_notification_worker(
            dispatcher.clone(),
            move |frame, _target| {
                let submitted = worker_submitted.clone();
                let gate = worker_gate.clone();
                async move {
                    let release = {
                        let mut submitted = submitted
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        submitted.push(frame);
                        if submitted.len() == 1 {
                            gate.lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .take()
                        } else {
                            None
                        }
                    };
                    if let Some(release) = release {
                        release.await.map_err(|_| "gate closed".to_string())?;
                    }
                    Ok(())
                }
            },
            |_| {},
        ));

        dispatcher
            .enqueue(&message, NotificationTarget::AllSubscribers)
            .unwrap();
        wait_for_frame_count(&submitted, 1).await;
        assert_eq!(
            submitted
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .len(),
            1
        );
        release_tx.send(()).unwrap();
        wait_for_frame_count(&submitted, expected.len()).await;
        let submitted = submitted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(submitted.len(), expected.len());
        assert_eq!(reassemble_messages(&submitted), [message]);
        worker.abort();
    }

    #[tokio::test]
    async fn concurrent_notification_messages_never_interleave_frames() {
        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, NOTIFICATION_BYTES);
        let left = "left-response".repeat(70);
        let right = "right-response".repeat(70);
        let expected_frames = create_notification_frames(&left, NOTIFICATION_BYTES)
            .unwrap()
            .len()
            + create_notification_frames(&right, NOTIFICATION_BYTES)
                .unwrap()
                .len();
        let submitted = Arc::new(Mutex::new(Vec::new()));
        let worker_submitted = submitted.clone();
        let worker = tokio::spawn(run_notification_worker(
            dispatcher.clone(),
            move |frame, _target| {
                let submitted = worker_submitted.clone();
                async move {
                    submitted
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push(frame);
                    tokio::task::yield_now().await;
                    Ok(())
                }
            },
            |_| {},
        ));

        let left_dispatcher = dispatcher.clone();
        let right_dispatcher = dispatcher.clone();
        let queued_left = left.clone();
        let queued_right = right.clone();
        let (left_result, right_result) = tokio::join!(
            async move { left_dispatcher.enqueue(&queued_left, NotificationTarget::AllSubscribers) },
            async move { right_dispatcher.enqueue(&queued_right, NotificationTarget::AllSubscribers) }
        );
        left_result.unwrap();
        right_result.unwrap();
        wait_for_frame_count(&submitted, expected_frames).await;

        let submitted = submitted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let mut completed_ids = HashSet::new();
        let mut current_id: Option<String> = None;
        for frame in &submitted {
            let frame: BluetoothFrame = serde_json::from_slice(frame).unwrap();
            if current_id.as_deref() != Some(&frame.message_id) {
                if let Some(previous) = current_id.replace(frame.message_id.clone()) {
                    completed_ids.insert(previous);
                }
                assert!(!completed_ids.contains(&frame.message_id));
            }
        }
        assert_eq!(
            reassemble_messages(&submitted)
                .into_iter()
                .collect::<HashSet<_>>(),
            HashSet::from([left, right])
        );
        worker.abort();
    }

    #[tokio::test]
    async fn negotiated_profile_delivery_finishes_inside_remote_timeout() {
        let profile = PointerProfile {
            display_id: "display-1".into(),
            scale_factor: 1.5,
            x: -1280,
            y: 0,
            width: 2560,
            height: 1440,
            small_delta: 32,
            medium_delta: 86,
            large_delta: 187,
            display_navigation_supported: true,
            display_count: 3,
        };
        let response = pointer_profile_response("profile-1", &profile, &AppSettings::default());
        let legacy_frames = create_notification_frames(&response, NOTIFICATION_BYTES).unwrap();
        let negotiated_frames = create_notification_frames(&response, 514).unwrap();
        assert!(negotiated_frames.len() * 2 < legacy_frames.len());
        assert!(negotiated_frames.iter().all(|frame| frame.len() <= 514));

        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, 514);
        let submitted = Arc::new(Mutex::new(Vec::new()));
        let worker_submitted = submitted.clone();
        let worker = tokio::spawn(run_notification_worker(
            dispatcher.clone(),
            move |frame, _target| {
                let submitted = worker_submitted.clone();
                async move {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    submitted
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push(frame);
                    Ok(())
                }
            },
            |_| {},
        ));

        dispatcher
            .enqueue(&response, NotificationTarget::AllSubscribers)
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            wait_for_frame_count(&submitted, negotiated_frames.len()).await;
        })
        .await
        .expect("profile delivery exceeded Remote's timeout");
        assert_eq!(
            reassemble_messages(
                &submitted
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
            ),
            [response]
        );
        worker.abort();
    }

    #[tokio::test]
    async fn notification_failure_drops_only_the_current_message_remainder() {
        let failed_message = "failed-response".repeat(70);
        let next_message = json!({"type": "response", "ok": true}).to_string();
        let next_frames = create_notification_frames(&next_message, NOTIFICATION_BYTES).unwrap();
        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, NOTIFICATION_BYTES);
        let submitted = Arc::new(Mutex::new(Vec::new()));
        let errors = Arc::new(Mutex::new(Vec::new()));
        let attempts = Arc::new(Mutex::new(0_usize));
        let worker_submitted = submitted.clone();
        let worker_errors = errors.clone();
        let worker_attempts = attempts.clone();
        let worker = tokio::spawn(run_notification_worker(
            dispatcher.clone(),
            move |frame, _target| {
                let submitted = worker_submitted.clone();
                let attempts = worker_attempts.clone();
                async move {
                    submitted
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push(frame);
                    let mut attempts = attempts
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    *attempts += 1;
                    if *attempts == 1 {
                        Err("simulated failure".into())
                    } else {
                        Ok(())
                    }
                }
            },
            move |error| {
                worker_errors
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(error.to_string());
            },
        ));

        dispatcher
            .enqueue(&failed_message, NotificationTarget::AllSubscribers)
            .unwrap();
        dispatcher
            .enqueue(&next_message, NotificationTarget::AllSubscribers)
            .unwrap();
        wait_for_frame_count(&submitted, 1 + next_frames.len()).await;
        let submitted = submitted
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert_eq!(submitted.len(), 1 + next_frames.len());
        assert_eq!(reassemble_messages(&submitted), [next_message]);
        assert_eq!(
            *errors
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
            [NOTIFICATION_DELIVERY_ERROR]
        );
        worker.abort();
    }

    #[test]
    fn notification_queue_capacity_rejects_whole_messages_atomically() {
        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, NOTIFICATION_BYTES);
        dispatcher
            .enqueue_frames(vec![vec![0]; MAX_QUEUED_NOTIFICATION_FRAMES])
            .unwrap();
        assert_eq!(
            dispatcher.enqueue_frames(vec![vec![1], vec![2]]),
            Err("Bluetooth notification queue is full.".into())
        );
        assert_eq!(dispatcher.queued_frames(), MAX_QUEUED_NOTIFICATION_FRAMES);
    }

    #[test]
    fn notification_queue_always_admits_one_maximum_size_protocol_message() {
        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, NOTIFICATION_BYTES);
        let message = "x".repeat(crate::protocol::MAX_MESSAGE_BYTES);
        let frames = create_notification_frames(&message, NOTIFICATION_BYTES).unwrap();
        assert!(frames.len() > MAX_QUEUED_NOTIFICATION_FRAMES);

        dispatcher.enqueue_frames(frames.clone()).unwrap();
        assert_eq!(dispatcher.queued_frames(), frames.len());
        assert_eq!(
            dispatcher.enqueue_frames(vec![vec![1]]),
            Err("Bluetooth notification queue is full.".into())
        );
        assert_eq!(dispatcher.queued_frames(), frames.len());
    }

    #[tokio::test]
    async fn disconnect_discards_pending_and_in_flight_stale_output() {
        let stale_message = "stale-response".repeat(70);
        let pending_message = "pending-response".repeat(70);
        let replacement_message = "replacement-response".repeat(70);
        let replacement_frames =
            create_notification_frames(&replacement_message, NOTIFICATION_BYTES).unwrap();
        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, NOTIFICATION_BYTES);
        let submitted = Arc::new(Mutex::new(Vec::new()));
        let (release_tx, release_rx) = oneshot::channel();
        let first_gate = Arc::new(Mutex::new(Some(release_rx)));
        let worker_submitted = submitted.clone();
        let worker_gate = first_gate.clone();
        let worker = tokio::spawn(run_notification_worker(
            dispatcher.clone(),
            move |frame, _target| {
                let submitted = worker_submitted.clone();
                let gate = worker_gate.clone();
                async move {
                    let release = {
                        let mut submitted = submitted
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        submitted.push(frame);
                        if submitted.len() == 1 {
                            gate.lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .take()
                        } else {
                            None
                        }
                    };
                    if let Some(release) = release {
                        release.await.map_err(|_| "gate closed".to_string())?;
                    }
                    Ok(())
                }
            },
            |_| {},
        ));

        dispatcher
            .enqueue(&stale_message, NotificationTarget::AllSubscribers)
            .unwrap();
        dispatcher
            .enqueue(&pending_message, NotificationTarget::AllSubscribers)
            .unwrap();
        wait_for_frame_count(&submitted, 1).await;
        dispatcher.disconnect();
        assert!(dispatcher
            .enqueue("disconnected", NotificationTarget::AllSubscribers)
            .is_err());
        dispatcher.subscribers_changed(1, NOTIFICATION_BYTES);
        dispatcher
            .enqueue(&replacement_message, NotificationTarget::AllSubscribers)
            .unwrap();
        release_tx.send(()).unwrap();
        wait_for_frame_count(&submitted, 1 + replacement_frames.len()).await;
        assert_eq!(
            reassemble_messages(
                &submitted
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
            ),
            [replacement_message]
        );
        worker.abort();
    }

    #[tokio::test]
    async fn pairing_and_authentication_responses_use_the_serial_dispatcher() {
        let mut engine = ProtocolEngine::new("desktop-1".into());
        let pairing_request = json!({
            "version": 1,
            "id": "pair-1",
            "type": "pairing.request",
            "payload": {
                "deviceId": "android-1",
                "deviceName": "Pixel",
                "desktopId": "desktop-1",
                "requestNonce": "nonce-1"
            }
        })
        .to_string();
        assert!(matches!(
            receive_engine_message(&mut engine, &pairing_request),
            EngineEvent::PendingPairing { .. }
        ));
        let pairing_response = engine.approve_pairing("pair-1", 1_724_000_000_001).unwrap();
        let invalid_auth = json!({
            "version": 1,
            "id": "ping-1",
            "deviceId": "android-1",
            "timestamp": 1_724_000_000_000_i64,
            "type": "connection.ping",
            "payload": {},
            "auth": "invalid"
        })
        .to_string();
        let EngineEvent::Response(authentication_response) =
            receive_engine_message(&mut engine, &invalid_auth)
        else {
            panic!("expected authentication response");
        };
        assert!(authentication_response.contains("invalid_auth"));

        let expected_frames = create_notification_frames(&pairing_response, NOTIFICATION_BYTES)
            .unwrap()
            .len()
            + create_notification_frames(&authentication_response, NOTIFICATION_BYTES)
                .unwrap()
                .len();
        let dispatcher = NotificationDispatcher::default();
        dispatcher.subscribers_changed(1, NOTIFICATION_BYTES);
        let submitted = Arc::new(Mutex::new(Vec::new()));
        let worker_submitted = submitted.clone();
        let worker = tokio::spawn(run_notification_worker(
            dispatcher.clone(),
            move |frame, _target| {
                let submitted = worker_submitted.clone();
                async move {
                    submitted
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push(frame);
                    Ok(())
                }
            },
            |_| {},
        ));
        dispatcher
            .enqueue(&pairing_response, NotificationTarget::AllSubscribers)
            .unwrap();
        dispatcher
            .enqueue(&authentication_response, NotificationTarget::AllSubscribers)
            .unwrap();
        wait_for_frame_count(&submitted, expected_frames).await;
        assert_eq!(
            reassemble_messages(
                &submitted
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
            ),
            [pairing_response, authentication_response]
        );
        worker.abort();
    }

    #[test]
    fn notification_statuses_require_at_least_one_successful_client() {
        assert!(validate_notification_statuses([GattCommunicationStatus::Success]).is_ok());
        assert_eq!(
            validate_notification_statuses([]),
            Err(NOTIFICATION_DELIVERY_ERROR.into())
        );
        assert_eq!(
            validate_notification_statuses([
                GattCommunicationStatus::Success,
                GattCommunicationStatus::Unreachable,
            ]),
            Err(NOTIFICATION_DELIVERY_ERROR.into())
        );
    }

    #[test]
    fn a_bluetooth_owner_is_seen_until_it_is_released() {
        use super::{own, Own};
        let name = format!(r"Local\switchify-test-owner-{}", uuid::Uuid::new_v4());
        let Own::Mine(first) = own(&name) else {
            panic!("the first copy should own the name");
        };
        assert!(matches!(own(&name), Own::Taken));
        drop(first);
        assert!(matches!(own(&name), Own::Mine(_)));
    }

    fn processes(entries: &[(&str, u32)]) -> Vec<(String, u32)> {
        entries
            .iter()
            .map(|(name, id)| ((*name).to_string(), *id))
            .collect()
    }

    #[test]
    fn conflict_check_ignores_the_current_process() {
        assert!(!has_other_switchify_process(
            &processes(&[("Switchify PC.exe", 4242)]),
            4242
        ));
    }

    #[test]
    fn conflict_check_detects_another_switchify_process() {
        assert!(has_other_switchify_process(
            &processes(&[("Switchify PC.exe", 4242), ("SWITCHIFY PC.EXE", 7331)]),
            4242
        ));
    }

    #[test]
    fn conflict_check_ignores_unrelated_processes() {
        assert!(!has_other_switchify_process(
            &processes(&[
                ("Other App.exe", 7331),
                ("switchify-pc.exe", 7332),
                ("Switchify PC.exe.bak", 7333),
            ]),
            4242
        ));
    }

    #[test]
    fn process_snapshot_lists_this_process_by_its_image_name() {
        let me = std::process::id();
        let image = std::env::current_exe().unwrap();
        let image = image.file_name().unwrap().to_string_lossy().into_owned();
        let snapshot = running_processes().unwrap();
        assert!(snapshot
            .iter()
            .any(|(name, id)| *id == me && name.eq_ignore_ascii_case(&image)));
    }

    #[test]
    fn pointer_profile_uses_the_active_display_scale_and_live_count() {
        let profile = pointer_profile_for_display(
            &Display {
                name: "Retina".into(),
                scale_factor: 2.0,
                x: -3840,
                y: 0,
                width: 3840,
                height: 2160,
            },
            3,
        );
        assert_eq!(profile.display_id, "Retina:-1920:0:1920:1080:2");
        assert_eq!(
            (profile.x, profile.y, profile.width, profile.height),
            (-1920, 0, 1920, 1080)
        );
        assert_eq!(profile.display_count, 3);
        assert_eq!(
            (
                profile.small_delta,
                profile.medium_delta,
                profile.large_delta
            ),
            (24, 65, 140)
        );
    }

    #[tokio::test]
    async fn notification_worker_hands_each_frame_its_target() {
        let dispatcher = NotificationDispatcher::default();
        dispatcher.update_subscribers(
            2,
            NOTIFICATION_BYTES,
            HashMap::from([
                ("central-a".to_string(), NOTIFICATION_BYTES),
                ("central-b".to_string(), NOTIFICATION_BYTES),
            ]),
            true,
        );
        let sent = Arc::new(Mutex::new(Vec::new()));
        let worker_sent = sent.clone();
        let worker = tokio::spawn(run_notification_worker(
            dispatcher.clone(),
            move |frame, target| {
                let sent = worker_sent.clone();
                async move {
                    sent.lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push((frame, target));
                    Ok(())
                }
            },
            |_| {},
        ));
        let broadcast = "broadcast";
        let targeted = "token".repeat(100);
        let expected = create_notification_frames(broadcast, NOTIFICATION_BYTES)
            .unwrap()
            .len()
            + create_notification_frames(&targeted, NOTIFICATION_BYTES)
                .unwrap()
                .len();
        dispatcher
            .enqueue(broadcast, NotificationTarget::AllSubscribers)
            .unwrap();
        dispatcher
            .enqueue(&targeted, NotificationTarget::Central("central-a".into()))
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if sent
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .len()
                    >= expected
                {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("notification worker did not make progress");
        dispatcher.shutdown();
        tokio::time::timeout(Duration::from_secs(1), worker)
            .await
            .expect("worker should stop")
            .expect("worker should not panic");

        let sent = sent.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        assert_eq!(sent.len(), expected);
        assert_eq!(sent[0].1, NotificationTarget::AllSubscribers);
        assert!(sent.len() > 2);
        assert!(sent[1..]
            .iter()
            .all(|(_, target)| *target == NotificationTarget::Central("central-a".into())));
    }
}
