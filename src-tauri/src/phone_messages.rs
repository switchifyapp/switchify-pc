//! Shared handling for messages from a paired phone.
//!
//! macOS and Windows receive frames and send notifications through different
//! Bluetooth stacks, but what a message does to pairing, the activity line,
//! app state and the reply is the same on both. That lives here, and each
//! runtime supplies its transport and input steps through [`PhoneHost`].
//!
//! Activity entries never include typed text, pairing tokens, signatures or
//! other secrets: every entry is a fixed sentence, a pointer delta, a button
//! name, a protocol command type or a sanitized error.

use std::collections::HashSet;
use std::sync::MutexGuard;

use crate::desktop_dispatch::Dispatched;
use crate::protocol::{
    pointer_profile_response, AuthenticatedConnection, DesktopCommand, EngineEvent, MouseButton,
    NotificationTarget, PairingCentralRegistry, PendingPairingSummary, PointerProfile,
};
use crate::state::{now_ms, set_activity, ActivityKind, BluetoothState, ModelData, SharedModel};

/// The name shown for a connected phone until it authenticates and reports
/// its own name.
pub const CONNECTED_DEVICE_PLACEHOLDER: &str = "Bluetooth device";
const PHONE_NOT_CONNECTED: &str = "The device that asked to pair is no longer connected.";
const TEXT_NOT_TYPED: &str = "The text could not be typed.";
const KEY_NOT_SUPPORTED: &str = "That key is not supported.";
const KEY_NOT_PRESSED: &str = "The keyboard command from the phone could not be completed.";

/// The platform steps a runtime provides to the shared handler.
///
/// The handler never holds the shared model lock across a host call, so host
/// methods may lock it. Host methods must not call back into the handler.
pub trait PhoneHost {
    fn model(&self) -> &SharedModel;
    /// Emits the current app state to the window and tray.
    fn publish_state(&self);
    /// Queues `message` for the phone or phones in `target`.
    fn send_to_phone(&mut self, message: &str, target: NotificationTarget) -> Result<(), String>;
    /// Runs `operation` on the record of which phone sent each pairing request.
    fn with_pairing_centrals<T>(
        &mut self,
        operation: impl FnOnce(&mut PairingCentralRegistry) -> T,
    ) -> T;
    /// Whether the phone with `central_id` is still subscribed for replies.
    fn phone_is_subscribed(&mut self, central_id: &str) -> Result<bool, String>;
    /// Expires `request_id` after `delay_ms`, through [`expire_pairing`].
    fn expire_pairing_after(&self, request_id: String, delay_ms: u64);
    /// Starts the signed-in account's automatic approval check.
    fn begin_account_pairing(&self, request_id: String);
    /// Saves an authenticated phone's details. Returns whether they were saved.
    fn save_connection(&self, connection: &AuthenticatedConnection) -> bool;
    fn phone_pointer_profile(&mut self) -> PointerProfile;
    /// Moves the pointer for `mouse.move`, with its overlay and dwell steps.
    fn phone_move_pointer(&mut self, dx: i32, dy: i32) -> Result<(), String>;
    /// Clicks for `mouse.click` and its variants, with overlay and dwell steps.
    fn phone_click(&mut self, button: MouseButton, count: u8) -> Result<(), String>;
    /// Types text for `keyboard.typeText`, with its typing-route steps.
    fn phone_type_text(&mut self, text: &str) -> Result<(), String>;
    /// Runs a desktop command through [`crate::desktop_dispatch::dispatch`].
    fn phone_desktop_command(&mut self, command: DesktopCommand) -> Dispatched;
    /// Whether the control session this frame was queued in has ended. Its
    /// input is then refused, while authentication and pairing still run.
    /// Only Windows can end a session while a frame waits; see
    /// [`crate::control_session::Generation`].
    fn session_ended(&self) -> bool {
        false
    }
    /// Records the activity line shown in the app.
    fn log_activity(&self, kind: ActivityKind, message: String) {
        set_activity(self.model(), kind, message);
    }
}

fn lock(model: &SharedModel) -> MutexGuard<'_, ModelData> {
    model
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Handles one Bluetooth frame written by the phone with `central_id`.
pub fn handle_frame<H: PhoneHost>(host: &mut H, central_id: Option<&str>, bytes: &[u8]) {
    let event = lock(host.model()).engine.receive_frame(bytes, now_ms());
    match event {
        Ok(None) => {}
        Ok(Some(event)) => handle_event(host, central_id, event),
        Err(reason) => {
            // Engine reasons are fixed protocol codes, never message content.
            host.log_activity(
                ActivityKind::Error,
                format!("Rejected Bluetooth message: {reason}."),
            );
            host.publish_state();
        }
    }
}

/// Handles one complete message from the phone with `central_id`.
pub fn handle_event<H: PhoneHost>(host: &mut H, central_id: Option<&str>, event: EngineEvent) {
    if host.session_ended() {
        let refused = ended_session_reply(&lock(host.model()), &event);
        if let Some(response) = refused {
            reply(host, response);
            return;
        }
    }
    match event {
        EngineEvent::PendingPairing {
            request,
            replaced_response,
        } => pending_pairing(host, central_id, request, replaced_response),
        EngineEvent::Response(response) => reply(host, Some(response)),
        EngineEvent::AuthenticatedConnection(connection) => {
            let saved = host.save_connection(&connection);
            if !saved {
                host.log_activity(
                    ActivityKind::Error,
                    "The device connection details could not be saved.".into(),
                );
            }
            let response = lock(host.model())
                .engine
                .complete_authenticated_connection(&connection, saved);
            reply(host, Some(response));
        }
        EngineEvent::PointerProfile(id) => {
            let profile = host.phone_pointer_profile();
            let settings = lock(host.model()).state.settings.clone();
            reply(
                host,
                Some(pointer_profile_response(&id, &profile, &settings)),
            );
        }
        EngineEvent::MouseMove(command) => {
            let dx = command.dx.round() as i32;
            let dy = command.dy.round() as i32;
            let result = host.phone_move_pointer(dx, dy);
            let response = lock(host.model())
                .engine
                .complete_mouse_move_command(&command, status(&result));
            record(host, result, || {
                format!("Moved the pointer by ({dx}, {dy}).")
            });
            reply(host, response);
        }
        EngineEvent::MouseClick(command) => {
            let result = host.phone_click(command.button, command.click_count);
            let response = lock(host.model())
                .engine
                .complete_mouse_click_command(&command, status(&result));
            record(host, result, || {
                click_activity(command.button, command.click_count)
            });
            reply(host, response);
        }
        EngineEvent::Text(command) => {
            let result = host.phone_type_text(&command.text);
            let response = lock(host.model())
                .engine
                .complete_text_command(&command, status(&result));
            // Says only that text was typed: never the text or its length.
            record(host, result, || "Typed text into the focused app.".into());
            reply(host, response);
        }
        EngineEvent::Desktop(command) => {
            let command_type = command.command_type.clone();
            let dispatched = host.phone_desktop_command(command);
            if let Some(outcome) = dispatched.outcome {
                let outcome = outcome.map_err(|error| desktop_error(&command_type, error));
                record(host, outcome, || format!("Handled {command_type}."));
            }
            reply(host, dispatched.response);
        }
    }
    host.publish_state();
}

fn pending_pairing<H: PhoneHost>(
    host: &mut H,
    central_id: Option<&str>,
    request: PendingPairingSummary,
    replaced_response: Option<String>,
) {
    let request_id = request.request_id;
    let delay_ms = request.expires_at.saturating_sub(now_ms()).max(0) as u64;
    let pending_request_ids = {
        let mut model = lock(host.model());
        model.state.pending_pairings = model.engine.pending_pairings();
        model
            .state
            .pending_pairings
            .iter()
            .map(|pending| pending.request_id.clone())
            .collect::<HashSet<_>>()
    };
    host.with_pairing_centrals(|registry| {
        registry.retain_pending(&pending_request_ids);
        if let Some(central_id) = central_id {
            registry.associate(request_id.clone(), central_id.to_owned());
        }
    });
    if let (Some(response), Some(central_id)) = (replaced_response, central_id) {
        // The replaced request came from the same phone; answer it there.
        // Without a known phone the answer is dropped, never widened to every
        // subscriber.
        let target = NotificationTarget::Central(central_id.to_owned());
        if let Err(error) = host.send_to_phone(&response, target) {
            host.log_activity(ActivityKind::Error, error);
        }
    }
    host.log_activity(
        ActivityKind::Info,
        "Review the pairing code before approving this device.".into(),
    );
    host.expire_pairing_after(request_id.clone(), delay_ms);
    host.begin_account_pairing(request_id);
}

/// Approves a pairing request and sends the token to the phone that asked.
pub fn approve_pairing<H: PhoneHost>(host: &mut H, request_id: &str) -> Result<(), String> {
    // Resolve and check the requesting phone before a token exists, so an
    // approval with nowhere safe to go never mints or persists one.
    let central_id = host
        .with_pairing_centrals(|registry| registry.central_for(request_id).map(str::to_owned))
        .ok_or_else(|| PHONE_NOT_CONNECTED.to_string())?;
    if !host.phone_is_subscribed(&central_id)? {
        return Err(PHONE_NOT_CONNECTED.into());
    }
    let response = {
        let mut model = lock(host.model());
        let response = model.engine.approve_pairing(request_id, now_ms());
        model.state.pending_pairings = model.engine.pending_pairings();
        response
    };
    let response = match response {
        Ok(response) => response,
        Err(error) => {
            // The request may have left the pending list, for example when
            // it expired; show that.
            host.publish_state();
            return Err(error);
        }
    };
    host.with_pairing_centrals(|registry| registry.remove(request_id));
    // The approval carries the token: it only ever goes to the phone that
    // asked, and never into activity or logs.
    let sent = host.send_to_phone(&response, NotificationTarget::Central(central_id));
    if sent.is_ok() {
        host.log_activity(
            ActivityKind::Success,
            "Device paired for this app session.".into(),
        );
    }
    host.publish_state();
    sent
}

/// Rejects a pairing request, answering the phone if it is still connected.
pub fn reject_pairing<H: PhoneHost>(host: &mut H, request_id: &str) -> Result<(), String> {
    let response = {
        let mut model = lock(host.model());
        let response = model.engine.reject_pairing(request_id);
        model.state.pending_pairings = model.engine.pending_pairings();
        response
    };
    let response = match response {
        Ok(response) => response,
        Err(error) => {
            host.publish_state();
            return Err(error);
        }
    };
    // The request is rejected locally either way; the phone only needs the
    // answer if it is still connected.
    let sent = match host.with_pairing_centrals(|registry| registry.remove(request_id)) {
        Some(central_id) => host.send_to_phone(&response, NotificationTarget::Central(central_id)),
        None => Ok(()),
    };
    host.log_activity(ActivityKind::Info, "Pairing request rejected.".into());
    host.publish_state();
    sent
}

/// Expires a pairing request that is still waiting once its time runs out.
pub fn expire_pairing<H: PhoneHost>(host: &mut H, request_id: &str) -> Result<(), String> {
    expire_pairing_at(host, request_id, now_ms())
}

fn expire_pairing_at<H: PhoneHost>(
    host: &mut H,
    request_id: &str,
    now_ms: i64,
) -> Result<(), String> {
    let response = {
        let mut model = lock(host.model());
        let response = model.engine.expire_pairing(request_id, now_ms);
        model.state.pending_pairings = model.engine.pending_pairings();
        response
    };
    // A request that is not due yet keeps its phone, so a later answer still
    // reaches it.
    let Some(response) = response else {
        return Ok(());
    };
    // The request has expired locally either way.
    let sent = match host.with_pairing_centrals(|registry| registry.remove(request_id)) {
        Some(central_id) => host.send_to_phone(&response, NotificationTarget::Central(central_id)),
        None => Ok(()),
    };
    host.log_activity(ActivityKind::Info, "Pairing request expired.".into());
    host.publish_state();
    sent
}

/// How the set of subscribed phones changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubscriberChange {
    /// A phone subscribed. `notification_bytes` is the smallest notification
    /// size among the subscribed phones, which replies to every phone are cut
    /// to. Both platforms report it the same way.
    Joined {
        notification_bytes: usize,
    },
    /// A known phone left while another joined in the same change. Only
    /// Windows reports this; the Mac sees each change separately.
    #[cfg_attr(
        not(target_os = "windows"),
        allow(
            dead_code,
            reason = "only Windows reports a join and a leave in one change"
        )
    )]
    Replaced {
        notification_bytes: usize,
    },
    Left,
}

/// Records a phone joining or leaving. `remaining` is how many phones are
/// still subscribed and `cancelled_pairings` how many pairing requests ended
/// because their phone left. The caller emits state.
pub fn subscribers_changed(
    model: &SharedModel,
    change: SubscriberChange,
    remaining: usize,
    cancelled_pairings: usize,
) {
    // Only a pure join keeps the name shown. After Replaced or Left a phone
    // has gone, so the name may be the departed phone's, and which phones
    // remain is not known here.
    let keeps_shown_name = match change {
        SubscriberChange::Joined { .. } => true,
        SubscriberChange::Replaced { .. } | SubscriberChange::Left => false,
    };
    let message = if cancelled_pairings > 0 {
        "Pairing request cancelled.".to_string()
    } else {
        match change {
            SubscriberChange::Joined { notification_bytes }
            | SubscriberChange::Replaced { notification_bytes } => {
                format!("Mobile device connected. Notification limit: {notification_bytes} bytes.")
            }
            SubscriberChange::Left => "Mobile device disconnected.".to_string(),
        }
    };
    {
        let mut data = lock(model);
        if remaining > 0 {
            data.state.bluetooth = BluetoothState::Connected;
            if keeps_shown_name {
                // Keep a name a phone already reported; authentication
                // replaces the placeholder with the phone's own name.
                data.state
                    .connected_device_name
                    .get_or_insert_with(|| CONNECTED_DEVICE_PLACEHOLDER.to_string());
            } else {
                data.state.connected_device_name = Some(CONNECTED_DEVICE_PLACEHOLDER.to_string());
            }
        } else {
            data.state.bluetooth = BluetoothState::Advertising;
            data.state.connected_device_name = None;
        }
    }
    set_activity(model, ActivityKind::Info, message);
}

/// Sends a reply to every subscribed phone, recording a failure as activity.
fn reply<H: PhoneHost>(host: &mut H, response: Option<String>) {
    if let Some(response) = response {
        if let Err(error) = host.send_to_phone(&response, NotificationTarget::AllSubscribers) {
            host.log_activity(ActivityKind::Error, error);
        }
    }
}

/// The reply for input queued in a control session that has since ended:
/// an error, except an ok for a disconnect, since that session is over.
/// `None` for an event that is not input and still runs: authentication,
/// pairing and pointer-profile replies.
fn ended_session_reply(model: &ModelData, event: &EngineEvent) -> Option<Option<String>> {
    let ended = Err(crate::control_session::SESSION_ENDED);
    let engine = &model.engine;
    match event {
        EngineEvent::MouseMove(command) => Some(engine.complete_mouse_move_command(command, ended)),
        EngineEvent::MouseClick(command) => {
            Some(engine.complete_mouse_click_command(command, ended))
        }
        EngineEvent::Text(command) => Some(engine.complete_text_command(command, ended)),
        EngineEvent::Desktop(command) => Some(crate::desktop_dispatch::ended_session_reply(
            model,
            command,
            crate::control_session::SESSION_ENDED,
        )),
        EngineEvent::PendingPairing { .. }
        | EngineEvent::Response(_)
        | EngineEvent::AuthenticatedConnection(_)
        | EngineEvent::PointerProfile(_) => None,
    }
}

fn status(result: &Result<(), String>) -> Result<(), &str> {
    result.as_ref().map(|_| ()).map_err(String::as_str)
}

fn record<H: PhoneHost>(host: &H, result: Result<(), String>, success: impl FnOnce() -> String) {
    match result {
        Ok(()) => host.log_activity(ActivityKind::Success, success()),
        Err(error) => host.log_activity(ActivityKind::Error, without_phone_text(error)),
    }
}

/// Replaces an error that echoes a key the phone sent. Activity errors reach
/// Recent errors and, when the user shares diagnostics, telemetry, and a key
/// name can be any text a client sends.
fn without_phone_text(error: String) -> String {
    if error.starts_with("Unsupported key") {
        KEY_NOT_SUPPORTED.into()
    } else {
        error
    }
}

fn click_activity(button: MouseButton, count: u8) -> String {
    let button = match button {
        MouseButton::Left => "left",
        MouseButton::Middle => "middle",
        MouseButton::Right => "right",
    };
    let action = if count == 2 {
        "Double-clicked"
    } else {
        "Clicked"
    };
    format!("{action} the {button} mouse button.")
}

/// The activity text for a failed desktop command. Every keyboard command
/// carries keys or text from the phone, and its errors can echo them, so
/// whatever the error says, activity gets a fixed sentence. The phone still
/// gets the detailed reply.
fn desktop_error(command_type: &str, error: String) -> String {
    if command_type.starts_with("keyboard.textStream.") {
        TEXT_NOT_TYPED.into()
    } else if command_type.starts_with("keyboard.") {
        KEY_NOT_PRESSED.into()
    } else {
        error
    }
}

#[cfg(test)]
mod tests;
