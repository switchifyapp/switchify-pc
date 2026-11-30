//! Shared handling for remote desktop commands from a paired phone.
//!
//! The macOS and Windows runtimes keep input in different places and check
//! permissions differently, but the order of work for a desktop command is the
//! same on both. That order lives here, and each runtime supplies its
//! platform-specific steps through [`DesktopHost`].

use enigo::Enigo;
use tauri::{AppHandle, Manager};

use crate::display_navigation::{self, NavigationError};
use crate::dwell::DwellController;
use crate::input::{
    execute_desktop_command, DesktopCommandOutcome, DesktopInput, MobileTypingRoute,
    PointerFeedback,
};
use crate::overlay::CursorOverlay;
use crate::protocol::{switch_profile_catalog_response, DesktopCommand};
use crate::state::{AppModel, AppSettings, SharedModel};

/// The platform-specific steps a runtime provides to [`dispatch`].
///
/// Host methods may lock the runtime's own state. [`dispatch`] never calls a
/// host method from inside a [`DesktopHost::with_input`] closure, and never
/// holds the shared model lock across a host call.
pub trait DesktopHost {
    fn app(&self) -> &AppHandle;
    fn shared(&self) -> &SharedModel;
    fn settings(&self) -> AppSettings;
    fn stop_repeats(&mut self);
    /// Releases held input before a switch session starts.
    fn release_input(&mut self) -> Result<(), String>;
    /// Ends the phone's control session through
    /// [`crate::control_session::end`]. Every cleanup step runs even when
    /// held input could not be released; the result says whether it was.
    fn end_session(&mut self) -> Result<(), String>;
    /// Starts the repeat a `mouse.repeat.start` command asks for.
    fn start_repeat(&mut self, command: &DesktopCommand) -> Result<(), String>;
    /// Stops the phone's repeat for `mouse.repeat.stop`.
    fn stop_repeat(&mut self, command: &DesktopCommand) -> Result<(), String>;
    /// Arms dwell after phone input, unless the phone's control session has
    /// already ended.
    fn arm_dwell(&mut self);
    fn move_to_display(&mut self, direction: &str) -> Result<PointerFeedback, NavigationError>;
    /// Runs `operation` against the desktop input, or fails with the
    /// platform's message when input is not available.
    fn with_input<T>(
        &mut self,
        operation: impl FnOnce(&mut DesktopInput<Enigo>) -> Result<T, String>,
    ) -> Result<T, String>;
    /// Fails once the control session this command was queued in has
    /// ended. Only Windows can end a session while a command waits; see
    /// [`crate::control_session::Generation`].
    fn check_session(&self) -> Result<(), String> {
        Ok(())
    }
}

/// What [`dispatch`] produced for one command.
pub struct Dispatched {
    /// The reply to send to the phone, if any.
    pub response: Option<String>,
    /// Whether the command ran. Set only when the command reached a repeat,
    /// the disconnect's session end, input execution or display navigation,
    /// not for routed or early-handled ones. Both platforms record it as
    /// activity.
    pub outcome: Option<Result<(), String>>,
}

impl Dispatched {
    fn reply(response: Option<String>) -> Self {
        Self {
            response,
            outcome: None,
        }
    }
}

/// Commands that end any dwell countdown before they run.
fn cancels_dwell(command_type: &str) -> bool {
    matches!(
        command_type,
        "mouse.scroll"
            | "mouse.dragStart"
            | "mouse.dragEnd"
            | "mouse.click"
            | "mouse.doubleClick"
            | "mouse.rightClick"
            | "switch.session.start"
    )
}

/// Commands that end the phone's control session through
/// [`DesktopHost::end_session`] instead of running as input.
fn ends_session(command_type: &str) -> bool {
    command_type == "connection.disconnecting"
}

/// The reply for `command` once its control session has ended: an
/// `input_failed` error, except for a disconnect, which is answered as done
/// because that session is already over. Neither runs anything.
pub(crate) fn ended_session_reply(
    model: &crate::state::ModelData,
    command: &DesktopCommand,
    error: &str,
) -> Option<String> {
    let result = if ends_session(&command.command_type) {
        Ok(())
    } else {
        Err(("input_failed", error))
    };
    model
        .engine
        .complete_desktop_command_with_error(command, result)
}

/// The phone is leaving: end its control session in the shared order, then
/// answer it as before, with an error only if held input stayed held.
fn end_session<H: DesktopHost>(host: &mut H, command: &DesktopCommand) -> Dispatched {
    let result = host.end_session();
    let response = complete(
        host.shared(),
        command,
        result
            .as_ref()
            .map(|_| ())
            .map_err(|error| ("input_failed", error.as_str())),
    );
    Dispatched {
        response,
        outcome: Some(result),
    }
}

pub fn dispatch<H: DesktopHost>(host: &mut H, command: DesktopCommand) -> Dispatched {
    // Before anything that stops repeats, cancels dwell or starts scanning,
    // so a command from an ended session cannot touch the next phone's.
    if let Err(error) = host.check_session() {
        let model = host
            .shared()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        return Dispatched::reply(ended_session_reply(&model, &command, &error));
    }
    let app = host.app().clone();
    if command.command_type == "switch.session.start" {
        host.stop_repeats();
        if let Err(error) = host.release_input() {
            return Dispatched::reply(complete(
                host.shared(),
                &command,
                Err(("input_failed", error.as_str())),
            ));
        }
    }
    if let Some(result) = crate::remote_scan::route(
        &app,
        &command.device_id,
        &command.command_type,
        &command.payload,
        || host.check_session(),
    ) {
        return Dispatched::reply(complete(
            host.shared(),
            &command,
            result
                .as_ref()
                .map(|_| ())
                .map_err(|e| ("input_failed", e.as_str())),
        ));
    }
    if ends_session(&command.command_type) {
        return end_session(host, &command);
    }
    if matches!(
        command.command_type.as_str(),
        "mouse.repeat.start" | "mouse.repeat.stop"
    ) {
        let result = if command.command_type == "mouse.repeat.start" {
            host.start_repeat(&command)
        } else {
            host.stop_repeat(&command)
        };
        let response = complete(
            host.shared(),
            &command,
            result
                .as_ref()
                .map(|_| ())
                .map_err(|error| ("input_failed", error.as_str())),
        );
        return Dispatched {
            response,
            outcome: Some(result),
        };
    }
    if cancels_dwell(&command.command_type) {
        app.state::<DwellController>().cancel(&app);
    }
    let typing_route = MobileTypingRoute::for_command(&command.command_type);
    let profiles = host
        .shared()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .profiles
        .clone();
    if command.command_type == "switch.profile.list" {
        host.stop_repeats();
        return Dispatched::reply(Some(crate::remote_scan::catalog(
            &app,
            &command.payload,
            switch_profile_catalog_response(&command.id, &profiles),
        )));
    }
    let moves_display = command.command_type == "pointer.display.move";
    let (result, error_code) = if moves_display {
        let direction = command.payload["direction"].as_str().unwrap_or_default();
        match display_navigation::run_navigation_command(
            host,
            direction,
            |host| host.stop_repeats(),
            |host, direction| host.move_to_display(direction),
            |host, feedback| {
                let settings = host.settings();
                let overlay = host.app().state::<CursorOverlay>();
                overlay.show(feedback, settings);
                crate::control_session::end_overlay_if_ended(host.check_session(), || {
                    overlay.end_session()
                });
            },
        ) {
            Ok(feedback) => (
                Ok(DesktopCommandOutcome {
                    pointer_feedback: Some(feedback),
                    typing_injected: false,
                }),
                "input_failed",
            ),
            Err(error) => (Err(error.message), error.code),
        }
    } else {
        if typing_route.is_eligible() {
            typing_route.prepare(
                || app.state::<DwellController>().cancel(&app),
                || host.stop_repeats(),
            );
        } else {
            host.stop_repeats();
        }
        let model = app.state::<AppModel>();
        (
            host.with_input(|input| {
                execute_desktop_command(
                    input,
                    &model,
                    &command.device_id,
                    &command.command_type,
                    &command.payload,
                    &profiles,
                )
            }),
            "input_failed",
        )
    };
    if !moves_display {
        if let Ok(outcome) = &result {
            let settings = host.settings();
            let overlay = app.state::<CursorOverlay>();
            typing_route.finish(outcome.typing_injected, || overlay.hide_for_typing());
            if !outcome.typing_injected {
                if let Some(feedback) = &outcome.pointer_feedback {
                    overlay.show(*feedback, settings);
                } else {
                    overlay.mark_control_active(settings);
                }
            }
            // Also after a late `hide_for_typing`, so its typing suppression
            // does not carry into the next phone's session.
            crate::control_session::end_overlay_if_ended(host.check_session(), || {
                overlay.end_session()
            });
        }
    }
    if moves_display && result.is_ok() {
        host.arm_dwell();
    }
    let response = complete(
        host.shared(),
        &command,
        result
            .as_ref()
            .map(|_| ())
            .map_err(|error| (error_code, error.as_str())),
    );
    Dispatched {
        response,
        outcome: Some(result.map(|_| ())),
    }
}

fn complete(
    shared: &SharedModel,
    command: &DesktopCommand,
    result: Result<(), (&str, &str)>,
) -> Option<String> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .engine
        .complete_desktop_command_with_error(command, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ResponseMode;
    use crate::state::AppModel;
    use crate::storage::AppStorage;

    /// Records which host steps the dispatcher asks for. Anything a
    /// disconnect must not touch panics.
    struct FakeHost {
        shared: SharedModel,
        root: std::path::PathBuf,
        release: Result<(), String>,
        calls: Vec<&'static str>,
        session_ended: bool,
    }

    impl FakeHost {
        fn new(release: Result<(), String>) -> Self {
            let root =
                std::env::temp_dir().join(format!("switchify-dispatch-{}", uuid::Uuid::new_v4()));
            let model = AppModel::with_storage_for_test(AppStorage::at(root.join("state.json")));
            Self {
                shared: model.shared.clone(),
                root,
                release,
                calls: Vec::new(),
                session_ended: false,
            }
        }
    }

    impl Drop for FakeHost {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn parsed(response: Option<String>) -> serde_json::Value {
        serde_json::from_str(&response.expect("the phone gets a reply")).unwrap()
    }

    impl DesktopHost for FakeHost {
        fn app(&self) -> &AppHandle {
            unreachable!("a disconnect does not need the app")
        }
        fn shared(&self) -> &SharedModel {
            &self.shared
        }
        fn settings(&self) -> AppSettings {
            unreachable!("a disconnect does not read settings")
        }
        fn stop_repeats(&mut self) {
            self.calls.push("stop_repeats");
        }
        fn release_input(&mut self) -> Result<(), String> {
            self.calls.push("release_input");
            Ok(())
        }
        fn end_session(&mut self) -> Result<(), String> {
            self.calls.push("end_session");
            self.release.clone()
        }
        fn start_repeat(&mut self, _: &DesktopCommand) -> Result<(), String> {
            unreachable!("a disconnect does not start a repeat")
        }
        fn stop_repeat(&mut self, _: &DesktopCommand) -> Result<(), String> {
            unreachable!("a disconnect does not stop one repeat")
        }
        fn arm_dwell(&mut self) {
            unreachable!("a disconnect does not arm dwell")
        }
        fn move_to_display(&mut self, _: &str) -> Result<PointerFeedback, NavigationError> {
            unreachable!("a disconnect does not move the pointer")
        }
        fn with_input<T>(
            &mut self,
            _: impl FnOnce(&mut DesktopInput<Enigo>) -> Result<T, String>,
        ) -> Result<T, String> {
            unreachable!("a disconnect does not run input in an order of its own")
        }
        fn check_session(&self) -> Result<(), String> {
            if self.session_ended {
                Err(crate::control_session::SESSION_ENDED.into())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn a_disconnect_from_an_ended_session_is_acked_without_ending_the_next_one() {
        let mut host = FakeHost::new(Ok(()));
        host.session_ended = true;

        let dispatched = dispatch(&mut host, disconnecting());

        assert!(host.calls.is_empty());
        assert_eq!(dispatched.outcome, None);
        assert_eq!(
            parsed(dispatched.response),
            serde_json::json!({
                "version": 1,
                "id": "request-1",
                "type": "ack",
                "ok": true,
                "error": null
            })
        );
    }

    #[test]
    fn a_command_from_an_ended_session_touches_nothing_and_is_refused() {
        // A queued switch session start would otherwise stop repeats,
        // release input and start remote scanning for a phone that is gone.
        for command_type in [
            "switch.session.start",
            "switch.edge",
            "mouse.repeat.start",
            "mouse.repeat.stop",
            "mouse.click",
        ] {
            let mut host = FakeHost::new(Ok(()));
            host.session_ended = true;
            let command = DesktopCommand {
                command_type: command_type.into(),
                ..disconnecting()
            };

            let dispatched = dispatch(&mut host, command);

            assert!(host.calls.is_empty(), "{command_type}");
            assert_eq!(dispatched.outcome, None, "{command_type}");
            assert_eq!(
                parsed(dispatched.response),
                serde_json::json!({
                    "version": 1,
                    "id": "request-1",
                    "type": "error",
                    "ok": false,
                    "error": {
                        "code": "input_failed",
                        "message": crate::control_session::SESSION_ENDED
                    }
                }),
                "{command_type}"
            );
        }
    }

    fn disconnecting() -> DesktopCommand {
        DesktopCommand {
            id: "request-1".into(),
            device_id: "phone".into(),
            command_type: "connection.disconnecting".into(),
            payload: serde_json::json!({}),
            response_mode: ResponseMode::Ack,
        }
    }

    #[test]
    fn a_disconnect_ends_the_session_through_the_shared_step_only() {
        let mut host = FakeHost::new(Ok(()));
        let command = disconnecting();

        let dispatched = end_session(&mut host, &command);

        assert_eq!(host.calls, ["end_session"]);
        assert_eq!(dispatched.outcome, Some(Ok(())));
        assert_eq!(
            parsed(dispatched.response),
            serde_json::json!({
                "version": 1,
                "id": "request-1",
                "type": "ack",
                "ok": true,
                "error": null
            })
        );
    }

    #[test]
    fn only_a_disconnect_ends_the_session_in_dispatch() {
        assert!(ends_session("connection.disconnecting"));
        for command in [
            "switch.session.start",
            "switch.session.stop",
            "mouse.repeat.stop",
            "keyboard.key",
        ] {
            assert!(!ends_session(command), "{command}");
        }
    }

    #[test]
    fn a_failed_release_on_disconnect_still_ends_the_session_and_reports_it() {
        let mut host = FakeHost::new(Err("Meta is still held.".into()));
        let command = disconnecting();

        let dispatched = end_session(&mut host, &command);

        assert_eq!(host.calls, ["end_session"]);
        assert_eq!(dispatched.outcome, Some(Err("Meta is still held.".into())));
        assert_eq!(
            parsed(dispatched.response),
            serde_json::json!({
                "version": 1,
                "id": "request-1",
                "type": "error",
                "ok": false,
                "error": { "code": "input_failed", "message": "Meta is still held." }
            })
        );
    }

    #[test]
    fn pointer_actions_and_session_changes_cancel_dwell() {
        for command in [
            "mouse.scroll",
            "mouse.dragStart",
            "mouse.dragEnd",
            "mouse.click",
            "mouse.doubleClick",
            "mouse.rightClick",
            "switch.session.start",
        ] {
            assert!(cancels_dwell(command), "{command}");
        }
    }

    #[test]
    fn other_commands_leave_dwell_running() {
        for command in [
            // Cancels dwell as part of `DesktopHost::end_session` instead.
            "connection.disconnecting",
            "keyboard.key",
            "pointer.display.move",
            "pointer.speed.set",
            "switch.profile.list",
            "mouse.repeat.start",
        ] {
            assert!(!cancels_dwell(command), "{command}");
        }
    }
}
