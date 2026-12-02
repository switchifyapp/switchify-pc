//! User-built scanning panels: the saved shape, its limits, the local store
//! and the per-id merge used by settings sync. No native windows or input.
use crate::panel_actions::{self, PanelAction};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Mutex,
};
use tauri::{AppHandle, Emitter, Manager};

pub const EVENT: &str = "custom-panels-changed";
pub const MAX_PANELS: usize = 32;
pub const MAX_ROWS: usize = 12;
pub const MAX_CELLS_PER_ROW: usize = 8;
pub const MAX_NAME_CHARS: usize = 50;
pub const MAX_DESCRIPTION_CHARS: usize = 200;
pub const MAX_LABEL_CHARS: usize = 40;
/// Widest a tile may be, in units of a normal tile.
pub const MAX_SPAN: u8 = 4;
/// Version 2 added the built-in menu overrides and the extra rows on the
/// mouse panel and the keyboard; version 3 added tile colours. Older files
/// still load.
const STORE_SCHEMA: u32 = 3;

/// One tile. The label is what people read; the action is what Select does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cell {
    pub label: String,
    pub action: PanelAction,
    /// Width in units of a normal tile, 1 to 4. The row shares its width
    /// out by span. An integer, so the synced document round-trips exactly.
    pub span: u8,
    /// A colour for the tile's face. Left out of the saved tile when unset,
    /// so a panel without colours is written exactly as it always was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<crate::panel_theme::TileColor>,
}

/// A saved panel. `version` rises on every change so other computers and
/// caches notice; `rows` are ragged, each row sharing its width by span.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomPanel {
    pub id: String,
    pub version: u32,
    pub name: String,
    pub description: String,
    pub rows: Vec<Vec<Cell>>,
}

impl Cell {
    /// Checks one tile. `place` names it in any error.
    pub fn validate(&self, place: &str) -> Result<(), String> {
        let label = self.label.trim();
        if label.is_empty() {
            return Err(format!("{place}: give the tile a label."));
        }
        if label.chars().count() > MAX_LABEL_CHARS {
            return Err(format!(
                "{place}: labels use {MAX_LABEL_CHARS} characters or fewer."
            ));
        }
        if label.chars().any(|c| c.is_control() && c != '\n') {
            return Err(format!("{place}: the label has unusable characters."));
        }
        if !(1..=MAX_SPAN).contains(&self.span) {
            return Err(format!("{place}: tile width is 1 to {MAX_SPAN}."));
        }
        self.action
            .validate()
            .map_err(|error| format!("{place}: {error}"))
    }
}

impl CustomPanel {
    /// Everything except the version, which the store owns.
    pub fn same_content(&self, other: &Self) -> bool {
        self.name == other.name && self.description == other.description && self.rows == other.rows
    }

    /// Checks the panel alone. Links to panels that do not exist are allowed
    /// (a linked panel may be deleted, or arrive later from sync); the
    /// runtime reports them when selected.
    pub fn validate(&self) -> Result<(), String> {
        panel_actions::validate_panel_id(&self.id)?;
        if self.version == 0 {
            return Err("Panel version must be 1 or more.".into());
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the panel a name.".into());
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(format!(
                "Panel names use {MAX_NAME_CHARS} characters or fewer."
            ));
        }
        if name.chars().any(char::is_control) {
            return Err("The panel name has unusable characters.".into());
        }
        if self.description.chars().count() > MAX_DESCRIPTION_CHARS {
            return Err(format!(
                "Panel descriptions use {MAX_DESCRIPTION_CHARS} characters or fewer."
            ));
        }
        if self
            .description
            .chars()
            .any(|c| c.is_control() && c != '\n')
        {
            return Err("The panel description has unusable characters.".into());
        }
        if self.rows.is_empty() || self.rows.len() > MAX_ROWS {
            return Err(format!("A panel has 1 to {MAX_ROWS} rows."));
        }
        for (row_index, row) in self.rows.iter().enumerate() {
            if row.is_empty() || row.len() > MAX_CELLS_PER_ROW {
                return Err(format!(
                    "Row {} needs 1 to {MAX_CELLS_PER_ROW} tiles.",
                    row_index + 1
                ));
            }
            for (cell_index, cell) in row.iter().enumerate() {
                cell.validate(&format!("Row {}, tile {}", row_index + 1, cell_index + 1))?;
            }
        }
        Ok(())
    }

    /// Trims the fields people type so equal panels compare equal.
    pub fn normalized(mut self) -> Self {
        self.name = self.name.trim().into();
        self.description = self.description.trim().into();
        for cell in self.rows.iter_mut().flatten() {
            cell.label = cell.label.trim().into();
        }
        self
    }
}

/// Checks a whole set: each panel, the count, and unique ids and names.
pub fn validate_set(panels: &[CustomPanel]) -> Result<(), String> {
    if panels.len() > MAX_PANELS {
        return Err(format!("No more than {MAX_PANELS} panels can be saved."));
    }
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    for panel in panels {
        panel.validate()?;
        if !ids.insert(panel.id.as_str()) {
            return Err("Panel identity is invalid.".into());
        }
        if !names.insert(panel.name.trim().to_lowercase()) {
            return Err("Panel names must be unique.".into());
        }
    }
    Ok(())
}

/// The file on disk. Separate from app state so a panel edit never rewrites
/// pairing or settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Store {
    schema_version: u32,
    panels: Vec<CustomPanel>,
    /// Rearranged built-in menus, keyed by menu name (`builtin_panels::key`).
    #[serde(default)]
    overrides: BTreeMap<String, CustomPanel>,
    /// Extra rows on the mouse panel and the keyboard, by panel
    /// (`panel_extras::Target::key`).
    #[serde(default)]
    extras: crate::panel_extras::Extras,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            schema_version: STORE_SCHEMA,
            panels: Vec::new(),
            overrides: BTreeMap::new(),
            extras: BTreeMap::new(),
        }
    }
}

/// What the store holds: the user's panels, the rearranged menus and the
/// extra rows on the native panels.
#[derive(Debug, Clone, Default, PartialEq)]
struct Contents {
    panels: Vec<CustomPanel>,
    overrides: BTreeMap<String, CustomPanel>,
    extras: crate::panel_extras::Extras,
    /// The highest version each menu reached before it was put back as
    /// shipped, so the next rearrangement goes above it and a copy read
    /// before the reset never matches a newer one. Kept while the app runs;
    /// not saved.
    reset_floors: BTreeMap<String, u32>,
    /// The same for panels deleted, by id, so one made again with the same
    /// id never matches a version read from the one before.
    panel_floors: BTreeMap<String, u32>,
}

impl Contents {
    /// The lowest store version that can hold these contents, so an older
    /// build can still read the file after a rollback: 1 with only panels,
    /// 2 with rearranged menus or extra tiles, 3 once any tile has a colour.
    /// A build that cannot read a version sets the file aside untouched.
    fn schema(&self) -> u32 {
        let coloured = self
            .panels
            .iter()
            .chain(self.overrides.values())
            .flat_map(|panel| &panel.rows)
            .chain(
                self.extras
                    .values()
                    .flat_map(|extras| extras.rows.iter().chain(&extras.columns)),
            )
            .flatten()
            .any(|cell| cell.color.is_some());
        if coloured {
            STORE_SCHEMA
        } else if self.overrides.is_empty() && self.extras.is_empty() {
            1
        } else {
            2
        }
    }
}

pub struct Controller {
    contents: Mutex<Contents>,
}

fn path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join("panels.json"))
}

/// Reads the saved panels, dropping the file's contents if any panel is
/// invalid rather than running with a half-usable set.
fn load(bytes: &[u8]) -> Option<Contents> {
    let mut value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    // A file from a build that held only rows of extra tiles still loads.
    if let Some(extras) = value
        .get_mut("extras")
        .and_then(serde_json::Value::as_object_mut)
    {
        for panel in extras.values_mut() {
            if panel.is_array() {
                let rows = panel.take();
                *panel = serde_json::json!({ "rows": rows, "columns": [] });
            }
        }
    }
    let store: Store = serde_json::from_value(value).ok()?;
    if !(1..=STORE_SCHEMA).contains(&store.schema_version) {
        return None;
    }
    validate_set(&store.panels).ok()?;
    crate::builtin_panels::validate_overrides(&store.overrides).ok()?;
    crate::panel_extras::validate_all(&store.extras).ok()?;
    Some(Contents {
        panels: store.panels,
        overrides: store.overrides,
        extras: store.extras,
        reset_floors: BTreeMap::new(),
        panel_floors: BTreeMap::new(),
    })
}

/// Loads the saved panels. A file this build cannot use (damaged, or
/// written by a newer build) is set aside as `panels.json.bad` rather than
/// overwritten by the next save, so nothing is lost for good.
pub fn install(app: &AppHandle) {
    let contents = path(app).ok().and_then(|p| {
        let bytes = std::fs::read(&p).ok()?;
        let loaded = load(&bytes);
        if loaded.is_none() {
            let _ = std::fs::rename(&p, p.with_extension("json.bad"));
        }
        loaded
    });
    app.manage(Controller {
        contents: Mutex::new(contents.unwrap_or_default()),
    });
}

fn contents(app: &AppHandle) -> Contents {
    app.state::<Controller>()
        .contents
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

pub fn list(app: &AppHandle) -> Vec<CustomPanel> {
    contents(app).panels
}

/// The rearranged built-in menus, keyed by menu name.
pub fn overrides(app: &AppHandle) -> BTreeMap<String, CustomPanel> {
    contents(app).overrides
}

/// The extra rows on the mouse panel and the keyboard, keyed by panel.
pub fn extras(app: &AppHandle) -> crate::panel_extras::Extras {
    contents(app).extras
}

fn write(app: &AppHandle, contents: &Contents) -> Result<(), String> {
    let p = path(app)?;
    std::fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    let store = Store {
        schema_version: contents.schema(),
        panels: contents.panels.clone(),
        overrides: contents.overrides.clone(),
        extras: contents.extras.clone(),
    };
    let temp = p.with_extension("json.tmp");
    std::fs::write(
        &temp,
        serde_json::to_vec_pretty(&store).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    crate::storage::replace_file(&temp, &p)
}

/// Why a guarded change to the store was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The change is not valid; the text says why and never echoes typed text.
    Invalid(String),
    /// No panel has that id.
    NotFound,
    /// The saved copy is not the one the caller read. `current` is its
    /// version, or 0 when there is none.
    Conflict { current: u32 },
    /// The change could not be written.
    Failed(String),
}

impl Refusal {
    /// The sentence the in-app editor shows.
    pub(crate) fn message(&self) -> String {
        match self {
            Self::Invalid(message) | Self::Failed(message) => message.clone(),
            Self::NotFound => "That panel no longer exists.".into(),
            Self::Conflict { .. } => "That panel changed since it was read.".into(),
        }
    }
}

/// What a guarded change expects of the saved copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Expect {
    /// Whatever is saved, as the in-app editor saves.
    Anything,
    /// Nothing is saved with that id yet.
    Absent,
    /// The saved copy is at this version.
    Version(u32),
}

/// Checks `expect` against the saved copy's version, if there is one.
pub(crate) fn check_expectation(expect: Expect, saved: Option<u32>) -> Result<(), Refusal> {
    match (expect, saved) {
        (Expect::Anything, _) | (Expect::Absent, None) => Ok(()),
        (Expect::Absent, Some(current)) => Err(Refusal::Conflict { current }),
        (Expect::Version(_), None) => Err(Refusal::NotFound),
        (Expect::Version(wanted), Some(current)) if wanted == current => Ok(()),
        (Expect::Version(_), Some(current)) => Err(Refusal::Conflict { current }),
    }
}

/// Plans adding or replacing one panel in `panels`: returns the new set and
/// the panel as saved. The version becomes one above the saved copy's,
/// whatever the caller sent, so a stale editor can never lower it.
pub(crate) fn plan_save(
    panels: &[CustomPanel],
    panel: CustomPanel,
    expect: Expect,
) -> Result<(Vec<CustomPanel>, CustomPanel), Refusal> {
    plan_save_above(panels, panel, expect, 0)
}

/// As [`plan_save`]; a new panel starts above `floor`, the highest version
/// a deleted panel with its id reached.
pub(crate) fn plan_save_above(
    panels: &[CustomPanel],
    panel: CustomPanel,
    expect: Expect,
    floor: u32,
) -> Result<(Vec<CustomPanel>, CustomPanel), Refusal> {
    let mut panel = panel.normalized();
    let existing = panels.iter().position(|candidate| candidate.id == panel.id);
    check_expectation(expect, existing.map(|index| panels[index].version))?;
    // The store owns the version, so the editor may send any value.
    panel.version = existing.map_or(floor.saturating_add(1), |index| {
        panels[index].version.saturating_add(1)
    });
    panel.validate().map_err(Refusal::Invalid)?;
    if existing.is_none() && panels.len() >= MAX_PANELS {
        return Err(Refusal::Invalid(format!(
            "No more than {MAX_PANELS} panels can be saved."
        )));
    }
    let mut next = panels.to_vec();
    match existing {
        Some(index) => next[index] = panel.clone(),
        None => next.push(panel.clone()),
    }
    validate_set(&next).map_err(Refusal::Invalid)?;
    Ok((next, panel))
}

/// Plans removing one panel from `panels`.
pub(crate) fn plan_delete(
    panels: &[CustomPanel],
    id: &str,
    expect: Expect,
) -> Result<Vec<CustomPanel>, Refusal> {
    let Some(saved) = panels.iter().find(|panel| panel.id == id) else {
        return Err(Refusal::NotFound);
    };
    check_expectation(expect, Some(saved.version))?;
    Ok(panels
        .iter()
        .filter(|panel| panel.id != id)
        .cloned()
        .collect())
}

/// Plans saving a rearranged built-in menu. `expected` is the version of
/// the rearranged copy the caller read, 0 for the menu as shipped, or
/// `None` to save over whatever is there, as the in-app editor does.
/// `floor` is the highest version the menu reached before it was last put
/// back as shipped; the new version goes above it, so versions never repeat.
pub(crate) fn plan_override_save(
    overrides: &BTreeMap<String, CustomPanel>,
    kind: crate::scan_menu::Kind,
    panel: CustomPanel,
    expected: Option<u32>,
    floor: u32,
) -> Result<CustomPanel, Refusal> {
    let mut panel = panel.normalized();
    let current = override_version(overrides, kind);
    if let Some(wanted) = expected {
        if wanted != current {
            return Err(Refusal::Conflict { current });
        }
    }
    panel.version = current.max(floor).saturating_add(1);
    crate::builtin_panels::validate_edit(kind, &panel).map_err(Refusal::Invalid)?;
    Ok(panel)
}

/// Checks putting a built-in menu back as shipped: `expected` as for
/// [`plan_override_save`].
pub(crate) fn plan_override_reset(
    overrides: &BTreeMap<String, CustomPanel>,
    kind: crate::scan_menu::Kind,
    expected: Option<u32>,
) -> Result<(), Refusal> {
    let current = override_version(overrides, kind);
    match expected {
        Some(wanted) if wanted != current => Err(Refusal::Conflict { current }),
        _ => Ok(()),
    }
}

/// The version of a menu's rearranged copy, or 0 for the menu as shipped.
pub(crate) fn override_version(
    overrides: &BTreeMap<String, CustomPanel>,
    kind: crate::scan_menu::Kind,
) -> u32 {
    overrides
        .get(&crate::builtin_panels::key(kind))
        .map_or(0, |saved| saved.version)
}

fn lock(app: &AppHandle) -> std::sync::MutexGuard<'_, Contents> {
    app.state::<Controller>()
        .inner()
        .contents
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}

/// Writes `next` as the store's contents, then lets the scan runtime, the
/// window and settings sync know, as every local edit does.
fn commit(
    app: &AppHandle,
    mut current: std::sync::MutexGuard<'_, Contents>,
    next: Contents,
) -> Result<(), Refusal> {
    if next == *current {
        return Ok(());
    }
    write(app, &next).map_err(Refusal::Failed)?;
    *current = next;
    drop(current);
    crate::scanning_runtime::refresh_custom_panels(app);
    let _ = app.emit(EVENT, ());
    Ok(())
}

/// Adds or replaces one panel, as the in-app editor saves.
pub fn save(app: &AppHandle, panel: CustomPanel) -> Result<Vec<CustomPanel>, String> {
    save_expecting(app, panel, Expect::Anything).map_err(|refusal| refusal.message())?;
    Ok(list(app))
}

/// Adds or replaces one panel if the saved copy is as `expect` says.
/// Returns the panel as saved.
pub(crate) fn save_expecting(
    app: &AppHandle,
    panel: CustomPanel,
    expect: Expect,
) -> Result<CustomPanel, Refusal> {
    let current = lock(app);
    let floor = current.panel_floors.get(&panel.id).copied().unwrap_or(0);
    let (panels, saved) = plan_save_above(&current.panels, panel, expect, floor)?;
    let next = Contents {
        panels,
        ..current.clone()
    };
    commit(app, current, next)?;
    Ok(saved)
}

pub fn delete(app: &AppHandle, id: &str) -> Result<Vec<CustomPanel>, String> {
    delete_expecting(app, id, Expect::Anything).map_err(|refusal| refusal.message())?;
    Ok(list(app))
}

/// Removes one panel if the saved copy is as `expect` says.
pub(crate) fn delete_expecting(app: &AppHandle, id: &str, expect: Expect) -> Result<(), Refusal> {
    let current = lock(app);
    let panels = plan_delete(&current.panels, id, expect)?;
    let mut panel_floors = current.panel_floors.clone();
    if let Some(gone) = current.panels.iter().find(|panel| panel.id == id) {
        let floor = panel_floors.entry(id.to_string()).or_insert(0);
        *floor = (*floor).max(gone.version);
    }
    let next = Contents {
        panels,
        panel_floors,
        ..current.clone()
    };
    commit(app, current, next)
}

/// Replaces every panel with a synced set that `plan_replacement` prepared.
/// Settings sync announces the change itself once the whole apply is done.
pub fn replace(app: &AppHandle, panels: Vec<CustomPanel>) -> Result<(), String> {
    validate_set(&panels)?;
    let controller = app.state::<Controller>();
    let mut current = controller
        .contents
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    // Panels sync takes away, or takes back to an earlier version, stay
    // counted, so one made again never reuses a version.
    let mut panel_floors = current.panel_floors.clone();
    for old in &current.panels {
        if panels
            .iter()
            .find(|panel| panel.id == old.id)
            .is_none_or(|panel| panel.version < old.version)
        {
            let floor = panel_floors.entry(old.id.clone()).or_insert(0);
            *floor = (*floor).max(old.version);
        }
    }
    let next = Contents {
        panels,
        panel_floors,
        ..current.clone()
    };
    write(app, &next)?;
    *current = next;
    drop(current);
    crate::scanning_runtime::refresh_custom_panels(app);
    Ok(())
}

/// Saves a rearranged built-in menu, as the in-app editor saves.
pub fn save_override(
    app: &AppHandle,
    kind: crate::scan_menu::Kind,
    panel: CustomPanel,
) -> Result<(), String> {
    save_override_expecting(app, kind, panel, None)
        .map(|_| ())
        .map_err(|refusal| refusal.message())
}

/// Saves a rearranged built-in menu if it is still at `expected` (see
/// [`plan_override_save`]). The version rises above the saved copy's.
pub(crate) fn save_override_expecting(
    app: &AppHandle,
    kind: crate::scan_menu::Kind,
    panel: CustomPanel,
    expected: Option<u32>,
) -> Result<CustomPanel, Refusal> {
    let current = lock(app);
    let key = crate::builtin_panels::key(kind);
    let floor = current.reset_floors.get(&key).copied().unwrap_or(0);
    let saved = plan_override_save(&current.overrides, kind, panel, expected, floor)?;
    let mut next = current.clone();
    next.overrides
        .insert(crate::builtin_panels::key(kind), saved.clone());
    commit(app, current, next)?;
    Ok(saved)
}

/// Puts a built-in menu back as shipped.
pub fn reset_override(app: &AppHandle, kind: crate::scan_menu::Kind) -> Result<(), String> {
    reset_override_expecting(app, kind, None)
        .map(|_| ())
        .map_err(|refusal| refusal.message())
}

/// Puts a built-in menu back as shipped if it is still at `expected`.
/// Returns whether it was rearranged, so anything changed.
pub(crate) fn reset_override_expecting(
    app: &AppHandle,
    kind: crate::scan_menu::Kind,
    expected: Option<u32>,
) -> Result<bool, Refusal> {
    let current = lock(app);
    plan_override_reset(&current.overrides, kind, expected)?;
    let mut next = current.clone();
    let key = crate::builtin_panels::key(kind);
    let removed = next.overrides.remove(&key);
    let changed = removed.is_some();
    if let Some(removed) = removed {
        let floor = next.reset_floors.entry(key).or_insert(0);
        *floor = (*floor).max(removed.version);
    }
    commit(app, current, next)?;
    Ok(changed)
}

/// Replaces every rearranged menu with a synced set. Settings sync
/// announces the change itself once the whole apply is done.
pub fn replace_overrides(
    app: &AppHandle,
    overrides: BTreeMap<String, CustomPanel>,
) -> Result<(), String> {
    crate::builtin_panels::validate_overrides(&overrides)?;
    let controller = app.state::<Controller>();
    let mut current = controller
        .contents
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    // Versions a synced change takes away stay counted, so a menu
    // rearranged again later never reuses one.
    let mut reset_floors = current.reset_floors.clone();
    for (key, panel) in &current.overrides {
        if overrides
            .get(key)
            .is_none_or(|next| next.version < panel.version)
        {
            let floor = reset_floors.entry(key.clone()).or_insert(0);
            *floor = (*floor).max(panel.version);
        }
    }
    let next = Contents {
        overrides,
        reset_floors,
        ..current.clone()
    };
    write(app, &next)?;
    *current = next;
    drop(current);
    crate::scanning_runtime::refresh_custom_panels(app);
    Ok(())
}

/// Saves the extra tiles of one native panel. None takes the panel back to
/// its keys alone.
pub fn save_extras(
    app: &AppHandle,
    target: crate::panel_extras::Target,
    extras: crate::panel_extras::PanelExtras,
) -> Result<(), String> {
    let extras = extras.normalized();
    extras.validate()?;
    let controller = app.state::<Controller>();
    let mut current = controller
        .contents
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let mut next = current.clone();
    if extras.is_empty() {
        next.extras.remove(target.key());
    } else {
        next.extras.insert(target.key().into(), extras);
    }
    if next == *current {
        return Ok(());
    }
    write(app, &next)?;
    *current = next;
    drop(current);
    crate::scanning_runtime::refresh_custom_panels(app);
    let _ = app.emit(EVENT, ());
    Ok(())
}

/// Replaces the extra tiles of every native panel with a synced set.
/// Settings sync announces the change itself once the whole apply is done.
pub fn replace_extras(app: &AppHandle, extras: crate::panel_extras::Extras) -> Result<(), String> {
    crate::panel_extras::validate_all(&extras)?;
    let controller = app.state::<Controller>();
    let mut current = controller
        .contents
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let next = Contents {
        extras,
        ..current.clone()
    };
    write(app, &next)?;
    *current = next;
    drop(current);
    crate::scanning_runtime::refresh_custom_panels(app);
    Ok(())
}

/// Prepares synced overrides to replace `local`: validates them and keeps
/// versions moving forward. Returns `None` when nothing would change.
pub fn plan_override_replacement(
    local: &BTreeMap<String, CustomPanel>,
    incoming: BTreeMap<String, CustomPanel>,
) -> Result<Option<BTreeMap<String, CustomPanel>>, String> {
    let mut incoming: BTreeMap<String, CustomPanel> = incoming
        .into_iter()
        .map(|(key, panel)| (key, panel.normalized()))
        .collect();
    crate::builtin_panels::validate_overrides(&incoming)?;
    for (key, panel) in &mut incoming {
        if let Some(existing) = local.get(key) {
            panel.version = if existing.same_content(panel) {
                existing.version.max(panel.version)
            } else {
                panel.version.max(existing.version.saturating_add(1))
            };
        }
    }
    if incoming == *local {
        return Ok(None);
    }
    Ok(Some(incoming))
}

/// Three-way merge of rearranged menus, one menu at a time: a menu changed
/// on one side wins, changed on both the account wins, and an edit is never
/// lost to a reset on the other side.
pub fn merge_overrides(
    base_local: &BTreeMap<String, CustomPanel>,
    base_cloud: &BTreeMap<String, CustomPanel>,
    local: &BTreeMap<String, CustomPanel>,
    cloud: &BTreeMap<String, CustomPanel>,
) -> BTreeMap<String, CustomPanel> {
    let keys: std::collections::BTreeSet<&String> = local.keys().chain(cloud.keys()).collect();
    let changed = |a: Option<&CustomPanel>, b: Option<&CustomPanel>| match (a, b) {
        (Some(a), Some(b)) => !a.same_content(b),
        (None, None) => false,
        _ => true,
    };
    keys.into_iter()
        .filter_map(|key| {
            let (l, c) = (local.get(key), cloud.get(key));
            let local_changed = changed(l, base_local.get(key));
            let cloud_changed = changed(c, base_cloud.get(key));
            let mut chosen = match (local_changed, cloud_changed) {
                (false, _) => c.cloned(),
                (true, false) => l.cloned(),
                (true, true) => c.or(l).cloned(),
            }?;
            chosen.version = [l, c]
                .into_iter()
                .flatten()
                .map(|p| p.version)
                .max()
                .unwrap_or(chosen.version);
            Some((key.clone(), chosen))
        })
        .collect()
}

/// Prepares an incoming set to replace `local`: validates it, and gives a
/// changed panel a version above both copies while an unchanged one keeps
/// the higher. Returns `None` when nothing would change.
pub fn plan_replacement(
    local: &[CustomPanel],
    incoming: Vec<CustomPanel>,
) -> Result<Option<Vec<CustomPanel>>, String> {
    let mut incoming: Vec<_> = incoming.into_iter().map(CustomPanel::normalized).collect();
    validate_set(&incoming)?;
    for panel in &mut incoming {
        if let Some(existing) = local.iter().find(|candidate| candidate.id == panel.id) {
            panel.version = if existing.same_content(panel) {
                existing.version.max(panel.version)
            } else {
                panel.version.max(existing.version.saturating_add(1))
            };
        }
    }
    if local.len() == incoming.len() && local.iter().zip(&incoming).all(|(a, b)| a == b) {
        return Ok(None);
    }
    Ok(Some(incoming))
}

/// Three-way merge by id, the same rules as switch profiles: a panel changed
/// on one side wins, changed on both the account wins, and an edit is never
/// lost to a deletion on the other side. Names made equal by the merge get
/// a numbered suffix.
pub fn merge(
    base_local: &[CustomPanel],
    base_cloud: &[CustomPanel],
    local: &[CustomPanel],
    cloud: &[CustomPanel],
) -> Vec<CustomPanel> {
    let find = |list: &[CustomPanel], id: &str| list.iter().find(|p| p.id == id).cloned();
    let mut ids: Vec<String> = cloud.iter().map(|p| p.id.clone()).collect();
    ids.extend(
        local
            .iter()
            .filter(|p| !cloud.iter().any(|c| c.id == p.id))
            .map(|p| p.id.clone()),
    );
    let changed = |a: &Option<CustomPanel>, b: &Option<CustomPanel>| match (a, b) {
        (Some(a), Some(b)) => !a.same_content(b),
        (None, None) => false,
        _ => true,
    };
    let mut merged: Vec<CustomPanel> = ids
        .iter()
        .filter_map(|id| {
            let (bl, bc) = (find(base_local, id), find(base_cloud, id));
            let (l, c) = (find(local, id), find(cloud, id));
            let local_changed = changed(&l, &bl);
            let cloud_changed = changed(&c, &bc);
            let mut chosen = match (local_changed, cloud_changed) {
                (false, _) => c.clone(),
                (true, false) => l.clone(),
                (true, true) => c.clone().or(l.clone()),
            }?;
            chosen.version = [&l, &c]
                .into_iter()
                .flatten()
                .map(|p| p.version)
                .max()
                .unwrap_or(chosen.version);
            Some(chosen)
        })
        .collect();
    let mut seen = HashSet::new();
    for panel in &mut merged {
        if !seen.insert(panel.name.trim().to_lowercase()) {
            let base: String = panel.name.chars().take(MAX_NAME_CHARS - 6).collect();
            let name = (2..)
                .map(|n| format!("{base} ({n})"))
                .find(|candidate| !seen.contains(&candidate.trim().to_lowercase()))
                .expect("an unused suffix always exists");
            seen.insert(name.to_lowercase());
            panel.name = name;
        }
    }
    merged
}

#[cfg(test)]
pub(crate) fn sample(id: &str, name: &str) -> CustomPanel {
    CustomPanel {
        id: id.into(),
        version: 1,
        name: name.into(),
        description: String::new(),
        rows: vec![
            vec![
                Cell {
                    label: "Copy".into(),
                    action: PanelAction::Command {
                        command: crate::scan_menu::Command::Copy,
                    },
                    span: 1,
                    color: None,
                },
                Cell {
                    label: "Hello".into(),
                    action: PanelAction::Text {
                        text: "Hello there".into(),
                    },
                    span: 2,
                    color: None,
                },
            ],
            vec![Cell {
                label: "Back".into(),
                action: PanelAction::Back,
                span: 1,
                color: None,
            }],
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_round_trips_with_a_stable_shape() {
        let panel = sample("greetings", "Greetings");
        let value = serde_json::to_value(&panel).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "id": "greetings",
                "version": 1,
                "name": "Greetings",
                "description": "",
                "rows": [
                    [
                        {"label": "Copy", "action": {"type": "command", "command": "copy"}, "span": 1},
                        {"label": "Hello", "action": {"type": "text", "text": "Hello there"}, "span": 2}
                    ],
                    [{"label": "Back", "action": {"type": "back"}, "span": 1}]
                ]
            })
        );
        assert_eq!(serde_json::from_value::<CustomPanel>(value).unwrap(), panel);
        let mut extra = serde_json::to_value(&panel).unwrap();
        extra["colour"] = serde_json::json!("red");
        assert!(serde_json::from_value::<CustomPanel>(extra).is_err());
    }

    #[test]
    fn a_tile_colour_is_saved_only_when_set_and_raises_the_store_version() {
        use crate::panel_theme::TileColor;
        let mut panel = sample("greetings", "Greetings");
        let plain = Contents {
            panels: vec![panel.clone()],
            ..Contents::default()
        };
        assert_eq!(plain.schema(), 1);
        panel.rows[0][1].color = Some(TileColor::Green);
        assert_eq!(panel.validate(), Ok(()));
        assert!(!panel.same_content(&sample("greetings", "Greetings")));
        let value = serde_json::to_value(&panel).unwrap();
        assert!(value["rows"][0][0].get("color").is_none());
        assert_eq!(value["rows"][0][1]["color"], "green");
        assert_eq!(
            serde_json::from_value::<CustomPanel>(value.clone()).unwrap(),
            panel
        );
        // The scanned panel draws the coloured tiles in their colour, a way out
        // included, and the rest as before.
        let mut drawn = panel.clone();
        drawn.rows[1][0].color = Some(TileColor::Red);
        let frame = crate::scan_menu::Menu::custom(&drawn, Default::default()).frame(
            crate::scanning::Rect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            1.0,
            crate::scan_panel::Dock::default(),
            false,
        );
        let role = |text: &str| {
            let tile = frame.tiles.iter().find(|tile| tile.text == text).unwrap();
            tile.style.unwrap().role
        };
        use crate::scanning::TileRole;
        assert_eq!(role("Copy"), TileRole::Utility);
        assert_eq!(role("Hello"), TileRole::Tinted(TileColor::Green));
        assert_eq!(role("Back"), TileRole::Tinted(TileColor::Red));
        assert_eq!(
            crate::scan_menu::Menu::custom(&sample("a", "A"), Default::default())
                .frame(
                    crate::scanning::Rect {
                        x: 0.0,
                        y: 0.0,
                        width: 1920.0,
                        height: 1080.0
                    },
                    1.0,
                    crate::scan_panel::Dock::default(),
                    false,
                )
                .tiles
                .iter()
                .find(|tile| tile.text == "Back")
                .unwrap()
                .style
                .unwrap()
                .role,
            TileRole::Toolbar
        );
        // Only the fixed colours are accepted.
        let mut unknown = value.clone();
        unknown["rows"][0][1]["color"] = serde_json::json!("#ff0000");
        assert!(serde_json::from_value::<CustomPanel>(unknown).is_err());
        // A colour anywhere marks the file as version 3; without one the
        // version is what it always was.
        let coloured = Contents {
            panels: vec![panel.clone()],
            ..Contents::default()
        };
        assert_eq!(coloured.schema(), 3);
        // Home as shipped wears colours; a plain one is what older builds wrote.
        let mut home =
            crate::builtin_panels::document(crate::scan_menu::Kind::Home, &BTreeMap::new(), false);
        let rearranged = Contents {
            overrides: BTreeMap::from([("home".to_string(), home.clone())]),
            ..Contents::default()
        };
        assert_eq!(rearranged.schema(), 2);
        home.rows[0][0].color = Some(TileColor::Blue);
        let rearranged = Contents {
            overrides: BTreeMap::from([("home".to_string(), home)]),
            ..Contents::default()
        };
        assert_eq!(rearranged.schema(), 3);
        let mut extras = crate::panel_extras::PanelExtras {
            rows: Vec::new(),
            columns: vec![vec![panel.rows[0][0].clone()]],
        };
        let around = |extras: &crate::panel_extras::PanelExtras| Contents {
            extras: BTreeMap::from([("mouse".to_string(), extras.clone())]),
            ..Contents::default()
        };
        assert_eq!(around(&extras).schema(), 2);
        extras.columns[0][0].color = Some(TileColor::Pink);
        assert_eq!(around(&extras).schema(), 3);
        // A version 3 file loads with its colours.
        let file = serde_json::to_vec(&Store {
            schema_version: coloured.schema(),
            panels: coloured.panels.clone(),
            overrides: BTreeMap::new(),
            extras: BTreeMap::new(),
        })
        .unwrap();
        assert_eq!(load(&file).unwrap(), coloured);
    }

    #[test]
    fn validation_covers_ids_names_rows_tiles_and_actions() {
        assert_eq!(sample("ok", "Ok").validate(), Ok(()));
        let mut panel = sample("Bad Id", "Ok");
        assert!(panel.validate().is_err());
        panel = sample("ok", "   ");
        assert!(panel.validate().is_err());
        panel = sample("ok", &"n".repeat(MAX_NAME_CHARS + 1));
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.version = 0;
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.description = "d".repeat(MAX_DESCRIPTION_CHARS + 1);
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.rows.clear();
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.rows = vec![vec![]; 1];
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.rows = vec![panel.rows[1].clone(); MAX_ROWS + 1];
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.rows = vec![vec![panel.rows[1][0].clone(); MAX_CELLS_PER_ROW + 1]];
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.rows[0][0].label = String::new();
        let error = panel.validate().unwrap_err();
        assert!(error.starts_with("Row 1, tile 1"), "{error}");
        panel = sample("ok", "Ok");
        panel.rows[0][0].span = 0;
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.rows[0][0].span = MAX_SPAN + 1;
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok\tTab");
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.description = "Line one\nline two".into();
        assert_eq!(panel.validate(), Ok(()));
        panel.description = "Bell\u{7}".into();
        assert!(panel.validate().is_err());
        panel = sample("ok", "Ok");
        panel.rows[0][1].action = PanelAction::Text {
            text: "secret\u{7}".into(),
        };
        let error = panel.validate().unwrap_err();
        assert!(error.starts_with("Row 1, tile 2"), "{error}");
        assert!(!error.contains("secret"));
        // Links to a missing panel are allowed.
        panel = sample("ok", "Ok");
        panel.rows[0][0].action = PanelAction::OpenCustomPanel {
            id: "elsewhere".into(),
        };
        assert_eq!(panel.validate(), Ok(()));
    }

    #[test]
    fn a_set_needs_unique_ids_and_names_within_the_limit() {
        assert_eq!(validate_set(&[]), Ok(()));
        assert!(validate_set(&[sample("a", "One"), sample("a", "Two")]).is_err());
        assert!(validate_set(&[sample("a", "One"), sample("b", " one ")]).is_err());
        assert_eq!(
            validate_set(&[sample("a", "One"), sample("b", "Two")]),
            Ok(())
        );
        let many: Vec<_> = (0..=MAX_PANELS)
            .map(|n| sample(&format!("p{n}"), &format!("Panel {n}")))
            .collect();
        assert!(validate_set(&many).is_err());
    }

    #[test]
    fn the_store_rejects_other_schemas_and_invalid_panels() {
        let good = serde_json::to_vec(&Store {
            schema_version: STORE_SCHEMA,
            panels: vec![sample("a", "A")],
            overrides: BTreeMap::new(),
            extras: BTreeMap::new(),
        })
        .unwrap();
        assert_eq!(load(&good).unwrap().panels.len(), 1);
        // Without overrides the file is still written as version 1 (see `write`).
        let written = serde_json::to_value(Store {
            schema_version: 1,
            panels: vec![],
            overrides: BTreeMap::new(),
            extras: BTreeMap::new(),
        })
        .unwrap();
        assert_eq!(written["schemaVersion"], 1);
        assert_eq!(written["overrides"], serde_json::json!({}));
        // A version 1 file has no overrides and still loads.
        let old = br#"{"schemaVersion":1,"panels":[]}"#;
        assert_eq!(load(old).unwrap(), Contents::default());
        let newer = serde_json::to_vec(&Store {
            schema_version: STORE_SCHEMA + 1,
            panels: vec![],
            overrides: BTreeMap::new(),
            extras: BTreeMap::new(),
        })
        .unwrap();
        assert!(load(&newer).is_none());
        let mut bad = sample("a", "A");
        bad.rows.clear();
        let invalid = serde_json::to_vec(&Store {
            schema_version: STORE_SCHEMA,
            panels: vec![bad],
            overrides: BTreeMap::new(),
            extras: BTreeMap::new(),
        })
        .unwrap();
        assert!(load(&invalid).is_none());
        // An override that is not a menu, or lost its way out, refuses the file.
        let mut overrides = BTreeMap::new();
        overrides.insert(
            "shutDown".into(),
            crate::builtin_panels::default_document(crate::scan_menu::Kind::ShutDown),
        );
        let stray = serde_json::to_vec(&Store {
            schema_version: STORE_SCHEMA,
            panels: vec![],
            overrides,
            extras: BTreeMap::new(),
        })
        .unwrap();
        assert!(load(&stray).is_none());
        // A rearranged More actions page, saved before it was retired, still loads
        // with everything around it, and is kept for an older build.
        let mut more = crate::builtin_panels::default_document(crate::scan_menu::Kind::Editing);
        more.id = "builtin-more".into();
        let retired = serde_json::to_vec(&Store {
            schema_version: STORE_SCHEMA,
            panels: vec![sample("a", "A")],
            overrides: BTreeMap::from([("more".to_string(), more.clone())]),
            extras: BTreeMap::new(),
        })
        .unwrap();
        let loaded = load(&retired).unwrap();
        assert_eq!(loaded.panels.len(), 1);
        assert_eq!(loaded.overrides["more"], more);
        // Sync accepts it too.
        assert!(plan_override_replacement(
            &BTreeMap::new(),
            BTreeMap::from([("more".to_string(), more)])
        )
        .is_ok());
        // A file holding only rows of extra tiles, from an earlier build, loads.
        let only_rows = br#"{"schemaVersion":2,"panels":[],"overrides":{},"extras":{"mouse":[[{"label":"Hi","action":{"type":"text","text":"Hi"},"span":1}]]}}"#;
        let loaded = load(only_rows).unwrap();
        assert_eq!(loaded.extras["mouse"].rows.len(), 1);
        assert!(loaded.extras["mouse"].columns.is_empty());
        // Extra rows on a panel that takes none refuse the file too.
        let mut extras = BTreeMap::new();
        extras.insert(
            "home".into(),
            crate::panel_extras::PanelExtras::rows(sample("a", "A").rows),
        );
        let misplaced = serde_json::to_vec(&Store {
            schema_version: STORE_SCHEMA,
            panels: vec![],
            overrides: BTreeMap::new(),
            extras,
        })
        .unwrap();
        assert!(load(&misplaced).is_none());
        assert!(load(b"not json").is_none());
    }

    #[test]
    fn expectations_match_only_the_copy_the_caller_read() {
        use Expect::*;
        assert_eq!(check_expectation(Anything, None), Ok(()));
        assert_eq!(check_expectation(Anything, Some(4)), Ok(()));
        assert_eq!(check_expectation(Absent, None), Ok(()));
        assert_eq!(
            check_expectation(Absent, Some(4)),
            Err(Refusal::Conflict { current: 4 })
        );
        assert_eq!(check_expectation(Version(4), None), Err(Refusal::NotFound));
        assert_eq!(check_expectation(Version(4), Some(4)), Ok(()));
        assert_eq!(
            check_expectation(Version(3), Some(4)),
            Err(Refusal::Conflict { current: 4 })
        );
    }

    #[test]
    fn a_guarded_save_raises_the_version_and_leaves_the_set_alone_when_refused() {
        let saved = vec![sample("a", "First"), sample("b", "Second")];
        let mut edit = sample("a", "  Renamed  ");
        edit.version = 99;
        let (next, panel) = plan_save(&saved, edit.clone(), Expect::Version(1)).unwrap();
        assert_eq!(panel.version, 2);
        assert_eq!(panel.name, "Renamed");
        assert_eq!(next[0], panel);
        assert_eq!(next[1], saved[1]);
        assert_eq!(
            plan_save(&next, edit.clone(), Expect::Version(1)).unwrap_err(),
            Refusal::Conflict { current: 2 }
        );
        assert_eq!(
            plan_save(&saved, edit, Expect::Absent).unwrap_err(),
            Refusal::Conflict { current: 1 }
        );
        let clash = sample("c", "second");
        assert!(matches!(
            plan_save(&saved, clash, Expect::Absent),
            Err(Refusal::Invalid(_))
        ));
        let (next, panel) = plan_save(&saved, sample("c", "Third"), Expect::Absent).unwrap();
        // Made again after a delete from version 4, it starts at 5.
        let (_, again) = plan_save_above(&saved, sample("d", "Fourth"), Expect::Absent, 4).unwrap();
        assert_eq!(again.version, 5);
        assert_eq!((next.len(), panel.version), (3, 1));
    }

    #[test]
    fn a_guarded_delete_needs_the_panel_at_the_version_read() {
        let saved = vec![sample("a", "First"), sample("b", "Second")];
        assert_eq!(
            plan_delete(&saved, "z", Expect::Anything).unwrap_err(),
            Refusal::NotFound
        );
        assert_eq!(
            plan_delete(&saved, "a", Expect::Version(2)).unwrap_err(),
            Refusal::Conflict { current: 1 }
        );
        assert_eq!(
            plan_delete(&saved, "a", Expect::Version(1)).unwrap(),
            vec![saved[1].clone()]
        );
    }

    #[test]
    fn a_guarded_menu_change_needs_the_version_read() {
        use crate::scan_menu::Kind;
        let shipped = crate::builtin_panels::default_document(Kind::Editing);
        let none = BTreeMap::new();
        assert_eq!(override_version(&none, Kind::Editing), 0);
        assert_eq!(
            plan_override_save(&none, Kind::Editing, shipped.clone(), Some(1), 0).unwrap_err(),
            Refusal::Conflict { current: 0 }
        );
        let saved = plan_override_save(&none, Kind::Editing, shipped.clone(), Some(0), 0).unwrap();
        // After a reset from version 5, the next rearrangement is version 6.
        assert_eq!(
            plan_override_save(&none, Kind::Editing, shipped.clone(), Some(0), 5)
                .unwrap()
                .version,
            6
        );
        assert_eq!(saved.version, 1);
        let rearranged = BTreeMap::from([(crate::builtin_panels::key(Kind::Editing), saved)]);
        assert_eq!(override_version(&rearranged, Kind::Editing), 1);
        assert_eq!(
            plan_override_save(&rearranged, Kind::Editing, shipped.clone(), None, 0)
                .unwrap()
                .version,
            2
        );
        assert_eq!(
            plan_override_reset(&rearranged, Kind::Editing, Some(0)).unwrap_err(),
            Refusal::Conflict { current: 1 }
        );
        assert!(plan_override_reset(&rearranged, Kind::Editing, Some(1)).is_ok());
        assert!(plan_override_reset(&rearranged, Kind::Editing, None).is_ok());
        let mut wrong = shipped;
        wrong.id = "builtin-home".into();
        assert!(matches!(
            plan_override_save(&none, Kind::Editing, wrong, Some(0), 0),
            Err(Refusal::Invalid(_))
        ));
    }

    #[test]
    fn replacement_keeps_versions_moving_forward() {
        let local = vec![sample("a", "A")];
        // Same content: nothing to do.
        assert_eq!(plan_replacement(&local, local.clone()), Ok(None));
        // Same content, higher incoming version: adopt the higher.
        let mut incoming = sample("a", "A");
        incoming.version = 5;
        let planned = plan_replacement(&local, vec![incoming]).unwrap().unwrap();
        assert_eq!(planned[0].version, 5);
        // Changed content with a low version: one above the local copy.
        let mut local_v4 = sample("a", "A");
        local_v4.version = 4;
        let mut changed = sample("a", "A renamed");
        changed.version = 1;
        let planned = plan_replacement(&[local_v4], vec![changed])
            .unwrap()
            .unwrap();
        assert_eq!(planned[0].version, 5);
        // An invalid incoming set is refused before anything changes.
        let mut bad = sample("b", "B");
        bad.rows.clear();
        assert!(plan_replacement(&local, vec![bad]).is_err());
    }

    #[test]
    fn menu_overrides_merge_one_menu_at_a_time_and_keep_versions_forward() {
        use crate::builtin_panels::{default_document, key};
        use crate::scan_menu::Kind;
        let home = || default_document(Kind::Home);
        let mut moved = home();
        moved.rows.reverse();
        let one = |panel: CustomPanel| BTreeMap::from([(key(Kind::Home), panel)]);
        // Rearranged here, untouched on the account: ours wins.
        let merged = merge_overrides(
            &BTreeMap::new(),
            &BTreeMap::new(),
            &one(moved.clone()),
            &BTreeMap::new(),
        );
        assert_eq!(merged, one(moved.clone()));
        // Reset on the account, untouched here: the reset wins.
        let merged = merge_overrides(
            &one(moved.clone()),
            &one(moved.clone()),
            &one(moved.clone()),
            &BTreeMap::new(),
        );
        assert!(merged.is_empty());
        // Reset on the account but edited here: the edit survives.
        let mut edited = moved.clone();
        edited.rows[0][0].label = "Mine".into();
        let merged = merge_overrides(
            &one(moved.clone()),
            &one(moved.clone()),
            &one(edited.clone()),
            &BTreeMap::new(),
        );
        assert_eq!(merged[&key(Kind::Home)].rows[0][0].label, "Mine");
        // Replacement planning: same content is no change; new content moves the version on.
        assert_eq!(
            plan_override_replacement(&one(moved.clone()), one(moved.clone())),
            Ok(None)
        );
        let mut local_v3 = moved.clone();
        local_v3.version = 3;
        let planned = plan_override_replacement(&one(local_v3), one(edited))
            .unwrap()
            .unwrap();
        assert_eq!(planned[&key(Kind::Home)].version, 4);
        assert!(plan_override_replacement(
            &BTreeMap::new(),
            BTreeMap::from([("nonsense".to_string(), home())])
        )
        .is_err());
    }

    #[test]
    fn merge_keeps_additions_from_both_sides_and_never_loses_an_edit() {
        let a = sample("a", "Desk");
        let b = sample("b", "Laptop");
        let c = sample("c", "Tablet");
        let merged = merge(
            std::slice::from_ref(&a),
            std::slice::from_ref(&a),
            &[a.clone(), b.clone()],
            &[a.clone(), c.clone()],
        );
        let names: Vec<_> = merged.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Desk", "Tablet", "Laptop"]);

        // Deleted on the account, unchanged here: stays deleted.
        let merged = merge(
            &[a.clone(), b.clone()],
            &[a.clone(), b.clone()],
            &[a.clone(), b.clone()],
            std::slice::from_ref(&a),
        );
        assert_eq!(merged.len(), 1);

        // Deleted on the account but edited here: the edit survives.
        let mut edited = b.clone();
        edited.description = "Edited".into();
        let merged = merge(
            &[a.clone(), b.clone()],
            &[a.clone(), b.clone()],
            &[a.clone(), edited.clone()],
            std::slice::from_ref(&a),
        );
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[1].description, "Edited");

        // Edited on both: the account wins, the version never goes backwards.
        let mut local_edit = a.clone();
        local_edit.name = "Desk at home".into();
        local_edit.version = 3;
        let mut cloud_edit = a.clone();
        cloud_edit.name = "Desk at work".into();
        cloud_edit.version = 2;
        let merged = merge(
            std::slice::from_ref(&a),
            std::slice::from_ref(&a),
            &[local_edit],
            &[cloud_edit],
        );
        assert_eq!(merged[0].name, "Desk at work");
        assert_eq!(merged[0].version, 3);

        // Names made equal by the merge get a suffix.
        let mut renamed = b.clone();
        renamed.name = "Desk".into();
        let merged = merge(
            std::slice::from_ref(&a),
            std::slice::from_ref(&a),
            &[a.clone(), renamed],
            std::slice::from_ref(&a),
        );
        assert_eq!(merged[1].name, "Desk (2)");
    }
}
