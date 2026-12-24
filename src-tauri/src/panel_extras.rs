//! Extra tiles around the built-in keys of the Mouse panel and the Keyboard:
//! rows below the keys and columns to their right. The built-in keys never
//! change; the user's tiles are stored and synced per panel.
use crate::{
    custom_panels::{Cell, MAX_CELLS_PER_ROW},
    panel_actions::PanelAction,
    scan_panel::{PanelKey, KEY_GAP},
    scanning::TileRole,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Rows a panel takes below its keys. Few, so the panel stays on screen.
pub const MAX_ROWS: usize = 4;
/// Columns a panel takes beside its keys, and tiles in each.
pub const MAX_COLUMNS: usize = 2;
pub const MAX_COLUMN_CELLS: usize = 6;

/// A native panel that takes extra tiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Target {
    Mouse,
    Keyboard,
}

pub const ALL: [Target; 2] = [Target::Mouse, Target::Keyboard];

impl Target {
    /// The key the tiles are stored under.
    pub fn key(self) -> &'static str {
        match self {
            Self::Mouse => "mouse",
            Self::Keyboard => "keyboard",
        }
    }
    /// The name the Panels page lists the panel under.
    pub fn label(self) -> &'static str {
        match self {
            Self::Mouse => "Mouse panel",
            Self::Keyboard => "Keyboard",
        }
    }
    /// The name on the bar along the panel's top. Like every panel title it
    /// is a bare name in sentence case, the words of the Home tile that
    /// opens the panel, with no "panel" or "menu" after it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Mouse => "Mouse",
            Self::Keyboard => "Keyboard",
        }
    }
    pub fn from_key(key: &str) -> Option<Self> {
        ALL.into_iter().find(|target| target.key() == key)
    }
}

pub type Rows = Vec<Vec<Cell>>;

/// The tiles a user added around one panel's keys. Rows run below the keys;
/// each column runs down the right of the panel from its top row.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PanelExtras {
    #[serde(default)]
    pub rows: Rows,
    #[serde(default)]
    pub columns: Rows,
}

impl PanelExtras {
    /// Keep the page controls below the user's rows.
    pub fn insert_rows<K>(&self, rows: &mut Vec<Vec<K>>, key: impl Fn(usize, usize) -> K) {
        let before_controls = rows.len().saturating_sub(1);
        rows.splice(
            before_controls..before_controls,
            self.rows
                .iter()
                .enumerate()
                .map(|(row, cells)| (0..cells.len()).map(|column| key(row, column)).collect()),
        );
    }

    /// Columns start at the top, after any prediction row has been added.
    /// A column longer than the panel adds rows below the page controls.
    pub fn append_columns<K>(&self, rows: &mut Vec<Vec<K>>, key: impl Fn(usize, usize) -> K) {
        for (column, cells) in self.columns.iter().enumerate() {
            if rows.len() < cells.len() {
                rows.resize_with(cells.len(), Vec::new);
            }
            for (index, row) in rows.iter_mut().take(cells.len()).enumerate() {
                row.push(key(column, index));
            }
        }
    }

    #[cfg(test)]
    pub fn rows(rows: Rows) -> Self {
        Self {
            rows,
            columns: Vec::new(),
        }
    }
    /// Opaque content revision; no panel text is exposed in the token.
    pub fn revision(&self) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(serde_json::to_vec(self).expect("extras are JSON"))
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && self.columns.is_empty()
    }
    /// Trims the labels so equal tiles compare equal.
    pub fn normalized(mut self) -> Self {
        for cell in self
            .rows
            .iter_mut()
            .chain(self.columns.iter_mut())
            .flatten()
        {
            cell.label = cell.label.trim().into();
        }
        self
    }
    /// Checks one panel's tiles. None at all is fine: the panel is as it came.
    pub fn validate(&self) -> Result<(), String> {
        validate_rows(&self.rows)?;
        validate_columns(&self.columns)
    }
    pub(crate) fn validate_for(&self, target: Target) -> Result<(), String> {
        self.validate()?;
        if target != Target::Keyboard {
            for cell in self.rows.iter().chain(&self.columns).flatten() {
                cell.action.validate_static_tile()?;
            }
        }
        Ok(())
    }
    /// A column is as wide as its widest tile, in key widths.
    pub fn column_width(&self, column: usize) -> f64 {
        self.columns.get(column).map_or(1.0, |cells| {
            cells
                .iter()
                .map(|cell| f64::from(cell.span))
                .fold(1.0, f64::max)
        })
    }
    /// A tile's share of its extra row, in key widths. The row shares the
    /// width of the panel's widest row of keys, `keys_width` key widths of
    /// `key_width` with their gaps, between its tiles by span, as a row on
    /// the user's panels does, so the keys decide how wide the panel is.
    pub fn row_weight(&self, row: usize, column: usize, keys_width: f64, key_width: f64) -> f64 {
        let Some(cells) = self.rows.get(row) else {
            return 1.0;
        };
        // The row's own gaps come out of the keys' width.
        let gaps = cells.len().saturating_sub(1) as f64 * KEY_GAP / key_width;
        let keys = keys_width - gaps;
        let total: f64 = cells.iter().map(|cell| f64::from(cell.span)).sum();
        let span = cells.get(column).map_or(1.0, |cell| f64::from(cell.span));
        span * keys.max(1.0) / total.max(1.0)
    }
    /// A row as drawn with `columns` columns beside the keys: the row's own
    /// `keys`, a blank that brings them to `keys_width` key widths so every
    /// column lines up, then a slot for each column. A slot holds
    /// `column_tile(column)`, or a blank as wide as the column where the row
    /// has no tile in it. A row a column added below the keys is blank across
    /// the whole width of the keys. Without columns the keys stretch across
    /// the panel, so they are drawn as they are.
    pub fn lay_out_row(
        &self,
        mut keys: Vec<PanelKey>,
        keys_width: f64,
        key_width: f64,
        columns: usize,
        column_tile: impl Fn(usize) -> Option<PanelKey>,
    ) -> Vec<PanelKey> {
        if columns == 0 {
            return keys;
        }
        let widest = keys_width * key_width;
        let slack = if keys.is_empty() {
            widest
        } else {
            let width = keys.iter().map(|key| key.weight).sum::<f64>() * key_width
                + keys.len().saturating_sub(1) as f64 * KEY_GAP;
            widest - width - KEY_GAP
        };
        if slack > 0.5 {
            let mut blank = PanelKey::blank();
            blank.weight = slack / key_width;
            keys.push(blank);
        }
        for column in 0..columns {
            keys.push(column_tile(column).unwrap_or_else(|| {
                let mut blank = PanelKey::blank();
                blank.weight = self.column_width(column);
                blank
            }));
        }
        keys
    }
}

/// Extra tiles by panel key. A panel without any has no entry.
pub type Extras = BTreeMap<String, PanelExtras>;

/// One of a panel's built-in keys, as the Panels page draws it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PictureCell {
    pub label: String,
    /// Width relative to a normal key of that panel.
    pub weight: f64,
    /// Set on the page keys, which are drawn as one strip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<PicturePage>,
}

/// Whether a page key in a picture is for the page the picture shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PicturePage {
    Current,
    Other,
}

/// The built-in keys of a panel, for a picture of it with its extra tiles.
pub fn fixed_picture(target: Target) -> Vec<Vec<PictureCell>> {
    let rows = match target {
        Target::Mouse => crate::scan_mouse::MousePanel::fixed_picture(),
        Target::Keyboard => {
            crate::scan_keyboard::Keyboard::fixed_picture(cfg!(target_os = "macos"))
        }
    };
    rows.into_iter()
        .map(|row| {
            row.into_iter()
                .map(|key| PictureCell {
                    page: match key.role {
                        TileRole::CurrentPage => Some(PicturePage::Current),
                        TileRole::Page => Some(PicturePage::Other),
                        _ => None,
                    },
                    label: key.text,
                    weight: key.weight,
                })
                .collect()
        })
        .collect()
}

/// Checks the rows below a panel's keys.
pub fn validate_rows(rows: &[Vec<Cell>]) -> Result<(), String> {
    if rows.len() > MAX_ROWS {
        return Err(format!("A panel takes up to {MAX_ROWS} extra rows."));
    }
    for (row_index, row) in rows.iter().enumerate() {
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

/// Checks the columns beside a panel's keys.
pub fn validate_columns(columns: &[Vec<Cell>]) -> Result<(), String> {
    if columns.len() > MAX_COLUMNS {
        return Err(format!("A panel takes up to {MAX_COLUMNS} extra columns."));
    }
    for (column_index, column) in columns.iter().enumerate() {
        if column.is_empty() || column.len() > MAX_COLUMN_CELLS {
            return Err(format!(
                "Column {} needs 1 to {MAX_COLUMN_CELLS} tiles.",
                column_index + 1
            ));
        }
        for (cell_index, cell) in column.iter().enumerate() {
            cell.validate(&format!(
                "Column {}, tile {}",
                column_index + 1,
                cell_index + 1
            ))?;
        }
    }
    Ok(())
}

/// Checks a whole set, as saved or synced. Every key names a panel that
/// takes extra tiles, and no panel is listed with none.
pub fn validate_all(extras: &Extras) -> Result<(), String> {
    for (key, panel) in extras {
        let target = Target::from_key(key).ok_or("That panel cannot be changed.")?;
        if panel.is_empty() {
            return Err("A panel without extra tiles is not listed.".into());
        }
        panel.validate_for(target)?;
    }
    Ok(())
}

/// Tiles keyed by panel rather than by name, for the runtime.
pub fn by_target(extras: &Extras) -> BTreeMap<Target, PanelExtras> {
    extras
        .iter()
        .filter_map(|(key, panel)| Some((Target::from_key(key)?, panel.clone())))
        .collect()
}

/// How a tile is drawn on a native panel: in its colour if the user gave it
/// one; otherwise the ways out look like the panel's own bottom row.
pub fn role(cell: &Cell) -> TileRole {
    match (cell.color, &cell.action) {
        (Some(color), _) => TileRole::Tinted(color),
        (None, PanelAction::Back | PanelAction::Close) => TileRole::Toolbar,
        _ => TileRole::Utility,
    }
}

/// Whether choosing the tile leaves the current page without sending input.
pub fn leaves(action: &PanelAction) -> bool {
    matches!(
        action,
        PanelAction::OpenPanel { .. }
            | PanelAction::OpenCustomPanel { .. }
            | PanelAction::MyPanels
            | PanelAction::Predictions
            | PanelAction::Back
            | PanelAction::Close
    )
}

/// Prepares synced tiles to replace `local`: validates them and drops
/// panels listed with none. Returns `None` when nothing would change.
pub fn plan_replacement(local: &Extras, incoming: Extras) -> Result<Option<Extras>, String> {
    let incoming: Extras = incoming
        .into_iter()
        .map(|(key, panel)| (key, panel.normalized()))
        .filter(|(_, panel)| !panel.is_empty())
        .collect();
    validate_all(&incoming)?;
    if incoming == *local {
        return Ok(None);
    }
    Ok(Some(incoming))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_sync::merge_by_key as merge;

    pub(crate) fn tile(label: &str, action: PanelAction) -> Cell {
        Cell {
            label: label.into(),
            action,
            span: 1,
            color: None,
            show_icon: false,
        }
    }

    fn spanned(span: u8) -> Cell {
        Cell {
            span,
            ..tile("", PanelAction::Back)
        }
    }

    fn drawn(weight: f64) -> PanelKey {
        PanelKey {
            weight,
            ..PanelKey::blank()
        }
    }

    #[test]
    fn extra_rows_share_the_width_of_the_keys_by_span() {
        let extras = PanelExtras::rows(vec![vec![spanned(1), spanned(3)]]);
        // Four keys of 100 with three gaps between them; the row's one gap
        // comes out of that.
        let keys_width = 4.0 + 3.0 * KEY_GAP / 100.0;
        let room = keys_width - KEY_GAP / 100.0;
        assert_eq!(extras.row_weight(0, 0, keys_width, 100.0), room / 4.0);
        assert_eq!(extras.row_weight(0, 1, keys_width, 100.0), 3.0 * room / 4.0);
        // Keys narrower than the row's gaps still leave each span a key wide,
        // on the mouse panel as on the keyboard.
        let crowded = PanelExtras::rows(vec![vec![spanned(1); 8]]);
        assert_eq!(crowded.row_weight(0, 0, 0.5, 100.0), 1.0 / 8.0);
        // A tile the row no longer has is a key wide.
        assert_eq!(extras.row_weight(5, 0, keys_width, 100.0), 1.0);
    }

    #[test]
    fn a_row_with_columns_beside_it_keeps_the_columns_lined_up() {
        let extras = PanelExtras {
            rows: Vec::new(),
            columns: vec![vec![spanned(1), spanned(2)], vec![spanned(1)]],
        };
        assert_eq!(extras.column_width(0), 2.0);
        assert_eq!(extras.column_width(1), 1.0);
        assert_eq!(extras.column_width(7), 1.0);
        let keys_width = 4.0 + 3.0 * KEY_GAP / 100.0;
        let tiles = |row: Vec<PanelKey>| {
            extras.lay_out_row(row, keys_width, 100.0, 2, |column| {
                (column == 0).then(|| PanelKey {
                    text: "Column".into(),
                    ..drawn(2.0)
                })
            })
        };
        // A full row needs no filler: its column slots follow straight on.
        let full = tiles((0..4).map(|_| drawn(1.0)).collect());
        assert_eq!(full.len(), 6);
        assert_eq!(full[4].text, "Column");
        // The second column has no tile here: a blank as wide as it holds its place.
        assert!(full[5].blank);
        assert_eq!(full[5].weight, 1.0);
        // A short row is padded to the keys' width before the columns.
        let short = tiles(vec![drawn(1.0), drawn(1.0)]);
        assert_eq!(short.len(), 5);
        assert!(short[2].blank);
        let width = 2.0 * 100.0 + KEY_GAP + short[2].weight * 100.0 + KEY_GAP;
        assert!((width - keys_width * 100.0).abs() < 1e-9);
        // A row only a column reaches is blank across the keys.
        let empty = tiles(Vec::new());
        assert_eq!(empty[0].weight, keys_width);
        // Without columns, the keys are drawn as they are.
        let alone = extras.lay_out_row(vec![drawn(1.0)], keys_width, 100.0, 0, |_| None);
        assert_eq!(alone.len(), 1);
    }

    #[test]
    fn predictions_only_save_on_the_keyboard() {
        for action in [PanelAction::Prediction, PanelAction::Predictions] {
            let tiles = vec![vec![tile("Words", action)]];
            for extras in [
                PanelExtras::rows(tiles.clone()),
                PanelExtras {
                    columns: tiles,
                    ..Default::default()
                },
            ] {
                assert_eq!(extras.validate_for(Target::Keyboard), Ok(()));
                assert!(extras.validate_for(Target::Mouse).is_err());
            }
        }
    }

    #[test]
    fn rows_and_columns_are_checked_like_panel_rows_and_capped() {
        let hello = tile(
            "Hello",
            PanelAction::Text {
                text: "Hello".into(),
            },
        );
        assert_eq!(validate_rows(&[]), Ok(()));
        assert_eq!(validate_rows(&[vec![hello.clone()]]), Ok(()));
        assert!(validate_rows(&vec![vec![hello.clone()]; MAX_ROWS + 1]).is_err());
        assert!(validate_rows(&[vec![]]).is_err());
        let mut blank = hello.clone();
        blank.label = " ".into();
        assert!(validate_rows(&[vec![blank]]).is_err());
        let mut wide = hello.clone();
        wide.span = 5;
        assert!(validate_rows(&[vec![wide]]).is_err());
        assert_eq!(validate_columns(&[vec![hello.clone()]]), Ok(()));
        assert!(validate_columns(&vec![vec![hello.clone()]; MAX_COLUMNS + 1]).is_err());
        assert!(validate_columns(&[vec![hello.clone(); MAX_COLUMN_CELLS + 1]]).is_err());
        assert!(validate_columns(&[vec![]]).is_err());

        let mut extras = Extras::new();
        extras.insert("mouse".into(), PanelExtras::rows(vec![vec![hello.clone()]]));
        assert_eq!(validate_all(&extras), Ok(()));
        assert_eq!(
            by_target(&extras).keys().copied().collect::<Vec<_>>(),
            [Target::Mouse]
        );
        extras.insert("keyboard".into(), PanelExtras::default());
        assert!(validate_all(&extras).is_err());
        extras.remove("keyboard");
        extras.insert("home".into(), PanelExtras::rows(vec![vec![hello]]));
        assert!(validate_all(&extras).is_err());
        assert_eq!(Target::from_key("keyboard"), Some(Target::Keyboard));
        assert_eq!(Target::from_key("Mouse"), None);
    }

    #[test]
    fn a_panel_is_titled_with_the_words_of_the_home_tile_that_opens_it() {
        use crate::scan_menu::Item;
        assert_eq!(Target::Mouse.title(), Item::MousePanel.label());
        assert_eq!(Target::Keyboard.title(), Item::Keyboard.label());
    }

    #[test]
    fn ways_out_are_drawn_as_toolbar_keys_and_leave_the_panel() {
        assert_eq!(role(&tile("Close", PanelAction::Close)), TileRole::Toolbar);
        assert_eq!(role(&tile("Pause", PanelAction::Pause)), TileRole::Utility);
        // A colour the user chose wins over either.
        let mut close = tile("Close", PanelAction::Close);
        close.color = Some(crate::panel_theme::TileColor::Red);
        assert_eq!(
            role(&close),
            TileRole::Tinted(crate::panel_theme::TileColor::Red)
        );
        assert!(!leaves(&PanelAction::Prediction));
        assert!(leaves(&PanelAction::Predictions));
        assert!(leaves(&PanelAction::Back));
        assert!(leaves(&PanelAction::MyPanels));
        assert!(!leaves(&PanelAction::Text { text: "x".into() }));
        assert!(!leaves(&PanelAction::Reverse));
    }

    #[test]
    fn synced_tiles_replace_only_when_different_and_merge_per_panel() {
        let hello = vec![vec![tile(
            " Hello ",
            PanelAction::Text {
                text: "Hello".into(),
            },
        )]];
        let trimmed = PanelExtras::rows(hello.clone()).normalized();
        let mut local = Extras::new();
        local.insert("mouse".into(), trimmed.clone());
        let mut incoming = Extras::new();
        incoming.insert("mouse".into(), PanelExtras::rows(hello.clone()));
        incoming.insert("keyboard".into(), PanelExtras::default());
        assert_eq!(plan_replacement(&local, incoming.clone()), Ok(None));
        incoming.insert(
            "keyboard".into(),
            PanelExtras {
                rows: Vec::new(),
                columns: hello.clone(),
            },
        );
        let planned = plan_replacement(&local, incoming).unwrap().unwrap();
        assert_eq!(planned["keyboard"].columns, trimmed.rows);
        let mut bad = Extras::new();
        bad.insert("editing".into(), PanelExtras::rows(hello.clone()));
        assert!(plan_replacement(&local, bad).is_err());

        // Added here, removed there since the base: the addition stays.
        let base = Extras::new();
        let mut cloud = local.clone();
        cloud.remove("mouse");
        assert_eq!(merge(&base, &local, &local, &cloud), local);
        // Changed on both sides: the account wins.
        let mut changed = local.clone();
        changed.get_mut("mouse").unwrap().rows[0][0].label = "Hi".into();
        assert_eq!(merge(&base, &base, &local, &changed), changed);
        // Removed on one side, untouched on the other: removed.
        assert_eq!(merge(&local, &local, &local, &base), base);
    }

    #[test]
    fn pictures_show_the_built_in_keys() {
        let mouse = fixed_picture(Target::Mouse);
        assert_eq!(mouse.len(), 5);
        assert_eq!(mouse[0][0].label, "Left click");
        assert_eq!(mouse[4].last().unwrap().label, "Close");
        let keyboard = fixed_picture(Target::Keyboard);
        assert!(keyboard.len() >= 5);
        assert!(keyboard
            .iter()
            .flatten()
            .any(|cell| cell.label == "Space" && cell.weight > 1.0));
        let pages = |rows: &[Vec<PictureCell>]| -> Vec<(String, PicturePage)> {
            rows.iter()
                .flatten()
                .filter_map(|cell| Some((cell.label.clone(), cell.page?)))
                .collect()
        };
        assert_eq!(
            pages(&mouse),
            [
                ("Movement".into(), PicturePage::Current),
                ("Speed and more".into(), PicturePage::Other)
            ]
        );
        assert_eq!(
            pages(&keyboard),
            [
                ("Letters".into(), PicturePage::Current),
                ("Navigation".into(), PicturePage::Other),
                ("Symbols".into(), PicturePage::Other)
            ]
        );
        // The app window reads this name, and finds it only on page keys.
        let json = |cell| serde_json::to_value(cell).unwrap();
        assert_eq!(json(&mouse[4][1])["page"], "current");
        assert!(json(&mouse[0][0]).get("page").is_none());
    }
}
