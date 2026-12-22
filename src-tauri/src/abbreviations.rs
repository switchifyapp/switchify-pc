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

const FILE: &str = "abbreviations.json";
static FOLDER: OnceLock<PathBuf> = OnceLock::new();
static REVISION: AtomicU64 = AtomicU64::new(1);
static EDIT: Mutex<()> = Mutex::new(());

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
    version: u32,
    entries: BTreeMap<String, Entry>,
}

fn valid(shortcut: &str, text: &str) -> bool {
    !shortcut.is_empty()
        && shortcut.len() <= PREDICTION_BACKSPACES
        && shortcut.bytes().all(|c| c.is_ascii_alphanumeric())
        && !text.trim().is_empty()
        && text.chars().count() < PREDICTION_TEXT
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

impl Book {
    pub(crate) fn read(folder: &Path) -> Result<Self, Failure> {
        let bytes = match std::fs::read(folder.join(FILE)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(unavailable()),
        };
        let book: Self = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        if book.entries.iter().any(|(key, e)| {
            key != &e.shortcut
                || key != &key.to_ascii_lowercase()
                || !valid(key, &e.text)
                || e.version > book.version
        }) {
            return Err(unavailable());
        }
        Ok(book)
    }

    pub(crate) fn expansion(&self, prefix: &str) -> Option<&str> {
        self.entries
            .get(&prefix.to_ascii_lowercase())
            .map(|e| e.text.as_str())
    }
}

pub(crate) fn run(folder: &Path, action: Action) -> Result<Vec<Entry>, Failure> {
    let _guard = EDIT.lock().map_err(|_| unavailable())?;
    let mut book = Book::read(folder)?;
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
    book.version = book.version.checked_add(1).ok_or_else(unavailable)?;
    if let Some(text) = text {
        if !valid(&shortcut, &text) {
            let max_text = PREDICTION_TEXT - 1;
            return Err(fail(
                Code::Invalid,
                format!("Use 1 to {PREDICTION_BACKSPACES} letters (A-Z) or digits and a single line of up to {max_text} characters."),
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
    crate::storage::write_json(folder, FILE, &book).map_err(|_| unavailable())?;
    REVISION.fetch_add(1, Ordering::Release);
    Ok(book.entries.remove(&shortcut).into_iter().collect())
}

fn missing() -> Failure {
    fail(Code::NotFound, "No abbreviation has that shortcut.")
}

pub(crate) fn execute(action: Action) -> Result<Vec<Entry>, Failure> {
    run(FOLDER.get().ok_or_else(unavailable)?, action)
}
