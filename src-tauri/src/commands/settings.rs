//! Overlay controls, capture target & hotkey settings, keyboard layout, and full profile backup/restore commands.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State};
use wuwa_capture::platform::{
    list_capture_targets as platform_list_capture_targets, platform_capture_capabilities,
    CaptureTargetInfo, PlatformCapabilities,
};
use wuwa_capture::roi::NormalizedRect;
use wuwa_data::storage::{
    validate_echo, validate_owned_weapon, validate_resonator_build, validate_team,
    AccountResources, OwnedWeapon, SavedResonatorBuild, SavedTeam,
};
use wuwa_domain::echo::Echo;
use wuwa_domain::telemetry::KeyboardLayout;
use wuwa_domain::toa::ToaVigorPlan;

use super::roster::{normalize_toa_vigor_plan, validate_and_normalize_stage_buff_preset};
use crate::error::IpcError;
use crate::state::{
    AppState, CaptureSettings, HotkeyConfig, OverlaySettings, RoiOverrides, RuntimeStatus,
    SavedStageBuffPreset, SETTINGS_OVERLAY_CHANGED_EVENT,
};

/// Schema version tag for full profile backup & restore JSON files.
pub const FULL_PROFILE_SCHEMA_VERSION: &str = "wuwa_helper_profile_v1";

/// Event payload emitted on `"overlay://lock-changed"` whenever the overlay lock mode changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayLockChangedPayload {
    /// `true` when the overlay ignores cursor events (click-through); `false` when draggable.
    pub locked: bool,
}

/// Snapshot of overlay visibility, click-through lock status, and physical screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OverlayStateResponse {
    /// Whether the overlay HUD window is currently visible.
    pub visible: bool,
    /// Whether the overlay window is locked (click-through).
    pub locked: bool,
    /// Saved or current physical X coordinate of the overlay window.
    pub x: Option<i32>,
    /// Saved or current physical Y coordinate of the overlay window.
    pub y: Option<i32>,
}

/// Complete portable backup of user inventory, builds, teams, and desktop settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FullProfileBackupV1 {
    /// Schema identifier (`"wuwa_helper_profile_v1"`).
    pub schema_version: String,
    /// All stored Echo inventory items.
    pub echoes: Vec<Echo>,
    /// All saved Resonator builds.
    pub resonator_builds: Vec<SavedResonatorBuild>,
    /// All saved team presets.
    pub teams: Vec<SavedTeam>,
    /// Configured physical keyboard layout (`Azerty` or `Qwerty`).
    pub keyboard_layout: KeyboardLayout,
    /// Configured capture target, HUD profile, and global hotkeys.
    pub capture_settings: CaptureSettings,
    /// Configured Overlay HUD appearance and metric visibility settings.
    pub overlay_settings: OverlaySettings,
    /// User-saved custom ToA patch stage / WhiWa token buff presets.
    #[serde(default)]
    pub custom_stage_buffs: Vec<SavedStageBuffPreset>,
    /// Persisted Tower of Adversity (ToA) Vigor planner configuration.
    #[serde(default)]
    pub toa_vigor_plan: Option<ToaVigorPlan>,
    /// All owned weapons in the account inventory.
    #[serde(default)]
    pub owned_weapons: Vec<OwnedWeapon>,
    /// Persisted account progression resources (Quick & Detailed stock).
    #[serde(default)]
    pub account_resources: Option<AccountResources>,
}

/// Summary returned after restoring a [`FullProfileBackupV1`] JSON payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FullProfileImportSummary {
    /// Number of Echoes restored into SQLite.
    pub imported_echoes: usize,
    /// Number of Resonator builds restored into SQLite.
    pub imported_builds: usize,
    /// Number of saved team presets restored into SQLite.
    pub imported_teams: usize,
    /// Number of custom patch stage / WhiWa token buff presets restored.
    #[serde(default)]
    pub imported_stage_buffs: usize,
    /// Number of owned weapons restored into SQLite.
    #[serde(default)]
    pub owned_weapons_imported: usize,
    /// Whether keyboard layout, capture settings, and overlay settings were restored.
    pub settings_restored: bool,
    /// Non-fatal operational warnings encountered after restoring data (e.g., OS hotkey rebind notice).
    pub warnings: Vec<String>,
}

/// Toggles the transparent overlay HUD window visibility while respecting its current lock mode.
pub fn toggle_overlay_window_with_handle(
    state: &AppState,
    app: &AppHandle,
) -> Result<bool, IpcError> {
    let window = app.get_webview_window("overlay").ok_or_else(|| {
        IpcError::new(
            "WINDOW_NOT_FOUND",
            "overlay webview window is not registered",
        )
    })?;

    let currently_visible = window.is_visible()?;
    if currently_visible {
        window.hide()?;
        Ok(false)
    } else {
        let locked = state.overlay_locked()?;
        let _ = window.set_content_protected(true);
        window.show()?;
        let _ = window.set_content_protected(true);
        window.set_ignore_cursor_events(locked)?;
        Ok(true)
    }
}

/// Toggles the transparent click-through overlay HUD window and returns its new visibility state.
#[tauri::command]
pub fn toggle_overlay_window(state: State<'_, AppState>, app: AppHandle) -> Result<bool, IpcError> {
    toggle_overlay_window_with_handle(state.inner(), &app)
}

/// Returns current overlay visibility, lock status, and screen coordinates.
pub fn get_overlay_state_with_handle(
    state: &AppState,
    app: &AppHandle,
) -> Result<OverlayStateResponse, IpcError> {
    let window = app.get_webview_window("overlay").ok_or_else(|| {
        IpcError::new(
            "WINDOW_NOT_FOUND",
            "overlay webview window is not registered",
        )
    })?;

    let visible = window.is_visible()?;
    let locked = state.overlay_locked()?;
    let (saved_x, saved_y) = state.load_overlay_position()?;
    let live_pos = window.outer_position().ok();
    let x = live_pos.map(|p| p.x).or(saved_x);
    let y = live_pos.map(|p| p.y).or(saved_y);

    Ok(OverlayStateResponse {
        visible,
        locked,
        x,
        y,
    })
}

/// Tauri command wrapper returning the overlay window's visibility, lock mode, and position.
#[tauri::command]
pub fn get_overlay_state(
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<OverlayStateResponse, IpcError> {
    get_overlay_state_with_handle(state.inner(), &app)
}

/// Sets the overlay click-through lock mode, notifies both windows via `"overlay://lock-changed"`,
/// and returns the updated overlay state.
pub fn set_overlay_locked_with_handle(
    state: &AppState,
    app: &AppHandle,
    locked: bool,
) -> Result<OverlayStateResponse, IpcError> {
    let window = app.get_webview_window("overlay").ok_or_else(|| {
        IpcError::new(
            "WINDOW_NOT_FOUND",
            "overlay webview window is not registered",
        )
    })?;

    let _ = window.set_content_protected(true);
    window.set_ignore_cursor_events(locked)?;
    state.set_overlay_locked(locked)?;

    let payload = OverlayLockChangedPayload { locked };
    let _ = app.emit_to("overlay", "overlay://lock-changed", payload);
    let _ = app.emit_to("dashboard", "overlay://lock-changed", payload);

    get_overlay_state_with_handle(state, app)
}

/// Tauri command wrapper for toggling overlay click-through lock vs. drag mode.
#[tauri::command]
pub fn set_overlay_locked(
    state: State<'_, AppState>,
    app: AppHandle,
    locked: bool,
) -> Result<OverlayStateResponse, IpcError> {
    set_overlay_locked_with_handle(state.inner(), &app, locked)
}

/// Pure implementation for persisting overlay window `(x, y)` coordinates in SQLite `app_settings`.
pub fn save_overlay_position_impl(state: &AppState, x: i32, y: i32) -> Result<(), IpcError> {
    state.save_overlay_position(x, y)
}

/// Tauri command wrapper for persisting overlay window `(x, y)` coordinates.
#[tauri::command]
pub fn save_overlay_position(state: State<'_, AppState>, x: i32, y: i32) -> Result<(), IpcError> {
    save_overlay_position_impl(state.inner(), x, y)
}

/// Pure implementation returning the current platform's 0-Touch capture capabilities.
#[must_use]
pub fn get_capture_capabilities_impl() -> PlatformCapabilities {
    platform_capture_capabilities()
}

/// Tauri command wrapper returning the current platform's 0-Touch capture capabilities.
#[tauri::command]
pub fn get_capture_capabilities() -> PlatformCapabilities {
    get_capture_capabilities_impl()
}

/// Pure implementation returning the current live telemetry & Watch & Scan runtime status.
pub fn get_runtime_status_impl(state: &AppState) -> Result<RuntimeStatus, IpcError> {
    Ok(RuntimeStatus {
        telemetry_running: state.is_telemetry_running()?,
        active_watch_scanner: state.active_watch_scanner()?,
        latest_overlay_snapshot: state.latest_overlay_snapshot()?,
    })
}

/// Tauri command wrapper returning the current live runtime status for frontend hydration.
#[tauri::command]
pub fn get_runtime_status(state: State<'_, AppState>) -> Result<RuntimeStatus, IpcError> {
    get_runtime_status_impl(state.inner())
}

/// Pure implementation enumerating available screen capture targets (monitors and windows).
#[must_use]
pub fn list_capture_targets_impl() -> Vec<CaptureTargetInfo> {
    platform_list_capture_targets()
}

/// Tauri command wrapper enumerating available screen capture targets (monitors and windows).
#[tauri::command]
pub fn list_capture_targets() -> Vec<CaptureTargetInfo> {
    list_capture_targets_impl()
}

/// Parsed desktop global shortcuts validated from a [`HotkeyConfig`].
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedHotkeys {
    /// Shortcut toggling live telemetry.
    pub toggle_run: tauri_plugin_global_shortcut::Shortcut,
    /// Shortcut toggling overlay visibility.
    pub toggle_overlay: tauri_plugin_global_shortcut::Shortcut,
    /// Shortcut toggling overlay lock/drag mode.
    pub toggle_overlay_lock: tauri_plugin_global_shortcut::Shortcut,
    /// Shortcut triggering one-shot Echo screen OCR scan.
    pub scan_echo: tauri_plugin_global_shortcut::Shortcut,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn parse_single_shortcut(
    field: &str,
    raw: &str,
) -> Result<tauri_plugin_global_shortcut::Shortcut, IpcError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(IpcError::new(
            "INVALID_SHORTCUT",
            format!("global shortcut for '{field}' must not be empty"),
        ));
    }
    trimmed
        .parse::<tauri_plugin_global_shortcut::Shortcut>()
        .map_err(|err| {
            IpcError::new(
                "INVALID_SHORTCUT",
                format!("invalid global shortcut '{trimmed}' for '{field}': {err}"),
            )
        })
}

/// Validates all 4 configured global shortcut strings and rejects duplicate bindings.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn validate_hotkey_config(config: &HotkeyConfig) -> Result<ParsedHotkeys, IpcError> {
    let toggle_run = parse_single_shortcut("toggle_run", &config.toggle_run)?;
    let toggle_overlay = parse_single_shortcut("toggle_overlay", &config.toggle_overlay)?;
    let toggle_overlay_lock =
        parse_single_shortcut("toggle_overlay_lock", &config.toggle_overlay_lock)?;
    let scan_echo = parse_single_shortcut("scan_echo", &config.scan_echo)?;

    let entries = [
        ("toggle_run", config.toggle_run.trim(), toggle_run),
        (
            "toggle_overlay",
            config.toggle_overlay.trim(),
            toggle_overlay,
        ),
        (
            "toggle_overlay_lock",
            config.toggle_overlay_lock.trim(),
            toggle_overlay_lock,
        ),
        ("scan_echo", config.scan_echo.trim(), scan_echo),
    ];

    let mut seen: HashMap<u32, &str> = HashMap::with_capacity(entries.len());
    for (field, label, shortcut) in entries {
        if let Some(prev_field) = seen.insert(shortcut.id(), field) {
            return Err(IpcError::new(
                "INVALID_SHORTCUT",
                format!(
                    "duplicate global shortcut '{label}' assigned to both '{prev_field}' and '{field}'"
                ),
            ));
        }
    }

    Ok(ParsedHotkeys {
        toggle_run,
        toggle_overlay,
        toggle_overlay_lock,
        scan_echo,
    })
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn restore_previous_hotkeys(
    app: &AppHandle,
    global_shortcut: &tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>,
) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Ok(prev) = state.active_hotkeys() else {
        return;
    };
    let Ok(prev_parsed) = validate_hotkey_config(&prev) else {
        return;
    };
    for prev_sc in [
        prev_parsed.toggle_run,
        prev_parsed.toggle_overlay,
        prev_parsed.toggle_overlay_lock,
        prev_parsed.scan_echo,
    ] {
        let _ = global_shortcut.register(prev_sc);
    }
}

/// Validates and dynamically re-registers all 4 global shortcuts via `tauri-plugin-global-shortcut`.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn apply_global_hotkeys(app: &AppHandle, config: &HotkeyConfig) -> Result<(), IpcError> {
    let parsed = validate_hotkey_config(config)?;

    let Some(global_shortcut) =
        app.try_state::<tauri_plugin_global_shortcut::GlobalShortcut<tauri::Wry>>()
    else {
        return Ok(());
    };

    global_shortcut.unregister_all().map_err(|err| {
        IpcError::new(
            "INVALID_SHORTCUT",
            format!("failed to unregister previous global shortcuts: {err}"),
        )
    })?;

    let bindings = [
        ("toggle_run", config.toggle_run.trim(), parsed.toggle_run),
        (
            "toggle_overlay",
            config.toggle_overlay.trim(),
            parsed.toggle_overlay,
        ),
        (
            "toggle_overlay_lock",
            config.toggle_overlay_lock.trim(),
            parsed.toggle_overlay_lock,
        ),
        ("scan_echo", config.scan_echo.trim(), parsed.scan_echo),
    ];

    for (field, label, shortcut) in bindings {
        if let Err(err) = global_shortcut.register(shortcut) {
            let _ = global_shortcut.unregister_all();
            restore_previous_hotkeys(app, global_shortcut.inner());
            return Err(IpcError::new(
                "INVALID_SHORTCUT",
                format!("failed to register global shortcut '{label}' for '{field}': {err}"),
            ));
        }
    }

    Ok(())
}

fn validate_and_normalize_roi_override(
    label: &str,
    rect: Option<NormalizedRect>,
) -> Result<Option<NormalizedRect>, IpcError> {
    let Some(rect) = rect else {
        return Ok(None);
    };
    if !rect.x.is_finite() || !rect.y.is_finite() || !rect.w.is_finite() || !rect.h.is_finite() {
        return Err(IpcError::invalid_input(format!(
            "ROI override '{label}' coordinates must be finite numbers"
        )));
    }
    if !(0.0..1.0).contains(&rect.x) || !(0.0..1.0).contains(&rect.y) {
        return Err(IpcError::invalid_input(format!(
            "ROI override '{label}' origin (x={}, y={}) must be in [0.0, 1.0)",
            rect.x, rect.y
        )));
    }
    if !(0.01..=1.0).contains(&rect.w) || !(0.01..=1.0).contains(&rect.h) {
        return Err(IpcError::invalid_input(format!(
            "ROI override '{label}' size (w={}, h={}) must be in [0.01, 1.0]",
            rect.w, rect.h
        )));
    }
    let w = if rect.x + rect.w > 1.0 {
        1.0 - rect.x
    } else {
        rect.w
    };
    let h = if rect.y + rect.h > 1.0 {
        1.0 - rect.y
    } else {
        rect.h
    };
    if w < 0.01 || h < 0.01 {
        return Err(IpcError::invalid_input(format!(
            "ROI override '{label}' extends past frame bounds (x={}, y={}, w={}, h={})",
            rect.x, rect.y, rect.w, rect.h
        )));
    }
    Ok(Some(NormalizedRect {
        x: rect.x,
        y: rect.y,
        w,
        h,
    }))
}

fn validate_and_normalize_capture_settings(
    settings: CaptureSettings,
) -> Result<CaptureSettings, IpcError> {
    let raw_target = settings.capture_target.trim();
    let capture_target = if raw_target.is_empty() || raw_target.eq_ignore_ascii_case("auto") {
        "auto".to_string()
    } else if let Some(id_str) = raw_target.strip_prefix("window:") {
        let id = id_str.trim().parse::<u32>().map_err(|_| {
            IpcError::new(
                "INVALID_INPUT",
                format!("invalid capture_target '{raw_target}' (expected 'window:<u32>')"),
            )
        })?;
        format!("window:{id}")
    } else if let Some(id_str) = raw_target.strip_prefix("monitor:") {
        let id = id_str.trim().parse::<u32>().map_err(|_| {
            IpcError::new(
                "INVALID_INPUT",
                format!("invalid capture_target '{raw_target}' (expected 'monitor:<u32>')"),
            )
        })?;
        format!("monitor:{id}")
    } else {
        return Err(IpcError::new(
            "INVALID_INPUT",
            format!(
                "unsupported capture_target '{raw_target}' (expected 'auto', 'window:<id>', or 'monitor:<id>')"
            ),
        ));
    };

    let raw_profile = settings.hud_profile.trim();
    let hud_profile = match raw_profile {
        "16:9" => "16:9".to_string(),
        "21:9" => "21:9".to_string(),
        _ => {
            return Err(IpcError::new(
                "INVALID_INPUT",
                format!("unsupported hud_profile '{raw_profile}' (expected '16:9' or '21:9')"),
            ));
        }
    };

    let hotkeys = HotkeyConfig {
        toggle_run: settings.hotkeys.toggle_run.trim().to_string(),
        toggle_overlay: settings.hotkeys.toggle_overlay.trim().to_string(),
        toggle_overlay_lock: settings.hotkeys.toggle_overlay_lock.trim().to_string(),
        scan_echo: settings.hotkeys.scan_echo.trim().to_string(),
    };

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = validate_hotkey_config(&hotkeys)?;
    }

    let roi_overrides = RoiOverrides {
        stage_timer: validate_and_normalize_roi_override(
            "stage_timer",
            settings.roi_overrides.stage_timer,
        )?,
        echo_details_panel: validate_and_normalize_roi_override(
            "echo_details_panel",
            settings.roi_overrides.echo_details_panel,
        )?,
        resonator_panel: validate_and_normalize_roi_override(
            "resonator_panel",
            settings.roi_overrides.resonator_panel,
        )?,
        whiwa_score: validate_and_normalize_roi_override(
            "whiwa_score",
            settings.roi_overrides.whiwa_score,
        )?,
    };

    let rover_nickname = match settings.rover_nickname {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > 48 {
                return Err(IpcError::new(
                    "INVALID_INPUT",
                    "rover_nickname must be at most 48 characters",
                ));
            } else {
                Some(trimmed.to_string())
            }
        }
        None => None,
    };

    Ok(CaptureSettings {
        capture_target,
        hud_profile,
        hotkeys,
        roi_overrides,
        rover_nickname,
    })
}

/// Pure implementation returning persisted capture target, HUD profile, and hotkey settings.
pub fn get_capture_settings_impl(state: &AppState) -> Result<CaptureSettings, IpcError> {
    state.load_capture_settings()
}

/// Tauri command wrapper returning persisted capture target, HUD profile, and hotkey settings.
#[tauri::command]
pub fn get_capture_settings(state: State<'_, AppState>) -> Result<CaptureSettings, IpcError> {
    get_capture_settings_impl(state.inner())
}

/// Pure testable implementation validating and persisting [`CaptureSettings`] in SQLite.
pub fn update_capture_settings_impl(
    state: &AppState,
    settings: CaptureSettings,
) -> Result<CaptureSettings, IpcError> {
    let normalized = validate_and_normalize_capture_settings(settings)?;
    state.save_capture_settings(&normalized)?;
    Ok(normalized)
}

/// Tauri command wrapper validating, dynamically applying global hotkeys, persisting
/// [`CaptureSettings`] in SQLite, and broadcasting `"settings://hotkeys-changed"`.
#[tauri::command]
pub fn update_capture_settings(
    state: State<'_, AppState>,
    app: AppHandle,
    settings: CaptureSettings,
) -> Result<CaptureSettings, IpcError> {
    let normalized = validate_and_normalize_capture_settings(settings)?;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    apply_global_hotkeys(&app, &normalized.hotkeys)?;

    state.save_capture_settings(&normalized)?;
    let _ = app.emit_to(
        "dashboard",
        "settings://hotkeys-changed",
        &normalized.hotkeys,
    );
    let _ = app.emit_to("overlay", "settings://hotkeys-changed", &normalized.hotkeys);
    Ok(normalized)
}

/// Validates [`OverlaySettings`] fields (`opacity` must be finite and within `0.45..=1.0`,
/// `scale` must be finite and within `0.75..=1.35`, and `hud_mode` must be one of `"auto"`,
/// `"toa"`, `"whiwa"`, or `"scan"`).
pub fn validate_overlay_settings(settings: &OverlaySettings) -> Result<(), IpcError> {
    if !settings.opacity.is_finite() || !(0.45..=1.0).contains(&settings.opacity) {
        return Err(IpcError::invalid_input(format!(
            "overlay opacity must be finite and in 0.45..=1.0 (got {})",
            settings.opacity
        )));
    }
    if !settings.scale.is_finite() || !(0.75..=1.35).contains(&settings.scale) {
        return Err(IpcError::invalid_input(format!(
            "overlay scale must be finite and in 0.75..=1.35 (got {})",
            settings.scale
        )));
    }
    let normalized_mode = settings.hud_mode.trim().to_ascii_lowercase();
    if !matches!(normalized_mode.as_str(), "auto" | "toa" | "whiwa" | "scan") {
        return Err(IpcError::invalid_input(format!(
            "unsupported overlay hud_mode '{}' (expected 'auto', 'toa', 'whiwa', or 'scan')",
            settings.hud_mode
        )));
    }
    Ok(())
}

/// Pure implementation returning persisted [`OverlaySettings`].
pub fn get_overlay_settings_impl(state: &AppState) -> Result<OverlaySettings, IpcError> {
    state.load_overlay_settings()
}

/// Tauri command wrapper returning persisted [`OverlaySettings`].
#[tauri::command]
pub fn get_overlay_settings(state: State<'_, AppState>) -> Result<OverlaySettings, IpcError> {
    get_overlay_settings_impl(state.inner())
}

/// Pure testable implementation validating and persisting [`OverlaySettings`] in SQLite.
pub fn update_overlay_settings_impl(
    state: &AppState,
    mut settings: OverlaySettings,
) -> Result<OverlaySettings, IpcError> {
    validate_overlay_settings(&settings)?;
    settings.hud_mode = crate::state::normalize_overlay_hud_mode(&settings.hud_mode);
    state.save_overlay_settings(&settings)?;
    Ok(settings)
}

/// Tauri command wrapper validating, persisting [`OverlaySettings`] in SQLite,
/// and broadcasting [`SETTINGS_OVERLAY_CHANGED_EVENT`] to `"dashboard"` and `"overlay"`.
#[tauri::command]
pub fn update_overlay_settings(
    state: State<'_, AppState>,
    app: AppHandle,
    settings: OverlaySettings,
) -> Result<OverlaySettings, IpcError> {
    let saved = update_overlay_settings_impl(state.inner(), settings)?;
    let _ = app.emit_to("dashboard", SETTINGS_OVERLAY_CHANGED_EVENT, &saved);
    let _ = app.emit_to("overlay", SETTINGS_OVERLAY_CHANGED_EVENT, &saved);
    Ok(saved)
}

/// Pure implementation returning the persisted keyboard layout (`Azerty` by default).
pub fn get_keyboard_layout_impl(state: &AppState) -> Result<KeyboardLayout, IpcError> {
    state.load_keyboard_layout()
}

/// Tauri command wrapper returning the persisted physical keyboard layout.
#[tauri::command]
pub fn get_keyboard_layout(state: State<'_, AppState>) -> Result<KeyboardLayout, IpcError> {
    get_keyboard_layout_impl(state.inner())
}

/// Pure implementation persisting the user's physical keyboard layout (`Azerty` or `Qwerty`).
pub fn set_keyboard_layout_impl(
    state: &AppState,
    layout: KeyboardLayout,
) -> Result<KeyboardLayout, IpcError> {
    state.save_keyboard_layout(layout)?;
    Ok(layout)
}

/// Tauri command wrapper persisting the user's physical keyboard layout (`Azerty` or `Qwerty`).
#[tauri::command]
pub fn set_keyboard_layout(
    state: State<'_, AppState>,
    layout: KeyboardLayout,
) -> Result<KeyboardLayout, IpcError> {
    set_keyboard_layout_impl(state.inner(), layout)
}

/// Pure implementation for exporting the complete user profile (Echoes, Builds, Teams, and settings)
/// as pretty-printed `wuwa_helper_profile_v1` JSON.
pub fn export_full_profile_json_impl(state: &AppState) -> Result<String, IpcError> {
    let (echoes, resonator_builds, teams, owned_weapons, account_resources) = {
        let repo = state.lock_repo()?;
        let echoes = repo.list_echoes()?;
        let resonator_builds = repo.list_resonator_builds()?;
        let teams = repo.list_teams()?;
        let owned_weapons = repo.list_owned_weapons()?;
        let account_resources = repo.get_account_resources()?;
        (
            echoes,
            resonator_builds,
            teams,
            owned_weapons,
            account_resources,
        )
    };

    let keyboard_layout = state.load_keyboard_layout()?;
    let capture_settings = state.load_capture_settings()?;
    let overlay_settings = state.load_overlay_settings()?;
    let custom_stage_buffs = state.load_custom_stage_buffs()?;
    let toa_vigor_plan = state.load_toa_vigor_plan()?;

    let backup = FullProfileBackupV1 {
        schema_version: FULL_PROFILE_SCHEMA_VERSION.to_string(),
        echoes,
        resonator_builds,
        teams,
        keyboard_layout,
        capture_settings,
        overlay_settings,
        custom_stage_buffs,
        toa_vigor_plan: Some(toa_vigor_plan),
        owned_weapons,
        account_resources: Some(account_resources),
    };

    serde_json::to_string_pretty(&backup).map_err(|err| {
        IpcError::new(
            "SERIALIZATION_ERROR",
            format!("failed to serialize full profile backup: {err}"),
        )
    })
}

/// Tauri command wrapper for exporting the complete user profile backup JSON.
#[tauri::command]
pub fn export_full_profile_json(state: State<'_, AppState>) -> Result<String, IpcError> {
    export_full_profile_json_impl(state.inner())
}

fn import_full_profile_json_core(
    state: &AppState,
    json_payload: &str,
) -> Result<(FullProfileImportSummary, CaptureSettings, OverlaySettings), IpcError> {
    let backup: FullProfileBackupV1 = serde_json::from_str(json_payload).map_err(|err| {
        IpcError::invalid_input(format!("invalid full profile JSON payload: {err}"))
    })?;

    if backup.schema_version != FULL_PROFILE_SCHEMA_VERSION {
        return Err(IpcError::invalid_input(format!(
            "unsupported profile schema_version '{}' (expected '{FULL_PROFILE_SCHEMA_VERSION}')",
            backup.schema_version
        )));
    }

    // Validate all settings and entities strictly BEFORE mutating SQLite or AppState.
    let normalized_capture = validate_and_normalize_capture_settings(backup.capture_settings)?;
    validate_overlay_settings(&backup.overlay_settings)?;

    let mut normalized_stage_buffs = Vec::with_capacity(backup.custom_stage_buffs.len());
    for preset in backup.custom_stage_buffs {
        normalized_stage_buffs.push(validate_and_normalize_stage_buff_preset(preset)?);
    }

    for echo in &backup.echoes {
        validate_echo(echo)?;
    }
    for build in &backup.resonator_builds {
        validate_resonator_build(build)?;
    }
    for team in &backup.teams {
        validate_team(team)?;
    }
    for weapon in &backup.owned_weapons {
        validate_owned_weapon(weapon)?;
    }

    {
        let mut repo = state.lock_repo()?;
        repo.upsert_echoes_batch(&backup.echoes)?;
        for build in &backup.resonator_builds {
            repo.upsert_resonator_build(build)?;
        }
        for team in &backup.teams {
            repo.upsert_team(team)?;
        }
        for weapon in &backup.owned_weapons {
            let _ = repo.upsert_owned_weapon(weapon)?;
        }
        if let Some(ref resources) = backup.account_resources {
            let _ = repo.save_account_resources(resources)?;
        }
    }

    if !normalized_stage_buffs.is_empty() {
        state.modify_custom_stage_buffs(|merged_stage_buffs| {
            for preset in &normalized_stage_buffs {
                if let Some(existing) = merged_stage_buffs
                    .iter_mut()
                    .find(|item| item.id == preset.id)
                {
                    *existing = preset.clone();
                } else {
                    merged_stage_buffs.push(preset.clone());
                }
            }
            (true, ())
        })?;
    }

    state.save_keyboard_layout(backup.keyboard_layout)?;
    state.save_capture_settings(&normalized_capture)?;
    state.save_overlay_settings(&backup.overlay_settings)?;
    if let Some(plan) = backup.toa_vigor_plan {
        let normalized_plan = normalize_toa_vigor_plan(plan);
        state.save_toa_vigor_plan(&normalized_plan)?;
    }

    let summary = FullProfileImportSummary {
        imported_echoes: backup.echoes.len(),
        imported_builds: backup.resonator_builds.len(),
        imported_teams: backup.teams.len(),
        imported_stage_buffs: normalized_stage_buffs.len(),
        owned_weapons_imported: backup.owned_weapons.len(),
        settings_restored: true,
        warnings: Vec::new(),
    };

    Ok((summary, normalized_capture, backup.overlay_settings))
}

/// Pure testable implementation for validating and restoring a complete `wuwa_helper_profile_v1` backup.
pub fn import_full_profile_json_impl(
    state: &AppState,
    json_payload: &str,
) -> Result<FullProfileImportSummary, IpcError> {
    let (summary, _, _) = import_full_profile_json_core(state, json_payload)?;
    Ok(summary)
}

/// Tauri command wrapper for importing a complete `wuwa_helper_profile_v1` backup JSON,
/// safely re-registering global hotkeys and broadcasting settings updates.
#[tauri::command(rename_all = "snake_case")]
pub fn import_full_profile_json(
    state: State<'_, AppState>,
    app: AppHandle,
    json_payload: String,
) -> Result<FullProfileImportSummary, IpcError> {
    let (mut summary, capture_settings, overlay_settings) =
        import_full_profile_json_core(state.inner(), &json_payload)?;

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    if let Err(err) = apply_global_hotkeys(&app, &capture_settings.hotkeys) {
        summary.warnings.push(format!(
            "Global hotkeys were saved but could not be re-registered immediately: {}",
            err.message
        ));
    }

    let _ = app.emit_to(
        "dashboard",
        "settings://hotkeys-changed",
        &capture_settings.hotkeys,
    );
    let _ = app.emit_to(
        "overlay",
        "settings://hotkeys-changed",
        &capture_settings.hotkeys,
    );
    let _ = app.emit_to(
        "dashboard",
        SETTINGS_OVERLAY_CHANGED_EVENT,
        &overlay_settings,
    );
    let _ = app.emit_to("overlay", SETTINGS_OVERLAY_CHANGED_EVENT, &overlay_settings);

    Ok(summary)
}
