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

/// What Settings shows, or why it could not be checked: a PATH or record
/// that could not be read is reported rather than shown as not installed.
pub(crate) fn view() -> Result<View, String> {
    Ok(View {
        reachable: crate::panel_cli::listening(),
        ..platform::view(bundled_tool())?
    })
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
    view()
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
    use std::sync::{Mutex, MutexGuard, PoisonError};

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

    /// Held while the PATH and record are read or changed, so a check never
    /// sees the record an add has just written before the PATH it goes with,
    /// and clears it as stale.
    static PATH_AND_RECORD: Mutex<()> = Mutex::new(());

    fn lock() -> MutexGuard<'static, ()> {
        // The lock guards no data, so one a panic poisoned is still sound.
        PATH_AND_RECORD
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `folder` is on PATH, and whether Switchify PC added it. A
    /// record for a folder that is no longer on PATH, left by a crash or a
    /// failed write, is cleared here, so a folder the user puts back later
    /// is never claimed.
    pub(super) fn installed(store: &mut impl PathStore, folder: &str) -> Result<Installed, String> {
        let _held = lock();
        installed_unlocked(store, folder)
    }

    fn installed_unlocked(store: &mut impl PathStore, folder: &str) -> Result<Installed, String> {
        let by_app = added_by_app(store, folder)?;
        if !path_has(&store.path()?.0, folder) {
            if by_app {
                // The state is known either way; a record left behind is
                // cleared at the next check.
                if let Err(error) = store.set_added_folder(None) {
                    eprintln!("[cli_install] could not clear a stale PATH record: {error}");
                }
            }
            return Ok(Installed::No);
        }
        Ok(if by_app {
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
        let _held = lock();
        match change {
            Change::Add => add(store, folder),
            Change::Remove => remove(store, folder),
        }
    }

    /// Adds `folder` to PATH and records that Switchify PC added it. A folder
    /// already there, whoever put it there, is left as it is and not claimed.
    fn add(store: &mut impl PathStore, folder: &str) -> Result<(), String> {
        if installed_unlocked(store, folder)? != Installed::No {
            return Ok(());
        }
        let (value, expands) = store.path()?;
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
        if installed_unlocked(store, folder)? != Installed::ByApp {
            return Ok(());
        }
        let (value, expands) = store.path()?;
        store.set_path(&path_without(&value, folder), expands)?;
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

    const COULD_NOT_READ_PATH: &str = "Switchify PC could not read your PATH.";
    const COULD_NOT_CHANGE_PATH: &str = "Switchify PC could not change your PATH.";
    const COULD_NOT_READ_RECORD: &str =
        "Switchify PC could not check whether it added itself to your PATH.";
    const COULD_NOT_RECORD: &str = "Switchify PC could not record its change to your PATH.";

    fn folder_of(tool: &Path) -> Option<String> {
        Some(tool.parent()?.to_string_lossy().into_owned())
    }

    /// Logs the kind of a registry failure, which holds no PATH contents,
    /// and gives back the message the user sees.
    fn registry_failure(message: &'static str) -> impl Fn(std::io::Error) -> String {
        move |error| {
            eprintln!("[cli_install] {message} ({:?})", error.kind());
            message.into()
        }
    }

    /// The user's PATH, and whether it is stored to expand `%VARIABLES%`.
    pub(super) fn read_path() -> Result<(String, bool), String> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(ENVIRONMENT, KEY_READ)
            .map_err(registry_failure(COULD_NOT_READ_PATH))?;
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
            Err(error) => Err(registry_failure(COULD_NOT_READ_PATH)(error)),
        }
    }

    /// Writes the user's PATH. The caller announces the change with
    /// `announce`, after letting go of the lock on the PATH and record.
    pub(super) fn write_path(value: &str, expands: bool) -> Result<(), String> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(ENVIRONMENT, KEY_SET_VALUE)
            .map_err(registry_failure(COULD_NOT_CHANGE_PATH))?;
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
        .map_err(registry_failure(COULD_NOT_CHANGE_PATH))
    }

    /// Tells Explorer the environment changed, so terminals opened from now
    /// on see the new PATH without signing out.
    pub(super) fn announce() {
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
            Err(error) => Err(registry_failure(COULD_NOT_READ_RECORD)(error)),
        }
    }

    pub(super) fn write_added_folder(folder: Option<&str>) -> Result<(), String> {
        let failed = registry_failure(COULD_NOT_RECORD);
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
        let (key, _) = current_user.create_subkey(RECORD_KEY).map_err(&failed)?;
        key.set_value(ADDED_FOLDER, &folder).map_err(failed)
    }

    /// The user's PATH and the record beside it, in the registry.
    #[derive(Default)]
    struct Registry {
        /// Whether PATH was written, so the change can be announced.
        path_written: bool,
    }

    impl PathStore for Registry {
        fn path(&self) -> Result<(String, bool), String> {
            read_path()
        }
        fn set_path(&mut self, value: &str, expands: bool) -> Result<(), String> {
            write_path(value, expands)?;
            self.path_written = true;
            Ok(())
        }
        fn added_folder(&self) -> Result<Option<String>, String> {
            read_added_folder()
        }
        fn set_added_folder(&mut self, folder: Option<&str>) -> Result<(), String> {
            write_added_folder(folder)
        }
    }

    pub(super) fn view(tool: Option<PathBuf>) -> Result<View, String> {
        let folder = tool.as_deref().and_then(folder_of);
        let installed = match folder.as_deref() {
            Some(folder) => user_path::installed(&mut Registry::default(), folder)?,
            None => Installed::No,
        };
        Ok(View {
            included: tool.is_some(),
            installed,
            folder,
            reachable: false,
        })
    }

    pub(super) fn set(tool: Option<PathBuf>, change: Change) -> Result<(), String> {
        let folder = tool
            .as_deref()
            .and_then(folder_of)
            .ok_or("This copy of Switchify PC does not include the command-line tool.")?;
        let mut registry = Registry::default();
        let applied = user_path::apply(&mut registry, &folder, change);
        // After `apply` lets go of the lock, so checking the tool never waits
        // on windows answering the broadcast.
        if registry.path_written {
            announce();
        }
        applied
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;

    fn link_folder() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/bin"))
    }

    pub(super) fn view(tool: Option<PathBuf>) -> Result<View, String> {
        let folder = link_folder();
        Ok(View {
            included: tool.is_some(),
            // Only a link to this app's own tool counts, so a file of the
            // user's own at the same place is never shown as the app's.
            installed: match (&tool, &folder) {
                (Some(tool), Some(folder)) if linked(&folder.join(TOOL), tool) => Installed::ByApp,
                _ => Installed::No,
            },
            folder: folder.map(|folder| folder.to_string_lossy().into_owned()),
            reachable: false,
        })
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

    /// A user PATH and record kept in memory, with a PATH write or a record
    /// read or write that can be made to fail.
    #[derive(Debug, Clone, PartialEq, Eq, Default)]
    struct FakeStore {
        path: String,
        added_folder: Option<String>,
        path_writes_fail: bool,
        record_reads_fail: bool,
        record_writes_fail: bool,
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
            if self.record_reads_fail {
                return Err("could not read the record".into());
            }
            Ok(self.added_folder.clone())
        }
        fn set_added_folder(&mut self, folder: Option<&str>) -> Result<(), String> {
            if self.record_writes_fail {
                return Err("could not write the record".into());
            }
            self.added_folder = folder.map(Into::into);
            Ok(())
        }
    }

    /// A fake store shared between threads. The first time a record is
    /// written, it starts a check of the tool on another thread and gives it
    /// time to run between that write and the PATH write that goes with it.
    #[derive(Clone, Default)]
    struct SharedStore {
        store: std::sync::Arc<std::sync::Mutex<FakeStore>>,
        check: std::sync::Arc<std::sync::Mutex<Option<Check>>>,
    }

    /// A check of the tool running on another thread.
    type Check = std::thread::JoinHandle<Result<Installed, String>>;

    impl SharedStore {
        fn store(&self) -> std::sync::MutexGuard<'_, FakeStore> {
            self.store.lock().unwrap()
        }
    }

    impl PathStore for SharedStore {
        fn path(&self) -> Result<(String, bool), String> {
            self.store().path()
        }
        fn set_path(&mut self, value: &str, expands: bool) -> Result<(), String> {
            self.store().set_path(value, expands)
        }
        fn added_folder(&self) -> Result<Option<String>, String> {
            self.store().added_folder()
        }
        fn set_added_folder(&mut self, folder: Option<&str>) -> Result<(), String> {
            self.store().set_added_folder(folder)?;
            let mut check = self.check.lock().unwrap();
            if folder.is_some() && check.is_none() {
                let mut checker = self.clone();
                *check = Some(std::thread::spawn(move || installed(&mut checker, FOLDER)));
                drop(check);
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Ok(())
        }
    }

    #[test]
    fn a_check_during_an_add_waits_for_it_and_keeps_the_record() {
        let mut shared = SharedStore::default();
        *shared.store() = FakeStore::with_path(r"C:\Tools");
        apply(&mut shared, FOLDER, Change::Add).unwrap();
        let check = shared.check.lock().unwrap().take().unwrap();
        assert_eq!(check.join().unwrap(), Ok(Installed::ByApp));
        assert_eq!(shared.store().added_folder.as_deref(), Some(FOLDER));
        assert_eq!(shared.store().path, format!(r"C:\Tools;{FOLDER}"));
    }

    #[test]
    fn a_stale_record_that_cannot_be_cleared_still_shows_the_right_state() {
        let mut store = FakeStore {
            added_folder: Some(FOLDER.into()),
            record_writes_fail: true,
            ..FakeStore::with_path(r"C:\Tools")
        };
        assert_eq!(installed(&mut store, FOLDER), Ok(Installed::No));
        assert_eq!(store.added_folder.as_deref(), Some(FOLDER));
    }

    #[test]
    fn adding_records_the_entry_and_removing_takes_away_only_that_entry() {
        let mut store = FakeStore::with_path(r"C:\Tools");
        assert_eq!(installed(&mut store, FOLDER), Ok(Installed::No));
        apply(&mut store, FOLDER, Change::Add).unwrap();
        assert_eq!(store.path, format!(r"C:\Tools;{FOLDER}"));
        assert_eq!(store.added_folder.as_deref(), Some(FOLDER));
        assert_eq!(installed(&mut store, FOLDER), Ok(Installed::ByApp));
        apply(&mut store, FOLDER, Change::Add).unwrap();
        assert_eq!(store.path, format!(r"C:\Tools;{FOLDER}"));
        apply(&mut store, FOLDER, Change::Remove).unwrap();
        assert_eq!(store, FakeStore::with_path(r"C:\Tools"));
    }

    #[test]
    fn an_entry_the_user_added_is_neither_claimed_nor_removed() {
        let users = format!(r"C:\Tools;{}\", FOLDER.to_lowercase());
        let mut store = FakeStore::with_path(&users);
        assert_eq!(installed(&mut store, FOLDER), Ok(Installed::Outside));
        apply(&mut store, FOLDER, Change::Add).unwrap();
        assert_eq!(store, FakeStore::with_path(&users));
        apply(&mut store, FOLDER, Change::Remove).unwrap();
        assert_eq!(store, FakeStore::with_path(&users));
        assert_eq!(installed(&mut store, FOLDER), Ok(Installed::Outside));
    }

    #[test]
    fn a_record_left_without_its_entry_is_cleared_before_the_user_adds_the_folder() {
        // A crash between the two writes, or a failed clear after removing,
        // leaves a record with no PATH entry.
        let mut store = FakeStore {
            added_folder: Some(FOLDER.into()),
            ..FakeStore::with_path(r"C:\Tools")
        };
        assert_eq!(installed(&mut store, FOLDER), Ok(Installed::No));
        assert_eq!(store, FakeStore::with_path(r"C:\Tools"));
        let users = format!(r"C:\Tools;{FOLDER}");
        store.path = users.clone();
        assert_eq!(installed(&mut store, FOLDER), Ok(Installed::Outside));
        apply(&mut store, FOLDER, Change::Remove).unwrap();
        assert_eq!(store, FakeStore::with_path(&users));
    }

    #[test]
    fn a_record_that_cannot_be_read_is_reported_and_nothing_changes() {
        for path in [r"C:\Tools".to_string(), format!(r"C:\Tools;{FOLDER}")] {
            let mut store = FakeStore {
                record_reads_fail: true,
                ..FakeStore::with_path(&path)
            };
            let before = store.clone();
            assert!(installed(&mut store, FOLDER).is_err());
            assert!(apply(&mut store, FOLDER, Change::Add).is_err());
            assert!(apply(&mut store, FOLDER, Change::Remove).is_err());
            assert_eq!(store, before);
        }
    }

    #[test]
    fn a_record_for_another_folder_does_not_make_this_one_the_apps() {
        let mut store = FakeStore {
            added_folder: Some(r"C:\Old\Switchify PC".into()),
            ..FakeStore::with_path(FOLDER)
        };
        assert_eq!(installed(&mut store, FOLDER), Ok(Installed::Outside));
        let before = store.clone();
        apply(&mut store, FOLDER, Change::Remove).unwrap();
        assert_eq!(store, before);
    }

    #[test]
    fn removing_an_entry_already_taken_away_clears_the_record() {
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
        let current_user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
        let restorer = RealPathRestorer {
            path: platform::read_path().unwrap(),
            record: platform::read_added_folder().unwrap(),
            // The outermost key the test will make, if any.
            made_key: [r"Software\enaboapps", platform::RECORD_KEY]
                .into_iter()
                .find(|key| current_user.open_subkey(key).is_err()),
            root: root.clone(),
        };
        let before = restorer.path.clone();
        std::fs::create_dir_all(&root).unwrap();
        let tool = root.join(TOOL);
        std::fs::write(&tool, b"tool").unwrap();
        let folder = root.to_string_lossy().into_owned();
        platform::set(Some(tool.clone()), Change::Add).unwrap();
        let view = platform::view(Some(tool.clone())).unwrap();
        assert!(view.installed == Installed::ByApp && view.included);
        let added = platform::read_path().unwrap();
        assert_eq!(added.0, path_with(&before.0, &folder));
        assert_eq!(added.1, before.1 || before.0.is_empty());
        platform::set(Some(tool.clone()), Change::Add).unwrap();
        assert_eq!(platform::read_path().unwrap(), added);
        platform::set(Some(tool.clone()), Change::Remove).unwrap();
        assert_eq!(platform::view(Some(tool)).unwrap().installed, Installed::No);
        assert_eq!(platform::read_path().unwrap().0, before.0);
        drop(restorer);
        assert_eq!(platform::read_path().unwrap(), before);
    }

    /// What the real-PATH test changes, put back when it is dropped, so a
    /// failed assertion part way through still leaves the developer's PATH,
    /// the record of their own copy of the app, and the registry as they were.
    #[cfg(windows)]
    struct RealPathRestorer {
        path: (String, bool),
        record: Option<String>,
        made_key: Option<&'static str>,
        root: PathBuf,
    }

    #[cfg(windows)]
    impl Drop for RealPathRestorer {
        fn drop(&mut self) {
            if platform::read_path().ok().as_ref() != Some(&self.path) {
                match platform::write_path(&self.path.0, self.path.1) {
                    Ok(()) => platform::announce(),
                    Err(error) => eprintln!("could not put the user PATH back: {error}"),
                }
            }
            if let Err(error) = platform::write_added_folder(self.record.as_deref()) {
                eprintln!("could not put the PATH record back: {error}");
            }
            if let Some(key) = self.made_key {
                let current_user = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
                if let Err(error) = current_user.delete_subkey_all(key) {
                    eprintln!("could not remove {key}: {error}");
                }
            }
            if let Err(error) = std::fs::remove_dir_all(&self.root) {
                eprintln!("could not remove {}: {error}", self.root.display());
            }
        }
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
