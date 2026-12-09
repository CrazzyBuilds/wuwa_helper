//! Combat telemetry models, offline run analyzer ("Build vs Skill" diagnostic engine),
//! and streaming [`LiveOverlayTracker`] for real-time HUD overlays.
//!
//! All types and algorithms in this module are pure, deterministic, and side-effect free:
//! they consume normalized [`FrameTelemetrySample`] snapshots and [`InputEvent`] logs
//! without performing any OS capture, OCR, or I/O.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// Minimum frame confidence required for a telemetry sample to be trusted.
const MIN_CONFIDENT_SAMPLE: f64 = 0.5;

/// Trailing window duration (seconds) used for rolling DPS calculations.
const ROLLING_WINDOW_SECS: f64 = 5.0;

/// Minimum interval (seconds) between returns to slot 1 to count as a full rotation cycle.
/// Shorter returns are treated as quickswap micro-blips.
const MIN_ROTATION_RETURN_SECS: f64 = 8.0;

/// Minimum interval (seconds) for a 2-slot return to slot 1 (without visiting all 3 team slots)
/// to count as a full rotation reset in [`LiveOverlayTracker`].
const MIN_TWO_SLOT_ROTATION_RETURN_SECS: f64 = 14.0;

/// Gap threshold (seconds) between consecutive offensive inputs considered combat downtime.
const DOWNTIME_GAP_THRESHOLD_SECS: f64 = 1.5;

/// Multiplier over `target_rotation_secs` above which `RotationTooLong` is emitted.
const ROTATION_TOO_LONG_MULTIPLIER: f64 = 1.12;

/// Fraction of total run duration above which `ExcessiveDowntime` is emitted.
const EXCESSIVE_DOWNTIME_SHARE: f64 = 0.15;

/// Minimum dodge count required before evaluating the dodge-to-offense ratio.
const MIN_DODGES_FOR_FINDING: u32 = 5;

/// Dodge-to-offensive-input ratio above which `ExcessiveDodging` is emitted.
const EXCESSIVE_DODGE_RATIO: f64 = 0.25;

/// Maximum recommended field-time percentage for support slots (2 and 3).
const SUPPORT_FIELD_TIME_LIMIT_PCT: f64 = 38.0;

/// Multiplier over `target_rotation_secs` for consecutive Liberation gaps that signals
/// a potential Energy Regen deficit.
const ER_DEFICIT_LIBERATION_MULTIPLIER: f64 = 1.35;

/// Boss HP remaining threshold (`<= 0.5%`) treated as a kill / cleared fight.
const BOSS_CLEARED_HP_PCT: f64 = 0.5;

/// Minimum Concerto gauge percentage required on swap to trigger an Outro buff countdown.
const OUTRO_CONCERTO_THRESHOLD_PCT: f64 = 90.0;

/// Default Outro buff duration in seconds when none (or an invalid duration) is configured.
const DEFAULT_OUTRO_BUFF_SECS: f64 = 14.0;

/// Default target rotation duration in seconds for [`LiveOverlayConfig`].
const DEFAULT_TARGET_ROTATION_SECS: f64 = 25.0;

/// Milliseconds after a `Swap` input during which a stale visual `active_slot` frame
/// showing the outgoing character is ignored before visual samples regain authority.
const SWAP_VISUAL_SETTLE_MS: u64 = 300;

/// Maximum duration (ms) of an isolated 1-sample visual slot blip (`A -> B -> A`) suppressed
/// during offline visual-only field-time reconstruction.
const VISUAL_SLOT_BLIP_MAX_MS: u64 = 400;

/// Rolling window size for live boss HP median smoothing and anti-glitch filtering.
const BOSS_HP_MEDIAN_WINDOW: usize = 3;

/// Maximum single-frame boss HP drop (%) accepted immediately before 3-sample median confirmation.
const BOSS_HP_MAX_SINGLE_STEP_DROP_PCT: f64 = 25.0;

/// Minimum inter-sample gap (ms) before offline timeline analysis relaxes single-step downward
/// boss HP drop clamping for sparse synthetic/replay timelines.
const BOSS_HP_SPARSE_DT_MS: u64 = 5_000;

/// Consecutive upward frames required before [`smooth_boss_hp_sample`] accepts a boss HP
/// increase (blocks 1-2 frame VFX flashes and small upward jitter while allowing Wave 2 spawns).
const BOSS_HP_UPWARD_CONFIRM_STREAK: u8 = 4;

/// Maximum lookback window (ms) before a team swap to evaluate the outgoing Concerto percentage.
const CONCERTO_SWAP_LOOKBACK_MS: u64 = 1_500;

/// Minimum interval (ms) between distinct swap inputs for Concerto Outro evaluation
/// (suppresses rapid double-tap swap spam).
const CONCERTO_SWAP_SPAM_DEBOUNCE_MS: u64 = 250;

/// Inter-frame interval (ms) at or below which live visual-only slot changes require 2
/// consecutive agreeing frames to prevent 1-frame VFX/cutscene slot blips.
const VISUAL_SLOT_DEBOUNCE_MAX_DT_MS: u64 = 500;

/// Visual confidence threshold below which live visual-only slot changes always require 2
/// consecutive agreeing frames.
const VISUAL_SLOT_DEBOUNCE_CONFIDENCE: f64 = 0.85;

/// Cooldown (ms) after any `Swap` input before high-confidence visual slot frames can override
/// the active slot once swap inputs have been observed.
const SWAP_AUTHORITATIVE_VISUAL_COOLDOWN_MS: u64 = 1_500;

/// Consecutive agreeing visual frames required to override `active_slot` once `Swap` inputs
/// have been observed.
const SWAP_AUTHORITATIVE_VISUAL_STREAK: u8 = 3;

/// Small floating-point tolerance for boundary comparisons.
const FLOAT_EPSILON: f64 = 1e-9;

/// Minimum upward jump in stage countdown timer (seconds) that signals a run reset / retry.
const AUTO_RUN_TIMER_RESET_JUMP_SECS: f64 = 5.0;

/// Consecutive mutually consistent upward timer frames required to trigger `ResetPreviousAndWaiting`.
const AUTO_RUN_UPWARD_RESET_STREAK: u8 = 3;

/// Consecutive valid downward timer ticks required in `Waiting` to transition into `Running`.
const AUTO_RUN_WAITING_DOWNWARD_STREAK: u8 = 2;

/// Consecutive consistent upward timer frames required in `Waiting` to raise the baseline anchor.
const AUTO_RUN_WAITING_UPWARD_LATCH_STREAK: u8 = 3;

/// Maximum duration (ms) a pending `Waiting` downward tick is retained across identical readings.
const AUTO_RUN_WAITING_DOWNWARD_STALE_MS: u64 = 1_500;

/// Countdown timer value (`<= 0.05s`) treated as stage timer expiration.
const AUTO_RUN_TIMER_EXPIRED_THRESHOLD_SECS: f64 = 0.05;

/// Consecutive frames at `<= 0.05s` required to complete a run on timer expiration.
const AUTO_RUN_TIMER_EXPIRED_STREAK_COMPLETE: u8 = 3;

/// Minimum span (ms) across `>= 2` frames at `<= 0.05s` that also completes a run on timer expiration.
const AUTO_RUN_TIMER_EXPIRED_SPAN_MS: u64 = 500;

/// Minimum upward jump in boss HP percentage that signals a run reset / retry (only when no
/// timer OCR is available in ToA mode).
const AUTO_RUN_HP_RESET_JUMP_PCT: f64 = 40.0;

/// Consecutive frames of `>= 40%` boss HP jump required when no timer OCR is available in ToA.
const AUTO_RUN_HP_RESET_STREAK: u8 = 3;

/// Minimum countdown timer drop (seconds) from `Waiting` to transition into `Running`.
const AUTO_RUN_START_TIMER_DROP_SECS: f64 = 0.02;

/// Minimum countdown timer drop (seconds) from `Paused` to transition back into `Running`.
const AUTO_RUN_RESUME_TIMER_DROP_SECS: f64 = 0.02;

/// Minimum per-tick countdown decrement (seconds) indicating the stage timer is still actively
/// ticking down (blocks premature Wave 1 -> Wave 2 `zero_hp_streak` completion in ToA).
const AUTO_RUN_ACTIVE_TIMER_DECREMENT_SECS: f64 = 0.05;

/// Continuous duration (ms) a missing timer is tolerated during `Waiting` before clearing
/// the baseline `last_timer_secs` (prevents 1-frame OCR blinks from blocking Auto-Start).
const AUTO_RUN_WAITING_TIMER_MISSING_MS: u64 = 1_500;

/// Continuous duration (ms) a missing timer triggers Auto-Stop (`Completed`) in `Running` phase.
const AUTO_RUN_TIMER_MISSING_COMPLETE_MS: u64 = 4_000;

/// Maximum continuous duration (ms) `whiwa_hud_visible` keeps a WhiWa run alive without a
/// timer reading during VFX occlusion (prevents runs from locking open infinitely on end screens).
const WHIWA_TIMER_MISSING_MAX_GRACE_MS: u64 = 8_000;

/// Minimum consecutive missing-timer frames required for normal Auto-Stop (`Completed`).
const AUTO_RUN_TIMER_MISSING_STREAK_COMPLETE: u8 = 4;

/// Continuous duration (ms) a missing timer triggers Auto-Stop (`Completed`) when the Escape /
/// Leave modal is visible or was recently seen.
const AUTO_RUN_MODAL_MISSING_COMPLETE_MS: u64 = 2_500;

/// Minimum consecutive missing-timer frames required for Leave/Abandon modal Auto-Stop (`Completed`).
const AUTO_RUN_MODAL_MISSING_STREAK_COMPLETE: u8 = 3;

/// Recency window (ms) after seeing the Escape/Leave modal during which Leave/Abandon fast stop applies.
const AUTO_RUN_MODAL_RECENT_WINDOW_MS: u64 = 10_000;

/// Consecutive frames at `<= 0.5%` boss HP (with timer stopped/missing) required to trigger
/// Boss-Killed Auto-Stop (`Completed`) in ToA mode.
const AUTO_RUN_ZERO_HP_STREAK_COMPLETE: u8 = 3;

/// Consecutive frames at `<= 0.5%` boss HP required to complete a ToA run when no timer OCR
/// has ever been available.
const AUTO_RUN_ZERO_HP_NO_TIMER_STREAK_COMPLETE: u8 = 8;

/// Minimum elapsed span (ms) at `<= 0.5%` boss HP required to complete a ToA run when no timer
/// OCR has ever been available.
const AUTO_RUN_ZERO_HP_NO_TIMER_SPAN_MS: u64 = 800;

/// Minimum observed boss HP percentage (`> 5.0%`) required before a `<= 0.5%` boss HP streak
/// can trigger Boss-Killed Auto-Stop (prevents dark sky/water on mob-wave arenas from falsely
/// ending a run).
const AUTO_RUN_ACTIVE_BOSS_HP_THRESHOLD_PCT: f64 = 5.0;

/// Maximum number of chronological input entries persisted in [`InputActionSummary::action_log`].
const MAX_RECORDED_INPUT_LOG_ENTRIES: usize = 200;

/// Default Whimpering Wastes Grade `S` target score (single half).
const DEFAULT_WHIWA_TARGET_S_SCORE: u32 = 2_250;

/// Default Whimpering Wastes Grade `SS` target score (single half).
const DEFAULT_WHIWA_TARGET_SS_SCORE: u32 = 2_750;

/// Default Whimpering Wastes Grade `SSS` target score (single half).
const DEFAULT_WHIWA_TARGET_SSS_SCORE: u32 = 3_250;

/// Default Whimpering Wastes stage time limit in seconds when unspecified.
const DEFAULT_WHIWA_STAGE_SECS: u32 = 120;

/// Maximum instantaneous WhiWa score jump accepted immediately without 3-frame monotonic quorum.
const WHIWA_MAX_UNCONFIRMED_JUMP: u32 = 400;

/// Consecutive monotonically non-decreasing frames required to confirm a WhiWa score jump
/// exceeding [`WHIWA_MAX_UNCONFIRMED_JUMP`].
const WHIWA_QUORUM_FRAMES: u8 = 3;

/// Maximum spread (pts) allowed between the 1st and 3rd frames of a WhiWa score quorum.
const WHIWA_QUORUM_MAX_SPREAD: u32 = 500;

/// Minimum WhiWa run duration (seconds) required before extrapolating `projected_score` for
/// `SkillIssueClearable` verdicts.
const WHIWA_MIN_PROJECTION_DURATION_SECS: f64 = 15.0;

/// Maximum plausible WhiWa score accepted from telemetry samples (filters 6-digit damage hits).
const WHIWA_MAX_PLAUSIBLE_SCORE: u32 = 50_000;

/// Minimum inter-sample gap (ms) before offline analysis scales the single-step WhiWa jump
/// allowance for sparse synthetic/replay timelines.
const WHIWA_SPARSE_DT_MS: u64 = 5_000;

/// Additional WhiWa points/second allowance when offline samples are spaced > 5 seconds apart.
const WHIWA_SPARSE_MAX_PTS_PER_SEC: u64 = 100;

/// Trailing window duration (seconds) used for Whimpering Wastes rolling points/sec pace.
const WHIWA_ROLLING_WINDOW_SECS: f64 = 10.0;

/// Physical keyboard layout used to map Echo skill polling without colliding with movement keys.
///
/// On AZERTY keyboards, `A` activates the Echo skill while `Q` is strafe-left.
/// On QWERTY keyboards, `Q` activates the Echo skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum KeyboardLayout {
    /// French/Belgian AZERTY layout (`A` = Echo, `E` = Skill, `R` = Liberation).
    #[default]
    Azerty,
    /// Standard QWERTY layout (`Q` = Echo, `E` = Skill, `R` = Liberation).
    Qwerty,
}

/// Current lifecycle phase of the automatic endgame run state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AutoRunPhase {
    /// Armed and watching for an actively decrementing stage countdown timer.
    #[default]
    Waiting,
    /// Actively recording combat telemetry samples and inputs.
    Running,
    /// Combat clock frozen (pause/leave modal visible or stage timer halted).
    Paused,
}

/// State transition emitted by [`AutoRunController::update`] on each sampled frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutoRunTransition {
    /// No phase change occurred on this frame.
    None,
    /// Transitioned from [`AutoRunPhase::Waiting`] to [`AutoRunPhase::Running`].
    Started,
    /// Transitioned from [`AutoRunPhase::Running`] to [`AutoRunPhase::Paused`].
    Paused,
    /// Transitioned from [`AutoRunPhase::Paused`] to [`AutoRunPhase::Running`].
    Resumed,
    /// Detected a stage retry/reset (timer or boss HP jumped back up); finalize previous attempt
    /// and return to [`AutoRunPhase::Waiting`].
    ResetPreviousAndWaiting,
    /// Detected a run completion (boss HP reached `<= 0.5%` or stage timer disappeared); finalize
    /// run and return to [`AutoRunPhase::Waiting`].
    Completed,
}

/// Pure deterministic state machine driving Auto-Start, continuous real-WuWa recording,
/// Auto-Reset, and anti-flaky Auto-Stop for Tower of Adversity and Whimpering Wastes live sessions.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AutoRunController {
    /// Current lifecycle phase.
    pub phase: AutoRunPhase,
    /// Last observed finite stage countdown timer value in seconds.
    pub last_timer_secs: Option<f64>,
    /// Timestamp (ms) of the last validated stage countdown timer observation.
    #[serde(default)]
    pub last_timer_ts_ms: Option<u64>,
    /// Timestamp (ms) when `last_timer_secs` was first observed unchanged.
    pub timer_stuck_since_ms: Option<u64>,
    /// Timestamp (ms) when the stage countdown timer first disappeared during a run.
    pub timer_missing_since_ms: Option<u64>,
    /// Count of consecutive missing-timer frames during `Running` (anti-flaky OCR blink guard).
    #[serde(default)]
    pub missing_timer_streak: u8,
    /// Timestamp (ms) when a WhiWa run's timer first disappeared while `whiwa_hud_visible` was true.
    #[serde(default)]
    pub whiwa_timer_missing_since_ms: Option<u64>,
    /// Count of consecutive missing-timer frames during capped WhiWa HUD VFX grace.
    #[serde(default)]
    pub whiwa_missing_timer_streak: u8,
    /// Last timestamp (ms) when the Escape / Leave confirmation modal was observed during `Running`.
    #[serde(default)]
    pub last_pause_modal_ms: Option<u64>,
    /// Last observed finite boss HP percentage (`0.0..=100.0`).
    pub last_boss_hp_pct: Option<f64>,
    /// Whether an active boss HP bar (`> 5.0%`) was observed for the current run attempt.
    /// Prevents dark mob-wave arenas with false `0.0%` readings from triggering Boss-Killed stop.
    #[serde(default)]
    pub saw_active_boss_hp: bool,
    /// Count of consecutive frames with `boss_hp_pct <= 0.5`.
    pub zero_hp_streak: u8,
    /// Timestamp (ms) when the current `zero_hp_streak` began.
    #[serde(default)]
    pub zero_hp_first_ts_ms: Option<u64>,
    /// Timestamp (ms) when the current pause interval began.
    pub paused_started_ms: Option<u64>,
    /// Total accumulated pause duration (ms) excised from the active combat clock.
    pub accumulated_pause_ms: u64,
    /// Count of consecutive valid downward timer ticks observed during `Waiting`.
    #[serde(default)]
    pub waiting_downward_streak: u8,
    /// Pending downward timer cursor during `Waiting` (requires 2 consecutive ticks to Start).
    #[serde(default)]
    pub waiting_downward_secs: Option<f64>,
    /// Timestamp (ms) of `waiting_downward_secs`.
    #[serde(default)]
    pub waiting_downward_ts_ms: Option<u64>,
    /// Unconfirmed upward timer candidate during `Waiting` (prevents 1-frame upward latch).
    #[serde(default)]
    pub waiting_upward_candidate: Option<f64>,
    /// Consecutive agreeing upward frames during `Waiting`.
    #[serde(default)]
    pub waiting_upward_streak: u8,
    /// Consecutive mutually consistent upward timer jump frames during `Running`/`Paused`.
    #[serde(default)]
    pub upward_reset_streak: u8,
    /// First timestamp (ms) of the current upward timer reset quorum.
    #[serde(default)]
    pub upward_reset_first_ts_ms: Option<u64>,
    /// Latest timer reading in the current upward timer reset quorum.
    #[serde(default)]
    pub upward_reset_anchor: Option<f64>,
    /// Timestamp (ms) of `upward_reset_anchor`.
    #[serde(default)]
    pub upward_reset_last_ts_ms: Option<u64>,
    /// Pending steep downward timer plunge held for 2-frame trajectory confirmation.
    #[serde(default)]
    pub pending_downward_timer: Option<f64>,
    /// Timestamp (ms) of `pending_downward_timer`.
    #[serde(default)]
    pub pending_downward_ts_ms: Option<u64>,
    /// Consecutive frames with countdown timer `<= 0.05s` during `Running`.
    #[serde(default)]
    pub timer_expired_streak: u8,
    /// First timestamp (ms) when countdown timer reached `<= 0.05s` during `Running`.
    #[serde(default)]
    pub timer_expired_first_ts_ms: Option<u64>,
    /// Consecutive frames with boss HP jump `>= 40%` when no timer OCR is available (ToA only).
    #[serde(default)]
    pub hp_reset_streak: u8,
    /// Timestamp (ms) of the last active combat tick with valid telemetry (preserved across
    /// `Completed` so callers can trim the post-fight missing-timer tail).
    #[serde(default)]
    pub last_active_combat_ts_ms: Option<u64>,
}

impl AutoRunController {
    /// Creates a new [`AutoRunController`] starting in [`AutoRunPhase::Waiting`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            phase: AutoRunPhase::Waiting,
            last_timer_secs: None,
            last_timer_ts_ms: None,
            timer_stuck_since_ms: None,
            timer_missing_since_ms: None,
            missing_timer_streak: 0,
            whiwa_timer_missing_since_ms: None,
            whiwa_missing_timer_streak: 0,
            last_pause_modal_ms: None,
            last_boss_hp_pct: None,
            saw_active_boss_hp: false,
            zero_hp_streak: 0,
            zero_hp_first_ts_ms: None,
            paused_started_ms: None,
            accumulated_pause_ms: 0,
            waiting_downward_streak: 0,
            waiting_downward_secs: None,
            waiting_downward_ts_ms: None,
            waiting_upward_candidate: None,
            waiting_upward_streak: 0,
            upward_reset_streak: 0,
            upward_reset_first_ts_ms: None,
            upward_reset_anchor: None,
            upward_reset_last_ts_ms: None,
            pending_downward_timer: None,
            pending_downward_ts_ms: None,
            timer_expired_streak: 0,
            timer_expired_first_ts_ms: None,
            hp_reset_streak: 0,
            last_active_combat_ts_ms: None,
        }
    }

    /// Returns the current [`AutoRunPhase`].
    #[must_use]
    pub const fn phase(&self) -> AutoRunPhase {
        self.phase
    }

    /// Returns the timestamp (ms) of the last active combat frame with valid telemetry.
    ///
    /// Preserved across [`AutoRunTransition::Completed`] so callers can trim the trailing
    /// missing-timer window (`+2.5s..+8.0s`) from recorded samples and inputs.
    #[must_use]
    pub const fn last_active_combat_ts_ms(&self) -> Option<u64> {
        self.last_active_combat_ts_ms
    }

    /// Returns the timestamp (ms) when the stage countdown timer first went missing in the
    /// current run, if currently missing.
    #[must_use]
    pub const fn timer_missing_since_ms(&self) -> Option<u64> {
        self.timer_missing_since_ms
    }

    /// Returns `raw_timestamp_ms` with accumulated pause durations subtracted so paused
    /// wall-clock time is cleanly excluded from combat duration, DPS, and downtime metrics.
    #[must_use]
    pub const fn active_timestamp_ms(&self, raw_timestamp_ms: u64) -> u64 {
        raw_timestamp_ms.saturating_sub(self.accumulated_pause_ms)
    }

    /// Advances the auto-run state machine with the latest frame observations (ToA defaults).
    pub fn update(
        &mut self,
        timestamp_ms: u64,
        timer_secs: Option<f64>,
        boss_hp_pct: Option<f64>,
        pause_modal_visible: bool,
    ) -> AutoRunTransition {
        self.update_for_mode(
            timestamp_ms,
            timer_secs,
            boss_hp_pct,
            pause_modal_visible,
            false,
            EndgameMode::Toa,
        )
    }

    /// Advances the auto-run state machine with the latest frame observations, additionally
    /// keeping active Whimpering Wastes runs alive (up to `8_000ms`) when `whiwa_hud_visible`
    /// is `true` and combat VFX temporarily obscures the countdown timer.
    pub fn update_with_whiwa(
        &mut self,
        timestamp_ms: u64,
        timer_secs: Option<f64>,
        boss_hp_pct: Option<f64>,
        pause_modal_visible: bool,
        whiwa_hud_visible: bool,
    ) -> AutoRunTransition {
        let mode = if whiwa_hud_visible {
            EndgameMode::WhiWa
        } else {
            EndgameMode::Toa
        };
        self.update_for_mode(
            timestamp_ms,
            timer_secs,
            boss_hp_pct,
            pause_modal_visible,
            whiwa_hud_visible,
            mode,
        )
    }

    /// Mode-aware auto-run state machine with monotonic `-1.0 s/s` timer velocity filtering,
    /// multi-frame quorum reset/start confirmation, multi-wave ToA boss HP protection,
    /// WhiWa elite-kill protection, and capped missing-timer grace.
    pub fn update_for_mode(
        &mut self,
        timestamp_ms: u64,
        timer_secs: Option<f64>,
        boss_hp_pct: Option<f64>,
        pause_modal_visible: bool,
        whiwa_hud_visible: bool,
        mode: EndgameMode,
    ) -> AutoRunTransition {
        let timer_secs = timer_secs.filter(|t| t.is_finite() && *t >= 0.0);
        let boss_hp_pct = boss_hp_pct
            .filter(|hp| hp.is_finite())
            .map(|hp| hp.clamp(0.0, 100.0));

        // Reset detection with multi-frame quorum takes priority whenever a run is active or paused.
        if matches!(self.phase, AutoRunPhase::Running | AutoRunPhase::Paused) {
            if let (Some(prev), Some(curr)) = (self.last_timer_secs, timer_secs) {
                if curr - prev + FLOAT_EPSILON >= AUTO_RUN_TIMER_RESET_JUMP_SECS {
                    self.pending_downward_timer = None;
                    self.pending_downward_ts_ms = None;
                    self.timer_expired_streak = 0;
                    self.timer_expired_first_ts_ms = None;
                    self.hp_reset_streak = 0;

                    let is_consistent_upward = if self.upward_reset_streak > 0 {
                        let prev_up = self.upward_reset_anchor.unwrap_or(curr);
                        let dt_up = self.upward_reset_last_ts_ms.map_or(0.0, |u_ts| {
                            timestamp_ms.saturating_sub(u_ts) as f64 / 1000.0
                        });
                        curr <= prev_up + 0.5 + FLOAT_EPSILON
                            && curr >= prev_up - (dt_up + 1.0) - FLOAT_EPSILON
                    } else {
                        false
                    };

                    if is_consistent_upward {
                        self.upward_reset_streak = self.upward_reset_streak.saturating_add(1);
                        self.upward_reset_anchor = Some(curr);
                        self.upward_reset_last_ts_ms = Some(timestamp_ms);
                    } else {
                        self.upward_reset_streak = 1;
                        self.upward_reset_first_ts_ms = Some(timestamp_ms);
                        self.upward_reset_anchor = Some(curr);
                        self.upward_reset_last_ts_ms = Some(timestamp_ms);
                    }

                    if self.upward_reset_streak >= AUTO_RUN_UPWARD_RESET_STREAK {
                        self.reset_internal();
                        self.last_timer_secs = Some(curr);
                        self.last_timer_ts_ms = Some(timestamp_ms);
                        self.last_boss_hp_pct = boss_hp_pct;
                        return AutoRunTransition::ResetPreviousAndWaiting;
                    }
                    // Unconfirmed upward OCR spike (frames 1..2): ignore without mutating baseline.
                    return AutoRunTransition::None;
                }
            }
            self.upward_reset_streak = 0;
            self.upward_reset_first_ts_ms = None;
            self.upward_reset_anchor = None;
            self.upward_reset_last_ts_ms = None;

            // Boss HP upward reset is strictly ToA-only AND forbidden whenever timer OCR is present
            // (multi-wave ToA spawns Wave 2 at 100% HP while the stage timer keeps ticking down).
            let timer_present_non_upward =
                timer_secs.is_some_and(|t| self.last_timer_secs.is_none_or(|prev| t <= prev + 0.5));
            let hp_jumped_up = mode == EndgameMode::Toa
                && timer_secs.is_none()
                && !timer_present_non_upward
                && self.saw_active_boss_hp
                && match (self.last_boss_hp_pct, boss_hp_pct) {
                    (Some(prev), Some(curr)) => {
                        curr - prev + FLOAT_EPSILON >= AUTO_RUN_HP_RESET_JUMP_PCT
                    }
                    _ => false,
                };

            if hp_jumped_up {
                self.hp_reset_streak = self.hp_reset_streak.saturating_add(1);
                if self.hp_reset_streak >= AUTO_RUN_HP_RESET_STREAK {
                    self.reset_internal();
                    self.last_timer_secs = timer_secs;
                    self.last_timer_ts_ms = None;
                    self.last_boss_hp_pct = boss_hp_pct;
                    return AutoRunTransition::ResetPreviousAndWaiting;
                }
            } else {
                self.hp_reset_streak = 0;
            }
        }

        match self.phase {
            AutoRunPhase::Waiting => {
                if let Some(hp) = boss_hp_pct {
                    self.last_boss_hp_pct = Some(hp);
                }
                if pause_modal_visible {
                    return AutoRunTransition::None;
                }

                if let Some(t) = timer_secs {
                    self.timer_missing_since_ms = None;
                    match self.last_timer_secs {
                        None => {
                            self.last_timer_secs = Some(t);
                            self.last_timer_ts_ms = Some(timestamp_ms);
                            self.waiting_downward_streak = 0;
                            self.waiting_downward_secs = None;
                            self.waiting_downward_ts_ms = None;
                            self.waiting_upward_candidate = None;
                            self.waiting_upward_streak = 0;
                        }
                        Some(anchor) => {
                            let (ref_timer, ref_ts) = if self.waiting_downward_streak > 0 {
                                (
                                    self.waiting_downward_secs.unwrap_or(anchor),
                                    self.waiting_downward_ts_ms.unwrap_or_else(|| {
                                        self.last_timer_ts_ms.unwrap_or(timestamp_ms)
                                    }),
                                )
                            } else {
                                (anchor, self.last_timer_ts_ms.unwrap_or(timestamp_ms))
                            };
                            let dt = timestamp_ms.saturating_sub(ref_ts) as f64 / 1000.0;
                            let drop = ref_timer - t;

                            if drop + FLOAT_EPSILON >= AUTO_RUN_START_TIMER_DROP_SECS {
                                self.waiting_upward_candidate = None;
                                self.waiting_upward_streak = 0;

                                let is_integer_tick = (ref_timer - ref_timer.round()).abs() < 1e-6
                                    && (t - t.round()).abs() < 1e-6;
                                let max_drop =
                                    if self.waiting_downward_streak == 0 && is_integer_tick {
                                        dt + 1.05
                                    } else {
                                        dt + 0.75
                                    };

                                if drop <= max_drop + FLOAT_EPSILON {
                                    self.waiting_downward_streak =
                                        self.waiting_downward_streak.saturating_add(1);
                                    self.waiting_downward_secs = Some(t);
                                    self.waiting_downward_ts_ms = Some(timestamp_ms);

                                    if self.waiting_downward_streak
                                        >= AUTO_RUN_WAITING_DOWNWARD_STREAK
                                    {
                                        self.phase = AutoRunPhase::Running;
                                        self.last_timer_secs = Some(t);
                                        self.last_timer_ts_ms = Some(timestamp_ms);
                                        self.timer_stuck_since_ms = Some(timestamp_ms);
                                        self.timer_missing_since_ms = None;
                                        self.missing_timer_streak = 0;
                                        self.whiwa_timer_missing_since_ms = None;
                                        self.whiwa_missing_timer_streak = 0;
                                        self.last_pause_modal_ms = None;
                                        self.saw_active_boss_hp =
                                            boss_hp_pct.is_some_and(|hp| {
                                                hp > AUTO_RUN_ACTIVE_BOSS_HP_THRESHOLD_PCT
                                            }) || self.last_boss_hp_pct.is_some_and(|hp| {
                                                hp > AUTO_RUN_ACTIVE_BOSS_HP_THRESHOLD_PCT
                                            });
                                        self.zero_hp_streak = 0;
                                        self.zero_hp_first_ts_ms = None;
                                        self.paused_started_ms = None;
                                        self.accumulated_pause_ms = 0;
                                        self.waiting_downward_streak = 0;
                                        self.waiting_downward_secs = None;
                                        self.waiting_downward_ts_ms = None;
                                        self.waiting_upward_candidate = None;
                                        self.waiting_upward_streak = 0;
                                        self.upward_reset_streak = 0;
                                        self.upward_reset_first_ts_ms = None;
                                        self.upward_reset_anchor = None;
                                        self.upward_reset_last_ts_ms = None;
                                        self.pending_downward_timer = None;
                                        self.pending_downward_ts_ms = None;
                                        self.timer_expired_streak = 0;
                                        self.timer_expired_first_ts_ms = None;
                                        self.hp_reset_streak = 0;
                                        self.last_active_combat_ts_ms = Some(timestamp_ms);
                                        return AutoRunTransition::Started;
                                    }
                                } else {
                                    // Implausibly steep downward plunge in Waiting: reject without latching.
                                    self.waiting_downward_streak = 0;
                                    self.waiting_downward_secs = None;
                                    self.waiting_downward_ts_ms = None;
                                }
                            } else if t > anchor + FLOAT_EPSILON {
                                // Never latch an unconfirmed single-frame upward spike in Waiting.
                                self.waiting_downward_streak = 0;
                                self.waiting_downward_secs = None;
                                self.waiting_downward_ts_ms = None;
                                if self
                                    .waiting_upward_candidate
                                    .is_some_and(|cand| (t - cand).abs() <= 1.0 + FLOAT_EPSILON)
                                {
                                    self.waiting_upward_streak =
                                        self.waiting_upward_streak.saturating_add(1);
                                    self.waiting_upward_candidate = Some(t);
                                } else {
                                    self.waiting_upward_candidate = Some(t);
                                    self.waiting_upward_streak = 1;
                                }
                                if self.waiting_upward_streak
                                    >= AUTO_RUN_WAITING_UPWARD_LATCH_STREAK
                                {
                                    self.last_timer_secs = Some(t);
                                    self.last_timer_ts_ms = Some(timestamp_ms);
                                    self.waiting_upward_candidate = None;
                                    self.waiting_upward_streak = 0;
                                }
                            } else {
                                self.waiting_upward_candidate = None;
                                self.waiting_upward_streak = 0;
                                if self.waiting_downward_streak > 0 {
                                    if t > ref_timer + FLOAT_EPSILON {
                                        // Rebounded back up toward static anchor (e.g. 1-frame downward glitch).
                                        self.waiting_downward_streak = 0;
                                        self.waiting_downward_secs = None;
                                        self.waiting_downward_ts_ms = None;
                                        self.last_timer_ts_ms = Some(timestamp_ms);
                                    } else if timestamp_ms.saturating_sub(ref_ts)
                                        > AUTO_RUN_WAITING_DOWNWARD_STALE_MS
                                    {
                                        // Held static too long after 1 downward step: rebase anchor.
                                        self.last_timer_secs = Some(t);
                                        self.last_timer_ts_ms = Some(timestamp_ms);
                                        self.waiting_downward_streak = 0;
                                        self.waiting_downward_secs = None;
                                        self.waiting_downward_ts_ms = None;
                                    }
                                } else {
                                    self.last_timer_ts_ms = Some(timestamp_ms);
                                }
                            }
                        }
                    }
                } else if self.last_timer_secs.is_some() {
                    let missing_since = *self.timer_missing_since_ms.get_or_insert(timestamp_ms);
                    if timestamp_ms.saturating_sub(missing_since)
                        >= AUTO_RUN_WAITING_TIMER_MISSING_MS
                    {
                        self.last_timer_secs = None;
                        self.last_timer_ts_ms = None;
                        self.timer_missing_since_ms = None;
                        self.waiting_downward_streak = 0;
                        self.waiting_downward_secs = None;
                        self.waiting_downward_ts_ms = None;
                        self.waiting_upward_candidate = None;
                        self.waiting_upward_streak = 0;
                    }
                }

                AutoRunTransition::None
            }
            AutoRunPhase::Running => {
                // Real WuWa rule: ToA/WhiWa countdown keeps ticking even when Escape (Leave/Restart)
                // modal is open. Never pause or excise wall-clock time; only remember modal recency
                // to speed up Leave/Abandon stop detection once the timer disappears.
                if pause_modal_visible {
                    self.last_pause_modal_ms = Some(timestamp_ms);
                }

                // Evaluate whether the countdown timer actively ticked down on this frame
                // BEFORE updating `last_timer_secs` (blocks premature Wave 1 -> Wave 2 ToA stops).
                let timer_decremented_this_tick = match (self.last_timer_secs, timer_secs) {
                    (Some(prev), Some(t)) => {
                        let dt = self.last_timer_ts_ms.map_or(0.0, |prev_ts| {
                            timestamp_ms.saturating_sub(prev_ts) as f64 / 1000.0
                        });
                        let expected = (prev - dt).max(0.0);
                        let is_plunge = t < expected - (1.5 + 0.2 * dt) - FLOAT_EPSILON;
                        !is_plunge
                            && (prev - t + FLOAT_EPSILON >= AUTO_RUN_ACTIVE_TIMER_DECREMENT_SECS)
                    }
                    _ => false,
                };

                if mode == EndgameMode::WhiWa {
                    // WhiWa runs are strictly timer-driven; killing an elite mob can NEVER end a run.
                    self.zero_hp_streak = 0;
                    self.zero_hp_first_ts_ms = None;
                    if let Some(hp) = boss_hp_pct {
                        self.last_boss_hp_pct = Some(hp);
                    }
                } else if let Some(hp) = boss_hp_pct {
                    if self.hp_reset_streak == 0 {
                        self.last_boss_hp_pct = Some(hp);
                    }
                    if hp > AUTO_RUN_ACTIVE_BOSS_HP_THRESHOLD_PCT {
                        self.saw_active_boss_hp = true;
                    }
                    if hp <= BOSS_CLEARED_HP_PCT + FLOAT_EPSILON {
                        if self.saw_active_boss_hp && !timer_decremented_this_tick {
                            self.zero_hp_streak = self.zero_hp_streak.saturating_add(1);
                            let first_ts = *self.zero_hp_first_ts_ms.get_or_insert(timestamp_ms);
                            let zero_hp_complete = if self.last_timer_secs.is_some() {
                                self.zero_hp_streak >= AUTO_RUN_ZERO_HP_STREAK_COMPLETE
                            } else {
                                self.zero_hp_streak >= AUTO_RUN_ZERO_HP_NO_TIMER_STREAK_COMPLETE
                                    || (self.zero_hp_streak >= 2
                                        && timestamp_ms.saturating_sub(first_ts)
                                            >= AUTO_RUN_ZERO_HP_NO_TIMER_SPAN_MS)
                            };
                            if zero_hp_complete {
                                self.last_active_combat_ts_ms = Some(timestamp_ms);
                                self.reset_internal();
                                return AutoRunTransition::Completed;
                            }
                        } else {
                            self.zero_hp_streak = 0;
                            self.zero_hp_first_ts_ms = None;
                        }
                    } else {
                        self.zero_hp_streak = 0;
                        self.zero_hp_first_ts_ms = None;
                    }
                } else {
                    self.zero_hp_streak = 0;
                    self.zero_hp_first_ts_ms = None;
                }

                match timer_secs {
                    Some(t) => {
                        self.timer_missing_since_ms = None;
                        self.missing_timer_streak = 0;
                        self.whiwa_timer_missing_since_ms = None;
                        self.whiwa_missing_timer_streak = 0;

                        // Deterministic timer expiration (`<= 0.05s`) completion trigger.
                        if t <= AUTO_RUN_TIMER_EXPIRED_THRESHOLD_SECS + FLOAT_EPSILON {
                            self.timer_expired_streak = self.timer_expired_streak.saturating_add(1);
                            let first_ts =
                                *self.timer_expired_first_ts_ms.get_or_insert(timestamp_ms);
                            let expired_span = timestamp_ms.saturating_sub(first_ts);
                            if self.timer_expired_streak >= AUTO_RUN_TIMER_EXPIRED_STREAK_COMPLETE
                                || (self.timer_expired_streak >= 2
                                    && expired_span >= AUTO_RUN_TIMER_EXPIRED_SPAN_MS)
                            {
                                self.last_active_combat_ts_ms = Some(first_ts);
                                self.reset_internal();
                                return AutoRunTransition::Completed;
                            }
                        } else {
                            self.timer_expired_streak = 0;
                            self.timer_expired_first_ts_ms = None;
                        }

                        match self.last_timer_secs {
                            Some(prev) => {
                                let dt = self.last_timer_ts_ms.map_or(0.0, |prev_ts| {
                                    timestamp_ms.saturating_sub(prev_ts) as f64 / 1000.0
                                });
                                let expected = (prev - dt).max(0.0);
                                let is_plunge = t < expected - (1.5 + 0.2 * dt) - FLOAT_EPSILON;

                                if is_plunge {
                                    // Hold steep downward plunge for 2-frame trajectory confirmation.
                                    let confirmed = match (
                                        self.pending_downward_timer,
                                        self.pending_downward_ts_ms,
                                    ) {
                                        (Some(pending), Some(pending_ts)) => {
                                            let dt_p = timestamp_ms.saturating_sub(pending_ts)
                                                as f64
                                                / 1000.0;
                                            let exp_p = (pending - dt_p).max(0.0);
                                            t <= pending + 0.5 + FLOAT_EPSILON
                                                && t >= exp_p - (1.5 + 0.2 * dt_p) - FLOAT_EPSILON
                                        }
                                        _ => false,
                                    };
                                    if confirmed {
                                        self.last_timer_secs = Some(t);
                                        self.last_timer_ts_ms = Some(timestamp_ms);
                                        self.timer_stuck_since_ms = Some(timestamp_ms);
                                        self.last_active_combat_ts_ms = Some(timestamp_ms);
                                        self.pending_downward_timer = None;
                                        self.pending_downward_ts_ms = None;
                                    } else {
                                        self.pending_downward_timer = Some(t);
                                        self.pending_downward_ts_ms = Some(timestamp_ms);
                                    }
                                } else if t < prev - FLOAT_EPSILON {
                                    self.pending_downward_timer = None;
                                    self.pending_downward_ts_ms = None;
                                    self.last_timer_secs = Some(t);
                                    self.last_timer_ts_ms = Some(timestamp_ms);
                                    self.timer_stuck_since_ms = Some(timestamp_ms);
                                    self.last_active_combat_ts_ms = Some(timestamp_ms);
                                } else {
                                    // Stay Running during Ultimate timestop pauses or unchanged ticks.
                                    self.pending_downward_timer = None;
                                    self.pending_downward_ts_ms = None;
                                    let _ = self.timer_stuck_since_ms.get_or_insert(timestamp_ms);
                                    if t <= prev + 0.5 + FLOAT_EPSILON {
                                        self.last_timer_ts_ms = Some(timestamp_ms);
                                        self.last_active_combat_ts_ms = Some(timestamp_ms);
                                    }
                                }
                            }
                            None => {
                                self.pending_downward_timer = None;
                                self.pending_downward_ts_ms = None;
                                self.last_timer_secs = Some(t);
                                self.last_timer_ts_ms = Some(timestamp_ms);
                                self.timer_stuck_since_ms = Some(timestamp_ms);
                                self.last_active_combat_ts_ms = Some(timestamp_ms);
                            }
                        }
                    }
                    None => {
                        self.timer_stuck_since_ms = None;
                        self.pending_downward_timer = None;
                        self.pending_downward_ts_ms = None;
                        self.timer_expired_streak = 0;
                        self.timer_expired_first_ts_ms = None;

                        if whiwa_hud_visible && !pause_modal_visible {
                            // Combat VFX hid the WhiWa timer while `Total Points` is still visible:
                            // keep the active run alive up to the capped `8_000ms` grace period so
                            // WhiWa runs can never lock open infinitely on end screens.
                            let grace_since = *self
                                .whiwa_timer_missing_since_ms
                                .get_or_insert(timestamp_ms);
                            self.whiwa_missing_timer_streak =
                                self.whiwa_missing_timer_streak.saturating_add(1);
                            self.timer_missing_since_ms = None;
                            self.missing_timer_streak = 0;
                            if self.last_timer_secs.is_some()
                                && timestamp_ms.saturating_sub(grace_since)
                                    >= WHIWA_TIMER_MISSING_MAX_GRACE_MS
                                && self.whiwa_missing_timer_streak
                                    >= AUTO_RUN_TIMER_MISSING_STREAK_COMPLETE
                            {
                                self.reset_internal();
                                return AutoRunTransition::Completed;
                            }
                        } else {
                            self.whiwa_timer_missing_since_ms = None;
                            self.whiwa_missing_timer_streak = 0;
                            self.missing_timer_streak = self.missing_timer_streak.saturating_add(1);
                            if self.last_timer_secs.is_some() {
                                let missing_since =
                                    *self.timer_missing_since_ms.get_or_insert(timestamp_ms);
                                let missing_duration = timestamp_ms.saturating_sub(missing_since);
                                let modal_recent = pause_modal_visible
                                    || self.last_pause_modal_ms.is_some_and(|seen_ms| {
                                        timestamp_ms.saturating_sub(seen_ms)
                                            <= AUTO_RUN_MODAL_RECENT_WINDOW_MS
                                    });
                                let normal_complete = missing_duration
                                    >= AUTO_RUN_TIMER_MISSING_COMPLETE_MS
                                    && self.missing_timer_streak
                                        >= AUTO_RUN_TIMER_MISSING_STREAK_COMPLETE;
                                let modal_complete = modal_recent
                                    && missing_duration >= AUTO_RUN_MODAL_MISSING_COMPLETE_MS
                                    && self.missing_timer_streak
                                        >= AUTO_RUN_MODAL_MISSING_STREAK_COMPLETE;
                                if normal_complete || modal_complete {
                                    self.reset_internal();
                                    return AutoRunTransition::Completed;
                                }
                            }
                        }
                    }
                }

                AutoRunTransition::None
            }
            AutoRunPhase::Paused => {
                if pause_modal_visible {
                    return AutoRunTransition::None;
                }

                if let (Some(prev), Some(t)) = (self.last_timer_secs, timer_secs) {
                    if t < prev - AUTO_RUN_RESUME_TIMER_DROP_SECS {
                        if let Some(paused_start) = self.paused_started_ms.take() {
                            self.accumulated_pause_ms = self
                                .accumulated_pause_ms
                                .saturating_add(timestamp_ms.saturating_sub(paused_start));
                        }
                        self.phase = AutoRunPhase::Running;
                        self.last_timer_secs = Some(t);
                        self.last_timer_ts_ms = Some(timestamp_ms);
                        self.timer_stuck_since_ms = Some(timestamp_ms);
                        self.timer_missing_since_ms = None;
                        self.missing_timer_streak = 0;
                        self.whiwa_timer_missing_since_ms = None;
                        self.whiwa_missing_timer_streak = 0;
                        self.last_active_combat_ts_ms = Some(timestamp_ms);
                        if let Some(hp) = boss_hp_pct {
                            self.last_boss_hp_pct = Some(hp);
                            if hp > AUTO_RUN_ACTIVE_BOSS_HP_THRESHOLD_PCT {
                                self.saw_active_boss_hp = true;
                            }
                        }
                        self.zero_hp_streak = 0;
                        self.zero_hp_first_ts_ms = None;
                        return AutoRunTransition::Resumed;
                    }
                }

                AutoRunTransition::None
            }
        }
    }

    fn reset_internal(&mut self) {
        self.phase = AutoRunPhase::Waiting;
        self.last_timer_secs = None;
        self.last_timer_ts_ms = None;
        self.timer_stuck_since_ms = None;
        self.timer_missing_since_ms = None;
        self.missing_timer_streak = 0;
        self.whiwa_timer_missing_since_ms = None;
        self.whiwa_missing_timer_streak = 0;
        self.last_pause_modal_ms = None;
        self.last_boss_hp_pct = None;
        self.saw_active_boss_hp = false;
        self.zero_hp_streak = 0;
        self.zero_hp_first_ts_ms = None;
        self.paused_started_ms = None;
        self.accumulated_pause_ms = 0;
        self.waiting_downward_streak = 0;
        self.waiting_downward_secs = None;
        self.waiting_downward_ts_ms = None;
        self.waiting_upward_candidate = None;
        self.waiting_upward_streak = 0;
        self.upward_reset_streak = 0;
        self.upward_reset_first_ts_ms = None;
        self.upward_reset_anchor = None;
        self.upward_reset_last_ts_ms = None;
        self.pending_downward_timer = None;
        self.pending_downward_ts_ms = None;
        self.timer_expired_streak = 0;
        self.timer_expired_first_ts_ms = None;
        self.hp_reset_streak = 0;
        // Preserve `last_active_combat_ts_ms` across `Completed` / `ResetPreviousAndWaiting`
        // so callers can trim the trailing missing-timer tail right after transition.
    }
}

/// High-level combat action observed from read-only OS input logging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CombatAction {
    /// Switch to the resonator in the given 1-indexed team slot (`1..=3`).
    Swap(u8),
    /// Basic attack input.
    BasicAttack,
    /// Heavy attack input.
    HeavyAttack,
    /// Resonance Skill input.
    Skill,
    /// Resonance Liberation input.
    Liberation,
    /// Echo skill activation input.
    Echo,
    /// Dodge / dash input.
    Dodge,
    /// Jump input.
    Jump,
}

impl CombatAction {
    /// Returns `true` when this action is an offensive combat input used for
    /// downtime and dodge-ratio calculations.
    #[must_use]
    pub const fn is_offensive(self) -> bool {
        matches!(
            self,
            Self::BasicAttack | Self::HeavyAttack | Self::Skill | Self::Liberation | Self::Echo
        )
    }

    /// Formats this combat action as a concise human-readable label for overlays and logs.
    #[must_use]
    pub fn label(self) -> String {
        match self {
            Self::Swap(1) => "Swap P1".to_string(),
            Self::Swap(2) => "Swap P2".to_string(),
            Self::Swap(3) => "Swap P3".to_string(),
            Self::Swap(slot) => format!("Swap P{slot}"),
            Self::BasicAttack => "Basic".to_string(),
            Self::HeavyAttack => "Heavy".to_string(),
            Self::Skill => "Skill".to_string(),
            Self::Liberation => "Lib".to_string(),
            Self::Echo => "Echo".to_string(),
            Self::Dodge => "Dodge".to_string(),
            Self::Jump => "Jump".to_string(),
        }
    }
}

/// A timestamped combat input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputEvent {
    /// Monotonic event timestamp in milliseconds.
    pub timestamp_ms: u64,
    /// High-level combat action triggered at `timestamp_ms`.
    pub action: CombatAction,
}

/// Supported endgame modes for combat telemetry analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndgameMode {
    /// Tower of Adversity (boss HP clear within 3-star time limit).
    Toa,
    /// Whimpering Wastes (wave-based score attack).
    WhiWa,
}

/// Single normalized HUD telemetry reading extracted from a captured video frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameTelemetrySample {
    /// Frame timestamp in milliseconds.
    pub timestamp_ms: u64,
    /// Observed boss remaining HP percentage (`0.0..=100.0`).
    pub boss_hp_pct: Option<f64>,
    /// Remaining stage countdown timer in seconds.
    pub timer_remaining_secs: Option<f64>,
    /// Currently active on-field team slot (`1..=3`).
    pub active_slot: Option<u8>,
    /// Current Concerto Energy gauge fill percentage (`0.0..=100.0`).
    pub concerto_pct: Option<f64>,
    /// Observed Whimpering Wastes score, when in `WhiWa` mode.
    pub whiwa_score: Option<u32>,
    /// Vision/OCR extraction confidence (`0.0..=1.0`); frames `< 0.5` are ignored as degraded.
    pub confidence: f64,
}

/// Complete input bundle for offline post-run combat telemetry analysis.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunAnalysisInput {
    /// Endgame mode for this run.
    pub mode: EndgameMode,
    /// Human-readable floor or stage name (e.g., `"Hazard Tower Floor 2"`).
    pub floor_name: String,
    /// Total boss HP pool used to convert HP% depletion into damage and DPS.
    pub total_boss_hp: Option<f64>,
    /// Time limit in seconds for a 3-star clear (e.g., `120`).
    pub three_star_time_limit_secs: Option<u32>,
    /// Theoretical team DPS computed by the rotation/damage model.
    pub theoretical_team_dps: Option<f64>,
    /// Target rotation cycle length in seconds (must be finite and `> 0.0`).
    pub target_rotation_secs: f64,
    /// Display names for team slots 1, 2, and 3 (slot 1 = main DPS).
    pub member_names: [String; 3],
    /// Raw telemetry frames captured during the run.
    pub samples: Vec<FrameTelemetrySample>,
    /// Read-only combat input events logged during the run.
    pub inputs: Vec<InputEvent>,
    /// Optional Whimpering Wastes Grade `S` target score (defaults to `2250` when `None` or `0`).
    #[serde(default)]
    pub whiwa_target_s_score: Option<u32>,
}

/// Single point on the post-run DPS and pace timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DpsTimelinePoint {
    /// Seconds elapsed since the first confident telemetry frame.
    pub elapsed_secs: f64,
    /// Clamped boss HP remaining percentage (`0.0..=100.0`).
    pub boss_hp_pct: f64,
    /// Cumulative average DPS from run start up to `elapsed_secs`.
    pub cumulative_dps: f64,
    /// Trailing 5-second rolling DPS at `elapsed_secs`.
    pub rolling_dps: f64,
    /// Required average DPS for a 3-star clear, when both boss HP and time limit are known.
    pub required_dps: Option<f64>,
    /// Seconds ahead (`> 0`) or behind (`< 0`) 3-star clear pace.
    pub pace_delta_secs: Option<f64>,
}

/// Contiguous on-field time interval attributed to a single team slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldTimeSegment {
    /// 1-indexed team slot (`1..=3`).
    pub slot: u8,
    /// Resonator name for this slot.
    pub member_name: String,
    /// Segment start time in seconds relative to run start.
    pub start_secs: f64,
    /// Segment end time in seconds relative to run start.
    pub end_secs: f64,
    /// Segment duration in seconds (`end_secs - start_secs`).
    pub duration_secs: f64,
}

/// Aggregated on-field time summary for one team slot across the entire run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlotFieldShare {
    /// 1-indexed team slot (`1..=3`).
    pub slot: u8,
    /// Resonator name for this slot.
    pub member_name: String,
    /// Total seconds spent on-field.
    pub total_secs: f64,
    /// Percentage share of total run duration (`0.0..=100.0`).
    pub share_pct: f64,
}

/// Category of an actionable execution diagnostic finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExecutionFindingKind {
    /// Average rotation duration exceeded `target_rotation_secs * 1.12`.
    RotationTooLong,
    /// Combat downtime exceeded 15% of total run duration.
    ExcessiveDowntime,
    /// High dodge frequency relative to offensive inputs disrupted DPS uptime.
    ExcessiveDodging,
    /// A support slot (slot 2 or 3) occupied more than 38% of total field time.
    SupportFieldTimeHigh,
    /// Consecutive Resonance Liberation casts were delayed past `target_rotation_secs * 1.35`.
    PotentialErDeficit,
}

/// Actionable execution finding emitted by [`analyze_combat_run`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionFinding {
    /// Classification of the execution issue.
    pub kind: ExecutionFindingKind,
    /// Severity label (`"high"` or `"medium"`).
    pub severity: String,
    /// Human-readable coaching recommendation.
    pub message: String,
    /// Observed metric value that triggered the finding.
    pub metric_value: f64,
    /// Target / threshold value compared against `metric_value`.
    pub target_value: f64,
}

/// High-level "Build vs Skill" verdict for a combat run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiagnosticVerdict {
    /// Boss defeated within the 3-star time limit, or observed DPS is on clear pace.
    Cleared,
    /// Theoretical team build DPS meets the 3-star requirement, but execution fell short.
    SkillIssueClearable,
    /// Theoretical team build DPS is below the 3-star requirement; gear/build upgrades needed.
    BuildGap,
    /// Not enough confident telemetry or benchmark data to render a verdict.
    InsufficientData,
}

/// Whimpering Wastes score pace, projection, and grade (`SSS` / `SS` / `S` / `A` / `B`) summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhiwaScoreSummary {
    /// Maximum Whimpering Wastes score observed across confident samples.
    pub final_score: u32,
    /// Target score for Grade `S`.
    pub target_s_score: u32,
    /// Target score for Grade `SS`.
    pub target_ss_score: u32,
    /// Target score for Grade `SSS`.
    pub target_sss_score: u32,
    /// Average scoring rate in points per second over `duration_secs`.
    pub points_per_sec: f64,
    /// Projected score across the full stage time limit (`three_star_time_limit_secs`, default `120s`).
    pub projected_score: u32,
    /// Achieved grade (`"SSS"`, `"SS"`, `"S"`, `"A"`, or `"B"`).
    pub grade: String,
}

/// Single timestamped point on the Whimpering Wastes score progression curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WhiwaTimelinePoint {
    /// Elapsed combat time in seconds from run start.
    pub elapsed_secs: f64,
    /// Monotonic accepted Whimpering Wastes score at this timestamp.
    pub score: u32,
    /// Trailing 10-second rolling points/sec pace.
    pub rolling_points_per_sec: f64,
}

/// Detailed metrics for an individual completed rotation cycle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RotationCycleSummary {
    /// 1-based rotation index (`1`, `2`, `3`, ...).
    pub cycle_index: u32,
    /// Start time in seconds relative to run start.
    pub start_secs: f64,
    /// End time in seconds relative to run start.
    pub end_secs: f64,
    /// Cycle duration in seconds (`end_secs - start_secs`).
    pub duration_secs: f64,
    /// Distinct team slots visited during this rotation in chronological first-visit order.
    pub slots_visited: Vec<u8>,
    /// Total combat inputs recorded inside `[start_secs, end_secs]`.
    pub input_count: u32,
    /// Number of Resonance Liberation inputs inside `[start_secs, end_secs]`.
    pub liberation_count: u32,
}

/// Summary of Concerto Energy & Outro trigger discipline across team swaps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConcertoExecutionSummary {
    /// Total team swaps observed with a recent Concerto reading (`<= 1.5s` prior).
    pub total_swaps: u32,
    /// Swaps triggered while Concerto was `>= 90.0%` (true Outro activation).
    pub outro_ready_swaps: u32,
    /// Percentage of evaluated swaps that triggered an Outro (`0.0..=100.0`).
    pub outro_efficiency_pct: f64,
    /// Mean Concerto percentage right before evaluated swaps (`0.0..=100.0`).
    pub avg_concerto_at_swap_pct: f64,
    /// Highest Concerto percentage observed during the run (`0.0..=100.0`).
    pub peak_concerto_pct: f64,
}

/// Single timestamped combat action point recorded in a run's input timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordedInputPoint {
    /// Seconds elapsed relative to the start of the run (`>= 0.0`).
    pub timestamp_secs: f64,
    /// Human-readable combat action label (e.g., `"Swap P2"`, `"Skill"`, `"Echo"`).
    pub action: String,
}

/// Aggregated breakdown and chronological sample log of captured combat inputs for a run.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct InputActionSummary {
    /// Total combat inputs recorded.
    pub total_inputs: u32,
    /// Total character swap inputs (`Swap(1|2|3)`).
    pub swap_count: u32,
    /// Total Basic Attack inputs.
    pub basic_attack_count: u32,
    /// Total Heavy Attack inputs.
    pub heavy_attack_count: u32,
    /// Total Resonance Skill inputs.
    pub skill_count: u32,
    /// Total Resonance Liberation inputs.
    pub liberation_count: u32,
    /// Total Echo Skill inputs.
    pub echo_count: u32,
    /// Total Dodge / Dash inputs.
    pub dodge_count: u32,
    /// Total Jump inputs.
    pub jump_count: u32,
    /// Average combat inputs per minute across the analyzed run duration (`0.0` if duration <= 0).
    #[serde(default)]
    pub actions_per_minute: f64,
    /// Chronological action log (capped at 200 entries) relative to run start.
    #[serde(default)]
    pub action_log: Vec<RecordedInputPoint>,
}

/// Full post-run combat telemetry and "Build vs Skill" diagnostic report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunDiagnosticReport {
    /// Endgame mode analyzed.
    pub mode: EndgameMode,
    /// Floor or stage name.
    pub floor_name: String,
    /// Total analyzed run duration in seconds.
    pub duration_secs: f64,
    /// Final observed boss HP remaining percentage (`0.0..=100.0`).
    pub boss_hp_remaining_pct: f64,
    /// Overall observed DPS across `duration_secs`.
    pub observed_dps: f64,
    /// Theoretical team DPS provided in the input.
    pub theoretical_team_dps: Option<f64>,
    /// Required average DPS for a 3-star clear, when boss HP and time limit are known.
    pub required_dps: Option<f64>,
    /// Execution efficiency `(observed_dps / theoretical_team_dps) * 100.0`, when computable.
    pub execution_efficiency_pct: Option<f64>,
    /// Final pace delta in seconds (`> 0` ahead of 3-star pace, `< 0` behind).
    pub pace_delta_secs: Option<f64>,
    /// Average measured rotation duration from slot-1 return intervals (`>= 8.0s`).
    pub measured_avg_rotation_secs: Option<f64>,
    /// Configured target rotation duration in seconds.
    pub target_rotation_secs: f64,
    /// Total downtime in seconds (sum of gaps `> 1.5s` between offensive inputs).
    pub downtime_secs: f64,
    /// Total number of `Dodge` inputs logged.
    pub dodge_count: u32,
    /// Total number of input events logged.
    pub total_inputs: u32,
    /// Chronological on-field segments reconstructed from swaps and visual slot samples.
    pub field_segments: Vec<FieldTimeSegment>,
    /// Aggregated field-time share for slots 1, 2, and 3.
    pub field_shares: Vec<SlotFieldShare>,
    /// Sample-by-sample DPS and pace timeline.
    pub timeline: Vec<DpsTimelinePoint>,
    /// Actionable execution coaching findings.
    pub findings: Vec<ExecutionFinding>,
    /// Overall "Build vs Skill" diagnostic verdict.
    pub verdict: DiagnosticVerdict,
    /// Concise human-readable diagnostic summary.
    pub summary_message: String,
    /// Whimpering Wastes score pace and grade summary, when `mode == EndgameMode::WhiWa`
    /// and at least one confident `whiwa_score` reading is present.
    #[serde(default)]
    pub whiwa_summary: Option<WhiwaScoreSummary>,
    /// Per-action counts and chronological timeline of captured combat inputs.
    #[serde(default)]
    pub input_summary: InputActionSummary,
    /// Optional user-edited note attached to this combat run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Monotonic Whimpering Wastes score progression curve (`mode == EndgameMode::WhiWa`).
    #[serde(default)]
    pub whiwa_timeline: Vec<WhiwaTimelinePoint>,
    /// Detailed breakdown of each completed rotation cycle returning to slot 1.
    #[serde(default)]
    pub rotation_cycles: Vec<RotationCycleSummary>,
    /// Summary of Concerto Energy & Outro trigger discipline across team swaps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concerto_summary: Option<ConcertoExecutionSummary>,
    /// Optional persisted SQLite run identifier attached by the backend upon storage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// Optional local directory path of the 0-Touch debug recording bundle (`2 fps` JPEGs + `inputs.json`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recording_dir: Option<String>,
}

/// Configuration for the streaming [`LiveOverlayTracker`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveOverlayConfig {
    /// Total boss HP pool used to compute live DPS from HP% depletion.
    pub total_boss_hp: Option<f64>,
    /// Time limit in seconds for a 3-star clear used for live pace delta calculation.
    pub three_star_time_limit_secs: Option<u32>,
    /// Target rotation duration in seconds.
    pub target_rotation_secs: f64,
    /// Outro buff countdown duration in seconds triggered on high-Concerto swaps (default `14.0`).
    pub outro_buff_duration_secs: f64,
    /// Optional endgame mode (`Toa` or `WhiWa`) for mode-aware overlay rendering.
    #[serde(default)]
    pub mode: Option<EndgameMode>,
}

impl Default for LiveOverlayConfig {
    fn default() -> Self {
        Self {
            total_boss_hp: None,
            three_star_time_limit_secs: None,
            target_rotation_secs: DEFAULT_TARGET_ROTATION_SECS,
            outro_buff_duration_secs: DEFAULT_OUTRO_BUFF_SECS,
            mode: None,
        }
    }
}

/// Real-time HUD snapshot emitted by [`LiveOverlayTracker::ingest_sample`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveOverlaySnapshot {
    /// Tracker status (`"ACTIVE"` for confident frames, `"DEGRADED"` when confidence `< 0.5`).
    pub status: String,
    /// Elapsed fight time in seconds since the first confident sample.
    #[serde(default)]
    pub elapsed_secs: f64,
    /// Latest trusted boss remaining HP percentage (`0.0..=100.0`).
    pub boss_hp_pct: Option<f64>,
    /// Active on-field team slot (`1..=3`).
    pub active_slot: u8,
    /// Trailing 5-second rolling DPS.
    pub rolling_dps: f64,
    /// Cumulative average DPS from fight start.
    pub cumulative_dps: f64,
    /// Seconds ahead (`> 0`) or behind (`< 0`) 3-star pace.
    pub pace_delta_secs: Option<f64>,
    /// Elapsed seconds in the current rotation cycle since the last slot-1 anchor.
    pub current_rotation_secs: f64,
    /// Remaining seconds on the active Outro buff countdown (`0.0` when inactive).
    pub outro_buff_remaining_secs: f64,
    /// Confidence of the most recently ingested sample (`0.0..=1.0`).
    pub confidence: f64,
    /// Total combat inputs captured so far in the active run.
    #[serde(default)]
    pub input_count: u32,
    /// Label of the most recently captured combat input (e.g. `"Swap P2"`, `"Echo"`).
    #[serde(default)]
    pub last_action: Option<String>,
    /// Latest Whimpering Wastes score reading, when available.
    #[serde(default)]
    pub whiwa_score: Option<u32>,
    /// Latest stage countdown timer reading in seconds, when OCR succeeded.
    #[serde(default)]
    pub timer_remaining_secs: Option<f64>,
    /// Raw trimmed OCR text read from the stage timer ROI, for live debugging.
    #[serde(default)]
    pub raw_timer_ocr: Option<String>,
    /// Latest Concerto Energy gauge fill percentage (`0.0..=100.0`), when detected.
    #[serde(default)]
    pub concerto_pct: Option<f64>,
    /// Endgame mode (`Toa` or `WhiWa`) propagated from [`LiveOverlayConfig`], when configured.
    #[serde(default)]
    pub mode: Option<EndgameMode>,
}

/// Validates numeric parameters of a [`RunAnalysisInput`].
fn validate_run_input(input: &RunAnalysisInput) -> Result<(), DomainError> {
    if !input.target_rotation_secs.is_finite() || input.target_rotation_secs <= 0.0 {
        return Err(DomainError::InvalidStat {
            field: "target_rotation_secs",
            value: input.target_rotation_secs,
        });
    }

    if let Some(hp) = input.total_boss_hp {
        if !hp.is_finite() || hp <= 0.0 {
            return Err(DomainError::InvalidStat {
                field: "total_boss_hp",
                value: hp,
            });
        }
    }

    if let Some(dps) = input.theoretical_team_dps {
        if !dps.is_finite() || dps < 0.0 {
            return Err(DomainError::InvalidStat {
                field: "theoretical_team_dps",
                value: dps,
            });
        }
    }

    if let Some(limit) = input.three_star_time_limit_secs {
        if limit == 0 {
            return Err(DomainError::InvalidStat {
                field: "three_star_time_limit_secs",
                value: 0.0,
            });
        }
    }

    Ok(())
}

/// Returns `true` if `slot` is a valid 1-indexed Wuthering Waves team slot (`1..=3`).
const fn is_valid_slot(slot: u8) -> bool {
    matches!(slot, 1..=3)
}

/// Returns the display name for a validated 1-indexed team slot (`1..=3`).
fn member_name_for_slot(member_names: &[String; 3], slot: u8) -> String {
    match slot {
        1 => member_names[0].clone(),
        2 => member_names[1].clone(),
        3 => member_names[2].clone(),
        _ => format!("Slot {slot}"),
    }
}

/// Returns zeroed [`SlotFieldShare`] entries for slots 1, 2, and 3.
fn empty_field_shares(member_names: &[String; 3]) -> Vec<SlotFieldShare> {
    [1u8, 2, 3]
        .into_iter()
        .map(|slot| SlotFieldShare {
            slot,
            member_name: member_name_for_slot(member_names, slot),
            total_secs: 0.0,
            share_pct: 0.0,
        })
        .collect()
}

/// Computes `pace_delta_secs` given boss HP%, elapsed time, and optional benchmarks.
///
/// Positive values indicate being ahead of 3-star pace; negative values indicate falling behind.
fn compute_pace_delta_secs(
    boss_hp_pct: f64,
    elapsed_secs: f64,
    total_boss_hp: Option<f64>,
    three_star_time_limit_secs: Option<u32>,
) -> Option<f64> {
    total_boss_hp?;
    let time_limit = f64::from(three_star_time_limit_secs?);
    let expected_elapsed_for_hp = time_limit * ((100.0 - boss_hp_pct) / 100.0);
    Some(expected_elapsed_for_hp - elapsed_secs)
}

/// Applies monotonic anti-glitch smoothing to incoming `boss_hp_pct` readings:
/// - Single-frame downward plunges (`> 25%`) require 3-sample median confirmation.
/// - Upward jumps (`raw > prev`) are strictly suppressed (`hp_out <= prev`) unless
///   [`BOSS_HP_UPWARD_CONFIRM_STREAK`] (4) consecutive frames corroborate an upward value
///   (blocks 1-2 frame VFX flashes such as `[50, 95, 95, 55]` while still allowing genuine
///   multi-wave Wave 2 spawns).
fn smooth_boss_hp_sample(
    window: &mut VecDeque<f64>,
    upward_streak: &mut u8,
    last_hp: Option<f64>,
    raw_clamped: f64,
) -> f64 {
    if window.len() >= BOSS_HP_MEDIAN_WINDOW {
        let _ = window.pop_front();
    }
    window.push_back(raw_clamped);

    let Some(prev_hp) = last_hp else {
        *upward_streak = 0;
        return raw_clamped;
    };

    if raw_clamped > prev_hp + FLOAT_EPSILON {
        *upward_streak = upward_streak.saturating_add(1);
        if *upward_streak >= BOSS_HP_UPWARD_CONFIRM_STREAK && window.len() >= BOSS_HP_MEDIAN_WINDOW
        {
            let mut sorted = [window[0], window[1], window[2]];
            sorted.sort_by(f64::total_cmp);
            let median = sorted[1];
            *upward_streak = 0;
            median.min(raw_clamped)
        } else {
            prev_hp
        }
    } else {
        *upward_streak = 0;
        if prev_hp - raw_clamped > BOSS_HP_MAX_SINGLE_STEP_DROP_PCT {
            if window.len() < BOSS_HP_MEDIAN_WINDOW {
                prev_hp
            } else {
                let mut sorted = [window[0], window[1], window[2]];
                sorted.sort_by(f64::total_cmp);
                sorted[1].min(prev_hp)
            }
        } else {
            raw_clamped.min(prev_hp)
        }
    }
}

/// Minimum confident Boss HP samples required before treating a run as having an active top
/// Boss HP bar (eliminates single-frame VFX phantoms on multi-wave no-boss floors).
const MIN_BOSS_HP_SAMPLES_FOR_TIMELINE: usize = 3;

/// Relaxed minimum confident Boss HP samples when the entire run has fewer than 5 samples
/// (preserves tiny synthetic test timelines).
const MIN_BOSS_HP_SAMPLES_SHORT_RUN: usize = 2;

/// Builds the DPS and pace timeline from confident samples.
fn build_timeline(
    confident_samples: &[&FrameTelemetrySample],
    start_ts_ms: u64,
    total_boss_hp: Option<f64>,
    three_star_time_limit_secs: Option<u32>,
    required_dps: Option<f64>,
) -> Vec<DpsTimelinePoint> {
    let confident_boss_hp_count = confident_samples
        .iter()
        .filter(|s| s.boss_hp_pct.is_some_and(f64::is_finite))
        .count();
    let required_boss_hp_samples = if confident_samples.len() < 5 {
        MIN_BOSS_HP_SAMPLES_SHORT_RUN
    } else {
        MIN_BOSS_HP_SAMPLES_FOR_TIMELINE
    };
    if confident_boss_hp_count < required_boss_hp_samples {
        return Vec::new();
    }

    let mut timeline = Vec::with_capacity(confident_samples.len());
    let mut damage_points: Vec<(f64, f64)> = Vec::with_capacity(confident_samples.len());
    let mut boss_hp_window: VecDeque<f64> = VecDeque::with_capacity(BOSS_HP_MEDIAN_WINDOW);
    let mut boss_hp_upward_streak: u8 = 0;
    let mut last_boss_hp_pct: Option<f64> = None;
    let mut last_hp_ts_ms: Option<u64> = None;

    for sample in confident_samples {
        let Some(raw_hp) = sample.boss_hp_pct else {
            continue;
        };
        if !raw_hp.is_finite() {
            continue;
        }

        let raw_clamped = raw_hp.clamp(0.0, 100.0);
        let is_sparse_downward_drop = last_hp_ts_ms.is_some_and(|prev_ts| {
            sample.timestamp_ms.saturating_sub(prev_ts) > BOSS_HP_SPARSE_DT_MS
        }) && last_boss_hp_pct
            .is_some_and(|prev_hp| raw_clamped <= prev_hp);
        let smoothing_prev = if is_sparse_downward_drop {
            None
        } else {
            last_boss_hp_pct
        };
        let boss_hp_pct = smooth_boss_hp_sample(
            &mut boss_hp_window,
            &mut boss_hp_upward_streak,
            smoothing_prev,
            raw_clamped,
        );
        last_boss_hp_pct = Some(boss_hp_pct);
        last_hp_ts_ms = Some(sample.timestamp_ms);

        let elapsed_secs = sample.timestamp_ms.saturating_sub(start_ts_ms) as f64 / 1000.0;
        let damage_dealt = total_boss_hp.map_or(0.0, |hp| hp * (100.0 - boss_hp_pct) / 100.0);
        let cumulative_dps = if elapsed_secs > 0.0 {
            damage_dealt / elapsed_secs
        } else {
            0.0
        };

        let window_start = elapsed_secs - ROLLING_WINDOW_SECS - FLOAT_EPSILON;
        let anchor = damage_points
            .iter()
            .copied()
            .find(|(t, _)| *t >= window_start)
            .or_else(|| damage_points.last().copied());

        let rolling_dps = match anchor {
            Some((anchor_t, anchor_dmg)) => {
                let dt = elapsed_secs - anchor_t;
                if dt > 0.0 {
                    ((damage_dealt - anchor_dmg).max(0.0)) / dt
                } else {
                    0.0
                }
            }
            None => 0.0,
        };

        let pace_delta_secs = compute_pace_delta_secs(
            boss_hp_pct,
            elapsed_secs,
            total_boss_hp,
            three_star_time_limit_secs,
        );

        damage_points.push((elapsed_secs, damage_dealt));
        timeline.push(DpsTimelinePoint {
            elapsed_secs,
            boss_hp_pct,
            cumulative_dps,
            rolling_dps,
            required_dps,
            pace_delta_secs,
        });
    }

    timeline
}

/// Source classification used when fusing visual `active_slot` frames with `Swap` inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SlotObservationSource {
    /// Visual HUD slot reading (processed before a `Swap` at the identical timestamp).
    Visual,
    /// Explicit `CombatAction::Swap(slot)` input event.
    SwapInput,
}

/// Infers the opening team slot from the consensus of up to the first 3 pre-swap confident
/// visual `active_slot` readings (`ts in [start_ts_ms, first_swap_ts_ms)`).
///
/// Requires unanimity for 2 readings or strict majority (`>= 2/3`) for 3 readings so noisy
/// `[1, 2, 3]` VFX flickers safely fall back to `None` (caller defaults to slot `1`), while
/// genuine openings on Slot 3 (e.g. Shorekeeper/Verina) are attributed accurately.
fn infer_pre_swap_initial_slot(
    confident_samples: &[&FrameTelemetrySample],
    start_ts_ms: u64,
    first_swap_ts_ms: u64,
) -> Option<u8> {
    let mut pre_swap_slots: [u8; 3] = [0; 3];
    let mut count = 0usize;
    for sample in confident_samples {
        if sample.timestamp_ms < start_ts_ms {
            continue;
        }
        if sample.timestamp_ms >= first_swap_ts_ms {
            break;
        }
        if let Some(slot) = sample.active_slot.filter(|&s| is_valid_slot(s)) {
            pre_swap_slots[count] = slot;
            count += 1;
            if count == 3 {
                break;
            }
        }
    }

    match count {
        0 => None,
        1 => Some(pre_swap_slots[0]),
        2 => (pre_swap_slots[0] == pre_swap_slots[1]).then_some(pre_swap_slots[0]),
        _ => {
            if pre_swap_slots[0] == pre_swap_slots[1] || pre_swap_slots[0] == pre_swap_slots[2] {
                Some(pre_swap_slots[0])
            } else if pre_swap_slots[1] == pre_swap_slots[2] {
                Some(pre_swap_slots[1])
            } else {
                None
            }
        }
    }
}

/// Returns `true` when returning to slot 1 after `elapsed_rot_secs` with `unique_slots_visited`
/// distinct team slots counts as a full rotation cycle (unified across live and offline analysis).
fn is_complete_rotation_return(elapsed_rot_secs: f64, unique_slots_visited: usize) -> bool {
    if unique_slots_visited < 2 {
        return false;
    }
    let min_secs = if unique_slots_visited >= 3 {
        MIN_ROTATION_RETURN_SECS
    } else {
        MIN_TWO_SLOT_ROTATION_RETURN_SECS
    };
    elapsed_rot_secs + FLOAT_EPSILON >= min_secs
}

/// Reconstructs contiguous field-time segments, per-slot shares, and the inferred opening slot
/// by prioritizing explicit `Swap(1..=3)` inputs and falling back to visual `active_slot` samples
/// only when no swaps were recorded in the run window.
///
/// In live combat, VFX flashes frequently brighten team portrait ROIs across multiple slots,
/// so whenever `Swap(1..=3)` keystrokes/D-pad events exist in the window they are treated as
/// authoritative ground truth for field-time share and rotation cycle calculation.
fn reconstruct_field_time(
    confident_samples: &[&FrameTelemetrySample],
    sorted_inputs: &[InputEvent],
    start_ts_ms: u64,
    end_ts_ms: u64,
    member_names: &[String; 3],
) -> (Vec<FieldTimeSegment>, Vec<SlotFieldShare>, u8) {
    let swap_inputs_in_window: Vec<(u64, u8)> = sorted_inputs
        .iter()
        .filter(|e| e.timestamp_ms >= start_ts_ms && e.timestamp_ms <= end_ts_ms)
        .filter_map(|e| match e.action {
            CombatAction::Swap(slot) if is_valid_slot(slot) => Some((e.timestamp_ms, slot)),
            _ => None,
        })
        .collect();

    let use_swap_authoritative = !swap_inputs_in_window.is_empty();

    let pre_start_swap_slot = sorted_inputs
        .iter()
        .rev()
        .find(|e| {
            e.timestamp_ms <= start_ts_ms
                && matches!(e.action, CombatAction::Swap(s) if is_valid_slot(s))
        })
        .and_then(|e| match e.action {
            CombatAction::Swap(slot) => Some(slot),
            _ => None,
        });

    let initial_slot = if use_swap_authoritative {
        let first_swap_ts = swap_inputs_in_window
            .first()
            .map_or(end_ts_ms, |&(ts, _)| ts);
        pre_start_swap_slot
            .or_else(|| infer_pre_swap_initial_slot(confident_samples, start_ts_ms, first_swap_ts))
            .unwrap_or(1)
    } else {
        confident_samples
            .first()
            .and_then(|s| s.active_slot)
            .filter(|&slot| is_valid_slot(slot))
            .or(pre_start_swap_slot)
            .or_else(|| {
                confident_samples
                    .iter()
                    .find_map(|s| s.active_slot.filter(|&slot| is_valid_slot(slot)))
            })
            .unwrap_or(1)
    };

    let mut observations: Vec<(u64, SlotObservationSource, u8)> = Vec::new();

    if !use_swap_authoritative {
        let visual_obs: Vec<(u64, u8)> = confident_samples
            .iter()
            .filter(|s| s.timestamp_ms >= start_ts_ms && s.timestamp_ms <= end_ts_ms)
            .filter_map(|s| {
                s.active_slot
                    .filter(|&slot| is_valid_slot(slot))
                    .map(|slot| (s.timestamp_ms, slot))
            })
            .collect();

        // Suppress isolated 1-sample visual slot blips (`A -> B -> A` lasting `< 400ms`
        // where `B` appears for only 1 sample) so animation/cutscene frames never fragment
        // field-time or corrupt `measured_avg_rotation_secs`.
        for (idx, &(ts, slot)) in visual_obs.iter().enumerate() {
            let is_isolated_blip = idx > 0
                && idx + 1 < visual_obs.len()
                && visual_obs[idx - 1].1 == visual_obs[idx + 1].1
                && visual_obs[idx - 1].1 != slot
                && visual_obs[idx + 1].0.saturating_sub(ts) < VISUAL_SLOT_BLIP_MAX_MS;
            if !is_isolated_blip {
                observations.push((ts, SlotObservationSource::Visual, slot));
            }
        }
    }

    for &(ts, slot) in &swap_inputs_in_window {
        observations.push((ts, SlotObservationSource::SwapInput, slot));
    }

    observations.sort_by_key(|&(ts, src, _)| (ts, src));

    let mut raw_segments: Vec<(u8, u64, u64)> = Vec::new();
    let mut current_slot = initial_slot;
    let mut seg_start_ms = start_ts_ms;
    let mut last_swap_input_ms: Option<u64> = None;

    for (ts, source, slot) in observations {
        if source == SlotObservationSource::Visual
            && slot != current_slot
            && last_swap_input_ms
                .is_some_and(|swap_ts| ts.saturating_sub(swap_ts) <= SWAP_VISUAL_SETTLE_MS)
        {
            continue;
        }

        if source == SlotObservationSource::SwapInput {
            last_swap_input_ms = Some(ts);
        }

        if slot != current_slot {
            if ts > seg_start_ms {
                raw_segments.push((current_slot, seg_start_ms, ts));
            }
            current_slot = slot;
            seg_start_ms = ts;
        }
    }

    if end_ts_ms > seg_start_ms {
        raw_segments.push((current_slot, seg_start_ms, end_ts_ms));
    }

    let mut field_segments: Vec<FieldTimeSegment> = Vec::with_capacity(raw_segments.len());
    let mut slot_totals_secs = [0.0f64; 3];

    for (slot, seg_start, seg_end) in raw_segments {
        let start_secs = seg_start.saturating_sub(start_ts_ms) as f64 / 1000.0;
        let end_secs = seg_end.saturating_sub(start_ts_ms) as f64 / 1000.0;
        let duration_secs = (end_secs - start_secs).max(0.0);

        if let Some(last) = field_segments.last_mut() {
            if last.slot == slot {
                last.end_secs = end_secs;
                last.duration_secs = (last.end_secs - last.start_secs).max(0.0);
                if let Some(slot_total) =
                    slot_totals_secs.get_mut(usize::from(slot.saturating_sub(1)))
                {
                    *slot_total += duration_secs;
                }
                continue;
            }
        }

        if let Some(slot_total) = slot_totals_secs.get_mut(usize::from(slot.saturating_sub(1))) {
            *slot_total += duration_secs;
        }

        field_segments.push(FieldTimeSegment {
            slot,
            member_name: member_name_for_slot(member_names, slot),
            start_secs,
            end_secs,
            duration_secs,
        });
    }

    let total_secs: f64 = slot_totals_secs.iter().sum();
    let field_shares = [1u8, 2, 3]
        .into_iter()
        .map(|slot| {
            let slot_secs = slot_totals_secs[usize::from(slot - 1)];
            let share_pct = if total_secs > 0.0 {
                (slot_secs / total_secs) * 100.0
            } else {
                0.0
            };
            SlotFieldShare {
                slot,
                member_name: member_name_for_slot(member_names, slot),
                total_secs: slot_secs,
                share_pct,
            }
        })
        .collect();

    (field_segments, field_shares, initial_slot)
}

/// Extracts detailed summaries for every genuine completed rotation cycle returning to slot 1
/// using the unified live/offline 2-slot rule (`>= 14.0s` when `< 3` unique slots visited,
/// `>= 8.0s` when `>= 3` unique slots visited) and half-open `[anchor, end_secs)` input bounds
/// (with the final cycle inclusive of `end_secs`) so boundary `Swap(1)` events are never
/// double-counted across consecutive cycles.
fn extract_rotation_cycles(
    field_segments: &[FieldTimeSegment],
    window_inputs: &[InputEvent],
    start_ts_ms: u64,
) -> Vec<RotationCycleSummary> {
    let mut last_anchor_secs: Option<f64> = None;
    let mut slots_visited: Vec<u8> = Vec::new();
    let mut raw_cycles: Vec<(f64, f64, Vec<u8>)> = Vec::new();

    for seg in field_segments {
        if seg.slot != 1 {
            if last_anchor_secs.is_some() && !slots_visited.contains(&seg.slot) {
                slots_visited.push(seg.slot);
            }
            continue;
        }
        match last_anchor_secs {
            None => {
                last_anchor_secs = Some(seg.start_secs);
                slots_visited.clear();
                slots_visited.push(1);
            }
            Some(anchor) => {
                let interval = seg.start_secs - anchor;
                if is_complete_rotation_return(interval, slots_visited.len()) {
                    raw_cycles.push((anchor, seg.start_secs, slots_visited.clone()));

                    last_anchor_secs = Some(seg.start_secs);
                    slots_visited.clear();
                    slots_visited.push(1);
                }
            }
        }
    }

    let total_cycles = raw_cycles.len();
    let mut cycles = Vec::with_capacity(total_cycles);
    for (idx, (anchor, end_secs, visited)) in raw_cycles.into_iter().enumerate() {
        let is_final_cycle = idx + 1 == total_cycles;
        let mut input_count: u32 = 0;
        let mut liberation_count: u32 = 0;

        for ev in window_inputs {
            if ev.timestamp_ms < start_ts_ms {
                continue;
            }
            let ev_secs = (ev.timestamp_ms - start_ts_ms) as f64 / 1000.0;
            let in_cycle = if is_final_cycle {
                ev_secs + FLOAT_EPSILON >= anchor && ev_secs <= end_secs + FLOAT_EPSILON
            } else {
                ev_secs + FLOAT_EPSILON >= anchor && ev_secs < end_secs - FLOAT_EPSILON
            };
            if in_cycle {
                input_count = input_count.saturating_add(1);
                if ev.action == CombatAction::Liberation {
                    liberation_count = liberation_count.saturating_add(1);
                }
            }
        }

        let cycle_index = u32::try_from(idx.saturating_add(1)).unwrap_or(u32::MAX);
        cycles.push(RotationCycleSummary {
            cycle_index,
            start_secs: anchor,
            end_secs,
            duration_secs: (end_secs - anchor).max(0.0),
            slots_visited: visited,
            input_count,
            liberation_count,
        });
    }

    cycles
}

/// Evaluates Concerto Energy & Outro trigger discipline across team swaps.
///
/// Prefers explicit `CombatAction::Swap` inputs in `[start_ts_ms, end_ts_ms]` when present,
/// filtering out same-slot no-op swap spam (`target == current_slot` or `< 250ms` repeat) and
/// clamping the Concerto lookback window to `max(swap_ts - 1500ms, prev_swap_ts + 300ms)` so
/// quickswaps never borrow the previous character's Concerto reading.
fn build_concerto_summary(
    confident_samples: &[&FrameTelemetrySample],
    field_segments: &[FieldTimeSegment],
    sorted_inputs: &[InputEvent],
    start_ts_ms: u64,
    end_ts_ms: u64,
    initial_slot: u8,
) -> Option<ConcertoExecutionSummary> {
    let concerto_samples: Vec<(u64, Option<u8>, f64)> = confident_samples
        .iter()
        .filter_map(|s| {
            s.concerto_pct
                .filter(|c| c.is_finite())
                .map(|c| (s.timestamp_ms, s.active_slot, c.clamp(0.0, 100.0)))
        })
        .collect();

    if concerto_samples.is_empty() {
        return None;
    }

    let peak_concerto_pct = concerto_samples
        .iter()
        .map(|&(_, _, pct)| pct)
        .fold(0.0_f64, f64::max);

    let explicit_swaps: Vec<(u64, u8)> = sorted_inputs
        .iter()
        .filter(|e| e.timestamp_ms >= start_ts_ms && e.timestamp_ms <= end_ts_ms)
        .filter_map(|e| match e.action {
            CombatAction::Swap(slot) if is_valid_slot(slot) => Some((e.timestamp_ms, slot)),
            _ => None,
        })
        .collect();

    let swap_events: Vec<(u64, u8)> = if !explicit_swaps.is_empty() {
        let mut filtered = Vec::with_capacity(explicit_swaps.len());
        let mut current_slot = initial_slot;
        let mut prev_swap_ts: Option<u64> = None;
        for (swap_ts, target_slot) in explicit_swaps {
            if target_slot == current_slot {
                continue;
            }
            if prev_swap_ts
                .is_some_and(|prev| swap_ts.saturating_sub(prev) < CONCERTO_SWAP_SPAM_DEBOUNCE_MS)
            {
                continue;
            }
            filtered.push((swap_ts, target_slot));
            current_slot = target_slot;
            prev_swap_ts = Some(swap_ts);
        }
        filtered
    } else {
        field_segments
            .windows(2)
            .map(|pair| {
                let offset_ms = (pair[1].start_secs * 1000.0).round().max(0.0) as u64;
                (start_ts_ms.saturating_add(offset_ms), pair[1].slot)
            })
            .collect()
    };

    let mut total_swaps: u32 = 0;
    let mut outro_ready_swaps: u32 = 0;
    let mut concerto_sum = 0.0_f64;
    let mut prev_swap_ts: Option<u64> = None;

    for (swap_ts, target_slot) in swap_events {
        let end_idx = concerto_samples.partition_point(|&(ts, _, _)| ts <= swap_ts);
        let mut min_ts = swap_ts.saturating_sub(CONCERTO_SWAP_LOOKBACK_MS);
        if let Some(prev_ts) = prev_swap_ts {
            min_ts = min_ts.max(prev_ts.saturating_add(SWAP_VISUAL_SETTLE_MS));
        }
        let reading = if min_ts <= swap_ts {
            concerto_samples[..end_idx]
                .iter()
                .rev()
                .take_while(|&&(ts, _, _)| ts >= min_ts)
                .find(|&&(ts, active_slot, _)| !(ts == swap_ts && active_slot == Some(target_slot)))
                .map(|&(_, _, pct)| pct)
        } else {
            None
        };

        prev_swap_ts = Some(swap_ts);

        if let Some(concerto) = reading {
            total_swaps = total_swaps.saturating_add(1);
            concerto_sum += concerto;
            if concerto + FLOAT_EPSILON >= OUTRO_CONCERTO_THRESHOLD_PCT {
                outro_ready_swaps = outro_ready_swaps.saturating_add(1);
            }
        }
    }

    let (outro_efficiency_pct, avg_concerto_at_swap_pct) = if total_swaps > 0 {
        let denom = f64::from(total_swaps);
        (
            (f64::from(outro_ready_swaps) / denom) * 100.0,
            concerto_sum / denom,
        )
    } else {
        (0.0, 0.0)
    };

    Some(ConcertoExecutionSummary {
        total_swaps,
        outro_ready_swaps,
        outro_efficiency_pct,
        avg_concerto_at_swap_pct,
        peak_concerto_pct,
    })
}

/// Aggregated input-cadence metrics derived from sorted [`InputEvent`] logs.
#[derive(Debug, Clone, Copy)]
struct InputCadenceMetrics {
    downtime_secs: f64,
    total_offensive_inputs: usize,
    dodge_count: u32,
    max_liberation_gap_secs: Option<f64>,
}

/// Builds the per-action counts, APM, and chronological input timeline (capped at 200 entries)
/// relative to `start_ts_ms` for inputs clamped to the analyzed run window.
fn build_input_action_summary(
    window_inputs: &[InputEvent],
    start_ts_ms: u64,
    duration_secs: f64,
) -> InputActionSummary {
    let total_inputs = u32::try_from(window_inputs.len()).unwrap_or(u32::MAX);
    let actions_per_minute = if duration_secs.is_finite() && duration_secs > 0.0 {
        f64::from(total_inputs) / (duration_secs / 60.0)
    } else {
        0.0
    };
    let mut summary = InputActionSummary {
        total_inputs,
        actions_per_minute,
        action_log: Vec::with_capacity(window_inputs.len().min(MAX_RECORDED_INPUT_LOG_ENTRIES)),
        ..InputActionSummary::default()
    };

    for event in window_inputs {
        match event.action {
            CombatAction::Swap(_) => summary.swap_count = summary.swap_count.saturating_add(1),
            CombatAction::BasicAttack => {
                summary.basic_attack_count = summary.basic_attack_count.saturating_add(1);
            }
            CombatAction::HeavyAttack => {
                summary.heavy_attack_count = summary.heavy_attack_count.saturating_add(1);
            }
            CombatAction::Skill => summary.skill_count = summary.skill_count.saturating_add(1),
            CombatAction::Liberation => {
                summary.liberation_count = summary.liberation_count.saturating_add(1);
            }
            CombatAction::Echo => summary.echo_count = summary.echo_count.saturating_add(1),
            CombatAction::Dodge => summary.dodge_count = summary.dodge_count.saturating_add(1),
            CombatAction::Jump => summary.jump_count = summary.jump_count.saturating_add(1),
        }

        if summary.action_log.len() < MAX_RECORDED_INPUT_LOG_ENTRIES {
            let timestamp_secs =
                (event.timestamp_ms.saturating_sub(start_ts_ms) as f64 / 1000.0).max(0.0);
            summary.action_log.push(RecordedInputPoint {
                timestamp_secs,
                action: event.action.label(),
            });
        }
    }

    summary
}

/// Computes combat downtime (sum of gaps `> 1.5s` between consecutive offensive inputs, clamped
/// to `<= duration_secs`), total offensive input count, dodge count, and maximum interval between
/// consecutive Liberation casts for inputs inside `[start_ts_ms, end_ts_ms]`.
fn analyze_input_cadence(
    window_inputs: &[InputEvent],
    dodge_count: u32,
    duration_secs: f64,
) -> InputCadenceMetrics {
    let mut downtime_secs = 0.0;
    let mut total_offensive_inputs: usize = 0;
    let mut prev_offensive_ms: Option<u64> = None;

    let mut prev_liberation_ms: Option<u64> = None;
    let mut max_liberation_gap_secs: Option<f64> = None;

    for event in window_inputs {
        if event.action.is_offensive() {
            total_offensive_inputs += 1;
            if let Some(prev_ms) = prev_offensive_ms {
                let gap_secs = event.timestamp_ms.saturating_sub(prev_ms) as f64 / 1000.0;
                if gap_secs > DOWNTIME_GAP_THRESHOLD_SECS {
                    downtime_secs += gap_secs;
                }
            }
            prev_offensive_ms = Some(event.timestamp_ms);
        }

        if event.action == CombatAction::Liberation {
            if let Some(prev_lib_ms) = prev_liberation_ms {
                let gap_secs = event.timestamp_ms.saturating_sub(prev_lib_ms) as f64 / 1000.0;
                max_liberation_gap_secs =
                    Some(max_liberation_gap_secs.map_or(gap_secs, |cur| cur.max(gap_secs)));
            }
            prev_liberation_ms = Some(event.timestamp_ms);
        }
    }

    InputCadenceMetrics {
        downtime_secs: downtime_secs.min(duration_secs.max(0.0)),
        total_offensive_inputs,
        dodge_count,
        max_liberation_gap_secs,
    }
}

/// Collects actionable execution coaching findings from the analyzed run metrics.
fn collect_execution_findings(
    target_rotation_secs: f64,
    duration_secs: f64,
    measured_avg_rotation_secs: Option<f64>,
    cadence: InputCadenceMetrics,
    field_shares: &[SlotFieldShare],
) -> Vec<ExecutionFinding> {
    let mut findings = Vec::new();

    if let Some(avg_rot) = measured_avg_rotation_secs {
        let threshold = target_rotation_secs * ROTATION_TOO_LONG_MULTIPLIER;
        if avg_rot > threshold {
            let severity = if avg_rot > target_rotation_secs * 1.25 {
                "high"
            } else {
                "medium"
            };
            findings.push(ExecutionFinding {
                kind: ExecutionFindingKind::RotationTooLong,
                severity: severity.to_string(),
                message: format!(
                    "Average rotation took {avg_rot:.1}s vs {target_rotation_secs:.1}s target; tighten swap cadence and cancel recovery frames."
                ),
                metric_value: avg_rot,
                target_value: target_rotation_secs,
            });
        }
    }

    let downtime_target = duration_secs * EXCESSIVE_DOWNTIME_SHARE;
    if cadence.downtime_secs > downtime_target {
        let downtime_pct = if duration_secs > 0.0 {
            (cadence.downtime_secs / duration_secs) * 100.0
        } else {
            0.0
        };
        let severity = if downtime_pct > 25.0 {
            "high"
        } else {
            "medium"
        };
        findings.push(ExecutionFinding {
            kind: ExecutionFindingKind::ExcessiveDowntime,
            severity: severity.to_string(),
            message: format!(
                "Detected {:.1}s of combat downtime ({downtime_pct:.1}% of fight, target <= 15.0%); keep offensive pressure active between windows.",
                cadence.downtime_secs
            ),
            metric_value: cadence.downtime_secs,
            target_value: downtime_target,
        });
    }

    let offensive_denom = cadence.total_offensive_inputs.max(1) as f64;
    let dodge_ratio = f64::from(cadence.dodge_count) / offensive_denom;
    if cadence.dodge_count >= MIN_DODGES_FOR_FINDING && dodge_ratio > EXCESSIVE_DODGE_RATIO {
        let dodge_pct = dodge_ratio * 100.0;
        let severity = if dodge_ratio > 0.40 { "high" } else { "medium" };
        findings.push(ExecutionFinding {
            kind: ExecutionFindingKind::ExcessiveDodging,
            severity: severity.to_string(),
            message: format!(
                "Logged {} dodges ({dodge_pct:.1}% of offensive inputs, target <= 25.0%); excessive dodging breaks combo strings and delays Concerto.",
                cadence.dodge_count
            ),
            metric_value: dodge_pct,
            target_value: EXCESSIVE_DODGE_RATIO * 100.0,
        });
    }

    for share in field_shares {
        if (share.slot == 2 || share.slot == 3) && share.share_pct > SUPPORT_FIELD_TIME_LIMIT_PCT {
            let severity = if share.share_pct > 45.0 {
                "high"
            } else {
                "medium"
            };
            findings.push(ExecutionFinding {
                kind: ExecutionFindingKind::SupportFieldTimeHigh,
                severity: severity.to_string(),
                message: format!(
                    "Support slot {} ({}) spent {:.1}% on-field (target <= {:.1}%); funnel more field time to slot 1 main DPS.",
                    share.slot, share.member_name, share.share_pct, SUPPORT_FIELD_TIME_LIMIT_PCT
                ),
                metric_value: share.share_pct,
                target_value: SUPPORT_FIELD_TIME_LIMIT_PCT,
            });
        }
    }

    if let Some(max_gap) = cadence.max_liberation_gap_secs {
        let er_threshold = target_rotation_secs * ER_DEFICIT_LIBERATION_MULTIPLIER;
        if max_gap > er_threshold {
            findings.push(ExecutionFinding {
                kind: ExecutionFindingKind::PotentialErDeficit,
                severity: "medium".to_string(),
                message: format!(
                    "Max Resonance Liberation interval reached {max_gap:.1}s (threshold {er_threshold:.1}s); check Energy Regen substats or funnel more skill particles."
                ),
                metric_value: max_gap,
                target_value: er_threshold,
            });
        }
    }

    findings
}

/// Resolves Whimpering Wastes `S / SS / SSS` score thresholds from an optional Grade `S` target.
fn resolve_whiwa_targets(whiwa_target_s_score: Option<u32>) -> (u32, u32, u32) {
    match whiwa_target_s_score {
        Some(target_s) if target_s > 0 => {
            let target_ss = (f64::from(target_s) * 1.22)
                .round()
                .clamp(0.0, f64::from(u32::MAX)) as u32;
            let target_sss = (f64::from(target_s) * 1.44)
                .round()
                .clamp(0.0, f64::from(u32::MAX)) as u32;
            (target_s, target_ss, target_sss)
        }
        _ => (
            DEFAULT_WHIWA_TARGET_S_SCORE,
            DEFAULT_WHIWA_TARGET_SS_SCORE,
            DEFAULT_WHIWA_TARGET_SSS_SCORE,
        ),
    }
}

/// Monotonic Whimpering Wastes score anti-poison filter shared between live
/// [`LiveOverlayTracker`] and offline [`build_whiwa_score_summary_and_timeline`].
///
/// - Rejects scores `> WHIWA_MAX_PLAUSIBLE_SCORE` (`50_000`) and downward regressions.
/// - Accepts single-frame increases immediately up to [`WHIWA_MAX_UNCONFIRMED_JUMP`] (`400` pts,
///   with sparse-dt scaling only for offline sparse timelines).
/// - Requires [`WHIWA_QUORUM_FRAMES`] (3) consecutive monotonically non-decreasing frames
///   (`pending_1 <= pending_2 <= pending_3`) within [`WHIWA_QUORUM_MAX_SPREAD`] (`500` pts)
///   before raising the high-water mark on any larger jump.
#[derive(Debug, Clone, Default)]
struct WhiwaScoreFilter {
    accepted_score: Option<u32>,
    last_accepted_ts_ms: Option<u64>,
    pending_first: Option<u32>,
    pending_last: Option<u32>,
    pending_streak: u8,
}

impl WhiwaScoreFilter {
    const fn new() -> Self {
        Self {
            accepted_score: None,
            last_accepted_ts_ms: None,
            pending_first: None,
            pending_last: None,
            pending_streak: 0,
        }
    }

    const fn current_score(&self) -> Option<u32> {
        self.accepted_score
    }

    fn reset(&mut self) {
        self.accepted_score = None;
        self.last_accepted_ts_ms = None;
        self.clear_pending();
    }

    fn clear_pending(&mut self) {
        self.pending_first = None;
        self.pending_last = None;
        self.pending_streak = 0;
    }

    /// Ingests an optional raw WhiWa score at `timestamp_ms`. Returns `Some(score)` when the
    /// score is accepted into the monotonic high-water timeline on this sample.
    fn ingest(
        &mut self,
        score: Option<u32>,
        timestamp_ms: u64,
        allow_sparse_scaling: bool,
    ) -> Option<u32> {
        let Some(score) = score else {
            self.clear_pending();
            return None;
        };
        if score > WHIWA_MAX_PLAUSIBLE_SCORE {
            self.clear_pending();
            return None;
        }

        let baseline = self.accepted_score.unwrap_or(0);
        if score < baseline {
            self.clear_pending();
            return None;
        }

        let dt_ms = self
            .last_accepted_ts_ms
            .map_or(0, |prev_ts| timestamp_ms.saturating_sub(prev_ts));
        let max_unconfirmed_jump = if allow_sparse_scaling && dt_ms > WHIWA_SPARSE_DT_MS {
            let extra = u32::try_from((dt_ms / 1_000).saturating_mul(WHIWA_SPARSE_MAX_PTS_PER_SEC))
                .unwrap_or(u32::MAX);
            WHIWA_MAX_UNCONFIRMED_JUMP.saturating_add(extra)
        } else {
            WHIWA_MAX_UNCONFIRMED_JUMP
        };

        let jump = score - baseline;
        if jump <= max_unconfirmed_jump {
            self.accepted_score = Some(score);
            self.last_accepted_ts_ms = Some(timestamp_ms);
            self.clear_pending();
            return Some(score);
        }

        match (self.pending_first, self.pending_last) {
            (Some(first), Some(prev))
                if score >= prev && score.saturating_sub(first) <= WHIWA_QUORUM_MAX_SPREAD =>
            {
                self.pending_last = Some(score);
                self.pending_streak = self.pending_streak.saturating_add(1);
                if self.pending_streak >= WHIWA_QUORUM_FRAMES {
                    self.accepted_score = Some(score);
                    self.last_accepted_ts_ms = Some(timestamp_ms);
                    self.clear_pending();
                    return Some(score);
                }
            }
            _ => {
                self.pending_first = Some(score);
                self.pending_last = Some(score);
                self.pending_streak = 1;
            }
        }

        None
    }
}

/// Computes the [`WhiwaScoreSummary`] and monotonic [`WhiwaTimelinePoint`] progression curve
/// when `mode == EndgameMode::WhiWa` and at least one confident sample carries a plausible
/// monotonic `whiwa_score` reading.
fn build_whiwa_score_summary_and_timeline(
    input: &RunAnalysisInput,
    confident_samples: &[&FrameTelemetrySample],
    start_ts_ms: u64,
    duration_secs: f64,
) -> (Option<WhiwaScoreSummary>, Vec<WhiwaTimelinePoint>) {
    if input.mode != EndgameMode::WhiWa {
        return (None, Vec::new());
    }

    let mut score_filter = WhiwaScoreFilter::new();
    let mut accepted_points: Vec<(f64, u32)> = Vec::new();

    for sample in confident_samples {
        if let Some(score) = score_filter.ingest(sample.whiwa_score, sample.timestamp_ms, true) {
            let elapsed_secs = sample.timestamp_ms.saturating_sub(start_ts_ms) as f64 / 1000.0;
            accepted_points.push((elapsed_secs, score));
        }
    }

    let Some(final_score) = score_filter.current_score() else {
        return (None, Vec::new());
    };

    let mut whiwa_timeline = Vec::with_capacity(accepted_points.len());
    for (idx, &(elapsed_secs, score)) in accepted_points.iter().enumerate() {
        let is_first = idx == 0;
        let is_last = idx + 1 == accepted_points.len();
        let score_changed = idx > 0 && score != accepted_points[idx - 1].1;
        let duplicate_of_prev = whiwa_timeline
            .last()
            .is_some_and(|prev: &WhiwaTimelinePoint| {
                (prev.elapsed_secs - elapsed_secs).abs() <= FLOAT_EPSILON && prev.score == score
            });

        if (is_first || is_last || score_changed) && !duplicate_of_prev {
            let window_start = elapsed_secs - WHIWA_ROLLING_WINDOW_SECS - FLOAT_EPSILON;
            let anchor = accepted_points[..idx]
                .iter()
                .copied()
                .find(|(t, _)| *t >= window_start)
                .or_else(|| accepted_points[..idx].last().copied());

            let rolling_points_per_sec = match anchor {
                Some((anchor_t, anchor_score)) => {
                    let dt = elapsed_secs - anchor_t;
                    if dt > 0.0 {
                        f64::from(score.saturating_sub(anchor_score)) / dt
                    } else {
                        0.0
                    }
                }
                None => 0.0,
            };

            whiwa_timeline.push(WhiwaTimelinePoint {
                elapsed_secs,
                score,
                rolling_points_per_sec,
            });
        }
    }

    let (target_s_score, target_ss_score, target_sss_score) =
        resolve_whiwa_targets(input.whiwa_target_s_score);
    let points_per_sec = if duration_secs > 0.0 {
        f64::from(final_score) / duration_secs
    } else {
        0.0
    };
    let stage_secs = f64::from(
        input
            .three_star_time_limit_secs
            .unwrap_or(DEFAULT_WHIWA_STAGE_SECS)
            .max(1),
    );
    let projected_score = (points_per_sec * stage_secs)
        .round()
        .clamp(0.0, f64::from(u32::MAX)) as u32;
    let target_a_score = (u64::from(target_s_score) * 70 / 100) as u32;
    let grade = if final_score >= target_sss_score {
        "SSS"
    } else if final_score >= target_ss_score {
        "SS"
    } else if final_score >= target_s_score {
        "S"
    } else if final_score >= target_a_score {
        "A"
    } else {
        "B"
    };

    (
        Some(WhiwaScoreSummary {
            final_score,
            target_s_score,
            target_ss_score,
            target_sss_score,
            points_per_sec,
            projected_score,
            grade: grade.to_string(),
        }),
        whiwa_timeline,
    )
}

/// Builds a concise, human-readable summary message for a Whimpering Wastes scored run.
fn build_whiwa_summary_message(
    floor_name: &str,
    verdict: DiagnosticVerdict,
    summary: &WhiwaScoreSummary,
    findings: &[ExecutionFinding],
) -> String {
    let score = summary.final_score;
    let target_s = summary.target_s_score;
    let grade = &summary.grade;
    let pps = summary.points_per_sec;
    let projected = summary.projected_score;

    match verdict {
        DiagnosticVerdict::Cleared => format!(
            "{floor_name}: WhiWa Grade {grade} — Score {score} / {target_s} cible S ({pps:.1} pts/s, projection {projected})."
        ),
        DiagnosticVerdict::SkillIssueClearable => {
            let hint = findings.first().map_or_else(
                || "Maintenez ce rythme jusqu'à la fin du timer pour valider le rang S.".to_string(),
                |f| f.message.clone(),
            );
            format!(
                "{floor_name}: WhiWa Grade {grade} — Score {score} / {target_s} cible S ({pps:.1} pts/s, projection {projected}). Clearable via exécution : {hint}"
            )
        }
        DiagnosticVerdict::BuildGap => format!(
            "{floor_name}: WhiWa Grade {grade} — Score {score} / {target_s} cible S ({pps:.1} pts/s, projection {projected}). Écart de build/dégâts détecté pour atteindre la cible S."
        ),
        DiagnosticVerdict::InsufficientData => format!(
            "{floor_name}: WhiWa Grade {grade} — Score {score} / {target_s} cible S ({pps:.1} pts/s, projection {projected})."
        ),
    }
}

/// Builds a concise, human-readable summary message for the diagnostic verdict.
#[allow(clippy::too_many_arguments)]
fn build_summary_message(
    floor_name: &str,
    verdict: DiagnosticVerdict,
    observed_dps: f64,
    theoretical_team_dps: Option<f64>,
    required_dps: Option<f64>,
    execution_efficiency_pct: Option<f64>,
    findings: &[ExecutionFinding],
    duration_secs: f64,
    total_inputs: u32,
) -> String {
    match verdict {
        DiagnosticVerdict::Cleared => match required_dps {
            Some(req) => format!(
                "{floor_name}: Cleared / on 3-star pace ({observed_dps:.0} observed DPS vs {req:.0} required DPS)."
            ),
            None => format!("{floor_name}: Cleared ({observed_dps:.0} observed DPS)."),
        },
        DiagnosticVerdict::SkillIssueClearable => {
            let theo = theoretical_team_dps.unwrap_or(0.0);
            let req = required_dps.unwrap_or(0.0);
            let eff = execution_efficiency_pct.unwrap_or(0.0);
            let top_hint = findings.first().map_or_else(
                || "Tighten rotation execution and uptime.".to_string(),
                |f| f.message.clone(),
            );
            format!(
                "{floor_name}: Build is clearable ({theo:.0} theoretical DPS >= {req:.0} required), but observed {observed_dps:.0} DPS ({eff:.1}% efficiency). {top_hint}"
            )
        }
        DiagnosticVerdict::BuildGap => {
            let theo = theoretical_team_dps.unwrap_or(0.0);
            let req = required_dps.unwrap_or(0.0);
            let deficit = (req - theo).max(0.0);
            format!(
                "{floor_name}: Build gap detected — theoretical team DPS ({theo:.0}) is {deficit:.0} DPS below the {req:.0} DPS 3-star requirement. Prioritize Echo, Weapon, or Forte upgrades."
            )
        }
        DiagnosticVerdict::InsufficientData => {
            if duration_secs > 0.0 && total_inputs > 0 {
                format!(
                    "{floor_name}: Captured {total_inputs} inputs over {duration_secs:.1}s (no boss HP telemetry for DPS verdict; rotation and input execution metrics computed)."
                )
            } else {
                format!(
                    "{floor_name}: Insufficient confident telemetry or benchmark data to determine a Build-vs-Skill verdict."
                )
            }
        }
    }
}

/// Analyzes a recorded combat run, reconstructing DPS timelines, on-field shares,
/// execution findings, and a "Build vs Skill" diagnostic verdict.
///
/// # Errors
///
/// Returns [`DomainError::InvalidStat`] when `target_rotation_secs`, `total_boss_hp`,
/// `theoretical_team_dps`, or `three_star_time_limit_secs` contains an invalid or
/// non-finite value.
pub fn analyze_combat_run(input: &RunAnalysisInput) -> Result<RunDiagnosticReport, DomainError> {
    validate_run_input(input)?;

    let mut confident_samples: Vec<&FrameTelemetrySample> = input
        .samples
        .iter()
        .filter(|s| s.confidence.is_finite() && s.confidence >= MIN_CONFIDENT_SAMPLE)
        .collect();
    confident_samples.sort_by_key(|s| s.timestamp_ms);

    let mut sorted_inputs = input.inputs.clone();
    sorted_inputs.sort_by_key(|e| e.timestamp_ms);

    let required_dps = match (input.total_boss_hp, input.three_star_time_limit_secs) {
        (Some(hp), Some(limit)) => Some(hp / f64::from(limit)),
        _ => None,
    };

    let total_inputs = u32::try_from(sorted_inputs.len()).unwrap_or(u32::MAX);
    let dodge_count = u32::try_from(
        sorted_inputs
            .iter()
            .filter(|e| e.action == CombatAction::Dodge)
            .count(),
    )
    .unwrap_or(u32::MAX);

    let has_visual_timeline = confident_samples.len() >= 2;
    let time_span = if has_visual_timeline {
        match (confident_samples.first(), confident_samples.last()) {
            (Some(first), Some(last)) => Some((first.timestamp_ms, last.timestamp_ms)),
            _ => None,
        }
    } else if !sorted_inputs.is_empty() {
        let mut min_ts = sorted_inputs.first().map(|e| e.timestamp_ms);
        let mut max_ts = sorted_inputs.last().map(|e| e.timestamp_ms);
        if let (Some(s_min), Some(s_max)) = (
            input.samples.iter().map(|s| s.timestamp_ms).min(),
            input.samples.iter().map(|s| s.timestamp_ms).max(),
        ) {
            min_ts = Some(min_ts.map_or(s_min, |cur| cur.min(s_min)));
            max_ts = Some(max_ts.map_or(s_max, |cur| cur.max(s_max)));
        }
        match (min_ts, max_ts) {
            (Some(first), Some(last)) if last > first => Some((first, last)),
            _ => None,
        }
    } else {
        None
    };

    let Some((start_ts_ms, end_ts_ms)) = time_span else {
        let fallback_start_ts = sorted_inputs.first().map_or(0, |e| e.timestamp_ms);
        let input_summary = build_input_action_summary(&sorted_inputs, fallback_start_ts, 0.0);
        let boss_hp_remaining_pct = confident_samples
            .last()
            .and_then(|s| s.boss_hp_pct)
            .filter(|hp| hp.is_finite())
            .map_or(100.0, |hp| hp.clamp(0.0, 100.0));
        return Ok(RunDiagnosticReport {
            mode: input.mode,
            floor_name: input.floor_name.clone(),
            duration_secs: 0.0,
            boss_hp_remaining_pct,
            observed_dps: 0.0,
            theoretical_team_dps: input.theoretical_team_dps,
            required_dps,
            execution_efficiency_pct: None,
            pace_delta_secs: None,
            measured_avg_rotation_secs: None,
            target_rotation_secs: input.target_rotation_secs,
            downtime_secs: 0.0,
            dodge_count,
            total_inputs,
            field_segments: Vec::new(),
            field_shares: empty_field_shares(&input.member_names),
            timeline: Vec::new(),
            findings: Vec::new(),
            verdict: DiagnosticVerdict::InsufficientData,
            summary_message: build_summary_message(
                &input.floor_name,
                DiagnosticVerdict::InsufficientData,
                0.0,
                input.theoretical_team_dps,
                required_dps,
                None,
                &[],
                0.0,
                total_inputs,
            ),
            whiwa_summary: None,
            input_summary,
            note: None,
            whiwa_timeline: Vec::new(),
            rotation_cycles: Vec::new(),
            concerto_summary: None,
            run_id: None,
            recording_dir: None,
        });
    };

    let duration_secs = end_ts_ms.saturating_sub(start_ts_ms) as f64 / 1000.0;
    let window_inputs: Vec<InputEvent> = sorted_inputs
        .iter()
        .copied()
        .filter(|e| e.timestamp_ms >= start_ts_ms && e.timestamp_ms <= end_ts_ms)
        .collect();
    let total_inputs = u32::try_from(window_inputs.len()).unwrap_or(u32::MAX);
    let dodge_count = u32::try_from(
        window_inputs
            .iter()
            .filter(|e| e.action == CombatAction::Dodge)
            .count(),
    )
    .unwrap_or(u32::MAX);
    let input_summary = build_input_action_summary(&window_inputs, start_ts_ms, duration_secs);
    if duration_secs <= 0.0 {
        let boss_hp_remaining_pct = confident_samples
            .last()
            .and_then(|s| s.boss_hp_pct)
            .filter(|hp| hp.is_finite())
            .map_or(100.0, |hp| hp.clamp(0.0, 100.0));
        return Ok(RunDiagnosticReport {
            mode: input.mode,
            floor_name: input.floor_name.clone(),
            duration_secs: 0.0,
            boss_hp_remaining_pct,
            observed_dps: 0.0,
            theoretical_team_dps: input.theoretical_team_dps,
            required_dps,
            execution_efficiency_pct: None,
            pace_delta_secs: None,
            measured_avg_rotation_secs: None,
            target_rotation_secs: input.target_rotation_secs,
            downtime_secs: 0.0,
            dodge_count,
            total_inputs,
            field_segments: Vec::new(),
            field_shares: empty_field_shares(&input.member_names),
            timeline: Vec::new(),
            findings: Vec::new(),
            verdict: DiagnosticVerdict::InsufficientData,
            summary_message: build_summary_message(
                &input.floor_name,
                DiagnosticVerdict::InsufficientData,
                0.0,
                input.theoretical_team_dps,
                required_dps,
                None,
                &[],
                0.0,
                total_inputs,
            ),
            whiwa_summary: None,
            input_summary,
            note: None,
            whiwa_timeline: Vec::new(),
            rotation_cycles: Vec::new(),
            concerto_summary: None,
            run_id: None,
            recording_dir: None,
        });
    }

    let timeline = if has_visual_timeline {
        build_timeline(
            &confident_samples,
            start_ts_ms,
            input.total_boss_hp,
            input.three_star_time_limit_secs,
            required_dps,
        )
    } else {
        Vec::new()
    };

    let boss_hp_remaining_pct = if has_visual_timeline {
        timeline.last().map_or(100.0, |p| p.boss_hp_pct)
    } else {
        confident_samples
            .last()
            .and_then(|s| s.boss_hp_pct)
            .filter(|hp| hp.is_finite())
            .map_or(100.0, |hp| hp.clamp(0.0, 100.0))
    };
    let observed_dps = match (input.total_boss_hp, timeline.is_empty()) {
        (Some(hp), false) => (hp * (100.0 - boss_hp_remaining_pct) / 100.0) / duration_secs,
        _ => 0.0,
    };
    let pace_delta_secs = timeline.last().and_then(|p| p.pace_delta_secs);

    let execution_efficiency_pct = match (input.theoretical_team_dps, input.total_boss_hp) {
        (Some(theo), Some(_)) if theo > 0.0 && !timeline.is_empty() => {
            Some((observed_dps / theo) * 100.0)
        }
        _ => None,
    };

    let (field_segments, field_shares, initial_slot) = reconstruct_field_time(
        &confident_samples,
        &sorted_inputs,
        start_ts_ms,
        end_ts_ms,
        &input.member_names,
    );

    let rotation_cycles = extract_rotation_cycles(&field_segments, &window_inputs, start_ts_ms);
    let measured_avg_rotation_secs = if rotation_cycles.is_empty() {
        None
    } else {
        let total: f64 = rotation_cycles.iter().map(|c| c.duration_secs).sum();
        Some(total / rotation_cycles.len() as f64)
    };
    let concerto_summary = build_concerto_summary(
        &confident_samples,
        &field_segments,
        &sorted_inputs,
        start_ts_ms,
        end_ts_ms,
        initial_slot,
    );
    let cadence = analyze_input_cadence(&window_inputs, dodge_count, duration_secs);

    let findings = collect_execution_findings(
        input.target_rotation_secs,
        duration_secs,
        measured_avg_rotation_secs,
        cadence,
        &field_shares,
    );

    let (whiwa_summary, whiwa_timeline) = build_whiwa_score_summary_and_timeline(
        input,
        &confident_samples,
        start_ts_ms,
        duration_secs,
    );

    let within_time_limit = input
        .three_star_time_limit_secs
        .is_none_or(|limit| duration_secs <= f64::from(limit) + FLOAT_EPSILON);

    let (verdict, summary_message) = match input.mode {
        EndgameMode::WhiWa => {
            if let Some(ref summary) = whiwa_summary {
                let can_project =
                    duration_secs + FLOAT_EPSILON >= WHIWA_MIN_PROJECTION_DURATION_SECS;
                let whiwa_verdict = if summary.final_score >= summary.target_s_score {
                    DiagnosticVerdict::Cleared
                } else if (can_project && summary.projected_score >= summary.target_s_score)
                    || !findings.is_empty()
                {
                    DiagnosticVerdict::SkillIssueClearable
                } else if !can_project {
                    DiagnosticVerdict::InsufficientData
                } else {
                    DiagnosticVerdict::BuildGap
                };
                let msg = build_whiwa_summary_message(
                    &input.floor_name,
                    whiwa_verdict,
                    summary,
                    &findings,
                );
                (whiwa_verdict, msg)
            } else {
                // WhiWa run with 0 OCR score reads MUST return InsufficientData, never ToA Cleared.
                let msg = build_summary_message(
                    &input.floor_name,
                    DiagnosticVerdict::InsufficientData,
                    observed_dps,
                    input.theoretical_team_dps,
                    required_dps,
                    execution_efficiency_pct,
                    &findings,
                    duration_secs,
                    total_inputs,
                );
                (DiagnosticVerdict::InsufficientData, msg)
            }
        }
        EndgameMode::Toa => {
            let toa_verdict = if !timeline.is_empty()
                && boss_hp_remaining_pct <= BOSS_CLEARED_HP_PCT + FLOAT_EPSILON
                && within_time_limit
            {
                DiagnosticVerdict::Cleared
            } else if !timeline.is_empty() {
                if let (Some(req), Some(theo)) = (required_dps, input.theoretical_team_dps) {
                    if theo + FLOAT_EPSILON < req {
                        DiagnosticVerdict::BuildGap
                    } else if observed_dps + FLOAT_EPSILON < req {
                        DiagnosticVerdict::SkillIssueClearable
                    } else {
                        DiagnosticVerdict::Cleared
                    }
                } else {
                    DiagnosticVerdict::InsufficientData
                }
            } else {
                DiagnosticVerdict::InsufficientData
            };
            let msg = build_summary_message(
                &input.floor_name,
                toa_verdict,
                observed_dps,
                input.theoretical_team_dps,
                required_dps,
                execution_efficiency_pct,
                &findings,
                duration_secs,
                total_inputs,
            );
            (toa_verdict, msg)
        }
    };

    Ok(RunDiagnosticReport {
        mode: input.mode,
        floor_name: input.floor_name.clone(),
        duration_secs,
        boss_hp_remaining_pct,
        observed_dps,
        theoretical_team_dps: input.theoretical_team_dps,
        required_dps,
        execution_efficiency_pct,
        pace_delta_secs,
        measured_avg_rotation_secs,
        target_rotation_secs: input.target_rotation_secs,
        downtime_secs: cadence.downtime_secs,
        dodge_count,
        total_inputs,
        field_segments,
        field_shares,
        timeline,
        findings,
        verdict,
        summary_message,
        whiwa_summary,
        input_summary,
        note: None,
        whiwa_timeline,
        rotation_cycles,
        concerto_summary,
        run_id: None,
        recording_dir: None,
    })
}

/// Stateful streaming reducer that converts real-time [`InputEvent`] and
/// [`FrameTelemetrySample`] streams into [`LiveOverlaySnapshot`] HUD updates.
#[derive(Debug, Clone)]
pub struct LiveOverlayTracker {
    config: LiveOverlayConfig,
    outro_duration_ms: u64,
    start_ts_ms: Option<u64>,
    last_valid_ts_ms: Option<u64>,
    rotation_start_ts_ms: Option<u64>,
    active_slot: u8,
    visited_slots_mask: u8,
    has_seen_swap_input: bool,
    pending_visual_slot: Option<u8>,
    pending_visual_slot_streak: u8,
    last_swap_input_ms: Option<u64>,
    last_concerto_pct: Option<f64>,
    last_concerto_ts_ms: Option<u64>,
    outro_expires_at_ms: Option<u64>,
    boss_hp_window: VecDeque<f64>,
    boss_hp_upward_streak: u8,
    initial_boss_hp_pct: Option<f64>,
    last_boss_hp_pct: Option<f64>,
    whiwa_score_filter: WhiwaScoreFilter,
    last_valid_timer_secs: Option<f64>,
    last_valid_timer_ts_ms: Option<u64>,
    pending_timer_outlier: Option<f64>,
    pending_timer_outlier_ts_ms: Option<u64>,
    pending_timer_outlier_streak: u8,
    rolling_window: VecDeque<(f64, f64)>,
    last_rolling_dps: f64,
    last_cumulative_dps: f64,
    last_pace_delta_secs: Option<f64>,
    input_count: u32,
    last_action: Option<String>,
}

impl LiveOverlayTracker {
    /// Creates a new [`LiveOverlayTracker`] initialized with `config`.
    ///
    /// Non-finite or non-positive durations fall back to safe defaults (`25.0s` target
    /// rotation and `14.0s` Outro buff duration).
    #[must_use]
    pub fn new(mut config: LiveOverlayConfig) -> Self {
        if !config.target_rotation_secs.is_finite() || config.target_rotation_secs <= 0.0 {
            config.target_rotation_secs = DEFAULT_TARGET_ROTATION_SECS;
        }
        if !config.outro_buff_duration_secs.is_finite() || config.outro_buff_duration_secs <= 0.0 {
            config.outro_buff_duration_secs = DEFAULT_OUTRO_BUFF_SECS;
        }
        if let Some(hp) = config.total_boss_hp {
            if !hp.is_finite() || hp <= 0.0 {
                config.total_boss_hp = None;
            }
        }
        if config.three_star_time_limit_secs == Some(0) {
            config.three_star_time_limit_secs = None;
        }

        let outro_duration_ms = (config.outro_buff_duration_secs * 1000.0).round() as u64;

        Self {
            config,
            outro_duration_ms,
            start_ts_ms: None,
            last_valid_ts_ms: None,
            rotation_start_ts_ms: None,
            active_slot: 1,
            visited_slots_mask: 1u8 << 1,
            has_seen_swap_input: false,
            pending_visual_slot: None,
            pending_visual_slot_streak: 0,
            last_swap_input_ms: None,
            last_concerto_pct: None,
            last_concerto_ts_ms: None,
            outro_expires_at_ms: None,
            boss_hp_window: VecDeque::with_capacity(BOSS_HP_MEDIAN_WINDOW),
            boss_hp_upward_streak: 0,
            initial_boss_hp_pct: None,
            last_boss_hp_pct: None,
            whiwa_score_filter: WhiwaScoreFilter::new(),
            last_valid_timer_secs: None,
            last_valid_timer_ts_ms: None,
            pending_timer_outlier: None,
            pending_timer_outlier_ts_ms: None,
            pending_timer_outlier_streak: 0,
            rolling_window: VecDeque::new(),
            last_rolling_dps: 0.0,
            last_cumulative_dps: 0.0,
            last_pace_delta_secs: None,
            input_count: 0,
            last_action: None,
        }
    }

    /// Returns the total number of combat inputs ingested by this tracker so far.
    #[must_use]
    pub const fn input_count(&self) -> u32 {
        self.input_count
    }

    /// Returns the human-readable label of the most recently ingested combat input, if any.
    #[must_use]
    pub fn last_action(&self) -> Option<&str> {
        self.last_action.as_deref()
    }

    /// Processes a read-only combat input event.
    ///
    /// Valid `CombatAction::Swap(1..=3)` transitions update the active slot, trigger the
    /// Outro buff countdown when Concerto was `>= 90%` within the last `1_500ms`, and reset
    /// the rotation timer on returns to slot 1 using the unified 2-slot / 3-slot rule.
    pub fn ingest_input(&mut self, event: InputEvent) {
        self.input_count = self.input_count.saturating_add(1);
        self.last_action = Some(event.action.label());
        if let CombatAction::Swap(new_slot) = event.action {
            if !is_valid_slot(new_slot) {
                return;
            }
            self.has_seen_swap_input = true;
            self.last_swap_input_ms = Some(event.timestamp_ms);
            self.pending_visual_slot = None;
            self.pending_visual_slot_streak = 0;
            if new_slot != self.active_slot {
                self.apply_slot_transition(new_slot, event.timestamp_ms);
            }
        }
    }

    /// Processes a single captured [`FrameTelemetrySample`] and returns the updated
    /// [`LiveOverlaySnapshot`].
    ///
    /// Frames with non-finite confidence or `confidence < 0.5` are ignored without mutating
    /// DPS, HP, timer, or buff state and return `status = "DEGRADED"`.
    pub fn ingest_sample(&mut self, sample: FrameTelemetrySample) -> LiveOverlaySnapshot {
        let raw_timer_secs = sample
            .timer_remaining_secs
            .filter(|t| t.is_finite() && *t >= 0.0);

        if !sample.confidence.is_finite() || sample.confidence < MIN_CONFIDENT_SAMPLE {
            let safe_confidence = if sample.confidence.is_finite() {
                sample.confidence.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let frozen_ts = self.last_valid_ts_ms.unwrap_or(0);
            return LiveOverlaySnapshot {
                status: "DEGRADED".to_string(),
                elapsed_secs: self.elapsed_secs_at(frozen_ts),
                boss_hp_pct: self.last_boss_hp_pct,
                active_slot: self.active_slot,
                rolling_dps: self.last_rolling_dps,
                cumulative_dps: self.last_cumulative_dps,
                pace_delta_secs: self.last_pace_delta_secs,
                current_rotation_secs: self.current_rotation_secs_at(frozen_ts),
                outro_buff_remaining_secs: self.outro_remaining_secs_at(frozen_ts),
                confidence: safe_confidence,
                input_count: self.input_count,
                last_action: self.last_action.clone(),
                whiwa_score: self.whiwa_score_filter.current_score(),
                timer_remaining_secs: self.last_valid_timer_secs,
                raw_timer_ocr: None,
                concerto_pct: self.last_concerto_pct,
                mode: self.config.mode,
            };
        }

        let now_ms = sample.timestamp_ms;
        let prev_valid_dt_ms = self
            .last_valid_ts_ms
            .map(|prev| now_ms.saturating_sub(prev));
        let is_first_sample = self.start_ts_ms.is_none();
        if is_first_sample {
            self.start_ts_ms = Some(now_ms);
            self.rotation_start_ts_ms = Some(now_ms);
            if let Some(slot) = sample.active_slot.filter(|&s| is_valid_slot(s)) {
                if self.last_swap_input_ms.is_none() {
                    self.active_slot = slot;
                    self.visited_slots_mask |= 1u8 << slot;
                }
            }
        }

        // Expire stale Concerto readings after `CONCERTO_SWAP_LOOKBACK_MS` (1_500ms) so live
        // Outro triggers match offline Concerto discipline.
        if let Some(c_ts) = self.last_concerto_ts_ms {
            if now_ms.saturating_sub(c_ts) > CONCERTO_SWAP_LOOKBACK_MS {
                self.last_concerto_pct = None;
                self.last_concerto_ts_ms = None;
            }
        }

        let visual_suppressed = self
            .last_swap_input_ms
            .is_some_and(|swap_ts| now_ms.saturating_sub(swap_ts) <= SWAP_VISUAL_SETTLE_MS);

        if !is_first_sample {
            if self.has_seen_swap_input {
                let visual_cooldown_elapsed = self.last_swap_input_ms.is_none_or(|swap_ts| {
                    now_ms.saturating_sub(swap_ts) >= SWAP_AUTHORITATIVE_VISUAL_COOLDOWN_MS
                });
                match sample.active_slot.filter(|&s| is_valid_slot(s)) {
                    Some(slot)
                        if slot != self.active_slot
                            && sample.confidence >= VISUAL_SLOT_DEBOUNCE_CONFIDENCE
                            && visual_cooldown_elapsed =>
                    {
                        if self.pending_visual_slot == Some(slot) {
                            self.pending_visual_slot_streak =
                                self.pending_visual_slot_streak.saturating_add(1);
                        } else {
                            self.pending_visual_slot = Some(slot);
                            self.pending_visual_slot_streak = 1;
                        }
                        if self.pending_visual_slot_streak >= SWAP_AUTHORITATIVE_VISUAL_STREAK {
                            self.pending_visual_slot = None;
                            self.pending_visual_slot_streak = 0;
                            self.apply_slot_transition(slot, now_ms);
                        }
                    }
                    _ => {
                        self.pending_visual_slot = None;
                        self.pending_visual_slot_streak = 0;
                    }
                }
            } else {
                match sample.active_slot.filter(|&s| is_valid_slot(s)) {
                    Some(slot) if slot != self.active_slot && !visual_suppressed => {
                        let needs_debounce = sample.confidence < VISUAL_SLOT_DEBOUNCE_CONFIDENCE
                            || prev_valid_dt_ms
                                .is_some_and(|dt| dt <= VISUAL_SLOT_DEBOUNCE_MAX_DT_MS);
                        if !needs_debounce || self.pending_visual_slot == Some(slot) {
                            self.pending_visual_slot = None;
                            self.pending_visual_slot_streak = 0;
                            self.apply_slot_transition(slot, now_ms);
                        } else {
                            self.pending_visual_slot = Some(slot);
                            self.pending_visual_slot_streak = 1;
                        }
                    }
                    _ => {
                        self.pending_visual_slot = None;
                        self.pending_visual_slot_streak = 0;
                    }
                }
            }
        }

        if let Some(raw_concerto) = sample.concerto_pct.filter(|c| c.is_finite()) {
            let clamped = raw_concerto.clamp(0.0, 100.0);
            let stale_post_swap_frame = visual_suppressed
                && sample
                    .active_slot
                    .is_some_and(|s| is_valid_slot(s) && s != self.active_slot);
            if !stale_post_swap_frame {
                self.last_concerto_pct = Some(clamped);
                self.last_concerto_ts_ms = Some(now_ms);
            }
        }

        if self.config.mode != Some(EndgameMode::Toa) {
            let _ = self
                .whiwa_score_filter
                .ingest(sample.whiwa_score, now_ms, false);
        } else {
            self.whiwa_score_filter.reset();
        }

        let validated_timer_secs = self.filter_live_timer(raw_timer_secs, now_ms);

        let effective_ts = self
            .last_valid_ts_ms
            .map_or(now_ms, |prev| prev.max(now_ms));
        self.last_valid_ts_ms = Some(effective_ts);

        let elapsed_secs = self.elapsed_secs_at(effective_ts);

        if let Some(raw_hp) = sample.boss_hp_pct.filter(|hp| hp.is_finite()) {
            let boss_hp_pct = self.smooth_boss_hp(raw_hp.clamp(0.0, 100.0));
            self.last_boss_hp_pct = Some(boss_hp_pct);
            let _ = self.initial_boss_hp_pct.get_or_insert(boss_hp_pct);
        }

        // Recompute cumulative DPS, rolling DPS (evicting entries strictly older than 5.0s),
        // and pace delta on EVERY confident tick, even when `sample.boss_hp_pct` is `None`.
        if let Some(boss_hp_pct) = self.last_boss_hp_pct {
            let baseline_hp_pct = self.initial_boss_hp_pct.unwrap_or(100.0);
            let damage_dealt = self.config.total_boss_hp.map_or(0.0, |hp| {
                hp * (baseline_hp_pct - boss_hp_pct).max(0.0) / 100.0
            });

            self.last_cumulative_dps = if elapsed_secs > 0.0 {
                damage_dealt / elapsed_secs
            } else {
                0.0
            };

            let updated_window = match self.rolling_window.back_mut() {
                Some((last_t, last_dmg)) if (elapsed_secs - *last_t).abs() <= FLOAT_EPSILON => {
                    *last_dmg = damage_dealt;
                    true
                }
                Some((last_t, _)) if elapsed_secs < *last_t => false,
                _ => {
                    self.rolling_window.push_back((elapsed_secs, damage_dealt));
                    true
                }
            };
            if updated_window {
                let cutoff = elapsed_secs - ROLLING_WINDOW_SECS - FLOAT_EPSILON;
                while self.rolling_window.len() > 1
                    && self
                        .rolling_window
                        .front()
                        .is_some_and(|(t, _)| *t < cutoff)
                {
                    let _ = self.rolling_window.pop_front();
                }
            }

            self.last_rolling_dps = match (self.rolling_window.front(), self.rolling_window.back())
            {
                (Some(&(anchor_t, anchor_dmg)), Some(&(cur_t, cur_dmg))) => {
                    let dt = cur_t - anchor_t;
                    if dt > 0.0 {
                        let denom = if dt < 0.5 { dt.max(1.0) } else { dt };
                        ((cur_dmg - anchor_dmg).max(0.0)) / denom
                    } else {
                        0.0
                    }
                }
                _ => 0.0,
            };

            self.last_pace_delta_secs = compute_pace_delta_secs(
                boss_hp_pct,
                elapsed_secs,
                self.config.total_boss_hp,
                self.config.three_star_time_limit_secs,
            );
        }

        LiveOverlaySnapshot {
            status: "ACTIVE".to_string(),
            elapsed_secs,
            boss_hp_pct: self.last_boss_hp_pct,
            active_slot: self.active_slot,
            rolling_dps: self.last_rolling_dps,
            cumulative_dps: self.last_cumulative_dps,
            pace_delta_secs: self.last_pace_delta_secs,
            current_rotation_secs: self.current_rotation_secs_at(effective_ts),
            outro_buff_remaining_secs: self.outro_remaining_secs_at(effective_ts),
            confidence: sample.confidence.clamp(0.0, 1.0),
            input_count: self.input_count,
            last_action: self.last_action.clone(),
            whiwa_score: self.whiwa_score_filter.current_score(),
            timer_remaining_secs: validated_timer_secs,
            raw_timer_ocr: None,
            concerto_pct: self.last_concerto_pct,
            mode: self.config.mode,
        }
    }

    /// Validates incoming `timer_remaining_secs` against `-1.0 s/s` monotonic bounds so single-frame
    /// upward OCR spikes (`280s -> 530s`) and steep downward plunges (`280s -> 100s`) are never
    /// surfaced on the live overlay HUD.
    fn filter_live_timer(&mut self, raw_timer_secs: Option<f64>, now_ms: u64) -> Option<f64> {
        let Some(t) = raw_timer_secs else {
            self.pending_timer_outlier = None;
            self.pending_timer_outlier_ts_ms = None;
            self.pending_timer_outlier_streak = 0;
            return None;
        };

        let Some(prev) = self.last_valid_timer_secs else {
            self.last_valid_timer_secs = Some(t);
            self.last_valid_timer_ts_ms = Some(now_ms);
            return Some(t);
        };

        let dt = self.last_valid_timer_ts_ms.map_or(0.0, |prev_ts| {
            now_ms.saturating_sub(prev_ts) as f64 / 1000.0
        });
        let expected = (prev - dt).max(0.0);
        let is_upward_outlier = t > prev + 0.5 + FLOAT_EPSILON;
        let is_downward_plunge = t < expected - (1.5 + 0.2 * dt) - FLOAT_EPSILON;

        if !is_upward_outlier && !is_downward_plunge {
            self.last_valid_timer_secs = Some(t);
            self.last_valid_timer_ts_ms = Some(now_ms);
            self.pending_timer_outlier = None;
            self.pending_timer_outlier_ts_ms = None;
            self.pending_timer_outlier_streak = 0;
            return Some(t);
        }

        let required_streak = if is_upward_outlier {
            AUTO_RUN_UPWARD_RESET_STREAK
        } else {
            2
        };

        let consistent = match (self.pending_timer_outlier, self.pending_timer_outlier_ts_ms) {
            (Some(pending), Some(pending_ts)) => {
                let dt_p = now_ms.saturating_sub(pending_ts) as f64 / 1000.0;
                let exp_p = (pending - dt_p).max(0.0);
                t <= pending + 0.5 + FLOAT_EPSILON
                    && t >= exp_p - (1.5 + 0.2 * dt_p) - FLOAT_EPSILON
            }
            _ => false,
        };

        if consistent {
            self.pending_timer_outlier_streak = self.pending_timer_outlier_streak.saturating_add(1);
            self.pending_timer_outlier = Some(t);
            self.pending_timer_outlier_ts_ms = Some(now_ms);
        } else {
            self.pending_timer_outlier = Some(t);
            self.pending_timer_outlier_ts_ms = Some(now_ms);
            self.pending_timer_outlier_streak = 1;
        }

        if self.pending_timer_outlier_streak >= required_streak {
            self.last_valid_timer_secs = Some(t);
            self.last_valid_timer_ts_ms = Some(now_ms);
            self.pending_timer_outlier = None;
            self.pending_timer_outlier_ts_ms = None;
            self.pending_timer_outlier_streak = 0;
            Some(t)
        } else {
            // Suppress unconfirmed outlier; keep surfacing the last validated timer value.
            self.last_valid_timer_secs
        }
    }

    /// Applies monotonic anti-glitch smoothing to incoming `boss_hp_pct` readings so 1-2 frame
    /// VFX flashes (spiking up or plunging sharply) do not corrupt live HP%, rolling DPS, or
    /// pace delta while steady combat drops remain zero-lag.
    fn smooth_boss_hp(&mut self, raw_clamped: f64) -> f64 {
        smooth_boss_hp_sample(
            &mut self.boss_hp_window,
            &mut self.boss_hp_upward_streak,
            self.last_boss_hp_pct,
            raw_clamped,
        )
    }

    fn apply_slot_transition(&mut self, new_slot: u8, ts_ms: u64) {
        let concerto_fresh = self
            .last_concerto_ts_ms
            .is_some_and(|c_ts| ts_ms.saturating_sub(c_ts) <= CONCERTO_SWAP_LOOKBACK_MS);
        if concerto_fresh
            && self
                .last_concerto_pct
                .is_some_and(|c| c + FLOAT_EPSILON >= OUTRO_CONCERTO_THRESHOLD_PCT)
        {
            self.outro_expires_at_ms = Some(ts_ms.saturating_add(self.outro_duration_ms));
            self.last_concerto_pct = Some(0.0);
            self.last_concerto_ts_ms = Some(ts_ms);
        }

        self.visited_slots_mask |= 1u8 << new_slot;

        if new_slot == 1 {
            if let Some(rot_start) = self.rotation_start_ts_ms {
                let elapsed_rot = ts_ms.saturating_sub(rot_start) as f64 / 1000.0;
                if is_complete_rotation_return(
                    elapsed_rot,
                    self.visited_slots_mask.count_ones() as usize,
                ) {
                    self.rotation_start_ts_ms = Some(ts_ms);
                    self.visited_slots_mask = 1u8 << 1;
                }
            }
        }

        self.active_slot = new_slot;
    }

    fn elapsed_secs_at(&self, ts_ms: u64) -> f64 {
        self.start_ts_ms
            .map_or(0.0, |start| ts_ms.saturating_sub(start) as f64 / 1000.0)
    }

    fn current_rotation_secs_at(&self, ts_ms: u64) -> f64 {
        self.rotation_start_ts_ms
            .map_or(0.0, |start| ts_ms.saturating_sub(start) as f64 / 1000.0)
    }

    fn outro_remaining_secs_at(&self, ts_ms: u64) -> f64 {
        self.outro_expires_at_ms
            .map_or(0.0, |expires| expires.saturating_sub(ts_ms) as f64 / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_members() -> [String; 3] {
        [
            "Camellya".to_string(),
            "Sanhua".to_string(),
            "Shorekeeper".to_string(),
        ]
    }

    fn sample(
        timestamp_ms: u64,
        boss_hp_pct: Option<f64>,
        active_slot: Option<u8>,
        concerto_pct: Option<f64>,
        confidence: f64,
    ) -> FrameTelemetrySample {
        FrameTelemetrySample {
            timestamp_ms,
            boss_hp_pct,
            timer_remaining_secs: None,
            active_slot,
            concerto_pct,
            whiwa_score: None,
            confidence,
        }
    }

    #[test]
    fn skill_issue_clearable_verdict_with_long_rotations_and_downtime_findings() {
        // Boss has 3,600,000 HP, 120s 3-star limit => required DPS = 30,000.
        // Theoretical team DPS = 38,000 (clearly clearable!), but over 96s only 64% HP is dealt
        // => observed DPS = 2,304,000 / 96 = 24,000 DPS (< 30,000).
        let mut samples = Vec::new();
        for sec in 0..=96u64 {
            let hp = 100.0 - (sec as f64 / 96.0) * 64.0;
            // Three slow 32s rotations (target 25s => 32 > 25 * 1.12 = 28s).
            // Within each 32s cycle: slot 1 for 10s, slot 2 for 14s (~43.75% > 38%), slot 3 for 8s.
            let phase = sec % 32;
            let active_slot = if phase < 10 {
                1
            } else if phase < 24 {
                2
            } else {
                3
            };
            samples.push(sample(
                sec * 1_000,
                Some(hp),
                Some(active_slot),
                Some(50.0),
                0.95,
            ));
        }

        // Sparse offensive inputs with several 6s dead gaps => > 15% downtime (> 14.4s).
        // Also 2 Liberation casts spaced 40s apart (> 25 * 1.35 = 33.75s) => PotentialErDeficit.
        let mut inputs = vec![
            InputEvent {
                timestamp_ms: 0,
                action: CombatAction::Liberation,
            },
            InputEvent {
                timestamp_ms: 1_000,
                action: CombatAction::BasicAttack,
            },
            InputEvent {
                timestamp_ms: 7_000,
                action: CombatAction::Skill,
            }, // 6s gap
            InputEvent {
                timestamp_ms: 8_000,
                action: CombatAction::BasicAttack,
            },
            InputEvent {
                timestamp_ms: 14_000,
                action: CombatAction::BasicAttack,
            }, // 6s gap
            InputEvent {
                timestamp_ms: 15_000,
                action: CombatAction::Echo,
            },
            InputEvent {
                timestamp_ms: 21_000,
                action: CombatAction::BasicAttack,
            }, // 6s gap
            InputEvent {
                timestamp_ms: 40_000,
                action: CombatAction::Liberation,
            }, // 19s gap & 40s Lib gap
        ];
        // Add 6 dodges to trigger ExcessiveDodging (6 / 8 offensive = 75% > 25%).
        for i in 0..6u64 {
            inputs.push(InputEvent {
                timestamp_ms: 2_000 + i * 500,
                action: CombatAction::Dodge,
            });
        }

        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Hazard Tower Floor 2".to_string(),
            total_boss_hp: Some(3_600_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(38_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs,
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("valid analysis");
        assert_eq!(report.verdict, DiagnosticVerdict::SkillIssueClearable);
        assert!((report.duration_secs - 96.0).abs() < 1e-6);
        assert!((report.required_dps.expect("req dps") - 30_000.0).abs() < 1e-6);
        assert!((report.observed_dps - 24_000.0).abs() < 1e-3);
        assert!(
            (report.execution_efficiency_pct.expect("eff") - (24_000.0 / 38_000.0 * 100.0)).abs()
                < 1e-3
        );
        assert!(report.pace_delta_secs.expect("pace") < 0.0);
        assert!((report.measured_avg_rotation_secs.expect("avg rot") - 32.0).abs() < 1e-6);
        assert!(report.downtime_secs > 15.0);
        assert_eq!(report.dodge_count, 6);

        let kinds: Vec<ExecutionFindingKind> = report.findings.iter().map(|f| f.kind).collect();
        assert!(kinds.contains(&ExecutionFindingKind::RotationTooLong));
        assert!(kinds.contains(&ExecutionFindingKind::ExcessiveDowntime));
        assert!(kinds.contains(&ExecutionFindingKind::ExcessiveDodging));
        assert!(kinds.contains(&ExecutionFindingKind::SupportFieldTimeHigh));
        assert!(kinds.contains(&ExecutionFindingKind::PotentialErDeficit));
    }

    #[test]
    fn build_gap_verdict_when_theoretical_dps_below_required() {
        // Boss 4,800,000 HP, 120s limit => 40,000 required DPS.
        // Theoretical team DPS is only 31,000 => BuildGap even with near-perfect execution.
        let samples = vec![
            sample(0, Some(100.0), Some(1), Some(0.0), 0.98),
            sample(30_000, Some(80.625), Some(1), Some(50.0), 0.98),
            sample(60_000, Some(61.25), Some(2), Some(80.0), 0.98),
            sample(120_000, Some(22.5), Some(1), Some(30.0), 0.98),
        ];

        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Overdrive Zone".to_string(),
            total_boss_hp: Some(4_800_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(31_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs: vec![],
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("valid analysis");
        assert_eq!(report.verdict, DiagnosticVerdict::BuildGap);
        assert!((report.observed_dps - 31_000.0).abs() < 1e-3);
        assert!((report.required_dps.expect("req") - 40_000.0).abs() < 1e-6);
        assert!(report.summary_message.contains("Build gap"));
    }

    #[test]
    fn cleared_verdict_when_boss_hp_reaches_zero_within_time_limit() {
        let mut samples = Vec::new();
        for sec in 0..=90u64 {
            let hp = 100.0 - (sec as f64 / 90.0) * 100.0;
            samples.push(sample(sec * 1_000, Some(hp), Some(1), Some(40.0), 0.99));
        }

        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Echoing Tower Floor 4".to_string(),
            total_boss_hp: Some(3_600_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(42_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs: vec![],
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("valid analysis");
        assert_eq!(report.verdict, DiagnosticVerdict::Cleared);
        assert!((report.boss_hp_remaining_pct - 0.0).abs() < 1e-9);
        assert!((report.observed_dps - 40_000.0).abs() < 1e-3);
        // At 0% HP after 90s on a 120s limit => 30s ahead of 3-star pace!
        assert!((report.pace_delta_secs.expect("pace") - 30.0).abs() < 1e-6);
        assert!(report.findings.is_empty());
    }

    #[test]
    fn degraded_low_confidence_frames_are_filtered_without_corrupting_dps() {
        // True progression: 100% -> 80% over 10s on 1,000,000 HP boss => 20,000 DPS.
        // Inject corrupt low-confidence and NaN-confidence frames with wild HP readings.
        let samples = vec![
            sample(0, Some(100.0), Some(1), Some(0.0), 0.95),
            sample(2_000, Some(5.0), Some(3), Some(99.0), 0.20), // degraded!
            sample(5_000, Some(90.0), Some(1), Some(45.0), 0.90),
            sample(7_000, Some(0.0), Some(2), Some(100.0), f64::NAN), // NaN confidence!
            sample(8_000, Some(0.0), Some(2), Some(100.0), 0.49),     // just below 0.5!
            sample(10_000, Some(80.0), Some(1), Some(80.0), 0.92),
        ];

        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Resonant Tower Floor 1".to_string(),
            total_boss_hp: Some(1_000_000.0),
            three_star_time_limit_secs: Some(60),
            theoretical_team_dps: Some(25_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs: vec![],
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("valid analysis");
        assert_eq!(report.timeline.len(), 3);
        assert!((report.boss_hp_remaining_pct - 80.0).abs() < 1e-9);
        assert!((report.observed_dps - 20_000.0).abs() < 1e-6);
        assert_eq!(report.field_segments.len(), 1);
        assert_eq!(report.field_segments[0].slot, 1);
        assert!((report.field_shares[0].share_pct - 100.0).abs() < 1e-6);
    }

    #[test]
    fn insufficient_data_returned_cleanly_for_too_few_confident_samples() {
        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Hazard Tower Floor 1".to_string(),
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(30_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                sample(0, Some(100.0), Some(1), None, 0.9),
                sample(5_000, Some(90.0), Some(1), None, 0.3),
            ],
            inputs: vec![],
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("clean insufficient data");
        assert_eq!(report.verdict, DiagnosticVerdict::InsufficientData);
        assert_eq!(report.duration_secs, 0.0);
        assert_eq!(report.observed_dps, 0.0);
        assert!(report.timeline.is_empty());
        assert_eq!(report.field_shares.len(), 3);
    }

    #[test]
    fn invalid_run_parameters_return_domain_error() {
        let mut input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Test".to_string(),
            total_boss_hp: Some(1_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(25_000.0),
            target_rotation_secs: 0.0,
            member_names: default_members(),
            samples: vec![],
            inputs: vec![],
            whiwa_target_s_score: None,
        };
        assert!(matches!(
            analyze_combat_run(&input),
            Err(DomainError::InvalidStat {
                field: "target_rotation_secs",
                ..
            })
        ));

        input.target_rotation_secs = 25.0;
        input.total_boss_hp = Some(-100.0);
        assert!(matches!(
            analyze_combat_run(&input),
            Err(DomainError::InvalidStat {
                field: "total_boss_hp",
                ..
            })
        ));

        input.total_boss_hp = Some(1_000_000.0);
        input.theoretical_team_dps = Some(f64::NAN);
        assert!(matches!(
            analyze_combat_run(&input),
            Err(DomainError::InvalidStat {
                field: "theoretical_team_dps",
                ..
            })
        ));

        input.theoretical_team_dps = Some(25_000.0);
        input.three_star_time_limit_secs = Some(0);
        assert!(matches!(
            analyze_combat_run(&input),
            Err(DomainError::InvalidStat {
                field: "three_star_time_limit_secs",
                ..
            })
        ));
    }

    #[test]
    fn quickswap_micro_blips_under_eight_seconds_do_not_skew_rotation_estimate() {
        // Slot 1 starts at 0s, quickswaps to slot 2 at 3s..5s and back to slot 1 at 5s (< 8s blip),
        // then does full support cycle at 12s..26s and returns to slot 1 at 26s (26.0s rotation!).
        let samples = vec![
            sample(0, Some(100.0), Some(1), None, 0.95),
            sample(30_000, Some(70.0), Some(1), None, 0.95),
        ];
        let inputs = vec![
            InputEvent {
                timestamp_ms: 3_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 5_000,
                action: CombatAction::Swap(1),
            },
            InputEvent {
                timestamp_ms: 12_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 19_000,
                action: CombatAction::Swap(3),
            },
            InputEvent {
                timestamp_ms: 26_000,
                action: CombatAction::Swap(1),
            },
        ];
        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Quickswap Test".to_string(),
            total_boss_hp: Some(1_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(30_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs,
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("valid analysis");
        assert!((report.measured_avg_rotation_secs.expect("avg rot") - 26.0).abs() < 1e-6);
        assert!(report
            .findings
            .iter()
            .all(|f| f.kind != ExecutionFindingKind::RotationTooLong));
    }

    #[test]
    fn live_overlay_tracker_streams_dps_outro_countdown_and_handles_degraded_frames() {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            total_boss_hp: Some(1_000_000.0),
            three_star_time_limit_secs: Some(100),
            target_rotation_secs: 25.0,
            outro_buff_duration_secs: 14.0,
            mode: Some(EndgameMode::Toa),
        });

        // Tick 0: fight start at 100% HP, slot 1, 20% Concerto.
        let s0 = tracker.ingest_sample(sample(1_000, Some(100.0), Some(1), Some(20.0), 0.95));
        assert_eq!(s0.status, "ACTIVE");
        assert_eq!(s0.elapsed_secs, 0.0);
        assert_eq!(s0.active_slot, 1);
        assert_eq!(s0.outro_buff_remaining_secs, 0.0);

        // Tick 1..5: steady 2% HP/sec (20,000 DPS), Concerto builds up to 95% at t = 6_000 (elapsed 5s).
        for sec in 1..=5u64 {
            let hp = 100.0 - (sec as f64) * 2.0;
            let concerto = if sec == 5 { 95.0 } else { 30.0 };
            let snap = tracker.ingest_sample(sample(
                1_000 + sec * 1_000,
                Some(hp),
                Some(1),
                Some(concerto),
                0.96,
            ));
            assert_eq!(snap.status, "ACTIVE");
            assert!((snap.cumulative_dps - 20_000.0).abs() < 1e-3);
            assert!((snap.rolling_dps - 20_000.0).abs() < 1e-3);
            // 2% HP/s on 100s limit => 2s expected per 1s elapsed => ahead of pace!
            assert!((snap.pace_delta_secs.expect("pace") - sec as f64).abs() < 1e-6);
        }

        // High-Concerto swap to slot 2 at t = 6_000 triggers 14.0s Outro countdown!
        tracker.ingest_input(InputEvent {
            timestamp_ms: 6_000,
            action: CombatAction::Swap(2),
        });

        // Degraded frame at t = 8_000 with corrupt 0% HP must be ignored and report DEGRADED.
        let degraded = tracker.ingest_sample(sample(8_000, Some(0.0), Some(3), Some(0.0), 0.25));
        assert_eq!(degraded.status, "DEGRADED");
        assert_eq!(degraded.boss_hp_pct, Some(90.0));
        assert_eq!(degraded.active_slot, 2);
        assert!((degraded.rolling_dps - 20_000.0).abs() < 1e-3);
        assert!((degraded.confidence - 0.25).abs() < 1e-6);

        // Confident frame at t = 10_000 (4s after swap at 6_000 => 10.0s remaining on 14.0s Outro!).
        // Burst phase: HP drops from 90% at 6_000 to 70% at 10_000 (200k dmg over 4s).
        let s_burst = tracker.ingest_sample(sample(10_000, Some(70.0), Some(2), Some(15.0), 0.94));
        assert_eq!(s_burst.status, "ACTIVE");
        assert_eq!(s_burst.active_slot, 2);
        assert!((s_burst.outro_buff_remaining_secs - 10.0).abs() < 1e-6);
        assert!((s_burst.current_rotation_secs - 9.0).abs() < 1e-6);
        // Rolling window [4s, 9s] => at elapsed 4s HP was 92% (80k dmg), at elapsed 9s HP is 70% (300k dmg)
        // => 220k / 5s = 44,000 rolling DPS!
        assert!((s_burst.rolling_dps - 44_000.0).abs() < 1e-3);

        // Return to slot 1 at t = 21_000 (elapsed 20s >= 8s => rotation timer resets!).
        // Outro expired at 20_000 => outro_buff_remaining_secs == 0.0.
        tracker.ingest_input(InputEvent {
            timestamp_ms: 21_000,
            action: CombatAction::Swap(1),
        });
        let s_rot_reset =
            tracker.ingest_sample(sample(22_000, Some(50.0), Some(1), Some(10.0), 0.97));
        assert_eq!(s_rot_reset.status, "ACTIVE");
        assert_eq!(s_rot_reset.active_slot, 1);
        assert_eq!(s_rot_reset.outro_buff_remaining_secs, 0.0);
        assert!((s_rot_reset.current_rotation_secs - 1.0).abs() < 1e-6);
    }

    #[test]
    fn live_overlay_visual_swap_triggers_outro_once_and_consumes_concerto() {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig::default());

        let s0 = tracker.ingest_sample(sample(0, Some(100.0), Some(1), Some(92.0), 0.95));
        assert_eq!(s0.outro_buff_remaining_secs, 0.0);

        // Visual swap 1 -> 2 within 1500ms Concerto lookback (> 500ms visual debounce) triggers
        // 14s Outro and consumes Concerto.
        let s1 = tracker.ingest_sample(sample(1_000, Some(95.0), Some(2), None, 0.95));
        assert_eq!(s1.active_slot, 2);
        assert!((s1.outro_buff_remaining_secs - 14.0).abs() < 1e-6);

        // Subsequent visual swap 2 -> 3 at t = 5_000 with `concerto_pct: None` must NOT
        // re-trigger Outro back to 14s; it should continue counting down to 10s.
        let s2 = tracker.ingest_sample(sample(5_000, Some(90.0), Some(3), None, 0.95));
        assert_eq!(s2.active_slot, 3);
        assert!((s2.outro_buff_remaining_secs - 10.0).abs() < 1e-6);
    }

    #[test]
    fn slow_clear_past_three_star_limit_diagnoses_skill_issue_clearable() {
        // Boss HP drops to 0%, but takes 150s vs 120s 3-star limit:
        // required DPS = 30,000, theoretical = 36,000, observed = 24,000 => SkillIssueClearable.
        let samples = vec![
            sample(150_000, Some(0.0), Some(1), None, 0.95), // intentionally unsorted
            sample(0, Some(100.0), Some(1), None, 0.95),
        ];
        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Hazard Tower Floor 2".to_string(),
            total_boss_hp: Some(3_600_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(36_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs: vec![],
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("valid analysis");
        assert_eq!(report.verdict, DiagnosticVerdict::SkillIssueClearable);
        assert!((report.observed_dps - 24_000.0).abs() < 1e-3);
        assert!((report.pace_delta_secs.expect("pace") - (-30.0)).abs() < 1e-6);
    }

    #[test]
    fn whiwa_run_without_boss_hp_benchmark_produces_clean_insufficient_data_without_nans() {
        let samples = vec![
            FrameTelemetrySample {
                timestamp_ms: 0,
                boss_hp_pct: None,
                timer_remaining_secs: Some(120.0),
                active_slot: Some(1),
                concerto_pct: Some(0.0),
                whiwa_score: None,
                confidence: 0.95,
            },
            FrameTelemetrySample {
                timestamp_ms: 60_000,
                boss_hp_pct: None,
                timer_remaining_secs: Some(60.0),
                active_slot: Some(2),
                concerto_pct: Some(50.0),
                whiwa_score: None,
                confidence: 0.95,
            },
        ];
        let input = RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "Infinite Torrents".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: None,
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs: vec![],
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("valid analysis");
        assert_eq!(report.mode, EndgameMode::WhiWa);
        assert_eq!(report.verdict, DiagnosticVerdict::InsufficientData);
        assert!(report.whiwa_summary.is_none());
        assert!(report.observed_dps.is_finite());
        assert_eq!(report.observed_dps, 0.0);
        assert_eq!(report.duration_secs, 60.0);
    }

    #[test]
    fn whiwa_score_grade_thresholds_and_cleared_verdicts_default_targets() {
        let make_run = |final_score: u32, duration_ms: u64| RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "Infinite Torrents".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                FrameTelemetrySample {
                    timestamp_ms: 0,
                    boss_hp_pct: None,
                    timer_remaining_secs: Some(120.0),
                    active_slot: Some(1),
                    concerto_pct: Some(0.0),
                    whiwa_score: Some(0),
                    confidence: 0.95,
                },
                FrameTelemetrySample {
                    timestamp_ms: duration_ms,
                    boss_hp_pct: None,
                    timer_remaining_secs: Some(0.0),
                    active_slot: Some(1),
                    concerto_pct: Some(50.0),
                    whiwa_score: Some(final_score),
                    confidence: 0.95,
                },
            ],
            inputs: vec![],
            whiwa_target_s_score: None,
        };

        // Grade S (>= 2250) => Cleared
        let r_s = analyze_combat_run(&make_run(2_400, 120_000)).expect("whiwa S");
        assert_eq!(r_s.verdict, DiagnosticVerdict::Cleared);
        let s_summary = r_s.whiwa_summary.expect("whiwa_summary S");
        assert_eq!(s_summary.final_score, 2_400);
        assert_eq!(s_summary.target_s_score, 2_250);
        assert_eq!(s_summary.target_ss_score, 2_750);
        assert_eq!(s_summary.target_sss_score, 3_250);
        assert!((s_summary.points_per_sec - 20.0).abs() < 1e-6);
        assert_eq!(s_summary.projected_score, 2_400);
        assert_eq!(s_summary.grade, "S");
        assert!(r_s.summary_message.contains("Grade S"));
        assert!(r_s.summary_message.contains("2400"));

        // Grade SS (>= 2750) => Cleared
        let r_ss = analyze_combat_run(&make_run(2_900, 120_000)).expect("whiwa SS");
        assert_eq!(r_ss.verdict, DiagnosticVerdict::Cleared);
        assert_eq!(r_ss.whiwa_summary.expect("summary SS").grade, "SS");

        // Grade SSS (>= 3250) => Cleared
        let r_sss = analyze_combat_run(&make_run(3_400, 120_000)).expect("whiwa SSS");
        assert_eq!(r_sss.verdict, DiagnosticVerdict::Cleared);
        assert_eq!(r_sss.whiwa_summary.expect("summary SSS").grade, "SSS");
    }

    #[test]
    fn whiwa_verdict_distinguishes_skill_issue_clearable_from_build_gap() {
        // Case 1: Stopped early at 60s with 1500 pts (Grade B < 70% of 2250 = 1575),
        // but pace is 25 pts/s => projected_score = 3000 >= 2250 => SkillIssueClearable!
        let early_good_pace = RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "Respawning Waters".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                FrameTelemetrySample {
                    timestamp_ms: 0,
                    boss_hp_pct: None,
                    timer_remaining_secs: Some(120.0),
                    active_slot: Some(1),
                    concerto_pct: None,
                    whiwa_score: Some(0),
                    confidence: 0.95,
                },
                FrameTelemetrySample {
                    timestamp_ms: 60_000,
                    boss_hp_pct: None,
                    timer_remaining_secs: Some(60.0),
                    active_slot: Some(1),
                    concerto_pct: None,
                    whiwa_score: Some(1_500),
                    confidence: 0.95,
                },
            ],
            inputs: vec![],
            whiwa_target_s_score: None,
        };
        let r_pace = analyze_combat_run(&early_good_pace).expect("whiwa pace");
        assert_eq!(r_pace.verdict, DiagnosticVerdict::SkillIssueClearable);
        let pace_summary = r_pace.whiwa_summary.expect("pace summary");
        assert_eq!(pace_summary.grade, "B");
        assert_eq!(pace_summary.projected_score, 3_000);

        // Case 2: Full 120s run with 1800 pts (Grade A: >= 1575, < 2250), no execution findings
        // => BuildGap!
        let build_gap_input = RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "Respawning Waters".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                FrameTelemetrySample {
                    timestamp_ms: 0,
                    boss_hp_pct: None,
                    timer_remaining_secs: Some(120.0),
                    active_slot: Some(1),
                    concerto_pct: None,
                    whiwa_score: Some(0),
                    confidence: 0.95,
                },
                FrameTelemetrySample {
                    timestamp_ms: 120_000,
                    boss_hp_pct: None,
                    timer_remaining_secs: Some(0.0),
                    active_slot: Some(1),
                    concerto_pct: None,
                    whiwa_score: Some(1_800),
                    confidence: 0.95,
                },
            ],
            inputs: vec![],
            whiwa_target_s_score: None,
        };
        let r_gap = analyze_combat_run(&build_gap_input).expect("whiwa build gap");
        assert_eq!(r_gap.verdict, DiagnosticVerdict::BuildGap);
        let gap_summary = r_gap.whiwa_summary.expect("gap summary");
        assert_eq!(gap_summary.grade, "A");
        assert_eq!(gap_summary.projected_score, 1_800);

        // Case 3: Full 120s run with 1800 pts, BUT support slot 2 stayed on-field > 38%
        // => execution finding emitted => SkillIssueClearable!
        let mut with_finding = build_gap_input;
        with_finding.samples = vec![
            FrameTelemetrySample {
                timestamp_ms: 0,
                boss_hp_pct: None,
                timer_remaining_secs: Some(120.0),
                active_slot: Some(2),
                concerto_pct: None,
                whiwa_score: Some(0),
                confidence: 0.95,
            },
            FrameTelemetrySample {
                timestamp_ms: 120_000,
                boss_hp_pct: None,
                timer_remaining_secs: Some(0.0),
                active_slot: Some(2),
                concerto_pct: None,
                whiwa_score: Some(1_800),
                confidence: 0.95,
            },
        ];
        let r_finding = analyze_combat_run(&with_finding).expect("whiwa finding");
        assert_eq!(r_finding.verdict, DiagnosticVerdict::SkillIssueClearable);
        assert!(!r_finding.findings.is_empty());
    }

    #[test]
    fn whiwa_custom_target_s_score_scales_ss_and_sss_thresholds() {
        // Custom 2-halves target S = 4500 => SS = round(4500 * 1.22) = 5490, SSS = round(4500 * 1.44) = 6480.
        let input = RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "Infinite Torrents (2 Halves)".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: Some(240),
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                FrameTelemetrySample {
                    timestamp_ms: 0,
                    boss_hp_pct: None,
                    timer_remaining_secs: Some(240.0),
                    active_slot: Some(1),
                    concerto_pct: None,
                    whiwa_score: Some(0),
                    confidence: 0.95,
                },
                FrameTelemetrySample {
                    timestamp_ms: 120_000,
                    boss_hp_pct: None,
                    timer_remaining_secs: Some(120.0),
                    active_slot: Some(1),
                    concerto_pct: None,
                    whiwa_score: Some(5_600),
                    confidence: 0.95,
                },
                // Low-confidence corrupt reading must be ignored.
                FrameTelemetrySample {
                    timestamp_ms: 125_000,
                    boss_hp_pct: None,
                    timer_remaining_secs: Some(115.0),
                    active_slot: Some(1),
                    concerto_pct: None,
                    whiwa_score: Some(99_999),
                    confidence: 0.20,
                },
            ],
            inputs: vec![],
            whiwa_target_s_score: Some(4_500),
        };

        let report = analyze_combat_run(&input).expect("whiwa custom target");
        assert_eq!(report.verdict, DiagnosticVerdict::Cleared);
        let summary = report.whiwa_summary.expect("custom whiwa summary");
        assert_eq!(summary.final_score, 5_600);
        assert_eq!(summary.target_s_score, 4_500);
        assert_eq!(summary.target_ss_score, 5_490);
        assert_eq!(summary.target_sss_score, 6_480);
        assert_eq!(summary.grade, "SS");
        assert_eq!(summary.projected_score, 11_200);
    }

    #[test]
    fn confident_frames_without_boss_hp_return_insufficient_data_even_with_benchmarks() {
        let samples = vec![
            sample(0, None, Some(1), Some(20.0), 0.95),
            sample(15_000, None, Some(2), Some(80.0), 0.95),
            sample(30_000, None, Some(1), Some(40.0), 0.95),
        ];
        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Hazard Tower Floor 1".to_string(),
            total_boss_hp: Some(2_400_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(35_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs: vec![],
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("valid analysis");
        assert!(report.timeline.is_empty());
        assert_eq!(report.verdict, DiagnosticVerdict::InsufficientData);
        assert_eq!(report.observed_dps, 0.0);
    }

    #[test]
    fn live_overlay_tracker_updates_duplicate_timestamp_in_place() {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            total_boss_hp: Some(1_000_000.0),
            three_star_time_limit_secs: Some(100),
            target_rotation_secs: 25.0,
            outro_buff_duration_secs: 14.0,
            mode: None,
        });

        let _ = tracker.ingest_sample(sample(1_000, Some(100.0), Some(1), None, 0.95));
        let _ = tracker.ingest_sample(sample(3_000, Some(96.0), Some(1), None, 0.95));
        let snap = tracker.ingest_sample(sample(3_000, Some(94.0), Some(1), None, 0.95));

        assert_eq!(tracker.rolling_window.len(), 2);
        assert!((snap.rolling_dps - 30_000.0).abs() < 1e-3);
        assert!((snap.cumulative_dps - 30_000.0).abs() < 1e-3);
    }

    #[test]
    fn auto_run_starts_on_decrementing_timer_and_ignores_static_timer() {
        let mut ctrl = AutoRunController::new();
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);

        // Initial static countdown (before pressing start challenge) does not start run.
        assert_eq!(
            ctrl.update(0, Some(300.0), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(500, Some(300.0), Some(100.0), false),
            AutoRunTransition::None
        );
        // Tiny sub-0.02s flicker stays Waiting.
        assert_eq!(
            ctrl.update(600, Some(299.99), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);

        // First valid downward step arms streak=1 (requires 2 consecutive downward steps to Start).
        assert_eq!(
            ctrl.update(700, Some(299.90), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);

        // Second consecutive downward step => Started!
        assert_eq!(
            ctrl.update(800, Some(299.80), Some(100.0), false),
            AutoRunTransition::Started
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        assert_eq!(ctrl.active_timestamp_ms(800), 800);
    }

    #[test]
    fn auto_run_keeps_continuous_clock_on_escape_modal_and_unchanged_timer() {
        let mut ctrl = AutoRunController::new();
        assert_eq!(
            ctrl.update(1_000, Some(300.0), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(1_100, Some(299.90), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(1_200, Some(299.80), Some(100.0), false),
            AutoRunTransition::Started
        );

        // Real WuWa rule: pressing Escape opens Leave/Restart modal while stage timer keeps ticking.
        // Controller MUST remain Running with zero excised pause time.
        assert_eq!(
            ctrl.update(5_000, Some(296.0), Some(85.0), true),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        assert_eq!(ctrl.accumulated_pause_ms, 0);
        assert_eq!(ctrl.last_pause_modal_ms, Some(5_000));

        assert_eq!(
            ctrl.update(9_000, Some(292.0), Some(85.0), true),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        assert_eq!(ctrl.accumulated_pause_ms, 0);
        assert_eq!(ctrl.active_timestamp_ms(9_000), 9_000);

        // Modal closes at 11_000; unchanged timer reading for >= 2s during VFX must ALSO stay Running.
        assert_eq!(
            ctrl.update(11_000, Some(290.0), Some(78.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(13_000, Some(290.0), Some(78.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(15_000, Some(290.0), Some(78.0), false),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        assert_eq!(ctrl.accumulated_pause_ms, 0);
        assert_eq!(ctrl.active_timestamp_ms(15_000), 15_000);
    }

    #[test]
    fn auto_run_resets_when_timer_or_boss_hp_jumps_back_up() {
        let mut ctrl = AutoRunController::new();
        let _ = ctrl.update(0, Some(300.0), Some(100.0), false);
        let _ = ctrl.update(200, Some(299.8), Some(100.0), false);
        assert_eq!(
            ctrl.update(400, Some(299.6), Some(100.0), false),
            AutoRunTransition::Started
        );
        assert_eq!(
            ctrl.update(80_000, Some(220.0), Some(45.0), false),
            AutoRunTransition::None
        );

        // Player retries floor: timer jumps 220s -> 300s across 3 mutually consistent frames!
        assert_eq!(
            ctrl.update(82_000, Some(300.0), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(82_100, Some(300.0), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(82_200, Some(300.0), Some(100.0), false),
            AutoRunTransition::ResetPreviousAndWaiting
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);
        assert_eq!(ctrl.accumulated_pause_ms, 0);

        // Two consecutive decrements start the fresh attempt.
        assert_eq!(
            ctrl.update(82_400, Some(299.8), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(82_600, Some(299.6), Some(100.0), false),
            AutoRunTransition::Started
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        assert_eq!(
            ctrl.update(100_000, Some(282.0), Some(30.0), false),
            AutoRunTransition::None
        );

        // When no timer OCR is available, a sustained 3-frame boss HP jump >= 40% (30% -> 100%)
        // triggers ResetPreviousAndWaiting in ToA mode.
        assert_eq!(
            ctrl.update(101_000, Some(281.0), Some(30.0), true),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(103_000, None, Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(103_100, None, Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(103_200, None, Some(100.0), false),
            AutoRunTransition::ResetPreviousAndWaiting
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);
    }

    #[test]
    fn auto_run_completes_on_zero_hp_streak_or_anti_flaky_missing_timer_and_leave_modal() {
        // Case 1: Boss HP <= 0.5% for 3 consecutive frames with stage timer stopped.
        let mut ctrl = AutoRunController::new();
        let _ = ctrl.update(0, Some(300.0), Some(100.0), false);
        let _ = ctrl.update(200, Some(299.8), Some(99.5), false);
        assert_eq!(
            ctrl.update(400, Some(299.6), Some(99.0), false),
            AutoRunTransition::Started
        );
        // Single 0% frame (could be transient glitch) does not complete yet.
        assert_eq!(
            ctrl.update(60_000, Some(240.0), Some(0.4), false),
            AutoRunTransition::None
        );
        // Non-zero frame resets the streak.
        assert_eq!(
            ctrl.update(60_100, Some(239.9), Some(2.0), false),
            AutoRunTransition::None
        );
        // Boss dies: timer stops at 239.0 while boss HP stays <= 0.5% for 3 consecutive frames.
        assert_eq!(
            ctrl.update(61_000, Some(239.0), Some(0.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(61_100, Some(239.0), Some(0.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(61_200, Some(239.0), Some(0.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(61_300, Some(239.0), Some(0.0), false),
            AutoRunTransition::Completed
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);

        // Case 2: Normal end/abandon requires BOTH >= 4000 ms AND >= 4 consecutive missing frames.
        let mut whiwa = AutoRunController::new();
        let _ = whiwa.update(0, Some(120.0), None, false);
        let _ = whiwa.update(100, Some(119.9), None, false);
        assert_eq!(
            whiwa.update(200, Some(119.8), None, false),
            AutoRunTransition::Started
        );
        // Only 2 frames spanning 4500 ms (e.g. lag spike) must NOT complete (streak < 4).
        assert_eq!(
            whiwa.update(50_000, None, None, false),
            AutoRunTransition::None
        );
        assert_eq!(whiwa.missing_timer_streak, 1);
        assert_eq!(
            whiwa.update(54_500, None, None, false),
            AutoRunTransition::None
        );
        assert_eq!(whiwa.missing_timer_streak, 2);
        // Valid timer read resets both missing_timer_streak and timer_missing_since_ms!
        assert_eq!(
            whiwa.update(54_600, Some(65.4), None, false),
            AutoRunTransition::None
        );
        assert_eq!(whiwa.missing_timer_streak, 0);
        assert_eq!(whiwa.timer_missing_since_ms, None);

        // Now 4 consecutive missing frames spanning >= 4000 ms cleanly completes the run.
        assert_eq!(
            whiwa.update(60_000, None, None, false),
            AutoRunTransition::None
        );
        assert_eq!(
            whiwa.update(61_500, None, None, false),
            AutoRunTransition::None
        );
        assert_eq!(
            whiwa.update(63_000, None, None, false),
            AutoRunTransition::None
        );
        assert_eq!(
            whiwa.update(64_000, None, None, false),
            AutoRunTransition::Completed
        );
        assert_eq!(whiwa.phase(), AutoRunPhase::Waiting);
        assert_eq!(whiwa.last_active_combat_ts_ms(), Some(54_600));

        // Case 3: Escape/Leave modal recently seen -> >= 2500 ms AND >= 3 consecutive missing frames completes cleanly.
        let mut leave = AutoRunController::new();
        let _ = leave.update(0, Some(300.0), Some(100.0), false);
        let _ = leave.update(200, Some(299.8), Some(99.0), false);
        assert_eq!(
            leave.update(400, Some(299.6), Some(98.0), false),
            AutoRunTransition::Started
        );
        // Player opens Escape modal while timer still ticks -> stays Running.
        assert_eq!(
            leave.update(20_000, Some(280.0), Some(75.0), true),
            AutoRunTransition::None
        );
        assert_eq!(leave.phase(), AutoRunPhase::Running);
        // Player clicks Leave -> timer disappears across 3 frames spanning 2500 ms -> Completed!
        assert_eq!(
            leave.update(21_000, None, None, false),
            AutoRunTransition::None
        );
        assert_eq!(
            leave.update(22_200, None, None, false),
            AutoRunTransition::None
        );
        assert_eq!(
            leave.update(23_500, None, None, false),
            AutoRunTransition::Completed
        );
        assert_eq!(leave.phase(), AutoRunPhase::Waiting);
    }

    #[test]
    fn analyze_combat_run_populates_input_summary_counts_and_caps_action_log_at_200() {
        let samples = vec![
            sample(10_000, Some(100.0), Some(1), Some(0.0), 0.95),
            sample(30_000, Some(60.0), Some(2), Some(50.0), 0.95),
        ];
        let mut inputs = vec![
            InputEvent {
                timestamp_ms: 10_500,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 11_000,
                action: CombatAction::Skill,
            },
            InputEvent {
                timestamp_ms: 11_500,
                action: CombatAction::Liberation,
            },
            InputEvent {
                timestamp_ms: 12_000,
                action: CombatAction::Echo,
            },
            InputEvent {
                timestamp_ms: 12_500,
                action: CombatAction::HeavyAttack,
            },
            InputEvent {
                timestamp_ms: 13_000,
                action: CombatAction::Dodge,
            },
            InputEvent {
                timestamp_ms: 13_500,
                action: CombatAction::Jump,
            },
            InputEvent {
                timestamp_ms: 14_000,
                action: CombatAction::Swap(3),
            },
        ];
        for i in 0..205u64 {
            inputs.push(InputEvent {
                timestamp_ms: 15_000 + i * 50,
                action: CombatAction::BasicAttack,
            });
        }

        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Input Summary Test".to_string(),
            total_boss_hp: Some(1_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(30_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs,
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("valid analysis");
        assert_eq!(report.input_summary.total_inputs, 213);
        assert_eq!(report.input_summary.swap_count, 2);
        assert_eq!(report.input_summary.basic_attack_count, 205);
        assert_eq!(report.input_summary.heavy_attack_count, 1);
        assert_eq!(report.input_summary.skill_count, 1);
        assert_eq!(report.input_summary.liberation_count, 1);
        assert_eq!(report.input_summary.echo_count, 1);
        assert_eq!(report.input_summary.dodge_count, 1);
        assert_eq!(report.input_summary.jump_count, 1);
        assert_eq!(report.input_summary.action_log.len(), 200);
        assert_eq!(report.input_summary.action_log[0].action, "Swap P2");
        assert!((report.input_summary.action_log[0].timestamp_secs - 0.5).abs() < 1e-6);
        assert_eq!(report.input_summary.action_log[1].action, "Skill");
        assert_eq!(report.input_summary.action_log[2].action, "Lib");
        assert_eq!(report.input_summary.action_log[3].action, "Echo");
        assert_eq!(report.input_summary.action_log[4].action, "Heavy");
        assert_eq!(report.input_summary.action_log[5].action, "Dodge");
        assert_eq!(report.input_summary.action_log[6].action, "Jump");
        assert_eq!(report.input_summary.action_log[7].action, "Swap P3");
        assert_eq!(report.input_summary.action_log[8].action, "Basic");
    }

    #[test]
    fn live_overlay_tracker_tracks_last_action_elapsed_secs_and_whiwa_score() {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig::default());
        let s0 = tracker.ingest_sample(FrameTelemetrySample {
            timestamp_ms: 5_000,
            boss_hp_pct: None,
            timer_remaining_secs: Some(120.0),
            active_slot: Some(1),
            concerto_pct: None,
            whiwa_score: Some(340),
            confidence: 0.9,
        });
        assert_eq!(s0.elapsed_secs, 0.0);
        assert_eq!(s0.last_action, None);
        assert_eq!(s0.whiwa_score, Some(340));

        tracker.ingest_input(InputEvent {
            timestamp_ms: 7_500,
            action: CombatAction::Echo,
        });
        let s1 = tracker.ingest_sample(FrameTelemetrySample {
            timestamp_ms: 10_000,
            boss_hp_pct: None,
            timer_remaining_secs: Some(115.0),
            active_slot: Some(1),
            concerto_pct: None,
            whiwa_score: Some(720),
            confidence: 0.9,
        });
        assert!((s1.elapsed_secs - 5.0).abs() < 1e-6);
        assert_eq!(s1.input_count, 1);
        assert_eq!(s1.last_action.as_deref(), Some("Echo"));
        assert_eq!(s1.whiwa_score, Some(720));
    }

    #[test]
    fn keyboard_layout_and_auto_run_controller_defaults() {
        assert_eq!(KeyboardLayout::default(), KeyboardLayout::Azerty);
        assert_ne!(KeyboardLayout::Azerty, KeyboardLayout::Qwerty);

        let ctrl = AutoRunController::new();
        assert_eq!(ctrl, AutoRunController::default());
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);
        assert_eq!(ctrl.accumulated_pause_ms, 0);
        assert_eq!(ctrl.active_timestamp_ms(12_345), 12_345);
    }

    #[test]
    fn input_only_run_without_confident_visual_frames_computes_duration_field_shares_and_findings()
    {
        // 0 confident visual frames (e.g. manual run on mob wave without boss HP/timer),
        // 10 combat inputs spanning 20s with swaps (heavy slot 2 share > 38%) and 5 dodges.
        let inputs = vec![
            InputEvent {
                timestamp_ms: 0,
                action: CombatAction::Skill,
            },
            InputEvent {
                timestamp_ms: 2_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 4_000,
                action: CombatAction::BasicAttack,
            },
            InputEvent {
                timestamp_ms: 5_000,
                action: CombatAction::Dodge,
            },
            InputEvent {
                timestamp_ms: 6_000,
                action: CombatAction::Dodge,
            },
            InputEvent {
                timestamp_ms: 7_000,
                action: CombatAction::Dodge,
            },
            InputEvent {
                timestamp_ms: 10_000,
                action: CombatAction::Dodge,
            },
            InputEvent {
                timestamp_ms: 12_000,
                action: CombatAction::Dodge,
            },
            InputEvent {
                timestamp_ms: 14_000,
                action: CombatAction::Swap(3),
            },
            InputEvent {
                timestamp_ms: 20_000,
                action: CombatAction::Liberation,
            },
        ];
        assert_eq!(inputs.len(), 10);

        let input = RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Hazard Tower Floor 1 (Mob Wave)".to_string(),
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(35_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                sample(0, None, None, None, 0.2),
                sample(10_000, None, None, None, 0.1),
            ],
            inputs,
            whiwa_target_s_score: None,
        };

        let report = analyze_combat_run(&input).expect("input-only analysis should succeed");
        assert_eq!(report.verdict, DiagnosticVerdict::InsufficientData);
        assert!((report.duration_secs - 20.0).abs() < 1e-6);
        assert_eq!(report.total_inputs, 10);
        assert_eq!(report.dodge_count, 5);
        assert!(report.downtime_secs > 3.0);
        assert!(report.timeline.is_empty());

        // Slot 1: 0..2s (10%), Slot 2: 2..14s (60%), Slot 3: 14..20s (30%).
        assert_eq!(report.field_segments.len(), 3);
        assert!((report.field_shares[0].share_pct - 10.0).abs() < 1e-6);
        assert!((report.field_shares[1].share_pct - 60.0).abs() < 1e-6);
        assert!((report.field_shares[2].share_pct - 30.0).abs() < 1e-6);

        let kinds: Vec<ExecutionFindingKind> = report.findings.iter().map(|f| f.kind).collect();
        assert!(kinds.contains(&ExecutionFindingKind::SupportFieldTimeHigh));
        assert!(kinds.contains(&ExecutionFindingKind::ExcessiveDodging));
        assert!(kinds.contains(&ExecutionFindingKind::ExcessiveDowntime));
        assert!(report.summary_message.contains("10 inputs"));
        assert!(report.summary_message.contains("20.0s"));
    }

    #[test]
    fn auto_run_tolerates_brief_ocr_blink_during_waiting_and_starts_on_first_decrement() {
        let mut ctrl = AutoRunController::new();
        assert_eq!(
            ctrl.update(1_000, Some(300.00), None, false),
            AutoRunTransition::None
        );
        // Single-frame OCR blink (< 1500 ms) must preserve baseline last_timer_secs.
        assert_eq!(
            ctrl.update(1_100, None, None, false),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);
        assert_eq!(ctrl.last_timer_secs, Some(300.00));

        // Next two consecutive decrements >= 0.02s -> cleanly starts!
        assert_eq!(
            ctrl.update(1_200, Some(299.97), None, false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(1_300, Some(299.90), None, false),
            AutoRunTransition::Started
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);

        // Verify a prolonged >= 1500 ms OCR absence during Waiting clears the stale baseline.
        let mut stale = AutoRunController::new();
        let _ = stale.update(0, Some(300.00), None, false);
        let _ = stale.update(100, None, None, false);
        let _ = stale.update(1_600, None, None, false);
        assert_eq!(stale.last_timer_secs, None);
    }

    #[test]
    fn live_overlay_tracker_monotonic_whiwa_anti_spike_filter_guards_drops_and_stray_spikes() {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig::default());
        let make_whiwa = |ts_ms: u64, score: Option<u32>| FrameTelemetrySample {
            timestamp_ms: ts_ms,
            boss_hp_pct: None,
            timer_remaining_secs: Some(120.0 - (ts_ms as f64 / 1000.0)),
            active_slot: Some(1),
            concerto_pct: None,
            whiwa_score: score,
            confidence: 0.9,
        };

        // Steady monotonic climb (<= 400 pts per tick) accepted immediately.
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(1_000, Some(350)))
                .whiwa_score,
            Some(350)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(2_000, Some(700)))
                .whiwa_score,
            Some(700)
        );

        // Transient downward OCR drop (e.g. clipped leading digit 700 -> 200) must NOT regress.
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(2_100, Some(200)))
                .whiwa_score,
            Some(700)
        );

        // Single-frame stray spike (> +400 pts) is held back; returning to normal clears pending.
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(2_200, Some(8_900)))
                .whiwa_score,
            Some(700)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(2_300, Some(770)))
                .whiwa_score,
            Some(770)
        );

        // Implausible > 50_000 reading is always ignored even on 3 consecutive frames.
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(2_400, Some(124_580)))
                .whiwa_score,
            Some(770)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(2_500, Some(124_580)))
                .whiwa_score,
            Some(770)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(2_600, Some(124_580)))
                .whiwa_score,
            Some(770)
        );

        // Large jump > +400 requires 3 consecutive monotonically non-decreasing frames within 500 pts!
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(3_000, Some(5_500)))
                .whiwa_score,
            Some(770)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(3_100, Some(5_550)))
                .whiwa_score,
            Some(770)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(3_200, Some(5_600)))
                .whiwa_score,
            Some(5_600)
        );

        // Offline analyze_combat_run also rejects a single-frame spike in 10 Hz samples.
        let report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "WhiWa Anti-Spike".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                make_whiwa(0, Some(0)),
                make_whiwa(30_000, Some(2_450)),
                make_whiwa(30_100, Some(9_900)), // single-frame stray damage spike!
                make_whiwa(30_200, Some(450)),   // transient clipped leading digit!
                make_whiwa(30_300, Some(2_520)),
            ],
            inputs: vec![],
            whiwa_target_s_score: Some(2_250),
        })
        .expect("whiwa anti-spike analysis");
        let summary = report.whiwa_summary.expect("whiwa summary");
        assert_eq!(summary.final_score, 2_520);
    }

    #[test]
    fn analyze_combat_run_uses_swap_inputs_when_visual_slot_is_static_or_missing_and_computes_apm()
    {
        // Case 1: Visual active_slot stays statically stuck on Some(1) every 100ms across 30s,
        // while the player pressed Swap(2) at 10s and Swap(3) at 20s (10s each = 33.33% per slot).
        let mut static_visual_samples = Vec::new();
        for tick in 0..=300u64 {
            let ts_ms = tick * 100;
            let hp = 100.0 - (tick as f64 / 300.0) * 30.0;
            static_visual_samples.push(sample(ts_ms, Some(hp), Some(1), None, 0.95));
        }

        let mut inputs = vec![
            InputEvent {
                timestamp_ms: 10_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 20_000,
                action: CombatAction::Swap(3),
            },
        ];
        // Add 28 more inputs -> 30 total inputs over 30s => 60.0 APM!
        for i in 0..28u64 {
            inputs.push(InputEvent {
                timestamp_ms: 500 + i * 1_000,
                action: CombatAction::BasicAttack,
            });
        }

        let report_static = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Static Visual Fallback".to_string(),
            total_boss_hp: Some(3_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: static_visual_samples,
            inputs: inputs.clone(),
            whiwa_target_s_score: None,
        })
        .expect("static visual fallback analysis");

        assert_eq!(report_static.field_segments.len(), 3);
        assert_eq!(report_static.field_segments[0].slot, 1);
        assert_eq!(report_static.field_segments[1].slot, 2);
        assert_eq!(report_static.field_segments[2].slot, 3);
        for share in &report_static.field_shares {
            assert!(
                (share.total_secs - 10.0).abs() < 1e-6,
                "slot {} expected 10.0s, got {}",
                share.slot,
                share.total_secs
            );
            assert!(
                (share.share_pct - (100.0 / 3.0)).abs() < 1e-4,
                "slot {} expected 33.33%, got {}",
                share.slot,
                share.share_pct
            );
        }
        assert_eq!(report_static.input_summary.total_inputs, 30);
        assert!(
            (report_static.input_summary.actions_per_minute - 60.0).abs() < 1e-6,
            "expected 60.0 APM, got {}",
            report_static.input_summary.actions_per_minute
        );

        // Case 2: Visual active_slot is None on every frame, Swap(2) at 10s, Swap(3) at 20s.
        let none_visual_samples = vec![
            sample(0, Some(100.0), None, None, 0.9),
            sample(15_000, Some(85.0), None, None, 0.9),
            sample(30_000, Some(70.0), None, None, 0.9),
        ];
        let report_none = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Missing Visual Fallback".to_string(),
            total_boss_hp: Some(3_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: none_visual_samples,
            inputs,
            whiwa_target_s_score: None,
        })
        .expect("missing visual fallback analysis");
        assert_eq!(report_none.field_segments.len(), 3);
        assert!((report_none.field_shares[0].total_secs - 10.0).abs() < 1e-6);
        assert!((report_none.field_shares[1].total_secs - 10.0).abs() < 1e-6);
        assert!((report_none.field_shares[2].total_secs - 10.0).abs() < 1e-6);
        assert!((report_none.input_summary.actions_per_minute - 60.0).abs() < 1e-6);

        // Case 3: Zero-duration run reports 0.0 APM without NaN/Inf.
        let report_zero = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Zero Duration".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: None,
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![sample(5_000, Some(100.0), Some(1), None, 0.95)],
            inputs: vec![InputEvent {
                timestamp_ms: 5_000,
                action: CombatAction::Skill,
            }],
            whiwa_target_s_score: None,
        })
        .expect("zero duration analysis");
        assert_eq!(report_zero.input_summary.actions_per_minute, 0.0);
    }

    #[test]
    fn swap_inputs_override_noisy_visual_slot_flips_for_field_time_and_rotation() {
        // Noisy combat VFX causes visual active_slot to jump erratically across slots 1, 2, 3
        // every second (distinct_visual_slots == 3), while ground-truth player inputs execute
        // a clean 24s rotation: P1 (0..10s) -> P2 (10..17s) -> P3 (17..24s) -> P1 (24..36s).
        let mut noisy_samples = Vec::new();
        for sec in 0..=36u64 {
            let noisy_slot = ((sec % 3) + 1) as u8;
            let hp = 100.0 - (sec as f64 / 36.0) * 40.0;
            noisy_samples.push(sample(sec * 1_000, Some(hp), Some(noisy_slot), None, 0.92));
        }

        let inputs = vec![
            InputEvent {
                timestamp_ms: 10_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 17_000,
                action: CombatAction::Swap(3),
            },
            InputEvent {
                timestamp_ms: 24_000,
                action: CombatAction::Swap(1),
            },
        ];

        let report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Swap Authoritative Test".to_string(),
            total_boss_hp: Some(3_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: noisy_samples,
            inputs,
            whiwa_target_s_score: None,
        })
        .expect("swap authoritative analysis");

        // Slot 1: 0..10s + 24..36s = 22s; Slot 2: 7s; Slot 3: 7s.
        assert_eq!(report.field_segments.len(), 4);
        assert!((report.field_shares[0].total_secs - 22.0).abs() < 1e-6);
        assert!((report.field_shares[1].total_secs - 7.0).abs() < 1e-6);
        assert!((report.field_shares[2].total_secs - 7.0).abs() < 1e-6);
        assert!(
            report
                .measured_avg_rotation_secs
                .is_some_and(|avg| (avg - 24.0).abs() < 1e-6),
            "expected exact 24.0s rotation from swaps, got {:?}",
            report.measured_avg_rotation_secs
        );

        // Short run with zero return to slot 1 -> measured_avg_rotation_secs MUST be None.
        let short_report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "Short Wave Run".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                sample(0, None, Some(1), None, 0.9),
                sample(12_000, None, Some(3), None, 0.9),
            ],
            inputs: vec![InputEvent {
                timestamp_ms: 6_000,
                action: CombatAction::Swap(2),
            }],
            whiwa_target_s_score: None,
        })
        .expect("short run analysis");
        assert_eq!(short_report.measured_avg_rotation_secs, None);
    }

    #[test]
    fn auto_run_does_not_falsely_complete_on_zero_boss_hp_without_prior_active_boss_hp() {
        // Dark mob-wave / WhiWa arena: boss_hp_pct falsely reads Some(0.0) on dark sky/water
        // across many consecutive frames while the countdown timer ticks normally.
        // Because no active boss HP (> 5.0%) was ever observed, AutoRunController MUST stay Running!
        let mut ctrl = AutoRunController::new();
        assert_eq!(
            ctrl.update(0, Some(120.0), Some(0.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(200, Some(119.8), Some(0.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(400, Some(119.6), Some(0.0), false),
            AutoRunTransition::Started
        );
        assert!(!ctrl.saw_active_boss_hp);

        for tick in 1..=10u64 {
            let ts = 400 + tick * 200;
            let timer = 119.6 - (tick as f64) * 0.2;
            assert_eq!(
                ctrl.update(ts, Some(timer), Some(0.0), false),
                AutoRunTransition::None,
                "dark arena 0.0% HP must not end wave run at tick {tick}"
            );
            assert_eq!(ctrl.phase(), AutoRunPhase::Running);
            assert_eq!(ctrl.zero_hp_streak, 0);
        }

        // Once an actual boss spawns (boss HP > 5.0%), subsequent 0.0% streak with stopped timer
        // (3 consecutive frames) cleanly completes.
        assert_eq!(
            ctrl.update(10_000, Some(110.0), Some(42.0), false),
            AutoRunTransition::None
        );
        assert!(ctrl.saw_active_boss_hp);
        assert_eq!(
            ctrl.update(20_000, Some(100.0), Some(0.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(20_100, Some(100.0), Some(0.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(20_200, Some(100.0), Some(0.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(20_300, Some(100.0), Some(0.0), false),
            AutoRunTransition::Completed
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);
        assert!(!ctrl.saw_active_boss_hp);
    }

    #[test]
    fn live_overlay_tracker_exposes_concerto_pct_in_snapshot() {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig::default());

        let snap_initial = tracker.ingest_sample(FrameTelemetrySample {
            timestamp_ms: 0,
            boss_hp_pct: Some(100.0),
            timer_remaining_secs: Some(300.0),
            active_slot: Some(1),
            concerto_pct: Some(64.5),
            whiwa_score: None,
            confidence: 0.95,
        });
        assert_eq!(snap_initial.concerto_pct, Some(64.5));

        let snap_ready = tracker.ingest_sample(FrameTelemetrySample {
            timestamp_ms: 2_000,
            boss_hp_pct: Some(92.0),
            timer_remaining_secs: Some(298.0),
            active_slot: Some(1),
            concerto_pct: Some(95.0),
            whiwa_score: None,
            confidence: 0.95,
        });
        assert_eq!(snap_ready.concerto_pct, Some(95.0));

        // Degraded frame preserves last known concerto percentage.
        let snap_degraded = tracker.ingest_sample(FrameTelemetrySample {
            timestamp_ms: 2_500,
            boss_hp_pct: None,
            timer_remaining_secs: None,
            active_slot: None,
            concerto_pct: None,
            whiwa_score: None,
            confidence: 0.1,
        });
        assert_eq!(snap_degraded.status, "DEGRADED");
        assert_eq!(snap_degraded.concerto_pct, Some(95.0));
    }

    #[test]
    fn live_overlay_tracker_rejects_one_frame_boss_hp_vfx_glitches_via_median_smoothing() {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            target_rotation_secs: 25.0,
            outro_buff_duration_secs: 14.0,
            mode: Some(EndgameMode::Toa),
        });

        // Establish steady boss HP descent: 88% -> 86%.
        let s0 = tracker.ingest_sample(sample(1_000, Some(88.0), Some(1), None, 0.95));
        assert_eq!(s0.boss_hp_pct, Some(88.0));
        let s1 = tracker.ingest_sample(sample(1_100, Some(86.0), Some(1), None, 0.95));
        assert_eq!(s1.boss_hp_pct, Some(86.0));

        // 1-frame downward VFX occlusion glitch (86% -> 12%) is rejected by 3-sample median!
        let s_down_glitch = tracker.ingest_sample(sample(1_200, Some(12.0), Some(1), None, 0.95));
        assert_eq!(
            s_down_glitch.boss_hp_pct,
            Some(86.0),
            "1-frame downward VFX glitch must not corrupt smoothed boss_hp_pct"
        );

        // Next clean frame at 84% resumes smoothly.
        let s_recover = tracker.ingest_sample(sample(1_300, Some(84.0), Some(1), None, 0.95));
        assert_eq!(s_recover.boss_hp_pct, Some(84.0));

        // 1-frame upward VFX spike (84% -> 99%) is also rejected!
        let s_up_glitch = tracker.ingest_sample(sample(1_400, Some(99.0), Some(1), None, 0.95));
        assert_eq!(
            s_up_glitch.boss_hp_pct,
            Some(84.0),
            "1-frame upward VFX glitch must not raise boss_hp_pct"
        );

        // Next clean frame at 82% continues descending normally.
        let s_next = tracker.ingest_sample(sample(1_500, Some(82.0), Some(1), None, 0.95));
        assert_eq!(s_next.boss_hp_pct, Some(82.0));
    }

    #[test]
    fn live_overlay_tracker_debounces_one_frame_visual_slot_blip_and_propagates_mode() {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            total_boss_hp: None,
            three_star_time_limit_secs: Some(120),
            target_rotation_secs: 25.0,
            outro_buff_duration_secs: 14.0,
            mode: Some(EndgameMode::WhiWa),
        });

        let s0 = tracker.ingest_sample(sample(1_000, None, Some(1), Some(30.0), 0.95));
        assert_eq!(s0.active_slot, 1);
        assert_eq!(s0.mode, Some(EndgameMode::WhiWa));

        // Single 100ms Liberation cutscene blip reporting slot 2 must NOT switch active_slot.
        let s_blip = tracker.ingest_sample(sample(1_100, None, Some(2), Some(35.0), 0.95));
        assert_eq!(s_blip.active_slot, 1);
        assert_eq!(s_blip.mode, Some(EndgameMode::WhiWa));

        // Returning to slot 1 clears the pending visual slot cleanly.
        let s_back = tracker.ingest_sample(sample(1_200, None, Some(1), Some(40.0), 0.95));
        assert_eq!(s_back.active_slot, 1);

        // Two consecutive agreeing frames on slot 2 DO confirm the visual swap.
        let s_swap_1 = tracker.ingest_sample(sample(1_300, None, Some(2), Some(45.0), 0.95));
        assert_eq!(s_swap_1.active_slot, 1);
        let s_swap_2 = tracker.ingest_sample(sample(1_400, None, Some(2), Some(50.0), 0.95));
        assert_eq!(s_swap_2.active_slot, 2);

        // Degraded frame still propagates configured mode.
        let s_deg = tracker.ingest_sample(sample(1_500, None, Some(3), None, 0.2));
        assert_eq!(s_deg.status, "DEGRADED");
        assert_eq!(s_deg.mode, Some(EndgameMode::WhiWa));
        assert_eq!(s_deg.active_slot, 2);
    }

    #[test]
    fn offline_reconstruct_field_time_suppresses_isolated_one_sample_visual_slot_blips() {
        // Visual-only 10 Hz run (no Swap inputs): slot 1 stays on-field for 20s, except for
        // an isolated 1-sample (100ms < 400ms) cutscene blip to slot 2 at t=10_000ms.
        // Without blip suppression, returning to slot 1 at t=10_100ms would fragment segments
        // and create a bogus 10.1s rotation cycle!
        let mut samples = Vec::new();
        for tick in 0..=200u64 {
            let ts_ms = tick * 100;
            let active_slot = if tick == 100 { 2 } else { 1 };
            samples.push(sample(
                ts_ms,
                Some(100.0 - (tick as f64) * 0.1),
                Some(active_slot),
                None,
                0.95,
            ));
        }

        let report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Cutscene Blip Test".to_string(),
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs: vec![],
            whiwa_target_s_score: None,
        })
        .expect("cutscene blip analysis");

        assert_eq!(
            report.field_segments.len(),
            1,
            "1-sample visual blip must not fragment slot 1 field-time segment"
        );
        assert_eq!(report.field_segments[0].slot, 1);
        assert!((report.field_shares[0].share_pct - 100.0).abs() < 1e-6);
        assert_eq!(
            report.measured_avg_rotation_secs, None,
            "suppressed 1-sample blip must not fabricate a rotation cycle"
        );
    }

    #[test]
    fn auto_run_update_with_whiwa_stays_running_during_six_second_vfx_timer_occlusion() {
        let mut ctrl = AutoRunController::new();
        assert_eq!(
            ctrl.update_with_whiwa(0, Some(120.0), None, false, true),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_with_whiwa(200, Some(119.8), None, false, true),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_with_whiwa(400, Some(119.6), None, false, true),
            AutoRunTransition::Started
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);

        // Timer disappears for 6 full seconds (< 8_000ms capped grace) while WhiWa Total Points is still visible.
        for tick in 1..=30u64 {
            let ts = 400 + tick * 200;
            assert_eq!(
                ctrl.update_with_whiwa(ts, None, None, false, true),
                AutoRunTransition::None,
                "active WhiWa run must not stop during <= 6s VFX occlusion while whiwa_hud_visible is true (tick {tick})"
            );
            assert_eq!(ctrl.phase(), AutoRunPhase::Running);
            assert_eq!(ctrl.missing_timer_streak, 0);
            assert_eq!(ctrl.timer_missing_since_ms, None);
        }

        // Once WhiWa HUD disappears (end of stage), normal missing-timer completion works cleanly.
        assert_eq!(
            ctrl.update_with_whiwa(10_000, None, None, false, false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_with_whiwa(11_500, None, None, false, false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_with_whiwa(13_000, None, None, false, false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_with_whiwa(14_000, None, None, false, false),
            AutoRunTransition::Completed
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);
    }

    #[test]
    fn live_overlay_tracker_ignores_whiwa_score_in_toa_mode() {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            mode: Some(EndgameMode::Toa),
            ..LiveOverlayConfig::default()
        });
        let snap = tracker.ingest_sample(FrameTelemetrySample {
            timestamp_ms: 1_000,
            boss_hp_pct: Some(85.0),
            timer_remaining_secs: Some(285.0),
            active_slot: Some(1),
            concerto_pct: Some(40.0),
            whiwa_score: Some(180),
            confidence: 0.95,
        });
        assert_eq!(snap.whiwa_score, None);
        assert_eq!(snap.mode, Some(EndgameMode::Toa));
    }

    #[test]
    fn live_overlay_tracker_guards_swap_authoritative_visual_flicker_and_two_slot_quickswap_rotation(
    ) {
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            mode: Some(EndgameMode::Toa),
            target_rotation_secs: 25.0,
            ..LiveOverlayConfig::default()
        });

        let s0 = tracker.ingest_sample(sample(0, Some(100.0), Some(1), Some(0.0), 0.95));
        assert_eq!(s0.active_slot, 1);

        // Explicit Swap(2) at t = 4_000ms sets has_seen_swap_input = true.
        tracker.ingest_input(InputEvent {
            timestamp_ms: 4_000,
            action: CombatAction::Swap(2),
        });

        // Noisy visual slot-3 flicker within 1500ms cooldown (even at high confidence) is ignored.
        for ts in [4_500, 4_700, 4_900, 5_100] {
            let s = tracker.ingest_sample(sample(ts, Some(95.0), Some(3), None, 0.96));
            assert_eq!(s.active_slot, 2);
        }

        // After 1500ms cooldown (t >= 5_500), low-confidence (< 0.85) visual flicker is ignored.
        for ts in [5_600, 5_800, 6_000, 6_200] {
            let s = tracker.ingest_sample(sample(ts, Some(92.0), Some(3), None, 0.80));
            assert_eq!(s.active_slot, 2);
        }

        // High-confidence (>= 0.85) visual flicker lasting only 2 frames (< 3) is also ignored.
        let s_f1 = tracker.ingest_sample(sample(6_400, Some(90.0), Some(3), None, 0.92));
        assert_eq!(s_f1.active_slot, 2);
        let s_f2 = tracker.ingest_sample(sample(6_600, Some(89.0), Some(3), None, 0.92));
        assert_eq!(s_f2.active_slot, 2);
        let s_back = tracker.ingest_sample(sample(6_800, Some(88.0), Some(2), None, 0.92));
        assert_eq!(s_back.active_slot, 2);

        // Quickswap return to slot 1 at t = 9_000ms (9.0s, only 2 slots visited: {1, 2}, < 14s)
        // must NOT reset rotation timer!
        tracker.ingest_input(InputEvent {
            timestamp_ms: 9_000,
            action: CombatAction::Swap(1),
        });
        let s_qs = tracker.ingest_sample(sample(9_500, Some(84.0), Some(1), None, 0.95));
        assert_eq!(s_qs.active_slot, 1);
        assert!(
            (s_qs.current_rotation_secs - 9.5).abs() < 1e-6,
            "9s 2-slot quickswap must not reset rotation timer, got {}",
            s_qs.current_rotation_secs
        );

        // Visiting slot 3 completes all 3 slots ({1, 2, 3}); returning to slot 1 at t = 12_000ms (>= 8s)
        // DOES reset rotation timer!
        tracker.ingest_input(InputEvent {
            timestamp_ms: 10_000,
            action: CombatAction::Swap(3),
        });
        tracker.ingest_input(InputEvent {
            timestamp_ms: 12_000,
            action: CombatAction::Swap(1),
        });
        let s_full = tracker.ingest_sample(sample(13_000, Some(78.0), Some(1), None, 0.95));
        assert_eq!(s_full.active_slot, 1);
        assert!(
            (s_full.current_rotation_secs - 1.0).abs() < 1e-6,
            "3-slot return >= 8s must reset rotation timer, got {}",
            s_full.current_rotation_secs
        );

        // Verify 3 consecutive high-confidence visual frames after >= 1500ms cooldown CAN switch slot.
        let _ = tracker.ingest_sample(sample(14_000, Some(76.0), Some(2), None, 0.90));
        let _ = tracker.ingest_sample(sample(14_200, Some(75.0), Some(2), None, 0.90));
        let s_v3 = tracker.ingest_sample(sample(14_400, Some(74.0), Some(2), None, 0.90));
        assert_eq!(s_v3.active_slot, 2);
    }

    #[test]
    fn post_run_timeline_filters_one_frame_boss_hp_vfx_glitches_identically_to_live_tracker() {
        let samples = vec![
            sample(1_000, Some(88.0), Some(1), None, 0.95),
            sample(1_100, Some(86.0), Some(1), None, 0.95),
            sample(1_200, Some(12.0), Some(1), None, 0.95), // 1-frame downward VFX plunge!
            sample(1_300, Some(84.0), Some(1), None, 0.95),
            sample(1_400, Some(99.0), Some(1), None, 0.95), // 1-frame upward VFX spike!
            sample(1_500, Some(82.0), Some(1), None, 0.95),
        ];

        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            target_rotation_secs: 25.0,
            outro_buff_duration_secs: 14.0,
            mode: Some(EndgameMode::Toa),
        });
        let live_hps: Vec<f64> = samples
            .iter()
            .map(|s| {
                tracker
                    .ingest_sample(s.clone())
                    .boss_hp_pct
                    .expect("live smoothed hp")
            })
            .collect();

        let report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Boss HP Parity Test".to_string(),
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs: vec![],
            whiwa_target_s_score: None,
        })
        .expect("parity analysis");

        let post_run_hps: Vec<f64> = report.timeline.iter().map(|p| p.boss_hp_pct).collect();
        assert_eq!(post_run_hps, vec![88.0, 86.0, 86.0, 84.0, 84.0, 82.0]);
        assert_eq!(post_run_hps, live_hps);
        assert!((report.boss_hp_remaining_pct - 82.0).abs() < 1e-9);
        assert!(report.whiwa_timeline.is_empty());
    }

    #[test]
    fn whiwa_timeline_emits_monotonic_score_points_with_ten_second_rolling_pace_and_empty_on_toa() {
        let make_whiwa = |ts_ms: u64, score: Option<u32>| FrameTelemetrySample {
            timestamp_ms: ts_ms,
            boss_hp_pct: None,
            timer_remaining_secs: Some(120.0 - (ts_ms as f64 / 1000.0)),
            active_slot: Some(1),
            concerto_pct: None,
            whiwa_score: score,
            confidence: 0.95,
        };

        let whiwa_report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "Infinite Torrents".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                make_whiwa(10_000, Some(0)),     // t=0s: first accepted
                make_whiwa(15_000, Some(200)),   // t=5s: changed (+200 over 5s => 40 pts/s)
                make_whiwa(16_000, Some(200)),   // t=6s: unchanged (not emitted)
                make_whiwa(16_100, Some(9_900)), // stray spike (rejected)
                make_whiwa(16_200, Some(50)),    // downward drop (rejected)
                make_whiwa(20_000, Some(500)),   // t=10s: changed (+500 over 10s => 50 pts/s)
                make_whiwa(25_000, Some(900)), // t=15s: changed (anchor t=5s, +700 / 10s => 70 pts/s)
                make_whiwa(30_000, Some(900)), // t=20s: last accepted (anchor t=10s, +400 / 10s => 40 pts/s)
            ],
            inputs: vec![],
            whiwa_target_s_score: Some(2_250),
        })
        .expect("whiwa timeline analysis");

        assert_eq!(whiwa_report.whiwa_timeline.len(), 5);
        assert_eq!(whiwa_report.whiwa_timeline[0].elapsed_secs, 0.0);
        assert_eq!(whiwa_report.whiwa_timeline[0].score, 0);
        assert_eq!(whiwa_report.whiwa_timeline[0].rolling_points_per_sec, 0.0);

        assert!((whiwa_report.whiwa_timeline[1].elapsed_secs - 5.0).abs() < 1e-6);
        assert_eq!(whiwa_report.whiwa_timeline[1].score, 200);
        assert!((whiwa_report.whiwa_timeline[1].rolling_points_per_sec - 40.0).abs() < 1e-6);

        assert!((whiwa_report.whiwa_timeline[2].elapsed_secs - 10.0).abs() < 1e-6);
        assert_eq!(whiwa_report.whiwa_timeline[2].score, 500);
        assert!((whiwa_report.whiwa_timeline[2].rolling_points_per_sec - 50.0).abs() < 1e-6);

        assert!((whiwa_report.whiwa_timeline[3].elapsed_secs - 15.0).abs() < 1e-6);
        assert_eq!(whiwa_report.whiwa_timeline[3].score, 900);
        assert!((whiwa_report.whiwa_timeline[3].rolling_points_per_sec - 70.0).abs() < 1e-6);

        assert!((whiwa_report.whiwa_timeline[4].elapsed_secs - 20.0).abs() < 1e-6);
        assert_eq!(whiwa_report.whiwa_timeline[4].score, 900);
        assert!((whiwa_report.whiwa_timeline[4].rolling_points_per_sec - 40.0).abs() < 1e-6);

        // ToA runs must always leave whiwa_timeline empty even if a stray whiwa_score exists.
        let toa_report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Hazard Tower Floor 1".to_string(),
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(30_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                FrameTelemetrySample {
                    timestamp_ms: 0,
                    boss_hp_pct: Some(100.0),
                    timer_remaining_secs: Some(120.0),
                    active_slot: Some(1),
                    concerto_pct: None,
                    whiwa_score: Some(100),
                    confidence: 0.95,
                },
                FrameTelemetrySample {
                    timestamp_ms: 10_000,
                    boss_hp_pct: Some(90.0),
                    timer_remaining_secs: Some(110.0),
                    active_slot: Some(1),
                    concerto_pct: None,
                    whiwa_score: Some(500),
                    confidence: 0.95,
                },
            ],
            inputs: vec![],
            whiwa_target_s_score: None,
        })
        .expect("toa analysis");
        assert!(toa_report.whiwa_timeline.is_empty());
        assert!(toa_report.whiwa_summary.is_none());
    }

    #[test]
    fn rotation_cycles_report_exact_durations_slots_visited_and_input_liberation_counts() {
        // Two completed rotations starting at t = 10_000ms:
        // Cycle 1: 0s..20s (slot 1 -> 3 -> 2 -> 1), 6 inputs inside [0, 20], 2 Liberations.
        // Cycle 2: 20s..46s (slot 1 -> 2 -> 1 with a quickswap at 23s..25s ignored), 5 inputs inside [20, 46], 1 Liberation.
        let samples = vec![
            sample(10_000, Some(100.0), Some(1), None, 0.95),
            sample(30_000, Some(65.0), Some(1), None, 0.95),
            sample(60_000, Some(20.0), Some(1), None, 0.95),
        ];
        let inputs = vec![
            // Cycle 1 inputs [0.0s, 20.0s] (absolute 10_000..=30_000)
            InputEvent {
                timestamp_ms: 11_000,
                action: CombatAction::Skill,
            },
            InputEvent {
                timestamp_ms: 13_000,
                action: CombatAction::Liberation,
            },
            InputEvent {
                timestamp_ms: 17_000,
                action: CombatAction::Swap(3),
            },
            InputEvent {
                timestamp_ms: 22_000,
                action: CombatAction::Liberation,
            },
            InputEvent {
                timestamp_ms: 24_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 30_000, // boundary t=20.0s (counts in [0, 20] AND [20, 46])
                action: CombatAction::Swap(1),
            },
            // Cycle 2 inputs (20.0s..=46.0s -> absolute 30_000..=56_000)
            InputEvent {
                timestamp_ms: 33_000, // quickswap at 23s -> 25s (< 8s from 20s)
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 35_000,
                action: CombatAction::Swap(1),
            },
            InputEvent {
                timestamp_ms: 42_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 48_000,
                action: CombatAction::Liberation,
            },
            InputEvent {
                timestamp_ms: 56_000, // t=46.0s
                action: CombatAction::Swap(1),
            },
            // Trailing input after cycle 2
            InputEvent {
                timestamp_ms: 58_000,
                action: CombatAction::BasicAttack,
            },
        ];

        let report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Rotation Breakdown Test".to_string(),
            total_boss_hp: Some(3_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs,
            whiwa_target_s_score: None,
        })
        .expect("rotation breakdown analysis");

        assert_eq!(report.rotation_cycles.len(), 2);

        let c1 = &report.rotation_cycles[0];
        assert_eq!(c1.cycle_index, 1);
        assert!((c1.start_secs - 0.0).abs() < 1e-6);
        assert!((c1.end_secs - 20.0).abs() < 1e-6);
        assert!((c1.duration_secs - 20.0).abs() < 1e-6);
        assert_eq!(c1.slots_visited, vec![1, 3, 2]);
        assert_eq!(c1.input_count, 5); // half-open [0, 20): boundary Swap(1) at 20.0s belongs to Cycle 2 only
        assert_eq!(c1.liberation_count, 2);

        let c2 = &report.rotation_cycles[1];
        assert_eq!(c2.cycle_index, 2);
        assert!((c2.start_secs - 20.0).abs() < 1e-6);
        assert!((c2.end_secs - 46.0).abs() < 1e-6);
        assert!((c2.duration_secs - 26.0).abs() < 1e-6);
        assert_eq!(c2.slots_visited, vec![1, 2]);
        assert_eq!(c2.input_count, 6); // final cycle [20, 46] includes boundary Swap(1) at 20.0s + 5 inputs in (20..=46]
        assert_eq!(c2.liberation_count, 1);

        assert!((report.measured_avg_rotation_secs.expect("avg rot") - 23.0).abs() < 1e-6);
    }

    #[test]
    fn concerto_summary_distinguishes_outro_ready_swaps_from_early_swaps_and_supports_visual_fallback(
    ) {
        // Explicit Swap inputs:
        // Swap 1 at t=10_000 (slot 2): prior sample at 9_500 has 95.0% Concerto -> Outro ready!
        //   (sample at 10_000 already shows incoming slot 2 with 15.0% -> must use 9_500!)
        // Swap 2 at t=18_000 (slot 3): prior sample at 17_200 has 60.0% Concerto -> early swap!
        // Swap 3 at t=26_000 (slot 1): prior sample at 25_000 has 90.0% Concerto -> Outro ready (exact threshold)!
        // Swap 4 at t=35_000 (slot 2): latest prior sample is at 30_000 (> 1500ms stale) -> NOT counted!
        let samples = vec![
            sample(0, Some(100.0), Some(1), Some(20.0), 0.95),
            sample(9_500, Some(90.0), Some(1), Some(95.0), 0.95),
            sample(10_000, Some(89.0), Some(2), Some(15.0), 0.95),
            sample(17_200, Some(80.0), Some(2), Some(60.0), 0.95),
            sample(18_000, Some(79.0), Some(3), Some(10.0), 0.95),
            sample(25_000, Some(70.0), Some(3), Some(90.0), 0.95),
            sample(26_000, Some(69.0), Some(1), Some(5.0), 0.95),
            sample(30_000, Some(65.0), Some(1), Some(98.5), 0.95),
            sample(36_000, Some(60.0), Some(2), None, 0.95),
        ];
        let inputs = vec![
            InputEvent {
                timestamp_ms: 10_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 18_000,
                action: CombatAction::Swap(3),
            },
            InputEvent {
                timestamp_ms: 26_000,
                action: CombatAction::Swap(1),
            },
            InputEvent {
                timestamp_ms: 35_000,
                action: CombatAction::Swap(2),
            },
        ];

        let report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Concerto Discipline Test".to_string(),
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(35_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: samples.clone(),
            inputs,
            whiwa_target_s_score: None,
        })
        .expect("concerto analysis");

        let concerto = report.concerto_summary.expect("concerto_summary present");
        assert_eq!(concerto.total_swaps, 3);
        assert_eq!(concerto.outro_ready_swaps, 2);
        assert!((concerto.outro_efficiency_pct - (200.0 / 3.0)).abs() < 1e-6);
        assert!((concerto.avg_concerto_at_swap_pct - ((95.0 + 60.0 + 90.0) / 3.0)).abs() < 1e-6);
        assert!((concerto.peak_concerto_pct - 98.5).abs() < 1e-6);

        // Visual-only fallback (no Swap inputs): detects 3 transitions at 10s, 18s, 26s identically.
        let visual_report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Concerto Visual Fallback".to_string(),
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(35_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs: vec![],
            whiwa_target_s_score: None,
        })
        .expect("visual concerto analysis");
        let visual_concerto = visual_report
            .concerto_summary
            .expect("visual concerto summary");
        assert_eq!(visual_concerto.total_swaps, 3);
        assert_eq!(visual_concerto.outro_ready_swaps, 2);

        // When no sample carries finite concerto_pct, concerto_summary is None.
        let no_concerto_report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "No Concerto".to_string(),
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(35_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                sample(0, Some(100.0), Some(1), None, 0.95),
                sample(10_000, Some(85.0), Some(2), Some(f64::NAN), 0.95),
            ],
            inputs: vec![],
            whiwa_target_s_score: None,
        })
        .expect("no concerto analysis");
        assert!(no_concerto_report.concerto_summary.is_none());
    }

    // -------------------------------------------------------------------------
    // Lot 24B CI Synthetic Torture Tests
    // -------------------------------------------------------------------------

    #[test]
    fn torture_single_frame_upward_spike_and_downward_plunge_never_trigger_false_reset() {
        let mut ctrl = AutoRunController::new();
        assert_eq!(
            ctrl.update_for_mode(0, Some(300.0), Some(100.0), false, false, EndgameMode::Toa),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_for_mode(500, Some(299.5), Some(99.0), false, false, EndgameMode::Toa),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_for_mode(
                1_000,
                Some(299.0),
                Some(98.0),
                false,
                false,
                EndgameMode::Toa
            ),
            AutoRunTransition::Started
        );

        // Steady combat down to 280.0s at t=20_000ms.
        assert_eq!(
            ctrl.update_for_mode(
                20_000,
                Some(280.0),
                Some(70.0),
                false,
                false,
                EndgameMode::Toa
            ),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.last_timer_secs, Some(280.0));

        // 1. Single-frame upward OCR spike: 280s -> 530s -> 279s MUST NOT trigger Reset!
        assert_eq!(
            ctrl.update_for_mode(
                20_500,
                Some(530.0),
                Some(69.0),
                false,
                false,
                EndgameMode::Toa
            ),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        assert_eq!(ctrl.last_timer_secs, Some(280.0));
        assert_eq!(
            ctrl.update_for_mode(
                21_000,
                Some(279.0),
                Some(68.0),
                false,
                false,
                EndgameMode::Toa
            ),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        assert_eq!(ctrl.last_timer_secs, Some(279.0));

        // 2. Single-frame downward plunge: 279s -> 100s -> 278.5s MUST NOT overwrite baseline
        // or cause the next valid 278.5s frame to look like an upward reset!
        assert_eq!(
            ctrl.update_for_mode(
                21_200,
                Some(100.0),
                Some(67.0),
                false,
                false,
                EndgameMode::Toa
            ),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        assert_eq!(ctrl.last_timer_secs, Some(279.0));
        assert_eq!(
            ctrl.update_for_mode(
                21_500,
                Some(278.5),
                Some(66.0),
                false,
                false,
                EndgameMode::Toa
            ),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        assert_eq!(ctrl.last_timer_secs, Some(278.5));

        // LiveOverlayTracker also suppresses single-frame timer outliers on the HUD snapshot.
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            mode: Some(EndgameMode::Toa),
            ..LiveOverlayConfig::default()
        });
        let make_t = |ts_ms: u64, timer: f64| FrameTelemetrySample {
            timestamp_ms: ts_ms,
            boss_hp_pct: Some(70.0),
            timer_remaining_secs: Some(timer),
            active_slot: Some(1),
            concerto_pct: None,
            whiwa_score: None,
            confidence: 0.95,
        };
        assert_eq!(
            tracker
                .ingest_sample(make_t(20_000, 280.0))
                .timer_remaining_secs,
            Some(280.0)
        );
        // Upward spike 530.0 suppressed (keeps 280.0).
        assert_eq!(
            tracker
                .ingest_sample(make_t(20_500, 530.0))
                .timer_remaining_secs,
            Some(280.0)
        );
        // Downward plunge 100.0 suppressed (keeps 280.0).
        assert_eq!(
            tracker
                .ingest_sample(make_t(20_700, 100.0))
                .timer_remaining_secs,
            Some(280.0)
        );
        // Normal tick 279.0 accepted.
        assert_eq!(
            tracker
                .ingest_sample(make_t(21_000, 279.0))
                .timer_remaining_secs,
            Some(279.0)
        );
    }

    #[test]
    fn torture_waiting_upward_glitch_never_starts_while_clean_two_tick_countdown_starts() {
        let mut ctrl = AutoRunController::new();
        assert_eq!(
            ctrl.update(0, Some(300.0), Some(100.0), false),
            AutoRunTransition::None
        );
        // 1-frame upward OCR glitch 300s -> 305s -> 300s MUST NOT latch 305s or trigger Start!
        assert_eq!(
            ctrl.update(100, Some(305.0), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.last_timer_secs, Some(300.0));
        assert_eq!(
            ctrl.update(200, Some(300.0), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);

        // 1-frame downward glitch 300s -> 299.5s -> 300s MUST NOT trigger Start!
        assert_eq!(
            ctrl.update(300, Some(299.5), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(400, Some(300.0), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);

        // Legitimate clean 2-step countdown 300.0 -> 299.5 -> 299.0 DOES Start!
        assert_eq!(
            ctrl.update(1_000, Some(299.5), Some(100.0), false),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update(1_500, Some(299.0), Some(100.0), false),
            AutoRunTransition::Started
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Running);
    }

    #[test]
    fn torture_multi_wave_toa_hp_zero_then_respawn_never_splits_or_stops_run() {
        let mut ctrl = AutoRunController::new();
        let _ = ctrl.update_for_mode(0, Some(300.0), Some(100.0), false, false, EndgameMode::Toa);
        let _ = ctrl.update_for_mode(500, Some(299.5), Some(99.0), false, false, EndgameMode::Toa);
        assert_eq!(
            ctrl.update_for_mode(
                1_000,
                Some(299.0),
                Some(98.0),
                false,
                false,
                EndgameMode::Toa
            ),
            AutoRunTransition::Started
        );

        // Wave 1 drops to 10%, then dies (0%) across multiple frames while timer ticks 240s -> 238s,
        // then Wave 2 spawns at 100% HP while timer continues ticking down!
        let wave_sequence = [
            (60_000, 240.0, 10.0),
            (60_200, 239.8, 0.0),
            (60_400, 239.6, 0.0),
            (60_600, 239.4, 0.0),
            (60_800, 239.2, 0.0),
            (61_000, 239.0, 100.0), // Wave 2 spawns at 100% HP!
            (61_200, 238.8, 100.0),
            (61_400, 238.6, 100.0),
            (61_600, 238.4, 96.0),
            (62_000, 238.0, 92.0),
        ];
        for (ts_ms, timer, hp) in wave_sequence {
            assert_eq!(
                ctrl.update_for_mode(ts_ms, Some(timer), Some(hp), false, false, EndgameMode::Toa),
                AutoRunTransition::None,
                "multi-wave ToA transition at t={ts_ms} (timer={timer}, hp={hp}) must not split or stop run"
            );
            assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        }
    }

    #[test]
    fn torture_whiwa_elite_kill_never_stops_and_timer_zero_or_capped_grace_completes() {
        // Part A: WhiWa elite kill (HP 15% -> 0% -> 100%) never stops or resets;
        // timer hitting 00:00:00 for 3 consecutive frames cleanly completes!
        let mut ctrl = AutoRunController::new();
        let _ = ctrl.update_for_mode(0, Some(120.0), Some(15.0), false, true, EndgameMode::WhiWa);
        let _ = ctrl.update_for_mode(
            500,
            Some(119.5),
            Some(15.0),
            false,
            true,
            EndgameMode::WhiWa,
        );
        assert_eq!(
            ctrl.update_for_mode(
                1_000,
                Some(119.0),
                Some(12.0),
                false,
                true,
                EndgameMode::WhiWa
            ),
            AutoRunTransition::Started
        );

        // Elite mob dies (HP 15% -> 0% for 5 frames even with unchanged timer!) -> MUST stay Running!
        for i in 0..5u64 {
            assert_eq!(
                ctrl.update_for_mode(
                    10_000 + i * 100,
                    Some(110.0),
                    Some(0.0),
                    false,
                    true,
                    EndgameMode::WhiWa
                ),
                AutoRunTransition::None
            );
            assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        }
        // Next elite spawns at 100% HP even with timer=None -> MUST NOT reset in WhiWa!
        for i in 0..4u64 {
            assert_eq!(
                ctrl.update_for_mode(
                    11_000 + i * 100,
                    None,
                    Some(100.0),
                    false,
                    true,
                    EndgameMode::WhiWa
                ),
                AutoRunTransition::None
            );
            assert_eq!(ctrl.phase(), AutoRunPhase::Running);
        }

        // Timer approaches 00:00:00 and holds <= 0.05s for 3 consecutive frames -> Completed!
        assert_eq!(
            ctrl.update_for_mode(119_500, Some(0.5), None, false, true, EndgameMode::WhiWa),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_for_mode(120_000, Some(0.0), None, false, true, EndgameMode::WhiWa),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_for_mode(120_100, Some(0.0), None, false, true, EndgameMode::WhiWa),
            AutoRunTransition::None
        );
        assert_eq!(
            ctrl.update_for_mode(120_200, Some(0.0), None, false, true, EndgameMode::WhiWa),
            AutoRunTransition::Completed
        );
        assert_eq!(ctrl.phase(), AutoRunPhase::Waiting);
        assert_eq!(ctrl.last_active_combat_ts_ms(), Some(120_000));

        // Part B: Capped 8_000ms whiwa_hud_visible missing-timer grace prevents infinite open runs.
        let mut grace = AutoRunController::new();
        let _ = grace.update_for_mode(0, Some(120.0), None, false, true, EndgameMode::WhiWa);
        let _ = grace.update_for_mode(200, Some(119.8), None, false, true, EndgameMode::WhiWa);
        assert_eq!(
            grace.update_for_mode(400, Some(119.6), None, false, true, EndgameMode::WhiWa),
            AutoRunTransition::Started
        );
        assert_eq!(
            grace.update_for_mode(10_000, Some(110.0), None, false, true, EndgameMode::WhiWa),
            AutoRunTransition::None
        );
        // Missing timer with whiwa_hud_visible=true stays Running through 7.5s, then completes at 8.0s!
        let mut completed_at = None;
        for step in 0..=20u64 {
            let ts = 10_500 + step * 500;
            let tr = grace.update_for_mode(ts, None, None, false, true, EndgameMode::WhiWa);
            if tr == AutoRunTransition::Completed {
                completed_at = Some(ts);
                break;
            }
        }
        assert_eq!(completed_at, Some(18_500));
        // `last_active_combat_ts_ms` points to the last active timer frame (10_000), trimming the 8.5s tail!
        assert_eq!(grace.last_active_combat_ts_ms(), Some(10_000));
    }

    #[test]
    fn torture_whiwa_score_anti_poison_quorum_and_mode_strict_verdicts() {
        let make_whiwa = |ts_ms: u64, score: Option<u32>| FrameTelemetrySample {
            timestamp_ms: ts_ms,
            boss_hp_pct: None,
            timer_remaining_secs: Some(120.0 - (ts_ms as f64 / 1000.0)),
            active_slot: Some(1),
            concerto_pct: None,
            whiwa_score: score,
            confidence: 0.95,
        };

        // Establish baseline 1040 via steady <= 400 increments (340 -> 700 -> 1040).
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            mode: Some(EndgameMode::WhiWa),
            ..LiveOverlayConfig::default()
        });
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(1_000, Some(340)))
                .whiwa_score,
            Some(340)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(2_000, Some(700)))
                .whiwa_score,
            Some(700)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(3_000, Some(1_040)))
                .whiwa_score,
            Some(1_040)
        );

        // Single-frame poison spike: 1040 -> 3040 -> 1090 MUST reject 3040 and accept 1090!
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(3_100, Some(3_040)))
                .whiwa_score,
            Some(1_040)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(3_200, Some(1_090)))
                .whiwa_score,
            Some(1_090)
        );

        // Non-monotonic two-spike poison: 1090 -> 20000 -> 18000 -> 1120 MUST reject both spikes!
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(3_300, Some(20_000)))
                .whiwa_score,
            Some(1_090)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(3_400, Some(18_000)))
                .whiwa_score,
            Some(1_090)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(3_500, Some(1_120)))
                .whiwa_score,
            Some(1_120)
        );

        // Genuine 3-frame monotonically non-decreasing jump within 500 pts: 1120 -> 1600 -> 1650 -> 1700 IS accepted!
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(4_000, Some(1_600)))
                .whiwa_score,
            Some(1_120)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(4_100, Some(1_650)))
                .whiwa_score,
            Some(1_120)
        );
        assert_eq!(
            tracker
                .ingest_sample(make_whiwa(4_200, Some(1_700)))
                .whiwa_score,
            Some(1_700)
        );

        // Offline analyze_combat_run enforces the exact same monotonic anti-poison quorum!
        let offline_samples = vec![
            make_whiwa(0, Some(340)),
            make_whiwa(1_000, Some(700)),
            make_whiwa(2_000, Some(1_040)),
            make_whiwa(2_100, Some(3_040)), // single-frame poison -> rejected
            make_whiwa(2_200, Some(1_090)), // accepted
            make_whiwa(2_300, Some(20_000)), // non-monotonic poison #1 -> rejected
            make_whiwa(2_400, Some(18_000)), // non-monotonic poison #2 -> rejected
            make_whiwa(2_500, Some(1_120)), // accepted
            make_whiwa(3_000, Some(1_600)), // quorum 1/3
            make_whiwa(3_100, Some(1_650)), // quorum 2/3
            make_whiwa(3_200, Some(1_700)), // quorum 3/3 -> accepted!
            make_whiwa(20_000, Some(1_700)),
        ];
        let offline = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "WhiWa Anti-Poison Offline".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: offline_samples,
            inputs: vec![],
            whiwa_target_s_score: Some(2_250),
        })
        .expect("offline anti-poison");
        assert_eq!(offline.whiwa_summary.expect("summary").final_score, 1_700);

        // WhiWa run with 0 OCR score reads MUST return InsufficientData even if boss_hp_pct hit 0%!
        let zero_score_whiwa = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "WhiWa No Score".to_string(),
            total_boss_hp: Some(1_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(30_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                sample(0, Some(100.0), Some(1), None, 0.95),
                sample(20_000, Some(0.0), Some(1), None, 0.95),
            ],
            inputs: vec![],
            whiwa_target_s_score: Some(2_250),
        })
        .expect("whiwa zero score");
        assert_eq!(
            zero_score_whiwa.verdict,
            DiagnosticVerdict::InsufficientData
        );

        // WhiWa run shorter than 15.0s MUST NOT extrapolate projected_score into SkillIssueClearable!
        let short_whiwa = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::WhiWa,
            floor_name: "Short WhiWa".to_string(),
            total_boss_hp: None,
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: None,
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![make_whiwa(0, Some(0)), make_whiwa(5_000, Some(300))],
            inputs: vec![],
            whiwa_target_s_score: Some(2_250),
        })
        .expect("short whiwa");
        assert_ne!(short_whiwa.verdict, DiagnosticVerdict::SkillIssueClearable);
        assert_eq!(short_whiwa.verdict, DiagnosticVerdict::InsufficientData);
    }

    #[test]
    fn torture_smooth_boss_hp_sample_rejects_two_frame_vfx_flash_and_accepts_four_frame_wave_spawn()
    {
        // Regression for [50, 95, 95, 55]: MUST NEVER jump to 95%!
        let mut window = VecDeque::with_capacity(BOSS_HP_MEDIAN_WINDOW);
        let mut upward_streak = 0u8;
        let mut last_hp: Option<f64> = None;

        let raw_seq = [50.0, 95.0, 95.0, 55.0, 48.0];
        let mut out_seq = Vec::new();
        for raw in raw_seq {
            let hp = smooth_boss_hp_sample(&mut window, &mut upward_streak, last_hp, raw);
            last_hp = Some(hp);
            out_seq.push(hp);
        }
        assert_eq!(out_seq, vec![50.0, 50.0, 50.0, 50.0, 48.0]);

        // Genuine 4-frame Wave 2 spawn [10, 100, 100, 100, 100] DOES transition on frame 4!
        let mut w2 = VecDeque::with_capacity(BOSS_HP_MEDIAN_WINDOW);
        let mut streak2 = 0u8;
        let mut last2: Option<f64> = None;
        let mut out2 = Vec::new();
        for raw in [10.0, 100.0, 100.0, 100.0, 100.0] {
            let hp = smooth_boss_hp_sample(&mut w2, &mut streak2, last2, raw);
            last2 = Some(hp);
            out2.push(hp);
        }
        assert_eq!(out2, vec![10.0, 10.0, 10.0, 10.0, 100.0]);
    }

    #[test]
    fn torture_concerto_swap_spam_and_quickswap_lookback_clamp_and_live_expiry() {
        // Spamming Swap(2), Swap(2), Swap(2) at 95% Concerto must count as 1 Outro-ready swap (100%),
        // NOT 3 swaps (33%)!
        // Also: quickswap to Slot 3 at 10_400ms (400ms after Swap(2)) has no fresh Concerto reading
        // after `10_000 + 300 = 10_300ms`, so it must NOT borrow Slot 1's 95% Concerto from 9_800ms!
        let samples = vec![
            sample(0, Some(100.0), Some(1), Some(20.0), 0.95),
            sample(9_800, Some(90.0), Some(1), Some(95.0), 0.95),
            sample(10_000, Some(89.0), Some(2), Some(10.0), 0.95),
            sample(10_400, Some(88.0), Some(3), None, 0.95),
            sample(20_000, Some(75.0), Some(3), Some(30.0), 0.95),
        ];
        let inputs = vec![
            InputEvent {
                timestamp_ms: 10_000,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 10_080,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 10_160,
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 10_400,
                action: CombatAction::Swap(3),
            },
        ];

        let report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Concerto Spam Test".to_string(),
            total_boss_hp: Some(2_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(35_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs,
            whiwa_target_s_score: None,
        })
        .expect("concerto spam analysis");

        let concerto = report.concerto_summary.expect("concerto summary");
        assert_eq!(concerto.total_swaps, 1);
        assert_eq!(concerto.outro_ready_swaps, 1);
        assert!((concerto.outro_efficiency_pct - 100.0).abs() < 1e-6);

        // LiveOverlayTracker expires stale Concerto after 1_500ms.
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig::default());
        let _ = tracker.ingest_sample(sample(0, Some(100.0), Some(1), Some(98.0), 0.95));
        let s_expired = tracker.ingest_sample(sample(2_000, Some(95.0), Some(1), None, 0.95));
        assert_eq!(s_expired.concerto_pct, None);
        tracker.ingest_input(InputEvent {
            timestamp_ms: 2_050,
            action: CombatAction::Swap(2),
        });
        let s_after = tracker.ingest_sample(sample(2_100, Some(94.0), Some(2), None, 0.95));
        assert_eq!(s_after.outro_buff_remaining_secs, 0.0);
    }

    #[test]
    fn torture_opening_on_slot_three_rotation_parity_input_bounds_and_live_dps_decay() {
        // 1. Opening on Slot 3 (Shorekeeper -> Slot 2 -> Slot 1) attributes 0..8s to Slot 3!
        // Also include out-of-window inputs (before start_ts and after end_ts) to verify clamping.
        let samples = vec![
            sample(10_000, Some(100.0), Some(3), Some(10.0), 0.95),
            sample(10_500, Some(99.0), Some(3), Some(20.0), 0.95),
            sample(11_000, Some(98.0), Some(3), Some(30.0), 0.95),
            sample(25_000, Some(70.0), Some(2), Some(80.0), 0.95),
            sample(40_000, Some(40.0), Some(1), Some(50.0), 0.95),
        ];
        let inputs = vec![
            // Out-of-window pre-start offensive input (must be ignored by input summary & cadence!)
            InputEvent {
                timestamp_ms: 1_000,
                action: CombatAction::BasicAttack,
            },
            InputEvent {
                timestamp_ms: 18_000, // 8s on Slot 3 -> Swap to Slot 2
                action: CombatAction::Swap(2),
            },
            InputEvent {
                timestamp_ms: 25_000, // 7s on Slot 2 -> Swap to Slot 1
                action: CombatAction::Swap(1),
            },
            // Out-of-window post-end input (must be ignored!)
            InputEvent {
                timestamp_ms: 90_000,
                action: CombatAction::BasicAttack,
            },
        ];

        let report = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Slot 3 Opener".to_string(),
            total_boss_hp: Some(3_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples,
            inputs,
            whiwa_target_s_score: None,
        })
        .expect("slot 3 opener analysis");

        assert_eq!(report.run_id, None);
        assert_eq!(report.total_inputs, 2);
        assert_eq!(report.input_summary.total_inputs, 2);
        assert!(report.downtime_secs <= report.duration_secs + FLOAT_EPSILON);
        assert_eq!(report.field_segments.len(), 3);
        assert_eq!(report.field_segments[0].slot, 3);
        assert!((report.field_segments[0].duration_secs - 8.0).abs() < 1e-6);
        assert_eq!(report.field_segments[1].slot, 2);
        assert!((report.field_segments[1].duration_secs - 7.0).abs() < 1e-6);
        assert_eq!(report.field_segments[2].slot, 1);
        assert!((report.field_segments[2].duration_secs - 15.0).abs() < 1e-6);

        // 2. Offline 2-slot rotation parity: 10s 2-slot return (< 14s) must NOT count as a cycle,
        // matching LiveOverlayTracker!
        let two_slot_short = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "2-Slot Short Return".to_string(),
            total_boss_hp: Some(1_000_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(30_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: vec![
                sample(0, Some(100.0), Some(1), None, 0.95),
                sample(15_000, Some(80.0), Some(1), None, 0.95),
            ],
            inputs: vec![
                InputEvent {
                    timestamp_ms: 5_000,
                    action: CombatAction::Swap(2),
                },
                InputEvent {
                    timestamp_ms: 10_000, // 10s 2-slot return (< 14s) -> quickswap, NOT a cycle!
                    action: CombatAction::Swap(1),
                },
            ],
            whiwa_target_s_score: None,
        })
        .expect("2-slot short return");
        assert!(two_slot_short.rotation_cycles.is_empty());
        assert_eq!(two_slot_short.measured_avg_rotation_secs, None);

        // 3. LiveOverlayTracker: mid-fight manual HP anchor, sub-second rolling guard, and DPS decay on None HP.
        let mut tracker = LiveOverlayTracker::new(LiveOverlayConfig {
            total_boss_hp: Some(1_000_000.0),
            three_star_time_limit_secs: Some(100),
            target_rotation_secs: 25.0,
            outro_buff_duration_secs: 14.0,
            mode: Some(EndgameMode::Toa),
        });
        // Start mid-fight at 60% HP.
        let s0 = tracker.ingest_sample(sample(0, Some(60.0), Some(1), None, 0.95));
        assert_eq!(s0.cumulative_dps, 0.0);
        // 100ms later, HP drops 1% (10k dmg): sub-second guard uses denom = 1.0s => rolling_dps = 10_000 (not 100_000!).
        let s1 = tracker.ingest_sample(sample(100, Some(59.0), Some(1), None, 0.95));
        assert!((s1.rolling_dps - 10_000.0).abs() < 1e-3);
        // 2s later, HP drops to 50% (100k dmg since 60% anchor over 2s => 50k cumulative DPS!).
        // 3-star pace still anchored to full boss HP (50% HP remaining = 50s expected - 2s elapsed = +48s ahead).
        let s2 = tracker.ingest_sample(sample(2_000, Some(50.0), Some(1), None, 0.95));
        assert!((s2.cumulative_dps - 50_000.0).abs() < 1e-3);
        assert!((s2.pace_delta_secs.expect("pace") - 48.0).abs() < 1e-6);
        // Boss invulnerable / HP OCR None for 6s -> rolling DPS decays to 0 and cumulative DPS decays!
        let s3 = tracker.ingest_sample(sample(8_000, None, Some(1), None, 0.95));
        assert_eq!(s3.rolling_dps, 0.0);
        assert!((s3.cumulative_dps - (100_000.0 / 8.0)).abs() < 1e-3);
        assert!((s3.pace_delta_secs.expect("pace") - 42.0).abs() < 1e-6);
    }

    #[test]
    fn three_frame_minimum_boss_hp_gate_rejects_isolated_vfx_phantom_on_no_boss_floor() {
        // 10-frame multi-wave no-boss Floor 3 run with 1 isolated red VFX phantom (0.8% HP)
        // on frame 6: must NOT treat the run as a boss bar fight!
        let mut phantom_samples: Vec<FrameTelemetrySample> = (0..10)
            .map(|i| sample(i * 1_000, None, Some(1), None, 0.95))
            .collect();
        phantom_samples[6].boss_hp_pct = Some(0.8);

        let report_1 = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Echoing Tower F3 (Multi-Wave)".to_string(),
            total_boss_hp: Some(1_500_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: phantom_samples.clone(),
            inputs: Vec::new(),
            whiwa_target_s_score: None,
        })
        .expect("analyze phantom run");
        assert!(report_1.timeline.is_empty());
        assert!((report_1.boss_hp_remaining_pct - 100.0).abs() < 1e-9);
        assert!((report_1.observed_dps - 0.0).abs() < 1e-9);

        // Even 2 isolated phantom frames out of 10 must be rejected (< 3 gate).
        phantom_samples[7].boss_hp_pct = Some(0.9);
        let report_2 = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Echoing Tower F3 (2 Phantoms)".to_string(),
            total_boss_hp: Some(1_500_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: phantom_samples.clone(),
            inputs: Vec::new(),
            whiwa_target_s_score: None,
        })
        .expect("analyze 2-phantom run");
        assert!(report_2.timeline.is_empty());
        assert!((report_2.boss_hp_remaining_pct - 100.0).abs() < 1e-9);

        // With 3 confident boss HP frames out of 10, timeline IS built normally.
        phantom_samples[5].boss_hp_pct = Some(90.0);
        phantom_samples[6].boss_hp_pct = Some(85.0);
        phantom_samples[7].boss_hp_pct = Some(80.0);
        let report_3 = analyze_combat_run(&RunAnalysisInput {
            mode: EndgameMode::Toa,
            floor_name: "Hazard F1 (Real Boss)".to_string(),
            total_boss_hp: Some(1_500_000.0),
            three_star_time_limit_secs: Some(120),
            theoretical_team_dps: Some(40_000.0),
            target_rotation_secs: 25.0,
            member_names: default_members(),
            samples: phantom_samples,
            inputs: Vec::new(),
            whiwa_target_s_score: None,
        })
        .expect("analyze real 3-frame boss run");
        assert_eq!(report_3.timeline.len(), 3);
        assert!(report_3.boss_hp_remaining_pct < 90.0);
        assert!(report_3.observed_dps > 0.0);
    }
}
