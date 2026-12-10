//! Opt-in local visual asset pack discovery and safe base64 image loading commands.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::error::IpcError;
use crate::state::AppState;

/// Supported local visual asset category subdirectories.
pub const LOCAL_ASSETS_CATEGORIES: [&str; 4] = ["resonators", "weapons", "echoes", "sonatas"];

/// Supported image file extensions for local asset packs (checked case-insensitively).
const ALLOWED_IMAGE_EXTENSIONS: [&str; 4] = ["png", "webp", "jpg", "jpeg"];

/// Hard upper bound on directory entries inspected per scan so selecting a broad path never hangs.
pub const MAX_LOCAL_ASSETS_SCAN_FILES: usize = 2_000;

/// Hard upper bound on any single local asset icon file size (`512 KiB`).
pub const MAX_LOCAL_ASSET_BYTES: u64 = 512 * 1024;

/// Maximum allowed length for a single `asset_id` stem.
const MAX_ASSET_ID_LEN: usize = 128;

/// Per-category count of discovered local visual assets.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalAssetsCounts {
    /// Number of discovered Resonator portrait assets in `<dir>/resonators/`.
    pub resonators: usize,
    /// Number of discovered Weapon icon assets in `<dir>/weapons/`.
    pub weapons: usize,
    /// Number of discovered Echo icon assets in `<dir>/echoes/`.
    pub echoes: usize,
    /// Number of discovered Sonata emblem assets in `<dir>/sonatas/`.
    pub sonatas: usize,
}

/// Snapshot of the user's configured opt-in local visual asset pack directory.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalAssetsStatus {
    /// Configured local asset pack directory path, or `None` when disabled.
    pub dir: Option<String>,
    /// Whether the configured directory currently exists on disk.
    pub exists: bool,
    /// Number of discovered image assets per category.
    pub counts: LocalAssetsCounts,
    /// Sorted normalized asset keys (e.g., `"resonators/phrolova"`, `"weapons/lethean_elegy"`).
    pub available_keys: Vec<String>,
}

fn is_valid_category(category: &str) -> bool {
    LOCAL_ASSETS_CATEGORIES.contains(&category)
}

fn is_valid_asset_id(asset_id: &str) -> bool {
    !asset_id.is_empty()
        && asset_id.len() <= MAX_ASSET_ID_LEN
        && asset_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn mime_for_extension(ext: &str) -> Option<&'static str> {
    match ext.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        _ => None,
    }
}

fn scan_local_assets_dir(dir: &Path) -> (bool, LocalAssetsCounts, Vec<String>) {
    if !dir.is_dir() {
        return (false, LocalAssetsCounts::default(), Vec::new());
    }

    let mut counts = LocalAssetsCounts::default();
    let mut available_keys = Vec::new();
    let mut visited_entries: usize = 0;

    for category in LOCAL_ASSETS_CATEGORIES {
        if visited_entries >= MAX_LOCAL_ASSETS_SCAN_FILES {
            break;
        }
        let category_dir = dir.join(category);
        let Ok(entries) = fs::read_dir(&category_dir) else {
            continue;
        };

        let mut seen_stems: HashSet<String> = HashSet::new();
        for entry_res in entries {
            if visited_entries >= MAX_LOCAL_ASSETS_SCAN_FILES {
                break;
            }
            visited_entries += 1;

            let Ok(entry) = entry_res else {
                continue;
            };
            let path = entry.path();
            let Some(ext_str) = path.extension().and_then(|ext| ext.to_str()) else {
                continue;
            };
            if mime_for_extension(ext_str).is_none() {
                continue;
            }
            let Some(stem_str) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if !is_valid_asset_id(stem_str) {
                continue;
            }
            if !path.is_file() {
                continue;
            }

            let normalized_stem = stem_str.to_ascii_lowercase();
            if !seen_stems.insert(normalized_stem.clone()) {
                continue;
            }

            match category {
                "resonators" => counts.resonators += 1,
                "weapons" => counts.weapons += 1,
                "echoes" => counts.echoes += 1,
                "sonatas" => counts.sonatas += 1,
                _ => {}
            }
            available_keys.push(format!("{category}/{normalized_stem}"));
        }
    }

    available_keys.sort();
    (true, counts, available_keys)
}

fn find_asset_file(category_dir: &Path, asset_id: &str) -> Option<(PathBuf, &'static str)> {
    let lower_id = asset_id.to_ascii_lowercase();
    let stems: &[&str] = if lower_id == asset_id {
        &[asset_id]
    } else {
        &[asset_id, lower_id.as_str()]
    };

    for stem in stems {
        for ext in ALLOWED_IMAGE_EXTENSIONS {
            let candidate = category_dir.join(format!("{stem}.{ext}"));
            if candidate.is_file() {
                if let Some(mime) = mime_for_extension(ext) {
                    return Some((candidate, mime));
                }
            }
        }
    }

    // Fallback case-insensitive match within the category directory (for uppercase filenames on Linux).
    let entries = fs::read_dir(category_dir).ok()?;
    for entry_res in entries.take(MAX_LOCAL_ASSETS_SCAN_FILES) {
        let Ok(entry) = entry_res else {
            continue;
        };
        let path = entry.path();
        let Some(ext_str) = path.extension().and_then(|ext| ext.to_str()) else {
            continue;
        };
        let Some(mime) = mime_for_extension(ext_str) else {
            continue;
        };
        let Some(stem_str) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if stem_str.eq_ignore_ascii_case(asset_id) && path.is_file() {
            return Some((path, mime));
        }
    }

    None
}

/// Pure implementation returning the current opt-in local asset pack status and discovered keys.
pub fn get_local_assets_status_impl(state: &AppState) -> Result<LocalAssetsStatus, IpcError> {
    let dir = state.load_local_assets_dir()?;
    let Some(path_str) = dir else {
        return Ok(LocalAssetsStatus::default());
    };

    let (exists, counts, available_keys) = scan_local_assets_dir(Path::new(&path_str));
    Ok(LocalAssetsStatus {
        dir: Some(path_str),
        exists,
        counts,
        available_keys,
    })
}

/// Tauri command wrapper returning the opt-in local visual asset pack status.
#[tauri::command]
pub fn get_local_assets_status(state: State<'_, AppState>) -> Result<LocalAssetsStatus, IpcError> {
    get_local_assets_status_impl(state.inner())
}

/// Pure implementation validating and persisting (or clearing) the opt-in local asset pack directory.
pub fn set_local_assets_dir_impl(
    state: &AppState,
    dir: Option<String>,
) -> Result<LocalAssetsStatus, IpcError> {
    match dir {
        None => {
            state.save_local_assets_dir(None)?;
        }
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                state.save_local_assets_dir(None)?;
            } else {
                let candidate = Path::new(trimmed);
                if !candidate.is_dir() {
                    return Err(IpcError::invalid_input(format!(
                        "local assets directory does not exist or is not a directory: '{trimmed}'"
                    )));
                }
                state.save_local_assets_dir(Some(trimmed))?;
            }
        }
    }

    get_local_assets_status_impl(state)
}

/// Tauri command wrapper validating and persisting (or clearing) the local asset pack directory.
#[tauri::command]
pub fn set_local_assets_dir(
    state: State<'_, AppState>,
    dir: Option<String>,
) -> Result<LocalAssetsStatus, IpcError> {
    set_local_assets_dir_impl(state.inner(), dir)
}

/// Pure implementation safely reading a single local visual asset as a `data:image/*;base64,...` URL.
pub fn read_local_asset_data_url_impl(
    state: &AppState,
    category: &str,
    asset_id: &str,
) -> Result<Option<String>, IpcError> {
    if !is_valid_category(category) {
        return Err(IpcError::invalid_input(format!(
            "unsupported local asset category '{category}' (expected one of: resonators, weapons, echoes, sonatas)"
        )));
    }
    if !is_valid_asset_id(asset_id) {
        return Err(IpcError::invalid_input(format!(
            "invalid local asset id '{asset_id}' (only ASCII letters, digits, '_' and '-' are allowed)"
        )));
    }

    let Some(base_dir) = state.load_local_assets_dir()? else {
        return Ok(None);
    };

    let category_dir = Path::new(&base_dir).join(category);
    if !category_dir.is_dir() {
        return Ok(None);
    }

    let Some((file_path, mime)) = find_asset_file(&category_dir, asset_id) else {
        return Ok(None);
    };

    let metadata = fs::metadata(&file_path).map_err(|err| {
        IpcError::new(
            "LOCAL_ASSET_IO_ERROR",
            format!("failed to inspect local asset '{category}/{asset_id}': {err}"),
        )
    })?;
    if !metadata.is_file() {
        return Ok(None);
    }
    if metadata.len() > MAX_LOCAL_ASSET_BYTES {
        return Err(IpcError::invalid_input(format!(
            "local asset '{category}/{asset_id}' exceeds maximum allowed size of {} KiB ({} bytes)",
            MAX_LOCAL_ASSET_BYTES / 1024,
            metadata.len()
        )));
    }

    let bytes = fs::read(&file_path).map_err(|err| {
        IpcError::new(
            "LOCAL_ASSET_IO_ERROR",
            format!("failed to read local asset '{category}/{asset_id}': {err}"),
        )
    })?;
    if bytes.len() as u64 > MAX_LOCAL_ASSET_BYTES {
        return Err(IpcError::invalid_input(format!(
            "local asset '{category}/{asset_id}' exceeds maximum allowed size of {} KiB ({} bytes)",
            MAX_LOCAL_ASSET_BYTES / 1024,
            bytes.len()
        )));
    }

    let encoded = BASE64_STANDARD.encode(&bytes);
    Ok(Some(format!("data:{mime};base64,{encoded}")))
}

/// Tauri command wrapper reading a validated local asset image as a base64 data URL.
#[tauri::command(rename_all = "snake_case")]
pub fn read_local_asset_data_url(
    state: State<'_, AppState>,
    category: String,
    asset_id: String,
) -> Result<Option<String>, IpcError> {
    read_local_asset_data_url_impl(state.inner(), &category, &asset_id)
}
