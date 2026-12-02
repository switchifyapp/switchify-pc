use super::{
    pending_start::Cancel,
    windows, windows_worker_protocol as wire,
    workers::{Request, Worker},
    Core, Driver, Mode,
};
use crate::windows_worker_launch::{connect_from_args, launch, Pipes, WorkerPipes};
use anyhow::{bail, Context, Result};
use std::{
    io,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering::*},
        mpsc, Arc, Mutex,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{JobObjects::*, SystemInformation::GetTickCount64},
};

const ARGUMENT: &str = "--switchify-capture-worker";

struct Job(HANDLE);
// SAFETY: a job object handle is a process-wide kernel handle that any
// thread may use. `Job` owns it exclusively and closes it only in Drop.
unsafe impl Send for Job {}
// SAFETY: the only operations through `&Job` are TerminateJobObject and
// AssignProcessToJobObject, which Windows synchronises internally.
unsafe impl Sync for Job {}
impl Job {
    fn new() -> Result<Self> {
        // SAFETY: null attributes and name create an unnamed job with
        // default security, and a null result is checked. `job` takes
        // ownership straight away, so an early return closes the handle.
        // `info` is a zero-initialised plain-data struct (valid when zeroed)
        // that outlives the call, and its exact size is passed.
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(io::Error::last_os_error().into());
            }
            let job = Self(handle);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error().into());
            }
            Ok(job)
        }
    }
    fn terminate(&self) {
        // SAFETY: `self.0` is the open job handle this value owns; it is
        // closed only in Drop, which cannot run while `&self` is borrowed.
        unsafe {
            TerminateJobObject(self.0, 1);
        }
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: `Job::new` only builds a `Job` from a non-null handle it
        // owns, and this is the one place it is closed.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

struct Shared {
    disposing: AtomicBool,
    cancellation: AtomicU8,
    recovering: AtomicBool,
    finished: AtomicBool,
    response_ms: AtomicU64,
    check_ms: AtomicU64,
    owned: Mutex<Vec<String>>,
}

pub(super) struct Capture {
    driver: Driver,
    shared: Arc<Shared>,
    job: Arc<Job>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// Starts the worker and waits for it to report ready. Slow: the Shell
    /// can take seconds to create a UIAccess process, so this runs on the
    /// broker's start thread, never the main thread.
    pub fn start(driver: Driver, start: Request, cancel: &Cancel) -> Result<Self> {
        let Request {
            generation,
            mode,
            mappings,
            escape_ms,
        } = start;
        if driver
            .core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .worker_failed
        {
            bail!(wire::WORKER_FAILURE_MESSAGE);
        }
        let request = wire::Start {
            version: wire::VERSION,
            generation: generation.wrapping_sub(1),
            mode,
            mappings,
            escape_ms,
            parent_ms: driver.now(),
            // SAFETY: GetTickCount64 takes no arguments and cannot fail.
            sent_ticks: unsafe { GetTickCount64() },
        };
        let job =
            Arc::new(Job::new().context("Could not create the keyboard capture worker job.")?);
        {
            let job = job.clone();
            cancel.on_cancel(move || job.terminate());
        }
        // Through the Shell, so the worker gets UIAccess without elevation.
        let (child, pipes) = launch(&[ARGUMENT.into()], |process| {
            if cancel.is_cancelled() {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "Capture startup was cancelled.",
                ));
            }
            // SAFETY: `job` holds an open job handle for this whole closure,
            // and `process` is the worker's process handle, which `launch`
            // keeps open while it calls this.
            if unsafe { AssignProcessToJobObject(job.0, process) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        })
        .context("Could not start the keyboard capture worker.")?;
        // A cancel that landed before the worker joined the job could not
        // end it, so end it here.
        if cancel.is_cancelled() {
            job.terminate();
            let _ = child.wait();
            bail!("Capture startup was cancelled.");
        }
        let shared = Arc::new(Shared {
            disposing: AtomicBool::new(false),
            cancellation: AtomicU8::new(0),
            recovering: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            response_ms: AtomicU64::new(driver.now()),
            check_ms: AtomicU64::new(driver.now()),
            owned: Mutex::new(Vec::new()),
        });
        let (tx, rx) = mpsc::sync_channel(1);
        let running = shared.clone();
        let events = driver.clone();
        let contained = job.clone();
        let startup = cancel.clone();
        let thread = std::thread::Builder::new()
            .name("switchify-capture-worker-io".into())
            .spawn(move || {
                let mut rejected = false;
                let Pipes {
                    to_worker: mut input,
                    from_worker: mut output,
                } = pipes;
                let exchange = || -> Result<()> {
                    wire::write(&mut input, &request)?;
                    let initial: wire::Reply = wire::read(&mut output)?;
                    let snapshot = match initial {
                        wire::Reply::Ready(state) => state,
                        wire::Reply::Failed(error) => {
                            rejected = true;
                            bail!(error)
                        }
                    };
                    {
                        let mut core = events.core.lock().unwrap_or_else(|p| p.into_inner());
                        wire::ready(
                            &mut core,
                            &snapshot,
                            generation,
                            mode,
                            events.now(),
                            startup.is_cancelled(),
                        )?;
                    }
                    running.response_ms.store(events.now(), Release);
                    tx.send(Ok(()))
                        .map_err(|_| anyhow::anyhow!("Capture startup was cancelled."))?;
                    loop {
                        let heartbeat_ms = events
                            .core
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .last_heartbeat;
                        wire::write(
                            &mut input,
                            &wire::Poll {
                                generation,
                                heartbeat_ms,
                                cancellation: running.cancellation.load(Acquire),
                            },
                        )?;
                        let snapshot: wire::Snapshot = wire::read(&mut output)?;
                        {
                            let mut core = events.core.lock().unwrap_or_else(|p| p.into_inner());
                            running.recovering.store(snapshot.recovering, Release);
                            *running.owned.lock().unwrap_or_else(|p| p.into_inner()) =
                                snapshot.owned.clone();
                            wire::apply(
                                &mut core,
                                &snapshot,
                                generation,
                                running.cancellation.load(Acquire) != 0,
                            )?;
                        }
                        running.response_ms.store(events.now(), Release);
                        if snapshot.finished {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Ok(())
                };
                let mut exchange = exchange;
                let outcome = exchange();
                let healthy = outcome.is_ok();
                if let Err(error) = outcome {
                    let _ = tx.try_send(Err(error.to_string()));
                    if !rejected && !running.disposing.load(Acquire) && !startup.is_cancelled() {
                        wire::worker_failed(
                            &mut events.core.lock().unwrap_or_else(|p| p.into_inner()),
                        );
                    }
                }
                contained.terminate();
                let _ = child.wait();
                if healthy {
                    running
                        .owned
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .clear();
                    events
                        .core
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .physical
                        .clear();
                }
                running.recovering.store(false, Release);
                running.finished.store(true, Release);
            })?;
        let mut capture = Self {
            driver,
            shared,
            job,
            thread: Some(thread),
        };
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => Ok(capture),
            result => {
                capture.cancel();
                capture.job.terminate();
                if let Some(thread) = capture.thread.take() {
                    let _ = thread.join();
                }
                {
                    let mut core = capture
                        .driver
                        .core
                        .lock()
                        .unwrap_or_else(|p| p.into_inner());
                    wire::start_failed(&mut core, cancel.is_cancelled());
                }
                match result {
                    Ok(Err(error)) => bail!(error),
                    _ => bail!("Keyboard capture worker did not acknowledge startup."),
                }
            }
        }
    }
    pub fn check_health(&self) {
        if self.shared.finished.load(Acquire) {
            return;
        }
        let now = self.driver.now();
        let last_check = self.shared.check_ms.swap(now, AcqRel);
        match wire::worker_health(now, last_check, self.shared.response_ms.load(Acquire)) {
            wire::WorkerHealth::Healthy => {}
            wire::WorkerHealth::ParentStalled => {
                // Sleep or a system stall paused this process too. The worker
                // gets a full timeout from now before it counts as silent.
                let _ = self.shared.response_ms.fetch_max(now, AcqRel);
            }
            wire::WorkerHealth::Failed => {
                self.job.terminate();
                wire::worker_failed(
                    &mut self.driver.core.lock().unwrap_or_else(|p| p.into_inner()),
                );
            }
        }
    }
    pub fn cancel(&self) {
        self.shared.cancellation.store(2, Release);
    }
    pub fn cancel_for_recovery(&self) {
        let _ = self
            .shared
            .cancellation
            .compare_exchange(0, 1, AcqRel, Acquire);
    }
    pub fn recovering(&self) -> bool {
        self.shared.recovering.load(Acquire) && self.shared.cancellation.load(Acquire) < 2
    }
    pub fn held_keys(&self) -> Vec<String> {
        self.shared
            .owned
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
    /// One non-blocking check of a cancelled worker: finished, still
    /// finishing, or holding keys. The broker's start thread repeats it.
    pub fn shutdown_poll(&self) -> Result<bool> {
        self.check_health();
        let held = self.held_keys();
        if !held.is_empty() {
            bail!(
                "Release held keys before starting capture: {}.",
                held.iter()
                    .map(|k| super::keys::display_name(k))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        Ok(self.shared.finished.load(Acquire))
    }
}
impl Worker for Capture {
    fn check_health(&self) {
        Capture::check_health(self)
    }
    fn cancel(&self) {
        Capture::cancel(self)
    }
    fn cancel_for_recovery(&self) {
        Capture::cancel_for_recovery(self)
    }
    fn recovering(&self) -> bool {
        Capture::recovering(self)
    }
    fn held_keys(&self) -> Vec<String> {
        Capture::held_keys(self)
    }
    fn shutdown_poll(&self) -> Result<bool> {
        Capture::shutdown_poll(self)
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.shared.disposing.store(true, Release);
        self.cancel();
        self.job.terminate();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn snapshot(driver: &Driver, native: &windows::Capture) -> wire::Snapshot {
    let mut core = driver.core.lock().unwrap_or_else(|p| p.into_inner());
    wire::Snapshot {
        status: core.status,
        down: core.down.clone(),
        owned: native.held_keys(),
        native_lost: core.native_lost,
        recovering: native.recovering(),
        finished: native.finished(),
        events: core.events.drain(..).collect(),
    }
}

fn run(pipes: WorkerPipes) -> Result<()> {
    let WorkerPipes {
        mut input,
        mut output,
    } = pipes;
    let request: wire::Start = wire::read(&mut input)?;
    if request.version != wire::VERSION
        || !matches!(request.mode, Mode::Active | Mode::Learning)
        || request.mappings.len() > 128
        || request.escape_ms < 4000
    {
        bail!("Invalid keyboard capture worker configuration.");
    }
    // SAFETY: GetTickCount64 takes no arguments and cannot fail.
    let age_ms = wire::clock_age(request.parent_ms, request.sent_ticks, unsafe {
        GetTickCount64()
    })?;
    let started = Instant::now()
        .checked_sub(Duration::from_millis(age_ms))
        .context("Invalid capture clock origin.")?;
    let mut core = Core {
        mappings: request.mappings,
        escape_ms: request.escape_ms,
        ..Core::default()
    };
    core.status.generation = request.generation;
    let driver = Driver {
        core: Arc::new(Mutex::new(core)),
        started,
    };
    let native = match windows::Capture::start(driver.clone(), request.mode) {
        Ok(native) => native,
        Err(error) => {
            wire::write(&mut output, &wire::Reply::Failed(error.to_string()))?;
            return Ok(());
        }
    };
    wire::write(&mut output, &wire::Reply::Ready(snapshot(&driver, &native)))?;
    loop {
        let poll: wire::Poll = wire::read(&mut input)?;
        if poll.generation != request.generation.wrapping_add(1) || poll.cancellation > 2 {
            bail!("Invalid capture worker command.");
        }
        match poll.cancellation {
            1 => native.cancel_for_recovery(),
            2 => native.cancel(),
            _ => {}
        }
        driver
            .core
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .last_heartbeat = poll.heartbeat_ms.min(driver.now());
        let state = snapshot(&driver, &native);
        let finished = state.finished;
        wire::write(&mut output, &state)?;
        if finished {
            return Ok(());
        }
    }
}

pub(super) fn run_from_args() -> bool {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).map(|arg| arg.as_os_str()) != Some(std::ffi::OsStr::new(ARGUMENT)) {
        return false;
    }
    if let Some((2, Ok(pipes))) = connect_from_args(&args) {
        let _ = run(pipes);
    }
    true
}
