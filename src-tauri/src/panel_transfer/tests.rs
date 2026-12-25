use super::*;
use crate::custom_panels::{sample, MAX_CELLS_PER_ROW, MAX_LABEL_CHARS, MAX_ROWS};
use crate::panel_actions::{PanelAction, MAX_STEPS, MAX_TEXT_CHARS};
use serde_json::{json, Value};

const EXAMPLE: &[u8] = include_bytes!("../../../docs/Greetings.switchifypanel");

fn linked(id: &str, target: &str) -> CustomPanel {
    let mut panel = sample(id, id);
    panel.version = 32;
    panel.rows[0][0].action = PanelAction::OpenCustomPanel { id: target.into() };
    panel
}

#[test]
fn cycles_and_shared_links_travel_once_without_local_identity() {
    let mut source = [
        linked("first", "shared"),
        linked("second", "shared"),
        linked("shared", "first"),
        sample("private", "Private"),
    ];
    source[0].rows[0][0].show_icon = true;
    source[0].rows[0][1].action = PanelAction::Prediction;
    let bytes = Bundle::select(&source, vec!["first".into(), "second".into()])
        .unwrap()
        .encode()
        .unwrap();
    let file: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(file["roots"], json!(["p1", "p2"]));
    assert!(file["panels"][0].get("version").is_none());
    let bundle = Bundle::decode(&bytes).unwrap();
    assert_eq!(bundle.panels.len(), 3);
    assert_eq!(bundle.panels[0].rows[0][1].action, PanelAction::Prediction);
    for (index, target) in [2, 2, 0].into_iter().enumerate() {
        let panel = &bundle.panels[index];
        assert_eq!(panel.version, 1);
        assert_eq!(panel.rows[0][0].show_icon, index == 0);
        assert_eq!(
            panel.rows[0][0].action,
            PanelAction::OpenCustomPanel {
                id: bundle.panels[target].id.clone()
            }
        );
    }
    assert_eq!(bundle.encode().unwrap(), bytes);
}

#[test]
fn example_round_trips_and_repeated_imports_are_independent() {
    let first = Bundle::decode(EXAMPLE).unwrap();
    let second = Bundle::decode(EXAMPLE).unwrap();
    assert_ne!(first.roots, second.roots);
    assert_eq!(
        serde_json::from_slice::<Value>(&first.encode().unwrap()).unwrap(),
        serde_json::from_slice::<Value>(EXAMPLE).unwrap()
    );
    let transfers = Transfers::default();
    let review = transfers
        .stage(
            second,
            Direction::Import {
                existing: vec![sample("old", "greetings")],
            },
        )
        .unwrap();
    assert_eq!(review.panels[0].name, "Greetings (2)");
    assert_eq!(review.original_names[0], "Greetings");
    assert!(transfers.take("expired").is_err());
    assert!(transfers.take(&review.token).is_ok());
    assert!(transfers.take(&review.token).is_err());
}

#[test]
fn invalid_files_and_missing_links_are_rejected_without_echoing_text() {
    let mut file: Value = serde_json::from_slice(EXAMPLE).unwrap();
    for (pointer, value) in [
        ("/format", json!("settings")),
        ("/schemaVersion", json!(2)),
        ("/roots", json!([])),
        ("/roots", json!(["p1", "p1"])),
        ("/roots", json!(["p2"])),
        ("/panels/1/id", json!("p1")),
        (
            "/panels/0/rows/0/0/action",
            json!({"type":"unknown", "text":"secret"}),
        ),
        (
            "/panels/0/rows/0/0/action",
            json!({"type":"key", "keys":["secret"]}),
        ),
    ] {
        let field = file.pointer_mut(pointer).unwrap();
        let original = std::mem::replace(field, value);
        let error = Bundle::decode(&serde_json::to_vec(&file).unwrap())
            .err()
            .expect("invalid document");
        assert!(!error.contains("secret"));
        *file.pointer_mut(pointer).unwrap() = original;
    }
    let broken = linked("hello", "missing");
    assert!(Bundle::select(&[broken], vec!["hello".into()])
        .err()
        .unwrap()
        .contains("row 1, tile 1"));
}

#[test]
fn largest_grid_fits_and_capacity_is_checked_before_import() {
    let mut cell = sample("a", "A").rows[0][0].clone();
    cell.label = "🌻".repeat(MAX_LABEL_CHARS);
    let text = PanelAction::Text {
        text: char::MAX.to_string().repeat(MAX_TEXT_CHARS),
    };
    cell.action = PanelAction::Sequence {
        steps: vec![text; MAX_STEPS],
    };
    let panels: Vec<_> = (0..MAX_PANELS)
        .map(|index| {
            let mut panel = sample(&format!("id-{index}"), &format!("Panel {index}"));
            panel.rows = vec![vec![cell.clone(); MAX_CELLS_PER_ROW]; MAX_ROWS];
            panel
        })
        .collect();
    let roots = panels.iter().map(|panel| panel.id.clone()).collect();
    let bytes = Bundle { panels, roots }.encode().unwrap();
    assert!(bytes.len() as u64 <= MAX_BYTES, "{} bytes", bytes.len());
    let bundle = Bundle::decode(&bytes).unwrap();
    assert!(Transfers::default()
        .stage(
            bundle,
            Direction::Import {
                existing: vec![sample("a", "A")]
            }
        )
        .is_err());
}

#[test]
fn size_and_write_failures_leave_destination_intact() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(format!("My panels 你好.{EXTENSION}"));
    save(&path, EXAMPLE).unwrap();
    assert!(save(&path, &vec![0; MAX_BYTES as usize + 1]).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), EXAMPLE);
    assert!(load(&path).is_ok());
    let blocked = folder.path().join(format!("blocked.{EXTENSION}"));
    std::fs::create_dir(&blocked).unwrap();
    assert!(save(&blocked, EXAMPLE).is_err());
    assert!(blocked.is_dir());
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 2);
    std::fs::File::create(&path)
        .unwrap()
        .set_len(MAX_BYTES + 1)
        .unwrap();
    assert!(matches!(load(&path), Err(message) if message == too_large()));
}

#[test]
fn updating_by_name_preserves_local_identity_and_remaps_new_and_existing_links() {
    let source = [linked("start", "end"), linked("end", "start")];
    let bundle = Bundle::select(&source, vec!["start".into()]).unwrap();
    let review = Transfers::default()
        .stage(
            bundle,
            Direction::Import {
                existing: vec![sample("saved", "END")],
            },
        )
        .unwrap();
    let copies = review.import_panels(ImportMode::Copies).unwrap();
    assert_eq!(copies[1].name, "end (2)");
    assert_eq!(copies[0].rows, source[0].rows);
    let updated = review.import_panels(ImportMode::Update).unwrap();
    assert_eq!(updated[1].id, "saved");
    assert_eq!(updated[1].name, "END");
    assert_eq!(updated[0].rows, linked("start", "saved").rows);
    assert_eq!(updated[1].rows, source[1].rows);
}

#[test]
fn a_full_store_allows_only_explicit_updates_and_rejects_unmatched_files() {
    let mut existing: Vec<_> = (0..MAX_PANELS)
        .map(|i| sample(&format!("id{i}"), &format!("Panel {i}")))
        .collect();
    existing[0].name = "Greetings".into();
    let stage = |existing| {
        Transfers::default().stage(
            Bundle::decode(EXAMPLE).unwrap(),
            Direction::Import { existing },
        )
    };
    assert!(stage(existing.clone()).is_err());
    existing[1].name = "Names".into();
    let review = stage(existing).unwrap();
    assert!(review.import_panels(ImportMode::Copies).is_err());
    let updated = review.import_panels(ImportMode::Update).unwrap();
    assert_eq!(updated[0].id, "id0");
    assert_eq!(
        updated[0].rows[0][0].action,
        PanelAction::OpenCustomPanel { id: "id1".into() }
    );
    assert!(stage(vec![])
        .unwrap()
        .import_panels(ImportMode::Update)
        .is_err());
}
