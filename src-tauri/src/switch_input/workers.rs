//! Owns the keyboard capture worker on Windows: starts it without making the
//! caller wait, keeps it, and ends it. The worker process can take seconds
//! to appear, so a start runs on its own thread and the caller (the main
//! thread, for scanning) asks again on its next tick.
//!
//! Every way of stopping capture cancels a pending start first. Cancelling
//! ends the worker at once through its job, and the worker can only make a
//! session active through `wire::ready`, which refuses once cancelled, so a
//! start that finishes after a stop cannot leave capture enabled.
use super::{
    keys,
    pending_start::{Cancel, PendingStart},
    windows_worker_protocol as wire, Begun, Driver, Mode, StopReason,
};
use anyhow::{bail, Result};
use std::{collections::HashMap, sync::Arc};

/// What a worker is started with. `generation` is the session it will run,
/// one past the core's current generation.
#[derive(Clone)]
pub(super) struct Request {
    pub generation: u64,
    pub mode: Mode,
    pub mappings: HashMap<String, String>,
    pub escape_ms: u64,
}

/// A running worker, as the broker sees it.
pub(super) trait Worker: Send {
    fn check_health(&self);
    fn cancel(&self);
    fn cancel_for_recovery(&self);
    fn recovering(&self) -> bool;
    fn held_keys(&self) -> Vec<String>;
    /// Waits, bounded, for a cancelled worker to release what it owns.
    fn await_shutdown(&self) -> Result<()>;
}

/// Starts a worker and waits until it reports ready. Runs on the start
/// thread, never the caller's. It must register a cancel hook that ends the
/// worker, and make the session active only through `wire::ready`.
pub(super) type Launcher =
    Arc<dyn Fn(Driver, Request, &Cancel) -> Result<Box<dyn Worker>> + Send + Sync>;

/// A start's result. A start that could not retire the previous worker
/// hands it back so it keeps owning the keys it holds.
enum Outcome {
    Started(Box<dyn Worker>),
    Kept(String, Box<dyn Worker>),
}

struct Starting {
    mode: Mode,
    generation: u64,
    pending: PendingStart<Outcome>,
}

pub(super) struct Workers {
    launcher: Launcher,
    native: Option<Box<dyn Worker>>,
    starting: Option<Starting>,
    /// A start that finished before its caller asked again.
    started: Option<(Mode, u64)>,
    /// A start that failed before its caller asked again.
    failed: Option<(Mode, u64, String)>,
}

impl Workers {
    pub fn new(launcher: Launcher) -> Self {
        Self {
            launcher,
            native: None,
            starting: None,
            started: None,
            failed: None,
        }
    }

    /// Whether a start is pending or finished without being claimed.
    pub fn in_progress(&self) -> bool {
        self.starting.is_some() || self.started.is_some()
    }

    /// The generation a pending start will run, if one is pending.
    pub fn pending_generation(&self) -> Option<u64> {
        self.starting.as_ref().map(|s| s.generation)
    }

    /// Collects a finished start. Never waits.
    pub fn settle(&mut self) {
        let Some(starting) = self.starting.as_mut() else {
            return;
        };
        let Some(result) = starting.pending.poll() else {
            return;
        };
        let Starting {
            mode, generation, ..
        } = self.starting.take().expect("checked above");
        match result {
            Ok(Outcome::Started(native)) => {
                self.native = Some(native);
                self.started = Some((mode, generation));
            }
            Ok(Outcome::Kept(error, old)) => {
                self.native = Some(old);
                self.failed = Some((mode, generation, error));
            }
            Err(error) => self.failed = Some((mode, generation, error)),
        }
    }

    /// Why the start of session `generation` failed, if it has. Taken once.
    pub fn take_failure(&mut self, generation: u64) -> Option<String> {
        self.settle();
        match self.failed.take() {
            Some((_, g, error)) if g == generation => Some(error),
            other => {
                self.failed = other;
                None
            }
        }
    }

    /// Starts capture in `mode`, or reports on the start already under way.
    /// Returns `Starting` until the worker is ready; call again later.
    pub fn begin(&mut self, driver: &Driver, mode: Mode) -> Result<Begun> {
        self.settle();
        if let Some((failed_mode, _, error)) = self.failed.take() {
            if failed_mode == mode {
                bail!("{error}");
            }
        }
        let status = driver.core.lock().unwrap_or_else(|p| p.into_inner()).status;
        if let Some((started_mode, generation)) = self.started.take() {
            if started_mode == mode && status.mode == mode && status.generation == generation {
                return Ok(Begun::Active(generation));
            }
        }
        // Checked before the session: a worker makes its session active a
        // moment before its start thread hands it over.
        if let Some(starting) = &self.starting {
            if starting.mode == mode {
                return Ok(Begun::Starting(starting.generation));
            }
            // Also ends a session that worker already made active.
            self.stop(driver, StopReason::Disabled);
        }
        let status = driver.core.lock().unwrap_or_else(|p| p.into_inner()).status;
        if status.mode != Mode::Off {
            bail!("Capture is already active.");
        }
        let request = {
            let core = driver.core.lock().unwrap_or_else(|p| p.into_inner());
            if core.worker_failed {
                bail!("{}", wire::WORKER_FAILURE_MESSAGE);
            }
            Request {
                generation: core.status.generation.wrapping_add(1),
                mode,
                mappings: core.mappings.clone(),
                escape_ms: core.escape_ms,
            }
        };
        if self
            .native
            .as_ref()
            .is_some_and(|native| native.recovering())
        {
            bail!("{}", super::windows_hook::RECOVERY_MESSAGE);
        }
        let mut held = driver
            .core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .physical
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        if let Some(native) = &self.native {
            held.extend(native.held_keys());
        }
        if !held.is_empty() {
            held.sort();
            held.dedup();
            bail!(
                "Release held keys before starting capture: {}.",
                held.iter()
                    .map(|k| keys::display_name(k))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        let generation = request.generation;
        let old = self.native.take();
        let launcher = self.launcher.clone();
        let driver = driver.clone();
        let spawned = PendingStart::spawn(move |cancel| {
            if let Some(old) = old {
                if let Err(error) = old.await_shutdown() {
                    return Ok(Outcome::Kept(error.to_string(), old));
                }
                drop(old);
            }
            if cancel.is_cancelled() {
                bail!("Capture startup was cancelled.");
            }
            launcher(driver, request, cancel).map(Outcome::Started)
        });
        match spawned {
            Ok(pending) => {
                self.starting = Some(Starting {
                    mode,
                    generation,
                    pending,
                });
                Ok(Begun::Starting(generation))
            }
            Err(error) => bail!("Could not start the keyboard capture worker: {error}"),
        }
    }

    /// Ends a pending start before the session is touched, so the start's
    /// worker cannot make it active again.
    fn cancel_start(&mut self) {
        self.starting = None;
        self.started = None;
        self.failed = None;
    }

    pub fn heartbeat(&self) {
        if let Some(native) = &self.native {
            native.check_health();
        }
    }

    pub fn stop(&mut self, driver: &Driver, reason: StopReason) {
        self.cancel_start();
        if let Some(native) = &self.native {
            native.cancel();
        }
        let mut core = driver.core.lock().unwrap_or_else(|p| p.into_inner());
        match reason {
            StopReason::Suspended => core.suspend(),
            reason => core.stop(reason),
        }
    }

    pub fn stop_for_recovery(&mut self, driver: &Driver) {
        self.cancel_start();
        if let Some(native) = &self.native {
            native.cancel_for_recovery();
        }
        driver
            .core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .stop(StopReason::Disabled);
    }

    /// Retires the worker after sleep or a display return, cancelling any
    /// start first.
    pub fn resume(&mut self, driver: &Driver, reason: StopReason) {
        self.cancel_start();
        super::resume_after_worker_exit(self.native.take(), &driver.core, reason);
    }

    pub fn shutdown(&mut self, driver: &Driver) {
        self.stop(driver, StopReason::Disabled);
        self.native.take();
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        // Pending starts end their workers as they drop.
        self.cancel_start();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::switch_input::{Core, Event, Status};
    use std::{
        collections::HashSet,
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
            mpsc, Mutex,
        },
        time::{Duration, Instant},
    };

    /// What one fake worker start does. Each launch takes the next script.
    #[derive(Clone, Default)]
    pub struct Script {
        /// Blocks the start until a value arrives or the start is cancelled.
        pub gate: Option<Arc<Mutex<mpsc::Receiver<()>>>>,
        /// Blocks after the worker made its session active, before the start
        /// hands it over.
        pub after_ready: Option<Arc<Mutex<mpsc::Receiver<()>>>>,
        pub fail: Option<&'static str>,
        pub held: Vec<String>,
        pub shutdown_error: Option<&'static str>,
    }
    #[derive(Default)]
    pub struct Log {
        pub launched: AtomicUsize,
        /// Workers whose process ended: killed by a cancel, or dropped.
        pub ended: AtomicUsize,
        pub killed: AtomicUsize,
        pub cancelled: AtomicUsize,
        pub awaited: AtomicUsize,
        pub scripts: Mutex<Vec<Script>>,
        pub requests: Mutex<Vec<(u64, Mode, usize)>>,
    }

    pub(in crate::switch_input) struct Fake {
        log: Arc<Log>,
        held: Vec<String>,
        shutdown_error: Option<&'static str>,
        ended: AtomicBool,
    }
    impl Fake {
        fn end(&self) {
            if !self.ended.swap(true, SeqCst) {
                self.log.ended.fetch_add(1, SeqCst);
            }
        }
    }
    impl Worker for Fake {
        fn check_health(&self) {}
        fn cancel(&self) {
            self.log.cancelled.fetch_add(1, SeqCst);
        }
        fn cancel_for_recovery(&self) {
            self.log.cancelled.fetch_add(1, SeqCst);
        }
        fn recovering(&self) -> bool {
            false
        }
        fn held_keys(&self) -> Vec<String> {
            self.held.clone()
        }
        fn await_shutdown(&self) -> Result<()> {
            self.log.awaited.fetch_add(1, SeqCst);
            match self.shutdown_error {
                Some(error) => bail!(error),
                None => Ok(()),
            }
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            self.end();
        }
    }

    /// A launcher that behaves like the real one: it ends the worker when
    /// cancelled and activates the session only through `wire::ready`.
    pub(in crate::switch_input) fn launcher(log: Arc<Log>) -> Launcher {
        Arc::new(move |driver: Driver, request: Request, cancel: &Cancel| {
            log.launched.fetch_add(1, SeqCst);
            log.requests.lock().unwrap().push((
                request.generation,
                request.mode,
                request.mappings.len(),
            ));
            let script = {
                let mut scripts = log.scripts.lock().unwrap();
                if scripts.is_empty() {
                    Script::default()
                } else {
                    scripts.remove(0)
                }
            };
            let process = Arc::new(AtomicBool::new(true));
            {
                let (log, process) = (log.clone(), process.clone());
                cancel.on_cancel(move || {
                    if process.swap(false, SeqCst) {
                        log.killed.fetch_add(1, SeqCst);
                        log.ended.fetch_add(1, SeqCst);
                    }
                });
            }
            hold(&script.gate, cancel);
            let fail = |error: String| {
                let mut core = driver.core.lock().unwrap_or_else(|p| p.into_inner());
                wire::start_failed(&mut core, cancel.is_cancelled());
                if process.swap(false, SeqCst) {
                    log.ended.fetch_add(1, SeqCst);
                }
                anyhow::anyhow!(error)
            };
            if let Some(error) = script.fail {
                return Err(fail(error.into()));
            }
            let snapshot = wire::Snapshot {
                status: Status {
                    generation: request.generation,
                    mode: request.mode,
                    reason: None,
                },
                down: HashSet::new(),
                owned: Vec::new(),
                native_lost: false,
                recovering: false,
                finished: false,
                events: Vec::new(),
            };
            let ready = {
                let mut core = driver.core.lock().unwrap_or_else(|p| p.into_inner());
                wire::ready(
                    &mut core,
                    &snapshot,
                    request.generation,
                    request.mode,
                    driver.now(),
                    cancel.is_cancelled(),
                )
            };
            if let Err(error) = ready {
                return Err(fail(error.to_string()));
            }
            hold(&script.after_ready, cancel);
            // From here the job, not the cancel hook, owns the process. A
            // cancel that landed since ready already ended it.
            let killed = !process.swap(false, SeqCst);
            Ok(Box::new(Fake {
                log: log.clone(),
                held: script.held,
                shutdown_error: script.shutdown_error,
                ended: AtomicBool::new(killed),
            }) as Box<dyn Worker>)
        })
    }

    /// Waits on `gate`, if any, until released or cancelled.
    fn hold(gate: &Option<Arc<Mutex<mpsc::Receiver<()>>>>, cancel: &Cancel) {
        if let Some(gate) = gate {
            let gate = gate.lock().unwrap();
            while !cancel.is_cancelled() {
                match gate.recv_timeout(Duration::from_millis(1)) {
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    _ => break,
                }
            }
        }
    }

    pub fn gate() -> (mpsc::Sender<()>, Arc<Mutex<mpsc::Receiver<()>>>) {
        let (tx, rx) = mpsc::channel();
        (tx, Arc::new(Mutex::new(rx)))
    }

    pub fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn driver() -> Driver {
        let mut core = Core::default();
        core.mappings.insert("Space".into(), "one".into());
        Driver {
            core: Arc::new(Mutex::new(core)),
            started: Instant::now(),
        }
    }

    fn setup() -> (Arc<Log>, Workers, Driver) {
        let log = Arc::new(Log::default());
        (log.clone(), Workers::new(launcher(log)), driver())
    }

    fn mode(driver: &Driver) -> Mode {
        driver.core.lock().unwrap().status.mode
    }

    fn generation(driver: &Driver) -> u64 {
        driver.core.lock().unwrap().status.generation
    }

    /// Asks until the start resolves, as the scanning tick does.
    fn until_resolved(workers: &mut Workers, driver: &Driver, m: Mode) -> Result<Begun> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match workers.begin(driver, m) {
                Ok(Begun::Starting(_)) => {
                    assert!(Instant::now() < deadline, "start never resolved");
                    std::thread::sleep(Duration::from_millis(1));
                }
                other => return other,
            }
        }
    }

    fn script(log: &Log, script: Script) {
        log.scripts.lock().unwrap().push(script);
    }

    #[test]
    fn a_slow_worker_start_never_blocks_the_caller() {
        let (log, mut workers, driver) = setup();
        let (release, gate) = gate();
        script(
            &log,
            Script {
                gate: Some(gate),
                ..Default::default()
            },
        );
        let asked = Instant::now();
        assert_eq!(
            workers.begin(&driver, Mode::Active).unwrap(),
            Begun::Starting(1)
        );
        // The tick asks again and again while the worker is still starting.
        for _ in 0..200 {
            assert_eq!(
                workers.begin(&driver, Mode::Active).unwrap(),
                Begun::Starting(1)
            );
        }
        assert!(asked.elapsed() < Duration::from_millis(250));
        assert_eq!(mode(&driver), Mode::Off);
        release.send(()).unwrap();
        assert_eq!(
            until_resolved(&mut workers, &driver, Mode::Active).unwrap(),
            Begun::Active(1)
        );
        assert_eq!(mode(&driver), Mode::Active);
        assert_eq!(generation(&driver), 1);
        assert_eq!(log.launched.load(SeqCst), 1);
        assert!(!workers.in_progress());
        // Claimed once: asking again is a second start, refused while active.
        assert!(workers.begin(&driver, Mode::Active).is_err());
    }

    #[test]
    fn stop_during_a_pending_start_ends_the_worker_and_keeps_capture_off() {
        for reason in [StopReason::Disabled, StopReason::Suspended] {
            let (log, mut workers, driver) = setup();
            let (release, gate) = gate();
            script(
                &log,
                Script {
                    gate: Some(gate),
                    ..Default::default()
                },
            );
            workers.begin(&driver, Mode::Active).unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            let stopped = Instant::now();
            workers.stop(&driver, reason);
            assert!(stopped.elapsed() < Duration::from_millis(100));
            // The worker was ended during the stop, not after its start.
            assert_eq!(log.killed.load(SeqCst), 1);
            let _ = release.send(());
            std::thread::sleep(Duration::from_millis(30));
            assert_eq!(mode(&driver), Mode::Off);
            assert_eq!(generation(&driver), 0);
            assert!(!driver.core.lock().unwrap().worker_failed);
            assert!(!workers.in_progress());
            assert_eq!(log.ended.load(SeqCst), 1);
            // A fresh start works afterwards.
            assert_eq!(
                until_resolved(&mut workers, &driver, Mode::Active).unwrap(),
                Begun::Active(1)
            );
        }
    }

    #[test]
    fn stop_after_the_worker_is_ready_but_before_it_is_claimed_ends_it() {
        let (log, mut workers, driver) = setup();
        workers.begin(&driver, Mode::Active).unwrap();
        wait_until("ready", || mode(&driver) == Mode::Active);
        workers.stop(&driver, StopReason::Disabled);
        assert_eq!(mode(&driver), Mode::Off);
        wait_until("worker ended", || log.ended.load(SeqCst) == 1);
        // A stopped session is never handed back as active.
        assert_eq!(
            workers.begin(&driver, Mode::Active).unwrap(),
            Begun::Starting(2)
        );
        assert_eq!(
            until_resolved(&mut workers, &driver, Mode::Active).unwrap(),
            Begun::Active(2)
        );
    }

    /// The worker makes its session active a moment before the start
    /// thread hands it over. Asking in that gap is still "starting", not
    /// "already active", which would make scanning back off.
    #[test]
    fn asking_between_ready_and_handover_keeps_waiting() {
        let (log, mut workers, driver) = setup();
        let (release, after_ready) = gate();
        script(
            &log,
            Script {
                after_ready: Some(after_ready),
                ..Default::default()
            },
        );
        workers.begin(&driver, Mode::Active).unwrap();
        wait_until("ready", || mode(&driver) == Mode::Active);
        for _ in 0..20 {
            assert_eq!(
                workers.begin(&driver, Mode::Active).unwrap(),
                Begun::Starting(1)
            );
        }
        release.send(()).unwrap();
        assert_eq!(
            until_resolved(&mut workers, &driver, Mode::Active).unwrap(),
            Begun::Active(1)
        );
    }

    /// Replacing a start whose worker already made its session active must
    /// end that session too, or capture would stay on with no worker.
    #[test]
    fn replacing_a_start_in_the_handover_gap_ends_its_session() {
        let (log, mut workers, driver) = setup();
        let (_release, after_ready) = gate();
        script(
            &log,
            Script {
                after_ready: Some(after_ready),
                ..Default::default()
            },
        );
        workers.begin(&driver, Mode::Active).unwrap();
        wait_until("ready", || mode(&driver) == Mode::Active);
        assert_eq!(
            workers.begin(&driver, Mode::Learning).unwrap(),
            Begun::Starting(2)
        );
        assert_eq!(log.killed.load(SeqCst), 1);
        assert_eq!(
            until_resolved(&mut workers, &driver, Mode::Learning).unwrap(),
            Begun::Active(2)
        );
        assert_eq!(mode(&driver), Mode::Learning);
        workers.stop(&driver, StopReason::Disabled);
        drop(workers);
        wait_until("both workers ended", || log.ended.load(SeqCst) == 2);
    }

    /// The same gap, closed by a stop: capture ends and stays off.
    #[test]
    fn stop_in_the_handover_gap_keeps_capture_off() {
        let (log, mut workers, driver) = setup();
        let (release, after_ready) = gate();
        script(
            &log,
            Script {
                after_ready: Some(after_ready),
                ..Default::default()
            },
        );
        workers.begin(&driver, Mode::Active).unwrap();
        wait_until("ready", || mode(&driver) == Mode::Active);
        workers.stop(&driver, StopReason::Disabled);
        assert_eq!(mode(&driver), Mode::Off);
        assert_eq!(log.killed.load(SeqCst), 1);
        let _ = release.send(());
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(mode(&driver), Mode::Off);
        assert!(!workers.in_progress());
        assert_eq!(log.ended.load(SeqCst), 1);
    }

    #[test]
    fn a_ready_worker_whose_session_already_ended_is_not_claimed() {
        let (_log, mut workers, driver) = setup();
        workers.begin(&driver, Mode::Active).unwrap();
        wait_until("ready", || mode(&driver) == Mode::Active);
        // Escape ends the session before scanning comes back for it.
        driver.core.lock().unwrap().stop(StopReason::Escape);
        assert_eq!(
            workers.begin(&driver, Mode::Active).unwrap(),
            Begun::Starting(2)
        );
    }

    #[test]
    fn recovery_stop_and_display_return_cancel_a_pending_start() {
        for display in [false, true] {
            let (log, mut workers, driver) = setup();
            let (_release, gate) = gate();
            script(
                &log,
                Script {
                    gate: Some(gate),
                    ..Default::default()
                },
            );
            workers.begin(&driver, Mode::Active).unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            if display {
                workers.resume(&driver, StopReason::CaptureLost);
            } else {
                workers.stop_for_recovery(&driver);
            }
            assert_eq!(log.killed.load(SeqCst), 1);
            assert!(!workers.in_progress());
            assert_eq!(mode(&driver), Mode::Off);
        }
    }

    #[test]
    fn shutdown_and_drop_end_a_pending_worker() {
        for drop_it in [false, true] {
            let (log, mut workers, driver) = setup();
            let (_release, gate) = gate();
            script(
                &log,
                Script {
                    gate: Some(gate),
                    ..Default::default()
                },
            );
            workers.begin(&driver, Mode::Active).unwrap();
            wait_until("launch", || log.launched.load(SeqCst) == 1);
            let ended = Instant::now();
            if drop_it {
                drop(workers);
            } else {
                workers.shutdown(&driver);
            }
            assert!(ended.elapsed() < Duration::from_millis(100));
            assert_eq!(log.killed.load(SeqCst), 1);
            std::thread::sleep(Duration::from_millis(20));
            assert_eq!(mode(&driver), Mode::Off);
        }
    }

    #[test]
    fn a_failed_start_reports_once_without_enabling_capture() {
        let (log, mut workers, driver) = setup();
        script(
            &log,
            Script {
                fail: Some("Could not start the keyboard capture worker."),
                ..Default::default()
            },
        );
        let error = until_resolved(&mut workers, &driver, Mode::Active).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Could not start the keyboard capture worker."
        );
        assert_eq!(mode(&driver), Mode::Off);
        // Like before, the lost start is reported as a stop and the next
        // attempt (after the caller's backoff) starts a new worker.
        assert!(driver.core.lock().unwrap().events.iter().any(|e| matches!(
            e,
            Event::Stopped {
                reason: StopReason::CaptureLost,
                ..
            }
        )));
        assert_eq!(
            until_resolved(&mut workers, &driver, Mode::Active).unwrap(),
            Begun::Active(1)
        );
        assert_eq!(log.launched.load(SeqCst), 2);
    }

    #[test]
    fn a_learning_failure_is_reported_for_its_generation() {
        let (log, mut workers, driver) = setup();
        script(
            &log,
            Script {
                fail: Some("Could not start the keyboard capture worker."),
                ..Default::default()
            },
        );
        let Begun::Starting(generation) = workers.begin(&driver, Mode::Learning).unwrap() else {
            panic!("expected a pending start");
        };
        assert_eq!(workers.pending_generation(), Some(generation));
        assert_eq!(workers.take_failure(generation + 1), None);
        let mut failure = None;
        wait_until("failure", || {
            failure = workers.take_failure(generation);
            failure.is_some()
        });
        assert_eq!(
            failure.unwrap(),
            "Could not start the keyboard capture worker."
        );
        assert_eq!(workers.take_failure(generation), None);
    }

    #[test]
    fn asking_for_another_mode_replaces_the_pending_start() {
        let (log, mut workers, driver) = setup();
        let (_release, gate) = gate();
        script(
            &log,
            Script {
                gate: Some(gate),
                ..Default::default()
            },
        );
        workers.begin(&driver, Mode::Active).unwrap();
        wait_until("launch", || log.launched.load(SeqCst) == 1);
        assert_eq!(
            workers.begin(&driver, Mode::Learning).unwrap(),
            Begun::Starting(1)
        );
        assert_eq!(log.killed.load(SeqCst), 1);
        assert_eq!(
            until_resolved(&mut workers, &driver, Mode::Learning).unwrap(),
            Begun::Active(1)
        );
        assert_eq!(mode(&driver), Mode::Learning);
        let requests = log.requests.lock().unwrap();
        assert_eq!(requests[0].1, Mode::Active);
        assert_eq!(requests[1].1, Mode::Learning);
    }

    #[test]
    fn the_previous_worker_is_retired_on_the_start_thread() {
        let (log, mut workers, driver) = setup();
        until_resolved(&mut workers, &driver, Mode::Active).unwrap();
        workers.stop(&driver, StopReason::Disabled);
        assert_eq!(log.cancelled.load(SeqCst), 1);
        until_resolved(&mut workers, &driver, Mode::Active).unwrap();
        assert_eq!(log.awaited.load(SeqCst), 1);
        assert_eq!(log.ended.load(SeqCst), 1);
        assert_eq!(log.launched.load(SeqCst), 2);
    }

    #[test]
    fn a_previous_worker_that_cannot_finish_is_kept() {
        let (log, mut workers, driver) = setup();
        script(
            &log,
            Script {
                shutdown_error: Some("Keyboard capture is finishing. Try again."),
                ..Default::default()
            },
        );
        until_resolved(&mut workers, &driver, Mode::Active).unwrap();
        workers.stop(&driver, StopReason::Disabled);
        let error = until_resolved(&mut workers, &driver, Mode::Active).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Keyboard capture is finishing. Try again."
        );
        // It still owns its keys, so it was not ended, and no new worker ran.
        assert_eq!(log.ended.load(SeqCst), 0);
        assert_eq!(log.launched.load(SeqCst), 1);
        assert!(workers.native.is_some());
    }

    #[test]
    fn held_keys_refuse_a_start_without_launching() {
        let (log, mut workers, driver) = setup();
        script(
            &log,
            Script {
                held: vec!["Space".into()],
                ..Default::default()
            },
        );
        until_resolved(&mut workers, &driver, Mode::Active).unwrap();
        workers.stop(&driver, StopReason::Disabled);
        let error = workers.begin(&driver, Mode::Active).unwrap_err();
        assert!(error.to_string().starts_with("Release held keys"));
        assert_eq!(log.launched.load(SeqCst), 1);
        assert!(!workers.in_progress());
    }

    #[test]
    fn a_failed_worker_latch_refuses_new_starts() {
        let (log, mut workers, driver) = setup();
        wire::worker_failed(&mut driver.core.lock().unwrap());
        assert_eq!(
            workers
                .begin(&driver, Mode::Active)
                .unwrap_err()
                .to_string(),
            wire::WORKER_FAILURE_MESSAGE
        );
        assert_eq!(log.launched.load(SeqCst), 0);
    }

    #[test]
    fn cancelling_never_latches_the_worker_failure() {
        for _ in 0..50 {
            let (log, mut workers, driver) = setup();
            workers.begin(&driver, Mode::Active).unwrap();
            std::thread::yield_now();
            workers.stop(&driver, StopReason::Disabled);
            wait_until("start finished", || {
                log.launched.load(SeqCst) == 0 || log.requests.lock().unwrap().len() == 1
            });
            std::thread::sleep(Duration::from_millis(2));
            let core = driver.core.lock().unwrap();
            assert!(!core.worker_failed);
            assert!(!core.native_lost);
            assert_eq!(core.status.mode, Mode::Off);
        }
    }

    /// Interleaves starts, stops and ticks at random. Whatever the order,
    /// capture is only ever active for a claimed or claimable start, every
    /// worker that started is ended once everything stops, and no call
    /// waits for a worker.
    #[test]
    fn random_interleavings_never_leak_a_worker_or_leave_capture_on() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..200 {
            let (log, mut workers, driver) = setup();
            let mut releases = Vec::new();
            for _ in 0..8 {
                let (release, gate) = gate();
                releases.push(release);
                script(
                    &log,
                    Script {
                        gate: Some(gate),
                        fail: (next() % 5 == 0).then_some("Worker failed."),
                        ..Default::default()
                    },
                );
            }
            for _ in 0..12 {
                let called = Instant::now();
                match next() % 6 {
                    0 | 1 => {
                        let _ = workers.begin(&driver, Mode::Active);
                    }
                    2 => {
                        let _ = workers.begin(&driver, Mode::Learning);
                    }
                    3 => workers.stop(&driver, StopReason::Disabled),
                    4 => {
                        if let Some(release) = releases.first() {
                            let _ = release.send(());
                        }
                        if next() % 2 == 0 && !releases.is_empty() {
                            releases.remove(0);
                        }
                    }
                    _ => std::thread::sleep(Duration::from_micros(next() % 400)),
                }
                assert!(called.elapsed() < Duration::from_millis(200));
                let status = driver.core.lock().unwrap().status;
                if status.mode != Mode::Off {
                    // Only a session from a live or unclaimed start runs.
                    assert!(workers.native.is_some() || workers.starting.is_some());
                }
            }
            workers.stop(&driver, StopReason::Disabled);
            drop(releases);
            assert_eq!(mode(&driver), Mode::Off);
            workers.shutdown(&driver);
            drop(workers);
            wait_until("every worker ended", || {
                log.ended.load(SeqCst) == log.launched.load(SeqCst)
            });
            std::thread::sleep(Duration::from_millis(5));
            assert_eq!(log.ended.load(SeqCst), log.launched.load(SeqCst));
            assert_eq!(mode(&driver), Mode::Off);
            assert!(!driver.core.lock().unwrap().worker_failed);
        }
    }
}
