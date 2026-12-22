use crate::{
    panel_cli::{fail, Failure},
    scan_executor::{PREDICTION_BACKSPACES, PREDICTION_TEXT},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, OnceLock,
    },
};
use switchify_panel_ipc::Code;
use tauri::Manager;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Limits {
    pub(crate) max_entries: usize,
    max_shortcut: usize,
    max_text: usize,
}

pub(crate) const LIMITS: Limits = Limits {
    max_entries: 256,
    max_shortcut: PREDICTION_BACKSPACES,
    max_text: PREDICTION_TEXT - 1,
};

#[derive(Serialize)]
pub(crate) struct EditorResult {
    pub(crate) entries: Vec<Entry>,
    pub(crate) limits: Limits,
}

pub(crate) const FILE: &str = "abbreviations.json";
const VERSION_FILE: &str = "abbreviations-version.json";
// An editor may outlive the loss of both the book and its counter.
const EDITOR_VERSION: &str = "editor-abbreviation-version.json";
const RESERVATIONS: [&str; 2] = [VERSION_FILE, EDITOR_VERSION];
static FOLDER: OnceLock<PathBuf> = OnceLock::new();
static REVISION: AtomicU64 = AtomicU64::new(1);
// An open editor can outlive every file in its settings folder. Keep the
// highest issued version under the edit lock for the life of this process.
static EDIT: Mutex<BTreeMap<PathBuf, u32>> = Mutex::new(BTreeMap::new());

pub(crate) fn install(app: &tauri::AppHandle) {
    if let Ok(folder) = app.path().app_config_dir() {
        let _ = FOLDER.set(folder);
    }
}

pub(crate) fn source() -> Option<(&'static Path, u64)> {
    Some((FOLDER.get()?.as_path(), REVISION.load(Ordering::Acquire)))
}

#[derive(Debug, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum Action {
    List,
    Get {
        shortcut: String,
    },
    Create {
        shortcut: String,
        text: String,
    },
    Update {
        shortcut: String,
        text: String,
        new_shortcut: Option<String>,
        if_version: u32,
    },
    Delete {
        shortcut: String,
        if_version: u32,
    },
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Entry {
    shortcut: String,
    text: String,
    version: u32,
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Book {
    /// A recreated book gets a new identity even if the counter was lost too.
    /// Deleting individual entries (including the last one) keeps the identity.
    #[serde(default)]
    generation: uuid::Uuid,
    version: u32,
    entries: BTreeMap<String, Entry>,
}

/// Only these pairs travel between computers. Editor versions stay local.
pub(crate) type Shortcuts = BTreeMap<String, String>;

pub(crate) fn validate(shortcuts: &Shortcuts) -> Result<(), String> {
    if shortcuts.len() > LIMITS.max_entries {
        let limit = LIMITS.max_entries;
        return Err(format!(
            "Your computers have more than {limit} abbreviations between them. Delete some, then sync again."
        ));
    }
    if shortcuts
        .iter()
        .any(|(shortcut, text)| !canonical(shortcut, text))
    {
        return Err("Invalid abbreviation in synced settings.".into());
    }
    Ok(())
}

fn canonical(shortcut: &str, text: &str) -> bool {
    valid(shortcut, text) && !shortcut.bytes().any(|c| c.is_ascii_uppercase())
}

fn valid(shortcut: &str, text: &str) -> bool {
    !shortcut.is_empty()
        && shortcut.len() <= LIMITS.max_shortcut
        && shortcut.bytes().all(|c| c.is_ascii_alphanumeric())
        && !text.trim().is_empty()
        && text.chars().count() <= LIMITS.max_text
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

fn unavailable() -> Failure {
    fail(
        Code::Failed,
        "Switchify PC could not read or save your abbreviations.",
    )
}

#[derive(Debug)]
pub(crate) enum ReadError {
    Unavailable,
    Damaged,
}

impl Book {
    fn new() -> Self {
        Self {
            generation: uuid::Uuid::new_v4(),
            ..Self::default()
        }
    }

    pub(crate) fn read(folder: &Path) -> Result<Self, ReadError> {
        Ok(Self::load(folder)?.unwrap_or_else(Self::new))
    }

    fn load(folder: &Path) -> Result<Option<Self>, ReadError> {
        let bytes = match std::fs::read(folder.join(FILE)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(ReadError::Unavailable),
        };
        let book: Self = serde_json::from_slice(&bytes).map_err(|_| ReadError::Damaged)?;
        if book.entries.len() > LIMITS.max_entries
            || book.entries.iter().any(|(key, e)| {
                key != &e.shortcut || !canonical(key, &e.text) || e.version > book.version
            })
        {
            return Err(ReadError::Damaged);
        }
        Ok(Some(book))
    }

    fn shortcuts(&self) -> Shortcuts {
        self.entries
            .iter()
            .map(|(key, entry)| (key.clone(), entry.text.clone()))
            .collect()
    }

    fn save(&self, folder: &Path, issued: &mut u32) -> Result<(), Failure> {
        // Reserve the version first. A failed book write can skip a version but never reuse it.
        for file in RESERVATIONS {
            crate::storage::write_json(folder, file, &self.version).map_err(|_| unavailable())?;
        }
        crate::storage::write_json(folder, FILE, self).map_err(|_| unavailable())?;
        *issued = self.version;
        REVISION.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub(crate) fn expansion(&self, prefix: &str) -> Option<&str> {
        self.entries
            .get(&prefix.to_ascii_lowercase())
            .map(|e| e.text.as_str())
    }
}

fn reserved_version(folder: &Path, file: &str) -> Result<u32, Failure> {
    match std::fs::read(folder.join(file)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_default()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        Err(_) => Err(unavailable()),
    }
}

// The book may be set aside after damage. Keep the highest issued version
// independently so a stale editor cannot change a newly recreated shortcut.
fn next_version(folder: &Path, current: u32) -> Result<u32, Failure> {
    let mut highest = current;
    for file in RESERVATIONS {
        highest = highest.max(reserved_version(folder, file)?);
    }
    highest.checked_add(1).ok_or_else(unavailable)
}

pub(crate) fn run(folder: &Path, action: Action) -> Result<Vec<Entry>, Failure> {
    let mut versions = EDIT.lock().map_err(|_| unavailable())?;
    let issued = versions.entry(folder.to_owned()).or_default();
    let mut book = match Book::read(folder) {
        Ok(book) => book,
        Err(ReadError::Unavailable) => return Err(unavailable()),
        Err(ReadError::Damaged) => {
            // Only the app can set a damaged copy aside. Never replace an earlier backup.
            let backup = folder.join(format!("{FILE}.{}.bad", uuid::Uuid::new_v4()));
            std::fs::rename(folder.join(FILE), backup).map_err(|_| unavailable())?;
            REVISION.fetch_add(1, Ordering::Release);
            return Err(fail(Code::Failed,"Switchify PC kept a backup of an unreadable abbreviations file. Reload the list to start again."));
        }
    };
    *issued = (*issued).max(book.version);
    // Older books only have the original counter. Reserve their versions
    // before returning them to an editor, even if it never writes a change.
    if matches!(action, Action::List | Action::Get { .. })
        && book.version > reserved_version(folder, EDITOR_VERSION)?
    {
        crate::storage::write_json(folder, EDITOR_VERSION, &book.version)
            .map_err(|_| unavailable())?;
    }
    let (shortcut, replacement, text, expected) = match action {
        Action::List => return Ok(book.entries.into_values().collect()),
        Action::Get { shortcut } => {
            return book
                .entries
                .remove(&shortcut.to_ascii_lowercase())
                .map(|e| vec![e])
                .ok_or_else(missing)
        }
        Action::Create { shortcut, text } => (shortcut, None, Some(text), None),
        Action::Update {
            shortcut,
            text,
            new_shortcut,
            if_version,
        } => (shortcut, new_shortcut, Some(text), Some(if_version)),
        Action::Delete {
            shortcut,
            if_version,
        } => (shortcut, None, None, Some(if_version)),
    };
    let shortcut = shortcut.to_ascii_lowercase();
    let current = book.entries.get(&shortcut).map(|e| e.version);
    if expected.is_some() && current.is_none() {
        return Err(missing());
    }
    if expected != current {
        return Err(fail(
            Code::Conflict,
            "That abbreviation already exists or has changed. Reload the list before editing.",
        ));
    }
    book.entries.remove(&shortcut);
    let shortcut = replacement
        .map(|key| key.to_ascii_lowercase())
        .unwrap_or(shortcut);
    if book.entries.contains_key(&shortcut) {
        return Err(fail(
            Code::Conflict,
            "Choose a shortcut that isn't already in the list.",
        ));
    }
    if book.entries.len() >= LIMITS.max_entries {
        return Err(fail(
            Code::Invalid,
            format!("You can save up to {} abbreviations.", LIMITS.max_entries),
        ));
    }
    book.version = next_version(folder, book.version.max(*issued))?;
    if let Some(text) = text {
        if !valid(&shortcut, &text) {
            let Limits {
                max_shortcut,
                max_text,
                ..
            } = LIMITS;
            return Err(fail(
                Code::Invalid,
                format!("Use 1 to {max_shortcut} letters (A-Z) or digits and a single line of up to {max_text} characters."),
            ));
        }
        book.entries.insert(
            shortcut.clone(),
            Entry {
                shortcut: shortcut.clone(),
                text,
                version: book.version,
            },
        );
    }
    book.save(folder, issued)?;
    Ok(book.entries.remove(&shortcut).into_iter().collect())
}

fn missing() -> Failure {
    fail(Code::NotFound, "No abbreviation has that shortcut.")
}

fn sync_folder() -> Result<&'static Path, String> {
    FOLDER
        .get()
        .map(PathBuf::as_path)
        .ok_or_else(|| unavailable().message)
}

pub(crate) fn snapshot() -> Result<(Shortcuts, uuid::Uuid), String> {
    snapshot_at(sync_folder()?)
}

pub(crate) fn snapshot_at(folder: &Path) -> Result<(Shortcuts, uuid::Uuid), String> {
    let _guard = EDIT.lock().map_err(|_| unavailable().message)?;
    let book = match Book::load(folder) {
        Ok(Some(book)) => book,
        Ok(None) => {
            // Persist the identity before the first sync so retries see the
            // same book. Leave the independent editor version counter alone.
            let book = Book::new();
            crate::storage::write_json(folder, FILE, &book).map_err(|_| unavailable().message)?;
            REVISION.fetch_add(1, Ordering::Release);
            book
        }
        Err(ReadError::Unavailable) => return Err(unavailable().message),
        Err(ReadError::Damaged) => {
            return Err(
                "Open Manage abbreviations to check your saved abbreviations before syncing."
                    .into(),
            )
        }
    };
    Ok((book.shortcuts(), book.generation))
}

pub(crate) fn replace(
    expected: &Shortcuts,
    incoming: Shortcuts,
    generation: uuid::Uuid,
) -> Result<(), String> {
    replace_at(sync_folder()?, expected, incoming, generation).map_err(|failure| failure.message)
}

fn replace_at(
    folder: &Path,
    expected: &Shortcuts,
    incoming: Shortcuts,
    generation: uuid::Uuid,
) -> Result<(), Failure> {
    validate(&incoming).map_err(|message| fail(Code::Invalid, message))?;
    let mut versions = EDIT.lock().map_err(|_| unavailable())?;
    let issued = versions.entry(folder.to_owned()).or_default();
    let mut book = Book::read(folder).map_err(|_| unavailable())?;
    if &book.shortcuts() != expected {
        return Err(fail(
            Code::Conflict,
            "Abbreviations changed on this computer. Sync again.",
        ));
    }
    if &incoming == expected {
        return Ok(());
    }
    book.version = next_version(folder, book.version.max(*issued))?;
    book.generation = generation;
    book.entries.retain(|key, _| incoming.contains_key(key));
    for (shortcut, text) in incoming {
        if book.expansion(&shortcut) != Some(text.as_str()) {
            book.entries.insert(
                shortcut.clone(),
                Entry {
                    shortcut,
                    text,
                    version: book.version,
                },
            );
        }
    }
    book.save(folder, issued)
}

pub(crate) fn execute(action: Action) -> Result<Vec<Entry>, Failure> {
    run(FOLDER.get().ok_or_else(unavailable)?, action)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn damaged_book_is_preserved_and_the_list_can_be_used_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        std::fs::write(path.join(FILE), b"broken").unwrap();
        assert!(run(path, Action::List).is_err());
        assert!(run(path, Action::List).unwrap().is_empty());
        let backup = std::fs::read_dir(path)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(std::fs::read(backup).unwrap(), b"broken");
    }

    fn create(path: &Path, shortcut: &str, text: &str) -> u32 {
        let saved = run(
            path,
            Action::Create {
                shortcut: shortcut.into(),
                text: text.into(),
            },
        )
        .unwrap();
        saved[0].version
    }

    #[test]
    fn sync_only_recommends_opening_the_editor_for_damaged_data() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(FILE);
        std::fs::create_dir(&file).unwrap();
        assert_eq!(
            snapshot_at(folder.path()).unwrap_err(),
            unavailable().message
        );
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, b"broken").unwrap();
        assert!(snapshot_at(folder.path())
            .unwrap_err()
            .contains("Manage abbreviations"));
    }

    #[test]
    fn books_saved_before_sync_keep_their_text_and_versions() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        let original = serde_json::json!({"version":4,"entries":{"ty":{"shortcut":"ty","text":"Thank you","version":3}}});
        crate::storage::write_json(path, FILE, &original).unwrap();
        let old = Book::read(path).unwrap();
        assert!(old.generation.is_nil());
        assert_eq!(
            old.shortcuts(),
            Shortcuts::from([("ty".into(), "Thank you".into())])
        );
        assert!(create(path, "brb", "Back soon") > 4);
        assert_eq!(Book::read(path).unwrap().entries["ty"].version, 3);
    }

    #[test]
    fn synced_changes_preserve_unchanged_versions_and_reject_stale_edits() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        let unchanged = create(path, "ty", "Thanks");
        let edited = create(path, "brb", "Be right back");
        create(path, "bye", "Bye");
        let original = Book::read(path).unwrap();
        let incoming = Shortcuts::from([
            ("ty".into(), "Thanks".into()),
            ("brb".into(), "Back soon".into()),
            ("gn".into(), "Good night".into()),
        ]);
        replace_at(
            path,
            &original.shortcuts(),
            incoming.clone(),
            original.generation,
        )
        .unwrap();
        let saved = Book::read(path).unwrap();
        assert_eq!(saved.shortcuts(), incoming);
        assert_eq!(saved.entries["ty"].version, unchanged);
        assert!(saved.entries["brb"].version > edited);
        assert_eq!(saved.generation, original.generation);
        assert!(replace_at(
            path,
            &original.shortcuts(),
            Shortcuts::new(),
            original.generation
        )
        .is_err());
        assert!(run(
            path,
            Action::Delete {
                shortcut: "brb".into(),
                if_version: edited
            }
        )
        .is_err());
        assert_eq!(Book::read(path).unwrap().shortcuts(), incoming);
    }
    #[test]
    fn malformed_counter_is_rebuilt_from_the_saved_book() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        let old = create(path, "brb", "Be right back");
        let counter = path.join(VERSION_FILE);
        std::fs::write(&counter, b"broken").unwrap();
        let new = create(path, "ty", "Thank you");
        assert!(new > old);
        assert_eq!(
            serde_json::from_slice::<u32>(&std::fs::read(counter).unwrap()).unwrap(),
            new
        );
        assert_eq!(
            Book::read(path).unwrap().expansion("brb"),
            Some("Be right back")
        );
    }

    #[test]
    fn recovery_never_reuses_a_stale_editors_version() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        let old = create(path, "brb", "Be right back");
        std::fs::write(path.join(FILE), b"broken").unwrap();
        assert!(run(path, Action::List).is_err());
        let (_, recovered) = snapshot_at(path).unwrap();
        let new = create(path, "brb", "Back soon");
        assert_eq!(Book::read(path).unwrap().generation, recovered);
        assert!(new > old);
        assert_stale(path, old);
    }

    #[test]
    fn restoring_after_both_files_disappear_rejects_stale_editors() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        let legacy = serde_json::json!({"version":1,"entries":{"brb":{"shortcut":"brb","text":"Be right back","version":1}}});
        crate::storage::write_json(path, FILE, &legacy).unwrap();
        crate::storage::write_json(path, VERSION_FILE, &1).unwrap();
        let old = run(path, Action::List).unwrap()[0].version;
        for file in [FILE, VERSION_FILE] {
            std::fs::remove_file(path.join(file)).unwrap();
        }
        // Simulate a restart so this case relies on the persisted reservation.
        EDIT.lock().unwrap().remove(path);
        restore_and_check_stale(path, old);
    }

    #[test]
    fn open_editor_survives_loss_of_all_version_files() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        let old = create(path, "brb", "Be right back");
        for file in [FILE, VERSION_FILE, EDITOR_VERSION] {
            std::fs::remove_file(path.join(file)).unwrap();
        }
        restore_and_check_stale(path, old);
    }

    fn restore_and_check_stale(path: &Path, old: u32) {
        let (empty, _) = snapshot_at(path).unwrap();
        let generation = uuid::Uuid::new_v4();
        replace_at(
            path,
            &empty,
            Shortcuts::from([("brb".into(), "Back soon".into())]),
            generation,
        )
        .unwrap();
        assert_eq!(snapshot_at(path).unwrap().1, generation);
        assert_stale(path, old);
    }

    fn assert_stale(path: &Path, old: u32) {
        for stale in [
            Action::Update {
                shortcut: "brb".into(),
                new_shortcut: None,
                text: "Stale edit".into(),
                if_version: old,
            },
            Action::Delete {
                shortcut: "brb".into(),
                if_version: old,
            },
        ] {
            assert!(matches!(
                run(path, stale),
                Err(Failure {
                    code: Code::Conflict,
                    ..
                })
            ));
        }
        assert_eq!(
            Book::read(path).unwrap().expansion("brb"),
            Some("Back soon")
        );
    }

    #[test]
    fn full_book_still_allows_updates() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        let entries = (0..LIMITS.max_entries)
            .map(|id| {
                let shortcut = id.to_string();
                (
                    shortcut.clone(),
                    Entry {
                        shortcut,
                        text: "Hello".into(),
                        version: 1,
                    },
                )
            })
            .collect();
        crate::storage::write_json(
            path,
            FILE,
            &Book {
                generation: uuid::Uuid::nil(),
                version: 1,
                entries,
            },
        )
        .unwrap();
        assert!(run(
            path,
            Action::Create {
                shortcut: "another".into(),
                text: "Hello".into()
            }
        )
        .is_err());
        run(
            path,
            Action::Update {
                shortcut: "0".into(),
                text: "Hi".into(),
                if_version: 1,
                new_shortcut: None,
            },
        )
        .unwrap();
    }
    #[test]
    fn rename_validates_before_replacing_the_original() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        for shortcut in ["brb", "ty"] {
            create(path, shortcut, "Thank you");
        }
        let rename = |new: &str, if_version| {
            run(
                path,
                Action::Update {
                    shortcut: "brb".into(),
                    new_shortcut: Some(new.into()),
                    text: "Be right back".into(),
                    if_version,
                },
            )
        };
        assert!(rename("TY", 1).is_err());
        assert!(rename("two words", 1).is_err());
        let same = rename("BRB", 1).unwrap();
        let changed = rename("back", same[0].version).unwrap();
        assert_eq!(changed[0].shortcut, "back");
        let book = Book::read(path).unwrap();
        assert_eq!(book.expansion("brb"), None);
        assert_eq!(book.expansion("back"), Some("Be right back"));
        assert_eq!(book.expansion("ty"), Some("Thank you"));
    }
}
