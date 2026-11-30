//! Ends a phone's control session in one fixed order on every platform:
//! the session generation, scanning, repeats, dwell, input, then the
//! overlays. Transport teardown, which differs by platform, stays with each
//! platform's adapter.
use std::sync::atomic::{AtomicU64, Ordering};

use tauri::{AppHandle, Manager};

/// Counts control sessions so phone input that was queued before a session
/// ended can tell. [`end`] advances it before anything else, so input
/// holding an older value must not start a repeat or arm dwell.
///
/// Only Windows needs this: it ends sessions on the Bluetooth subscription
/// thread while phone frames and repeat loops run elsewhere. macOS runs
/// frames, repeat ticks and session ends as main-thread tasks in the order
/// they arrived, so an end never falls between a frame's steps.
pub(crate) struct Generation(AtomicU64);

pub(crate) const SESSION_ENDED: &str = "The control session has ended.";

impl Generation {
    pub(crate) const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(crate) fn current(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }

    pub(crate) fn advance(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    /// Fails once `session` has ended.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(crate) fn check(&self, session: u64) -> Result<(), String> {
        if self.current() == session {
            Ok(())
        } else {
            Err(SESSION_ENDED.into())
        }
    }

    /// Runs `start` for input from `session`, unless that session has ended.
    /// Call it under the lock the session end takes to stop repeats, so the
    /// start either comes before that stop or is refused.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(crate) fn start_if_current<T>(
        &self,
        session: u64,
        start: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        self.check(session)?;
        start()
    }

    /// Arms dwell for input from `session`, unless that session has ended.
    ///
    /// An end can land between the check and the arm, after its own dwell
    /// cancel. Because [`end`] advances the generation before it cancels
    /// dwell, checking again after arming catches that and cancels.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(crate) fn arm_dwell(&self, session: u64, arm: impl FnOnce(), cancel: impl FnOnce()) {
        if self.check(session).is_err() {
            return;
        }
        arm();
        if self.check(session).is_err() {
            cancel();
        }
    }
}

/// The generation of the phone's control session. Every [`end`] advances it.
pub(crate) static SESSION: Generation = Generation::new();

/// The parts of ending a session that each platform does its own way.
pub(crate) trait Session {
    fn stop_repeats(&mut self);
    /// Releases held keys, buttons and drags, and ends the input session.
    /// Returns whether held input was released.
    fn release_input(&mut self) -> Result<(), String>;
}

/// A session given as two closures, for a platform whose repeats and
/// input do not share state, such as Windows.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) struct With<R, I>(pub R, pub I);

impl<R: FnMut(), I: FnMut() -> Result<(), String>> Session for With<R, I> {
    fn stop_repeats(&mut self) {
        (self.0)();
    }
    fn release_input(&mut self) -> Result<(), String> {
        (self.1)()
    }
}

/// Ends the control session: nothing can send input once it returns, and
/// nothing is left held or drawn. Every step runs even when held input
/// could not be released; the release result is returned afterwards.
pub(crate) fn end(app: &AppHandle, session: &mut impl Session) -> Result<(), String> {
    run(&mut Steps { app, session })
}

trait Step {
    fn advance_generation(&mut self);
    fn cancel_scanning(&mut self);
    fn stop_repeats(&mut self);
    fn cancel_dwell(&mut self);
    fn release_input(&mut self) -> Result<(), String>;
    fn end_overlays(&mut self);
}

/// The order itself. The generation moves on first, so queued phone input
/// stops starting repeats or arming dwell. Scanning stops next. Repeats stop
/// before dwell is cancelled, because a repeat that ends at a screen edge
/// arms dwell; cancelling dwell afterwards clears any arm a repeat made.
/// None of these can start new input while it is released. Overlays end
/// last, once nothing is held. A failed release does not skip the overlays.
fn run(step: &mut impl Step) -> Result<(), String> {
    step.advance_generation();
    step.cancel_scanning();
    step.stop_repeats();
    step.cancel_dwell();
    let release = step.release_input();
    step.end_overlays();
    release
}

struct Steps<'a, S> {
    app: &'a AppHandle,
    session: &'a mut S,
}

impl<S: Session> Step for Steps<'_, S> {
    fn advance_generation(&mut self) {
        SESSION.advance();
    }
    fn cancel_scanning(&mut self) {
        crate::scanning_runtime::cancel(self.app);
    }
    fn cancel_dwell(&mut self) {
        if let Some(dwell) = self.app.try_state::<crate::dwell::DwellController>() {
            dwell.cancel(self.app);
        }
    }
    fn stop_repeats(&mut self) {
        self.session.stop_repeats();
    }
    fn release_input(&mut self) -> Result<(), String> {
        self.session.release_input()
    }
    fn end_overlays(&mut self) {
        if let Some(overlay) = self.app.try_state::<crate::overlay::CursorOverlay>() {
            overlay.end_session();
        }
        if let Some(overlay) = self
            .app
            .try_state::<crate::modifier_overlay::ModifierOverlay>()
        {
            overlay.end_session();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Record {
        steps: Vec<&'static str>,
        release_fails: bool,
    }

    impl Step for Record {
        fn advance_generation(&mut self) {
            self.steps.push("generation");
        }
        fn cancel_scanning(&mut self) {
            self.steps.push("scanning");
        }
        fn cancel_dwell(&mut self) {
            self.steps.push("dwell");
        }
        fn stop_repeats(&mut self) {
            self.steps.push("repeats");
        }
        fn release_input(&mut self) -> Result<(), String> {
            self.steps.push("input");
            if self.release_fails {
                Err("key stuck".into())
            } else {
                Ok(())
            }
        }
        fn end_overlays(&mut self) {
            self.steps.push("overlays");
        }
    }

    #[test]
    fn a_session_always_ends_in_the_same_order() {
        let mut record = Record::default();
        assert_eq!(run(&mut record), Ok(()));
        assert_eq!(
            record.steps,
            [
                "generation",
                "scanning",
                "repeats",
                "dwell",
                "input",
                "overlays"
            ]
        );
    }

    #[test]
    fn a_failed_release_still_ends_the_overlays_and_is_returned() {
        let mut record = Record {
            release_fails: true,
            ..Record::default()
        };
        assert_eq!(run(&mut record), Err("key stuck".to_string()));
        assert_eq!(
            record.steps,
            [
                "generation",
                "scanning",
                "repeats",
                "dwell",
                "input",
                "overlays"
            ]
        );
    }

    /// A fake dwell controller that records arms and cancels.
    #[derive(Default)]
    struct Dwell {
        calls: std::cell::RefCell<Vec<&'static str>>,
    }

    #[test]
    fn a_frame_from_the_current_session_arms_dwell() {
        let sessions = Generation::new();
        let dwell = Dwell::default();
        let session = sessions.current();

        sessions.arm_dwell(
            session,
            || dwell.calls.borrow_mut().push("arm"),
            || dwell.calls.borrow_mut().push("cancel"),
        );

        assert_eq!(*dwell.calls.borrow(), ["arm"]);
        assert_eq!(sessions.check(session), Ok(()));
    }

    #[test]
    fn dwell_is_not_armed_after_the_session_ended() {
        let sessions = Generation::new();
        let dwell = Dwell::default();
        let queued = sessions.current();
        sessions.advance();

        sessions.arm_dwell(
            queued,
            || dwell.calls.borrow_mut().push("arm"),
            || dwell.calls.borrow_mut().push("cancel"),
        );

        assert!(dwell.calls.borrow().is_empty());
        assert_eq!(sessions.check(queued), Err(SESSION_ENDED.to_string()));
    }

    #[test]
    fn an_end_between_the_check_and_the_arm_cancels_that_arm() {
        let sessions = Generation::new();
        let dwell = Dwell::default();
        let session = sessions.current();

        sessions.arm_dwell(
            session,
            || {
                dwell.calls.borrow_mut().push("arm");
                // The end advances and cancels dwell before this arm lands.
                sessions.advance();
            },
            || dwell.calls.borrow_mut().push("cancel"),
        );

        assert_eq!(*dwell.calls.borrow(), ["arm", "cancel"]);
    }

    #[test]
    fn an_ended_session_refuses_a_queued_start() {
        let sessions = Generation::new();
        let queued = sessions.current();
        sessions.advance();
        let mut started = false;

        let result = sessions.start_if_current(queued, || {
            started = true;
            Ok(())
        });

        assert_eq!(result, Err(SESSION_ENDED.to_string()));
        assert!(!started);
    }

    #[test]
    fn the_first_closure_stops_repeats_and_the_second_releases_input() {
        let calls = std::cell::RefCell::new(Vec::new());
        let mut session = With(
            || calls.borrow_mut().push("repeats"),
            || {
                calls.borrow_mut().push("input");
                Err("key stuck".to_string())
            },
        );
        assert_eq!(session.release_input(), Err("key stuck".to_string()));
        assert_eq!(*calls.borrow(), ["input"]);
        session.stop_repeats();
        assert_eq!(*calls.borrow(), ["input", "repeats"]);
    }
}
