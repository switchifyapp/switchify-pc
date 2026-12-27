//! Writes the settings defaults and ranges the backend uses to
//! `src/settings/settingsContract.json`, which the UI reads and checks, so the
//! two cannot drift apart unnoticed.
//!
//! The test fails when the checked-in file is out of date. To rewrite it, run
//! the test from the repository root with `UPDATE_SETTINGS_CONTRACT` set to
//! `1`. In a POSIX shell:
//!
//! ```text
//! UPDATE_SETTINGS_CONTRACT=1 cargo test --manifest-path src-tauri/Cargo.toml settings_contract
//! ```
//!
//! In PowerShell:
//!
//! ```text
//! $env:UPDATE_SETTINGS_CONTRACT="1"; cargo test --manifest-path src-tauri/Cargo.toml settings_contract; Remove-Item Env:UPDATE_SETTINGS_CONTRACT
//! ```

use crate::timing;

const UPDATE_VARIABLE: &str = "UPDATE_SETTINGS_CONTRACT";

fn contract_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("src")
        .join("settings")
        .join("settingsContract.json")
}

fn contract() -> String {
    let mut point_scan = serde_json::to_value(crate::point_scan::Config::default()).unwrap();
    // Written once, under `scanPreferences`.
    point_scan
        .as_object_mut()
        .unwrap()
        .remove("scanPreferences");
    let mut scan_preferences =
        serde_json::to_value(crate::scan_preferences::Preferences::default()).unwrap();
    // A scanner's own choices are all unset by default.
    for area in ["point", "menu", "keyboard", "mouse"] {
        scan_preferences.as_object_mut().unwrap().remove(area);
    }
    let contract = serde_json::json!({
        "_generated": format!(
            "Written by src-tauri/src/settings_contract.rs. Do not edit; run the test with {UPDATE_VARIABLE}=1 to rewrite it."
        ),
        "appSettings": crate::state::AppSettings::default(),
        "pointScan": point_scan,
        "scanPreferences": scan_preferences,
        "switches": crate::switches::Settings::default(),
        "feedback": {
            "maxMessageChars": crate::telemetry::MAX_FEEDBACK_MESSAGE_CHARS,
            "maxEmailChars": crate::telemetry::MAX_FEEDBACK_EMAIL_CHARS,
        },
        "ranges": {
            "dwellClickDelay": timing::DWELL_CLICK_DELAY,
            "keyRepeatInitialDelay": timing::KEY_REPEAT_INITIAL_DELAY,
            "keyRepeatInterval": timing::KEY_REPEAT_INTERVAL,
            "mouseRepeatInterval": timing::MOUSE_REPEAT_INTERVAL,
            "mouseRepeatAcceleration": timing::MOUSE_REPEAT_ACCELERATION,
            "mouseBlockInterval": timing::MOUSE_BLOCK_INTERVAL,
            "switchAccept": timing::SWITCH_ACCEPT,
            "switchIgnoreRepeat": timing::SWITCH_IGNORE_REPEAT,
            "firstItem": timing::FIRST_ITEM,
            "hidePanelAfter": timing::HIDE_PANEL_AFTER,
            "scanRate": timing::SCAN_RATE,
            "autoSelectDelay": timing::AUTO_SELECT_DELAY,
            "holdInterval": timing::HOLD_INTERVAL,
            "pointerScalePercent": timing::POINTER_SCALE_PERCENT,
        },
    });
    let mut text = serde_json::to_string_pretty(&contract).unwrap();
    text.push('\n');
    text
}

#[test]
fn the_checked_in_settings_contract_matches_the_backend() {
    let path = contract_path();
    let expected = contract();
    if std::env::var(UPDATE_VARIABLE).as_deref() == Ok("1") {
        std::fs::write(&path, &expected).unwrap();
        return;
    }
    // A Windows checkout may have turned the line endings into CRLF.
    let checked_in = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        checked_in == expected,
        "{} is out of date with the backend's settings defaults or ranges. \
         Rewrite it from the repository root with \
         `{UPDATE_VARIABLE}=1 cargo test --manifest-path src-tauri/Cargo.toml settings_contract`, \
         or in PowerShell with \
         `$env:{UPDATE_VARIABLE}=\"1\"; cargo test --manifest-path src-tauri/Cargo.toml settings_contract; Remove-Item Env:{UPDATE_VARIABLE}`, \
         then check the UI still matches with `npm test`.",
        path.display()
    );
}
