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
    /// Whether a terminal opened from now on finds it, and who put it there.
    pub(crate) installed: Installed,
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

/// Whether a terminal finds the tool, and whether Switchify PC put it there
/// and so may take it away.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Installed {
    /// A terminal does not find it.
    No,
    /// Switchify PC put it there.
    ByApp,
    /// Its folder is on the user's PATH, but Switchify PC did not add it, so
    /// taking it away is left to the user.
    Outside,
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

/// Editing the user's PATH, which only Windows does; the tests run everywhere.
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "only Windows edits PATH; the tests run everywhere"
    )
)]
mod user_path {
    use super::{Change, Installed};

    /// Folders in a PATH value, compared the way Windows compares them: case
    /// aside, and with or without a trailing separator.
    pub(super) fn same_folder(a: &str, b: &str) -> bool {
        let trim = |s: &str| s.trim().trim_end_matches(['\\', '/']).to_lowercase();
        !a.trim().is_empty() && trim(a) == trim(b)
    }

    pub(super) fn path_has(value: &str, folder: &str) -> bool {
        value.split(';').any(|entry| same_folder(entry, folder))
    }

    /// `value` with `folder` at the end, unless it is there already.
    pub(super) fn path_with(value: &str, folder: &str) -> String {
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
    pub(super) fn path_without(value: &str, folder: &str) -> String {
        value
            .split(';')
            .filter(|entry| !same_folder(entry, folder))
            .collect::<Vec<_>>()
            .join(";")
    }

    /// Where the user's PATH is kept, with the record of the folder Switchify
    /// PC added to it: the registry on Windows, and a fake in the tests.
    pub(super) trait PathStore {
        /// The user's PATH, and whether it is stored to expand `%VARIABLES%`.
        fn path(&self) -> Result<(String, bool), String>;
        fn set_path(&mut self, value: &str, expands: bool) -> Result<(), String>;
        /// The folder Switchify PC added to PATH, if it added one.
        fn added_folder(&self) -> Result<Option<String>, String>;
        fn set_added_folder(&mut self, folder: Option<&str>) -> Result<(), String>;
    }

    /// Whether `folder` is on PATH, and whether Switchify PC added it.
    pub(super) fn installed(store: &impl PathStore, folder: &str) -> Result<Installed, String> {
        if !path_has(&store.path()?.0, folder) {
            return Ok(Installed::No);
        }
        Ok(if added_by_app(store, folder)? {
            Installed::ByApp
        } else {
            Installed::Outside
        })
    }

    fn added_by_app(store: &impl PathStore, folder: &str) -> Result<bool, String> {
        Ok(store
            .added_folder()?
            .is_some_and(|added| same_folder(&added, folder)))
    }

    pub(super) fn apply(
        store: &mut impl PathStore,
        folder: &str,
        change: Change,
    ) -> Result<(), String> {
        match change {
            Change::Add => add(store, folder),
            Change::Remove => remove(store, folder),
        }
    }

    /// Adds `folder` to PATH and records that Switchify PC added it. A folder
    /// already there, whoever put it there, is left as it is and not claimed.
    fn add(store: &mut impl PathStore, folder: &str) -> Result<(), String> {
        let (value, expands) = store.path()?;
        if path_has(&value, folder) {
            return Ok(());
        }
        // Recorded first, so an entry Switchify PC adds is never on PATH
        // without the record that lets it be taken away again.
        store.set_added_folder(Some(folder))?;
        let added = store.set_path(&path_with(&value, folder), expands);
        if added.is_err() {
            if let Err(error) = store.set_added_folder(None) {
                eprintln!(
                    "[cli_install] could not clear the PATH record after a failed add: {error}"
                );
            }
        }
        added
    }

    /// Takes `folder` off PATH only if Switchify PC added it. An entry the
    /// user added stays.
    fn remove(store: &mut impl PathStore, folder: &str) -> Result<(), String> {
        if !added_by_app(store, folder)? {
            return Ok(());
        }
        let (value, expands) = store.path()?;
        if path_has(&value, folder) {
            store.set_path(&path_without(&value, folder), expands)?;
        }
        store.set_added_folder(None)
    }
}
#[cfg(windows)]
mod platform {
    use super::user_path::{self, PathStore};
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

    /// The key holding the record of the folder Switchify PC added to PATH:
    /// the app's own per-user key. It sits in the same hive as the PATH it
    /// describes, so the two roam and reset together, and it is outside the
    /// install folder and app data, so updating or reinstalling the app
    /// keeps it.
    pub(super) const RECORD_KEY: &str = r"Software\enaboapps\Switchify PC";
    const ADDED_FOLDER: &str = "CommandLineToolPathFolder";

    /// The folder Switchify PC added to the user's PATH, if it added one.
    pub(super) fn read_added_folder() -> Result<Option<String>, String> {
        let added = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RECORD_KEY, KEY_READ)
            .and_then(|key| key.get_value::<String, _>(ADDED_FOLDER));
        match added {
            Ok(folder) => Ok(Some(folder)),
            // No record: Switchify PC has not added the folder.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => {
                Err("Switchify PC could not check whether it added itself to your PATH.".into())
            }
        }
    }

    pub(super) fn write_added_folder(folder: Option<&str>) -> Result<(), String> {
        let failed = |_| "Switchify PC could not record its change to your PATH.".to_string();
        let current_user = RegKey::predef(HKEY_CURRENT_USER);
        let Some(folder) = folder else {
            let cleared = current_user
                .open_subkey_with_flags(RECORD_KEY, KEY_SET_VALUE)
                .and_then(|key| key.delete_value(ADDED_FOLDER));
            return match cleared {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(failed(error)),
                _ => Ok(()),
            };
        };
        let (key, _) = current_user.create_subkey(RECORD_KEY).map_err(failed)?;
        key.set_value(ADDED_FOLDER, &folder).map_err(failed)
    }

    /// The user's PATH and the record beside it, in the registry.
    struct Registry;

    impl PathStore for Registry {
        fn path(&self) -> Result<(String, bool), String> {
            read_path()
        }
        fn set_path(&mut self, value: &str, expands: bool) -> Result<(), String> {
            write_path(value, expands)
        }
        fn added_folder(&self) -> Result<Option<String>, String> {
            read_added_folder()
        }
        fn set_added_folder(&mut self, folder: Option<&str>) -> Result<(), String> {
            write_added_folder(folder)
        }
    }

    pub(super) fn view(tool: Option<PathBuf>) -> View {
        let folder = tool.as_deref().and_then(folder_of);
        // A PATH that could not be read shows as not installed, so the
        // button offered is Add, which reports the failure.
        let installed = folder
            .as_deref()
            .and_then(|folder| user_path::installed(&Registry, folder).ok())
            .unwrap_or(Installed::No);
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
        user_path::apply(&mut Registry, &folder, change)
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
            // Only a link to this app's own tool counts, so a file of the
            // user's own at the same place is never shown as the app's.
            installed: match (&tool, &folder) {
                (Some(tool), Some(folder)) if linked(&folder.join(TOOL), tool) => Installed::ByApp,
                _ => Installed::No,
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
    use super::user_path::{apply, installed, path_has, path_with, path_without, PathStore};
    use super::*;

    const FOLDER: &str = r"C:\Program Files\Switchify PC";

    /// A user PATH and record kept in memory, with writes that can be made to
    /// fail.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    struct FakeStore {
        path: String,
        added_folder: Option<String>,
        path_writes_fail: bool,
    }

    impl FakeStore {
        fn with_path(path: &str) -> Self {
            Self {
                path: path.into(),
                ..Self::default()
            }
        }
    }

    impl PathStore for FakeStore {
        fn path(&self) -> Result<(String, bool), String> {
            Ok((self.path.clone(), true))
        }
        fn set_path(&mut self, value: &str, _expands: bool) -> Result<(), String> {
            if self.path_writes_fail {
                return Err("could not change PATH".into());
            }
            self.path = value.into();
            Ok(())
        }
        fn added_folder(&self) -> Result<Option<String>, String> {
            Ok(self.added_folder.clone())
        }
        fn set_added_folder(&mut self, folder: Option<&str>) -> Result<(), String> {
            self.added_folder = folder.map(Into::into);
            Ok(())
        }
    }

    #[test]
    fn adding_records_the_entry_and_removing_takes_away_only_that_entry() {
        let mut store = FakeStore::with_path(r"C:\Tools");
        assert_eq!(installed(&store, FOLDER), Ok(Installed::No));
        apply(&mut store, FOLDER, Change::Add).unwrap();
        assert_eq!(store.path, format!(r"C:\Tools;{FOLDER}"));
        assert_eq!(store.added_folder.as_deref(), Some(FOLDER));
        assert_eq!(installed(&store, FOLDER), Ok(Installed::ByApp));
        apply(&mut store, FOLDER, Change::Add).unwrap();
        assert_eq!(store.path, format!(r"C:\Tools;{FOLDER}"));
        apply(&mut store, FOLDER, Change::Remove).unwrap();
        assert_eq!(store, FakeStore::with_path(r"C:\Tools"));
    }

    #[test]
    fn an_entry_the_user_added_is_neither_claimed_nor_removed() {
        let users = format!(r"C:\Tools;{}\", FOLDER.to_lowercase());
        let mut store = FakeStore::with_path(&users);
        assert_eq!(installed(&store, FOLDER), Ok(Installed::Outside));
        apply(&mut store, FOLDER, Change::Add).unwrap();
        assert_eq!(store, FakeStore::with_path(&users));
        apply(&mut store, FOLDER, Change::Remove).unwrap();
        assert_eq!(store, FakeStore::with_path(&users));
        assert_eq!(installed(&store, FOLDER), Ok(Installed::Outside));
    }

    #[test]
    fn a_record_for_another_folder_does_not_make_this_one_the_apps() {
        let mut store = FakeStore {
            added_folder: Some(r"C:\Old\Switchify PC".into()),
            ..FakeStore::with_path(FOLDER)
        };
        assert_eq!(installed(&store, FOLDER), Ok(Installed::Outside));
        let before = store.clone();
        apply(&mut store, FOLDER, Change::Remove).unwrap();
        assert_eq!(store, before);
    }

    #[test]
    fn removing_an_entry_the_user_already_took_away_clears_the_record() {
        let mut store = FakeStore {
            added_folder: Some(FOLDER.into()),
            ..FakeStore::with_path(r"C:\Tools")
        };
        apply(&mut store, FOLDER, Change::Remove).unwrap();
        assert_eq!(store, FakeStore::with_path(r"C:\Tools"));
    }

    #[test]
    fn a_failed_add_leaves_no_record() {
        let mut store = FakeStore {
            path_writes_fail: true,
            ..FakeStore::with_path(r"C:\Tools")
        };
        assert!(apply(&mut store, FOLDER, Change::Add).is_err());
        assert_eq!(store.path, r"C:\Tools");
        assert_eq!(store.added_folder, None);
    }

    #[test]
    fn path_entries_compare_as_windows_compares_them() {
        let path = r"C:\Windows;C:\Program Files\Switchify PC\;%USERPROFILE%\bin";
        assert!(path_has(path, r"c:\program files\switchify pc"));
        assert!(!path_has(path, r"C:\Program Files\Switchify"));
        assert!(!path_has(";;", ""));
    }

    #[test]
    fn adding_appends_once_and_removing_keeps_every_other_entry() {
        let folder = FOLDER;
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
        let record_before = platform::read_added_folder().unwrap();
        let current_user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        // The outermost key the test will make, if any, so it can be taken away.
        let made_key = [r"Software\enaboapps", platform::RECORD_KEY]
            .into_iter()
            .find(|key| current_user.open_subkey(key).is_err());
        platform::set(Some(tool.clone()), Change::Add).unwrap();
        let view = platform::view(Some(tool.clone()));
        assert!(view.installed == Installed::ByApp && view.included);
        let added = platform::read_path().unwrap();
        assert_eq!(added.0, path_with(&before.0, &folder));
        assert_eq!(added.1, before.1 || before.0.is_empty());
        platform::set(Some(tool.clone()), Change::Add).unwrap();
        assert_eq!(platform::read_path().unwrap(), added);
        platform::set(Some(tool.clone()), Change::Remove).unwrap();
        assert_eq!(platform::view(Some(tool)).installed, Installed::No);
        assert_eq!(platform::read_path().unwrap().0, before.0);
        // Puts back the record of the developer's own copy of the app.
        platform::write_added_folder(record_before.as_deref()).unwrap();
        if let Some(key) = made_key {
            current_user.delete_subkey_all(key).unwrap();
        }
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
