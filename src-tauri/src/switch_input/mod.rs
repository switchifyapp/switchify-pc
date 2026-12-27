//! App-owned capture and generation-tagged switch edges.
//! State and macOS adapter adapted from usahp-core under LICENSE-MIT in this directory.
//! Native callbacks do bounded state work only; consumers drain typed events.
mod gamepad;
mod keys;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_gamepad;
#[cfg(any(target_os = "windows", test))]
#[cfg_attr(
    not(target_os = "windows"),
    allow(dead_code, reason = "only the Windows capture worker defers a start")
)]
mod pending_start;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(any(target_os = "windows", test))]
#[cfg_attr(
    not(target_os = "windows"),
    allow(
        dead_code,
        reason = "only Windows captures switches with a keyboard hook"
    )
)]
mod windows_hook;
#[cfg(target_os = "windows")]
mod windows_worker;
#[cfg(any(target_os = "windows", test))]
#[cfg_attr(
    not(target_os = "windows"),
    allow(dead_code, reason = "only Windows runs capture in a worker process")
)]
mod windows_worker_protocol;
#[cfg(any(target_os = "windows", test))]
#[cfg_attr(
    not(target_os = "windows"),
    allow(dead_code, reason = "only Windows runs capture in a worker process")
)]
mod workers;
use anyhow::{bail, Result};
pub use keys::{gamepad_button, gamepad_name, normalize as normalize_key, GAMEPAD_BUTTONS};
/// Fake capture workers, for tests that drive the broker on Windows.
#[cfg(all(test, target_os = "windows"))]
pub(crate) use workers::tests as fake_workers;
pub fn prediction_key_code(name: &str) -> Option<u32> {
    #[cfg(target_os = "windows")]
    {
        windows::code_for_name(name)
    }
    #[cfg(target_os = "macos")]
    {
        macos::code_for_name(name).map(u32::from)
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = name;
        None
    }
}
#[cfg(target_os = "windows")]
pub fn run_worker_from_args() -> bool {
    windows_worker::run_from_args()
}
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::Instant,
};
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Action {
    Pressed,
    Released,
}
pub struct Mapping {
    pub id: String,
    pub code: String,
}

pub const HEARTBEAT_INTERVAL_MS: u64 = 500;
pub const HEARTBEAT_TIMEOUT_MS: u64 = 1500;
const QUEUE_LIMIT: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StopReason {
    Disabled,
    Escape,
    HoldEscape,
    HeartbeatTimeout,
    QueueOverflow,
    CaptureLost,
    /// The computer went to sleep. Capture restarts after wake.
    Suspended,
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Event {
    Switch {
        generation: u64,
        switch_id: String,
        action: Action,
        monotonic_ms: u64,
    },
    Learned {
        generation: u64,
        code: String,
    },
    Stopped {
        generation: u64,
        reason: StopReason,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Off,
    Learning,
    Active,
}
/// Where a request to capture stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Begun {
    /// Capturing as session `generation`.
    Active(u64),
    /// The capture worker is still starting and will run session
    /// `generation`. Ask again on a later tick; nothing waited for it.
    /// Only Windows starts capture in a separate process.
    #[cfg_attr(
        not(target_os = "windows"),
        allow(
            dead_code,
            reason = "only Windows starts capture in a separate process"
        )
    )]
    Starting(u64),
}
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Status {
    pub generation: u64,
    pub mode: Mode,
    pub reason: Option<StopReason>,
}
#[cfg_attr(
    not(any(target_os = "windows", target_os = "macos")),
    allow(
        dead_code,
        reason = "only the macOS and Windows capture backends drive the core"
    )
)]
struct Core {
    #[cfg(any(target_os = "windows", test))]
    worker_failed: bool,
    status: Status,
    native_lost: bool,
    mappings: HashMap<String, String>,
    physical: HashSet<String>,
    down: HashSet<String>,
    held: HashMap<String, u64>,
    learned: Option<String>,
    escape_ms: u64,
    last_heartbeat: u64,
    events: VecDeque<Event>,
}
impl Default for Core {
    fn default() -> Self {
        Self {
            #[cfg(any(target_os = "windows", test))]
            worker_failed: false,
            status: Status {
                generation: 0,
                mode: Mode::Off,
                reason: None,
            },
            native_lost: false,
            mappings: HashMap::new(),
            physical: HashSet::new(),
            down: HashSet::new(),
            held: HashMap::new(),
            learned: None,
            escape_ms: 4000,
            last_heartbeat: 0,
            events: VecDeque::new(),
        }
    }
}
#[cfg_attr(
    not(any(target_os = "windows", target_os = "macos")),
    allow(
        dead_code,
        reason = "only the macOS and Windows capture backends drive the core"
    )
)]
impl Core {
    fn stop(&mut self, reason: StopReason) {
        self.status.mode = Mode::Off;
        self.status.reason = Some(reason);
        self.held.clear();
        self.learned = None;
        // Discard pending edges atomically. Reset releases are never physical edges.
        self.events.clear();
        self.events.push_back(Event::Stopped {
            generation: self.status.generation,
            reason,
        });
    }
    fn begin(&mut self, mode: Mode, now: u64) {
        self.stop(StopReason::Disabled);
        self.events.clear();
        self.status.generation = self.status.generation.wrapping_add(1);
        self.status.mode = mode;
        self.status.reason = None;
        self.last_heartbeat = now;
    }
    fn reconcile_pressed_keys(&mut self, down: HashSet<String>) {
        self.physical.retain(|key| down.contains(key));
        self.down = down;
    }
    /// Sleep ends the session. Capture that is already off emits nothing.
    fn suspend(&mut self) {
        if self.status.mode != Mode::Off {
            self.stop(StopReason::Suspended);
        }
    }
    /// Wake is a deliberate retry boundary: a worker that died while the
    /// computer slept, or whose heartbeat the sleep interrupted, may start
    /// again. Ordinary stops never clear this latch.
    fn resume(&mut self) {
        #[cfg(any(target_os = "windows", test))]
        {
            self.worker_failed = false;
        }
    }
    fn begin_with_pressed_keys(
        &mut self,
        mode: Mode,
        now: u64,
        down: HashSet<String>,
    ) -> Result<u64> {
        if self.status.mode != Mode::Off {
            bail!("Capture is already active.");
        }
        if self.native_lost {
            bail!("Native switch capture was lost during startup.");
        }
        self.reconcile_pressed_keys(down);
        let mut blocking = self.physical.iter().cloned().collect::<HashSet<_>>();
        blocking.extend(
            self.down
                .iter()
                .filter(|key| {
                    key.as_str() == "Escape"
                        || (mode == Mode::Active && self.mappings.contains_key(*key))
                })
                .cloned(),
        );
        if !blocking.is_empty() {
            let mut keys = blocking.into_iter().collect::<Vec<_>>();
            keys.sort();
            bail!(
                "Release held keys before starting capture: {}.",
                keys.iter()
                    .map(|k| keys::display_name(k))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        self.begin(mode, now);
        Ok(self.status.generation)
    }
    fn emit(&mut self, event: Event) {
        if self.events.len() >= QUEUE_LIMIT {
            self.stop(StopReason::QueueOverflow);
        } else {
            self.events.push_back(event);
        }
    }
    fn tick(&mut self, now: u64) {
        if self.status.mode == Mode::Off {
            return;
        }
        if now.saturating_sub(self.last_heartbeat) >= HEARTBEAT_TIMEOUT_MS {
            self.stop(StopReason::HeartbeatTimeout);
            return;
        }
        if self.status.mode == Mode::Active
            && self
                .held
                .values()
                .any(|start| now.saturating_sub(*start) >= self.escape_ms)
        {
            self.stop(StopReason::HoldEscape);
        }
    }
    fn key(&mut self, code: &str, pressed: bool, now: u64) -> bool {
        self.tick(now);
        let was_down = if pressed {
            !self.down.insert(code.into())
        } else {
            self.down.remove(code)
        };
        // Drain releases/repeats of consumed keys, even after cancellation.
        if self.status.mode == Mode::Off {
            return if pressed {
                self.physical.contains(code)
            } else {
                self.physical.remove(code)
            };
        }
        if code == "Escape" {
            if pressed {
                self.physical.insert(code.into());
                self.stop(StopReason::Escape);
            } else {
                self.physical.remove(code);
            }
            return true;
        }
        if self.status.mode == Mode::Learning {
            if pressed {
                if was_down {
                    return self.physical.contains(code);
                }
                self.physical.insert(code.into());
                if self.learned.is_none() {
                    self.learned = Some(code.into());
                }
            } else {
                if !self.physical.remove(code) {
                    return false;
                }
                if self.learned.as_deref() == Some(code) {
                    self.status.mode = Mode::Off;
                    self.learned = None;
                    self.emit(Event::Learned {
                        generation: self.status.generation,
                        code: code.into(),
                    });
                }
            }
            return true;
        }
        let Some(mapping_id) = self.mappings.get(code).cloned() else {
            return false;
        };
        if pressed {
            if was_down {
                return self.physical.contains(code);
            }
            if !self.physical.insert(code.into()) {
                return true;
            }
        } else if !self.physical.remove(code) {
            return false;
        }
        let action = if pressed {
            Action::Pressed
        } else {
            Action::Released
        };
        if pressed {
            self.held.insert(mapping_id.clone(), now);
        } else {
            self.held.remove(&mapping_id);
        }
        self.emit(Event::Switch {
            generation: self.status.generation,
            switch_id: mapping_id,
            action,
            monotonic_ms: now,
        });
        true
    }
}
#[cfg_attr(
    not(any(target_os = "windows", target_os = "macos")),
    allow(
        dead_code,
        reason = "only the macOS and Windows capture backends use the driver"
    )
)]
#[derive(Clone)]
struct Driver {
    core: Arc<Mutex<Core>>,
    started: Instant,
}
#[cfg_attr(
    not(any(target_os = "windows", target_os = "macos")),
    allow(
        dead_code,
        reason = "only the macOS and Windows capture backends use the driver"
    )
)]
impl Driver {
    fn now(&self) -> u64 {
        self.started.elapsed().as_millis().min(u64::MAX as u128) as u64
    }
    #[cfg_attr(
        target_os = "windows",
        allow(dead_code, reason = "only macOS feeds keys to the driver directly")
    )]
    fn key(&self, code: &str, pressed: bool) -> bool {
        self.core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .key(code, pressed, self.now())
    }
    #[cfg_attr(
        target_os = "windows",
        allow(dead_code, reason = "only macOS ticks the driver directly")
    )]
    fn tick(&self) {
        self.core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .tick(self.now());
    }
    fn lost(&self) {
        let mut core = self.core.lock().unwrap_or_else(|p| p.into_inner());
        core.native_lost = true;
        core.stop(StopReason::CaptureLost);
    }
    fn ready(&self, down: HashSet<String>) {
        let mut core = self.core.lock().unwrap_or_else(|p| p.into_inner());
        core.reconcile_pressed_keys(down);
        core.native_lost = false;
    }
}
/// One owner per process. Creation does not install hooks or capture input.
/// Call heartbeat at least every 500ms, independently of rendering.
/// Configure/learn only while off. Always stop and drain old gestures before re-enabling.
pub struct Capture {
    driver: Driver,
    #[cfg(target_os = "windows")]
    workers: workers::Workers,
    #[cfg(target_os = "macos")]
    native: Option<macos::Capture>,
}
impl Default for Capture {
    fn default() -> Self {
        Self::new()
    }
}
impl Capture {
    pub fn new() -> Self {
        Self {
            driver: Driver {
                core: Arc::new(Mutex::new(Core::default())),
                started: Instant::now(),
            },
            #[cfg(target_os = "windows")]
            workers: workers::Workers::new(Arc::new(|driver, request, cancel| {
                windows_worker::Capture::start(driver, request, cancel)
                    .map(|w| Box::new(w) as Box<dyn workers::Worker>)
            })),
            #[cfg(target_os = "macos")]
            native: None,
        }
    }
    /// A broker whose worker starts are faked, for tests.
    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn with_test_launcher(log: Arc<fake_workers::Log>) -> Self {
        let mut capture = Self::new();
        capture.workers = workers::Workers::new(workers::tests::launcher(log));
        capture
    }
    /// Feeds a key to the session as its worker would, for tests. Nothing
    /// is typed.
    #[cfg(all(test, target_os = "windows"))]
    pub(crate) fn key_for_test(&self, code: &str, pressed: bool) {
        self.driver.key(code, pressed);
    }
    pub fn status(&self) -> Status {
        self.driver
            .core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .status
    }
    /// The mode and generation a pending start will run, if one is pending.
    fn pending(&self) -> Option<(Mode, u64)> {
        #[cfg(target_os = "windows")]
        {
            self.workers.pending()
        }
        #[cfg(not(target_os = "windows"))]
        {
            None
        }
    }
    /// The mode and generation of the session that is starting or running.
    /// With neither, the mode is `Off` and the generation is that of the
    /// last session to run.
    pub fn session(&self) -> (Mode, u64) {
        let status = self.status();
        self.pending().unwrap_or((status.mode, status.generation))
    }
    /// Collects a worker start that has finished. Never waits.
    pub fn settle(&mut self) {
        #[cfg(target_os = "windows")]
        self.workers.settle(&self.driver);
    }
    /// Why the start of session `generation` in `mode` failed, if it did.
    /// Taken once. Also collects a start that has finished. Never waits.
    pub fn take_start_failure(&mut self, mode: Mode, generation: u64) -> Option<String> {
        #[cfg(target_os = "windows")]
        {
            self.workers.take_failure(&self.driver, mode, generation)
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (mode, generation);
            None
        }
    }
    /// Whether a worker start is pending or finished but not yet claimed.
    pub fn starting(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.workers.in_progress()
        }
        #[cfg(not(target_os = "windows"))]
        false
    }
    /// Whether a failed worker start is waiting for its caller to ask again.
    pub fn start_failed(&self) -> bool {
        #[cfg(target_os = "windows")]
        {
            self.workers.failure_pending()
        }
        #[cfg(not(target_os = "windows"))]
        false
    }
    pub fn heartbeat(&self) {
        #[cfg(target_os = "windows")]
        self.workers.heartbeat();
        let mut core = self.driver.core.lock().unwrap_or_else(|p| p.into_inner());
        core.last_heartbeat = self.driver.now();
    }
    /// Drains the queued events, and says whether learning session
    /// `learning` is starting or still running. Both are read in one step,
    /// so a session that has finished is always seen together with the event
    /// that says so. The mode is part of the answer because a start that is
    /// ended early leaves its generation for the next start to use.
    pub fn drain(&self, learning: Option<u64>) -> (Vec<Event>, bool) {
        let pending = self.pending();
        let mut core = self.driver.core.lock().unwrap_or_else(|p| p.into_inner());
        core.tick(self.driver.now());
        let session = pending.unwrap_or((core.status.mode, core.status.generation));
        let listening = learning.is_some_and(|generation| session == (Mode::Learning, generation));
        (core.events.drain(..).collect(), listening)
    }
    /// Sets the keys to capture. While a start is under way, the same keys
    /// keep it, and different keys end it so the next start uses them.
    pub fn configure(&mut self, mappings: &[Mapping], escape_ms: u64) -> Result<()> {
        if mappings.len() > 128 || escape_ms < 4000 {
            bail!("Invalid local mapping count or escape duration.");
        }
        let mut keys = HashMap::new();
        let mut ids = HashSet::new();
        for m in mappings {
            if m.id.trim().is_empty() || !ids.insert(m.id.clone()) {
                bail!("Invalid local keyboard mapping.");
            }
            let Some(code) = normalize_key(&m.code) else {
                bail!("Unsupported switch key: {}", m.code);
            };
            if code == "Escape" || !supported_key(&code) {
                bail!("{}", unavailable_reason(&code));
            }
            if keys.insert(code, m.id.clone()).is_some() {
                bail!("Each physical key can be mapped only once.");
            }
        }
        let same = {
            let core = self.driver.core.lock().unwrap_or_else(|p| p.into_inner());
            core.mappings == keys && core.escape_ms == escape_ms
        };
        if self.starting() {
            if same {
                return Ok(());
            }
            self.stop();
        }
        // A failed start is reported to whoever asks again for the same
        // keys. Different keys are a different request.
        #[cfg(target_os = "windows")]
        if !same {
            self.workers.forget_failure();
        }
        if self.status().mode != Mode::Off {
            bail!("Disable capture before changing mappings.");
        }
        let mut core = self.driver.core.lock().unwrap_or_else(|p| p.into_inner());
        core.mappings = keys;
        core.escape_ms = escape_ms;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    fn ensure_native(&mut self) -> Result<()> {
        #[cfg(target_os = "macos")]
        {
            if self
                .driver
                .core
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .native_lost
            {
                self.native.take();
            }
            if self.native.is_none() {
                self.native = Some(macos::Capture::start(self.driver.clone())?);
            }
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        {
            bail!("Local keyboard capture is supported on Windows and macOS.");
        }
    }
    fn begin(&mut self, mode: Mode) -> Result<Begun> {
        #[cfg(target_os = "windows")]
        {
            self.workers.begin(&self.driver, mode)
        }
        #[cfg(not(target_os = "windows"))]
        {
            if self.status().mode != Mode::Off {
                bail!("Capture is already active.");
            }
            self.ensure_native()?;
            let mut core = self.driver.core.lock().unwrap_or_else(|p| p.into_inner());
            #[cfg(target_os = "macos")]
            let mut down = macos::pressed_keys();
            #[cfg(not(target_os = "macos"))]
            let mut down = core.down.clone();
            // The system reports held keys; controller buttons are known only
            // from their reports, which the persistent monitor keeps tracking.
            down.extend(
                core.down
                    .iter()
                    .filter(|key| gamepad_button(key).is_some())
                    .cloned(),
            );
            core.begin_with_pressed_keys(mode, self.driver.now(), down)
                .map(Begun::Active)
        }
    }
    /// Starts capturing the configured switches. On Windows the worker may
    /// still be starting: ask again on a later tick until it is `Active`.
    pub fn enable(&mut self) -> Result<Begun> {
        self.begin(Mode::Active)
    }
    pub fn learn(&mut self) -> Result<Begun> {
        self.begin(Mode::Learning)
    }
    pub fn monotonic_ms(&self) -> u64 {
        self.driver.now()
    }
    pub fn shutdown(&mut self) {
        #[cfg(target_os = "windows")]
        self.workers.shutdown(&self.driver);
        #[cfg(not(target_os = "windows"))]
        self.stop();
        #[cfg(target_os = "macos")]
        {
            self.native.take();
        }
        let mut core = self.driver.core.lock().unwrap_or_else(|p| p.into_inner());
        core.physical.clear();
        core.down.clear();
    }
    /// Ends capture, cancelling a worker that is still starting.
    pub fn stop(&mut self) {
        #[cfg(target_os = "windows")]
        self.workers.stop(&self.driver, StopReason::Disabled);
        #[cfg(not(target_os = "windows"))]
        self.driver
            .core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .stop(StopReason::Disabled);
    }
    pub fn stop_for_recovery(&mut self) {
        #[cfg(target_os = "windows")]
        self.workers.stop_for_recovery(&self.driver);
        #[cfg(not(target_os = "windows"))]
        self.stop();
    }
    /// The computer is going to sleep. Releases every switch key now so a
    /// held switch cannot stay suppressed across the sleep.
    pub fn suspend(&mut self) {
        #[cfg(target_os = "windows")]
        self.workers.stop(&self.driver, StopReason::Suspended);
        #[cfg(not(target_os = "windows"))]
        self.driver
            .core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .suspend();
    }
    /// The computer woke. Scanning re-arms capture on its next tick.
    pub fn resume(&mut self) {
        #[cfg(target_os = "windows")]
        self.workers.resume(&self.driver, StopReason::Suspended);
        #[cfg(not(target_os = "windows"))]
        self.driver
            .core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .resume();
    }
    /// Refresh local input after the display returns without treating a
    /// screen power cycle as a system sleep that ends remote scanning.
    #[cfg(target_os = "windows")]
    pub fn display_returned(&mut self) {
        self.workers.resume(&self.driver, StopReason::CaptureLost);
    }
    /// Whether a switch is down as far as its listener knows.
    #[cfg(target_os = "windows")]
    pub fn switch_held(&self) -> bool {
        self.workers.switch_held(&self.driver)
    }
}

/// Retire the pre-sleep worker even when it has not reported a failure yet.
/// Its destructor terminates the job and joins the IO thread. Only then can
/// we clear stale ownership and the failure latch without a late callback
/// restoring them. Do not hold the core lock while joining that thread.
#[cfg(any(target_os = "windows", test))]
fn resume_after_worker_exit<T>(worker: Option<T>, core: &Mutex<Core>, reason: StopReason) {
    drop(worker);
    let mut core = core.lock().unwrap_or_else(|p| p.into_inner());
    // Also handles wake notifications when the suspend signal was missed.
    if core.status.mode != Mode::Off {
        core.stop(reason);
    }
    core.physical.clear();
    core.resume();
}
impl Drop for Capture {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        self.workers.shutdown(&self.driver);
        #[cfg(not(target_os = "windows"))]
        self.stop();
        #[cfg(target_os = "macos")]
        {
            self.native.take();
        }
    }
}
pub fn supported_key(code: &str) -> bool {
    if gamepad_button(code).is_some() {
        return cfg!(any(target_os = "windows", target_os = "macos"));
    }
    #[cfg(target_os = "windows")]
    {
        code != "F12" && windows::code_for_name(code).is_some()
    }
    #[cfg(target_os = "macos")]
    {
        macos::code_for_name(code).is_some()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = code;
        false
    }
}

/// Why a key cannot be a switch on this computer, worded for the person
/// whose interface sent it.
pub fn unavailable_reason(code: &str) -> String {
    if code == "Escape" {
        return "Escape is reserved for disabling switch control.".into();
    }
    if cfg!(target_os = "windows") && code == "F12" {
        return "Windows reserves F12, so it cannot be a switch key. Set your interface to another key.".into();
    }
    if cfg!(target_os = "macos") && matches!(code, "F21" | "F22" | "F23" | "F24") {
        return format!("macOS has no {code} key, so it cannot be a switch key. Set your interface to F20 or lower.");
    }
    format!("{code} is unavailable on this computer. Learn another key.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_refresh_releases_old_input_without_a_system_sleep_stop() {
        let mut state = Core::default();
        state.begin(Mode::Active, 0);
        state.physical.insert("Space".into());
        let core = Mutex::new(state);
        resume_after_worker_exit::<()>(None, &core, StopReason::CaptureLost);
        let mut state = core.lock().unwrap();
        assert_eq!(state.status.mode, Mode::Off);
        assert_eq!(state.status.reason, Some(StopReason::CaptureLost));
        assert!(state.physical.is_empty());
        assert!(!state.worker_failed);
        assert!(matches!(
            state.events.pop_front(),
            Some(Event::Stopped {
                reason: StopReason::CaptureLost,
                ..
            })
        ));
        assert!(state
            .begin_with_pressed_keys(Mode::Active, 10, HashSet::new())
            .is_ok());
    }
    fn core() -> Core {
        let mut c = Core::default();
        let m = Mapping {
            id: "space".into(),
            code: "Space".into(),
        };
        c.mappings.insert("Space".into(), "space".into());
        c.mappings.insert(m.code, m.id);
        c.begin(Mode::Active, 0);
        c
    }
    #[test]
    fn explicit_typing_pause_drains_held_switch_and_passes_mapped_keys() {
        let mut c = core();
        c.mappings.insert("Enter".into(), "enter".into());
        assert!(c.key("Space", true, 1));
        c.stop(StopReason::Disabled);
        assert!(c.key("Space", false, 2));
        c.events.clear();
        for key in ["Space", "Enter"] {
            assert!(!c.key(key, true, 3));
            assert!(!c.key(key, false, 4));
        }
        assert!(c.events.is_empty());
        c.begin(Mode::Active, 5);
        assert!(c.key("Space", true, 6));
        assert!(c.key("Space", false, 7));
        assert_eq!(c.events.len(), 2);
    }
    #[test]
    fn repeat_and_unmatched_release_never_activate() {
        let mut c = core();
        assert!(!c.key("Space", false, 0));
        assert!(c.events.is_empty());
        c.key("Space", true, 1);
        c.key("Space", true, 2);
        c.key("Space", false, 3);
        assert_eq!(c.events.len(), 2);
        assert!(!c.key("A", true, 4));
    }
    #[test]
    fn cancellation_discards_edges_without_synthetic_releases() {
        let mut c = core();
        c.key("Space", true, 1);
        c.stop(StopReason::Disabled);
        assert!(matches!(c.events.front(), Some(Event::Stopped { .. })));
        assert_eq!(c.events.len(), 1);
        assert!(c.key("Space", false, 2));
        assert_eq!(c.events.len(), 1);
    }
    #[test]
    fn heartbeat_and_long_hold_fail_open() {
        let mut c = core();
        c.key("Space", true, 0);
        c.tick(1500);
        assert_eq!(c.status.reason, Some(StopReason::HeartbeatTimeout));
        let mut c = core();
        c.escape_ms = 6000;
        c.key("Space", true, 0);
        for n in 1..=12 {
            c.last_heartbeat = n * 500;
            c.tick(n * 500);
        }
        assert_eq!(c.status.reason, Some(StopReason::HoldEscape));
        assert!(!c.key("A", true, 6001));
    }
    #[test]
    fn sleep_stops_an_active_session_once_and_wake_unlatches_the_worker() {
        let mut c = core();
        c.key("Space", true, 1);
        c.suspend();
        assert_eq!(c.status.mode, Mode::Off);
        assert_eq!(c.status.reason, Some(StopReason::Suspended));
        assert_eq!(c.events.len(), 1);
        c.events.clear();
        c.suspend();
        assert!(c.events.is_empty());
        c.worker_failed = true;
        c.stop(StopReason::Disabled);
        assert!(c.worker_failed);
        c.resume();
        assert!(!c.worker_failed);
        c.begin(Mode::Active, 10);
        assert_eq!(c.status.mode, Mode::Active);
    }
    #[test]
    fn wake_retires_a_slow_worker_before_clearing_its_failure_and_owned_keys() {
        // Fake the IO thread reporting an error as its worker is retired.
        // No native input adapter is installed by this test.
        struct SlowWorker(Arc<Mutex<Core>>);
        impl Drop for SlowWorker {
            fn drop(&mut self) {
                let mut core = self
                    .0
                    .try_lock()
                    .expect("retirement must not hold the core lock");
                core.physical.insert("Space".into());
                windows_worker_protocol::worker_failed(&mut core);
            }
        }
        let core = Arc::new(Mutex::new(core()));
        core.lock().unwrap().suspend();
        assert!(!core.lock().unwrap().worker_failed);
        resume_after_worker_exit(Some(SlowWorker(core.clone())), &core, StopReason::Suspended);
        let mut core = core.lock().unwrap();
        assert!(!core.worker_failed);
        assert!(core.physical.is_empty());
        assert_eq!(core.status.mode, Mode::Off);
        let snapshot = windows_worker_protocol::Snapshot {
            status: Status {
                generation: core.status.generation + 1,
                mode: Mode::Active,
                reason: None,
            },
            down: HashSet::new(),
            owned: vec![],
            native_lost: false,
            recovering: false,
            finished: false,
            events: vec![],
        };
        let generation = snapshot.status.generation;
        windows_worker_protocol::ready(
            &mut core,
            &snapshot,
            generation,
            Mode::Active,
            60_000,
            false,
        )
        .unwrap();
        assert!(core.key("Space", true, 60_001));
        assert!(core.key("Space", false, 60_002));
        assert_eq!(core.events.len(), 2);
    }
    #[test]
    fn wake_without_a_suspend_signal_stops_the_old_session_before_rearming() {
        let core = Mutex::new(core());
        core.lock().unwrap().key("Space", true, 1);
        resume_after_worker_exit::<()>(None, &core, StopReason::Suspended);
        let core = core.lock().unwrap();
        assert_eq!(core.status.mode, Mode::Off);
        assert_eq!(core.status.reason, Some(StopReason::Suspended));
        assert!(core.physical.is_empty());
        assert!(!core.worker_failed);
        assert!(core
            .events
            .iter()
            .all(|event| matches!(event, Event::Stopped { .. })));
    }
    /// What `drain` says about a learning session, on every platform. The
    /// session is driven through its state alone: no worker starts.
    #[test]
    fn drain_says_whether_a_learning_session_is_still_running() {
        let capture = Capture::new();
        let now = capture.driver.now();
        let core = || capture.driver.core.lock().unwrap();
        assert!(!capture.drain(Some(1)).1);
        core().begin(Mode::Learning, now);
        assert!(capture.drain(Some(1)).1);
        assert!(!capture.drain(Some(2)).1);
        assert!(!capture.drain(None).1);
        // Finished: that answer and the event that says so come together.
        core().key("Space", true, now);
        core().key("Space", false, now);
        let (events, listening) = capture.drain(Some(1));
        assert!(!listening);
        assert!(matches!(
            events.as_slice(),
            [Event::Learned { generation: 1, .. }]
        ));
        // A switch session is not a learning one, whatever its number.
        core().begin(Mode::Active, now);
        assert!(!capture.drain(Some(2)).1);
    }
    #[test]
    fn learns_only_complete_press_and_escape_cancels() {
        let mut c = Core::default();
        c.begin(Mode::Learning, 0);
        c.key("Space", false, 1);
        assert!(c.events.is_empty());
        c.key("Space", true, 2);
        c.key("Space", true, 3);
        c.key("Space", false, 4);
        assert!(matches!(c.events.front(),Some(Event::Learned{code,..}) if code=="Space"));
        c.begin(Mode::Learning, 5);
        c.key("Escape", true, 6);
        assert_eq!(c.status.reason, Some(StopReason::Escape));
    }
    #[test]
    fn overflow_cancels_instead_of_delivering_partial_gesture() {
        let mut c = core();
        for n in 0..300 {
            c.key("Space", n % 2 == 0, n);
        }
        assert_eq!(c.status.reason, Some(StopReason::QueueOverflow));
        assert_eq!(c.events.len(), 1);
        assert!(matches!(c.events[0], Event::Stopped { .. }));
    }
    #[test]
    fn learning_drains_overlapping_keys() {
        let mut c = Core::default();
        c.begin(Mode::Learning, 0);
        for (code, down) in [("A", true), ("B", true), ("B", false), ("A", false)] {
            assert!(c.key(code, down, 1));
        }
        assert!(c.physical.is_empty());
        assert!(c.down.is_empty());
        assert!(matches!(c.events.front(),Some(Event::Learned{code,..}) if code=="A"));
    }
    #[test]
    fn prior_passed_press_retains_passed_release() {
        let mut c = core();
        c.stop(StopReason::Disabled);
        assert!(!c.key("Space", true, 1));
        c.begin(Mode::Active, 2);
        assert!(!c.key("Space", true, 3));
        assert!(!c.key("Space", false, 4));
        assert!(c.events.is_empty());
    }
    #[test]
    fn cleanup_does_not_erase_native_failure() {
        let driver = Driver {
            core: Arc::new(Mutex::new(Core::default())),
            started: Instant::now(),
        };
        driver.core.lock().unwrap().begin(Mode::Learning, 0);
        driver.key("Space", true);
        driver.lost();
        driver.core.lock().unwrap().stop(StopReason::Disabled);
        assert!(driver.core.lock().unwrap().native_lost);
        driver.ready(HashSet::new());
        assert!(!driver.core.lock().unwrap().native_lost);
        assert!(driver.core.lock().unwrap().down.is_empty());
        assert!(driver.core.lock().unwrap().physical.is_empty());
    }
    #[test]
    fn retry_after_missed_release_accepts_a_fresh_learning_gesture() {
        let mut c = Core::default();
        c.begin(Mode::Learning, 0);
        c.key("Space", true, 1);
        c.stop(StopReason::Disabled);
        let generation = c
            .begin_with_pressed_keys(Mode::Learning, 2, HashSet::new())
            .unwrap();
        assert!(c.events.is_empty());
        assert!(!c.key("Space", false, 3));
        assert!(c.events.is_empty());
        assert!(c.key("Space", true, 4));
        assert!(c.key("Space", false, 5));
        assert!(
            matches!(c.events.front(), Some(Event::Learned { generation: g, code }) if *g == generation && code == "Space")
        );
    }
    #[test]
    fn refreshed_state_still_blocks_held_keys_until_release() {
        for mode in [Mode::Learning, Mode::Active] {
            let mut c = Core::default();
            c.mappings.insert("Space".into(), "select".into());
            let down = HashSet::from(["Escape".to_string()]);
            assert!(c.begin_with_pressed_keys(mode, 0, down).is_err());
            assert_eq!(c.status.mode, Mode::Off);
            assert!(c.events.is_empty());
            assert!(c.begin_with_pressed_keys(mode, 1, HashSet::new()).is_ok());
            assert_eq!(c.status.mode, mode);
        }
    }
    #[test]
    fn unrelated_held_key_does_not_block_assigned_switch() {
        let mut c = Core::default();
        c.mappings.insert("Space".into(), "select".into());
        c.begin_with_pressed_keys(Mode::Active, 0, HashSet::from(["A".into()]))
            .unwrap();
        assert!(!c.key("A", true, 1));
        assert!(!c.key("A", false, 2));
        assert!(c.events.is_empty());
        assert!(c.key("Space", true, 3));
        assert!(c.key("Space", false, 4));
        assert_eq!(c.events.len(), 2);
        assert!(matches!(
            c.events.pop_front(),
            Some(Event::Switch {
                action: Action::Pressed,
                ..
            })
        ));
        assert!(matches!(
            c.events.pop_front(),
            Some(Event::Switch {
                action: Action::Released,
                ..
            })
        ));
    }
    #[test]
    fn assigned_held_keys_are_named_and_block_startup() {
        let mut c = Core::default();
        c.mappings.insert("Space".into(), "select".into());
        let error = c
            .begin_with_pressed_keys(
                Mode::Active,
                0,
                HashSet::from(["Space".into(), "Escape".into(), "A".into()]),
            )
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Release held keys before starting capture: Escape, Space."
        );
        assert_eq!(c.status.mode, Mode::Off);
        assert!(c.events.is_empty());
        c.begin_with_pressed_keys(Mode::Active, 1, HashSet::from(["A".into()]))
            .unwrap();
        assert!(!c.key("Space", false, 2));
        assert!(c.events.is_empty());
    }
    #[test]
    fn a_button_held_while_off_blocks_startup_under_its_display_name() {
        // macOS keeps the controller monitor across sessions, so a press
        // seen while capture is off is remembered and reported on begin.
        let mut c = Core::default();
        c.mappings.insert("Gamepad1".into(), "select".into());
        assert!(!c.key("Gamepad1", true, 0));
        let held = c
            .down
            .iter()
            .filter(|key| gamepad_button(key).is_some())
            .cloned()
            .collect::<HashSet<_>>();
        let error = c
            .begin_with_pressed_keys(Mode::Active, 1, held)
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Release held keys before starting capture: Gamepad 1."
        );
        assert!(!c.key("Gamepad1", false, 2));
        c.begin_with_pressed_keys(Mode::Active, 3, HashSet::new())
            .unwrap();
        assert!(c.key("Gamepad1", true, 4));
    }
    #[test]
    fn learning_ignores_preheld_keys_until_a_fresh_gesture() {
        for fresh in ["Space", "A"] {
            let mut c = Core::default();
            c.begin_with_pressed_keys(Mode::Learning, 0, HashSet::from(["A".into()]))
                .unwrap();
            assert!(!c.key("A", true, 1));
            if fresh == "A" {
                assert!(!c.key("A", false, 2));
            }
            assert!(c.events.is_empty());
            assert!(c.key(fresh, true, 3));
            assert!(c.key(fresh, false, 4));
            assert!(
                matches!(c.events.pop_front(), Some(Event::Learned { code, .. }) if code == fresh)
            );
            assert!(c.events.is_empty());
        }
    }
    #[test]
    fn consumed_keys_must_drain_before_either_mode_restarts() {
        for mode in [Mode::Active, Mode::Learning] {
            let mut c = Core::default();
            c.begin(Mode::Learning, 0);
            assert!(c.key("A", true, 1));
            c.stop(StopReason::Disabled);
            let error = c
                .begin_with_pressed_keys(mode, 2, HashSet::from(["A".into()]))
                .unwrap_err();
            assert!(error.to_string().ends_with("A."));
            assert!(c.key("A", true, 3));
            assert!(c.key("A", false, 4));
            c.begin_with_pressed_keys(mode, 5, HashSet::new()).unwrap();
            assert!(c.events.is_empty());
            assert!(!c.key("A", false, 6));
            assert!(c.events.is_empty());
        }
    }
    #[test]
    fn active_capture_and_native_loss_cannot_be_reset_by_key_refresh() {
        let mut c = core();
        c.key("Space", true, 1);
        assert!(c
            .begin_with_pressed_keys(Mode::Learning, 2, HashSet::new())
            .is_err());
        assert!(c.physical.contains("Space"));
        c.stop(StopReason::CaptureLost);
        c.native_lost = true;
        assert!(c
            .begin_with_pressed_keys(Mode::Learning, 3, HashSet::new())
            .is_err());
        assert_eq!(c.status.reason, Some(StopReason::CaptureLost));
    }
    #[test]
    fn generations_change_and_names_are_stable() {
        let mut c = core();
        let old = c.status.generation;
        c.stop(StopReason::Disabled);
        c.begin(Mode::Active, 1);
        assert_ne!(c.status.generation, old);
        assert_eq!(normalize_key("Return").as_deref(), Some("Enter"));
        assert!(normalize_key("F24").is_some());
        assert!(normalize_key("F25").is_none());
    }
    #[test]
    fn unavailable_reason_names_the_rule_that_applies() {
        #[cfg(target_os = "windows")]
        assert!(unavailable_reason("F12").contains("Windows"));
        #[cfg(target_os = "macos")]
        assert!(unavailable_reason("F21").contains("macOS"));
    }
}
