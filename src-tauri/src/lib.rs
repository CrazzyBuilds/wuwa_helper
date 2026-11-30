//! Tauri v2 desktop application wiring for WuWa Helper.

pub mod commands;
pub mod error;
pub mod state;

use std::fs;
use std::path::PathBuf;

use tauri::{Manager, PhysicalPosition};
use wuwa_data::static_data::StaticDataset;
use wuwa_data::storage::SqliteRepository;

use crate::state::AppState;

const DATABASE_FILENAME: &str = "wuwa_helper.sqlite3";

fn resolve_static_dataset_dir(app: &tauri::App) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let mut candidates = Vec::new();
    if let Ok(resource_dir) = app.path().resource_dir() {
        candidates.push(resource_dir.join("data").join("v1"));
    }
    candidates.push(PathBuf::from("data").join("v1"));
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../data/v1"));

    for candidate in &candidates {
        if candidate.is_dir() {
            return Ok(candidate.clone());
        }
    }

    let checked = candidates
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    Err(format!("unable to locate static dataset directory (checked: {checked})").into())
}

/// Restores saved physical overlay coordinates from SQLite `app_settings` if present.
fn restore_overlay_position(app: &tauri::App, state: &AppState) {
    if let Ok((Some(x), Some(y))) = state.load_overlay_position() {
        if let Some(overlay) = app.get_webview_window("overlay") {
            let _ = overlay.set_position(PhysicalPosition::new(x, y));
        }
    }
}

/// Registers global hotkeys using persisted [`HotkeyConfig`] bindings (defaulting to
/// `F7` toggle live telemetry, `F8` toggle overlay, `F9` toggle lock/drag mode, `F10` quick Echo scan).
///
/// Failures on headless Linux CI or restricted Wayland compositors are logged and ignored so
/// application startup never crashes.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn register_global_hotkeys(app: &tauri::App) {
    use tauri::Emitter;
    use tauri_plugin_global_shortcut::{
        Builder as GlobalShortcutBuilder, GlobalShortcutExt, Shortcut, ShortcutState,
    };

    let initial_hotkeys = app
        .try_state::<AppState>()
        .and_then(|state| state.active_hotkeys().ok())
        .unwrap_or_default();

    let plugin = GlobalShortcutBuilder::new()
        .with_handler(move |app_handle, shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            let Some(state) = app_handle.try_state::<AppState>() else {
                return;
            };
            let active = state.active_hotkeys().unwrap_or_default();
            let matches_hotkey = |raw: &str| {
                raw.trim()
                    .parse::<Shortcut>()
                    .is_ok_and(|parsed| parsed == *shortcut)
            };

            if matches_hotkey(&active.toggle_run) {
                let handle = app_handle.clone();
                let _ = std::thread::Builder::new()
                    .name("wuwa-hotkey-toggle-run".to_string())
                    .spawn(move || {
                        let _ = commands::toggle_live_telemetry_from_hotkey(&handle);
                    });
            } else if matches_hotkey(&active.toggle_overlay) {
                let _ = commands::toggle_overlay_window_with_handle(state.inner(), app_handle);
            } else if matches_hotkey(&active.toggle_overlay_lock) {
                if let Ok(locked) = state.overlay_locked() {
                    let _ = commands::set_overlay_locked_with_handle(
                        state.inner(),
                        app_handle,
                        !locked,
                    );
                }
            } else if matches_hotkey(&active.scan_echo) {
                let handle = app_handle.clone();
                let _ = std::thread::Builder::new()
                    .name("wuwa-hotkey-scan-echo".to_string())
                    .spawn(move || {
                        let payload = match handle.try_state::<AppState>() {
                            Some(app_state) => {
                                match commands::scan_screen_echo_once_impl(app_state.inner()) {
                                    Ok(card) => card,
                                    Err(err) => wuwa_data::import::ParsedDiscordCard {
                                        resonator_name: None,
                                        resonator_level: None,
                                        weapon_name: None,
                                        weapon_rank: None,
                                        echoes: Vec::new(),
                                        warnings: vec![format!("{}: {}", err.code, err.message)],
                                        raw_ocr_text: None,
                                    },
                                }
                            }
                            None => wuwa_data::import::ParsedDiscordCard {
                                resonator_name: None,
                                resonator_level: None,
                                weapon_name: None,
                                weapon_rank: None,
                                echoes: Vec::new(),
                                warnings: vec![
                                    "STATE_UNAVAILABLE: application state is not registered"
                                        .to_string(),
                                ],
                                raw_ocr_text: None,
                            },
                        };
                        let _ = handle.emit_to("dashboard", "scanner://echo-detected", &payload);
                    });
            }
        })
        .build();

    if let Err(err) = app.handle().plugin(plugin) {
        eprintln!("[wuwa-helper] global shortcuts unavailable on this display server: {err}");
        return;
    }

    let (effective_hotkeys, parsed) = match commands::validate_hotkey_config(&initial_hotkeys) {
        Ok(parsed) => (initial_hotkeys, Some(parsed)),
        Err(err) => {
            eprintln!(
                "[wuwa-helper] persisted hotkeys invalid ({err}); falling back to default F7-F10"
            );
            let defaults = crate::state::HotkeyConfig::default();
            if let Some(state) = app.try_state::<AppState>() {
                let _ = state.set_active_hotkeys(defaults.clone());
            }
            let parsed_defaults = commands::validate_hotkey_config(&defaults).ok();
            (defaults, parsed_defaults)
        }
    };

    if let Some(parsed) = parsed {
        let global_shortcut = app.global_shortcut();
        for (label, shortcut) in [
            (effective_hotkeys.toggle_run.as_str(), parsed.toggle_run),
            (
                effective_hotkeys.toggle_overlay.as_str(),
                parsed.toggle_overlay,
            ),
            (
                effective_hotkeys.toggle_overlay_lock.as_str(),
                parsed.toggle_overlay_lock,
            ),
            (effective_hotkeys.scan_echo.as_str(), parsed.scan_echo),
        ] {
            if let Err(err) = global_shortcut.register(shortcut) {
                eprintln!("[wuwa-helper] failed to register global hotkey {label}: {err}");
            }
        }
    }
}

/// Builds and runs the Tauri v2 desktop application with Dashboard and Overlay windows.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    tauri::Builder::default()
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir()?;
            fs::create_dir_all(&app_data_dir)?;
            let db_path = app_data_dir.join(DATABASE_FILENAME);
            let repo = SqliteRepository::open(&db_path)?;

            let dataset_dir = resolve_static_dataset_dir(app)?;
            let dataset = StaticDataset::load_from_dir(&dataset_dir)?;

            let state = AppState::new(repo, dataset);
            if let Some(overlay) = app.get_webview_window("overlay") {
                // Exclude the overlay HUD from OS screen capture (Win32 WDA_EXCLUDEFROMCAPTURE)
                // so xcap never captures the overlay on top of Echo panels or Boss HP bars.
                let _ = overlay.set_content_protected(true);
            }
            restore_overlay_position(app, &state);
            app.manage(state);

            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            register_global_hotkeys(app);

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::compute_direct_damage,
            commands::list_echoes,
            commands::upsert_echo,
            commands::delete_echo,
            commands::triage_echo_inventory,
            commands::equip_echo_loadout,
            commands::equip_team_echo_loadouts,
            commands::list_toa_floors,
            commands::optimize_echo_loadout,
            commands::optimize_echoes_dps,
            commands::optimize_team_echoes,
            commands::advise_echo_tuning,
            commands::toggle_overlay_window,
            commands::get_overlay_state,
            commands::set_overlay_locked,
            commands::save_overlay_position,
            commands::get_overlay_settings,
            commands::update_overlay_settings,
            commands::get_static_catalog,
            commands::list_resonator_builds,
            commands::upsert_resonator_build,
            commands::delete_resonator_build,
            commands::list_teams,
            commands::upsert_team,
            commands::delete_team,
            commands::list_custom_stage_buffs,
            commands::upsert_custom_stage_buff,
            commands::delete_custom_stage_buff,
            commands::get_toa_vigor_plan,
            commands::save_toa_vigor_plan,
            commands::evaluate_team_rotation_cmd,
            commands::compare_weapons_ab,
            commands::estimate_refarm_gains_cmd,
            commands::import_echoes_json,
            commands::export_inventory_json,
            commands::export_full_profile_json,
            commands::import_full_profile_json,
            commands::parse_discord_card_ocr_cmd,
            commands::get_capture_capabilities,
            commands::list_capture_targets,
            commands::get_capture_settings,
            commands::update_capture_settings,
            commands::test_capture_diagnostics,
            commands::test_echo_capture_diagnostics,
            commands::get_keyboard_layout,
            commands::set_keyboard_layout,
            commands::list_combat_runs,
            commands::get_combat_run_report,
            commands::delete_combat_run,
            commands::analyze_combat_run_cmd,
            commands::run_demo_telemetry_simulation,
            commands::start_live_telemetry,
            commands::stop_live_telemetry,
            commands::scan_image_base64_discord_card,
            commands::scan_screen_echo_once,
            commands::start_watch_and_scan_echoes,
            commands::stop_watch_and_scan_echoes,
        ])
        .run(tauri::generate_context!())?;

    Ok(())
}
