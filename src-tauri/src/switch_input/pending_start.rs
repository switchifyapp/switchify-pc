//! Runs a slow capture start on its own thread, so the thread that asked for
//! it (the main thread, for scanning) never waits for the worker process.
use std::sync::{
    atomic::{AtomicBool, Ordering::SeqCst},
    Arc, Mutex,
};

type Hook = Box<dyn FnOnce() + Send>;

#[derive(Default)]
struct CancelState {
    cancelled: AtomicBool,
    hooks: Mutex<Vec<Hook>>,
}

/// Shared between a pending start and the thread running it. Cancelling sets
/// the flag first and then runs the hooks, so code that sees the worker die
/// can tell a cancel from a failure.
#[derive(Clone, Default)]
pub(super) struct Cancel(Arc<CancelState>);

impl Cancel {
    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(SeqCst)
    }
    /// Runs `hook` when the start is cancelled, or now if it already was.
    pub fn on_cancel(&self, hook: impl FnOnce() + Send + 'static) {
        let mut hooks = self.0.hooks.lock().unwrap_or_else(|p| p.into_inner());
        if self.is_cancelled() {
            drop(hooks);
            hook();
            return;
        }
        hooks.push(Box::new(hook));
    }
    /// Runs `action` unless the start is cancelled, as one step against
    /// `cancel`: a cancel either finds `action` done or stops it running.
    #[cfg(test)]
    pub fn unless_cancelled(&self, action: impl FnOnce()) {
        let _hooks = self.0.hooks.lock().unwrap_or_else(|p| p.into_inner());
        if !self.is_cancelled() {
            action();
        }
    }
    /// The start finished and its result was taken: drop the hooks unrun.
    fn disarm(&self) {
        let hooks = std::mem::take(&mut *self.0.hooks.lock().unwrap_or_else(|p| p.into_inner()));
        drop(hooks);
    }
    pub fn cancel(&self) {
        let hooks = {
            let mut hooks = self.0.hooks.lock().unwrap_or_else(|p| p.into_inner());
            self.0.cancelled.store(true, SeqCst);
            std::mem::take(&mut *hooks)
        };
        for hook in hooks {
            hook();
        }
    }
}

enum Slot<T> {
    Running,
    Done(Result<T, String>),
    Taken,
}

/// A start in progress. Dropping it cancels the start: its hooks end the
/// worker at once, and a result that arrives later is dropped off the
/// caller's thread.
pub(super) struct PendingStart<T: Send + 'static> {
    cancel: Cancel,
    slot: Arc<Mutex<Slot<T>>>,
    /// Its result was taken, so the start is over and must not be cancelled.
    taken: bool,
}

impl<T: Send + 'static> PendingStart<T> {
    pub fn spawn(
        start: impl FnOnce(&Cancel) -> anyhow::Result<T> + Send + 'static,
    ) -> anyhow::Result<Self> {
        let cancel = Cancel::default();
        let slot = Arc::new(Mutex::new(Slot::Running));
        let (thread_cancel, thread_slot) = (cancel.clone(), slot.clone());
        std::thread::Builder::new()
            .name("switchify-capture-start".into())
            .spawn(move || {
                let result = start(&thread_cancel).map_err(|e| e.to_string());
                let mut slot = thread_slot.lock().unwrap_or_else(|p| p.into_inner());
                if thread_cancel.is_cancelled() {
                    drop(slot);
                    // Ends a worker that started after the cancel, here.
                    drop(result);
                } else {
                    *slot = Slot::Done(result);
                }
            })?;
        Ok(Self {
            cancel,
            slot,
            taken: false,
        })
    }
    /// The start's result once it has finished. Never waits.
    pub fn poll(&mut self) -> Option<Result<T, String>> {
        let mut slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
        match std::mem::replace(&mut *slot, Slot::Taken) {
            Slot::Done(result) => {
                self.taken = true;
                // The worker now belongs to whoever took it; a later drop of
                // this handle must not end it.
                self.cancel.disarm();
                Some(result)
            }
            other => {
                *slot = other;
                None
            }
        }
    }
}

impl<T: Send + 'static> Drop for PendingStart<T> {
    fn drop(&mut self) {
        if self.taken {
            return;
        }
        self.cancel.cancel();
        let leftover = {
            let mut slot = self.slot.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::replace(&mut *slot, Slot::Taken)
        };
        if let Slot::Done(Ok(value)) = leftover {
            // Its hooks already ended the worker; joining its threads can
            // still take a moment, so do it away from the caller.
            let _ = std::thread::Builder::new()
                .name("switchify-capture-discard".into())
                .spawn(move || drop(value));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{atomic::AtomicUsize, mpsc},
        time::{Duration, Instant},
    };

    struct Worker(Arc<AtomicUsize>);
    impl Drop for Worker {
        fn drop(&mut self) {
            self.0.fetch_add(1, SeqCst);
        }
    }

    fn wait_until(mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < deadline, "timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn a_slow_start_never_blocks_spawn_or_poll() {
        let (release, gate) = mpsc::channel::<()>();
        let started = Instant::now();
        let mut pending = PendingStart::spawn(move |_| {
            let _ = gate.recv_timeout(Duration::from_secs(10));
            Ok(7)
        })
        .unwrap();
        for _ in 0..100 {
            assert!(pending.poll().is_none());
        }
        assert!(started.elapsed() < Duration::from_secs(2));
        release.send(()).unwrap();
        let mut result = None;
        wait_until(|| {
            result = pending.poll();
            result.is_some()
        });
        assert_eq!(result.unwrap().unwrap(), 7);
        // Taken once.
        assert!(pending.poll().is_none());
    }

    #[test]
    fn a_failure_keeps_its_message() {
        let mut pending =
            PendingStart::<()>::spawn(|_| anyhow::bail!("Could not start the worker.")).unwrap();
        let mut result = None;
        wait_until(|| {
            result = pending.poll();
            result.is_some()
        });
        assert_eq!(result.unwrap().unwrap_err(), "Could not start the worker.");
    }

    #[test]
    fn dropping_a_pending_start_cancels_it_at_once_and_ends_a_late_worker() {
        let ended = Arc::new(AtomicUsize::new(0));
        let hooked = Arc::new(AtomicUsize::new(0));
        let (release, gate) = mpsc::channel::<()>();
        let (registered, on_registered) = mpsc::channel::<()>();
        let (seen, saw_cancel) = mpsc::channel::<bool>();
        let worker_ended = ended.clone();
        let hook_ran = hooked.clone();
        let pending = PendingStart::spawn(move |cancel| {
            let hook_ran = hook_ran.clone();
            cancel.on_cancel(move || {
                hook_ran.fetch_add(1, SeqCst);
            });
            registered.send(()).unwrap();
            let _ = gate.recv_timeout(Duration::from_secs(10));
            seen.send(cancel.is_cancelled()).unwrap();
            Ok(Worker(worker_ended))
        })
        .unwrap();
        on_registered.recv().unwrap();
        let dropped = Instant::now();
        drop(pending);
        assert!(dropped.elapsed() < Duration::from_secs(2));
        // The hook (which ends the real worker's job) ran during the drop.
        assert_eq!(hooked.load(SeqCst), 1);
        release.send(()).unwrap();
        assert!(saw_cancel.recv().unwrap());
        wait_until(|| ended.load(SeqCst) == 1);
    }

    #[test]
    fn a_result_waiting_when_cancelled_is_ended_off_the_caller() {
        let ended = Arc::new(AtomicUsize::new(0));
        let worker_ended = ended.clone();
        let pending = PendingStart::spawn(move |_| Ok(Worker(worker_ended))).unwrap();
        wait_until(|| matches!(*pending.slot.lock().unwrap(), Slot::Done(_)));
        drop(pending);
        wait_until(|| ended.load(SeqCst) == 1);
    }

    #[test]
    fn a_taken_result_is_not_cancelled_by_a_later_drop() {
        let ended = Arc::new(AtomicUsize::new(0));
        let hooked = Arc::new(AtomicUsize::new(0));
        let (worker_ended, hook_ran) = (ended.clone(), hooked.clone());
        let mut pending = PendingStart::spawn(move |cancel| {
            cancel.on_cancel(move || {
                hook_ran.fetch_add(1, SeqCst);
            });
            Ok(Worker(worker_ended))
        })
        .unwrap();
        let mut worker = None;
        wait_until(|| {
            worker = pending.poll();
            worker.is_some()
        });
        drop(pending);
        std::thread::sleep(Duration::from_millis(20));
        // The worker now belongs to whoever took it: not ended, not killed.
        assert_eq!(hooked.load(SeqCst), 0);
        assert_eq!(ended.load(SeqCst), 0);
        drop(worker);
        assert_eq!(ended.load(SeqCst), 1);
    }

    #[test]
    fn a_hook_registered_after_cancel_runs_immediately() {
        let cancel = Cancel::default();
        cancel.cancel();
        let ran = Arc::new(AtomicBool::new(false));
        let flag = ran.clone();
        cancel.on_cancel(move || flag.store(true, SeqCst));
        assert!(ran.load(SeqCst));
        assert!(cancel.is_cancelled());
    }

    #[test]
    fn unless_cancelled_runs_only_before_a_cancel() {
        let cancel = Cancel::default();
        let runs = AtomicUsize::new(0);
        cancel.unless_cancelled(|| {
            runs.fetch_add(1, SeqCst);
        });
        cancel.cancel();
        cancel.unless_cancelled(|| {
            runs.fetch_add(1, SeqCst);
        });
        assert_eq!(runs.load(SeqCst), 1);
    }

    #[test]
    fn cancel_runs_each_hook_once() {
        let cancel = Cancel::default();
        let count = Arc::new(AtomicUsize::new(0));
        for _ in 0..3 {
            let count = count.clone();
            cancel.on_cancel(move || {
                count.fetch_add(1, SeqCst);
            });
        }
        cancel.cancel();
        cancel.cancel();
        assert_eq!(count.load(SeqCst), 3);
    }

    #[test]
    fn racing_cancel_against_completion_always_ends_the_worker_exactly_once() {
        for round in 0..500 {
            let ended = Arc::new(AtomicUsize::new(0));
            let worker_ended = ended.clone();
            let mut pending = PendingStart::spawn(move |_| {
                if round % 3 == 0 {
                    std::thread::yield_now();
                }
                Ok(Worker(worker_ended))
            })
            .unwrap();
            if round % 2 == 0 {
                std::thread::yield_now();
            }
            let taken = pending.poll();
            drop(pending);
            drop(taken);
            wait_until(|| ended.load(SeqCst) == 1);
            std::thread::sleep(Duration::from_millis(1));
            assert_eq!(ended.load(SeqCst), 1, "round {round}");
        }
    }
}
