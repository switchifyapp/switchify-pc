mod format;
#[cfg(test)]
mod tests;

use self::format::Bundle;
use crate::custom_panels::{self, CustomPanel, MAX_PANELS};
use crate::{panel_files, require_main};
use serde::Serialize;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, WebviewWindow};
use uuid::Uuid;

pub(crate) const EXTENSION: &str = "switchifypanel";
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const EXPIRED: &str = "This review is no longer available. Open it again.";
const TOO_LARGE: &str = "Choose a panel file no larger than 8 MB.";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Review {
    token: String,
    panels: Vec<CustomPanel>,
    roots: Vec<String>,
    original_names: Vec<String>,
}

enum Direction {
    Import { existing: Vec<CustomPanel> },
    Export,
}

#[derive(Default)]
pub(crate) struct Transfers(Mutex<Option<(Review, Direction)>>);

impl Transfers {
    fn stage(&self, mut bundle: Bundle, direction: Direction) -> Result<Review, String> {
        let original_names = bundle
            .panels
            .iter()
            .map(|panel| panel.name.clone())
            .collect();
        if let Direction::Import { existing } = &direction {
            let available = MAX_PANELS.saturating_sub(existing.len());
            if bundle.panels.len() > available {
                return Err(format!("This file needs {} panel spaces. You have {available} left out of {MAX_PANELS}.", bundle.panels.len()));
            }
            custom_panels::resolve_names(existing, &mut bundle.panels);
        }
        let review = Review {
            token: Uuid::new_v4().to_string(),
            panels: bundle.panels,
            roots: bundle.roots,
            original_names,
        };
        *self.0.lock().unwrap_or_else(|error| error.into_inner()) =
            Some((review.clone(), direction));
        Ok(review)
    }

    fn take(&self, token: &str) -> Result<(Review, Direction), String> {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take_if(|(review, _)| review.token == token)
            .ok_or_else(|| EXPIRED.into())
    }
}

fn dialog(window: &WebviewWindow) -> rfd::AsyncFileDialog {
    rfd::AsyncFileDialog::new()
        .set_parent(window)
        .add_filter("Switchify Panel", &[EXTENSION])
}

fn load(path: &Path) -> Result<Bundle, String> {
    const FAILED: &str = "Could not read the panel file. Check that you can open it.";
    let metadata = path.metadata().map_err(|_| FAILED)?;
    if !metadata.is_file() {
        return Err(FAILED.into());
    }
    if metadata.len() > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| FAILED)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| FAILED)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    Bundle::decode(&bytes)
}

fn save(path: &Path, bytes: &[u8]) -> Result<(), String> {
    const FAILED: &str = "Could not save the panel file. Check the folder and available space.";
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case(EXTENSION))
    {
        return Err(format!("Save the file with the .{EXTENSION} extension."));
    }
    if bytes.len() as u64 > MAX_BYTES {
        return Err(TOO_LARGE.into());
    }
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(FAILED)?).map_err(|_| FAILED)?;
    file.write_all(bytes)
        .and_then(|()| file.as_file().sync_all())
        .map_err(|_| FAILED)?;
    file.persist(path).map_err(|_| FAILED)?;
    Ok(())
}

async fn blocking<Output: Send + 'static>(
    operation: impl FnOnce() -> Result<Output, String> + Send + 'static,
) -> Result<Output, String> {
    tauri::async_runtime::spawn_blocking(operation)
        .await
        .map_err(|_| "Could not finish the panel transfer.")?
}

#[tauri::command]
pub(crate) fn panel_file_pending(window: WebviewWindow, app: AppHandle) -> Result<bool, String> {
    require_main(&window)?;
    Ok(panel_files::pending(&app))
}

#[tauri::command]
pub(crate) fn cancel_panel_transfer(
    window: WebviewWindow,
    app: AppHandle,
    token: String,
) -> Result<(), String> {
    require_main(&window)?;
    app.state::<Transfers>().take(&token).map(|_| ())
}

#[tauri::command]
pub(crate) fn review_panel_export(
    window: WebviewWindow,
    app: AppHandle,
    ids: Vec<String>,
) -> Result<Review, String> {
    require_main(&window)?;
    let bundle = Bundle::select(&custom_panels::list(&app), ids)?;
    app.state::<Transfers>().stage(bundle, Direction::Export)
}

#[tauri::command]
pub(crate) async fn save_panel_export(
    window: WebviewWindow,
    app: AppHandle,
    token: String,
) -> Result<bool, String> {
    require_main(&window)?;
    let Some(file) = dialog(&window)
        .set_file_name(format!("Panels.{EXTENSION}"))
        .save_file()
        .await
    else {
        return Ok(false);
    };
    blocking(move || {
        let (review, Direction::Export) = app.state::<Transfers>().take(&token)? else {
            return Err(EXPIRED.into());
        };
        let bundle = Bundle {
            panels: review.panels,
            roots: review.roots,
        };
        save(file.path(), &bundle.encode()?)?;
        Ok(true)
    })
    .await
}

#[tauri::command]
pub(crate) async fn review_panel_import(
    window: WebviewWindow,
    app: AppHandle,
    queued: bool,
) -> Result<Option<Review>, String> {
    require_main(&window)?;
    let path = if queued {
        panel_files::take(&app)
    } else {
        dialog(&window)
            .pick_file()
            .await
            .map(|file| file.path().to_owned())
    };
    let Some(path) = path else {
        return Ok(None);
    };
    blocking(move || {
        let bundle = load(&path)?;
        app.state::<Transfers>()
            .stage(
                bundle,
                Direction::Import {
                    existing: custom_panels::list(&app),
                },
            )
            .map(Some)
    })
    .await
}

#[tauri::command]
pub(crate) async fn confirm_panel_import(
    window: WebviewWindow,
    app: AppHandle,
    token: String,
) -> Result<Option<Review>, String> {
    require_main(&window)?;
    blocking(move || {
        let transfers = app.state::<Transfers>();
        let (mut review, Direction::Import { existing }) = transfers.take(&token)? else {
            return Err(EXPIRED.into());
        };
        if custom_panels::append_import(&app, &existing, &review.panels)? {
            return Ok(None);
        }
        for (panel, name) in review.panels.iter_mut().zip(review.original_names) {
            panel.name = name;
        }
        let bundle = Bundle {
            panels: review.panels,
            roots: review.roots,
        };
        transfers
            .stage(
                bundle,
                Direction::Import {
                    existing: custom_panels::list(&app),
                },
            )
            .map(Some)
    })
    .await
}
