//! Which panels and menus another app changed last, so the Panels page can
//! say so. A mark names the version the other app saved; once anything saves
//! a newer version (the user, or sync from another computer) the mark no
//! longer matches and the page stops showing it. Kept on this computer only.
use crate::custom_panels::CustomPanel;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Mutex};
use tauri::{AppHandle, Emitter, Manager};

/// Sent once a mark is recorded, after the change it describes, so the
/// Panels page shows it even if it reloaded before the mark existed.
pub(crate) const EVENT: &str = "outside-changes-changed";

/// The panel or menu another app changed, and the version it left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Mark {
    /// The version the other app saved; 0 for a menu it put back as shipped.
    pub(crate) version: u32,
    /// When, in milliseconds since 1970.
    pub(crate) at_ms: i64,
}

/// Content revision of extra tiles another app saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ExtrasMark {
    revision: String,
    at_ms: i64,
}

/// Every mark, by panel id and by menu key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Marks {
    #[serde(default)]
    pub(crate) panels: BTreeMap<String, Mark>,
    #[serde(default)]
    pub(crate) menus: BTreeMap<String, Mark>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) extras: BTreeMap<String, ExtrasMark>,
}

/// What the Panels page shows: when another app last changed each panel or
/// menu that still stands as it left it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    pub(crate) panels: BTreeMap<String, i64>,
    pub(crate) menus: BTreeMap<String, i64>,
    pub(crate) extras: BTreeMap<String, i64>,
}

/// A change another app made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Change {
    Extras {
        key: String,
        revision: String,
    },
    ExtrasForgotten {
        key: String,
    },
    Panel {
        id: String,
        version: u32,
    },
    /// The panel was deleted, or the user changed it themselves.
    PanelForgotten {
        id: String,
    },
    /// The user changed the menu themselves.
    MenuForgotten {
        key: String,
    },
    Menu {
        key: String,
        version: u32,
    },
}

/// Most marks kept of each kind; far above the panel limit, so only a
/// damaged or hostile file reaches it.
const MAX_MARKS: usize = 256;

impl Marks {
    pub(crate) fn record(&mut self, change: Change, at_ms: i64) {
        match change {
            Change::Extras { key, revision } => {
                self.extras.insert(key, ExtrasMark { revision, at_ms });
            }
            Change::ExtrasForgotten { key } => {
                self.extras.remove(&key);
            }
            Change::Panel { id, version } => {
                self.panels.insert(id, Mark { version, at_ms });
            }
            Change::PanelForgotten { id } => {
                self.panels.remove(&id);
            }
            Change::MenuForgotten { key } => {
                self.menus.remove(&key);
            }
            Change::Menu { key, version } => {
                self.menus.insert(key, Mark { version, at_ms });
            }
        }
    }

    /// The marks that still match what is saved. A menu that is not
    /// rearranged is at version 0.
    pub(crate) fn view(
        &self,
        panels: &[CustomPanel],
        overrides: &BTreeMap<String, CustomPanel>,
        extras: &crate::panel_extras::Extras,
    ) -> View {
        let panels = self
            .panels
            .iter()
            .filter(|(id, mark)| {
                panels
                    .iter()
                    .any(|panel| &panel.id == *id && panel.version == mark.version)
            })
            .map(|(id, mark)| (id.clone(), mark.at_ms))
            .collect();
        let menus = self
            .menus
            .iter()
            .filter(|(key, mark)| {
                overrides.get(*key).map_or(0, |panel| panel.version) == mark.version
            })
            .map(|(key, mark)| (key.clone(), mark.at_ms))
            .collect();
        let extras = self
            .extras
            .iter()
            .filter(|(key, mark)| {
                extras.get(*key).cloned().unwrap_or_default().revision() == mark.revision
            })
            .map(|(key, mark)| (key.clone(), mark.at_ms))
            .collect();
        View {
            panels,
            menus,
            extras,
        }
    }

    /// Drops marks that no longer match, so the file stays small.
    pub(crate) fn pruned(
        mut self,
        panels: &[CustomPanel],
        overrides: &BTreeMap<String, CustomPanel>,
        extras: &crate::panel_extras::Extras,
    ) -> Self {
        let view = self.view(panels, overrides, extras);
        self.extras.retain(|key, _| view.extras.contains_key(key));
        self.panels.retain(|id, _| view.panels.contains_key(id));
        self.menus.retain(|key, _| view.menus.contains_key(key));
        self
    }

    fn load(bytes: &[u8]) -> Option<Self> {
        let marks: Self = serde_json::from_slice(bytes).ok()?;
        (marks.panels.len() <= MAX_MARKS
            && marks.menus.len() <= MAX_MARKS
            && marks.extras.len() <= MAX_MARKS)
            .then_some(marks)
    }
}

pub(crate) struct Controller {
    marks: Mutex<Marks>,
}

fn path(app: &AppHandle) -> Option<std::path::PathBuf> {
    Some(
        app.path()
            .app_config_dir()
            .ok()?
            .join("outside-changes.json"),
    )
}

/// Loads the marks. A damaged file is ignored; it only ever held notes.
pub(crate) fn install(app: &AppHandle) {
    let marks = path(app)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| Marks::load(&bytes))
        .unwrap_or_default();
    app.manage(Controller {
        marks: Mutex::new(marks),
    });
}

/// Records a change another app made, and saves the marks. Failing to save
/// a mark never undoes the change it describes.
pub(crate) fn record(app: &AppHandle, change: Change) {
    let Some(controller) = app.try_state::<Controller>() else {
        return;
    };
    let mut marks = controller.marks.lock().unwrap_or_else(|p| p.into_inner());
    let mut next = marks.clone();
    next.record(change, crate::state::now_ms());
    let next = next.pruned(
        &crate::custom_panels::list(app),
        &crate::custom_panels::overrides(app),
        &crate::custom_panels::extras(app),
    );
    // Written while the lock is held, so two changes at once never leave the
    // older set on disk or share the temporary file.
    if let Some(p) = path(app) {
        let temp = p.with_extension("json.tmp");
        let written = serde_json::to_vec_pretty(&next)
            .map_err(|e| e.to_string())
            .and_then(|bytes| std::fs::write(&temp, bytes).map_err(|e| e.to_string()))
            .and_then(|()| crate::storage::replace_file(&temp, &p));
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
    }
    *marks = next;
    drop(marks);
    // A window that misses this only shows the mark at its next reload.
    let _ = app.emit(EVENT, ());
}

/// Drops the mark on a panel the user changed or deleted themselves, if it
/// has one.
pub(crate) fn forget_panel(app: &AppHandle, id: &str) {
    if has_mark(app, |marks| marks.panels.contains_key(id)) {
        record(app, Change::PanelForgotten { id: id.into() });
    }
}

/// Drops the mark on a menu the user changed themselves, if it has one.
pub(crate) fn forget_menu(app: &AppHandle, key: &str) {
    if has_mark(app, |marks| marks.menus.contains_key(key)) {
        record(app, Change::MenuForgotten { key: key.into() });
    }
}

pub(crate) fn forget_extras(app: &AppHandle, key: &str) {
    if has_mark(app, |marks| marks.extras.contains_key(key)) {
        record(app, Change::ExtrasForgotten { key: key.into() });
    }
}

fn has_mark(app: &AppHandle, marked: impl FnOnce(&Marks) -> bool) -> bool {
    app.try_state::<Controller>().is_some_and(|controller| {
        marked(&controller.marks.lock().unwrap_or_else(|p| p.into_inner()))
    })
}

pub(crate) fn view(app: &AppHandle) -> View {
    let Some(controller) = app.try_state::<Controller>() else {
        return View::default();
    };
    let marks = controller
        .marks
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    marks.view(
        &crate::custom_panels::list(app),
        &crate::custom_panels::overrides(app),
        &crate::custom_panels::extras(app),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom_panels::sample;

    fn at(version: u32, panel: &str) -> CustomPanel {
        CustomPanel {
            version,
            ..sample(panel, panel)
        }
    }

    #[test]
    fn a_mark_shows_until_anything_saves_a_newer_version() {
        let mut marks = Marks::default();
        marks.record(
            Change::Panel {
                id: "a".into(),
                version: 2,
            },
            1_000,
        );
        let none = BTreeMap::new();
        assert_eq!(
            marks.view(&[at(2, "a")], &none, &BTreeMap::new()).panels,
            BTreeMap::from([("a".to_string(), 1_000)])
        );
        // The user saved it again, or sync brought a newer copy.
        assert!(marks
            .view(&[at(3, "a")], &none, &BTreeMap::new())
            .panels
            .is_empty());
        // Gone altogether.
        assert!(marks.view(&[], &none, &BTreeMap::new()).panels.is_empty());
    }

    #[test]
    fn menus_put_back_as_shipped_are_marked_at_version_zero() {
        let mut marks = Marks::default();
        marks.record(
            Change::Menu {
                key: "editing".into(),
                version: 0,
            },
            5,
        );
        assert_eq!(
            marks.view(&[], &BTreeMap::new(), &BTreeMap::new()).menus,
            BTreeMap::from([("editing".to_string(), 5)])
        );
        let rearranged = BTreeMap::from([("editing".to_string(), at(1, "editing"))]);
        assert!(marks
            .view(&[], &rearranged, &BTreeMap::new())
            .menus
            .is_empty());
    }

    #[test]
    fn deleting_forgets_and_pruning_drops_stale_marks() {
        let mut marks = Marks::default();
        for (id, version) in [("a", 1), ("b", 1)] {
            marks.record(
                Change::Panel {
                    id: id.into(),
                    version,
                },
                1,
            );
        }
        marks.record(Change::PanelForgotten { id: "a".into() }, 2);
        marks.record(
            Change::Menu {
                key: "editing".into(),
                version: 0,
            },
            3,
        );
        marks.record(
            Change::MenuForgotten {
                key: "editing".into(),
            },
            4,
        );
        assert!(marks.menus.is_empty());
        assert!(!marks.panels.contains_key("a"));
        let pruned = marks.pruned(&[at(2, "b")], &BTreeMap::new(), &BTreeMap::new());
        assert!(pruned.panels.is_empty());
    }

    #[test]
    fn extra_tile_marks_follow_saved_content_and_old_marks_still_load() {
        let mut marks = Marks::load(br#"{"panels":{},"menus":{}}"#).unwrap();
        let tiles = crate::panel_extras::PanelExtras::rows(sample("a", "A").rows);
        marks.record(
            Change::Extras {
                key: "keyboard".into(),
                revision: tiles.revision(),
            },
            42,
        );
        let extras = BTreeMap::from([("keyboard".into(), tiles)]);
        assert_eq!(
            marks.view(&[], &BTreeMap::new(), &extras).extras["keyboard"],
            42
        );
        assert!(marks
            .view(&[], &BTreeMap::new(), &BTreeMap::new())
            .extras
            .is_empty());
        let round_trip = Marks::load(&serde_json::to_vec(&marks).unwrap()).unwrap();
        assert_eq!(round_trip, marks);
        marks.record(
            Change::ExtrasForgotten {
                key: "keyboard".into(),
            },
            43,
        );
        assert!(marks.extras.is_empty());
    }

    #[test]
    fn a_damaged_or_oversized_file_is_ignored() {
        assert!(Marks::load(b"not json").is_none());
        assert!(Marks::load(br#"{"panels":{"a":{"version":1,"atMs":1,"x":1}}}"#).is_none());
        let many: BTreeMap<String, Mark> = (0..=MAX_MARKS)
            .map(|n| {
                (
                    n.to_string(),
                    Mark {
                        version: 1,
                        at_ms: 1,
                    },
                )
            })
            .collect();
        let bytes = serde_json::to_vec(&Marks {
            panels: many,
            menus: BTreeMap::new(),
            extras: BTreeMap::new(),
        })
        .unwrap();
        assert!(Marks::load(&bytes).is_none());
        let good = br#"{"panels":{"a":{"version":1,"atMs":1}}}"#;
        assert_eq!(Marks::load(good).unwrap().panels["a"].version, 1);
    }
}
