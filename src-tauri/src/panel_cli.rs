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
//! exactly as for a local edit. Panel contents, including the text tiles
//! type, are never logged.
use crate::{
    builtin_panels,
    custom_panels::{self, CustomPanel, Expect, Refusal},
    outside_changes::{self, Change},
    panel_actions::{self, PanelAction},
    scan_menu::Kind,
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
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Raised when a request or reply changes in a way an older tool would
/// misread. The tool reports it with `switchify status`.
pub const PROTOCOL: u32 = 1;
/// Largest request frame. A full panel is a few tens of kilobytes.
pub const MAX_REQUEST: usize = 1024 * 1024;
/// How long a connected tool has to send its request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
/// The socket's file name in the app's configuration folder (macOS).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const SOCKET_NAME: &str = "com.enaboapps.switchify.pc.panels.sock";

/// Where the socket lives on macOS: the user's private temporary folder,
/// which the system makes for each user and no one else can write to. The
/// tool finds it the same way. It is short, unlike the app's configuration
/// folder, so the path stays inside a socket path's 104 bytes.
#[cfg(target_os = "macos")]
pub fn socket_path() -> io::Result<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut buffer = vec![0u8; 1024];
    // SAFETY: the buffer is writable for its whole length.
    let length = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_TEMP_DIR,
            buffer.as_mut_ptr().cast(),
            buffer.len(),
        )
    };
    if length == 0 || length > buffer.len() {
        return Err(io::Error::other("no private temporary folder"));
    }
    buffer.truncate(length - 1);
    Ok(std::path::PathBuf::from(std::ffi::OsString::from_vec(buffer)).join(SOCKET_NAME))
}

/// The pipe's name for a user, by their security identifier (Windows).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn pipe_name(sid: &str) -> String {
    format!(r"\\.\pipe\com.enaboapps.switchify.pc.panels.{sid}")
}

/// One request. `ifVersion` is the version the caller read; a change is
/// refused when the saved copy has moved on since.
#[derive(Debug, Deserialize)]
#[serde(
    tag = "op",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Request {
    Status,
    Reference,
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
        #[serde(default)]
        if_version: Option<u32>,
    },
}

impl Request {
    /// Whether the request reads or changes the user's panels, which needs
    /// their permission. Status, the reference and checking a panel do not.
    fn touches_panels(&self) -> bool {
        !matches!(
            self,
            Self::Status | Self::Reference | Self::ValidatePanel { .. }
        )
    }
}

/// Why a request failed, as the tool maps it to an exit code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Code {
    BadRequest,
    NotAllowed,
    Invalid,
    NotFound,
    Conflict,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    pub code: Code,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_version: Option<u32>,
}

fn fail(code: Code, message: impl Into<String>) -> Failure {
    Failure {
        code,
        message: message.into(),
        current_version: None,
    }
}

const NOT_ALLOWED: &str = "Switchify PC does not let other apps edit panels on this computer. Turn on Let other apps edit my panels in Settings, Other apps.";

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
            Refusal::Failed(_) => fail(
                Code::Failed,
                format!("Switchify PC could not save the {what}."),
            ),
        }
    }
}

/// What the handler needs from the app, so tests can run it without one.
pub trait Store: Send + Sync {
    /// Whether the user lets other apps read and change panels.
    fn allowed(&self) -> bool;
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
    fn reset_menu(&self, kind: Kind, expected: Option<u32>) -> Result<(), Refusal>;
    /// The extra rows around the mouse panel's and the keyboard's keys.
    fn extras(&self) -> crate::panel_extras::Extras {
        Default::default()
    }
    /// Runs `job` where every other panel change runs. The app runs it on
    /// the main thread, in turn with the in-app editor, settings sync,
    /// Settings and the scanner, so a request sees and leaves the panels
    /// as a whole and the permission it checked cannot change under it.
    /// False when it cannot run, such as while the app closes.
    fn dispatch(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        job();
        true
    }
}

/// Answers one request frame with one reply.
pub fn handle(store: &dyn Store, bytes: &[u8]) -> Value {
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
    if request.touches_panels() && !store.allowed() {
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
pub fn reference() -> Value {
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
        "textChars": panel_actions::MAX_TEXT_CHARS,
        "keysPerPress": panel_actions::MAX_CHORD_KEYS,
    });
    let cell = json!({
        "type": "object",
        "required": ["action"],
        "additionalProperties": false,
        "properties": {
            "label": { "type": "string", "maxLength": custom_panels::MAX_LABEL_CHARS, "description": "What the tile says. Left out, the action's usual label." },
            "action": { "type": "object", "required": ["type"], "description": "One of the actions under actions, with its parameter filled in." },
            "span": { "type": "integer", "minimum": 1, "maximum": custom_panels::MAX_SPAN, "description": "Width in normal tiles. Left out, 1." },
            "color": { "enum": colors, "description": "Left out, the panel's usual colour." },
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
        "panel": panel,
        "actions": panel_actions::search(""),
        "openablePanels": panel_actions::openable_panels(),
        "keys": keys,
        "tileColors": colors,
        "menus": menus,
        "rules": [
            "Every panel needs a way out: a Back or Close tile. A rearranged menu must keep one too, and Home must keep Close and Scanning.",
            "Tiles in a row share the row's width by their span.",
            "Open custom panel tiles name another panel by its id, as panels create or panels list returned it; the id panels validate shows is only a placeholder. Create the panel being opened first. Selecting a tile whose panel was deleted shows that the panel is missing.",
            "A key press lists its keys in order, modifiers first, such as {\"type\": \"key\", \"keys\": [\"Ctrl\", \"Enter\"]}.",
            "To rearrange a menu, edit the panel that menus get returns and send it to menus set with --if-version set to the outer version, 0 while the menu is as shipped.",
        ],
    })
}

/// The app behind the handler: the panel store, the user's permission and
/// the marks the Panels page shows.
struct AppStore(AppHandle);

impl Store for AppStore {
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
    fn dispatch(&self, job: Box<dyn FnOnce() + Send>) -> bool {
        self.0.run_on_main_thread(job).is_ok()
    }
    fn reset_menu(&self, kind: Kind, expected: Option<u32>) -> Result<(), Refusal> {
        if !custom_panels::reset_override_expecting(&self.0, kind, expected)? {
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
    let mut size = [0u8; 4];
    stream.read_exact(&mut size).await?;
    let size = u32::from_be_bytes(size) as usize;
    if size == 0 || size > limit {
        return Ok(None);
    }
    let mut bytes = vec![0u8; size];
    stream.read_exact(&mut bytes).await?;
    Ok(Some(bytes))
}

async fn write_frame<S: AsyncWrite + Unpin>(stream: &mut S, bytes: &[u8]) -> io::Result<()> {
    let size = u32::try_from(bytes.len()).map_err(|_| io::Error::other("reply too large"))?;
    stream.write_all(&size.to_be_bytes()).await?;
    stream.write_all(bytes).await?;
    stream.flush().await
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
            let (done, answer) = tokio::sync::oneshot::channel();
            let handler = store.clone();
            let queued = store.dispatch(Box::new(move || {
                let _ = done.send(handle(&*handler, &bytes));
            }));
            match answer.await {
                Ok(reply) if queued => reply,
                _ => json!({
                    "ok": false,
                    "error": fail(Code::Failed, "Switchify PC is closing."),
                }),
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

pub fn listening() -> bool {
    LISTENING.load(Ordering::SeqCst)
}

/// Starts answering the command-line tool. Failing to listen, such as when
/// another copy of the app is already answering, leaves the app working.
pub fn install(app: &AppHandle) {
    let store: Arc<dyn Store> = Arc::new(AppStore(app.clone()));
    #[cfg(windows)]
    tauri::async_runtime::spawn(async move {
        let listening = match crate::windows_worker_launch::current_user_sid() {
            Ok(sid) => pipe::listen(&pipe_name(&sid), store, REQUEST_TIMEOUT).await,
            Err(error) => Err(error),
        };
        if listening.is_err() {
            LISTENING.store(false, Ordering::SeqCst);
            eprintln!("Switchify PC: other apps cannot reach the panels on this computer.");
        }
    });
    #[cfg(target_os = "macos")]
    {
        tauri::async_runtime::spawn(async move {
            let listening = match socket_path() {
                Ok(path) => socket::listen(&path, store, REQUEST_TIMEOUT).await,
                Err(error) => Err(error),
            };
            if listening.is_err() {
                LISTENING.store(false, Ordering::SeqCst);
                eprintln!("Switchify PC: other apps cannot reach the panels on this computer.");
            }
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

    /// One pipe instance that only this user and SYSTEM can open, refusing
    /// clients on other computers. The first instance must be new, so the
    /// app never answers on a pipe another program made first. A later
    /// instance joins whatever pipe has the name, whose security its first
    /// instance set; if the name was lost for a moment and another user made
    /// it, the pipe is theirs, so it is refused.
    pub(super) fn create(name: &str, first: bool) -> io::Result<NamedPipeServer> {
        let security = crate::windows_worker_launch::owned_by_user()?;
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: security.descriptor(),
            bInheritHandle: 0,
        };
        // SAFETY: the attributes and the descriptor they point to outlive the call.
        let server = unsafe {
            ServerOptions::new()
                .first_pipe_instance(first)
                .reject_remote_clients(true)
                .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
        }?;
        let user = crate::windows_worker_launch::current_user_sid()?;
        if owner_of(&server).as_deref() != Some(user.as_str()) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "the pipe belongs to someone else",
            ));
        }
        Ok(server)
    }

    /// The user who owns the pipe an instance belongs to.
    pub(super) fn owner_of(pipe: &impl std::os::windows::io::AsRawHandle) -> Option<String> {
        use windows_sys::Win32::{
            Foundation::LocalFree,
            Security::{
                Authorization::{ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT},
                OWNER_SECURITY_INFORMATION,
            },
        };
        let mut owner = std::ptr::null_mut();
        let mut descriptor = std::ptr::null_mut();
        // SAFETY: the handle is open for the call; the outputs are freed below.
        let status = unsafe {
            GetSecurityInfo(
                pipe.as_raw_handle(),
                SE_KERNEL_OBJECT,
                OWNER_SECURITY_INFORMATION,
                &mut owner,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut descriptor,
            )
        };
        if status != 0 {
            return None;
        }
        let mut text = std::ptr::null_mut();
        // SAFETY: `owner` points into `descriptor`, which is still alive.
        let sid = unsafe {
            if ConvertSidToStringSidW(owner, &mut text) == 0 {
                None
            } else {
                let length = (0..).take_while(|&i| *text.add(i) != 0).count();
                let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
                LocalFree(text.cast());
                Some(sid)
            }
        };
        // SAFETY: allocated by GetSecurityInfo.
        unsafe { LocalFree(descriptor) };
        sid
    }

    pub(super) async fn listen(
        name: &str,
        store: Arc<dyn Store>,
        timeout: Duration,
    ) -> io::Result<()> {
        let mut server = create(name, true)?;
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
                    let _ = serve_connection(server, store, timeout).await;
                    drop(permit);
                });
            } else {
                drop(server);
            }
            let mut failures = 0u32;
            server = loop {
                match create(name, false) {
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
                            eprintln!(
                                "Switchify PC: other apps cannot reach the panels at the moment."
                            );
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

    /// Listens on `path`, readable and writable by this user alone, and
    /// answers only processes running as this user. A socket left by a copy
    /// of the app that has quit is replaced; one still answering is not.
    pub(super) async fn listen(
        path: &Path,
        store: Arc<dyn Store>,
        timeout: Duration,
    ) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        if let Ok(existing) = std::fs::symlink_metadata(path) {
            use std::os::unix::fs::{FileTypeExt, MetadataExt};
            // Only a socket of this user's that no one answers is replaced.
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
            std::fs::remove_file(path)?;
        }
        let listener = UnixListener::bind(path)?;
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
                let _ = serve_connection(stream, store, timeout).await;
                drop(permit);
            });
        }
    }
}

#[cfg(test)]
mod tests;
