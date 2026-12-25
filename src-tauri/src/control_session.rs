//! Ends a phone's control session in one fixed order on every platform:
//! the session generation, scanning, repeats, dwell, input, then the
//! overlays. Transport teardown, which differs by platform, stays with each
//! platform's adapter.
use std::sync::atomic::{AtomicU64, Ordering};

use tauri::{AppHandle, Manager};

/// Counts control sessions so phone input that was queued before a session
/// ended can tell. [`end`] advances it before anything else, so input
/// holding an older value is refused: it must not inject, start a repeat or
/// arm dwell.
///
/// Only Windows needs this: it ends sessions on the Bluetooth subscription
/// thread while phone frames and repeat loops run elsewhere. macOS runs
/// frames, repeat ticks and session ends as main-thread tasks in the order
/// they arrived, so an end never falls between a frame's steps.
///
/// Limit: Windows reads the session number when its write callback runs,
/// not when the phone wrote. A last write from the old phone whose callback
/// only runs after the end is read as the new session and passes. Tying the
/// session to the phone that owns it would close that, as a follow-up.
/// The reverse also holds: a new phone's first write whose callback runs
/// before the subscription event that ends the old session carries the old
/// number, so its input is refused with [`SESSION_ENDED`]. Authentication
/// and pairing still run, and the phone's next write gets through.
pub(crate) struct Generation(AtomicU64);

pub(crate) const SESSION_ENDED: &str = "The control session has ended.";

impl Generation {
    pub(crate) const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    #[cfg_attr(
        not(target_os = "windows"),
        allow(
            dead_code,
            reason = "only the Windows runtime reads the current session"
        )
    )]
    pub(crate) fn current(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }

    pub(crate) fn advance(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }

    /// Fails once `session` has ended.
    #[cfg_attr(
        not(target_os = "windows"),
        allow(
            dead_code,
            reason = "only the Windows runtime checks a session before input"
        )
    )]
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
    #[cfg_attr(
        not(target_os = "windows"),
        allow(
            dead_code,
            reason = "only the Windows runtime starts repeats through the session"
        )
    )]
    pub(crate) fn start_if_current<T>(
        &self,
        session: u64,
        start: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        self.check(session)?;
        start()
    }

    /// Checks a repeat from `session` once it has started and its overlay
    /// is drawn. If the session ended meanwhile, `stop` stops the repeat if
    /// the end has not already, and `end_overlay` ends the cursor overlay
    /// session. Ending only the repeat is not enough: a late repeat overlay
    /// marks control active, and ending the repeat would redraw the pointer
    /// with no phone in control.
    #[cfg_attr(
        not(target_os = "windows"),
        allow(
            dead_code,
            reason = "only the Windows runtime keeps started repeats through the session"
        )
    )]
    pub(crate) fn keep_started_repeat(
        &self,
        session: u64,
        stop: impl FnOnce(),
        end_overlay: impl FnOnce(),
    ) -> Result<(), String> {
        let ended = self.check(session);
        if ended.is_err() {
            stop();
            end_overlay();
        }
        ended
    }

    /// Arms dwell for input from `session`, unless that session has ended.
    ///
    /// An end can land between the check and the arm, after its own dwell
    /// cancel. Because [`end`] advances the generation before it cancels
    /// dwell, checking again after arming catches that. `arm` returns the
    /// dwell it armed, if any, and `cancel` cancels only that one, so a
    /// dwell the next phone armed in the meantime keeps running.
    #[cfg_attr(
        not(target_os = "windows"),
        allow(
            dead_code,
            reason = "only the Windows runtime arms dwell through the session"
        )
    )]
    pub(crate) fn arm_dwell<A>(
        &self,
        session: u64,
        arm: impl FnOnce() -> Option<A>,
        cancel: impl FnOnce(A),
    ) {
        if self.check(session).is_err() {
            return;
        }
        let Some(armed) = arm() else {
            return;
        };
        if self.check(session).is_err() {
            cancel(armed);
        }
    }
}

/// Call after drawing cursor feedback for phone input, with the session
/// check made after the drawing. If the session has ended, its end may have
/// ended the overlay session before this drawing went out, so
/// `end_overlay` ends it again and nothing stays drawn with no phone in
/// control. Returns whether it did.
pub(crate) fn end_overlay_if_ended(
    session: Result<(), String>,
    end_overlay: impl FnOnce(),
) -> bool {
    let ended = session.is_err();
    if ended {
        end_overlay();
    }
    ended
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
#[cfg_attr(
    not(target_os = "windows"),
    allow(
        dead_code,
        reason = "only Windows keeps repeats and input in separate state"
    )
)]
pub(crate) struct With<R, I>(pub R, pub I);

impl<R: FnMut(), I: FnMut() -> Result<(), String>> Session for With<R, I> {
    fn stop_repeats(&mut self) {
        (self.0)();
    }
    fn release_input(&mut self) -> Result<(), String> {
        (self.1)()
    }
}

#[derive(Clone, Copy)]
pub(crate) enum EndReason {
    PhoneDisconnected,
    TransportReset,
}

/// Ends control and releases input. Only the phone's panel can remain
/// visible after a disconnect. Every step runs even when held input
/// could not be released; the release result is returned afterwards.
pub(crate) fn end(
    app: &AppHandle,
    reason: EndReason,
    session: &mut impl Session,
) -> Result<(), String> {
    run(&mut Steps {
        app,
        reason,
        session,
    })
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
    reason: EndReason,
    app: &'a AppHandle,
    session: &'a mut S,
}

impl<S: Session> Step for Steps<'_, S> {
    fn advance_generation(&mut self) {
        SESSION.advance();
    }
    fn cancel_scanning(&mut self) {
        crate::scanning_runtime::cancel(self.app, self.reason);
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

    /// A fake dwell controller: each arm gets a new generation, and a
    /// cancel clears the dwell only if it is still the one it names, as
    /// `DwellController::cancel_if` does.
    #[derive(Default)]
    struct Dwell {
        last: std::cell::Cell<u64>,
        armed: std::cell::Cell<Option<u64>>,
    }

    impl Dwell {
        fn arm(&self) -> Option<u64> {
            let generation = self.last.get() + 1;
            self.last.set(generation);
            self.armed.set(Some(generation));
            Some(generation)
        }

        fn cancel_if(&self, generation: u64) {
            if self.armed.get() == Some(generation) {
                self.armed.set(None);
            }
        }
    }

    #[test]
    fn a_frame_from_the_current_session_arms_dwell() {
        let sessions = Generation::new();
        let dwell = Dwell::default();
        let session = sessions.current();

        sessions.arm_dwell(session, || dwell.arm(), |armed| dwell.cancel_if(armed));

        assert_eq!(dwell.armed.get(), Some(1));
        assert_eq!(sessions.check(session), Ok(()));
    }

    #[test]
    fn dwell_is_not_armed_after_the_session_ended() {
        let sessions = Generation::new();
        let dwell = Dwell::default();
        let queued = sessions.current();
        sessions.advance();

        sessions.arm_dwell(queued, || dwell.arm(), |armed| dwell.cancel_if(armed));

        assert_eq!(dwell.armed.get(), None);
        assert_eq!(dwell.last.get(), 0);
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
                let armed = dwell.arm();
                // The end advances and cancels dwell before this arm lands.
                sessions.advance();
                armed
            },
            |armed| dwell.cancel_if(armed),
        );

        assert_eq!(dwell.armed.get(), None);
    }

    /// Runs `keep_started_repeat` with fake stop and overlay steps.
    fn keep(sessions: &Generation, session: u64) -> (Result<(), String>, Vec<&'static str>) {
        let calls = std::cell::RefCell::new(Vec::new());
        let result = sessions.keep_started_repeat(
            session,
            || calls.borrow_mut().push("stop"),
            || calls.borrow_mut().push("end_overlay"),
        );
        (result, calls.into_inner())
    }

    #[test]
    fn feedback_drawn_for_the_current_session_stays() {
        let sessions = Generation::new();
        let session = sessions.current();
        let mut ended = 0;

        assert!(!end_overlay_if_ended(sessions.check(session), || ended += 1));
        assert_eq!(ended, 0);
    }

    #[test]
    fn feedback_drawn_after_the_end_is_taken_down() {
        let sessions = Generation::new();
        let session = sessions.current();
        let mut ended = 0;
        // The end lands, and sends its overlay end, while the frame draws.
        sessions.advance();

        assert!(end_overlay_if_ended(sessions.check(session), || ended += 1));
        assert_eq!(ended, 1);
    }

    #[test]
    fn a_started_repeat_from_the_current_session_keeps_running() {
        let sessions = Generation::new();
        let session = sessions.current();
        let (result, calls) = keep(&sessions, session);
        assert_eq!(result, Ok(()));
        assert!(calls.is_empty());
    }

    #[test]
    fn a_repeat_started_as_the_session_ended_is_stopped_and_its_overlay_ended() {
        let sessions = Generation::new();
        let session = sessions.current();
        // The end advanced, whether or not it has reached its repeat stop
        // or its overlay end yet.
        sessions.advance();
        let (result, calls) = keep(&sessions, session);
        assert_eq!(result, Err(SESSION_ENDED.to_string()));
        assert_eq!(calls, ["stop", "end_overlay"]);
    }

    #[test]
    fn a_late_cancel_leaves_the_next_phones_dwell_running() {
        let sessions = Generation::new();
        let dwell = Dwell::default();
        let session = sessions.current();

        sessions.arm_dwell(
            session,
            || {
                let stale = dwell.arm();
                // The session ends, and the next phone moves and arms dwell,
                // before the stale arm's re-check runs.
                sessions.advance();
                let next = sessions.current();
                sessions.arm_dwell(next, || dwell.arm(), |armed| dwell.cancel_if(armed));
                stale
            },
            |armed| dwell.cancel_if(armed),
        );

        assert_eq!(dwell.armed.get(), Some(2));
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
