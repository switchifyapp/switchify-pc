use std::cell::{Cell, RefCell};
use std::path::PathBuf;

use serde_json::{json, Value};

use super::*;
use crate::protocol::{
    create_notification_frames, MouseClickCommand, MouseMoveCommand, ResponseMode, TextCommand,
};
use crate::state::AppModel;
use crate::storage::AppStorage;

const SECRET_TEXT: &str = "my secret password 1234";

/// A phone transport and input that record every call. No input reaches the
/// developer's machine.
struct FakeHost {
    model: AppModel,
    root: PathBuf,
    activity: RefCell<Vec<(ActivityKind, String)>>,
    sent: Vec<(String, NotificationTarget)>,
    centrals: PairingCentralRegistry,
    subscribed: HashSet<String>,
    expirations: RefCell<Vec<(String, u64)>>,
    account_checks: RefCell<Vec<String>>,
    publishes: Cell<usize>,
    connection_saved: bool,
    fail_sends: bool,
    input: Result<(), String>,
    moves: Vec<(i32, i32)>,
    clicks: Vec<(MouseButton, u8)>,
    typed: Vec<String>,
    desktop_outcome: Option<Result<(), String>>,
    desktop_response: Option<String>,
    desktop_commands: Vec<DesktopCommand>,
    session_ended: bool,
}

impl FakeHost {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("switchify-phone-{}", uuid::Uuid::new_v4()));
        Self {
            model: AppModel::with_storage_for_test(AppStorage::at(root.join("state.json"))),
            root,
            activity: RefCell::default(),
            sent: Vec::new(),
            centrals: PairingCentralRegistry::default(),
            subscribed: HashSet::new(),
            expirations: RefCell::default(),
            account_checks: RefCell::default(),
            publishes: Cell::new(0),
            connection_saved: true,
            fail_sends: false,
            input: Ok(()),
            moves: Vec::new(),
            clicks: Vec::new(),
            typed: Vec::new(),
            desktop_outcome: None,
            desktop_response: None,
            desktop_commands: Vec::new(),
            session_ended: false,
        }
    }

    fn entries(&self) -> Vec<(ActivityKind, String)> {
        self.activity.borrow().clone()
    }

    fn messages(&self) -> Vec<String> {
        self.entries()
            .into_iter()
            .map(|(_, message)| message)
            .collect()
    }

    fn last_shown(&self) -> Option<String> {
        lock(&self.model.shared)
            .state
            .last_activity
            .as_ref()
            .map(|activity| activity.message.clone())
    }

    /// No entry, the last activity (which telemetry reads) and the diagnostic
    /// history contain `secret`.
    fn assert_never_logged(&self, secret: &str) {
        assert!(!secret.is_empty());
        let diagnostics = self
            .model
            .diagnostics
            .events()
            .into_iter()
            .filter_map(|event| event.detail);
        for message in self
            .messages()
            .into_iter()
            .chain(self.last_shown())
            .chain(diagnostics)
        {
            assert!(!message.contains(secret), "{message:?} contains a secret");
        }
    }
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl PhoneHost for FakeHost {
    fn model(&self) -> &SharedModel {
        &self.model.shared
    }

    fn publish_state(&self) {
        self.publishes.set(self.publishes.get() + 1);
    }

    fn send_to_phone(&mut self, message: &str, target: NotificationTarget) -> Result<(), String> {
        if self.fail_sends {
            return Err("Bluetooth notification could not be delivered.".into());
        }
        if let NotificationTarget::Central(central_id) = &target {
            if !self.subscribed.contains(central_id) {
                return Err(PHONE_NOT_CONNECTED.into());
            }
        }
        self.sent.push((message.to_owned(), target));
        Ok(())
    }

    fn with_pairing_centrals<T>(
        &mut self,
        operation: impl FnOnce(&mut PairingCentralRegistry) -> T,
    ) -> T {
        operation(&mut self.centrals)
    }

    fn phone_is_subscribed(&mut self, central_id: &str) -> Result<bool, String> {
        Ok(self.subscribed.contains(central_id))
    }

    fn expire_pairing_after(&self, request_id: String, delay_ms: u64) {
        self.expirations.borrow_mut().push((request_id, delay_ms));
    }

    fn begin_account_pairing(&self, request_id: String) {
        self.account_checks.borrow_mut().push(request_id);
    }

    fn save_connection(&self, _connection: &AuthenticatedConnection) -> bool {
        self.connection_saved
    }

    fn phone_pointer_profile(&mut self) -> PointerProfile {
        PointerProfile {
            display_id: "display-1".into(),
            scale_factor: 1.0,
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            small_delta: 4,
            medium_delta: 16,
            large_delta: 64,
            display_navigation_supported: false,
            display_count: 1,
        }
    }

    fn phone_move_pointer(&mut self, dx: i32, dy: i32) -> Result<(), String> {
        self.moves.push((dx, dy));
        self.input.clone()
    }

    fn phone_click(&mut self, button: MouseButton, count: u8) -> Result<(), String> {
        self.clicks.push((button, count));
        self.input.clone()
    }

    fn phone_type_text(&mut self, text: &str) -> Result<(), String> {
        self.typed.push(text.to_owned());
        self.input.clone()
    }

    fn phone_desktop_command(&mut self, command: DesktopCommand) -> Dispatched {
        self.desktop_commands.push(command);
        Dispatched {
            response: self.desktop_response.clone(),
            outcome: self.desktop_outcome.clone(),
        }
    }

    fn session_ended(&self) -> bool {
        self.session_ended
    }

    fn log_activity(&self, kind: ActivityKind, message: String) {
        self.activity.borrow_mut().push((kind, message.clone()));
        set_activity(self.model(), kind, message);
        // What emitting state does: the diagnostic history records error
        // activity, and telemetry reads the same last activity.
        self.model
            .diagnostics
            .observe(&self.model.snapshot(), now_ms());
    }
}

fn frames(message: &Value) -> Vec<Vec<u8>> {
    create_notification_frames(&message.to_string(), 160).unwrap()
}

fn request_pairing(host: &mut FakeHost, central_id: &str) -> String {
    host.subscribed.insert(central_id.to_owned());
    let request = json!({
        "version": 1,
        "id": "pair-1",
        "type": "pairing.request",
        "payload": {
            "deviceId": "android-1",
            "deviceName": "Pixel",
            "desktopId": lock(host.model()).state.desktop_id,
            "requestNonce": "nonce-1"
        }
    });
    for frame in frames(&request) {
        handle_frame(host, Some(central_id), &frame);
    }
    let pending = lock(host.model()).state.pending_pairings.clone();
    assert_eq!(pending.len(), 1);
    pending[0].request_id.clone()
}

fn token_in(response: &str) -> String {
    let response: Value = serde_json::from_str(response).unwrap();
    let token = response["payload"]["token"]
        .as_str()
        .expect("approval carries a token")
        .to_owned();
    assert!(!token.is_empty());
    token
}

fn text_command(text: &str, response_mode: ResponseMode) -> EngineEvent {
    EngineEvent::Text(TextCommand {
        id: "text-1".into(),
        text: text.into(),
        response_mode,
    })
}

fn desktop_command(command_type: &str) -> EngineEvent {
    EngineEvent::Desktop(DesktopCommand {
        id: "desktop-1".into(),
        device_id: "android-1".into(),
        command_type: command_type.into(),
        payload: json!({"text": SECRET_TEXT}),
        response_mode: ResponseMode::Ack,
    })
}

#[test]
fn pointer_moves_record_the_delta_and_reply() {
    let mut host = FakeHost::new();
    handle_event(
        &mut host,
        Some("central-1"),
        EngineEvent::MouseMove(MouseMoveCommand {
            id: "move-1".into(),
            dx: 2.6,
            dy: -4.2,
            response_mode: ResponseMode::Ack,
        }),
    );
    assert_eq!(host.moves, vec![(3, -4)]);
    assert_eq!(
        host.entries(),
        vec![(
            ActivityKind::Success,
            "Moved the pointer by (3, -4).".to_string()
        )]
    );
    assert_eq!(host.sent.len(), 1);
    assert_eq!(host.sent[0].1, NotificationTarget::AllSubscribers);
    assert_eq!(host.publishes.get(), 1);
}

#[test]
fn failed_input_records_the_error_and_replies_with_it() {
    let mut host = FakeHost::new();
    host.input = Err("Accessibility permission is required.".into());
    handle_event(
        &mut host,
        None,
        EngineEvent::MouseMove(MouseMoveCommand {
            id: "move-1".into(),
            dx: 1.0,
            dy: 1.0,
            response_mode: ResponseMode::None,
        }),
    );
    assert_eq!(
        host.entries(),
        vec![(
            ActivityKind::Error,
            "Accessibility permission is required.".to_string()
        )]
    );
    // An error is answered even when the phone asked for no reply.
    assert_eq!(host.sent.len(), 1);
    assert!(host.sent[0].0.contains("input_failed"));
}

#[test]
fn clicks_name_the_button_and_count() {
    let mut host = FakeHost::new();
    for (button, count) in [
        (MouseButton::Left, 1),
        (MouseButton::Right, 2),
        (MouseButton::Middle, 1),
    ] {
        handle_event(
            &mut host,
            None,
            EngineEvent::MouseClick(MouseClickCommand {
                id: "click-1".into(),
                button,
                click_count: count,
                response_mode: ResponseMode::None,
            }),
        );
    }
    assert_eq!(
        host.messages(),
        vec![
            "Clicked the left mouse button.",
            "Double-clicked the right mouse button.",
            "Clicked the middle mouse button.",
        ]
    );
    // No reply was asked for and nothing failed.
    assert!(host.sent.is_empty());
}

#[test]
fn typing_records_only_that_text_was_typed() {
    let mut host = FakeHost::new();
    handle_event(
        &mut host,
        None,
        text_command(SECRET_TEXT, ResponseMode::Ack),
    );
    assert_eq!(host.typed, vec![SECRET_TEXT]);
    assert_eq!(
        host.entries(),
        vec![(
            ActivityKind::Success,
            "Typed text into the focused app.".to_string()
        )]
    );
    host.assert_never_logged(SECRET_TEXT);
    host.assert_never_logged("password");
    // Not even the length is recorded.
    let length = SECRET_TEXT.chars().count().to_string();
    host.assert_never_logged(&length);
    assert_eq!(host.sent.len(), 1);
}

#[test]
fn failed_typing_records_the_error_without_the_text() {
    let mut host = FakeHost::new();
    host.input = Err("The operating system could not type the received text.".into());
    handle_event(
        &mut host,
        None,
        text_command(SECRET_TEXT, ResponseMode::None),
    );
    assert_eq!(
        host.messages(),
        vec!["The operating system could not type the received text."]
    );
    host.assert_never_logged(SECRET_TEXT);
}

#[test]
fn desktop_commands_record_their_type_or_error() {
    let mut host = FakeHost::new();
    host.desktop_outcome = Some(Ok(()));
    handle_event(&mut host, None, desktop_command("keyboard.key"));
    host.desktop_outcome = Some(Err("Stop Switch Forwarding first.".into()));
    handle_event(&mut host, None, desktop_command("mouse.scroll"));
    host.desktop_outcome = Some(Ok(()));
    handle_event(
        &mut host,
        None,
        desktop_command("keyboard.textStream.chunk"),
    );
    assert_eq!(
        host.entries(),
        vec![
            (ActivityKind::Success, "Handled keyboard.key.".to_string()),
            (
                ActivityKind::Error,
                "Stop Switch Forwarding first.".to_string()
            ),
            (
                ActivityKind::Success,
                "Handled keyboard.textStream.chunk.".to_string()
            ),
        ]
    );
    assert_eq!(host.desktop_commands.len(), 3);
    host.assert_never_logged(SECRET_TEXT);
}

#[test]
fn keyboard_errors_never_echo_the_key() {
    let mut host = FakeHost::new();
    for (command_type, key) in [
        ("keyboard.key", "Hyper"),
        ("keyboard.shortcut", "Ünïcödé"),
        ("keyboard.modifierDown", "Clé🔑"),
        ("keyboard.modifierUp", "LetMeIn"),
    ] {
        // The error the real key lookup in input.rs gives the phone.
        let error = crate::input::resolve_key(key).map(|_| ()).unwrap_err();
        assert!(error.contains(key), "{error:?} no longer names the key");
        host.desktop_outcome = Some(Err(error));
        handle_event(&mut host, None, desktop_command(command_type));
        host.assert_never_logged(key);
    }
    // However a keyboard error is worded, activity gets the fixed sentence.
    host.desktop_outcome = Some(Err("Hyper cannot be used here.".into()));
    handle_event(&mut host, None, desktop_command("keyboard.key"));
    host.assert_never_logged("Hyper");
    assert_eq!(host.messages(), vec![KEY_NOT_PRESSED; 5]);
    // The diagnostic history saw the error, with the fixed sentence.
    assert!(host
        .model
        .diagnostics
        .events()
        .iter()
        .any(|event| event.detail.as_deref() == Some(KEY_NOT_PRESSED)));
}

#[test]
fn unsupported_key_errors_from_other_commands_never_echo_the_key() {
    let mut host = FakeHost::new();
    let error = crate::input::resolve_key("LetMeIn")
        .map(|_| ())
        .unwrap_err();
    host.desktop_outcome = Some(Err(error));
    handle_event(&mut host, None, desktop_command("mouse.repeat.start"));
    host.assert_never_logged("LetMeIn");
    assert_eq!(host.messages(), vec![KEY_NOT_SUPPORTED]);
}

#[test]
fn a_phone_swapped_for_another_drops_the_departed_name() {
    let host = FakeHost::new();
    lock(host.model()).state.connected_device_name = Some("Pixel".into());
    subscribers_changed(
        host.model(),
        SubscriberChange::Replaced {
            notification_bytes: 160,
        },
        1,
        0,
    );
    let state = host.model.snapshot();
    assert_eq!(state.bluetooth, BluetoothState::Connected);
    assert_eq!(
        state.connected_device_name.as_deref(),
        Some(CONNECTED_DEVICE_PLACEHOLDER)
    );
    assert_eq!(
        state.last_activity.unwrap().message,
        "Mobile device connected. Notification limit: 160 bytes."
    );
}

#[test]
fn text_stream_errors_never_echo_the_stream() {
    let mut host = FakeHost::new();
    for command_type in [
        "keyboard.textStream.char",
        "keyboard.textStream.chunk",
        "keyboard.textStream.key",
    ] {
        host.desktop_outcome = Some(Err(format!("Unsupported key: {SECRET_TEXT}")));
        handle_event(&mut host, None, desktop_command(command_type));
    }
    assert_eq!(host.messages(), vec![TEXT_NOT_TYPED; 3]);
    host.assert_never_logged(SECRET_TEXT);
}

#[test]
fn routed_desktop_commands_reply_without_an_entry() {
    let mut host = FakeHost::new();
    host.desktop_response = Some("{\"type\":\"ack\"}".into());
    handle_event(&mut host, None, desktop_command("switch.profile.list"));
    assert!(host.entries().is_empty());
    assert_eq!(host.sent.len(), 1);
}

#[test]
fn engine_responses_are_sent_without_an_entry() {
    let mut host = FakeHost::new();
    handle_event(&mut host, None, EngineEvent::Response("{}".into()));
    assert!(host.entries().is_empty());
    assert_eq!(
        host.sent,
        vec![("{}".to_string(), NotificationTarget::AllSubscribers)]
    );
}

#[test]
fn input_queued_in_an_ended_session_is_refused_with_an_error_reply() {
    let mut host = FakeHost::new();
    host.session_ended = true;
    let events = [
        EngineEvent::MouseMove(MouseMoveCommand {
            id: "move-1".into(),
            dx: 4.0,
            dy: 0.0,
            // Refusals are answered even when no reply was asked for.
            response_mode: ResponseMode::None,
        }),
        EngineEvent::MouseClick(MouseClickCommand {
            id: "click-1".into(),
            button: MouseButton::Left,
            click_count: 1,
            response_mode: ResponseMode::Ack,
        }),
        text_command(SECRET_TEXT, ResponseMode::Ack),
        // A mouse-down or modifier hold must not re-take input after the
        // session's release.
        desktop_command("mouse.dragStart"),
        desktop_command("keyboard.modifierDown"),
    ];
    let ids = ["move-1", "click-1", "text-1", "desktop-1", "desktop-1"];
    for event in events {
        handle_event(&mut host, Some("central-1"), event);
    }

    assert!(host.moves.is_empty());
    assert!(host.clicks.is_empty());
    assert!(host.typed.is_empty());
    assert!(host.desktop_commands.is_empty());
    assert_eq!(host.sent.len(), ids.len());
    for ((sent, target), id) in host.sent.iter().zip(ids) {
        let reply: Value = serde_json::from_str(sent).unwrap();
        assert_eq!(*target, NotificationTarget::AllSubscribers);
        assert_eq!(reply["id"], id);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"]["code"], "input_failed");
        assert_eq!(
            reply["error"]["message"],
            crate::control_session::SESSION_ENDED
        );
    }
    host.assert_never_logged(SECRET_TEXT);
}

#[test]
fn a_disconnect_from_an_ended_session_is_answered_ok_without_running() {
    let mut host = FakeHost::new();
    host.session_ended = true;

    handle_event(
        &mut host,
        Some("central-1"),
        desktop_command("connection.disconnecting"),
    );

    // It must not end the next phone's session, and the phone has nothing
    // to report as an error: its session is already over.
    assert!(host.desktop_commands.is_empty());
    assert!(host.entries().is_empty());
    assert_eq!(host.sent.len(), 1);
    let reply: Value = serde_json::from_str(&host.sent[0].0).unwrap();
    assert_eq!(reply["id"], "desktop-1");
    assert_eq!(reply["type"], "ack");
    assert_eq!(reply["ok"], true);
}

#[test]
fn pairing_auth_and_pointer_profiles_still_run_after_the_session_ended() {
    let mut host = FakeHost::new();
    host.session_ended = true;

    request_pairing(&mut host, "central-1");
    // Authentication is never refused: a new phone must be able to sign in
    // even if its first frame carries the ended session's number.
    handle_event(
        &mut host,
        Some("central-1"),
        EngineEvent::AuthenticatedConnection(AuthenticatedConnection {
            id: "auth-1".into(),
            device_id: "android-1".into(),
            device_name: None,
            connected_at: 1,
            received_order: 1,
        }),
    );
    handle_event(
        &mut host,
        Some("central-1"),
        EngineEvent::Response("{\"id\":\"engine-1\"}".into()),
    );
    handle_event(&mut host, None, EngineEvent::PointerProfile("p-1".into()));

    assert_eq!(host.expirations.borrow().len(), 1);
    let sent: Vec<&str> = host.sent.iter().map(|(sent, _)| sent.as_str()).collect();
    assert_eq!(sent.len(), 3);
    let auth: Value = serde_json::from_str(sent[0]).unwrap();
    assert_eq!(auth["id"], "auth-1");
    assert_eq!(auth["ok"], true);
    assert_eq!(sent[1], "{\"id\":\"engine-1\"}");
    assert!(sent[2].contains("p-1"));
    assert!(!host
        .sent
        .iter()
        .any(|(sent, _)| sent.contains(crate::control_session::SESSION_ENDED)));
}

#[test]
fn pointer_profile_requests_reply_without_an_entry() {
    let mut host = FakeHost::new();
    handle_event(&mut host, None, EngineEvent::PointerProfile("p-1".into()));
    assert!(host.entries().is_empty());
    assert_eq!(host.sent.len(), 1);
    assert!(host.sent[0].0.contains("p-1"));
}

#[test]
fn unsaved_connections_record_an_error_and_still_reply() {
    let mut host = FakeHost::new();
    host.connection_saved = false;
    handle_event(
        &mut host,
        None,
        EngineEvent::AuthenticatedConnection(AuthenticatedConnection {
            id: "ping-1".into(),
            device_id: "android-1".into(),
            device_name: None,
            connected_at: 1,
            received_order: 1,
        }),
    );
    assert_eq!(
        host.messages(),
        vec!["The device connection details could not be saved."]
    );
    assert_eq!(host.sent.len(), 1);
}

#[test]
fn rejected_frames_record_only_the_reason() {
    let mut host = FakeHost::new();
    handle_frame(&mut host, Some("central-1"), SECRET_TEXT.as_bytes());
    assert_eq!(
        host.entries(),
        vec![(
            ActivityKind::Error,
            "Rejected Bluetooth message: invalid_frame.".to_string()
        )]
    );
    assert!(host.sent.is_empty());
    host.assert_never_logged(SECRET_TEXT);
}

#[test]
fn a_pairing_request_is_tied_to_its_phone_and_scheduled_to_expire() {
    let mut host = FakeHost::new();
    let request_id = request_pairing(&mut host, "central-1");
    assert_eq!(
        host.messages(),
        vec!["Review the pairing code before approving this device."]
    );
    assert_eq!(host.centrals.central_for(&request_id), Some("central-1"));
    let expirations = host.expirations.borrow().clone();
    assert_eq!(expirations.len(), 1);
    assert_eq!(expirations[0].0, request_id);
    assert!(expirations[0].1 > 0);
    assert_eq!(host.account_checks.borrow().clone(), vec![request_id]);
    assert!(host.sent.is_empty());
}

#[test]
fn approval_sends_the_token_only_to_the_asking_phone_and_never_logs_it() {
    let mut host = FakeHost::new();
    let request_id = request_pairing(&mut host, "central-1");
    host.subscribed.insert("central-2".into());
    approve_pairing(&mut host, &request_id).unwrap();
    assert_eq!(host.sent.len(), 1);
    let (response, target) = &host.sent[0];
    assert_eq!(
        *target,
        NotificationTarget::Central("central-1".to_string())
    );
    let token = token_in(response);
    assert_eq!(
        host.entries().last().unwrap(),
        &(
            ActivityKind::Success,
            "Device paired for this app session.".to_string()
        )
    );
    host.assert_never_logged(&token);
    assert_eq!(host.centrals.central_for(&request_id), None);
    assert!(lock(host.model()).state.pending_pairings.is_empty());
}

#[test]
fn approval_without_the_asking_phone_mints_no_token() {
    let mut host = FakeHost::new();
    let request_id = request_pairing(&mut host, "central-1");
    host.subscribed.clear();
    assert_eq!(
        approve_pairing(&mut host, &request_id),
        Err(PHONE_NOT_CONNECTED.to_string())
    );
    assert!(host.sent.is_empty());
    // The request is still waiting, so no token exists for it.
    assert_eq!(lock(host.model()).state.pending_pairings.len(), 1);
    assert_eq!(
        host.messages(),
        vec!["Review the pairing code before approving this device."]
    );
}

#[test]
fn rejection_answers_the_asking_phone() {
    let mut host = FakeHost::new();
    let request_id = request_pairing(&mut host, "central-1");
    reject_pairing(&mut host, &request_id).unwrap();
    assert_eq!(host.sent.len(), 1);
    assert_eq!(
        host.sent[0].1,
        NotificationTarget::Central("central-1".to_string())
    );
    assert_eq!(host.messages().last().unwrap(), "Pairing request rejected.");
    assert!(lock(host.model()).state.pending_pairings.is_empty());
}

#[test]
fn rejection_after_the_phone_left_is_still_recorded() {
    let mut host = FakeHost::new();
    let request_id = request_pairing(&mut host, "central-1");
    host.centrals.clear();
    reject_pairing(&mut host, &request_id).unwrap();
    assert!(host.sent.is_empty());
    assert_eq!(host.messages().last().unwrap(), "Pairing request rejected.");
}

#[test]
fn expiry_waits_for_the_deadline_then_answers_the_phone() {
    let mut host = FakeHost::new();
    let request_id = request_pairing(&mut host, "central-1");
    expire_pairing_at(&mut host, &request_id, now_ms()).unwrap();
    assert!(host.sent.is_empty());
    assert_eq!(host.centrals.central_for(&request_id), Some("central-1"));
    assert_eq!(host.messages().len(), 1);

    expire_pairing_at(&mut host, &request_id, i64::MAX).unwrap();
    assert_eq!(host.sent.len(), 1);
    assert_eq!(
        host.sent[0].1,
        NotificationTarget::Central("central-1".to_string())
    );
    assert_eq!(host.messages().last().unwrap(), "Pairing request expired.");
    assert_eq!(host.centrals.central_for(&request_id), None);
    assert!(lock(host.model()).state.pending_pairings.is_empty());
}

#[test]
fn a_joining_phone_connects_with_a_placeholder_name() {
    let host = FakeHost::new();
    subscribers_changed(
        host.model(),
        SubscriberChange::Joined {
            notification_bytes: 182,
        },
        1,
        0,
    );
    let state = host.model.snapshot();
    assert_eq!(state.bluetooth, BluetoothState::Connected);
    assert_eq!(
        state.connected_device_name.as_deref(),
        Some(CONNECTED_DEVICE_PLACEHOLDER)
    );
    assert_eq!(
        state.last_activity.unwrap().message,
        "Mobile device connected. Notification limit: 182 bytes."
    );
}

#[test]
fn another_phone_joining_keeps_the_reported_name() {
    let host = FakeHost::new();
    lock(host.model()).state.connected_device_name = Some("Pixel".into());
    subscribers_changed(
        host.model(),
        SubscriberChange::Joined {
            notification_bytes: 160,
        },
        2,
        0,
    );
    assert_eq!(
        host.model.snapshot().connected_device_name.as_deref(),
        Some("Pixel")
    );
}

#[test]
fn the_last_phone_leaving_disconnects() {
    let host = FakeHost::new();
    lock(host.model()).state.connected_device_name = Some("Pixel".into());
    subscribers_changed(host.model(), SubscriberChange::Left, 0, 0);
    let state = host.model.snapshot();
    assert_eq!(state.bluetooth, BluetoothState::Advertising);
    assert_eq!(state.connected_device_name, None);
    assert_eq!(
        state.last_activity.unwrap().message,
        "Mobile device disconnected."
    );
}

#[test]
fn one_of_two_phones_leaving_stays_connected_without_its_name() {
    let host = FakeHost::new();
    lock(host.model()).state.connected_device_name = Some("Pixel".into());
    subscribers_changed(host.model(), SubscriberChange::Left, 1, 0);
    let state = host.model.snapshot();
    assert_eq!(state.bluetooth, BluetoothState::Connected);
    // The name may have belonged to the phone that left.
    assert_eq!(
        state.connected_device_name.as_deref(),
        Some(CONNECTED_DEVICE_PLACEHOLDER)
    );
    assert_eq!(
        state.last_activity.unwrap().message,
        "Mobile device disconnected."
    );
}

#[test]
fn approval_that_cannot_be_sent_still_shows_the_pending_change() {
    let mut host = FakeHost::new();
    let request_id = request_pairing(&mut host, "central-1");
    host.fail_sends = true;
    let publishes = host.publishes.get();
    assert!(approve_pairing(&mut host, &request_id).is_err());
    assert_eq!(host.publishes.get(), publishes + 1);
    assert!(lock(host.model()).state.pending_pairings.is_empty());
    // Not recorded as paired, and nothing secret in activity.
    assert_eq!(
        host.messages(),
        vec!["Review the pairing code before approving this device."]
    );
}

#[test]
fn rejection_and_expiry_that_cannot_be_sent_still_publish() {
    for expire in [false, true] {
        let mut host = FakeHost::new();
        let request_id = request_pairing(&mut host, "central-1");
        host.fail_sends = true;
        let publishes = host.publishes.get();
        let result = if expire {
            expire_pairing_at(&mut host, &request_id, i64::MAX)
        } else {
            reject_pairing(&mut host, &request_id)
        };
        assert!(result.is_err());
        assert_eq!(host.publishes.get(), publishes + 1);
        assert!(lock(host.model()).state.pending_pairings.is_empty());
        assert_eq!(
            host.messages().last().unwrap(),
            if expire {
                "Pairing request expired."
            } else {
                "Pairing request rejected."
            }
        );
    }
}

#[test]
fn approving_an_unknown_request_still_publishes() {
    let mut host = FakeHost::new();
    let request_id = request_pairing(&mut host, "central-1");
    lock(host.model()).engine.cancel_pairing(&request_id);
    let publishes = host.publishes.get();
    assert!(approve_pairing(&mut host, &request_id).is_err());
    assert_eq!(host.publishes.get(), publishes + 1);
    assert!(lock(host.model()).state.pending_pairings.is_empty());
    assert!(host.sent.is_empty());
}

#[test]
fn a_cancelled_pairing_request_is_what_the_change_shows() {
    let host = FakeHost::new();
    subscribers_changed(host.model(), SubscriberChange::Left, 0, 1);
    assert_eq!(
        host.model.snapshot().last_activity.unwrap().message,
        "Pairing request cancelled."
    );
}
