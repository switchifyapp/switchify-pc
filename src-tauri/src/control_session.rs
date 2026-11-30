//! Ends a phone's control session in one fixed order on every platform:
//! scanning, dwell, repeats, input, then the overlays. Transport teardown,
//! which differs by platform, stays with each platform's adapter.
use tauri::{AppHandle, Manager};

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
    fn cancel_scanning(&mut self);
    fn cancel_dwell(&mut self);
    fn stop_repeats(&mut self);
    fn release_input(&mut self) -> Result<(), String>;
    fn end_overlays(&mut self);
}

/// The order itself. Scanning and dwell stop first so neither starts new
/// input while it is released; overlays end last, once nothing is held.
/// A failed release does not skip the overlays.
fn run(step: &mut impl Step) -> Result<(), String> {
    step.cancel_scanning();
    step.cancel_dwell();
    step.stop_repeats();
    let release = step.release_input();
    step.end_overlays();
    release
}

struct Steps<'a, S> {
    app: &'a AppHandle,
    session: &'a mut S,
}

impl<S: Session> Step for Steps<'_, S> {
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
            ["scanning", "dwell", "repeats", "input", "overlays"]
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
            ["scanning", "dwell", "repeats", "input", "overlays"]
        );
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
