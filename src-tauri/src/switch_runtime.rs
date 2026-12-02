//! App-owned switch settings and local keyboard capture.
pub use crate::switch_input::Begun;
use crate::switch_input::{Capture, Event, Mode, StopReason};
use crate::switches::Settings;
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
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
    pub error: Option<String>,
    pub escape_hold_ms: u64,
    pub unavailable_keys: Vec<String>,
}
struct Data {
    settings: Settings,
    capture: CaptureState,
    capture_generation: u64,
    keyboard_entry: bool,
    error: Option<String>,
}
pub struct Controller {
    data: Mutex<Data>,
    broker: Mutex<Capture>,
    /// Set between the computer's suspend and resume signals. Scanning stays
    /// off while it is set, so the switch keys stay released through sleep.
    suspended: AtomicBool,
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
fn load_settings(path: &std::path::Path) -> Result<Settings, String> {
    match std::fs::read(path) {
        Ok(bytes) => {
            let s: Settings = serde_json::from_slice(&bytes)
                .map_err(|e| format!("Switch settings could not be read: {e}"))?;
            s.validate()?;
            Ok(s)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let legacy = path.with_file_name("point-scan.json");
            match std::fs::read(legacy) {
                Ok(bytes) => {
                    let config: crate::point_scan::Config =
                        serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                    config.validate()?;
                    let settings = Settings::migrate(&config);
                    persist_path(path, &settings)?;
                    Ok(settings)
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let settings = Settings::default();
                    persist_path(path, &settings)?;
                    Ok(settings)
                }
                Err(e) => Err(e.to_string()),
            }
        }
        Err(e) => Err(e.to_string()),
    }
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
                capture_generation: 0,
                keyboard_entry: false,
                error,
            }),
            broker: Mutex::new(Capture::new()),
            suspended: AtomicBool::new(false),
        }
    }
    pub fn view(&self) -> View {
        let d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        View {
            settings: d.settings.clone(),
            capture: d.capture.clone(),
            keyboard_entry: d.keyboard_entry,
            supported: cfg!(any(target_os = "windows", target_os = "macos")),
            error: d.error.clone(),
            escape_hold_ms: d.settings.escape_ms(),
            unavailable_keys: d
                .settings
                .bindings
                .iter()
                .filter(|b| !crate::switch_input::supported_key(&b.key))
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
    pub fn set_keyboard_entry(&self, active: bool) -> Result<(), String> {
        let mut d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        if active && d.capture.active {
            return Err("Finish learning the switch before typing with the keyboard.".into());
        }
        d.keyboard_entry = active;
        drop(d);
        if active {
            self.stop();
        }
        Ok(())
    }
    fn require_switch_control(&self) -> Result<(), String> {
        if self.keyboard_entry() {
            Err("Typing with the keyboard. Resume switch control in Switches when finished.".into())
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
    /// Whether the computer is between its suspend and resume signals.
    pub fn suspended(&self) -> bool {
        self.suspended.load(Ordering::SeqCst)
    }
    /// Checked under the broker lock, after scanning's own check, so a
    /// suspend that lands between the two cannot start a worker.
    fn require_awake(&self) -> Result<(), String> {
        if self.suspended() {
            return Err(stop_message(StopReason::Suspended).into());
        }
        Ok(())
    }
    /// Captures only Escape, for remote scanning. Returns `Starting` while
    /// the capture worker starts; call again on a later tick. A call that
    /// finds its own start under way keeps it rather than restarting it.
    pub fn enable_escape(&self) -> Result<Begun, String> {
        self.require_switch_control()?;
        let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        self.require_awake()?;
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
        view.settings.validate_actions(automatic)?;
        let mappings = view
            .settings
            .bindings
            .iter()
            .map(|b| crate::switch_input::Mapping {
                id: b.id.clone(),
                code: b.key.clone(),
            })
            .collect::<Vec<_>>();
        let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        self.require_awake()?;
        broker
            .configure(&mappings, view.settings.escape_ms())
            .map_err(|e| e.to_string())?;
        broker.enable().map_err(|e| e.to_string())
    }
    pub fn begin_capture(&self, app: &AppHandle) -> Result<View, String> {
        self.begin_learning()?;
        self.publish(app);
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
        let generation = match self
            .broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .learn()
            .map_err(|e| e.to_string())?
        {
            Begun::Active(generation) | Begun::Starting(generation) => generation,
        };
        let mut d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        d.capture = CaptureState {
            active: true,
            ..CaptureState::default()
        };
        d.capture_generation = generation;
        Ok(())
    }
    pub fn cancel_capture(&self, app: &AppHandle) {
        if self.end_learning() {
            self.publish(app);
        }
    }
    fn end_learning(&self) -> bool {
        let mut d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        if !d.capture.active && !(cfg!(target_os = "windows") && d.capture.error.is_some()) {
            return false;
        }
        let generation = d.capture_generation;
        d.capture = CaptureState::default();
        drop(d);
        let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        // Also ends a learning worker that is still starting.
        if broker.session_generation() == generation {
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
    /// Why the capture worker for session `generation` failed to start, if
    /// it did. Taken once.
    pub fn take_start_failure(&self, generation: u64) -> Option<String> {
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take_start_failure(generation)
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
    pub fn shutdown(&self) {
        self.broker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .shutdown();
    }
    pub fn poll(&self, app: &AppHandle) -> (Vec<Event>, u64, u64) {
        let (events, now, generation, changed) = self.poll_events();
        if changed {
            self.publish(app);
        }
        (events, now, generation)
    }
    /// Drains capture events and applies them to learning. Never waits for
    /// a worker that is still starting.
    fn poll_events(&self) -> (Vec<Event>, u64, u64, bool) {
        let learning = {
            let d = self.data.lock().unwrap_or_else(|p| p.into_inner());
            d.capture.active.then_some(d.capture_generation)
        };
        let mut broker = self.broker.lock().unwrap_or_else(|p| p.into_inner());
        // Collect a finished start so its worker is health-checked from now.
        broker.settle();
        let failure = learning.and_then(|generation| broker.take_start_failure(generation));
        let events = broker.drain();
        let now = broker.monotonic_ms();
        let generation = broker.status().generation;
        drop(broker);
        let mut d = self.data.lock().unwrap_or_else(|p| p.into_inner());
        let mut changed = false;
        if let Some(error) = failure {
            if d.capture.active && Some(d.capture_generation) == learning {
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
                    if d.capture.active && *generation == d.capture_generation =>
                {
                    d.capture = CaptureState {
                        active: false,
                        key: Some(code.clone()),
                        error: None,
                    };
                    changed = true;
                }
                Event::Stopped { generation, reason }
                    if d.capture.active && *generation == d.capture_generation =>
                {
                    d.capture = CaptureState {
                        active: false,
                        key: None,
                        error: Some(stop_message(*reason).into()),
                    };
                    changed = true;
                }
                _ => {}
            }
        }
        drop(d);
        (events, now, generation, changed)
    }
    fn publish(&self, app: &AppHandle) {
        let _ = app.emit("switches-changed", self.view());
    }
}
pub fn stop_message(reason: StopReason) -> &'static str {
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
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sleep_holds_scanning_off_until_the_resume_signal() {
        let controller = Controller {
            data: Mutex::new(Data {
                settings: Settings::default(),
                capture: CaptureState::default(),
                capture_generation: 0,
                keyboard_entry: false,
                error: None,
            }),
            broker: Mutex::new(Capture::new()),
            suspended: AtomicBool::new(false),
        };
        assert!(!controller.suspended());
        controller.suspend();
        assert!(controller.suspended());
        controller.suspend();
        assert!(controller.suspended());
        controller.suspend();
        assert_eq!(
            controller.enable_escape().unwrap_err(),
            stop_message(StopReason::Suspended)
        );
        controller.resume();
        assert!(!controller.suspended());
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
                    press_action: crate::scanning::Action::Select,
                    hold_actions: vec![],
                }],
                ..Default::default()
            };
            let controller = Controller {
                data: Mutex::new(Data {
                    settings,
                    capture: CaptureState::default(),
                    capture_generation: 0,
                    keyboard_entry: false,
                    error: None,
                }),
                broker: Mutex::new(Capture::with_test_launcher(log.clone())),
                suspended: AtomicBool::new(false),
            };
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

        #[test]
        fn typing_with_the_keyboard_ends_a_pending_start() {
            let (controller, log) = controller();
            let _hold = gated(&log);
            controller.enable(true).unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            controller.set_keyboard_entry(true).unwrap();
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
            assert_eq!(controller.data.lock().unwrap().capture_generation, 1);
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
            wait_until("learning active", || {
                controller.poll_events();
                controller.broker.lock().unwrap().status().mode == Mode::Learning
            });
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
            wait_until("learning active", || {
                controller.poll_events();
                controller.broker.lock().unwrap().status().mode == Mode::Learning
            });
            assert!(controller.capture_busy());
            controller.end_learning();
            assert!(!controller.capture_busy());
        }
    }
    #[test]
    fn keyboard_entry_excludes_capture_without_changing_bindings() {
        // An off broker never installs a native adapter in this test.
        let controller = Controller {
            data: Mutex::new(Data {
                settings: Settings::default(),
                capture: CaptureState::default(),
                capture_generation: 0,
                keyboard_entry: false,
                error: None,
            }),
            broker: Mutex::new(Capture::new()),
            suspended: AtomicBool::new(false),
        };
        controller.set_keyboard_entry(true).unwrap();
        assert!(controller.view().keyboard_entry);
        assert!(controller
            .enable(true)
            .unwrap_err()
            .contains("Resume switch control"));
        assert!(controller.enable_escape().is_err());
        controller.set_keyboard_entry(false).unwrap();
        assert!(controller.require_switch_control().is_ok());
        controller.data.lock().unwrap().capture.active = true;
        assert!(controller.set_keyboard_entry(true).is_err());
        assert!(!controller.keyboard_entry());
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
        assert!(load_settings(&f.path()).unwrap().bindings.is_empty());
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
