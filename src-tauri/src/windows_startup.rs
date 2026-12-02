use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Condvar, Mutex};

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::{RegKey, RegValue};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const CANONICAL_VALUE_NAME: &str = "app.switchify.pc";
const TAURI_VALUE_NAME: &str = "Switchify PC";
const LEGACY_TASK_NAME: &str = "Switchify PC";
const LAUNCHER_NAME: &str = "switchify-pc-startup.exe";
const STARTUP_APPROVED_ENABLED: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const STARTUP_APPROVED_DISABLED: [u8; 12] = [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Starts console tools such as schtasks without a console window. Without
/// it Windows creates a console for each and may hand it to a terminal,
/// which can take seconds (#1663).
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Whether the launch repair is still running.
static REPAIRING: Mutex<bool> = Mutex::new(false);
static REPAIRED: Condvar = Condvar::new();

#[derive(Debug, PartialEq, Eq)]
enum RegistrationState {
    Enabled,
    Disabled(Vec<u8>),
}

pub fn apply(enabled: bool) -> Result<(), String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    apply_for_executable(&executable, enabled)
}

/// Repairs the registration at launch on its own thread, because it can
/// run schtasks. `adopt` takes on the startup choice it found while
/// settings changes still wait; the closure it returns then runs after they
/// are released, so it may wait on the main thread (to emit state, say)
/// without deadlocking a command waiting in [`wait_for_repair`].
pub fn repair_in_background<F>(
    configured_enabled: bool,
    adopt: impl FnOnce(Result<bool, String>) -> F + Send + 'static,
) where
    F: FnOnce(),
{
    run_in_background(move || adopt(repair(configured_enabled)));
}

/// Waits until the launch repair, if any, has finished and its choice has
/// been taken on, so a settings change cannot be overwritten by it.
pub fn wait_for_repair() {
    let mut repairing = REPAIRING.lock().unwrap_or_else(|p| p.into_inner());
    while *repairing {
        repairing = REPAIRED.wait(repairing).unwrap_or_else(|p| p.into_inner());
    }
}

fn run_in_background<F: FnOnce()>(work: impl FnOnce() -> F + Send + 'static) {
    struct Finished;
    impl Drop for Finished {
        fn drop(&mut self) {
            *REPAIRING.lock().unwrap_or_else(|p| p.into_inner()) = false;
            REPAIRED.notify_all();
        }
    }
    *REPAIRING.lock().unwrap_or_else(|p| p.into_inner()) = true;
    let finished = Finished;
    // If the thread cannot start, dropping the closure ends the wait.
    let _ = std::thread::Builder::new()
        .name("startup-repair".into())
        .spawn(move || {
            let after = {
                let _finished = finished;
                work()
            };
            after();
        });
}

fn repair(configured_enabled: bool) -> Result<bool, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let launcher = launcher_for(&executable)?;
    if !launcher.is_file() {
        return Ok(configured_enabled);
    }
    match detected_registration_state()? {
        Some(RegistrationState::Enabled) => {
            apply_for_executable(&executable, true)?;
            Ok(true)
        }
        Some(RegistrationState::Disabled(marker)) => {
            migrate_disabled_registration(&executable, marker)?;
            Ok(false)
        }
        None => {
            apply_for_executable(&executable, configured_enabled)?;
            Ok(configured_enabled)
        }
    }
}

fn detected_registration_state() -> Result<Option<RegistrationState>, String> {
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let run = current_user
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .map_err(|error| error.to_string())?;
    let approved = current_user
        .open_subkey_with_flags(STARTUP_APPROVED_KEY, KEY_READ)
        .ok();

    for name in [CANONICAL_VALUE_NAME, TAURI_VALUE_NAME] {
        if let Ok(command) = run.get_value::<String, _>(name) {
            if is_recognized_launcher_command(&command) || is_recognized_legacy_command(&command) {
                let marker = approved
                    .as_ref()
                    .and_then(|key| key.get_raw_value(name).ok())
                    .map(|value| value.bytes.into_owned());
                return Ok(Some(registration_state(marker)));
            }
        }
    }
    Ok(legacy_task_state())
}

fn registration_state(marker: Option<Vec<u8>>) -> RegistrationState {
    match marker {
        Some(bytes) if bytes.first() == Some(&3) => RegistrationState::Disabled(bytes),
        _ => RegistrationState::Enabled,
    }
}

fn apply_for_executable(executable: &Path, enabled: bool) -> Result<(), String> {
    let launcher = launcher_for(executable)?;
    if enabled && !launcher.is_file() {
        return Err("The installed startup launcher is missing.".into());
    }

    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let run = current_user
        .open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_SET_VALUE)
        .map_err(|error| error.to_string())?;
    let approved = if enabled {
        Some(
            current_user
                .create_subkey(STARTUP_APPROVED_KEY)
                .map_err(|error| error.to_string())?
                .0,
        )
    } else {
        current_user
            .open_subkey_with_flags(STARTUP_APPROVED_KEY, KEY_READ | KEY_SET_VALUE)
            .ok()
    };

    if enabled {
        let approved = approved
            .as_ref()
            .ok_or_else(|| "The Windows startup approval key is unavailable.".to_string())?;
        // Keep the entry disabled until both its command and approval marker can be committed.
        set_startup_approved(approved, STARTUP_APPROVED_DISABLED.to_vec())?;
        run.set_value(CANONICAL_VALUE_NAME, &quoted_path(&launcher))
            .map_err(|error| error.to_string())?;
        set_startup_approved(approved, STARTUP_APPROVED_ENABLED.to_vec())?;
    } else {
        delete_value_if_present(&run, CANONICAL_VALUE_NAME)?;
        if let Some(approved) = &approved {
            delete_value_if_present(approved, CANONICAL_VALUE_NAME)?;
        }
    }

    remove_recognized_legacy_value(&run, approved.as_ref(), TAURI_VALUE_NAME)?;
    remove_legacy_task_if_owned();
    Ok(())
}

fn set_startup_approved(key: &RegKey, bytes: Vec<u8>) -> Result<(), String> {
    key.set_raw_value(
        CANONICAL_VALUE_NAME,
        &RegValue {
            bytes: bytes.into(),
            vtype: winreg::enums::RegType::REG_BINARY,
        },
    )
    .map_err(|error| error.to_string())
}

fn migrate_disabled_registration(executable: &Path, marker: Vec<u8>) -> Result<(), String> {
    let launcher = launcher_for(executable)?;
    let current_user = RegKey::predef(HKEY_CURRENT_USER);
    let run = current_user
        .open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_SET_VALUE)
        .map_err(|error| error.to_string())?;
    let (approved, _) = current_user
        .create_subkey(STARTUP_APPROVED_KEY)
        .map_err(|error| error.to_string())?;

    // Commit the disabled marker first so a partial migration cannot enable startup.
    set_startup_approved(
        &approved,
        if marker.first() == Some(&3) {
            marker
        } else {
            STARTUP_APPROVED_DISABLED.to_vec()
        },
    )?;
    run.set_value(CANONICAL_VALUE_NAME, &quoted_path(&launcher))
        .map_err(|error| error.to_string())?;
    remove_recognized_legacy_value(&run, Some(&approved), TAURI_VALUE_NAME)?;
    remove_legacy_task_if_owned();
    Ok(())
}

fn launcher_for(executable: &Path) -> Result<PathBuf, String> {
    executable
        .parent()
        .map(|directory| directory.join(LAUNCHER_NAME))
        .ok_or_else(|| "The application directory could not be determined.".into())
}

fn quoted_path(path: &Path) -> String {
    format!("\"{}\"", path.display())
}

fn remove_recognized_legacy_value(
    run: &RegKey,
    approved: Option<&RegKey>,
    name: &str,
) -> Result<(), String> {
    let command = run.get_value::<String, _>(name).ok();
    if command.as_deref().is_some_and(is_recognized_legacy_command) {
        delete_value_if_present(run, name)?;
        if let Some(approved) = approved {
            delete_value_if_present(approved, name)?;
        }
    }
    Ok(())
}

fn is_recognized_legacy_command(command: &str) -> bool {
    let command = command.to_ascii_lowercase();
    command.contains("--start-hidden")
        && (command.contains("switchify-pc.exe") || command.contains("switchify pc.exe"))
}

fn is_recognized_launcher_command(command: &str) -> bool {
    let command = command.to_ascii_lowercase();
    command.contains("switchify-pc-startup.exe") || command.contains("switchify pc startup.exe")
}

fn delete_value_if_present(key: &RegKey, name: &str) -> Result<(), String> {
    match key.delete_value(name) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn legacy_task_state() -> Option<RegistrationState> {
    let output = Command::new("schtasks.exe")
        .args(["/Query", "/TN", LEGACY_TASK_NAME, "/XML"])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let xml = String::from_utf8_lossy(&output.stdout).to_ascii_lowercase();
    xml.contains("--start-hidden").then(|| {
        if xml.contains("<enabled>false</enabled>") {
            RegistrationState::Disabled(STARTUP_APPROVED_DISABLED.to_vec())
        } else {
            RegistrationState::Enabled
        }
    })
}

fn remove_legacy_task_if_owned() {
    if legacy_task_state().is_some() {
        let _ = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", LEGACY_TASK_NAME, "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test, because the repair state is shared by the whole process.
    #[test]
    fn settings_wait_for_the_launch_repair_to_finish() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{mpsc, Arc};

        let (release, released) = mpsc::channel::<()>();
        let finished = Arc::new(AtomicBool::new(false));
        let flag = finished.clone();
        let (after_started, after_running) = mpsc::channel::<()>();
        let (finish_after, after_released) = mpsc::channel::<()>();
        run_in_background(move || {
            released.recv().unwrap();
            flag.store(true, Ordering::SeqCst);
            move || {
                after_started.send(()).unwrap();
                after_released.recv().unwrap();
            }
        });
        let waiter = std::thread::spawn(move || {
            wait_for_repair();
            finished.load(Ordering::SeqCst)
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!waiter.is_finished());
        release.send(()).unwrap();
        // Waiters are released before the follow-up runs, so a follow-up
        // that needs the main thread cannot deadlock a waiting command.
        after_running.recv().unwrap();
        assert!(waiter.join().unwrap());
        finish_after.send(()).unwrap();
        // Nothing is pending afterwards, so a later wait returns at once.
        wait_for_repair();

        // A repair that panics still ends the wait.
        run_in_background(|| -> fn() { panic!("repair failed") });
        wait_for_repair();
    }

    #[test]
    fn recognizes_only_switchify_hidden_start_commands() {
        assert!(is_recognized_legacy_command(
            r#"\"C:\Program Files\Switchify PC\Switchify PC.exe\" --start-hidden"#
        ));
        assert!(is_recognized_legacy_command(
            r#"C:\Program Files\Switchify PC\switchify-pc.exe --start-hidden"#
        ));
        assert!(!is_recognized_legacy_command(
            r#"C:\Other\App.exe --start-hidden"#
        ));
        assert!(!is_recognized_legacy_command(
            r#"C:\Program Files\Switchify PC\switchify-pc.exe"#
        ));
    }

    #[test]
    fn recognizes_current_and_legacy_launchers() {
        assert!(is_recognized_launcher_command(
            r#"\"C:\Program Files\Switchify PC\switchify-pc-startup.exe\""#
        ));
        assert!(is_recognized_launcher_command(
            r#"\"C:\Program Files\Switchify PC\Switchify PC Startup.exe\""#
        ));
        assert!(!is_recognized_launcher_command(
            r#"\"C:\Program Files\Other App\startup.exe\""#
        ));
    }

    #[test]
    fn disabled_startup_marker_is_preserved() {
        let marker = vec![3, 0, 0, 0, 10, 20, 30, 40, 50, 60, 70, 80];
        assert_eq!(
            registration_state(Some(marker.clone())),
            RegistrationState::Disabled(marker)
        );
        assert_eq!(registration_state(None), RegistrationState::Enabled);
        assert_eq!(
            registration_state(Some(STARTUP_APPROVED_ENABLED.to_vec())),
            RegistrationState::Enabled
        );
    }

    #[test]
    fn launcher_is_a_sibling_of_the_main_executable() {
        assert_eq!(
            launcher_for(Path::new(r"C:\Program Files\Switchify PC\switchify-pc.exe")).unwrap(),
            PathBuf::from(r"C:\Program Files\Switchify PC\switchify-pc-startup.exe")
        );
    }
}
