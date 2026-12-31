//! Lets other apps on this computer read and change the user's panels
//! through the `switchify` command-line tool, so that, for example, an AI
//! agent an AT professional runs can build panels for their client.
//!
//! Requests arrive over a named pipe (Windows) or a Unix socket (macOS)
//! that only this user can open. Each request is one length-prefixed JSON
//! frame and gets one reply frame. Reading or changing panels needs the
//! user to have turned on "Let other apps edit my panels" on this computer;
//! every change goes through the same store the in-app editor saves through,
//! so validation, versions, the scan runtime and settings sync all behave
//! exactly as for a local edit. With the same permission a tool can pause and
//! resume switch listening, as Home and the tray do. Panel contents, including
//! the text tiles type, are never logged.
use crate::{
    builtin_panels,
    custom_panels::{self, CustomPanel, Expect, Refusal},
    outside_changes::{self, Change},
    panel_actions::{self, PanelAction},
    panel_extras::{self, PanelExtras, Target},
    scan_menu::Kind,
    scanning_runtime::{Listening, MAX_PAUSE_SECONDS},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    io,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};
use switchify_panel_ipc::{frame, frame_length, Code, MAX_REQUEST, PROTOCOL};
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// How long a connected tool has to send its request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// One request. `ifVersion` is the version the caller read; a change is
/// refused when the saved copy has moved on since.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Request {
    Status,
    Reference,
    Abbreviations {
        action: crate::abbreviations::Action,
    },
    Listening {
        action: ListeningAction,
    },
    ListPanels,
    GetPanel {
        id: String,
    },
    CreatePanel {
        panel: Value,
    },
    UpdatePanel {
        id: String,
        if_version: u32,
        panel: Value,
    },
    DeletePanel {
        id: String,
        if_version: u32,
    },
    ValidatePanel {
        panel: Value,
    },
    ListExtras,
    GetExtras {
        target: String,
    },
    SetExtras {
        target: String,
        if_revision: String,
        extras: Value,
    },
    ValidateExtras {
        extras: Value,
    },
    ListMenus,
    GetMenu {
        kind: String,
    },
    SetMenu {
        kind: String,
        if_version: u32,
        panel: Value,
    },
    ResetMenu {
        kind: String,
        if_version: u32,
    },
}

/// What to do about switch listening. A pause without a time lasts until
/// someone resumes, as in the tray.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum ListeningAction {
    Status,
    Pause { resume_after_seconds: Option<u32> },
    Resume,
}

/// Whether the user's switches are handed back to other apps, and when a
/// timed pause ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListeningState {
    paused: bool,
    resumes_at_ms: Option<i64>,
}

impl From<&crate::state::AppState> for ListeningState {
    fn from(state: &crate::state::AppState) -> Self {
        Self {
            paused: state.switch_keys_released,
            resumes_at_ms: state.listening_resumes_at_ms,
        }
    }
}

impl Request {
    /// Whether the request reads or changes the user's panels or their
    /// switch listening, which needs their permission. Status, the reference
    /// and checking a panel do not.
    fn needs_permission(&self) -> bool {
        !matches!(
            self,
            Self::Status
                | Self::Reference
                | Self::ValidatePanel { .. }
                | Self::ValidateExtras { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Failure {
    /// Named as the shared protocol names it, which the tool reads back.
    #[serde(serialize_with = "code_name")]
    pub(crate) code: Code,
    pub(crate) message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) current_version: Option<u32>,
}

fn code_name<S: serde::Serializer>(code: &Code, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(code.name())
}

pub(crate) fn fail(code: Code, message: impl Into<String>) -> Failure {
    Failure {
        code,
        message: message.into(),
        current_version: None,
    }
}

const NOT_ALLOWED: &str = "Switchify PC does not let other apps make changes on this computer. Turn on Let other apps edit my panels in Settings, Other apps.";

impl Failure {
    fn from_refusal(refusal: Refusal, what: &str) -> Self {
        match refusal {
            Refusal::Invalid(message) => fail(Code::Invalid, message),
            Refusal::NotFound => fail(Code::NotFound, format!("No {what} has that id.")),
            Refusal::Conflict { current } => Failure {
                code: Code::Conflict,
                message: if current == 0 {
                    format!("The {what} changed since it was read: it is not there now. Read it again, then make the change.")
                } else {
                    format!("The {what} changed since it was read: it is at version {current} now. Read it again, then make the change.")
                },
                current_version: Some(current),
            },
            Refusal::ExtrasConflict => fail(Code::Conflict, "The extra tiles changed since they were read. Read them again, then make the change."),
            Refusal::Failed(_) => fail(
                Code::Failed,
                format!("Switchify PC could not save the {what}."),
            ),
        }
    }
}

/// What the handler needs from the app, so tests can run it without one.
pub(crate) trait Store: Send + Sync {
    fn abbreviations(
        &self,
        action: crate::abbreviations::Action,
    ) -> Result<Vec<crate::abbreviations::Entry>, Failure>;
    /// Whether the user lets other apps read and change panels and
    /// abbreviations, and pause and resume switch listening.
    fn allowed(&self) -> bool;
    fn listening(&self) -> ListeningState;
    /// Pauses or resumes switch listening, and says how it is left.
    fn set_listening(&self, next: Listening) -> ListeningState;
    fn app_version(&self) -> String;
    fn panels(&self) -> Vec<CustomPanel>;
    fn overrides(&self) -> BTreeMap<String, CustomPanel>;
    fn save_panel(&self, panel: CustomPanel, expect: Expect) -> Result<CustomPanel, Refusal>;
    fn delete_panel(&self, id: &str, expect: Expect) -> Result<(), Refusal>;
    fn save_menu(
        &self,
        kind: Kind,
        panel: CustomPanel,
        expected: u32,
    ) -> Result<CustomPanel, Refusal>;
    fn reset_menu(&self, kind: Kind, expected: u32) -> Result<(), Refusal>;
    /// The extra rows around the mouse panel's and the keyboard's keys.
    fn extras(&self) -> crate::panel_extras::Extras {
        Default::default()
    }
    fn save_extras(
        &self,
        target: Target,
        extras: PanelExtras,
        expected: &str,
    ) -> Result<(), Refusal>;
    /// Runs `job` where every other panel change runs. The app runs it on
    /// the main thread, in turn with the in-app editor, settings sync,
    /// Settings and the scanner, so a request sees and leaves the panels
    /// as a whole and the permission it checked cannot change under it.
    /// False when it cannot run, such as while the app closes.
    fn dispatch(&self, job: Box<dyn FnOnce() + Send>) -> bool;
}

/// Answers one request frame with one reply.
pub(crate) fn handle(store: &dyn Store, bytes: &[u8]) -> Value {
    let reply = serde_json::from_slice::<Request>(bytes)
        .map_err(|error| {
            fail(
                Code::BadRequest,
                format!(
                    "Switchify PC did not understand the request: {}",
                    without_values(&error.to_string())
                ),
            )
        })
        .and_then(|request| respond(store, request));
    match reply {
        Ok(result) => json!({ "ok": true, "result": result }),
        Err(failure) => json!({ "ok": false, "error": failure }),
    }
}

fn respond(store: &dyn Store, request: Request) -> Result<Value, Failure> {
    if request.needs_permission() && !store.allowed() {
        return Err(fail(Code::NotAllowed, NOT_ALLOWED));
    }
    match request {
        Request::Status => Ok(json!({
            "app": "Switchify PC",
            "version": store.app_version(),
            "protocol": PROTOCOL,
            "allowed": store.allowed(),
        })),
        Request::Reference => Ok(reference()),
        Request::Abbreviations { action } => {
            let list = matches!(action, crate::abbreviations::Action::List);
            let mut entries = store.abbreviations(action)?;
            if list {
                Ok(json!(entries))
            } else {
                Ok(json!(entries.pop()))
            }
        }
        Request::Listening { action } => {
            let (released, seconds) = match action {
                ListeningAction::Status => return Ok(json!(store.listening())),
                ListeningAction::Pause {
                    resume_after_seconds,
                } => (true, resume_after_seconds),
                ListeningAction::Resume => (false, None),
            };
            // Resuming what is not paused changes nothing, so Home's
            // activity never says that listening resumed.
            if !released && !store.listening().paused {
                return Ok(json!(store.listening()));
            }
            let next = Listening::from_request(released, seconds, std::time::Instant::now())
                .map_err(|error| fail(Code::BadRequest, error))?;
            Ok(json!(store.set_listening(next)))
        }
        Request::ListPanels => Ok(json!(store.panels())),
        Request::GetPanel { id } => store
            .panels()
            .into_iter()
            .find(|panel| panel.id == id)
            .map(|panel| json!(panel))
            .ok_or_else(|| fail(Code::NotFound, "No panel has that id.")),
        Request::CreatePanel { panel } => {
            let panel = with_a_way_out(panel_input(panel, None, new_panel_id)?)?;
            let saved = store
                .save_panel(panel, Expect::Absent)
                .map_err(|refusal| Failure::from_refusal(refusal, "panel"))?;
            Ok(json!(saved))
        }
        Request::UpdatePanel {
            id,
            if_version,
            panel,
        } => {
            panel_actions::validate_panel_id(&id).map_err(|e| fail(Code::BadRequest, e))?;
            let panel = with_a_way_out(panel_input(panel, Some(&id), new_panel_id)?)?;
            let saved = store
                .save_panel(panel, Expect::Version(if_version))
                .map_err(|refusal| Failure::from_refusal(refusal, "panel"))?;
            Ok(json!(saved))
        }
        Request::DeletePanel { id, if_version } => {
            // Read with the delete, which runs in turn with every other change.
            let before = store.panels();
            let menus = store.overrides();
            let extras = store.extras();
            store
                .delete_panel(&id, Expect::Version(if_version))
                .map_err(|refusal| Failure::from_refusal(refusal, "panel"))?;
            let missing = "has a tile that opened this panel. Selecting it now shows that the panel is missing.";
            let mut warnings: Vec<String> = before
                .iter()
                .filter(|panel| panel.id != id && opens(&panel.rows, &id))
                .map(|panel| format!("{} {missing}", panel.name))
                .collect();
            for &kind in builtin_panels::EDITABLE.iter() {
                if menus
                    .get(&builtin_panels::key(kind))
                    .is_some_and(|menu| opens(&menu.rows, &id))
                {
                    warnings.push(format!("The {} menu {missing}", kind.label()));
                }
            }
            for target in crate::panel_extras::ALL {
                if extras
                    .get(target.key())
                    .is_some_and(|around| opens(&around.rows, &id) || opens(&around.columns, &id))
                {
                    warnings.push(format!("The {} {missing}", target.label()));
                }
            }
            Ok(json!({ "deleted": id, "warnings": warnings }))
        }
        Request::ValidatePanel { panel } => {
            let panel = with_a_way_out(panel_input(panel, None, new_panel_id)?)?;
            // With permission, check it against the saved set too, so a
            // clashing name shows up before the change is made.
            let checked = if store.allowed() {
                custom_panels::plan_save(&store.panels(), panel, Expect::Anything)
                    .map(|(_, saved)| saved)
                    .map_err(|refusal| Failure::from_refusal(refusal, "panel"))?
            } else {
                let panel = panel.normalized();
                panel.validate().map_err(|e| fail(Code::Invalid, e))?;
                panel
            };
            Ok(json!({ "valid": true, "panel": checked }))
        }
        Request::ListExtras => {
            let extras = store.extras();
            Ok(json!(panel_extras::ALL.map(|target| extras_view(
                target,
                extras.get(target.key()).cloned().unwrap_or_default()
            ))))
        }
        Request::GetExtras { target } => {
            let target = extras_target(&target)?;
            Ok(extras_view(
                target,
                store
                    .extras()
                    .get(target.key())
                    .cloned()
                    .unwrap_or_default(),
            ))
        }
        Request::ValidateExtras { extras } => {
            Ok(json!({ "valid": true, "extras": extras_input(extras)? }))
        }
        Request::SetExtras {
            target,
            if_revision,
            extras,
        } => {
            let target = extras_target(&target)?;
            let extras = extras_input(extras)?;
            store
                .save_extras(target, extras.clone(), &if_revision)
                .map_err(|refusal| Failure::from_refusal(refusal, "extra tiles"))?;
            Ok(extras_view(target, extras))
        }
        Request::ListMenus => {
            let overrides = store.overrides();
            Ok(json!(builtin_panels::EDITABLE
                .iter()
                .map(|&kind| menu_summary(kind, &overrides))
                .collect::<Vec<_>>()))
        }
        Request::GetMenu { kind } => {
            let kind = menu_kind(&kind)?;
            let overrides = store.overrides();
            let mut view = menu_summary(kind, &overrides);
            let current = overrides
                .get(&builtin_panels::key(kind))
                .map(|panel| builtin_panels::upgraded(kind, panel))
                .unwrap_or_else(|| builtin_panels::default_document(kind));
            view["panel"] = json!(current);
            view["default"] = json!(builtin_panels::default_document(kind));
            Ok(view)
        }
        Request::SetMenu {
            kind,
            if_version,
            panel,
        } => {
            let kind = menu_kind(&kind)?;
            let id = builtin_panels::id(kind);
            let panel = panel_input(panel, Some(&id), String::new)?;
            let saved = store
                .save_menu(kind, panel, if_version)
                .map_err(|refusal| Failure::from_refusal(refusal, "menu"))?;
            // From the saved copy itself, so the version and the panel match.
            Ok(json!({
                "kind": builtin_panels::key(kind),
                "name": kind.label(),
                "version": saved.version,
                "rearranged": true,
                "panel": saved,
            }))
        }
        Request::ResetMenu { kind, if_version } => {
            let kind = menu_kind(&kind)?;
            store
                .reset_menu(kind, if_version)
                .map_err(|refusal| Failure::from_refusal(refusal, "menu"))?;
            Ok(menu_summary(kind, &BTreeMap::new()))
        }
    }
}

fn extras_target(key: &str) -> Result<Target, Failure> {
    Target::from_key(key).ok_or_else(|| {
        fail(
            Code::NotFound,
            "Extra tiles are supported on keyboard and mouse. Run switchify extras list.",
        )
    })
}

fn extras_view(target: Target, extras: PanelExtras) -> Value {
    json!({ "target": target.key(), "name": target.label(), "revision": extras.revision(), "extras": extras })
}

fn extras_input(value: Value) -> Result<PanelExtras, Failure> {
    let Value::Object(mut fields) = value else {
        return Err(fail(Code::Invalid, "Extra tiles must be a JSON object."));
    };
    // Require both collections so a missing field cannot silently remove tiles.
    for key in ["rows", "columns"] {
        let rows = fields.remove(key).ok_or_else(|| {
            fail(
                Code::Invalid,
                "Include both rows and columns, preserving the tiles you read.",
            )
        })?;
        let panel = panel_input(
            json!({ "name": "Extra tiles", "rows": rows }),
            Some("extras-input"),
            String::new,
        )?;
        fields.insert(key.into(), json!(panel.rows));
    }
    let extras: PanelExtras = serde_json::from_value(Value::Object(fields)).map_err(|error| {
        fail(
            Code::Invalid,
            format!(
                "Invalid extra tiles: {}",
                without_values(&error.to_string())
            ),
        )
    })?;
    let extras = extras.normalized();
    extras
        .validate()
        .map_err(|error| fail(Code::Invalid, error))?;
    Ok(extras)
}

/// A panel from another app must have a way out, a Back or Close tile, so
/// the switch user is never left on a page they cannot leave. The rule is
/// for other apps only, so panels already saved still load.
fn with_a_way_out(panel: CustomPanel) -> Result<CustomPanel, Failure> {
    // Anything else wrong is said first, as the editor would.
    panel
        .clone()
        .normalized()
        .validate()
        .map_err(|error| fail(Code::Invalid, error))?;
    let leaves = panel
        .rows
        .iter()
        .flatten()
        .any(|cell| matches!(cell.action, PanelAction::Back | PanelAction::Close));
    if leaves {
        Ok(panel)
    } else {
        Err(fail(
            Code::Invalid,
            "Add a Back or Close tile, so the panel can be left.",
        ))
    }
}

fn new_panel_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn menu_kind(key: &str) -> Result<Kind, Failure> {
    builtin_panels::kind_from_key(key).ok_or_else(|| {
        fail(
            Code::NotFound,
            "No built-in menu that can be rearranged has that name. Run switchify menus list to see them.",
        )
    })
}

fn menu_summary(kind: Kind, overrides: &BTreeMap<String, CustomPanel>) -> Value {
    let version = custom_panels::override_version(overrides, kind);
    json!({
        "kind": builtin_panels::key(kind),
        "name": kind.label(),
        "version": version,
        "rearranged": version > 0,
    })
}

fn opens(rows: &[Vec<custom_panels::Cell>], id: &str) -> bool {
    rows.iter().flatten().any(
        |cell| matches!(&cell.action, PanelAction::OpenCustomPanel { id: target } if target == id),
    )
}

/// Reads a panel as a tool sends it. The id comes from the request when it
/// names one; a new panel without one gets a fresh id. The store sets the
/// version, so any sent is ignored. A missing description is empty, a
/// missing width is one tile, and a missing or blank label is the action's
/// usual label.
fn panel_input(
    value: Value,
    fixed_id: Option<&str>,
    new_id: impl FnOnce() -> String,
) -> Result<CustomPanel, Failure> {
    let Value::Object(mut fields) = value else {
        return Err(fail(Code::Invalid, "The panel must be a JSON object."));
    };
    match (fixed_id, fields.get("id")) {
        (Some(id), Some(Value::String(given))) if given != id => {
            return Err(fail(
                Code::Invalid,
                "The panel's id is not the one the request names.",
            ));
        }
        (Some(id), _) => {
            fields.insert("id".into(), json!(id));
        }
        (None, None) => {
            fields.insert("id".into(), json!(new_id()));
        }
        (None, Some(Value::String(given)))
            if given.starts_with("builtin-") || given.starts_with("extras-") =>
        {
            return Err(fail(
                Code::Invalid,
                "Panel ids starting builtin- or extras- belong to the built-in menus and panels. Leave the id out and one is made.",
            ));
        }
        (None, Some(_)) => {}
    }
    fields.insert("version".into(), json!(1));
    fields.entry("description").or_insert_with(|| json!(""));
    let mut unlabelled = Vec::new();
    if let Some(Value::Array(rows)) = fields.get_mut("rows") {
        for (r, row) in rows.iter_mut().enumerate() {
            let Value::Array(cells) = row else { continue };
            for (c, cell) in cells.iter_mut().enumerate() {
                let Value::Object(cell) = cell else { continue };
                cell.entry("span").or_insert_with(|| json!(1));
                let blank = cell
                    .get("label")
                    .is_none_or(|label| label.as_str().is_some_and(|text| text.trim().is_empty()));
                if blank {
                    cell.insert("label".into(), json!(""));
                    unlabelled.push((r, c));
                }
            }
        }
    }
    let mut panel: CustomPanel = serde_json::from_value(Value::Object(fields)).map_err(|error| {
        fail(
            Code::Invalid,
            format!(
                "The panel is not in the shape Switchify PC reads: {}. Run switchify reference for the shape.",
                without_values(&error.to_string())
            ),
        )
    })?;
    for (r, c) in unlabelled {
        let cell = &mut panel.rows[r][c];
        cell.label = cell.action.label();
    }
    Ok(panel)
}

/// A JSON error with every value it echoes from the request replaced by
/// `"…"`, so a message never repeats text a tile would type. What serde
/// says it expected, and the name of a missing or repeated field, are the
/// app's own and stay.
fn without_values(message: &str) -> String {
    // serde names a missing or repeated field from the panel's own shape.
    if message.starts_with("missing field `") || message.starts_with("duplicate field `") {
        return redact(message, &['"']);
    }
    // serde names what it expected after the last " expected" (a value may
    // contain the words too); those names are the app's own and help, so
    // they stay. Before it, everything from the first quote of either kind
    // came from the request and goes, quotes inside it and all.
    let (sent, wanted) = match message.rfind(" expected") {
        Some(at) => message.split_at(at),
        None => (message, ""),
    };
    let mut out = match sent.find(['"', '`']) {
        // serde ends the sentence part with a comma; keep it.
        Some(at) => format!(
            "{}\"…\"{}",
            &sent[..at],
            if sent.ends_with(',') { "," } else { "" }
        ),
        None => sent.to_string(),
    };
    out.push_str(&redact(wanted, &['"']));
    out
}

/// `text` with each span between a pair of `quotes` replaced by `"…"`.
fn redact(text: &str, quotes: &[char]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if !quotes.contains(&c) {
            out.push(c);
            continue;
        }
        out.push_str("\"…\"");
        let mut escaped = false;
        for inner in chars.by_ref() {
            match inner {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                _ if inner == c => break,
                _ => {}
            }
        }
    }
    out
}

/// What a tool needs to build a panel: the limits, the shape of a panel,
/// every action a tile can take, the keys a key press may name, the tile
/// colours and the menus that can be rearranged. Built from the same code
/// that checks panels, so it cannot drift from it.
pub(crate) fn reference() -> Value {
    let colors: Vec<Value> = crate::panel_theme::TileColor::ALL
        .iter()
        .map(|color| json!(color))
        .collect();
    let menus: Vec<Value> = builtin_panels::EDITABLE
        .iter()
        .map(|&kind| json!({ "kind": builtin_panels::key(kind), "name": kind.label() }))
        .collect();
    let mut keys: Vec<String> = crate::key_press::named_keys()
        .iter()
        .map(|key| key.to_string())
        .collect();
    keys.push("A single letter or digit, such as \"C\" or \"7\"".into());
    let limits = json!({
        "panels": custom_panels::MAX_PANELS,
        "rows": custom_panels::MAX_ROWS,
        "tilesPerRow": custom_panels::MAX_CELLS_PER_ROW,
        "nameChars": custom_panels::MAX_NAME_CHARS,
        "descriptionChars": custom_panels::MAX_DESCRIPTION_CHARS,
        "labelChars": custom_panels::MAX_LABEL_CHARS,
        "tileWidth": custom_panels::MAX_SPAN,
        "actionsPerSequence": panel_actions::MAX_STEPS,
        "textChars": panel_actions::MAX_TEXT_CHARS,
        "keysPerPress": panel_actions::MAX_CHORD_KEYS,
    });
    let cell = json!({
        "type": "object",
        "required": ["action"],
        "additionalProperties": false,
        "properties": {
            "label": { "type": "string", "maxLength": custom_panels::MAX_LABEL_CHARS, "description": "What the tile says. Left out, the action's usual label." },
            "action": { "type": "object", "required": ["type"], "description": "Choose an entry under actions and fill in its parameter, or use a sequence." },
            "span": { "type": "integer", "minimum": 1, "maximum": custom_panels::MAX_SPAN, "description": "Width in normal tiles. Left out, 1." },
            "color": { "enum": colors, "description": "Left out, the panel's usual colour." },
            "showIcon": { "type": "boolean", "deprecated": true, "description": "Kept for older versions. Action icons are always enabled." },
        },
    });
    let panel = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "required": ["name", "rows"],
        "additionalProperties": false,
        "properties": {
            "id": { "type": "string", "pattern": "^[a-z0-9-]{1,64}$", "description": "Left out of a new panel, one is made." },
            "version": { "type": "integer", "description": "Set by Switchify PC; any value sent is ignored." },
            "name": { "type": "string", "minLength": 1, "maxLength": custom_panels::MAX_NAME_CHARS, "description": "Unique among the user's panels, ignoring case." },
            "description": { "type": "string", "maxLength": custom_panels::MAX_DESCRIPTION_CHARS },
            "rows": {
                "type": "array",
                "minItems": 1,
                "maxItems": custom_panels::MAX_ROWS,
                "items": { "type": "array", "minItems": 1, "maxItems": custom_panels::MAX_CELLS_PER_ROW, "items": cell },
            },
        },
    });
    json!({
        "protocol": PROTOCOL,
        "limits": limits,
        "abbreviations": crate::abbreviations::LIMITS,
        "listening": { "maxPauseSeconds": MAX_PAUSE_SECONDS },
        "panel": panel,
        "extras": {
            "targets": panel_extras::ALL.map(|target| target.key()),
            "maxRows": panel_extras::MAX_ROWS,
            "maxColumns": panel_extras::MAX_COLUMNS,
            "maxTilesPerRow": custom_panels::MAX_CELLS_PER_ROW,
            "maxTilesPerColumn": panel_extras::MAX_COLUMN_CELLS,
            "schema": {
                "type": "object", "required": ["rows", "columns"], "additionalProperties": false,
                "properties": {
                    "rows": { "type": "array", "maxItems": panel_extras::MAX_ROWS, "items": { "type": "array", "minItems": 1, "maxItems": custom_panels::MAX_CELLS_PER_ROW, "items": cell } },
                    "columns": { "type": "array", "maxItems": panel_extras::MAX_COLUMNS, "items": { "type": "array", "minItems": 1, "maxItems": panel_extras::MAX_COLUMN_CELLS, "items": cell } }
                }
            }
        },
        "sequence": {
            "example": {"type":"sequence","steps":[{"type":"command","command":"copy"},{"type":"key","keys":["Enter"]}]},
            "description": "Use two or more single actions in order. Keys without repeat or hold, text, click, scroll and commands are allowed. Volume up and down, dictation, shut down and restart must run alone."
        },
        "actions": panel_actions::search(""),
        "openablePanels": panel_actions::openable_panels(),
        "keys": keys,
        "tileColors": colors,
        "menus": menus,
        "rules": [
            "Every panel needs a way out: a Back or Close tile. A rearranged menu must keep one too, and Home must keep Close and Scanning.",
            "Use prediction on custom panels or keyboard extras for one suggestion per tile in reading order. Use predictions on keyboard extras to open the full list.",
            "Tiles in a row share the row's width by their span.",
            "Open custom panel tiles name another panel by its id, as panels create or panels list returned it; the id panels validate shows is only a placeholder. Create the panel being opened first. Selecting a tile whose panel was deleted shows that the panel is missing.",
            "Set hold to true on a single key to hold it down until a switch stops it. Leave repeat off.",
            "A key press lists its keys in order, modifiers first, such as {\"type\": \"key\", \"keys\": [\"Ctrl\", \"Enter\"]}.",
            "To rearrange a menu, edit the panel that menus get returns and send it to menus set with --if-version set to the outer version, 0 while the menu is as shipped.",
        ],
    })
}

/// The app behind the handler: the panel store, the user's permission and
/// the marks the Panels page shows.
struct AppStore(AppHandle);

impl Store for AppStore {
    fn abbreviations(
        &self,
        action: crate::abbreviations::Action,
    ) -> Result<Vec<crate::abbreviations::Entry>, Failure> {
        crate::abbreviations::execute(action)
    }
    fn allowed(&self) -> bool {
        self.0
            .state::<crate::state::AppModel>()
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .state
            .settings
            .other_apps_edit_panels
    }
    fn listening(&self) -> ListeningState {
        (&self.0.state::<crate::state::AppModel>().snapshot()).into()
    }
    fn set_listening(&self, next: Listening) -> ListeningState {
        let model = self.0.state::<crate::state::AppModel>();
        (&crate::set_switch_keys_released_inner(&self.0, &model, next)).into()
    }
    fn app_version(&self) -> String {
        self.0.package_info().version.to_string()
    }
    fn panels(&self) -> Vec<CustomPanel> {
        custom_panels::list(&self.0)
    }
    fn overrides(&self) -> BTreeMap<String, CustomPanel> {
        custom_panels::overrides(&self.0)
    }
    fn save_panel(&self, panel: CustomPanel, expect: Expect) -> Result<CustomPanel, Refusal> {
        let saved = custom_panels::save_expecting(&self.0, panel, expect)?;
        outside_changes::record(
            &self.0,
            Change::Panel {
                id: saved.id.clone(),
                version: saved.version,
            },
        );
        Ok(saved)
    }
    fn delete_panel(&self, id: &str, expect: Expect) -> Result<(), Refusal> {
        custom_panels::delete_expecting(&self.0, id, expect)?;
        outside_changes::record(&self.0, Change::PanelForgotten { id: id.into() });
        Ok(())
    }
    fn save_menu(
        &self,
        kind: Kind,
        panel: CustomPanel,
        expected: u32,
    ) -> Result<CustomPanel, Refusal> {
        let saved = custom_panels::save_override_expecting(&self.0, kind, panel, Some(expected))?;
        outside_changes::record(
            &self.0,
            Change::Menu {
                key: builtin_panels::key(kind),
                version: saved.version,
            },
        );
        Ok(saved)
    }
    fn extras(&self) -> crate::panel_extras::Extras {
        custom_panels::extras(&self.0)
    }
    fn save_extras(
        &self,
        target: Target,
        extras: PanelExtras,
        expected: &str,
    ) -> Result<(), Refusal> {
        let revision = extras.revision();
        custom_panels::save_extras_expecting(&self.0, target, extras, Some(expected))?;
        outside_changes::record(
            &self.0,
            Change::Extras {
                key: target.key().into(),
                revision,
            },
        );
        Ok(())
    }
    fn dispatch(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        self.0.run_on_main_thread(job).is_ok()
    }
    fn reset_menu(&self, kind: Kind, expected: u32) -> Result<(), Refusal> {
        if !custom_panels::reset_override_expecting(&self.0, kind, Some(expected))? {
            // Already as shipped: nothing changed, so nothing to mark.
            return Ok(());
        }
        outside_changes::record(
            &self.0,
            Change::Menu {
                key: builtin_panels::key(kind),
                version: 0,
            },
        );
        Ok(())
    }
}

/// Reads one length-prefixed frame of at most `limit` bytes. `None` when it
/// is larger, so the caller can say so.
async fn read_frame<S: AsyncRead + Unpin>(
    stream: &mut S,
    limit: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).await?;
    let size = frame_length(header);
    if size == 0 || size > limit {
        return Ok(None);
    }
    let mut bytes = vec![0u8; size];
    stream.read_exact(&mut bytes).await?;
    Ok(Some(bytes))
}

async fn write_frame<S: AsyncWrite + Unpin>(stream: &mut S, bytes: &[u8]) -> io::Result<()> {
    let framed = frame(bytes).ok_or_else(|| io::Error::other("reply too large"))?;
    stream.write_all(&framed).await?;
    stream.flush().await
}

async fn dispatch_request(store: Arc<dyn Store>, bytes: Vec<u8>, timeout: Duration) -> Value {
    let (done, answer) = tokio::sync::oneshot::channel();
    // A stalled main thread can outlive many connections. Release the
    // request body with the connection even if the job is still queued.
    let body = Arc::new(bytes);
    let pending = Arc::downgrade(&body);
    let handler = store.clone();
    // Check the deadline on the main thread as well. A stalled runtime
    // may resume the queued job before the timeout future gets polled.
    let deadline = tokio::time::Instant::now() + timeout;
    let queued = store.dispatch(Box::new(move || {
        if done.is_closed() || tokio::time::Instant::now() >= deadline {
            return;
        }
        if let Some(bytes) = pending.upgrade() {
            let _ = done.send(handle(&*handler, &bytes));
        }
    }));
    match tokio::time::timeout_at(deadline, answer).await {
        Ok(Ok(reply)) if queued => reply,
        _ if queued && tokio::time::Instant::now() >= deadline => json!({
            "ok": false,
            "error": fail(Code::Failed, "Switchify PC did not finish in time. Check saved changes before retrying."),
        }),
        _ => json!({
            "ok": false,
            "error": fail(Code::Failed, "Switchify PC is closing."),
        }),
    }
}

/// Serves one connection: one request, one reply.
async fn serve_connection<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    store: Arc<dyn Store>,
    timeout: Duration,
) -> io::Result<()> {
    let request = tokio::time::timeout(timeout, read_frame(&mut stream, MAX_REQUEST))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "no request"))??;
    let reply = match request {
        Some(bytes) => {
            // One frame per connection. Check for a caller that left while
            // the frame was buffered, then watch for EOF while it is queued.
            let mut extra = [0];
            tokio::select! {
                biased;
                read = stream.read(&mut extra) => {
                    return Err(match read? {
                        0 => io::Error::new(io::ErrorKind::UnexpectedEof, "caller disconnected"),
                        _ => io::Error::new(io::ErrorKind::InvalidData, "unexpected second frame"),
                    });
                }
                reply = dispatch_request(store, bytes, timeout) => reply,
            }
        }
        None => json!({
            "ok": false,
            "error": fail(Code::BadRequest, "The request is empty or too large."),
        }),
    };
    let bytes = serde_json::to_vec(&reply).map_err(io::Error::other)?;
    // A tool that stops reading is let go too.
    tokio::time::timeout(timeout, write_frame(&mut stream, &bytes))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "reply not read"))?
}

/// Most tools served at once; more wait their turn.
const MAX_CONNECTIONS: usize = 16;

/// Whether the app is answering the command-line tool, for Settings.
static LISTENING: AtomicBool = AtomicBool::new(false);

pub(crate) fn listening() -> bool {
    LISTENING.load(Ordering::SeqCst)
}

/// What the log says when the app cannot answer other apps. Nothing about
/// the request goes with it, so nothing a panel holds is ever logged.
const UNREACHABLE: &str = "Switchify PC: other apps cannot reach the panels on this computer.";

/// Notes that listening stopped, for Settings and the log. Only ever an
/// error: a listener that is running never returns.
#[cfg_attr(
    not(any(windows, target_os = "macos")),
    expect(dead_code, reason = "only Windows and macOS listen")
)]
fn report(listening: io::Result<()>) {
    if listening.is_err() {
        LISTENING.store(false, Ordering::SeqCst);
        eprintln!("{UNREACHABLE}");
    }
}

/// Starts answering the command-line tool. Failing to listen, such as when
/// another copy of the app is already answering, leaves the app working.
pub(crate) fn install(app: &AppHandle) {
    let store: Arc<dyn Store> = Arc::new(AppStore(app.clone()));
    #[cfg(windows)]
    tauri::async_runtime::spawn(async move {
        use switchify_panel_ipc::windows::{current_user_sid, pipe_name};
        report(match current_user_sid() {
            Ok(sid) => pipe::listen(&pipe_name(&sid), store, REQUEST_TIMEOUT).await,
            Err(error) => Err(error),
        });
    });
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn(async move {
            report(match switchify_panel_ipc::macos::socket_path() {
                Ok(path) => socket::listen(&path, store, REQUEST_TIMEOUT).await,
                Err(error) => Err(error),
            });
        });
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = store;
}

#[cfg(windows)]
mod pipe {
    use super::*;
    use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

    /// Which instance of the pipe is being made.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(super) enum Instance {
        /// The first: the pipe must not exist yet.
        First,
        /// One more for the next tool, on the pipe this app made.
        Next,
    }

    /// One pipe instance that only this user and SYSTEM can open, refusing
    /// clients on other computers. The first instance must be new, so the
    /// app never answers on a pipe another program made first. A later
    /// instance joins whatever pipe has the name, whose security its first
    /// instance set; if the name was lost for a moment and another user made
    /// it, the pipe is theirs, so it is refused.
    pub(super) fn create(name: &str, instance: Instance) -> io::Result<NamedPipeServer> {
        let security = crate::windows_worker_launch::owned_by_user()?;
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: security.descriptor(),
            bInheritHandle: 0,
        };
        // SAFETY: the attributes and the descriptor they point to outlive the call.
        let server = unsafe {
            ServerOptions::new()
                .first_pipe_instance(instance == Instance::First)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
        }?;
        let user = switchify_panel_ipc::windows::current_user_sid()?;
        if owner_of(&server).as_deref() != Some(user.as_str()) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the pipe belongs to someone else",
            ));
        }
        Ok(server)
    }

    /// The user who owns the pipe an instance belongs to.
    pub(super) fn owner_of(pipe: &impl std::os::windows::io::AsHandle) -> Option<String> {
        switchify_panel_ipc::windows::owner_of(pipe.as_handle())
    }

    pub(super) async fn listen(
        name: &str,
        store: Arc<dyn Store>,
        timeout: Duration,
    ) -> io::Result<()> {
        let mut server = create(name, Instance::First)?;
        let limit = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
        LISTENING.store(true, Ordering::SeqCst);
        loop {
            let connected = server.connect().await;
            // Serve this tool first: while it is connected the pipe's name
            // stays, so others are told to wait rather than that the app is
            // not running. One tool going wrong, such as one stopped as it
            // connected, never stops the others: its instance is dropped.
            if connected.is_ok() {
                let store = store.clone();
                let permit = limit.clone().acquire_owned().await;
                tokio::spawn(async move {
                    // The tool sees its own failure; logging it could say
                    // nothing useful without the request, which stays private.
                    let _ = serve_connection(server, store, timeout).await;
                    drop(permit);
                });
            } else {
                drop(server);
            }
            let mut failures = 0u32;
            server = loop {
                match create(name, Instance::Next) {
                    Ok(next) => {
                        LISTENING.store(true, Ordering::SeqCst);
                        break next;
                    }
                    // Another user made the pipe in a gap: never answer on it.
                    Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                        return Err(error);
                    }
                    Err(_) => {
                        failures += 1;
                        if failures == 20 {
                            LISTENING.store(false, Ordering::SeqCst);
                            eprintln!("{UNREACHABLE}");
                        }
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            };
        }
    }
}

#[cfg(target_os = "macos")]
mod socket {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use tokio::net::UnixListener;

    /// Makes room for the socket at `path`: only a socket of this user's
    /// that no one answers is replaced, never a file or someone else's
    /// socket, and never a copy of the app that is still answering.
    fn clear_the_way(path: &Path) -> io::Result<()> {
        use std::os::unix::fs::{FileTypeExt, MetadataExt};
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let Ok(existing) = std::fs::symlink_metadata(path) else {
            return Ok(());
        };
        // SAFETY: geteuid has no preconditions.
        let own = existing.uid() == unsafe { libc::geteuid() };
        if !existing.file_type().is_socket() || !own {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "something else has the socket's name",
            ));
        }
        if std::os::unix::net::UnixStream::connect(path).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "another copy is answering",
            ));
        }
        std::fs::remove_file(path)
    }

    /// Listens on `path`, readable and writable by this user alone, and
    /// answers only processes running as this user. A socket left by a copy
    /// of the app that has quit is replaced; one still answering is not.
    pub(super) async fn listen(
        path: &Path,
        store: Arc<dyn Store>,
        timeout: Duration,
    ) -> io::Result<()> {
        // Checking what has the name blocks, so it runs off the async threads.
        let checked = path.to_owned();
        tokio::task::spawn_blocking(move || clear_the_way(&checked))
            .await
            .map_err(io::Error::other)??;
        let listener = UnixListener::bind(path)?;
        // One call, made before the first accept: the socket is private
        // before any tool is answered, and the folder is the user's alone.
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        let limit = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
        LISTENING.store(true, Ordering::SeqCst);
        // SAFETY: geteuid has no preconditions.
        let uid = unsafe { libc::geteuid() };
        loop {
            // A failed accept, such as one aborted by the tool or a brief
            // shortage of file handles, never stops the others.
            let Ok((stream, _)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            };
            if !stream.peer_cred().is_ok_and(|peer| peer.uid() == uid) {
                continue;
            }
            let store = store.clone();
            let permit = limit.clone().acquire_owned().await;
            tokio::spawn(async move {
                // As on Windows, the tool sees its own failure.
                let _ = serve_connection(stream, store, timeout).await;
                drop(permit);
            });
        }
    }
}

#[cfg(test)]
mod tests;
