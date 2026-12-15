use crate::custom_panels::{self, Cell, CustomPanel, MAX_PANELS};
use crate::panel_actions::PanelAction;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

const FORMAT: &str = "switchify.panel";
const VERSION: u32 = 1;
const INVALID: &str =
    "Choose a valid Switchify Panel file. This file is damaged or contains an unsupported tile.";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Document {
    format: String,
    schema_version: u32,
    roots: Vec<String>,
    panels: Vec<FilePanel>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FilePanel {
    id: String,
    name: String,
    description: String,
    rows: Vec<Vec<Cell>>,
}

pub(super) struct Bundle {
    pub roots: Vec<String>,
    pub panels: Vec<CustomPanel>,
}

impl Bundle {
    pub fn select(source: &[CustomPanel], roots: Vec<String>) -> Result<Self, String> {
        let mut seen: HashSet<_> = roots.iter().cloned().collect();
        if roots.is_empty() || seen.len() != roots.len() || roots.len() > MAX_PANELS {
            return Err("Choose one or more different panels.".into());
        }
        let mut pending = std::collections::VecDeque::from(roots.clone());
        let mut panels = Vec::new();
        while let Some(id) = pending.pop_front() {
            let panel = source
                .iter()
                .find(|panel| panel.id == id)
                .ok_or("A selected panel no longer exists.")?;
            for (row_index, row) in panel.rows.iter().enumerate() {
                for (column, cell) in row.iter().enumerate() {
                    if let PanelAction::OpenCustomPanel { id } = &cell.action {
                        if !source.iter().any(|target| &target.id == id) {
                            return Err(format!("{}: row {}, tile {} links to a missing panel. Fix that link first.", panel.name, row_index + 1, column + 1));
                        }
                        if seen.insert(id.clone()) {
                            pending.push_back(id.clone());
                        }
                    }
                }
            }
            panels.push(panel.clone());
        }
        Ok(Self { roots, panels })
    }

    pub(super) fn remap(
        mut self,
        new_id: impl Fn(usize, &CustomPanel) -> String,
    ) -> Result<Self, String> {
        let ids: HashMap<_, _> = self
            .panels
            .iter()
            .enumerate()
            .map(|(index, panel)| (panel.id.clone(), new_id(index, panel)))
            .collect();
        let rewrite = |id: &mut String| -> Result<(), String> {
            *id = ids.get(id).ok_or(INVALID)?.clone();
            Ok(())
        };
        for root in &mut self.roots {
            rewrite(root)?;
        }
        for panel in &mut self.panels {
            rewrite(&mut panel.id)?;
            panel.version = 1;
            for cell in panel.rows.iter_mut().flatten() {
                if let PanelAction::OpenCustomPanel { id } = &mut cell.action {
                    rewrite(id)?;
                }
            }
        }
        Ok(self)
    }

    pub fn encode(self) -> Result<Vec<u8>, String> {
        let bundle = self.remap(|index, _| format!("p{}", index + 1))?;
        let panels = bundle
            .panels
            .into_iter()
            .map(|panel| FilePanel {
                id: panel.id,
                name: panel.name,
                description: panel.description,
                rows: panel.rows,
            })
            .collect();
        serde_json::to_vec(&Document {
            format: FORMAT.into(),
            schema_version: VERSION,
            roots: bundle.roots,
            panels,
        })
        .map_err(|_| "Could not prepare the panel file.".into())
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let document: Document = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        if document.format != FORMAT
            || document.panels.len() > MAX_PANELS
            || document.roots.len() > MAX_PANELS
        {
            return Err(INVALID.into());
        }
        if document.schema_version != VERSION {
            return Err(
                "This panel file uses a different format version. Check for a Switchify PC update."
                    .into(),
            );
        }
        let panels: Vec<_> = document
            .panels
            .into_iter()
            .map(|panel| {
                CustomPanel {
                    id: panel.id,
                    version: 1,
                    name: panel.name,
                    description: panel.description,
                    rows: panel.rows,
                }
                .normalized()
            })
            .collect();
        custom_panels::validate_set(&panels)?;
        let bundle = Self::select(&panels, document.roots)
            .map_err(|_| "The file has missing or invalid panel links.")?;
        if bundle.panels.len() != panels.len() {
            return Err("The file includes panels outside the selected set.".into());
        }
        bundle.remap(|_, _| Uuid::new_v4().to_string())
    }
}
