//! Tauri v2 desktop application wiring for WuWa Helper.

pub mod commands;
pub mod error;
pub mod state;

use std::fs;
use std::path::PathBuf;

use tauri::Manager;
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

            app.manage(AppState::new(repo, dataset));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::compute_direct_damage,
            commands::list_echoes,
            commands::upsert_echo,
            commands::delete_echo,
            commands::list_toa_floors,
            commands::optimize_echo_loadout,
            commands::toggle_overlay_window,
            commands::get_static_catalog,
            commands::list_resonator_builds,
            commands::upsert_resonator_build,
            commands::list_teams,
            commands::upsert_team,
            commands::evaluate_team_rotation_cmd,
            commands::compare_weapons_ab,
            commands::estimate_refarm_gains_cmd,
            commands::import_echoes_json,
            commands::export_inventory_json,
            commands::parse_discord_card_ocr_cmd,
        ])
        .run(tauri::generate_context!())?;

    Ok(())
}
