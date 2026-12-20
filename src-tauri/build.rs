use std::path::PathBuf;
use std::process::Command;

fn main() {
    add_command_line_tools_swift_library_path();
    // Compiled into the licence verifier; rebuild when the public issuer set changes.
    println!("cargo:rerun-if-env-changed=SWITCHIFY_LICENCE_PUBLIC_KEYS");
    println!("cargo:rerun-if-env-changed=SWITCHIFY_LICENCE_LEASE_PUBLIC_KEYS");
    println!("cargo:rerun-if-env-changed=SWITCHIFY_SUPABASE_URL");
    println!("cargo:rerun-if-env-changed=SWITCHIFY_SUPABASE_PUBLISHABLE_KEY");
    let app_manifest = tauri_build::AppManifest::new().commands(&[
        "get_app_state",
        "check_licence",
        "transfer_licence",
        "redeem_licence",
        "paste_licence",
        "remove_licence",
        "set_licence_recovery",
        "get_switches",
        "begin_switch_practice",
        "get_switch_practice",
        "end_switch_practice",
        "get_remote_switches",
        "save_remote_switches",
        "save_switches",
        "begin_switch_capture",
        "cancel_switch_capture",
        "set_switch_keyboard_entry",
        "get_point_scan",
        "configure_point_scan",
        "set_keyboard_layout",
        "check_accessibility",
        "approve_pairing",
        "reject_pairing",
        "disconnect_all",
        "set_switch_keys_released",
        "modifier_overlay_ready",
        "modifier_overlay_present",
        "forget_device",
        "save_settings",
        "set_telemetry_consent",
        "send_feedback",
        "mark_setup_shown",
        "complete_setup",
        "list_switch_profiles",
        "get_panel_actions",
        "check_panel_action",
        "list_custom_panels",
        "review_panel_export",
        "save_panel_export",
        "review_panel_import",
        "confirm_panel_import",
        "cancel_panel_transfer",
        "panel_file_pending",
        "save_custom_panel",
        "delete_custom_panel",
        "list_outside_changes",
        "get_command_line_tool",
        "set_command_line_tool",
        "list_builtin_panels",
        "save_builtin_panel",
        "reset_builtin_panel",
        "list_panel_extras",
        "save_panel_extras",
        "try_panel",
        "save_switch_profile",
        "delete_switch_profile",
        "complete_profile_exit",
        "cancel_profile_exit",
        "take_navigation_request",
        "check_for_updates",
        "download_update",
        "cancel_update_download",
        "install_update",
        "export_diagnostics",
        "get_account",
        "get_account_status",
        "request_sign_in_code",
        "verify_sign_in_code",
        "sign_in_with_google",
        "cancel_sign_in",
        "sign_out",
        "delete_account",
        "get_settings_sync",
        "sync_settings_now",
        "resolve_settings_sync",
    ]);
    let mut attributes = tauri_build::Attributes::new().app_manifest(app_manifest);
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let manifest = if std::env::var("PROFILE").as_deref() == Ok("release") {
            include_str!("windows/uiaccess.manifest")
        } else {
            include_str!("windows/default.manifest")
        };
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new().app_manifest(manifest));
    }
    tauri_build::try_build(attributes).expect("failed to run Tauri build script");
}

fn add_command_line_tools_swift_library_path() {
    let Ok(output) = Command::new("xcrun").args(["--find", "swift"]).output() else {
        return;
    };
    if !output.status.success() {
        return;
    }

    let swift = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    let Some(usr) = swift.parent().and_then(|bin| bin.parent()) else {
        return;
    };
    let libraries = usr.join("lib/swift/macosx");
    if libraries.is_dir() {
        println!("cargo:rustc-link-search=native={}", libraries.display());
    }
}
