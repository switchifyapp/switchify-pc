//! Puts the `switchify` command-line tool, which ships beside the app, where
//! a terminal finds it: the user's PATH on Windows, and a link in
//! `~/.local/bin` on macOS, so neither needs an administrator.
use serde::Serialize;
use std::path::{Path, PathBuf};

/// What Settings shows about the tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    /// Whether this build has the tool beside it. Development builds do not.
    pub(crate) included: bool,
    /// Whether a terminal opened from now on finds it.
    pub(crate) installed: bool,
    /// Where it is put: the folder added to PATH, or the folder holding the link.
    pub(crate) folder: Option<String>,
    /// Whether the app is answering the tool. False when another program
    /// holds its pipe or socket, until the app is restarted.
    pub(crate) reachable: bool,
}

#[cfg(windows)]
const TOOL: &str = "switchify.exe";
#[cfg(not(windows))]
const TOOL: &str = "switchify";

/// The tool beside the running app, if it is there.
fn bundled_tool() -> Option<PathBuf> {
    let tool = std::env::current_exe().ok()?.parent()?.join(TOOL);
    tool.is_file().then_some(tool)
}

pub(crate) fn view() -> View {
    View {
        reachable: crate::panel_cli::listening(),
        ..platform::view(bundled_tool())
    }
}

/// What to do with the tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Change {
    /// Put it where a terminal finds it.
    Add,
    /// Take it away again.
    Remove,
}

pub(crate) fn set(change: Change) -> Result<View, String> {
    platform::set(bundled_tool(), change)?;
    Ok(view())
}

/// Folders in a PATH value, compared the way Windows compares them: case
/// aside, and with or without a trailing separator.
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "only Windows edits PATH; the tests run everywhere"
    )
)]
fn same_folder(a: &str, b: &str) -> bool {
    let trim = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_lowercase();
    !a.trim().is_empty() && trim(a) == trim(b)
}

#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "only Windows edits PATH; the tests run everywhere"
    )
)]
fn path_has(value: &str, folder: &str) -> bool {
    value.split(';').any(|entry| same_folder(entry, folder))
}

/// `value` with `folder` at the end, unless it is there already.
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "only Windows edits PATH; the tests run everywhere"
    )
)]
fn path_with(value: &str, folder: &str) -> String {
    if path_has(value, folder) {
        return value.into();
    }
    let kept = value.trim_end_matches(';');
    if kept.is_empty() {
        folder.into()
    } else {
        format!("{kept};{folder}")
    }
}

/// `value` without `folder`, keeping every other entry as it was.
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "only Windows edits PATH; the tests run everywhere"
    )
)]
fn path_without(value: &str, folder: &str) -> String {
    value
        .split(';')
        .filter(|entry| !same_folder(entry, folder))
        .collect::<Vec<_>>()
        .join(";")
}

#[cfg(windows)]
mod platform {
    use super::*;
    use winreg::{
        enums::{RegType, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
        RegKey, RegValue,
    };

    const ENVIRONMENT: &str = "Environment";

    fn folder_of(tool: &Path) -> Option<String> {
        Some(tool.parent()?.to_string_lossy().into_owned())
    }

    /// The user's PATH, and whether it is stored to expand `%VARIABLES%`.
    pub(super) fn read_path() -> Result<(String, bool), String> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(ENVIRONMENT, KEY_READ)
            .map_err(|_| "Switchify PC could not read your PATH.".to_string())?;
        match key.get_raw_value("Path") {
            Ok(value) => {
                let expands = value.vtype == RegType::REG_EXPAND_SZ;
                let units: Vec<u16> = value
                    .bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&pair| u16::from_le_bytes(pair))
                    .take_while(|&unit| unit != 0)
                    .collect();
                Ok((String::from_utf16_lossy(&units), expands))
            }
            // No PATH of the user's own yet. Any other failure stops here,
            // so a PATH that could not be read is never written over.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok((String::new(), true)),
            Err(_) => Err("Switchify PC could not read your PATH.".into()),
        }
    }

    fn write_path(value: &str, expands: bool) -> Result<(), String> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(ENVIRONMENT, KEY_SET_VALUE)
            .map_err(|_| "Switchify PC could not change your PATH.".to_string())?;
        let bytes: Vec<u8> = value
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        key.set_raw_value(
            "Path",
            &RegValue {
                bytes: bytes.into(),
                vtype: if expands {
                    RegType::REG_EXPAND_SZ
                } else {
                    RegType::REG_SZ
                },
            },
        )
        .map_err(|_| "Switchify PC could not change your PATH.".to_string())?;
        announce();
        Ok(())
    }

    /// Tells Explorer the environment changed, so terminals opened from now
    /// on see the new PATH without signing out.
    fn announce() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
        };
        let name: Vec<u16> = "Environment".encode_utf16().chain([0]).collect();
        let mut result = 0;
        // SAFETY: `name` outlives the call, which copies it.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                0,
                name.as_ptr() as isize,
                SMTO_ABORTIFHUNG,
                2000,
                &mut result,
            );
        }
    }

    pub(super) fn view(tool: Option<PathBuf>) -> View {
        let folder = tool.as_deref().and_then(folder_of);
        let installed = folder
            .as_deref()
            .is_some_and(|folder| read_path().is_ok_and(|(value, _)| path_has(&value, folder)));
        View {
            included: tool.is_some(),
            installed,
            folder,
            reachable: false,
        }
    }

    pub(super) fn set(tool: Option<PathBuf>, change: Change) -> Result<(), String> {
        let folder = tool
            .as_deref()
            .and_then(folder_of)
            .ok_or("This copy of Switchify PC does not include the command-line tool.")?;
        let (value, expands) = read_path()?;
        let next = match change {
            Change::Add => path_with(&value, &folder),
            Change::Remove => path_without(&value, &folder),
        };
        if next != value {
            write_path(&next, expands)?;
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    fn link_folder() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/bin"))
    }

    pub(super) fn view(tool: Option<PathBuf>) -> View {
        let folder = link_folder();
        View {
            included: tool.is_some(),
            installed: match (&tool, &folder) {
                (Some(tool), Some(folder)) => linked(&folder.join(TOOL), tool),
                _ => false,
            },
            folder: folder.map(|folder| folder.to_string_lossy().into_owned()),
            reachable: false,
        }
    }

    pub(super) fn set(tool: Option<PathBuf>, change: Change) -> Result<(), String> {
        let tool =
            tool.ok_or("This copy of Switchify PC does not include the command-line tool.")?;
        let folder = link_folder().ok_or("Switchify PC could not find your home folder.")?;
        match change {
            Change::Add => link(&folder, &tool),
            Change::Remove => unlink(&folder, &tool),
        }
    }

    /// Whether `link` is a link to `tool`.
    pub(super) fn linked(link: &Path, tool: &Path) -> bool {
        std::fs::read_link(link).is_ok_and(|target| target == tool)
    }

    /// Links `folder/switchify` to `tool`, replacing a link left by an
    /// older copy of the app but never a file of the user's own.
    pub(super) fn link(folder: &Path, tool: &Path) -> Result<(), String> {
        let link = folder.join(TOOL);
        std::fs::create_dir_all(folder)
            .map_err(|_| "Switchify PC could not make ~/.local/bin.".to_string())?;
        match std::fs::symlink_metadata(&link) {
            Ok(meta) if meta.file_type().is_symlink() => {
                if linked(&link, tool) {
                    return Ok(());
                }
                if !std::fs::read_link(&link).is_ok_and(|target| from_an_app_copy(&target)) {
                    return Err(
                        "There is already a link called switchify in ~/.local/bin to something else. Move it, then try again."
                            .into(),
                    );
                }
                std::fs::remove_file(&link)
                    .map_err(|_| "Switchify PC could not replace the old link.".to_string())?;
            }
            Ok(_) => {
                return Err(
                    "There is already a file called switchify in ~/.local/bin. Move it, then try again."
                        .into(),
                )
            }
            Err(_) => {}
        }
        std::os::unix::fs::symlink(tool, &link)
            .map_err(|_| "Switchify PC could not add the link.".to_string())
    }

    /// Whether a link target is the tool inside a copy of the app, such as
    /// an older one left in Downloads, rather than a tool of the user's own.
    pub(super) fn from_an_app_copy(target: &Path) -> bool {
        target.ends_with("Switchify PC.app/Contents/MacOS/switchify")
    }

    /// Removes the link if it is this app's.
    pub(super) fn unlink(folder: &Path, tool: &Path) -> Result<(), String> {
        let link = folder.join(TOOL);
        if linked(&link, tool) {
            std::fs::remove_file(&link)
                .map_err(|_| "Switchify PC could not remove the link.".to_string())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_entries_compare_as_windows_compares_them() {
        let path = r"C:\Windows;C:\Program Files\Switchify PC\;%USERPROFILE%\bin";
        assert!(path_has(path, r"c:\program files\switchify pc"));
        assert!(!path_has(path, r"C:\Program Files\Switchify"));
        assert!(!path_has(";;", ""));
    }

    #[test]
    fn adding_appends_once_and_removing_keeps_every_other_entry() {
        let folder = r"C:\Program Files\Switchify PC";
        assert_eq!(path_with("", folder), folder);
        assert_eq!(
            path_with(r"C:\Tools;", folder),
            format!(r"C:\Tools;{folder}")
        );
        let added = path_with(r"%USERPROFILE%\bin;C:\Tools", folder);
        assert_eq!(path_with(&added, folder), added);
        assert_eq!(
            path_without(&added, &folder.to_uppercase()),
            r"%USERPROFILE%\bin;C:\Tools"
        );
        assert_eq!(
            path_without(r"C:\A;C:\Program Files\Switchify PC\;C:\B", folder),
            r"C:\A;C:\B"
        );
        assert_eq!(path_without(r"C:\A;;C:\B", folder), r"C:\A;;C:\B");
    }

    /// Changes the real user PATH and puts it back, so it only runs by hand:
    /// cargo test cli_install -- --ignored
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn adding_and_removing_changes_the_real_user_path_and_nothing_else() {
        let root = std::env::temp_dir().join(format!("switchify-cli-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let tool = root.join(TOOL);
        std::fs::write(&tool, b"tool").unwrap();
        let folder = root.to_string_lossy().into_owned();
        let before = platform::read_path().unwrap();
        platform::set(Some(tool.clone()), Change::Add).unwrap();
        let view = platform::view(Some(tool.clone()));
        assert!(view.installed && view.included);
        let added = platform::read_path().unwrap();
        assert_eq!(added.0, path_with(&before.0, &folder));
        assert_eq!(added.1, before.1 || before.0.is_empty());
        platform::set(Some(tool.clone()), Change::Add).unwrap();
        assert_eq!(platform::read_path().unwrap(), added);
        platform::set(Some(tool.clone()), Change::Remove).unwrap();
        assert!(!platform::view(Some(tool)).installed);
        assert_eq!(platform::read_path().unwrap().0, before.0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(not(windows))]
    #[test]
    fn the_link_is_added_replaced_and_removed_but_never_over_a_users_file() {
        let root = std::env::temp_dir().join(format!("switchify-cli-{}", uuid::Uuid::new_v4()));
        let folder = root.join("home/.local/bin");
        let tool = root.join("Switchify PC.app/Contents/MacOS/switchify");
        std::fs::create_dir_all(tool.parent().unwrap()).unwrap();
        std::fs::write(&tool, b"tool").unwrap();
        platform::link(&folder, &tool).unwrap();
        assert!(platform::linked(&folder.join(TOOL), &tool));
        platform::link(&folder, &tool).unwrap();
        // A link of the user's own to another tool is left alone.
        std::fs::remove_file(folder.join(TOOL)).unwrap();
        std::os::unix::fs::symlink(root.join("tools/switchify"), folder.join(TOOL)).unwrap();
        assert!(platform::link(&folder, &tool).is_err());
        // A link from an older copy of the app elsewhere is replaced.
        let old = root.join("Old/Switchify PC.app/Contents/MacOS/switchify");
        std::fs::remove_file(folder.join(TOOL)).unwrap();
        std::os::unix::fs::symlink(&old, folder.join(TOOL)).unwrap();
        platform::link(&folder, &tool).unwrap();
        assert!(platform::linked(&folder.join(TOOL), &tool));
        platform::unlink(&folder, &tool).unwrap();
        assert!(std::fs::symlink_metadata(folder.join(TOOL)).is_err());
        // The user's own file is left alone.
        std::fs::write(folder.join(TOOL), b"mine").unwrap();
        assert!(platform::link(&folder, &tool).is_err());
        platform::unlink(&folder, &tool).unwrap();
        assert_eq!(std::fs::read(folder.join(TOOL)).unwrap(), b"mine");
        let _ = std::fs::remove_dir_all(root);
    }
}
