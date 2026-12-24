//! User-built scanning panels: the saved shape, its limits, the local store
//! and the per-id merge used by settings sync. No native windows or input.
use crate::panel_actions::{self, PanelAction};
use crate::storage::write_json;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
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
/// mouse panel and the keyboard; version 3 added tile colours.
/// Version 4 added optional action icons. Version 5 added the Predictions list.
/// Version 6 adds individual Prediction tiles.
const STORE_SCHEMA: u32 = 6;

/// One tile. The label is what people read; the action is what Select does.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Cell {
    pub label: String,
    pub action: PanelAction,
    /// Width in units of a normal tile, 1 to 4. The row shares its width
    /// out by span. An integer, so the synced document round-trips exactly.
    pub span: u8,
    /// A colour for the tile's face. Left out of the saved tile when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<crate::panel_theme::TileColor>,
    /// Preserve the visibility flag for older readers. All actions now show icons.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub show_icon: bool,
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
    /// A tile leads to Home, which holds Pause and Open Switchify: Back, or
    /// Home itself. Open Switchify alone is not enough, as it ends scanning
    /// and Select would open the same start page again.
    pub fn leads_home(&self) -> bool {
        use crate::panel_actions::{BuiltInPanel, PanelAction};
        use crate::scan_menu::Kind;
        self.rows.iter().flatten().any(|cell| {
            matches!(
                cell.action,
                PanelAction::Back
                    | PanelAction::OpenPanel {
                        panel: BuiltInPanel::Menu(Kind::Home | Kind::More),
                    }
            )
        })
    }
    /// A tile leaves the panel: one that leads to Home, or Close, which ends
    /// scanning. Without one, a switch user with only Select is stuck on it.
    pub fn has_a_way_out(&self) -> bool {
        use crate::panel_actions::PanelAction;
        self.leads_home()
            || self
                .rows
                .iter()
                .flatten()
                .any(|cell| cell.action == PanelAction::Close)
    }

    fn advance_version(&mut self, existing: &Self) {
        let version = if existing.same_content(self) {
            existing.version
        } else {
            existing.version.saturating_add(1)
        };
        self.version = self.version.max(version);
    }

    pub(crate) fn name_key(&self) -> String {
        self.name.trim().to_lowercase()
    }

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
                cell.action.validate_outside_keyboard()?;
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
        if !names.insert(panel.name_key()) {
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

/// The highest version each panel and menu reached before it was deleted
/// or put back as shipped, so one made again, or brought back by sync, goes
/// above it and a copy read before never matches a newer one.
///
/// Saved in a file of its own beside the panels, not in `panels.json`: that
/// file's shape refuses fields it does not know, so an older build would set
/// a file with floors aside after a rollback. Older builds never read this
/// file, and without it the floors start empty, as they always did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Floors {
    /// Deleted panels, by id.
    #[serde(default)]
    panels: BTreeMap<String, u32>,
    /// Menus put back as shipped, by menu key (`builtin_panels::key`).
    #[serde(default)]
    menus: BTreeMap<String, u32>,
}

const STORE_FILE: &str = "panels.json";
const FLOORS_FILE: &str = "panel-floors.json";

/// Most floors kept of each kind. Only panels deleted and never made again
/// keep one, so this is reached only after a great many deletions; then the
/// lowest go first, as the least likely to be read again.
const MAX_FLOORS: usize = 1024;

/// Largest floors file read, to bound memory. A file written before
/// `panels.json` can hold up to twice [`MAX_FLOORS`] of each kind (see
/// [`persist`]); with ids of at most 64 characters that is under 200 KB a
/// kind, so only a damaged or hostile file is larger.
const MAX_FLOORS_BYTES: usize = 1024 * 1024;

/// Keeps the highest [`MAX_FLOORS`] floors, dropping the lowest first.
fn cap(floors: &mut BTreeMap<String, u32>) {
    if floors.len() <= MAX_FLOORS {
        return;
    }
    let mut highest: Vec<(String, u32)> = std::mem::take(floors).into_iter().collect();
    highest.sort_by_key(|(_, floor)| std::cmp::Reverse(*floor));
    highest.truncate(MAX_FLOORS);
    *floors = highest.into_iter().collect();
}

impl Floors {
    /// Reads saved floors, all of them: more than [`MAX_FLOORS`] are cut
    /// down by [`Contents::tidied`], after the ones no longer needed go. A
    /// damaged file, or one over [`MAX_FLOORS_BYTES`], reads as none, which
    /// is how every build before floors were saved started.
    fn load(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_FLOORS_BYTES {
            return None;
        }
        serde_json::from_slice(bytes).ok()
    }

    /// Every floor in either set, at the higher of the two. Not capped: it
    /// is what stays on disk if the next write fails.
    fn highest_with(&self, other: &Self) -> Self {
        let mut merged = self.clone();
        for (key, &floor) in &other.panels {
            raise_floor(&mut merged.panels, key, floor);
        }
        for (key, &floor) in &other.menus {
            raise_floor(&mut merged.menus, key, floor);
        }
        merged
    }
}

/// Counts `version` as reached by `key`, so a later copy starts above it.
fn raise_floor(floors: &mut BTreeMap<String, u32>, key: &str, version: u32) {
    let floor = floors.entry(key.to_string()).or_insert(0);
    *floor = (*floor).max(version);
}

/// Gives a copy that sync brings back a version above `floor`, the one its
/// key has here, so a tool still holding a version from before the deletion
/// or reset can never change it.
fn lift(floor: Option<u32>, panel: &mut CustomPanel) {
    if let Some(floor) = floor {
        if panel.version <= floor {
            panel.version = floor.saturating_add(1);
        }
    }
}

/// Keeps only the floors still needed: one whose panel or menu is saved at
/// or above it adds nothing, since the next save goes above the saved
/// version anyway and deleting or resetting that copy raises the floor
/// again. Only a floor above the saved version, or with nothing saved,
/// stays. Over [`MAX_FLOORS`], the lowest go.
fn keep_needed(floors: &mut BTreeMap<String, u32>, saved: impl Fn(&str) -> Option<u32>) {
    floors.retain(|key, floor| saved(key).is_none_or(|version| version < *floor));
    cap(floors);
}

/// What the store holds: the user's panels, the rearranged menus, the
/// extra rows on the native panels, and the version floors. Each change is
/// planned here without touching the app, so the command-line tool's tests
/// run the same checks the app does.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Contents {
    panels: Vec<CustomPanel>,
    overrides: BTreeMap<String, CustomPanel>,
    extras: crate::panel_extras::Extras,
    floors: Floors,
}

impl Contents {
    /// The lowest store version that can hold these contents, so an older
    /// build can still read the file after a rollback: 1 with only panels,
    /// 2 with rearranged menus or extra tiles, 3 for colours, 4 for icons,
    /// 5 for the Predictions list, 6 for individual Prediction tiles.
    /// A build that cannot read a version sets the file aside untouched.
    fn schema(&self) -> u32 {
        let cells = self
            .panels
            .iter()
            .chain(self.overrides.values())
            .flat_map(|panel| &panel.rows)
            .chain(
                self.extras
                    .values()
                    .flat_map(|extras| extras.rows.iter().chain(&extras.columns)),
            )
            .flatten();
        let mut version = if self.overrides.is_empty() && self.extras.is_empty() {
            1
        } else {
            2
        };
        for cell in cells {
            if cell.action == PanelAction::Prediction {
                return STORE_SCHEMA;
            }
            if cell.action == PanelAction::Predictions {
                version = 5;
            } else if cell.show_icon {
                version = version.max(4);
            } else if cell.color.is_some() {
                version = version.max(3);
            }
        }
        version
    }

    /// Whether `other` writes the same `panels.json`.
    fn same_store(&self, other: &Self) -> bool {
        self.panels == other.panels
            && self.overrides == other.overrides
            && self.extras == other.extras
    }

    #[cfg(test)]
    pub(crate) fn with_panels(panels: Vec<CustomPanel>) -> Self {
        Self {
            panels,
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn panels(&self) -> &[CustomPanel] {
        &self.panels
    }

    #[cfg(test)]
    pub(crate) fn overrides(&self) -> &BTreeMap<String, CustomPanel> {
        &self.overrides
    }

    /// These contents with only the floors still needed.
    fn tidied(mut self) -> Self {
        let panels = &self.panels;
        keep_needed(&mut self.floors.panels, |id| {
            panels
                .iter()
                .find(|panel| panel.id == id)
                .map(|panel| panel.version)
        });
        let overrides = &self.overrides;
        keep_needed(&mut self.floors.menus, |key| {
            overrides.get(key).map(|panel| panel.version)
        });
        self
    }

    /// Adds or replaces one panel if the saved copy is as `expect` says.
    /// Returns the contents after, and the panel as saved.
    pub(crate) fn saving(
        &self,
        panel: CustomPanel,
        expect: Expect,
    ) -> Result<(Self, CustomPanel), Refusal> {
        let floor = self.floors.panels.get(&panel.id).copied().unwrap_or(0);
        let (panels, saved) = plan_save_above(&self.panels, panel, expect, floor)?;
        let next = Self {
            panels,
            ..self.clone()
        };
        Ok((next.tidied(), saved))
    }

    /// Removes one panel if the saved copy is as `expect` says.
    pub(crate) fn deleting(&self, id: &str, expect: Expect) -> Result<Self, Refusal> {
        let panels = plan_delete(&self.panels, id, expect)?;
        let mut next = Self {
            panels,
            ..self.clone()
        };
        if let Some(gone) = self.panels.iter().find(|panel| panel.id == id) {
            raise_floor(&mut next.floors.panels, id, gone.version);
        }
        Ok(next.tidied())
    }

    /// Takes a synced set that `plan_replacement` prepared. Panels sync
    /// takes away, or takes back to an earlier version, stay counted, so one
    /// made again never reuses a version; a panel sync brings back after it
    /// was deleted here goes above the version it had. Sync compared the
    /// sets before this, and reads the result back as what it applied.
    fn replacing_panels(&self, mut panels: Vec<CustomPanel>) -> Self {
        let mut floors = self.floors.clone();
        for old in &self.panels {
            if panels
                .iter()
                .find(|panel| panel.id == old.id)
                .is_none_or(|panel| panel.version < old.version)
            {
                raise_floor(&mut floors.panels, &old.id, old.version);
            }
        }
        for panel in &mut panels {
            lift(floors.panels.get(&panel.id).copied(), panel);
        }
        Self {
            panels,
            floors,
            ..self.clone()
        }
        .tidied()
    }

    /// Saves a rearranged built-in menu if it is still at `expected` (see
    /// [`plan_override_save`]). Returns the contents after, and the menu as
    /// saved.
    pub(crate) fn saving_override(
        &self,
        kind: crate::scan_menu::Kind,
        panel: CustomPanel,
        expected: Option<u32>,
    ) -> Result<(Self, CustomPanel), Refusal> {
        let key = crate::builtin_panels::key(kind);
        let floor = self.floors.menus.get(&key).copied().unwrap_or(0);
        let saved = plan_override_save(&self.overrides, kind, panel, expected, floor)?;
        let mut next = self.clone();
        next.overrides.insert(key, saved.clone());
        Ok((next.tidied(), saved))
    }

    /// Puts a built-in menu back as shipped if it is still at `expected`.
    /// Returns the contents after, and whether the menu was rearranged.
    pub(crate) fn resetting_override(
        &self,
        kind: crate::scan_menu::Kind,
        expected: Option<u32>,
    ) -> Result<(Self, bool), Refusal> {
        plan_override_reset(&self.overrides, kind, expected)?;
        let key = crate::builtin_panels::key(kind);
        let mut next = self.clone();
        let removed = next.overrides.remove(&key);
        let changed = removed.is_some();
        if let Some(removed) = removed {
            raise_floor(&mut next.floors.menus, &key, removed.version);
        }
        Ok((next.tidied(), changed))
    }

    /// Takes a synced set of rearranged menus, as [`Self::replacing_panels`]
    /// takes panels.
    fn replacing_overrides(&self, mut overrides: BTreeMap<String, CustomPanel>) -> Self {
        let mut floors = self.floors.clone();
        for (key, panel) in &self.overrides {
            if overrides
                .get(key)
                .is_none_or(|next| next.version < panel.version)
            {
                raise_floor(&mut floors.menus, key, panel.version);
            }
        }
        for (key, panel) in &mut overrides {
            lift(floors.menus.get(key).copied(), panel);
        }
        Self {
            overrides,
            floors,
            ..self.clone()
        }
        .tidied()
    }
}

pub struct Controller {
    contents: Mutex<Contents>,
}

/// The folder the panels and their floors are saved in.
fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map_err(|e| e.to_string())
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
        floors: Floors::default(),
    })
}

/// Loads the saved panels and their floors. A panels file this build cannot
/// use (damaged, or written by a newer build) is set aside as
/// `panels.json.bad` rather than overwritten by the next save, so nothing is
/// lost for good. A floors file it cannot use is ignored.
pub fn install(app: &AppHandle) {
    let contents = folder(app)
        .map(|folder| read_folder(&folder))
        .unwrap_or_default();
    app.manage(Controller {
        contents: Mutex::new(contents),
    });
}

/// Reads the store from `folder`, as [`install`] describes.
fn read_folder(folder: &Path) -> Contents {
    let store = folder.join(STORE_FILE);
    let contents = std::fs::read(&store).ok().and_then(|bytes| {
        let loaded = load(&bytes);
        if loaded.is_none() {
            let _ = std::fs::rename(&store, store.with_extension("json.bad"));
        }
        loaded
    });
    let floors = std::fs::read(folder.join(FLOORS_FILE))
        .ok()
        .and_then(|bytes| Floors::load(&bytes))
        .unwrap_or_default();
    Contents {
        floors,
        ..contents.unwrap_or_default()
    }
    .tidied()
}

fn contents(app: &AppHandle) -> Contents {
    lock(app).clone()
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

/// What `panels.json` holds for `contents`: everything but the floors, in
/// the lowest schema that can hold it.
fn store_file(contents: &Contents) -> Store {
    Store {
        schema_version: contents.schema(),
        panels: contents.panels.clone(),
        overrides: contents.overrides.clone(),
        extras: contents.extras.clone(),
    }
}

/// Writes the change from `current` to `next` into `folder`. Floors that
/// rise are written before `panels.json`, and floors dropped because a
/// panel or menu was saved above them only after it, so a failure or crash
/// between the files leaves floors higher than needed, never lower. The set
/// written first is not capped, so it can hold more than [`MAX_FLOORS`];
/// loading tidies it as usual.
fn persist(folder: &Path, current: &Contents, next: &Contents) -> Result<(), String> {
    let raised = current.floors.highest_with(&next.floors);
    if raised != current.floors {
        write_json(folder, FLOORS_FILE, &raised)?;
    }
    if !next.same_store(current) {
        write_json(folder, STORE_FILE, &store_file(next))?;
    }
    if next.floors != raised {
        // This only drops floors no longer needed. If it fails, the extra
        // floors left on disk are harmless and dropped at the next load.
        let _ = write_json(folder, FLOORS_FILE, &next.floors);
    }
    Ok(())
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
    Conflict {
        current: u32,
    },
    ExtrasConflict,
    /// The change could not be written.
    Failed(String),
}

impl Refusal {
    /// The sentence the in-app editor shows.
    pub(crate) fn message(&self) -> String {
        match self {
            Self::Invalid(message) | Self::Failed(message) => message.clone(),
            Self::NotFound => "That panel no longer exists.".into(),
            Self::Conflict { .. } | Self::ExtrasConflict => {
                "That panel changed since it was read.".into()
            }
        }
    }
}

/// What a guarded change expects of the saved copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Expect {
    /// Whatever is saved, as checking a panel without saving it does.
    Anything,
    /// Nothing is saved with that id yet.
    Absent,
    /// The saved copy is at this version.
    Version(u32),
}

/// What a save, delete or reset from the in-app editor came to, with the
/// list as it stands now either way.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub(crate) enum EditorOutcome<T> {
    Done {
        list: T,
    },
    /// The panel or menu changed, or went, after the editor opened it, so
    /// nothing was changed. The editor asks the user what to do.
    Changed {
        list: T,
    },
}

/// The editor's outcome for a guarded change: changed when the saved copy
/// is not the one the editor opened. Any other refusal is an error the
/// editor shows.
pub(crate) fn editor_outcome<T>(
    result: Result<(), Refusal>,
    list: impl FnOnce() -> T,
) -> Result<EditorOutcome<T>, String> {
    match result {
        Ok(()) => Ok(EditorOutcome::Done { list: list() }),
        Err(Refusal::Conflict { .. } | Refusal::NotFound) => {
            Ok(EditorOutcome::Changed { list: list() })
        }
        Err(refusal) => Err(refusal.message()),
    }
}

/// A panel already deleted is what deleting it asked for.
pub(crate) fn already_deleted_is_done(result: Result<(), Refusal>) -> Result<(), Refusal> {
    match result {
        Err(Refusal::NotFound) => Ok(()),
        other => other,
    }
}

/// A menu already as shipped is what putting it back asked for.
pub(crate) fn already_shipped_is_done(result: Result<bool, Refusal>) -> Result<(), Refusal> {
    match result {
        Ok(_) | Err(Refusal::Conflict { current: 0 }) => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// Checks `expect` against the saved copy's version, if there is one.
fn check_expectation(expect: Expect, saved: Option<u32>) -> Result<(), Refusal> {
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

/// As [`plan_save`]; the version also goes above `floor`, the highest
/// version a deleted panel with its id reached.
fn plan_save_above(
    panels: &[CustomPanel],
    panel: CustomPanel,
    expect: Expect,
    floor: u32,
) -> Result<(Vec<CustomPanel>, CustomPanel), Refusal> {
    let mut panel = panel.normalized();
    let existing = panels.iter().position(|candidate| candidate.id == panel.id);
    check_expectation(expect, existing.map(|index| panels[index].version))?;
    // The store owns the version, so the editor may send any value. It goes
    // above the floor too, so a panel left at or under one (after a
    // rollback, say) never takes a version from before its deletion.
    panel.version = existing
        .map_or(0, |index| panels[index].version)
        .max(floor)
        .saturating_add(1);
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
fn plan_delete(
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
/// `None` to save over whatever is there.
/// `floor` is the highest version the menu reached before it was last put
/// back as shipped; the new version goes above it, so versions never repeat.
fn plan_override_save(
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
fn plan_override_reset(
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

/// Writes `next` as the store's contents and refreshes the scan runtime.
/// Returns whether anything changed.
fn store(
    app: &AppHandle,
    current: std::sync::MutexGuard<'_, Contents>,
    next: Contents,
) -> Result<bool, String> {
    store_in(&folder(app)?, current, next, || {
        crate::scanning_runtime::refresh_custom_panels(app)
    })
}

fn store_in(
    folder: &Path,
    mut current: std::sync::MutexGuard<'_, Contents>,
    next: Contents,
    on_saved: impl FnOnce(),
) -> Result<bool, String> {
    if next == *current {
        return Ok(false);
    }
    persist(folder, &current, &next)?;
    *current = next;
    drop(current);
    on_saved();
    Ok(true)
}

fn notify_local_change(app: &AppHandle) {
    crate::scanning_runtime::refresh_custom_panels(app);
    let _ = app.emit(EVENT, ());
}

/// Stores `next`, then lets the window and settings sync know, as every
/// local edit does.
fn commit(
    app: &AppHandle,
    current: std::sync::MutexGuard<'_, Contents>,
    next: Contents,
) -> Result<(), Refusal> {
    store_in(
        &folder(app).map_err(Refusal::Failed)?,
        current,
        next,
        || notify_local_change(app),
    )
    .map(|_| ())
    .map_err(Refusal::Failed)
}

/// Adds or replaces one panel if the saved copy is as `expect` says.
/// Returns the panel as saved.
pub(crate) fn save_expecting(
    app: &AppHandle,
    panel: CustomPanel,
    expect: Expect,
) -> Result<CustomPanel, Refusal> {
    let current = lock(app);
    let (next, saved) = current.saving(panel, expect)?;
    commit(app, current, next)?;
    Ok(saved)
}

/// Removes one panel if the saved copy is as `expect` says.
pub(crate) fn delete_expecting(app: &AppHandle, id: &str, expect: Expect) -> Result<(), Refusal> {
    let current = lock(app);
    let next = current.deleting(id, expect)?;
    commit(app, current, next)
}

/// Replaces every panel with a synced set that `plan_replacement` prepared.
/// Settings sync announces the change itself once the whole apply is done.
pub fn replace(app: &AppHandle, panels: Vec<CustomPanel>) -> Result<(), String> {
    validate_set(&panels)?;
    let current = lock(app);
    let next = current.replacing_panels(panels);
    store(app, current, next).map(|_| ())
}

pub(crate) fn apply_import(
    app: &AppHandle,
    expected: &[CustomPanel],
    imported: &[CustomPanel],
) -> Result<bool, String> {
    apply_import_in(&folder(app)?, lock(app), expected, imported, || {
        notify_local_change(app)
    })
}

fn apply_import_in(
    folder: &Path,
    current: std::sync::MutexGuard<'_, Contents>,
    expected: &[CustomPanel],
    imported: &[CustomPanel],
    on_saved: impl FnOnce(),
) -> Result<bool, String> {
    if current.panels != expected {
        return Ok(false);
    }
    let mut panels = current.panels.clone();
    for incoming in imported {
        if let Some(saved) = panels.iter_mut().find(|panel| panel.id == incoming.id) {
            let mut updated = incoming.clone();
            updated.advance_version(saved);
            *saved = updated;
        } else {
            panels.push(incoming.clone());
        }
    }
    validate_set(&panels)?;
    let next = current.replacing_panels(panels);
    store_in(folder, current, next, on_saved)?;
    // An identical update also completes the review.
    Ok(true)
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
    let (next, saved) = current.saving_override(kind, panel, expected)?;
    commit(app, current, next)?;
    Ok(saved)
}

/// Puts a built-in menu back as shipped if it is still at `expected`.
/// Returns whether it was rearranged, so anything changed.
pub(crate) fn reset_override_expecting(
    app: &AppHandle,
    kind: crate::scan_menu::Kind,
    expected: Option<u32>,
) -> Result<bool, Refusal> {
    let current = lock(app);
    let (next, changed) = current.resetting_override(kind, expected)?;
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
    let current = lock(app);
    let next = current.replacing_overrides(overrides);
    store(app, current, next).map(|_| ())
}

/// Saves extra tiles, optionally checking the content revision while holding the store lock.
pub(crate) fn save_extras_expecting(
    app: &AppHandle,
    target: crate::panel_extras::Target,
    extras: crate::panel_extras::PanelExtras,
    expected: Option<&str>,
) -> Result<(), Refusal> {
    let current = lock(app);
    let next = current.saving_extras(target, extras, expected)?;
    commit(app, current, next)
}

impl Contents {
    #[cfg(test)]
    pub(crate) fn extras(&self) -> &crate::panel_extras::Extras {
        &self.extras
    }

    pub(crate) fn saving_extras(
        &self,
        target: crate::panel_extras::Target,
        extras: crate::panel_extras::PanelExtras,
        expected: Option<&str>,
    ) -> Result<Self, Refusal> {
        let current = self.extras.get(target.key()).cloned().unwrap_or_default();
        if expected.is_some_and(|revision| revision != current.revision()) {
            return Err(Refusal::ExtrasConflict);
        }
        let extras = extras.normalized();
        extras.validate_for(target).map_err(Refusal::Invalid)?;
        let mut next = self.clone();
        if extras.is_empty() {
            next.extras.remove(target.key());
        } else {
            next.extras.insert(target.key().into(), extras);
        }
        Ok(next)
    }
}

/// Replaces the extra tiles of every native panel with a synced set.
/// Settings sync announces the change itself once the whole apply is done.
pub fn replace_extras(app: &AppHandle, extras: crate::panel_extras::Extras) -> Result<(), String> {
    crate::panel_extras::validate_all(&extras)?;
    let current = lock(app);
    let next = Contents {
        extras,
        ..current.clone()
    };
    store(app, current, next).map(|_| ())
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
            panel.advance_version(existing);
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
    resolve_names(&[], &mut merged);
    merged
}

pub(crate) fn resolve_names(existing: &[CustomPanel], additions: &mut [CustomPanel]) {
    let mut seen: HashSet<_> = existing.iter().map(|panel| panel.name_key()).collect();
    for panel in additions {
        if !seen.insert(panel.name_key()) {
            let mut stem = panel.name.as_str();
            while let Some((base, suffix)) = stem.rsplit_once(" (") {
                if base.trim().is_empty()
                    || !suffix
                        .strip_suffix(')')
                        .and_then(|n| n.parse::<u32>().ok())
                        .is_some_and(|n| n >= 2 && n <= MAX_PANELS as u32)
                {
                    break;
                }
                stem = base;
            }
            let base: String = stem.chars().take(MAX_NAME_CHARS - 6).collect();
            let name = (2..)
                .map(|n| format!("{base} ({n})"))
                .find(|candidate| !seen.contains(&candidate.trim().to_lowercase()))
                .expect("an unused suffix always exists");
            seen.insert(name.to_lowercase());
            panel.name = name;
        }
    }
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
                    show_icon: false,
                },
                Cell {
                    label: "Hello".into(),
                    action: PanelAction::Text {
                        text: "Hello there".into(),
                    },
                    span: 2,
                    color: None,
                    show_icon: false,
                },
            ],
            vec![Cell {
                label: "Back".into(),
                action: PanelAction::Back,
                span: 1,
                color: None,
                show_icon: false,
            }],
        ],
    }
}

#[cfg(test)]
pub(crate) fn plain_home() -> CustomPanel {
    let mut home =
        crate::builtin_panels::document(crate::scan_menu::Kind::Home, &BTreeMap::new(), false);
    for cell in home.rows.iter_mut().flatten() {
        cell.show_icon = false;
    }
    home
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extras_editor_checks_the_revision_and_legacy_saves_keep_the_same_shape() {
        use crate::panel_extras::{PanelExtras, Target};
        let empty = Contents::default();
        let original = PanelExtras::rows(sample("a", "A").rows);
        let current = empty
            .saving_extras(Target::Keyboard, original.clone(), None)
            .unwrap();
        let revision = original.revision();
        let mut changed = original.clone();
        changed.columns = sample("b", "B").rows;
        let current = current
            .saving_extras(Target::Keyboard, changed.clone(), Some(&revision))
            .unwrap();
        for draft in [original, PanelExtras::default()] {
            assert_eq!(
                current.saving_extras(Target::Keyboard, draft, Some(&revision)),
                Err(Refusal::ExtrasConflict)
            );
        }
        // Old callers omit the optional guard. Storage stays compatible with existing sync clients.
        let saved = current.saving_extras(Target::Mouse, changed, None).unwrap();
        assert_eq!(saved.schema(), current.schema());
        assert_eq!(saved.extras["keyboard"], current.extras["keyboard"]);
    }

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
    fn predictions_raise_the_store_version_only_while_present() {
        let folder = test_folder();
        let mut contents = Contents::with_panels(vec![sample("a", "A")]);
        let mut tile = contents.panels[0].rows[0][0].clone();
        tile.action = PanelAction::Predictions;
        contents.extras.insert(
            "keyboard".into(),
            crate::panel_extras::PanelExtras::rows(vec![vec![tile]]),
        );
        assert_eq!(contents.schema(), 5);
        contents.panels[0].rows[0][0].show_icon = true;
        assert_eq!(contents.schema(), 5);
        persist(&folder, &Contents::default(), &contents).unwrap();
        assert_eq!(read_folder(&folder), contents);
        let original = contents.clone();
        contents.panels[0].rows[0][0].action = PanelAction::Prediction;
        assert_eq!(contents.schema(), 6);
        persist(&folder, &original, &contents).unwrap();
        assert_eq!(read_folder(&folder), contents);
        let mut contents = original;
        contents.extras.clear();
        assert_eq!(contents.schema(), 4);
    }

    #[test]
    fn only_serialized_icon_flags_need_store_version_four() {
        let folder = test_folder();
        let mut contents = Contents::with_panels(vec![sample("a", "A")]);
        contents.panels[0].rows[0][0].show_icon = true;
        assert_eq!(contents.schema(), 4);
        persist(&folder, &Contents::default(), &contents).unwrap();
        assert_eq!(read_folder(&folder), contents);
        contents.panels[0].rows[0][0].show_icon = false;
        assert_eq!(contents.schema(), 1);
        contents.panels[0].rows[0][0].color = Some(crate::panel_theme::TileColor::Blue);
        let mut home = plain_home();
        home.rows[0][0].show_icon = true;
        contents.overrides.insert("home".into(), home);
        assert_eq!(contents.schema(), 4);
        contents.overrides.clear();
        let mut extras = crate::panel_extras::PanelExtras::default();
        extras.columns.push(contents.panels[0].rows[0].clone());
        extras.columns[0][0].show_icon = true;
        contents.extras.insert("keyboard".into(), extras);
        assert_eq!(contents.schema(), 4);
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
        drawn.rows[0][1].show_icon = true;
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
        let style = |text: &str| {
            let tile = frame.tiles.iter().find(|tile| tile.text == text).unwrap();
            tile.style.unwrap()
        };
        assert_eq!(style("Copy").icon, Some("Copy"));
        assert_eq!(style("Hello").icon, Some("TextCursorInput"));
        use crate::scanning::TileRole;
        assert_eq!(style("Copy").role, TileRole::Utility);
        assert_eq!(style("Hello").role, TileRole::Tinted(TileColor::Green));
        assert_eq!(style("Back").role, TileRole::Tinted(TileColor::Red));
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
        let mut home = plain_home();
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
        let mut panel = sample("ok", "Ok");
        panel.rows[0][0].action = PanelAction::Predictions;
        assert!(panel.validate().is_err());
        panel = sample("Bad Id", "Ok");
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

    /// `id` saved at `version`.
    fn at(id: &str, version: u32) -> CustomPanel {
        CustomPanel {
            version,
            ..sample(id, &format!("Panel {id}"))
        }
    }

    fn home_at(version: u32) -> CustomPanel {
        CustomPanel {
            version,
            ..crate::builtin_panels::default_document(crate::scan_menu::Kind::Home)
        }
    }

    fn menus(panel: CustomPanel) -> BTreeMap<String, CustomPanel> {
        BTreeMap::from([("home".to_string(), panel)])
    }

    #[test]
    fn a_deleted_panel_made_again_goes_above_its_old_version() {
        let contents = Contents::with_panels(vec![at("a", 4)]);
        let deleted = contents.deleting("a", Expect::Version(4)).unwrap();
        assert!(deleted.panels.is_empty());
        assert_eq!(deleted.floors.panels["a"], 4);
        // A stale editor or tool cannot bring it back by saving over it.
        assert_eq!(
            deleted.saving(at("a", 4), Expect::Version(4)).unwrap_err(),
            Refusal::NotFound
        );
        let (again, saved) = deleted.saving(at("a", 1), Expect::Absent).unwrap();
        assert_eq!(saved.version, 5);
        // Saved above its floor, the panel no longer needs one.
        assert!(again.floors.panels.is_empty());
        // Deleted again, the floor is the newer version.
        let gone = again.deleting("a", Expect::Version(5)).unwrap();
        assert_eq!(gone.floors.panels["a"], 5);
    }

    #[test]
    fn a_menu_put_back_and_rearranged_again_goes_above_its_old_version() {
        use crate::scan_menu::Kind;
        let contents = Contents {
            overrides: menus(home_at(3)),
            ..Contents::default()
        };
        let (reset, changed) = contents.resetting_override(Kind::Home, Some(3)).unwrap();
        assert!(changed);
        assert_eq!(reset.floors.menus["home"], 3);
        assert_eq!(
            reset
                .saving_override(Kind::Home, home_at(3), Some(3))
                .unwrap_err(),
            Refusal::Conflict { current: 0 }
        );
        let (again, saved) = reset
            .saving_override(Kind::Home, home_at(1), Some(0))
            .unwrap();
        assert_eq!(saved.version, 4);
        assert!(again.floors.menus.is_empty());
        // Putting back a menu already as shipped changes nothing.
        let (same, changed) = reset.resetting_override(Kind::Home, Some(0)).unwrap();
        assert!(!changed);
        assert_eq!(same, reset);
    }

    #[test]
    fn delete_then_sync_returns_the_same_id_above_the_floor() {
        let contents = Contents::with_panels(vec![at("a", 4), at("b", 2)]);
        let deleted = contents.deleting("a", Expect::Version(4)).unwrap();
        // Another computer still has the panel at version 3 and sync brings
        // it back. Sync's own plan compares the sets as they are and keeps
        // the account's version.
        let incoming = vec![at("b", 2), at("a", 3)];
        let planned = plan_replacement(&deleted.panels, incoming)
            .unwrap()
            .unwrap();
        assert_eq!(planned[1].version, 3);
        // Applying it lifts the panel above the version it was deleted at,
        // so a tool that read version 3 or 4 before cannot change it.
        let synced = deleted.replacing_panels(planned);
        assert_eq!(synced.panels[0], at("b", 2));
        assert_eq!(synced.panels[1].version, 5);
        assert!(synced.floors.panels.is_empty());
        assert_eq!(
            synced.saving(at("a", 1), Expect::Version(4)).unwrap_err(),
            Refusal::Conflict { current: 5 }
        );
        // Brought back above the floor already, it keeps its version.
        let higher = deleted.replacing_panels(vec![at("b", 2), at("a", 9)]);
        assert_eq!(higher.panels[1].version, 9);
        // A panel sync takes away is counted, as before.
        let taken = contents.replacing_panels(vec![at("a", 4)]);
        assert_eq!(taken.floors.panels["b"], 2);
        assert_eq!(taken.panels, vec![at("a", 4)]);
    }

    #[test]
    fn reset_then_sync_returns_the_menu_above_the_floor() {
        use crate::scan_menu::Kind;
        let contents = Contents {
            overrides: menus(home_at(6)),
            ..Contents::default()
        };
        let (reset, _) = contents.resetting_override(Kind::Home, Some(6)).unwrap();
        let planned = plan_override_replacement(&reset.overrides, menus(home_at(2)))
            .unwrap()
            .unwrap();
        assert_eq!(planned["home"].version, 2);
        let synced = reset.replacing_overrides(planned);
        assert_eq!(synced.overrides["home"].version, 7);
        assert!(synced.floors.menus.is_empty());
        // A menu sync puts back as shipped is counted.
        let shipped = contents.replacing_overrides(BTreeMap::new());
        assert_eq!(shipped.floors.menus["home"], 6);
    }

    #[test]
    fn floors_keep_to_what_is_needed_and_within_the_limit() {
        let mut floors: BTreeMap<String, u32> = (0..MAX_FLOORS + 2)
            .map(|n| (format!("p{n}"), u32::try_from(n).unwrap() + 10))
            .collect();
        floors.insert("saved-at".into(), 1);
        floors.insert("saved-above".into(), 3);
        keep_needed(&mut floors, |key| match key {
            "saved-above" => Some(4),
            "saved-at" => Some(1),
            _ => None,
        });
        assert_eq!(floors.len(), MAX_FLOORS);
        // A panel saved at or above its floor no longer needs it.
        assert!(!floors.contains_key("saved-above"));
        assert!(!floors.contains_key("saved-at"));
        // Over the limit, the lowest go first.
        assert!(!floors.contains_key("p0"));
        assert!(!floors.contains_key("p1"));
        assert!(floors.contains_key(&format!("p{}", MAX_FLOORS + 1)));
        // Only a version under its floor still needs it.
        let mut floors = BTreeMap::from([("a".to_string(), 5)]);
        keep_needed(&mut floors, |_| Some(5));
        assert!(floors.is_empty());
        let mut floors = BTreeMap::from([("a".to_string(), 5)]);
        keep_needed(&mut floors, |_| Some(4));
        assert_eq!(floors["a"], 5);
    }

    #[test]
    fn a_crash_after_a_sync_wrote_floors_keeps_the_ones_still_needed() {
        let folder = test_folder();
        // R is saved at 50, and the cap's worth of panels were deleted.
        let deleted: BTreeMap<String, u32> = (0..MAX_FLOORS)
            .map(|n| (format!("d{n}"), u32::try_from(n).unwrap() + 1))
            .collect();
        let current = Contents {
            panels: vec![at("r", 50)],
            floors: Floors {
                panels: deleted,
                menus: BTreeMap::new(),
            },
            ..Contents::default()
        };
        persist(&folder, &Contents::default(), &current).unwrap();
        // Sync takes R away and brings back the newest deleted panel.
        let last = format!("d{}", MAX_FLOORS - 1);
        let synced = current.replacing_panels(vec![at(&last, 3)]);
        assert_eq!(synced.panels[0].version, 1025);
        assert_eq!(synced.floors.panels["r"], 50);
        assert!(!synced.floors.panels.contains_key(&last));
        // The app stops after the floors are written and before
        // panels.json is: the old panels file is read with the new floors.
        let old_panels = std::fs::read(folder.join(STORE_FILE)).unwrap();
        std::fs::remove_file(folder.join(STORE_FILE)).unwrap();
        std::fs::create_dir(folder.join(STORE_FILE)).unwrap();
        assert!(persist(&folder, &current, &synced).is_err());
        std::fs::remove_dir(folder.join(STORE_FILE)).unwrap();
        std::fs::write(folder.join(STORE_FILE), old_panels).unwrap();
        let on_disk = std::fs::read(folder.join(FLOORS_FILE)).unwrap();
        assert_eq!(Floors::load(&on_disk).unwrap().panels.len(), MAX_FLOORS + 1);
        let loaded = read_folder(&folder);
        assert_eq!(loaded.panels, current.panels);
        // R's floor equals its saved version, so it goes, and every floor of
        // a panel still deleted stays, the lowest included.
        assert!(!loaded.floors.panels.contains_key("r"));
        assert_eq!(loaded.floors.panels.len(), MAX_FLOORS);
        assert_eq!(loaded.floors.panels["d0"], 1);
        assert_eq!(
            loaded.floors.panels[&last],
            u32::try_from(MAX_FLOORS).unwrap()
        );
    }

    #[test]
    fn floors_are_saved_apart_so_the_panels_file_keeps_its_shape() {
        let without = Contents::with_panels(vec![at("b", 2)]);
        let deleted = Contents::with_panels(vec![at("a", 4), at("b", 2)])
            .deleting("a", Expect::Version(4))
            .unwrap();
        assert!(!deleted.floors.panels.is_empty());
        // `panels.json` is exactly what it would be without floors, so an
        // older build, which refuses fields it does not know, still reads it.
        let file = serde_json::to_value(store_file(&deleted)).unwrap();
        assert_eq!(file, serde_json::to_value(store_file(&without)).unwrap());
        assert_eq!(
            file,
            serde_json::json!({
                "schemaVersion": 1,
                "panels": [serde_json::to_value(at("b", 2)).unwrap()],
                "overrides": {},
                "extras": {},
            })
        );
        assert!(deleted.same_store(&without));
        assert!(!deleted.same_store(&Contents::default()));
        let bytes = serde_json::to_vec(&store_file(&deleted)).unwrap();
        assert_eq!(load(&bytes).unwrap(), without);
    }

    #[test]
    fn a_panel_at_or_under_its_floor_saves_above_it() {
        // As after a rollback: the panel is back at 3, but 5 was reached
        // before it was deleted.
        let contents = Contents {
            panels: vec![at("a", 3)],
            floors: Floors {
                panels: BTreeMap::from([("a".to_string(), 5)]),
                menus: BTreeMap::new(),
            },
            ..Contents::default()
        }
        .tidied();
        assert_eq!(contents.floors.panels["a"], 5);
        let (next, saved) = contents.saving(at("a", 3), Expect::Version(3)).unwrap();
        assert_eq!(saved.version, 6);
        assert!(next.floors.panels.is_empty());
    }

    /// A new, empty folder for one test's files, removed when the test ends,
    /// whether or not it passed.
    struct TestFolder(PathBuf);

    impl std::ops::Deref for TestFolder {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn test_folder() -> TestFolder {
        let folder =
            std::env::temp_dir().join(format!("switchify-panels-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        TestFolder(folder)
    }

    #[test]
    fn the_store_is_saved_and_read_back_from_its_folder() {
        let folder = test_folder();
        assert_eq!(read_folder(&folder), Contents::default());
        let start = Contents::with_panels(vec![at("a", 4), at("b", 2)]);
        persist(&folder, &Contents::default(), &start).unwrap();
        let deleted = start.deleting("a", Expect::Version(4)).unwrap();
        persist(&folder, &start, &deleted).unwrap();
        assert_eq!(read_folder(&folder), deleted);
        // A floor no longer needed is dropped from the file too.
        let (again, _) = deleted.saving(at("a", 1), Expect::Absent).unwrap();
        persist(&folder, &deleted, &again).unwrap();
        assert_eq!(read_folder(&folder), again);
        assert!(!std::fs::read_to_string(folder.join(FLOORS_FILE))
            .unwrap()
            .contains("\"a\""));
        // A floor the file still has for a panel saved above it is dropped
        // on load.
        std::fs::write(folder.join(FLOORS_FILE), br#"{"panels":{"b":1}}"#).unwrap();
        assert!(read_folder(&folder).floors.panels.is_empty());
    }

    #[test]
    fn copy_numbers_do_not_stack_or_strip_unrelated_suffixes() {
        let saved = [
            sample("a", "One"),
            sample("b", "One (2)"),
            sample("c", "Week (2026)"),
        ];
        let mut copies = saved.clone();
        resolve_names(&saved, &mut copies);
        assert_eq!(
            copies.map(|panel| panel.name),
            ["One (3)", "One (4)", "Week (2026) (2)"]
        );
    }

    #[test]
    fn updating_imports_keeps_order_and_advances_only_changed_versions() {
        let folder = test_folder();
        let start = Contents::with_panels(vec![at("a", 4), at("b", 3)]);
        let current = Mutex::new(start.clone());
        let mut changed = at("a", 1);
        changed.description = "Revised".into();
        let incoming = [at("b", 1), changed.clone(), at("c", 1)];
        let apply = |expected: &[CustomPanel]| {
            apply_import_in(&folder, current.lock().unwrap(), expected, &incoming, || {})
        };
        assert!(apply(&start.panels).unwrap());
        changed.version = 5;
        let saved = read_folder(&folder).panels;
        assert_eq!(saved, [changed, at("b", 3), at("c", 1)]);
        assert!(!apply(&start.panels).unwrap());
        assert!(apply(&saved).unwrap());
        assert_eq!(read_folder(&folder).panels, saved);
    }

    #[test]
    fn import_notifies_only_after_saving_the_whole_set_against_the_reviewed_state() {
        let folder = test_folder();
        let start = Contents::with_panels(vec![at("a", 2)]);
        persist(&folder, &Contents::default(), &start).unwrap();
        let current = Mutex::new(start.clone());
        let notifications = std::cell::Cell::new(0);
        let additions = [at("b", 1), at("c", 1)];
        let import = |expected: &[CustomPanel]| {
            apply_import_in(
                &folder,
                current.lock().unwrap(),
                expected,
                &additions,
                || {
                    assert_eq!(*current.try_lock().unwrap(), read_folder(&folder));
                    notifications.set(notifications.get() + 1);
                },
            )
        };
        assert!(!import(&[at("a", 1)]).unwrap());
        let blocked = folder.join(STORE_FILE).with_extension("json.tmp");
        std::fs::create_dir(&blocked).unwrap();
        assert!(import(&start.panels).is_err());
        assert_eq!(*current.lock().unwrap(), start);
        assert_eq!(read_folder(&folder), start);
        assert_eq!(notifications.get(), 0);
        std::fs::remove_dir(blocked).unwrap();
        assert!(import(&start.panels).unwrap());
        assert_eq!(
            read_folder(&folder).panels,
            [at("a", 2), at("b", 1), at("c", 1)]
        );
        assert_eq!(notifications.get(), 1);
    }

    #[test]
    fn a_failed_save_never_leaves_a_deleted_panel_without_its_floor() {
        let folder = test_folder();
        let start = Contents::with_panels(vec![at("a", 4)]);
        persist(&folder, &Contents::default(), &start).unwrap();
        let deleted = start.deleting("a", Expect::Version(4)).unwrap();
        persist(&folder, &start, &deleted).unwrap();
        // Making it again drops its floor, but writing the panels fails, so
        // the panel is still deleted on disk and its floor must stay.
        let (again, _) = deleted.saving(at("a", 1), Expect::Absent).unwrap();
        std::fs::remove_file(folder.join(STORE_FILE)).unwrap();
        std::fs::create_dir(folder.join(STORE_FILE)).unwrap();
        assert!(persist(&folder, &deleted, &again).is_err());
        assert_eq!(read_folder(&folder).floors.panels["a"], 4);
        std::fs::remove_dir(folder.join(STORE_FILE)).unwrap();
        // A floor that rises is on disk before the panels file is written.
        let deleting = again.deleting("a", Expect::Version(5)).unwrap();
        std::fs::create_dir(folder.join(STORE_FILE)).unwrap();
        assert!(persist(&folder, &again, &deleting).is_err());
        assert_eq!(read_folder(&folder).floors.panels["a"], 5);
    }

    #[test]
    fn unusable_files_are_set_aside_or_ignored_when_read() {
        let folder = test_folder();
        std::fs::write(folder.join(STORE_FILE), b"not json").unwrap();
        std::fs::write(folder.join(FLOORS_FILE), b"not json").unwrap();
        assert_eq!(read_folder(&folder), Contents::default());
        // The damaged panels file is kept aside; the floors file only held
        // floors, so it is left to be replaced.
        assert_eq!(
            std::fs::read(folder.join("panels.json.bad")).unwrap(),
            b"not json"
        );
        assert!(!folder.join(STORE_FILE).exists());
        // Floors without a panels file still load.
        std::fs::write(folder.join(FLOORS_FILE), br#"{"menus":{"home":3}}"#).unwrap();
        assert_eq!(read_folder(&folder).floors.menus["home"], 3);
    }

    #[test]
    fn the_floors_file_round_trips_and_is_ignored_when_unusable() {
        let floors = Floors {
            panels: BTreeMap::from([("a".to_string(), 4)]),
            menus: BTreeMap::from([("home".to_string(), 6)]),
        };
        let value = serde_json::to_value(&floors).unwrap();
        assert_eq!(
            value,
            serde_json::json!({ "panels": { "a": 4 }, "menus": { "home": 6 } })
        );
        assert_eq!(
            Floors::load(&serde_json::to_vec(&value).unwrap()).unwrap(),
            floors
        );
        // Either half may be missing, and a field a newer build adds is
        // passed over rather than losing every floor.
        assert_eq!(Floors::load(b"{}").unwrap(), Floors::default());
        assert_eq!(
            Floors::load(br#"{"menus":{"home":6},"later":true}"#)
                .unwrap()
                .menus["home"],
            6
        );
        assert!(Floors::load(b"not json").is_none());
        assert!(Floors::load(br#"{"panels":{"a":-1}}"#).is_none());
        // A file too large to be real reads as none.
        let huge = vec![b' '; MAX_FLOORS_BYTES + 1];
        assert!(Floors::load(&huge).is_none());
    }

    #[test]
    fn floors_over_the_cap_keep_the_needed_and_highest_rather_than_all_being_lost() {
        let full: BTreeMap<String, u32> = (1..MAX_FLOORS)
            .map(|n| (format!("p{n}"), u32::try_from(n).unwrap() + 10))
            .collect();
        // The set written before `panels.json` is every floor of both sets,
        // uncapped, so a new low floor is never pushed out by an old one.
        let current = Floors {
            panels: full
                .clone()
                .into_iter()
                .chain([("unneeded-high".to_string(), 9999)])
                .collect(),
            menus: BTreeMap::new(),
        };
        let next = Floors {
            panels: BTreeMap::from([("needed-low".to_string(), 1)]),
            menus: BTreeMap::new(),
        };
        let written = current.highest_with(&next);
        assert_eq!(written.panels.len(), MAX_FLOORS + 1);
        assert_eq!(written.panels["needed-low"], 1);
        // A crash before the prune leaves that set on disk, over the cap.
        // It loads whole; tidying drops the floor no longer needed (its
        // panel is saved above it) before the cap, so the needed low one
        // stays.
        let file = serde_json::to_vec_pretty(&written).unwrap();
        let loaded = Floors::load(&file).unwrap();
        assert_eq!(loaded, written);
        let tidied = Contents {
            panels: vec![at("unneeded-high", 10_000)],
            floors: loaded,
            ..Contents::default()
        }
        .tidied();
        assert_eq!(tidied.floors.panels.len(), MAX_FLOORS);
        assert_eq!(tidied.floors.panels["needed-low"], 1);
        assert!(!tidied.floors.panels.contains_key("unneeded-high"));
        // Still over the cap after tidying, the lowest go; at it, none do.
        let mut over = written.panels.clone();
        cap(&mut over);
        assert_eq!(over.len(), MAX_FLOORS);
        assert!(!over.contains_key("needed-low"));
        let mut at_cap = tidied.floors.panels.clone();
        cap(&mut at_cap);
        assert_eq!(at_cap, tidied.floors.panels);
        // The most an uncapped pre-write set can hold, both sets full of the
        // longest ids, still loads.
        let longest = |prefix: char, n: usize| format!("{prefix}{n:0>63}");
        let both_full = Floors {
            panels: (0..MAX_FLOORS * 2)
                .map(|n| (longest('p', n), u32::MAX))
                .collect(),
            menus: (0..MAX_FLOORS * 2)
                .map(|n| (longest('m', n), u32::MAX))
                .collect(),
        };
        let file = serde_json::to_vec_pretty(&both_full).unwrap();
        assert!(file.len() <= MAX_FLOORS_BYTES, "{}", file.len());
        assert_eq!(Floors::load(&file).unwrap(), both_full);
    }

    #[test]
    fn the_editor_hears_of_a_change_and_other_refusals_as_errors() {
        let list = || vec![at("a", 2)];
        assert_eq!(
            editor_outcome(Ok(()), list),
            Ok(EditorOutcome::Done { list: list() })
        );
        for refusal in [Refusal::Conflict { current: 2 }, Refusal::NotFound] {
            assert_eq!(
                editor_outcome(Err(refusal), list),
                Ok(EditorOutcome::Changed { list: list() })
            );
        }
        assert_eq!(
            editor_outcome(Err(Refusal::Invalid("Name it.".into())), list),
            Err("Name it.".into())
        );
        assert_eq!(
            editor_outcome(Err(Refusal::Failed("Disk full.".into())), list),
            Err("Disk full.".into())
        );
        assert_eq!(
            serde_json::to_value(EditorOutcome::Changed { list: 1 }).unwrap(),
            serde_json::json!({ "outcome": "changed", "list": 1 })
        );
        assert_eq!(
            serde_json::to_value(EditorOutcome::Done { list: 1 }).unwrap(),
            serde_json::json!({ "outcome": "done", "list": 1 })
        );
        // Deleting a panel already gone, or putting back a menu already as
        // shipped, is what was asked for; any other change is still one.
        assert_eq!(already_deleted_is_done(Err(Refusal::NotFound)), Ok(()));
        assert_eq!(
            already_deleted_is_done(Err(Refusal::Conflict { current: 3 })),
            Err(Refusal::Conflict { current: 3 })
        );
        assert_eq!(already_shipped_is_done(Ok(false)), Ok(()));
        assert_eq!(
            already_shipped_is_done(Err(Refusal::Conflict { current: 0 })),
            Ok(())
        );
        assert_eq!(
            already_shipped_is_done(Err(Refusal::Conflict { current: 2 })),
            Err(Refusal::Conflict { current: 2 })
        );
    }
}
