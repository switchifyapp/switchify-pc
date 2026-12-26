//! App-owned switch settings and local keyboard capture.
pub use crate::switch_input::Begun;
use crate::switch_input::{Capture, Event, Mode, StopReason};
use crate::switches::Settings;
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Mutex,
};
use tauri::{AppHandle, Emitter, Manager};
#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureState {
    pub active: bool,
    pub key: Option<String>,
    pub error: Option<String>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub settings: Settings,
    pub capture: CaptureState,
    pub supported: bool,
    pub keyboard_entry: bool,
    /// Rises with every view made, so the window can drop a view that
    /// arrives after a newer one (events and command replies are not ordered).
    pub revision: u64,
    /// How long a switch is held, while keyboard entry is on, to end it.
    pub resume_hold_ms: u64,
    pub error: Option<String>,
    pub escape_hold_ms: u64,
    pub unavailable_keys: Vec<String>,
}
struct Data {
    settings: Settings,
    capture: CaptureState,
    /// The session learning waits on, and may have to stop when it ends.
    /// `None` once learning has no session of its own left.
    capture_generation: Option<u64>,
    keyboard_entry: bool,
    error: Option<String>,
}
pub struct Controller {
    data: Mutex<Data>,
    broker: Mutex<Capture>,
    /// Set between the computer's suspend and resume signals. Scanning stays
    /// off while it is set, so the switch keys stay released through sleep.
    suspended: AtomicBool,
    /// Set while input is on another desktop and a switch was held there: a
    /// UAC prompt, the lock screen or Ctrl+Alt+Del has the screen. Scanning
    /// stays off while it is set. Kept apart from `suspended` so that waking
    /// does not start capture behind the lock screen, and input coming back
    /// does not start it during sleep.
    #[cfg(target_os = "windows")]
    paused_for_desktop: AtomicBool,
    /// The generation of the session that pause last stopped, or 0 for none:
    /// sessions count from 1. Tells its stop from one for sleep, which
    /// carries the same reason.
    #[cfg(target_os = "windows")]
    stopped_for_desktop: AtomicU64,
    /// Counts the views made; see `View::revision`.
    revisions: AtomicU64,
}
/// Where a changed view is sent: the app's window, or a recorder in tests.
pub trait Publish {
    fn publish(&self, view: &View);
}
impl Publish for AppHandle {
    fn publish(&self, view: &View) {
        let _ = self.emit("switches-changed", view);
    }
}
fn path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|p| p.join("switch-settings.json"))
        .map_err(|e| e.to_string())
}
fn persist(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    let path = path(app)?;
    persist_path(&path, settings)
}
fn persist_path(path: &std::path::Path, settings: &Settings) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or("Switch settings directory is unavailable.")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    // Existing storage helper uses atomic replacement for desktop state.
    crate::storage::AppStorage::write_switch_settings(path, settings)
}

fn read_optional<T: serde::de::DeserializeOwned>(
    path: &std::path::Path,
) -> Result<Option<T>, String> {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("Switch settings could not be read: {e}")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn load_settings(path: &std::path::Path) -> Result<Settings, String> {
    // Keep the migration marker local even when switches sync or are deleted.
    // Older builds can read the settings only if every switch has a key
    // and none has Android sharing enabled.
    let marker = path.with_file_name("remote-switches.migrated");
    let migrated = marker.try_exists().map_err(|e| e.to_string())?;
    let saved = read_optional::<Settings>(path)?;
    let previous_count = saved.as_ref().map(|settings| settings.bindings.len());
    let mut settings = if let Some(saved) = saved {
        saved
    } else if let Some(config) =
        read_optional::<crate::point_scan::Config>(&path.with_file_name("point-scan.json"))?
    {
        config.validate()?;
        Settings::migrate(&config)
    } else {
        Settings::default()
    };
    // If the app stopped after the atomic save but before the marker,
    // the new bindings themselves show the import already succeeded.
    let mut write_marker = !migrated;
    if write_marker && !settings.bindings.iter().any(|b| b.migrated_slot()) {
        let remote = read_optional::<crate::remote_scan::Config>(
            &path.with_file_name(crate::switches::LEGACY_REMOTE_FILE),
        );
        match remote {
            Ok(Some(config)) if config.validate().is_ok() => settings.migrate_remote(&config.slots),
            Ok(None) => {}
            // Retry after repair, but still persist even an empty local switch list.
            _ => write_marker = false,
        }
    }
    settings.validate()?;
    if previous_count != Some(settings.bindings.len()) {
        persist_path(path, &settings)?;
    }
    if write_marker {
        std::fs::write(marker, [])
            .map_err(|e| format!("Could not finish switch migration: {e}"))?;
    }
    Ok(settings)
}
impl Controller {
    fn new(app: &AppHandle) -> Self {
        let load = || load_settings(&path(app)?);
        let (settings, error) = match load() {
            Ok(s) => (s, None),
            Err(e) => (Settings::default(), Some(e)),
        };
        Self {
            data: Mutex::new(Data {
                settings,
                capture: CaptureState::default(),
                capture_generation: None,
                keyboard_entry: false,
                error,
            }),
            broker: Mutex::new(Capture::new()),
            suspended: AtomicBool::new(false),
            #[cfg(target_os = "windows")]
            paused_for_desktop: AtomicBool::new(false),
            #[cfg(target_os = "windows")]
            stopped_for_desktop: AtomicU64::new(0),
            revisions: AtomicU64::new(0),
        }
    }
    pub fn view(&self) -> View {
        let d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        View {
            settings: d.settings.clone(),
            capture: d.capture.clone(),
            keyboard_entry: d.keyboard_entry,
            // Taken while the data is locked, so a later revision never
            // shows older data.
            revision: self.revisions.fetch_add(1, Ordering::SeqCst) + 1,
            resume_hold_ms: RESUME_HOLD_MS,
            supported: cfg!(any(target_os = "windows", target_os = "macos")),
            error: d.error.clone(),
            escape_hold_ms: d.settings.local_escape_ms(),
            unavailable_keys: d
                .settings
                .bindings
                .iter()
                .filter(|b| b.is_local() && !crate::switch_input::supported_key(&b.key))
                .map(|b| b.key.clone())
                .collect(),
        }
    }
    pub fn keyboard_entry(&self) -> bool {
        self.data
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .keyboard_entry
    }
    /// Returns whether keyboard entry changed.
    pub fn set_keyboard_entry(&self, to: &dyn Publish, active: bool) -> Result<bool, String> {
        let mut d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        if active && d.capture.active {
            return Err("Finish learning the switch before typing with the keyboard.".into());
        }
        let changed = d.keyboard_entry != active;
        d.keyboard_entry = active;
        drop(d);
        if active {
            self.stop();
        }
        // The one place keyboard entry changes, so every change reaches the
        // window, including one undone straight away.
        if changed {
            self.publish(to);
        }
        Ok(changed)
    }
    /// Starts keyboard entry while the main window has focus. Focus is
    /// checked again once it is on: a focus loss that lands between the
    /// first check and the change could otherwise leave it on while the
    /// person is in another app. A loss after the second check reaches
    /// `focus_lost`, which ends it.
    /// A focus query that fails is reported as it is, not as lost focus.
    /// Only an entry this call turned on is turned off again: one already
    /// on belongs to an earlier request.
    pub fn begin_keyboard_entry(
        &self,
        to: &dyn Publish,
        focused: impl Fn() -> Result<bool, String>,
    ) -> Result<(), String> {
        if !focused()? {
            return Err(UNFOCUSED_ENTRY_MESSAGE.into());
        }
        let turned_on = self.set_keyboard_entry(to, true)?;
        let still_focused = focused();
        if turned_on && !matches!(still_focused, Ok(true)) {
            self.end_keyboard_entry(to);
        }
        match still_focused {
            Ok(true) => Ok(()),
            Ok(false) => Err(UNFOCUSED_ENTRY_MESSAGE.into()),
            Err(error) => Err(error),
        }
    }
    /// Ends keyboard entry.
    fn end_keyboard_entry(&self, to: &dyn Publish) {
        // Ending never fails: only starting is refused while learning.
        let _ = self.set_keyboard_entry(to, false);
    }
    /// The main window lost focus or was hidden. Learning ends, and so does
    /// keyboard entry: it only starts while Switchify PC has focus, so the
    /// switch keys come back before the person types anywhere else. The
    /// switch editor pauses them again when the window regains focus.
    /// Each change publishes itself: learning here, keyboard entry in
    /// `set_keyboard_entry`.
    pub fn focus_lost(&self, to: &dyn Publish) {
        if self.end_learning() {
            self.publish(to);
        }
        self.end_keyboard_entry(to);
    }
    fn require_switch_control(&self) -> Result<(), String> {
        if self.keyboard_entry() {
            Err(KEYBOARD_ENTRY_MESSAGE.into())
        } else {
            Ok(())
        }
    }
    pub fn active_generation(&self, generation: u64) -> bool {
        let status = self
            .broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .status();
        status.mode == Mode::Active && status.generation == generation
    }
    pub fn generation(&self) -> u64 {
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .status()
            .generation
    }
    pub fn settings(&self) -> Settings {
        self.view().settings
    }
    /// Capture is running, or its worker is still starting.
    fn capture_busy(&self) -> bool {
        let broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        broker.status().mode != Mode::Off || broker.starting()
    }
    pub fn save(&self, app: &AppHandle, settings: Settings) -> Result<View, String> {
        settings.validate()?;
        if self.capture_busy() {
            return Err("Finish learning the switch before changing switches.".into());
        }
        {
            let d = self.data.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(error) = &d.error {
                return Err(error.clone());
            }
        }
        persist(app, &settings)?;
        self.data.lock().unwrap_or_else(|p| p.into_inner()).settings = settings;
        self.publish(app);
        Ok(self.view())
    }
    /// The computer is going to sleep: release the switch keys. Scanning
    /// sees the stop and re-arms after wake.
    pub fn suspend(&self) {
        self.suspended.store(true, Ordering::SeqCst);
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .suspend();
    }
    /// The computer woke: let capture start again even if its worker was
    /// lost during the sleep.
    pub fn resume(&self) {
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .resume();
        self.suspended.store(false, Ordering::SeqCst);
    }
    #[cfg(target_os = "windows")]
    pub fn display_returned(&self) {
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .display_returned();
        self.suspended.store(false, Ordering::SeqCst);
    }
    /// Told on every heartbeat whether this desktop still receives input.
    /// Only the heartbeat calls it, so one call never overlaps another.
    ///
    /// A switch held while input is elsewhere can be released where the
    /// listener cannot hear it. Left alone, capture would go on waiting for
    /// that release: the emergency hold would fire behind the prompt, and the
    /// switch's next press would be swallowed as a repeat (#1990). So capture
    /// pauses as it does for sleep, and the listener is replaced when input
    /// returns, as it is when the screen comes back on. With no switch held
    /// there is no release to miss, and capture is left alone.
    ///
    /// The held switch is looked for on every heartbeat while input is away,
    /// not only the first, because the listener can report a press a moment
    /// after input has left.
    #[cfg(target_os = "windows")]
    pub fn desktop_input(&self, has_input: bool) {
        let paused = self.paused_for_desktop.load(Ordering::SeqCst);
        match (has_input, paused) {
            (false, false) => {
                let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
                if broker.switch_held() {
                    let session = broker.status();
                    if session.mode != Mode::Off {
                        self.stopped_for_desktop
                            .store(session.generation, Ordering::SeqCst);
                    }
                    self.paused_for_desktop.store(true, Ordering::SeqCst);
                    broker.suspend();
                }
            }
            (true, true) => {
                // Cleared only once the listener is gone, as it is for the
                // display returning, so nothing starts while it is replaced.
                self.broker
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .display_returned();
                self.paused_for_desktop.store(false, Ordering::SeqCst);
            }
            (true, false) | (false, true) => {}
        }
    }
    /// Why scanning must stay off, if it must: input is on another desktop
    /// with a switch held, or the computer is between its suspend and resume
    /// signals. Takes no lock, so it is safe under the broker's.
    pub fn paused(&self) -> Option<&'static str> {
        #[cfg(target_os = "windows")]
        if self.paused_for_desktop.load(Ordering::SeqCst) {
            return Some(DESKTOP_PAUSE_MESSAGE);
        }
        self.suspended
            .load(Ordering::SeqCst)
            .then(|| stop_message(StopReason::Suspended))
    }
    /// Checked under the broker lock, after scanning's own check, so a
    /// pause that lands between the two cannot start a worker.
    fn require_not_paused(&self) -> Result<(), String> {
        self.paused().map_or(Ok(()), |message| Err(message.into()))
    }
    /// Captures only Escape, for remote scanning. Returns `Starting` while
    /// the capture worker starts; call again on a later tick. A call that
    /// finds its own start under way keeps it rather than restarting it.
    pub fn enable_escape(&self) -> Result<Begun, String> {
        self.require_switch_control()?;
        let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        self.require_not_paused()?;
        broker.settle();
        // Restart only capture that is running. A start under way is kept,
        // and a failed one is reported below rather than retried at once.
        if !broker.starting() && !broker.start_failed() {
            broker.stop();
        }
        broker.configure(&[], 4000).map_err(|e| e.to_string())?;
        broker.enable().map_err(|e| e.to_string())
    }
    /// Captures the saved switches. Returns `Starting` while the capture
    /// worker starts; call again on a later tick.
    pub fn enable(&self, automatic: bool) -> Result<Begun, String> {
        self.require_switch_control()?;
        let view = self.view();
        if let Some(e) = view.error {
            return Err(e);
        }
        let settings = view.settings.into_local();
        settings.validate_actions(automatic)?;
        let mappings = settings
            .bindings
            .iter()
            .map(|b| crate::switch_input::Mapping {
                id: b.id.clone(),
                code: b.key.clone(),
            })
            .collect::<Vec<_>>();
        let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        self.require_not_paused()?;
        broker
            .configure(&mappings, view.escape_hold_ms)
            .map_err(|e| e.to_string())?;
        broker.enable().map_err(|e| e.to_string())
    }
    /// Why session `generation` stopped, in words for the user.
    pub fn why_stopped(&self, generation: u64, reason: StopReason) -> &'static str {
        #[cfg(target_os = "windows")]
        if reason == StopReason::Suspended
            && generation == self.stopped_for_desktop.load(Ordering::SeqCst)
        {
            return DESKTOP_PAUSE_MESSAGE;
        }
        #[cfg(not(target_os = "windows"))]
        let _ = generation;
        stop_message(reason)
    }
    pub fn begin_capture(&self, to: &dyn Publish) -> Result<View, String> {
        self.begin_learning()?;
        self.publish(to);
        Ok(self.view())
    }
    /// Starts learning without waiting for the capture worker. Learning
    /// shows as active at once; a worker that fails to start is reported
    /// by `poll` as the learning error.
    fn begin_learning(&self) -> Result<(), String> {
        self.require_switch_control()?;
        if let Some(e) = self.view().error {
            return Err(e);
        }
        let generation = {
            let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
            // A listener started during a pause is ended when the pause
            // lifts, and a start that is ended early sends learning no stop.
            self.require_not_paused()?;
            match broker.learn().map_err(|e| e.to_string())? {
                Begun::Active(generation) | Begun::Starting(generation) => generation,
            }
        };
        let mut d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        d.capture = CaptureState {
            active: true,
            ..CaptureState::default()
        };
        d.capture_generation = Some(generation);
        Ok(())
    }
    pub fn cancel_capture(&self, to: &dyn Publish) {
        if self.end_learning() {
            self.publish(to);
        }
    }
    fn end_learning(&self) -> bool {
        let mut d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        if !d.capture.active && !(cfg!(target_os = "windows") && d.capture.error.is_some()) {
            return false;
        }
        let generation = d.capture_generation.take();
        d.capture = CaptureState::default();
        drop(d);
        let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        // Also ends a learning worker that is still starting. A scanning
        // session is left alone: one that took over a start learning was
        // waiting for runs under the same generation.
        let (mode, session) = broker.session();
        if generation == Some(session) && mode != Mode::Active {
            broker.stop();
        }
        true
    }
    pub fn stop(&self) {
        self.broker.lock().unwrap_or_else(|p| p.into_inner()).stop();
    }
    /// Whether a capture worker is starting, or started and not yet claimed.
    pub fn starting(&self) -> bool {
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .starting()
    }
    /// Why the capture worker for switch session `generation` failed to
    /// start, if it did. Taken once. Learning takes its own in `poll`.
    pub fn take_start_failure(&self, generation: u64) -> Option<String> {
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take_start_failure(Mode::Active, generation)
    }
    /// Scanning stopped wanting capture while its worker was starting (a
    /// licence lock, a release of the switch keys): end that start. A
    /// learning start belongs to learning and is left alone.
    pub fn abandon_start(&self) {
        let learning = self
            .data
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .capture
            .active;
        let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        if !learning && broker.starting() {
            broker.stop();
        }
    }
    pub fn stop_for_recovery(&self) {
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .stop_for_recovery();
    }
    /// Ends capture for application exit. Keyboard entry ends with it, so a
    /// pause for typing never outlives the run; there is no window left to
    /// tell.
    pub fn shutdown(&self) {
        self.data
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .keyboard_entry = false;
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .shutdown();
    }
    pub fn poll(&self, to: &dyn Publish) -> (Vec<Event>, u64, u64) {
        let (events, now, generation, changed) = self.poll_events();
        if changed {
            self.publish(to);
        }
        (events, now, generation)
    }
    /// Drains capture events and applies them to learning. Never waits for
    /// a worker that is still starting.
    fn poll_events(&self) -> (Vec<Event>, u64, u64, bool) {
        let learning = {
            let d = self.data.lock().unwrap_or_else(|p| p.into_inner());
            d.capture_generation.filter(|_| d.capture.active)
        };
        let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        // Collect a finished start so its worker is health-checked from now.
        broker.settle();
        let failure =
            learning.and_then(|generation| broker.take_start_failure(Mode::Learning, generation));
        let (events, listening) = broker.drain(learning);
        let now = broker.monotonic_ms();
        let generation = broker.status().generation;
        drop(broker);
        let mut d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        let mut changed = false;
        if let Some(error) = failure {
            if d.capture.active && d.capture_generation == learning {
                d.capture = CaptureState {
                    active: false,
                    key: None,
                    error: Some(error),
                };
                changed = true;
            }
        }
        for event in &events {
            match event {
                Event::Learned { generation, code }
                    if d.capture.active && Some(*generation) == d.capture_generation =>
                {
                    d.capture = CaptureState {
                        active: false,
                        key: Some(code.clone()),
                        error: None,
                    };
                    changed = true;
                }
                Event::Stopped { generation, reason }
                    if d.capture.active && Some(*generation) == d.capture_generation =>
                {
                    d.capture = CaptureState {
                        active: false,
                        key: None,
                        error: Some(self.why_stopped(*generation, *reason).into()),
                    };
                    changed = true;
                }
                _ => {}
            }
        }
        // Learning that no event has ended, and that has no listener running
        // or starting, has lost it: a pause, a wake or another start ended
        // its start early, which fails nothing and sends no stop (#1994).
        if !listening && learning.is_some() && d.capture.active && d.capture_generation == learning
        {
            d.capture = CaptureState {
                active: false,
                key: None,
                error: Some(self.paused().unwrap_or(LEARNING_INTERRUPTED_MESSAGE).into()),
            };
            // Nothing of learning's is left to stop, and the next session
            // takes the number its start never used.
            d.capture_generation = None;
            changed = true;
        }
        drop(d);
        (events, now, generation, changed)
    }
    fn publish(&self, to: &dyn Publish) {
        to.publish(&self.view());
    }
}
/// Why learning ended when its listener's start was ended early and no pause
/// is left to explain it.
const LEARNING_INTERRUPTED_MESSAGE: &str = "Switchify PC stopped listening. Learn the key again.";
const UNFOCUSED_ENTRY_MESSAGE: &str = "Focus Switchify PC before typing with the keyboard.";
/// How long a switch is held, while keyboard entry is on, to end it. The
/// switch editor watches for the hold, since the switch keys reach it as
/// ordinary keys then.
const RESUME_HOLD_MS: u64 = 3000;
/// Why scanning is off while keyboard entry is on, and how to end it.
pub(crate) const KEYBOARD_ENTRY_MESSAGE: &str =
    "Switches are paused for typing. Choose Resume switches in Switchify PC to use them again.";
/// Why switches are off while a UAC prompt, the lock screen or Ctrl+Alt+Del
/// has the screen and a switch was held as it appeared.
#[cfg(target_os = "windows")]
const DESKTOP_PAUSE_MESSAGE: &str =
    "Switches paused because a Windows prompt or the lock screen took over the screen while a switch was held. They resume when it closes.";
fn stop_message(reason: StopReason) -> &'static str {
    match reason {
        StopReason::Disabled => "Switch capture stopped.",
        StopReason::Escape => "Escape pressed. Switch capture stopped.",
        StopReason::HoldEscape => "Emergency hold released switch control.",
        StopReason::HeartbeatTimeout => "Switch capture stopped because its heartbeat was missed.",
        StopReason::QueueOverflow => "Switch capture stopped because input could not be processed.",
        StopReason::Suspended => {
            "Switches paused while the computer sleeps. Scanning resumes after wake."
        }
        StopReason::CaptureLost => {
            #[cfg(target_os = "windows")]
            return "Keyboard capture interrupted. Release your switches, then press and release a switch to reconnect.";
            #[cfg(not(target_os = "windows"))]
            "Switch capture was lost. Check input permission; scanning retries."
        }
    }
}
pub fn install(app: &AppHandle) {
    app.manage(Controller::new(app));
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_millis(
                crate::switch_input::HEARTBEAT_INTERVAL_MS,
            ))
            .await;
            app.state::<Controller>()
                .broker
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .heartbeat();
            #[cfg(target_os = "windows")]
            {
                // Replacing the listener waits for its worker to end, so the
                // check runs off the async threads. It is awaited, so one
                // check never overlaps another.
                let app = app.clone();
                let checked = tauri::async_runtime::spawn_blocking(move || {
                    app.state::<Controller>()
                        .desktop_input(crate::layered_window::desktop_has_input());
                })
                .await;
                // A check that panicked is no reason to stop the heartbeat;
                // the next one runs in half a second.
                if checked.is_err() {
                    eprintln!("[switch_runtime] the desktop input check did not finish");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Publishes nowhere.
    struct Quiet;
    impl Publish for Quiet {
        fn publish(&self, _: &View) {}
    }
    /// Records the keyboard entry, and the revision, of each view published.
    #[derive(Default)]
    struct Recorder(Mutex<Vec<(bool, u64)>>);
    impl Publish for Recorder {
        fn publish(&self, view: &View) {
            self.0
                .lock()
                .unwrap()
                .push((view.keyboard_entry, view.revision));
        }
    }
    impl Recorder {
        fn entries(&self) -> Vec<bool> {
            self.0
                .lock()
                .unwrap()
                .iter()
                .map(|(entry, _)| *entry)
                .collect()
        }
    }
    fn with_broker(settings: Settings, broker: Capture) -> Controller {
        Controller {
            data: Mutex::new(Data {
                settings,
                capture: CaptureState::default(),
                capture_generation: None,
                keyboard_entry: false,
                error: None,
            }),
            broker: Mutex::new(broker),
            suspended: AtomicBool::new(false),
            #[cfg(target_os = "windows")]
            paused_for_desktop: AtomicBool::new(false),
            #[cfg(target_os = "windows")]
            stopped_for_desktop: AtomicU64::new(0),
            revisions: AtomicU64::new(0),
        }
    }
    /// A controller whose broker stays off, so it never installs a native
    /// adapter or touches this computer's keyboard.
    fn idle() -> Controller {
        with_broker(Settings::default(), Capture::new())
    }
    #[test]
    fn sleep_holds_scanning_off_until_the_resume_signal() {
        let controller = idle();
        assert!(controller.paused().is_none());
        controller.suspend();
        assert!(controller.paused().is_some());
        controller.suspend();
        assert!(controller.paused().is_some());
        controller.suspend();
        assert_eq!(
            controller.enable_escape().unwrap_err(),
            stop_message(StopReason::Suspended)
        );
        controller.resume();
        assert!(controller.paused().is_none());
    }
    /// The controller on Windows with faked capture workers, so these tests
    /// never start a real worker or touch this computer's keyboard.
    #[cfg(target_os = "windows")]
    mod pending_start {
        use super::*;
        use crate::switch_input::fake_workers::{gate, wait_until, Log, Script};
        use std::sync::{atomic::Ordering::SeqCst, Arc};
        use std::time::{Duration, Instant};

        fn controller() -> (Controller, Arc<Log>) {
            let log = Arc::new(Log::default());
            let settings = Settings {
                bindings: vec![crate::switches::Binding {
                    id: "one".into(),
                    name: "Blue".into(),
                    key: "Space".into(),
                    use_with_android: false,
                    press_action: crate::scanning::Action::Select,
                    hold_actions: vec![],
                }],
                ..Default::default()
            };
            let controller = with_broker(settings, Capture::with_test_launcher(log.clone()));
            (controller, log)
        }
        fn gated(log: &Log) -> std::sync::mpsc::Sender<()> {
            let (release, gate) = gate();
            log.scripts.lock().unwrap().push(Script {
                gate: Some(gate),
                ..Default::default()
            });
            release
        }
        fn until_active(mut ask: impl FnMut() -> Result<Begun, String>) -> u64 {
            let mut generation = None;
            wait_until("capture active", || match ask().unwrap() {
                Begun::Active(g) => {
                    generation = Some(g);
                    true
                }
                Begun::Starting(_) => false,
            });
            generation.unwrap()
        }

        #[test]
        fn enable_returns_at_once_and_is_asked_again_until_active() {
            let (controller, log) = controller();
            let release = gated(&log);
            let asked = Instant::now();
            for _ in 0..50 {
                assert_eq!(controller.enable(true).unwrap(), Begun::Starting(1));
            }
            assert!(asked.elapsed() < Duration::from_secs(2));
            assert!(!controller.active_generation(1));
            release.send(()).unwrap();
            assert_eq!(until_active(|| controller.enable(true)), 1);
            assert!(controller.active_generation(1));
            assert_eq!(controller.generation(), 1);
            assert_eq!(log.launched.load(SeqCst), 1);
            assert_eq!(log.requests.lock().unwrap()[0].2, 1);
        }

        #[test]
        fn repeated_escape_requests_keep_their_start() {
            let (controller, log) = controller();
            let release = gated(&log);
            for _ in 0..50 {
                assert_eq!(controller.enable_escape().unwrap(), Begun::Starting(1));
            }
            release.send(()).unwrap();
            assert_eq!(until_active(|| controller.enable_escape()), 1);
            assert_eq!(log.launched.load(SeqCst), 1);
            assert_eq!(log.killed.load(SeqCst), 0);
            // Escape-only capture: no switch keys.
            assert_eq!(log.requests.lock().unwrap()[0].2, 0);
            // A later escape request for a new remote session restarts it.
            assert_eq!(controller.enable_escape().unwrap(), Begun::Starting(2));
            assert_eq!(until_active(|| controller.enable_escape()), 2);
            assert_eq!(log.launched.load(SeqCst), 2);
        }

        /// A failed escape start reaches remote scanning as an error, once,
        /// rather than being restarted every tick with no backoff.
        #[test]
        fn a_failed_escape_start_is_reported_not_relaunched() {
            let (controller, log) = controller();
            let release = gated(&log);
            log.scripts.lock().unwrap()[0].fail =
                Some("Could not start the keyboard capture worker.");
            assert_eq!(controller.enable_escape().unwrap(), Begun::Starting(1));
            release.send(()).unwrap();
            let mut error = None;
            wait_until("failure reported", || {
                // As the tick does: poll, then ask again.
                controller.poll_events();
                match controller.enable_escape() {
                    Ok(Begun::Starting(_)) => false,
                    Ok(Begun::Active(_)) => panic!("a failed start became active"),
                    Err(e) => {
                        error = Some(e);
                        true
                    }
                }
            });
            assert_eq!(
                error.as_deref(),
                Some("Could not start the keyboard capture worker.")
            );
            assert_eq!(log.launched.load(SeqCst), 1);
        }

        /// The same failure reaches scanning, whether the tick's poll or its
        /// next request collects it first.
        #[test]
        fn a_failed_local_start_is_reported_to_the_next_request() {
            for poll_first in [false, true] {
                let (controller, log) = controller();
                log.scripts.lock().unwrap().push(Script {
                    fail: Some("Could not start the keyboard capture worker."),
                    ..Default::default()
                });
                controller.enable(true).unwrap();
                let mut error = None;
                wait_until("failure reported", || {
                    if poll_first {
                        controller.poll_events();
                    }
                    match controller.enable(true) {
                        Ok(Begun::Starting(_)) => false,
                        Ok(Begun::Active(_)) => panic!("a failed start became active"),
                        Err(e) => {
                            error = Some(e);
                            true
                        }
                    }
                });
                assert_eq!(
                    error.as_deref(),
                    Some("Could not start the keyboard capture worker.")
                );
                assert_eq!(log.launched.load(SeqCst), 1);
            }
        }

        /// A local failure is not handed to a remote session that asks for
        /// different keys.
        #[test]
        fn a_local_failure_is_not_reported_to_remote_scanning() {
            let (controller, log) = controller();
            log.scripts.lock().unwrap().push(Script {
                fail: Some("Could not start the keyboard capture worker."),
                ..Default::default()
            });
            controller.enable(true).unwrap();
            wait_until("failed", || {
                controller.poll_events();
                controller.broker.lock().unwrap().start_failed()
            });
            assert_eq!(controller.enable_escape().unwrap(), Begun::Starting(1));
            assert_eq!(until_active(|| controller.enable_escape()), 1);
            assert_eq!(log.launched.load(SeqCst), 2);
        }

        #[test]
        fn escape_replaces_a_local_start_and_local_replaces_escape() {
            let (controller, log) = controller();
            let _hold = gated(&log);
            let _hold_too = gated(&log);
            controller.enable(true).unwrap();
            wait_until("local launch", || log.launched.load(SeqCst) == 1);
            controller.enable_escape().unwrap();
            assert_eq!(log.killed.load(SeqCst), 1);
            wait_until("escape launch", || log.launched.load(SeqCst) == 2);
            controller.enable(true).unwrap();
            assert_eq!(log.killed.load(SeqCst), 2);
            assert_eq!(until_active(|| controller.enable(true)), 1);
            let requests = log.requests.lock().unwrap();
            assert_eq!(
                requests.iter().map(|r| r.2).collect::<Vec<_>>(),
                vec![1, 0, 1]
            );
        }

        #[test]
        fn suspend_ends_a_pending_start_and_holds_capture_off_until_resume() {
            let (controller, log) = controller();
            let _hold = gated(&log);
            controller.enable(true).unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            controller.suspend();
            assert_eq!(log.killed.load(SeqCst), 1);
            assert_eq!(
                controller.enable(true).unwrap_err(),
                stop_message(StopReason::Suspended)
            );
            assert_eq!(log.launched.load(SeqCst), 1);
            controller.resume();
            assert_eq!(until_active(|| controller.enable(true)), 1);
        }

        #[test]
        fn display_return_ends_a_pending_start() {
            let (controller, log) = controller();
            let _hold = gated(&log);
            controller.enable(true).unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            controller.display_returned();
            assert_eq!(log.killed.load(SeqCst), 1);
            assert!(!controller.starting());
        }

        /// The next listener to start reports `held` as down.
        fn next_listener_holds(log: &Log, held: &[&str]) {
            log.scripts.lock().unwrap().push(Script {
                held: held.iter().map(|key| (*key).to_owned()).collect(),
                ..Default::default()
            });
        }

        /// A controller whose listener is running and reports `held` as down.
        fn listening(held: &[&str]) -> (Controller, Arc<Log>) {
            let (controller, log) = controller();
            next_listener_holds(&log, held);
            assert_eq!(until_active(|| controller.enable(true)), 1);
            (controller, log)
        }

        /// #1990: the release happens behind a UAC prompt, where the
        /// listener cannot hear it.
        #[test]
        fn a_switch_held_as_input_leaves_pauses_capture_until_input_returns() {
            let (controller, log) = listening(&["Space"]);
            controller.desktop_input(true);
            assert!(controller.paused().is_none());

            controller.desktop_input(false);
            assert_eq!(controller.paused(), Some(DESKTOP_PAUSE_MESSAGE));
            assert!(!controller.active_generation(1));
            assert_eq!(controller.enable(true).unwrap_err(), DESKTOP_PAUSE_MESSAGE);
            // Still behind the prompt: nothing more happens.
            let cancelled = log.cancelled.load(SeqCst);
            controller.desktop_input(false);
            assert_eq!(log.cancelled.load(SeqCst), cancelled);
            assert_eq!(log.ended.load(SeqCst), 0);

            controller.desktop_input(true);
            assert!(controller.paused().is_none());
            // The listener that may have missed the release is gone, and the
            // switch it still reported as down does not block the next one.
            assert_eq!(log.ended.load(SeqCst), 1);
            assert_eq!(until_active(|| controller.enable(true)), 2);
            assert_eq!(log.launched.load(SeqCst), 2);
        }

        #[test]
        fn input_leaving_with_no_switch_held_leaves_capture_alone() {
            let (controller, log) = listening(&[]);
            controller.desktop_input(false);
            controller.desktop_input(false);
            controller.desktop_input(true);
            assert!(controller.paused().is_none());
            assert!(controller.active_generation(1));
            assert_eq!(log.cancelled.load(SeqCst), 0);
            assert_eq!(log.ended.load(SeqCst), 0);
            assert_eq!(log.launched.load(SeqCst), 1);
        }

        /// The listener can report a press a moment after the heartbeat has
        /// seen input leave. Here a listener that starts later stands in for
        /// that late report.
        #[test]
        fn a_press_reported_after_input_has_left_still_pauses_capture() {
            let (controller, log) = controller();
            controller.desktop_input(false);
            assert!(controller.paused().is_none());
            next_listener_holds(&log, &["Space"]);
            assert_eq!(until_active(|| controller.enable(true)), 1);
            controller.desktop_input(false);
            assert!(controller.paused().is_some());
            controller.desktop_input(true);
            assert!(controller.paused().is_none());
            assert_eq!(log.ended.load(SeqCst), 1);
            assert_eq!(until_active(|| controller.enable(true)), 2);
        }

        /// The lock screen, then sleep: the wake signal arrives while the
        /// lock screen still has input.
        #[test]
        fn waking_behind_the_lock_screen_keeps_capture_off_until_input_returns() {
            let (controller, log) = listening(&["Space"]);
            controller.desktop_input(false);
            controller.suspend();
            controller.resume();
            assert_eq!(log.ended.load(SeqCst), 1);
            assert_eq!(controller.enable(true).unwrap_err(), DESKTOP_PAUSE_MESSAGE);

            controller.desktop_input(true);
            assert!(controller.paused().is_none());
            // The wake already retired the listener: it is not replaced twice.
            assert_eq!(log.ended.load(SeqCst), 1);
            assert_eq!(until_active(|| controller.enable(true)), 2);
            assert_eq!(log.launched.load(SeqCst), 2);
        }

        /// Sleep first, and input comes back before the wake signal does.
        #[test]
        fn input_returning_during_sleep_keeps_capture_off_until_wake() {
            let (controller, log) = listening(&["Space"]);
            controller.suspend();
            controller.desktop_input(false);
            controller.desktop_input(true);
            assert_eq!(log.ended.load(SeqCst), 1);
            assert_eq!(
                controller.enable(true).unwrap_err(),
                stop_message(StopReason::Suspended)
            );

            controller.resume();
            assert!(controller.paused().is_none());
            assert_eq!(log.ended.load(SeqCst), 1);
            assert_eq!(until_active(|| controller.enable(true)), 2);
            assert_eq!(log.launched.load(SeqCst), 2);
        }

        #[test]
        fn the_screen_coming_back_on_behind_a_prompt_keeps_capture_off() {
            let (controller, log) = listening(&["Space"]);
            controller.desktop_input(false);
            controller.display_returned();
            assert!(controller.paused().is_some());
            assert_eq!(log.ended.load(SeqCst), 1);

            controller.desktop_input(true);
            assert!(controller.paused().is_none());
            assert_eq!(log.ended.load(SeqCst), 1);
            assert_eq!(until_active(|| controller.enable(true)), 2);
        }

        /// A controller that is learning a switch, with a listener that
        /// reports a key as down.
        fn learning() -> Controller {
            let (controller, log) = controller();
            next_listener_holds(&log, &["Space"]);
            controller.begin_learning().unwrap();
            // The session turns to learning a moment before its listener is
            // handed over, so wait for the listener's held key as well.
            wait_until("learning", || {
                controller.poll_events();
                let broker = controller.broker.lock().unwrap();
                broker.status().mode == Mode::Learning && broker.switch_held()
            });
            controller
        }

        fn learning_error(controller: &Controller) -> Option<String> {
            controller.poll_events();
            let view = controller.view();
            assert!(!view.capture.active);
            view.capture.error
        }

        /// Learning a switch ends with the reason it ended, not the sleep
        /// message that shares its stop reason.
        #[test]
        fn learning_ended_by_a_pause_says_which_pause_it_was() {
            let controller = learning();
            controller.desktop_input(false);
            assert_eq!(
                learning_error(&controller).as_deref(),
                Some(DESKTOP_PAUSE_MESSAGE)
            );

            let controller = learning();
            controller.suspend();
            assert_eq!(
                learning_error(&controller).as_deref(),
                Some(stop_message(StopReason::Suspended))
            );
        }

        /// The reason belongs to the stop, not to whichever pause holds when
        /// the stop is read.
        #[test]
        fn the_reason_learning_ended_does_not_depend_on_when_it_is_read() {
            // The prompt has closed again before the stop is read.
            let controller = learning();
            controller.desktop_input(false);
            controller.desktop_input(true);
            assert_eq!(
                learning_error(&controller).as_deref(),
                Some(DESKTOP_PAUSE_MESSAGE)
            );

            // Sleep ended it; the lock screen then pauses before it is read.
            let controller = learning();
            controller.suspend();
            controller.desktop_input(false);
            assert_eq!(controller.paused(), Some(DESKTOP_PAUSE_MESSAGE));
            assert_eq!(
                learning_error(&controller).as_deref(),
                Some(stop_message(StopReason::Suspended))
            );
        }

        /// Scanning names a stop by passing the event it drained to
        /// `why_stopped`, as done here.
        #[test]
        fn the_stop_a_desktop_pause_sends_is_named_for_that_pause() {
            let (controller, _log) = listening(&["Space"]);
            controller.desktop_input(false);
            let stops = controller
                .poll_events()
                .0
                .into_iter()
                .filter_map(|event| match event {
                    Event::Stopped { generation, reason } => Some((generation, reason)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(stops, [(1, StopReason::Suspended)]);
            assert_eq!(
                controller.why_stopped(1, StopReason::Suspended),
                DESKTOP_PAUSE_MESSAGE
            );
            // Another reason, or another session, keeps its own words.
            assert_eq!(
                controller.why_stopped(1, StopReason::CaptureLost),
                stop_message(StopReason::CaptureLost)
            );
            assert_eq!(
                controller.why_stopped(2, StopReason::Suspended),
                stop_message(StopReason::Suspended)
            );
        }

        /// A listener started during a pause would be ended when the pause
        /// lifts, with no stop to end learning.
        #[test]
        fn learning_cannot_start_during_a_pause() {
            let (controller, log) = listening(&["Space"]);
            controller.suspend();
            assert_eq!(
                controller.begin_learning().unwrap_err(),
                stop_message(StopReason::Suspended)
            );
            assert_eq!(log.launched.load(SeqCst), 1);

            // The lock screen, then sleep, then the wake signal while the
            // lock screen still has input.
            let (controller, log) = listening(&["Space"]);
            controller.desktop_input(false);
            controller.suspend();
            controller.resume();
            assert_eq!(
                controller.begin_learning().unwrap_err(),
                DESKTOP_PAUSE_MESSAGE
            );
            assert!(!controller.view().capture.active);
            assert_eq!(log.launched.load(SeqCst), 1);
            controller.desktop_input(true);
            controller.begin_learning().unwrap();
            assert!(controller.view().capture.active);
        }

        #[test]
        fn each_time_input_leaves_with_a_switch_held_is_handled() {
            let (controller, log) = listening(&["Space"]);
            for round in 1..=3 {
                next_listener_holds(&log, &["Space"]);
                controller.desktop_input(false);
                assert!(controller.paused().is_some());
                controller.desktop_input(true);
                assert!(controller.paused().is_none());
                assert_eq!(log.ended.load(SeqCst), round);
                assert_eq!(until_active(|| controller.enable(true)), round as u64 + 1);
            }
        }

        #[test]
        fn typing_with_the_keyboard_ends_a_pending_start() {
            let (controller, log) = controller();
            let _hold = gated(&log);
            controller.enable(true).unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            controller.set_keyboard_entry(&Quiet, true).unwrap();
            assert_eq!(log.killed.load(SeqCst), 1);
            assert!(!controller.starting());
        }

        #[test]
        fn stop_recovery_stop_and_shutdown_end_a_pending_start() {
            for how in 0..3 {
                let (controller, log) = controller();
                let release = gated(&log);
                controller.enable(true).unwrap();
                wait_until("launch", || log.launched.load(SeqCst) == 1);
                let stopped = Instant::now();
                match how {
                    0 => controller.stop(),
                    1 => controller.stop_for_recovery(),
                    _ => controller.shutdown(),
                }
                assert!(stopped.elapsed() < Duration::from_secs(2));
                assert_eq!(log.killed.load(SeqCst), 1);
                let _ = release.send(());
                std::thread::sleep(Duration::from_millis(20));
                assert!(!controller.active_generation(1));
                assert!(!controller.starting());
            }
        }

        #[test]
        fn abandoning_ends_a_scanning_start_but_not_a_learning_one() {
            let (controller, log) = controller();
            let _hold = gated(&log);
            let _hold_too = gated(&log);
            controller.enable(true).unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            controller.abandon_start();
            assert_eq!(log.killed.load(SeqCst), 1);
            assert!(!controller.starting());
            controller.begin_learning().unwrap();
            wait_until("learning launch", || log.launched.load(SeqCst) == 2);
            controller.abandon_start();
            assert_eq!(log.killed.load(SeqCst), 1);
            assert!(controller.starting());
        }

        #[test]
        fn learning_shows_at_once_and_a_failed_worker_is_its_error() {
            let (controller, log) = controller();
            log.scripts.lock().unwrap().push(Script {
                fail: Some("Could not start the keyboard capture worker."),
                ..Default::default()
            });
            let asked = Instant::now();
            controller.begin_learning().unwrap();
            assert!(asked.elapsed() < Duration::from_secs(2));
            let view = controller.view();
            assert!(view.capture.active);
            assert_eq!(controller.data.lock().unwrap().capture_generation, Some(1));
            wait_until("learning error", || {
                controller.poll_events();
                controller.view().capture.error.is_some()
            });
            let view = controller.view();
            assert!(!view.capture.active);
            assert_eq!(
                view.capture.error.as_deref(),
                Some("Could not start the keyboard capture worker.")
            );
        }

        /// Polls until the learning session is running. Its listener may not
        /// have been handed over yet.
        fn until_learning(controller: &Controller) {
            wait_until("learning", || {
                controller.poll_events();
                controller.broker.lock().unwrap().status().mode == Mode::Learning
            });
        }

        /// A controller that is learning a switch whose listener is still
        /// starting. Dropping the sender lets the start go on.
        fn learning_start_pending() -> (Controller, Arc<Log>, std::sync::mpsc::Sender<()>) {
            let (controller, log) = controller();
            let hold = gated(&log);
            controller.begin_learning().unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            (controller, log, hold)
        }

        /// #1994: a start that is ended early sends no stop, so learning
        /// has to notice that its listener is gone.
        #[test]
        fn learning_ends_when_sleep_ends_its_start() {
            let (controller, log, _hold) = learning_start_pending();
            controller.suspend();
            assert_eq!(log.killed.load(SeqCst), 1);
            // The change is published, so the editor leaves its dialog.
            assert!(controller.poll_events().3);
            assert_eq!(
                learning_error(&controller).as_deref(),
                Some(stop_message(StopReason::Suspended))
            );
            // Told once.
            assert!(!controller.poll_events().3);
            controller.resume();
            controller.begin_learning().unwrap();
            assert!(controller.view().capture.active);
        }

        #[test]
        fn learning_ends_when_a_wake_or_the_screen_returning_ends_its_start() {
            for display in [false, true] {
                let (controller, log, _hold) = learning_start_pending();
                if display {
                    controller.display_returned();
                } else {
                    controller.suspend();
                    controller.resume();
                }
                assert_eq!(log.killed.load(SeqCst), 1, "{display}");
                assert_eq!(
                    learning_error(&controller).as_deref(),
                    Some(LEARNING_INTERRUPTED_MESSAGE),
                    "{display}"
                );
            }
        }

        /// Remote scanning's Escape capture takes over a start that learning
        /// was waiting for. The new start runs under the same generation,
        /// because the one it replaced never used it.
        #[test]
        fn learning_ends_when_another_start_replaces_its_own() {
            let (controller, log, _hold) = learning_start_pending();
            let _hold_escape = gated(&log);
            assert_eq!(controller.enable_escape().unwrap(), Begun::Starting(1));
            assert_eq!(
                learning_error(&controller).as_deref(),
                Some(LEARNING_INTERRUPTED_MESSAGE)
            );
            // The start that replaced it is not touched, here or when the
            // editor tidies up after the error.
            let killed = log.killed.load(SeqCst);
            controller.focus_lost(&Quiet);
            assert_eq!(controller.view().capture.error, None);
            assert_eq!(log.killed.load(SeqCst), killed);
            assert!(controller.starting());
        }

        /// Scanning starts under the number the lost learning start never
        /// used. The editor tidying up after learning's error leaves it on.
        #[test]
        fn ending_learning_after_its_listener_was_lost_leaves_scanning_on() {
            let (controller, _log, _hold) = learning_start_pending();
            controller.display_returned();
            assert!(learning_error(&controller).is_some());
            assert_eq!(until_active(|| controller.enable(true)), 1);
            controller.focus_lost(&Quiet);
            assert!(controller.active_generation(1));
            assert!(controller.poll_events().0.is_empty());
        }

        /// A learning start that failed also left its number unused, and
        /// keeps it until the editor tidies up. Scanning under that number
        /// is not learning's to stop.
        #[test]
        fn ending_learning_after_a_failed_start_leaves_scanning_on() {
            let (controller, log) = controller();
            log.scripts.lock().unwrap().push(Script {
                fail: Some("Could not start the keyboard capture worker."),
                ..Default::default()
            });
            controller.begin_learning().unwrap();
            wait_until("learning error", || {
                controller.poll_events();
                controller.view().capture.error.is_some()
            });
            assert_eq!(until_active(|| controller.enable(true)), 1);
            controller.focus_lost(&Quiet);
            assert_eq!(controller.view().capture.error, None);
            assert!(controller.active_generation(1));
            assert!(controller.poll_events().0.is_empty());
        }

        /// The same, once that scanning session has ended and its stop is
        /// still to be read: the tidy-up neither replaces the stop nor
        /// cancels scanning's worker again.
        #[test]
        fn ending_learning_after_its_listener_was_lost_leaves_scannings_stop_alone() {
            let (controller, log, _hold) = learning_start_pending();
            controller.display_returned();
            assert!(learning_error(&controller).is_some());
            assert_eq!(until_active(|| controller.enable(true)), 1);
            controller.suspend();
            let cancelled = log.cancelled.load(SeqCst);
            controller.focus_lost(&Quiet);
            assert_eq!(log.cancelled.load(SeqCst), cancelled);
            let stops = controller
                .poll_events()
                .0
                .into_iter()
                .filter_map(|event| match event {
                    Event::Stopped { generation, reason } => Some((generation, reason)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(stops, [(1, StopReason::Suspended)]);
        }

        /// The replacing start fails before learning is next polled. That
        /// failure is the replacement's to report, not learning's.
        #[test]
        fn a_start_that_replaced_learning_keeps_its_own_failure() {
            let (controller, log, _hold) = learning_start_pending();
            log.scripts.lock().unwrap().push(Script {
                fail: Some("Could not start the keyboard capture worker."),
                ..Default::default()
            });
            assert_eq!(controller.enable_escape().unwrap(), Begun::Starting(1));
            wait_until("failed", || {
                let mut broker = controller.broker.lock().unwrap();
                broker.settle();
                broker.start_failed()
            });
            assert_eq!(
                learning_error(&controller).as_deref(),
                Some(LEARNING_INTERRUPTED_MESSAGE)
            );
            assert_eq!(
                controller.enable_escape().unwrap_err(),
                "Could not start the keyboard capture worker."
            );
        }

        /// The worker has made the session active but its start has not
        /// handed it over yet. Learning is listening on both sides of that.
        #[test]
        fn learning_is_left_alone_while_its_listener_is_handed_over() {
            let (controller, log) = controller();
            let (release, after_ready) = gate();
            log.scripts.lock().unwrap().push(Script {
                after_ready: Some(after_ready),
                held: vec!["Space".into()],
                ..Default::default()
            });
            controller.begin_learning().unwrap();
            wait_until("session active", || {
                controller.broker.lock().unwrap().status().mode == Mode::Learning
            });
            for _ in 0..20 {
                assert!(!controller.poll_events().3);
            }
            assert!(controller.starting());
            assert!(controller.view().capture.active);
            drop(release);
            // The held key shows only once the listener is handed over.
            wait_until("handed over", || {
                assert!(!controller.poll_events().3);
                controller.broker.lock().unwrap().switch_held()
            });
            assert!(!controller.poll_events().3);
            let view = controller.view();
            assert!(view.capture.active);
            assert_eq!(view.capture.error, None);
        }

        #[test]
        fn learning_that_is_still_starting_is_left_alone() {
            let (controller, _log, hold) = learning_start_pending();
            for _ in 0..20 {
                assert!(!controller.poll_events().3);
            }
            let view = controller.view();
            assert!(view.capture.active);
            assert_eq!(view.capture.error, None);
            drop(hold);
            until_learning(&controller);
            assert!(controller.view().capture.active);
        }

        /// A controller that is learning a switch, with its listener running.
        fn learning_started() -> Controller {
            let (controller, _log) = controller();
            controller.begin_learning().unwrap();
            until_learning(&controller);
            controller
        }

        fn press_and_release(controller: &Controller, code: &str) {
            let broker = controller.broker.lock().unwrap();
            broker.key_for_test(code, true);
            broker.key_for_test(code, false);
        }

        /// The session is over as soon as the key is learned, before the
        /// poll that reads it. That is a finished session, not a lost one.
        #[test]
        fn a_key_learned_before_the_next_poll_is_kept() {
            let controller = learning_started();
            press_and_release(&controller, "Space");
            assert_eq!(controller.broker.lock().unwrap().status().mode, Mode::Off);
            assert!(controller.poll_events().3);
            let view = controller.view();
            assert!(!view.capture.active);
            assert_eq!(view.capture.key.as_deref(), Some("Space"));
            assert_eq!(view.capture.error, None);
        }

        /// A new session discards what the last one queued. Learning whose
        /// result went that way ends with an error instead of waiting.
        #[test]
        fn learning_ends_when_a_new_session_discards_its_result() {
            let controller = learning_started();
            press_and_release(&controller, "Space");
            until_active(|| controller.enable_escape());
            assert!(learning_error(&controller).is_some());
        }

        /// Polling at every moment of a start, from the request to the
        /// running session, never mistakes it for a lost listener.
        #[test]
        fn polling_through_a_start_never_ends_learning() {
            for round in 0..200 {
                let (controller, _log) = controller();
                controller.begin_learning().unwrap();
                wait_until("learning", || {
                    let changed = controller.poll_events().3;
                    let view = controller.view();
                    assert!(!changed && view.capture.active, "round {round}");
                    assert_eq!(view.capture.error, None, "round {round}");
                    controller.broker.lock().unwrap().status().mode == Mode::Learning
                });
                // And once more with the session running.
                assert!(!controller.poll_events().3, "round {round}");
                assert!(controller.view().capture.active, "round {round}");
            }
        }

        #[test]
        fn cancelling_learning_ends_its_pending_worker() {
            let (controller, log) = controller();
            let _hold = gated(&log);
            controller.begin_learning().unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            assert!(controller.end_learning());
            assert_eq!(log.killed.load(SeqCst), 1);
            assert!(!controller.view().capture.active);
            assert!(!controller.starting());
        }

        /// Scanning stops before learning starts. That stop is still queued
        /// while the learning worker starts and must not end learning.
        #[test]
        fn the_stop_that_made_way_for_learning_does_not_end_it() {
            let (controller, log) = controller();
            let release = gated(&log);
            controller.stop();
            controller.begin_learning().unwrap();
            let (events, _, _, _) = controller.poll_events();
            assert!(events
                .iter()
                .any(|e| matches!(e, Event::Stopped { generation: 0, .. })));
            assert!(controller.view().capture.active);
            release.send(()).unwrap();
            until_learning(&controller);
            assert!(controller.view().capture.active);
            assert!(controller.view().capture.error.is_none());
        }

        #[test]
        fn switches_cannot_change_while_a_learning_worker_starts() {
            let (controller, log) = controller();
            assert!(!controller.capture_busy());
            let release = gated(&log);
            controller.begin_learning().unwrap();
            assert!(controller.capture_busy());
            release.send(()).unwrap();
            until_learning(&controller);
            assert!(controller.capture_busy());
            controller.end_learning();
            assert!(!controller.capture_busy());
        }

        /// Focus moves to another app while a switch is learning: learning
        /// and its starting worker both end, in one change.
        #[test]
        fn losing_focus_ends_learning_and_its_pending_worker() {
            let (controller, log) = controller();
            let _hold = gated(&log);
            controller.begin_learning().unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            controller.focus_lost(&Quiet);
            assert_eq!(log.killed.load(SeqCst), 1);
            assert!(!controller.view().capture.active);
            assert!(!controller.starting());
            controller.focus_lost(&Quiet);
            assert!(!controller.view().capture.active);
        }

        /// Pausing for typing ends a scanning start at once and holds
        /// capture off. Once typing ends, by focus loss or by the editor,
        /// scanning starts its switches again.
        #[test]
        fn switches_start_again_after_each_way_typing_ends() {
            for by_focus_loss in [false, true] {
                let (controller, log) = controller();
                let _hold = gated(&log);
                controller.enable(true).unwrap();
                wait_until("launch", || log.launched.load(SeqCst) == 1);
                controller.set_keyboard_entry(&Quiet, true).unwrap();
                assert_eq!(log.killed.load(SeqCst), 1);
                for _ in 0..5 {
                    assert_eq!(controller.enable(true).unwrap_err(), KEYBOARD_ENTRY_MESSAGE);
                }
                assert_eq!(log.launched.load(SeqCst), 1);
                if by_focus_loss {
                    controller.focus_lost(&Quiet);
                } else {
                    controller.set_keyboard_entry(&Quiet, false).unwrap();
                }
                assert!(!controller.keyboard_entry());
                let generation = until_active(|| controller.enable(true));
                assert!(controller.active_generation(generation));
                assert_eq!(log.launched.load(SeqCst), 2);
            }
        }

        #[test]
        fn exit_ends_typing_and_capture_together() {
            let (controller, log) = controller();
            let _hold = gated(&log);
            controller.enable(true).unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            controller.set_keyboard_entry(&Quiet, true).unwrap();
            controller.shutdown();
            assert!(!controller.keyboard_entry());
            assert!(!controller.starting());
            assert!(!controller.active_generation(1));
            assert_eq!(log.launched.load(SeqCst), 1);
        }
    }
    #[test]
    fn keyboard_entry_excludes_capture_without_changing_bindings() {
        let controller = idle();
        controller.set_keyboard_entry(&Quiet, true).unwrap();
        assert!(controller.view().keyboard_entry);
        assert_eq!(controller.enable(true).unwrap_err(), KEYBOARD_ENTRY_MESSAGE);
        assert_eq!(
            controller.enable_escape().unwrap_err(),
            KEYBOARD_ENTRY_MESSAGE
        );
        assert_eq!(
            controller.begin_learning().unwrap_err(),
            KEYBOARD_ENTRY_MESSAGE
        );
        assert!(!controller.view().capture.active);
        assert!(controller.settings().bindings.is_empty());
        controller.set_keyboard_entry(&Quiet, false).unwrap();
        assert!(controller.require_switch_control().is_ok());
        controller.data.lock().unwrap().capture.active = true;
        assert!(controller.set_keyboard_entry(&Quiet, true).is_err());
        assert!(!controller.keyboard_entry());
    }
    #[test]
    fn keyboard_entry_starts_only_with_focus_before_and_after() {
        use std::cell::RefCell;
        let controller = idle();
        // Focus answers in turn: before the change, then after it.
        let begin = |answers: &[bool]| {
            let answers = RefCell::new(answers.iter().copied());
            controller
                .begin_keyboard_entry(&Quiet, || Ok(answers.borrow_mut().next().unwrap_or(false)))
        };
        assert_eq!(begin(&[false]).unwrap_err(), UNFOCUSED_ENTRY_MESSAGE);
        assert!(!controller.keyboard_entry());
        // Focus lost between the check and the change: it does not stay on.
        assert_eq!(begin(&[true, false]).unwrap_err(), UNFOCUSED_ENTRY_MESSAGE);
        assert!(!controller.keyboard_entry());
        assert!(begin(&[true, true]).is_ok());
        assert!(controller.keyboard_entry());
    }
    /// The focus loss itself runs between the check and the change: the
    /// second check still sees it, and keyboard entry ends either way.
    #[test]
    fn a_focus_loss_during_the_start_leaves_keyboard_entry_off() {
        use std::cell::Cell;
        let controller = idle();
        let calls = Cell::new(0);
        let result = controller.begin_keyboard_entry(&Quiet, || {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                // The window loses focus while the request is under way.
                controller.focus_lost(&Quiet);
                Ok(true)
            } else {
                Ok(false)
            }
        });
        assert!(result.is_err());
        assert!(!controller.view().keyboard_entry);
    }
    #[test]
    fn a_failed_focus_query_is_reported_and_leaves_keyboard_entry_off() {
        use std::cell::Cell;
        let controller = idle();
        let failure = || Err::<bool, String>("The main window is unavailable.".into());
        assert_eq!(
            controller
                .begin_keyboard_entry(&Quiet, failure)
                .unwrap_err(),
            "The main window is unavailable."
        );
        assert!(!controller.keyboard_entry());
        // Failing after it is on: it does not stay on.
        let calls = Cell::new(0);
        let result = controller.begin_keyboard_entry(&Quiet, || {
            calls.set(calls.get() + 1);
            if calls.get() == 1 {
                Ok(true)
            } else {
                failure()
            }
        });
        assert_eq!(result.unwrap_err(), "The main window is unavailable.");
        assert!(!controller.keyboard_entry());
    }
    /// Every change to keyboard entry reaches the window, including one
    /// undone straight away because focus was lost during the start, and
    /// nothing is published when nothing changed.
    #[test]
    fn every_keyboard_entry_change_is_published() {
        use std::cell::Cell;
        let controller = idle();
        let out = Recorder::default();
        let calls = Cell::new(0);
        let lost_during_start = controller.begin_keyboard_entry(&out, || {
            calls.set(calls.get() + 1);
            Ok(calls.get() == 1)
        });
        assert!(lost_during_start.is_err());
        assert_eq!(out.entries(), vec![true, false]);
        // Focus loss with nothing on publishes nothing more.
        controller.focus_lost(&out);
        assert_eq!(out.entries().len(), 2);
        controller.begin_keyboard_entry(&out, || Ok(true)).unwrap();
        controller.set_keyboard_entry(&out, true).unwrap();
        controller.focus_lost(&out);
        controller.set_keyboard_entry(&out, false).unwrap();
        controller.set_keyboard_entry(&out, true).unwrap();
        assert_eq!(out.entries(), vec![true, false, true, false, true]);
        // Exit ends it with no window left to tell.
        controller.shutdown();
        assert!(!controller.keyboard_entry());
    }
    /// Each view is newer than every one made before it, so the window can
    /// drop one that arrives late.
    #[test]
    fn every_view_has_a_newer_revision() {
        let controller = idle();
        let out = Recorder::default();
        let first = controller.view().revision;
        controller.set_keyboard_entry(&out, true).unwrap();
        controller.focus_lost(&out);
        let last = controller.view().revision;
        let published: Vec<u64> = out
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|(_, revision)| *revision)
            .collect();
        assert_eq!(published.len(), 2);
        assert!(first < published[0] && published[0] < published[1] && published[1] < last);
    }
    /// A second request finding keyboard entry already on leaves it on when
    /// its own focus check fails: it was not this request's to end.
    #[test]
    fn a_failed_start_ends_only_an_entry_it_turned_on() {
        use std::cell::Cell;
        let controller = idle();
        controller.set_keyboard_entry(&Quiet, true).unwrap();
        let calls = Cell::new(0);
        let result = controller.begin_keyboard_entry(&Quiet, || {
            calls.set(calls.get() + 1);
            Ok(calls.get() == 1)
        });
        assert!(result.is_err());
        assert!(controller.keyboard_entry());
    }
    #[test]
    fn the_view_gives_the_hold_that_ends_keyboard_entry() {
        assert_eq!(idle().view().resume_hold_ms, RESUME_HOLD_MS);
    }
    #[test]
    fn keyboard_entry_changes_are_idempotent() {
        let controller = idle();
        // Only the first of each reports a change.
        for attempt in 0..3 {
            assert_eq!(
                controller.set_keyboard_entry(&Quiet, true),
                Ok(attempt == 0)
            );
            assert!(controller.keyboard_entry());
        }
        for attempt in 0..3 {
            assert_eq!(
                controller.set_keyboard_entry(&Quiet, false),
                Ok(attempt == 0)
            );
            assert!(!controller.keyboard_entry());
        }
    }
    /// Losing focus hands the switch keys back. It reports a change only
    /// when there was something to end, so an idle blur publishes nothing.
    #[test]
    fn losing_focus_ends_keyboard_entry_once() {
        let controller = idle();
        let out = Recorder::default();
        controller.focus_lost(&out);
        assert!(out.entries().is_empty());
        controller.set_keyboard_entry(&out, true).unwrap();
        controller.focus_lost(&out);
        assert!(!controller.view().keyboard_entry);
        assert!(controller.require_switch_control().is_ok());
        controller.focus_lost(&out);
        assert_eq!(out.entries(), vec![true, false]);
        // Focus returns: the editor may pause typing again.
        controller.set_keyboard_entry(&Quiet, true).unwrap();
        assert!(controller.keyboard_entry());
    }
    #[test]
    fn exit_ends_keyboard_entry() {
        let controller = idle();
        controller.set_keyboard_entry(&Quiet, true).unwrap();
        controller.shutdown();
        assert!(!controller.keyboard_entry());
        assert!(controller.require_switch_control().is_ok());
    }
    struct Files(std::path::PathBuf);
    impl Files {
        fn new() -> Self {
            let p =
                std::env::temp_dir().join(format!("switchify-migration-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir(&p).unwrap();
            Self(p)
        }
        fn path(&self) -> std::path::PathBuf {
            self.0.join("switch-settings.json")
        }
    }
    impl Drop for Files {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn fresh_install_stays_empty_after_point_settings_are_saved() {
        let f = Files::new();
        check_empty_after_restart(&f);
    }
    #[test]
    fn corrupt_mobile_file_does_not_import_point_keys_on_restart() {
        let f = Files::new();
        std::fs::write(f.0.join(crate::switches::LEGACY_REMOTE_FILE), b"not json").unwrap();
        check_empty_after_restart(&f);
        assert!(!f.0.join("remote-switches.migrated").exists());
    }
    fn check_empty_after_restart(f: &Files) {
        assert!(load_settings(&f.path()).unwrap().bindings.is_empty());
        assert_eq!(
            read_optional::<Settings>(&f.path()).unwrap(),
            Some(Settings::default())
        );
        std::fs::write(
            f.0.join("point-scan.json"),
            serde_json::to_vec(&crate::point_scan::Config::default()).unwrap(),
        )
        .unwrap();
        assert!(load_settings(&f.path()).unwrap().bindings.is_empty());
    }
    #[test]
    fn legacy_migration_happens_once_and_preserves_new_assignments() {
        let f = Files::new();
        let config = crate::point_scan::Config {
            select_key: "F4".into(),
            ..Default::default()
        };
        std::fs::write(
            f.0.join("point-scan.json"),
            serde_json::to_vec(&config).unwrap(),
        )
        .unwrap();
        let mut settings = load_settings(&f.path()).unwrap();
        assert_eq!(settings.bindings[0].key, "F4");
        settings.bindings.clear();
        persist_path(&f.path(), &settings).unwrap();
        assert!(load_settings(&f.path()).unwrap().bindings.is_empty());
    }
    #[test]
    fn invalid_mobile_settings_leave_local_keys_usable_and_retry_after_repair() {
        let f = Files::new();
        let local = Settings::migrate(&crate::point_scan::Config::default());
        persist_path(&f.path(), &local).unwrap();
        let path = f.0.join(crate::switches::LEGACY_REMOTE_FILE);
        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(load_settings(&f.path()).unwrap(), local);
        let mut edited = local;
        edited.bindings[0].name = "Edited".into();
        persist_path(&f.path(), &edited).unwrap();
        let mut repaired = crate::remote_scan::Config::default();
        repaired.slots[0].name = Some("Restored".into());
        std::fs::write(path, serde_json::to_vec(&repaired).unwrap()).unwrap();
        let saved = load_settings(&f.path()).unwrap();
        assert!(saved.bindings.iter().any(|b| b.migrated_slot()));
        assert_eq!(saved.into_local(), edited);
    }
    #[test]
    fn untouched_mobile_presets_do_not_create_switches() {
        let f = Files::new();
        std::fs::write(
            f.0.join(crate::switches::LEGACY_REMOTE_FILE),
            serde_json::to_vec(&crate::remote_scan::Config::default()).unwrap(),
        )
        .unwrap();
        check_empty_after_restart(&f);
    }
    #[test]
    fn saved_slots_join_existing_keys_once_and_keep_their_slot_numbers() {
        let f = Files::new();
        let local = Settings::migrate(&crate::point_scan::Config::default());
        std::fs::write(f.path(), serde_json::to_vec(&local).unwrap()).unwrap();
        let mut remote = crate::remote_scan::Config::default();
        let slot = &mut remote.slots[7];
        slot.name = Some("Head switch".into());
        slot.press_action = Some(crate::scanning::Action::Select);
        slot.hold_actions = vec![crate::scanning::Action::Back];
        std::fs::write(
            f.0.join(crate::switches::LEGACY_REMOTE_FILE),
            serde_json::to_vec(&remote).unwrap(),
        )
        .unwrap();

        let migrated = load_settings(&f.path()).unwrap();
        assert_eq!(migrated, load_settings(&f.path()).unwrap());
        let last = migrated.bindings.last().unwrap();
        assert_eq!(last.id, "legacy-remote-8");
        assert_eq!(last.name, "Head switch");
        assert!(last.key.is_empty() && !last.use_with_android);
        assert_eq!(last.hold_actions, remote.slots[7].hold_actions);
        assert_eq!(migrated.into_local(), local);
        persist_path(&f.path(), &local).unwrap();
        assert_eq!(load_settings(&f.path()).unwrap(), local);
    }

    #[test]
    fn corrupt_and_future_files_are_never_overwritten() {
        let f = Files::new();
        for bytes in [
            b"not json".to_vec(),
            serde_json::to_vec(&Settings {
                schema_version: 2,
                ..Default::default()
            })
            .unwrap(),
        ] {
            std::fs::write(f.path(), &bytes).unwrap();
            assert!(load_settings(&f.path()).is_err());
            assert_eq!(std::fs::read(f.path()).unwrap(), bytes);
        }
    }
}
