//! Account-wide team recommender and extensible disjoint multi-team solver.
//!
//! Evaluates owned Resonators, owned Weapons, and owned Echoes deterministically through
//! [`crate::theorycraft::simulate_canonical_team`], producing:
//! - Best overall team and Top-N ranked teams (sortable by `CurrentDps` or `PotentialDps`),
//! - Conflict-free Weapon & Echo allocation inside every team,
//! - Disjoint multi-team solver supporting both:
//!   - [`GearSharingPolicy::ToaSwapBetweenTeams`] (disjoint Resonators across teams; gear swappable
//!     between distinct teams, always conflict-free inside each team), and
//!   - [`GearSharingPolicy::StrictNoShare`] (disjoint Resonators, owned Weapons, AND Echoes across
//!     all teams with dynamic re-allocation of remaining gear).

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::damage::resistance_multiplier;
use crate::echo::{Echo, EchoCost, MainStatKind, SubstatKind, SubstatRoll};
use crate::error::DomainError;
use crate::model::{DamageKind, Element, EnemyProfile, ResonatorStats, ScalingStat, WeaponStats};
use crate::stats::{
    evaluate_echo_loadout_passives, evaluate_sonata_set_bonuses, scale_resonator_stats_for_level,
    scale_weapon_stats_for_level, ActiveBuffs, UnbuffedStatTotals,
};
use crate::theorycraft::{
    simulate_canonical_team, ArchetypeTag, CanonicalRotationProfile, CanonicalTeamMemberInput,
    CanonicalTeamSimulationInput, RotationStyle, StatConversionRule,
};
use crate::toa::canonical_vigor_identity;

/// Floating-point tolerance for score and ER comparisons.
const EPSILON: f64 = 1e-9;

/// Maximum number of screened candidate teams evaluated through full `simulate_canonical_team`.
const MAX_SCREENED_CANDIDATES: usize = 140;

/// Global top heuristic trios always preserved during candidate screening.
const TOP_GLOBAL_SCREENED: usize = 56;

/// Pinned-satisfying heuristic trios preserved when `pinned_resonator_ids` is non-empty.
const TOP_PINNED_SCREENED: usize = 32;

/// Maximum Branch-and-Bound node visits for `ToaSwapBetweenTeams` disjoint search.
const MAX_BNB_NODES: usize = 200_000;

/// Beam width for `StrictNoShare` dynamic multi-team gear allocation search.
const STRICT_NO_SHARE_BEAM_WIDTH: usize = 4;

/// Number of disjoint candidate expansions evaluated per beam state in `StrictNoShare`.
const STRICT_NO_SHARE_EXPANSIONS_PER_STATE: usize = 8;

/// Balance bonus weight applied to the weakest team in the disjoint multi-team objective
/// so the solver prefers `K` strong balanced teams rather than starving Team 2/3.
const DISJOINT_MIN_TEAM_BALANCE_WEIGHT: f64 = 0.12;

/// Policy controlling whether Weapons and Echoes may be reused across distinct disjoint teams.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GearSharingPolicy {
    /// Tower of Adversity standard: Resonators are strictly disjoint across teams, while Weapons
    /// and Echoes may be swapped between distinct teams (never shared inside the same team).
    #[default]
    ToaSwapBetweenTeams,
    /// Zero-swap / WhiWa-ready mode: Resonators, owned Weapons, AND Echoes are strictly disjoint
    /// across all selected teams.
    StrictNoShare,
}

/// Primary ranking metric for team recommendations and disjoint multi-team selection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountTeamSortMetric {
    /// Rank by actual current account DPS (real levels, Forte levels, weapon levels, real Echoes).
    #[default]
    CurrentDps,
    /// Rank by projected potential DPS (Lv.90, Weapon Lv.90, Forte 10, 10/10 nodes, padded Echoes).
    PotentialDps,
}

/// Owned or fallback Weapon candidate supplied to [`solve_account_teams`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountWeaponCandidate {
    /// Unique owned weapon instance ID (`Some(...)` for owned/virtual inventory weapons, `None` for fallback defaults).
    pub owned_weapon_id: Option<String>,
    /// Static weapon ID (e.g., `"ages_of_harvest"`).
    pub weapon_id: String,
    /// Display weapon name (e.g., `"Ages of Harvest"`).
    pub weapon_name: String,
    /// Weapon class label matching Resonator `weapon_type` (e.g., `"Broadblade"`, `"Sword"`).
    pub weapon_type: String,
    /// Weapon star rarity (`1..=5`).
    pub rarity: u8,
    /// Current weapon level (`1..=90`).
    pub level: u8,
    /// Weapon Syntonization rank (`1..=5`).
    pub rank: u8,
    /// Optional Resonator ID currently equipping this weapon (used as a gentle stability tie-breaker).
    pub equipped_by_resonator: Option<String>,
    /// Level-90 weapon stats at `rank`.
    pub stats_lvl90: WeaponStats,
}

/// Owned Resonator entry combining static metadata, saved build progression, and canonical rotation profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountResonatorEntry {
    /// Level-90 base Resonator statistics.
    pub resonator_lvl90: ResonatorStats,
    /// Display combat role label (e.g., `"Main DPS"`, `"Sub-DPS"`, `"Support"`).
    pub role: String,
    /// Weapon class wielded by this Resonator (e.g., `"Broadblade"`, `"Rectifier"`).
    pub weapon_type: String,
    /// Current Resonator level (`1..=120`).
    pub level: u8,
    /// Unlocked Resonance Chain sequence node (`0..=6`).
    pub sequence_node: u8,
    /// Pre-resolved cumulative sequence buffs for `1..=sequence_node`.
    #[serde(default)]
    pub sequence_buffs: ActiveBuffs,
    /// Current Forte skill levels `[Normal, Skill, Forte, Liberation, Intro]` (`1..=10`).
    pub forte_levels: [u8; 5],
    /// Count of unlocked Forte bonus stat & inherent nodes (`0..=10`).
    pub forte_bonus_nodes_unlocked: u8,
    /// Guaranteed class-compatible fallback weapon used when no unused owned weapon is available
    /// (always has `owned_weapon_id: None`).
    pub fallback_weapon: AccountWeaponCandidate,
    /// Primary stat scaling this Resonator's kit (`Atk`, `Hp`, or `Def`).
    pub scaling_stat: ScalingStat,
    /// Primary damage kind of this Resonator's main damage profile.
    pub primary_damage_kind: DamageKind,
    /// Recommended Echo cost layout (`"4-3-3-1-1"` or `"4-4-1-1-1"`).
    pub recommended_layout: String,
    /// Optional recommended primary Sonata set ID/name.
    pub recommended_sonata_id: Option<String>,
    /// Optional recommended secondary Sonata set ID/name (for `3p+2p` or `1p+2p+2p` sets).
    pub recommended_secondary_sonata_id: Option<String>,
    /// Optional recommended tertiary Sonata set ID/name (for `1p+2p+2p` triple-split sets).
    #[serde(default)]
    pub recommended_tertiary_sonata_id: Option<String>,
    /// Optional recommended piece count for the primary Sonata set (`1`, `3`, or `5`).
    pub recommended_sonata_pieces: Option<u8>,
    /// Recommended priority substats.
    #[serde(default)]
    pub recommended_substats: Vec<SubstatKind>,
    /// Canonical rotation profile from `data/v1/rotations.json`.
    pub profile: CanonicalRotationProfile,
}

/// Extensible solver constraints controlling rotation style, gear policy, ranking, and filters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountTeamSolverConstraints {
    /// Rotation execution style (`Standard` or `Quickswap`).
    #[serde(default)]
    pub rotation_style: RotationStyle,
    /// Gear sharing policy across disjoint teams (`ToaSwapBetweenTeams` or `StrictNoShare`).
    #[serde(default)]
    pub gear_sharing_policy: GearSharingPolicy,
    /// Ranking metric (`CurrentDps` or `PotentialDps`).
    #[serde(default)]
    pub sort_by: AccountTeamSortMetric,
    /// Maximum number of top ranked teams returned (clamped `1..=20`, default `5`).
    pub top_n: usize,
    /// Target disjoint team count (`None` = Auto max viable; `Some(k)` clamped `1..=8`).
    pub max_disjoint_teams: Option<usize>,
    /// Target enemy defensive and elemental resistance profile.
    pub enemy: EnemyProfile,
    /// If non-empty, each candidate team must include at least one member of one of these elements.
    #[serde(default)]
    pub required_elements: Vec<Element>,
    /// Candidate teams cannot include any member of these elements.
    #[serde(default)]
    pub excluded_elements: Vec<Element>,
    /// If non-empty, prioritize/require pinned Resonators in top teams and disjoint solutions.
    #[serde(default)]
    pub pinned_resonator_ids: Vec<String>,
    /// Teamwide combat stage buffs applied to every member during simulation (e.g., ToA floor buffs).
    #[serde(default)]
    pub stage_buffs: ActiveBuffs,
    /// Optional per-element enemy resistance overrides as decimals (e.g., `Havoc => 0.40`).
    /// Unlisted elements inherit `enemy.base_resistance`.
    #[serde(default)]
    pub enemy_resistances_by_element: HashMap<Element, f64>,
}

impl Default for AccountTeamSolverConstraints {
    fn default() -> Self {
        Self {
            rotation_style: RotationStyle::Standard,
            gear_sharing_policy: GearSharingPolicy::ToaSwapBetweenTeams,
            sort_by: AccountTeamSortMetric::CurrentDps,
            top_n: 5,
            max_disjoint_teams: None,
            enemy: EnemyProfile::standard(100, 0.10),
            required_elements: Vec::new(),
            excluded_elements: Vec::new(),
            pinned_resonator_ids: Vec::new(),
            stage_buffs: ActiveBuffs::default(),
            enemy_resistances_by_element: HashMap::new(),
        }
    }
}

/// Complete domain input for [`solve_account_teams`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountSolverInput {
    /// Owned Resonators in the user's account.
    pub resonators: Vec<AccountResonatorEntry>,
    /// Owned (or synthesized virtual) Weapons available for conflict-free assignment.
    pub owned_weapons: Vec<AccountWeaponCandidate>,
    /// Optional explicit owned weapon count reported in output (defaults to `owned_weapons.len()`).
    #[serde(default)]
    pub reported_owned_weapon_count: Option<usize>,
    /// Owned Echoes available for conflict-free assignment.
    pub echoes: Vec<Echo>,
    /// Solver constraints and filters.
    #[serde(default)]
    pub constraints: AccountTeamSolverConstraints,
    /// Pre-existing informational warnings (e.g., synthesized weapon notice from SQLite layer).
    #[serde(default)]
    pub initial_warnings: Vec<String>,
}

/// Per-member weapon, Echo, DPS, and ER assignment inside a [`RecommendedTeamSummary`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecommendedMemberAssignment {
    /// Stable Resonator ID.
    pub resonator_id: String,
    /// Resonator display name.
    pub resonator_name: String,
    /// Resonator element.
    pub element: Element,
    /// Display role label.
    pub role: String,
    /// Current Resonator level.
    pub level: u8,
    /// Unlocked Resonance Chain sequence node (`0..=6`).
    pub sequence_node: u8,
    /// Assigned owned weapon instance ID (`None` if using class fallback default).
    pub assigned_owned_weapon_id: Option<String>,
    /// Assigned static weapon ID.
    pub assigned_weapon_id: String,
    /// Assigned weapon display name.
    pub assigned_weapon_name: String,
    /// Current level of the assigned weapon.
    pub assigned_weapon_level: u8,
    /// Syntonization rank (`1..=5`) of the assigned weapon.
    pub assigned_weapon_rank: u8,
    /// Assigned real inventory Echo IDs (never includes synthetic potential placeholders).
    pub assigned_echo_ids: Vec<String>,
    /// Human-readable activated Sonata summary (e.g., `"5pc Sun-sinking Eclipse"` or `"Aucun Écho"`).
    pub assigned_sonata_summary: String,
    /// Current direct DPS contribution of this member.
    pub current_dps: f64,
    /// Percentage share of current team damage (`0.0..=100.0`).
    pub current_dps_share_pct: f64,
    /// Projected potential direct DPS contribution of this member.
    pub potential_dps: f64,
    /// Effective Energy Regen percentage on current build.
    pub effective_er_pct: f64,
    /// Required Energy Regen percentage after Battery reductions.
    pub required_er_pct: f64,
    /// Energy Regen deficit (`0.0` when met).
    pub er_deficit_pct: f64,
}

/// Complete simulation summary and conflict-free gear allocation for one recommended team.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecommendedTeamSummary {
    /// Canonical key: sorted lowercase Resonator IDs joined by `"+"`.
    pub team_key: String,
    /// Display team name ordered Main · Sub · Support (e.g., `"Phrolova · Cantarella · Shorekeeper"`).
    pub suggested_name: String,
    /// Team members in display/gear-priority order (`1..=3`).
    pub members: Vec<RecommendedMemberAssignment>,
    /// Rotation style evaluated.
    pub rotation_style: RotationStyle,
    /// `true` when `Quickswap` was requested and genuinely active for this team.
    pub effective_quickswap_active: bool,
    /// Total simulated rotation duration in seconds (including any ER deficit downtime).
    pub rotation_secs: f64,
    /// Actual current account team DPS.
    pub current_dps: f64,
    /// Projected potential team DPS (Lv.90 / Weapon Lv.90 / Forte 10 / 10 nodes).
    pub potential_dps: f64,
    /// Percentage upside from `current_dps` to `potential_dps` (`>= 0.0`).
    pub potential_upside_pct: f64,
    /// Expected Negative Status damage contributed across one rotation.
    pub negative_status_damage: f64,
    /// Human-readable active team synergy explanations.
    pub synergy_reasons: Vec<String>,
    /// Human-readable Energy Regen deficit warnings.
    pub er_warnings: Vec<String>,
    /// Deduplicated elements represented in this team.
    pub elements: Vec<Element>,
}

/// Complete output of [`solve_account_teams`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccountTeamRecommendations {
    /// Requested rotation style.
    pub rotation_style: RotationStyle,
    /// Requested gear sharing policy for disjoint multi-team solving.
    pub gear_sharing_policy: GearSharingPolicy,
    /// Requested primary ranking metric.
    pub sort_by: AccountTeamSortMetric,
    /// Total owned Resonators in the account (before element filters).
    pub owned_resonator_count: usize,
    /// Total owned Weapons reported for the account.
    pub owned_weapon_count: usize,
    /// Total owned Echoes in the account.
    pub owned_echo_count: usize,
    /// Number of unique candidate teams evaluated via full theorycraft simulation.
    pub evaluated_candidates: usize,
    /// Highest-ranked single team (`top_teams.first()`).
    pub best_team: Option<RecommendedTeamSummary>,
    /// Ranked Top-N teams sorted descending by `sort_by`.
    pub top_teams: Vec<RecommendedTeamSummary>,
    /// Best disjoint multi-team roster sorted descending by `sort_by`.
    pub disjoint_teams: Vec<RecommendedTeamSummary>,
    /// Sum of `current_dps` across all `disjoint_teams`.
    pub disjoint_total_current_dps: f64,
    /// Sum of `potential_dps` across all `disjoint_teams`.
    pub disjoint_total_potential_dps: f64,
    /// Sorted IDs of owned Resonators not assigned to any team in `disjoint_teams`.
    pub unused_owned_resonator_ids: Vec<String>,
    /// Non-fatal informational warnings in French.
    pub warnings: Vec<String>,
    /// Active Tower of Adversity floor display name when solved against a ToA floor preset.
    #[serde(default)]
    pub active_toa_floor_name: Option<String>,
}

/// Precomputed lightweight metadata for an inventory Echo to keep per-member picking blazingly fast.
struct IndexedEcho<'a> {
    echo: &'a Echo,
    sonata_key: String,
    species_key: String,
    er_value: f64,
    owner_key: Option<String>,
    has_support_main_passive: bool,
    has_dps_main_passive: bool,
}

/// Precomputed metadata for an eligible Resonator used in screening and gear allocation.
struct PreparedResonator<'a> {
    entry: &'a AccountResonatorEntry,
    id_lower: String,
    /// Compact dense slot index (`0..distinct_identities`) shared by all variants of the same physical entity (e.g., all `rover_*`).
    identity_slot: usize,
    primary_sonata_key: Option<String>,
    secondary_sonata_key: Option<String>,
    tertiary_sonata_key: Option<String>,
    is_pure_support: bool,
    is_healer: bool,
    role_priority: u8,
    solo_score: f64,
}

/// Screened candidate trio before full simulation.
#[derive(Debug, Clone)]
struct ScreenedCandidate {
    indices: Vec<usize>,
    heuristic_score: f64,
    covers_pinned_count: usize,
}

/// Evaluated candidate team retaining its member indices and canonical identity bitmask for fast disjoint solving.
#[derive(Debug, Clone)]
struct EvaluatedCandidate {
    indices: Vec<usize>,
    mask: u128,
    pinned_covered: usize,
    summary: RecommendedTeamSummary,
}

/// Solves for the best account team, Top-N teams, and optimal disjoint multi-team roster.
pub fn solve_account_teams(
    input: &AccountSolverInput,
) -> Result<AccountTeamRecommendations, DomainError> {
    input.constraints.enemy.validate()?;
    input.constraints.stage_buffs.validate()?;
    for &res in input.constraints.enemy_resistances_by_element.values() {
        if !res.is_finite() {
            return Err(DomainError::InvalidStat {
                field: "enemy_resistances_by_element",
                value: res,
            });
        }
    }

    let constraints = &input.constraints;
    let top_n = constraints.top_n.clamp(1, 20);
    let max_disjoint_req = constraints.max_disjoint_teams.map(|k| k.clamp(1, 8));
    let mut warnings = input.initial_warnings.clone();

    // Deduplicate owned Resonators defensively by lowercase ID while preserving deterministic order.
    let mut seen_res_ids: HashSet<String> = HashSet::with_capacity(input.resonators.len());
    let mut unique_resonators: Vec<&AccountResonatorEntry> =
        Vec::with_capacity(input.resonators.len());
    for entry in &input.resonators {
        let key = entry.resonator_lvl90.id.trim().to_ascii_lowercase();
        if !key.is_empty() && seen_res_ids.insert(key) {
            unique_resonators.push(entry);
        }
    }

    let owned_resonator_count = unique_resonators.len();
    let owned_weapon_count = input
        .reported_owned_weapon_count
        .unwrap_or(input.owned_weapons.len());
    let owned_echo_count = input.echoes.len();

    if unique_resonators.is_empty() {
        warnings.push(
            "Aucun résonateur enregistré dans votre compte. Importez ou ajoutez vos résonateurs dans Mon Compte pour générer des recommandations d'équipes.".to_string(),
        );
        return Ok(empty_recommendations(
            constraints,
            owned_resonator_count,
            owned_weapon_count,
            owned_echo_count,
            Vec::new(),
            warnings,
        ));
    }

    let all_owned_ids_sorted: Vec<String> = {
        let mut ids: Vec<String> = unique_resonators
            .iter()
            .map(|r| r.resonator_lvl90.id.clone())
            .collect();
        ids.sort();
        ids
    };

    // Keep only validated inventory Echoes so malformed external data never aborts account solving.
    let valid_echoes: Vec<IndexedEcho<'_>> = input
        .echoes
        .iter()
        .filter(|echo| echo.validate().is_ok())
        .map(index_echo)
        .collect();

    // Filter out excluded elements.
    let excluded_set: HashSet<Element> = constraints.excluded_elements.iter().copied().collect();
    let required_set: HashSet<Element> = constraints.required_elements.iter().copied().collect();

    let eligible_entries: Vec<&AccountResonatorEntry> = unique_resonators
        .iter()
        .copied()
        .filter(|entry| !excluded_set.contains(&entry.resonator_lvl90.element))
        .collect();

    if eligible_entries.is_empty() {
        warnings.push(
            "Aucun résonateur disponible après application des filtres d'éléments exclus."
                .to_string(),
        );
        return Ok(empty_recommendations(
            constraints,
            owned_resonator_count,
            owned_weapon_count,
            owned_echo_count,
            all_owned_ids_sorted,
            warnings,
        ));
    }

    if !required_set.is_empty()
        && !eligible_entries
            .iter()
            .any(|entry| required_set.contains(&entry.resonator_lvl90.element))
    {
        warnings.push(
            "Aucun résonateur disponible ne correspond aux éléments requis demandés.".to_string(),
        );
        return Ok(empty_recommendations(
            constraints,
            owned_resonator_count,
            owned_weapon_count,
            owned_echo_count,
            all_owned_ids_sorted,
            warnings,
        ));
    }

    // Prepare Resonators with solo scores, canonical Rover vigor identity, and dense identity slot.
    let mut identity_slot_by_key: HashMap<String, usize> = HashMap::new();
    let prepared: Vec<PreparedResonator<'_>> = eligible_entries
        .iter()
        .map(|&entry| {
            let id_lower = entry.resonator_lvl90.id.trim().to_ascii_lowercase();
            let vigor_identity = canonical_vigor_identity(&id_lower);
            let next_slot = identity_slot_by_key.len();
            let identity_slot = *identity_slot_by_key
                .entry(vigor_identity)
                .or_insert(next_slot);
            prepare_resonator(entry, constraints, identity_slot)
        })
        .collect();
    let distinct_identity_count = identity_slot_by_key.len();

    // Resolve pinned Resonators.
    let owned_id_set: HashSet<String> = unique_resonators
        .iter()
        .map(|r| r.resonator_lvl90.id.trim().to_ascii_lowercase())
        .collect();
    let eligible_idx_by_id: HashMap<&str, usize> = prepared
        .iter()
        .enumerate()
        .map(|(idx, p)| (p.id_lower.as_str(), idx))
        .collect();

    let mut pinned_indices: Vec<usize> = Vec::new();
    let mut seen_pinned: HashSet<String> = HashSet::new();
    for raw_pin in &constraints.pinned_resonator_ids {
        let pin_lower = raw_pin.trim().to_ascii_lowercase();
        if pin_lower.is_empty() || !seen_pinned.insert(pin_lower.clone()) {
            continue;
        }
        if let Some(&idx) = eligible_idx_by_id.get(pin_lower.as_str()) {
            pinned_indices.push(idx);
        } else if owned_id_set.contains(&pin_lower) {
            warnings.push(format!(
                "Résonateur épinglé exclu par le filtre d'éléments : {raw_pin}."
            ));
        } else {
            warnings.push(format!(
                "Résonateur épinglé introuvable dans votre compte : {raw_pin}."
            ));
        }
    }
    let pinned_set: HashSet<usize> = pinned_indices.iter().copied().collect();

    // Edge case: fewer than 3 distinct canonical identities (e.g., 1-2 Resonators or multiple Rover forms only)
    // -> gracefully form a reduced team with at most one variant per canonical identity.
    if distinct_identity_count < 3 {
        let mut best_by_identity: HashMap<usize, usize> = HashMap::new();
        for (idx, prep) in prepared.iter().enumerate() {
            best_by_identity
                .entry(prep.identity_slot)
                .and_modify(|cur| {
                    let cand_pinned = pinned_set.contains(&idx);
                    let cur_pinned = pinned_set.contains(cur);
                    let replace = (cand_pinned && !cur_pinned)
                        || (cand_pinned == cur_pinned
                            && (prep.solo_score > prepared[*cur].solo_score + EPSILON
                                || ((prep.solo_score - prepared[*cur].solo_score).abs()
                                    <= EPSILON
                                    && prep.id_lower < prepared[*cur].id_lower)));
                    if replace {
                        *cur = idx;
                    }
                })
                .or_insert(idx);
        }
        let mut member_indices: Vec<usize> = best_by_identity.into_values().collect();
        member_indices.sort_unstable();

        let summary = evaluate_candidate_team(
            &prepared,
            &member_indices,
            &input.owned_weapons,
            &valid_echoes,
            constraints,
            None,
            None,
        )?;
        warnings.push(format!(
            "Moins de 3 résonateurs disponibles : équipe réduite générée ({} membre(s)).",
            member_indices.len()
        ));
        maybe_append_underbuilt_best_team_warning(&prepared, Some(&summary), &mut warnings);

        let disjoint_teams = if max_disjoint_req == Some(0) {
            Vec::new()
        } else {
            vec![summary.clone()]
        };
        let disjoint_total_current_dps: f64 = disjoint_teams.iter().map(|t| t.current_dps).sum();
        let disjoint_total_potential_dps: f64 =
            disjoint_teams.iter().map(|t| t.potential_dps).sum();
        let unused = compute_unused_resonators(&all_owned_ids_sorted, &disjoint_teams);

        return Ok(AccountTeamRecommendations {
            rotation_style: constraints.rotation_style,
            gear_sharing_policy: constraints.gear_sharing_policy,
            sort_by: constraints.sort_by,
            owned_resonator_count,
            owned_weapon_count,
            owned_echo_count,
            evaluated_candidates: 1,
            best_team: Some(summary.clone()),
            top_teams: vec![summary],
            disjoint_teams,
            disjoint_total_current_dps,
            disjoint_total_potential_dps,
            unused_owned_resonator_ids: unused,
            warnings,
            active_toa_floor_name: None,
        });
    }

    // Stage 1: Fast heuristic screening over all valid 3-member trios.
    let pair_scores = build_pair_synergy_matrix(&prepared, constraints.rotation_style);
    let screened = screen_candidate_trios(
        &prepared,
        &pair_scores,
        &required_set,
        &pinned_set,
        constraints.rotation_style,
    );

    if screened.is_empty() {
        warnings.push(
            "Aucune combinaison d'équipe valide ne respecte l'ensemble des contraintes demandées."
                .to_string(),
        );
        return Ok(empty_recommendations(
            constraints,
            owned_resonator_count,
            owned_weapon_count,
            owned_echo_count,
            all_owned_ids_sorted,
            warnings,
        ));
    }

    // Stage 2: Exact deterministic simulation via `simulate_canonical_team` with conflict-free gear.
    let mut evaluated: Vec<EvaluatedCandidate> = Vec::with_capacity(screened.len());
    for cand in &screened {
        let summary = evaluate_candidate_team(
            &prepared,
            &cand.indices,
            &input.owned_weapons,
            &valid_echoes,
            constraints,
            None,
            None,
        )?;
        let mask = indices_to_identity_mask(&prepared, &cand.indices);
        evaluated.push(EvaluatedCandidate {
            indices: cand.indices.clone(),
            mask,
            pinned_covered: cand.covers_pinned_count,
            summary,
        });
    }
    let mut evaluated_candidates = evaluated.len();

    // Sort all evaluated teams descending by primary score (tie-break deterministically by team_key).
    evaluated.sort_by(|a, b| compare_evaluated_desc(a, b, constraints.sort_by));

    // Build Top-N list (honoring pinned Resonator constraints for single-team recommendations).
    let required_pin_count_for_top = if pinned_indices.is_empty() {
        0
    } else if pinned_indices.len() <= 3 {
        pinned_indices.len()
    } else {
        1
    };

    let mut top_candidates: Vec<&EvaluatedCandidate> = evaluated
        .iter()
        .filter(|cand| cand.pinned_covered >= required_pin_count_for_top)
        .collect();
    if top_candidates.is_empty() && !pinned_indices.is_empty() {
        // Fallback if required_elements + pinned (or multiple pinned Rover variants) cannot be satisfied simultaneously.
        warnings.push(
            "Impossible de réunir tous les résonateurs épinglés dans une même équipe avec les filtres actifs ; affichage des meilleures alternatives.".to_string(),
        );
        top_candidates = evaluated.iter().collect();
    }

    let top_teams: Vec<RecommendedTeamSummary> = top_candidates
        .into_iter()
        .take(top_n)
        .map(|cand| cand.summary.clone())
        .collect();
    let best_team = top_teams.first().cloned();
    maybe_append_underbuilt_best_team_warning(&prepared, best_team.as_ref(), &mut warnings);

    // Stage 3: Disjoint Multi-Team Solver (all Rover variants share one canonical disjoint slot).
    let max_possible_teams = (distinct_identity_count / 3).min(8);
    let target_k = match max_disjoint_req {
        Some(k) => k.min(max_possible_teams),
        None => max_possible_teams,
    };

    let disjoint_teams = if target_k == 0 {
        Vec::new()
    } else {
        match constraints.gear_sharing_policy {
            GearSharingPolicy::ToaSwapBetweenTeams => solve_disjoint_toa_swap(
                &evaluated,
                target_k,
                constraints.sort_by,
                pinned_indices.len(),
            ),
            GearSharingPolicy::StrictNoShare => solve_disjoint_strict_no_share(
                &prepared,
                &pair_scores,
                &required_set,
                &pinned_set,
                &evaluated,
                &input.owned_weapons,
                &valid_echoes,
                constraints,
                target_k,
                &mut evaluated_candidates,
            )?,
        }
    };

    let disjoint_total_current_dps: f64 = disjoint_teams.iter().map(|t| t.current_dps).sum();
    let disjoint_total_potential_dps: f64 = disjoint_teams.iter().map(|t| t.potential_dps).sum();
    let unused_owned_resonator_ids =
        compute_unused_resonators(&all_owned_ids_sorted, &disjoint_teams);

    Ok(AccountTeamRecommendations {
        rotation_style: constraints.rotation_style,
        gear_sharing_policy: constraints.gear_sharing_policy,
        sort_by: constraints.sort_by,
        owned_resonator_count,
        owned_weapon_count,
        owned_echo_count,
        evaluated_candidates,
        best_team,
        top_teams,
        disjoint_teams,
        disjoint_total_current_dps,
        disjoint_total_potential_dps,
        unused_owned_resonator_ids,
        warnings,
        active_toa_floor_name: None,
    })
}

fn empty_recommendations(
    constraints: &AccountTeamSolverConstraints,
    owned_resonator_count: usize,
    owned_weapon_count: usize,
    owned_echo_count: usize,
    unused_owned_resonator_ids: Vec<String>,
    warnings: Vec<String>,
) -> AccountTeamRecommendations {
    AccountTeamRecommendations {
        rotation_style: constraints.rotation_style,
        gear_sharing_policy: constraints.gear_sharing_policy,
        sort_by: constraints.sort_by,
        owned_resonator_count,
        owned_weapon_count,
        owned_echo_count,
        evaluated_candidates: 0,
        best_team: None,
        top_teams: Vec::new(),
        disjoint_teams: Vec::new(),
        disjoint_total_current_dps: 0.0,
        disjoint_total_potential_dps: 0.0,
        unused_owned_resonator_ids,
        warnings,
        active_toa_floor_name: None,
    }
}

fn compute_unused_resonators(
    all_owned_ids_sorted: &[String],
    disjoint_teams: &[RecommendedTeamSummary],
) -> Vec<String> {
    let used: HashSet<String> = disjoint_teams
        .iter()
        .flat_map(|t| t.members.iter())
        .map(|m| m.resonator_id.trim().to_ascii_lowercase())
        .collect();
    all_owned_ids_sorted
        .iter()
        .filter(|id| !used.contains(&id.trim().to_ascii_lowercase()))
        .cloned()
        .collect()
}

fn primary_score(team: &RecommendedTeamSummary, sort_by: AccountTeamSortMetric) -> f64 {
    match sort_by {
        AccountTeamSortMetric::CurrentDps => team.current_dps,
        AccountTeamSortMetric::PotentialDps => team.potential_dps,
    }
}

fn compare_evaluated_desc(
    a: &EvaluatedCandidate,
    b: &EvaluatedCandidate,
    sort_by: AccountTeamSortMetric,
) -> Ordering {
    primary_score(&b.summary, sort_by)
        .total_cmp(&primary_score(&a.summary, sort_by))
        .then_with(|| b.summary.potential_dps.total_cmp(&a.summary.potential_dps))
        .then_with(|| a.summary.team_key.cmp(&b.summary.team_key))
}

fn indices_to_identity_mask(prepared: &[PreparedResonator<'_>], indices: &[usize]) -> u128 {
    let mut mask = 0_u128;
    for &idx in indices {
        let slot = prepared[idx].identity_slot;
        if slot < 128 {
            mask |= 1_u128 << slot;
        }
    }
    mask
}

fn maybe_append_underbuilt_best_team_warning(
    prepared: &[PreparedResonator<'_>],
    best_team: Option<&RecommendedTeamSummary>,
    warnings: &mut Vec<String>,
) {
    let Some(team) = best_team else {
        return;
    };
    let has_underbuilt_member = team.members.iter().any(|member| {
        let incomplete_echoes = member.assigned_echo_ids.len() < 4;
        let forte_all_lv1 = prepared
            .iter()
            .find(|p| p.id_lower == member.resonator_id.trim().to_ascii_lowercase())
            .is_some_and(|p| p.entry.forte_levels == [1, 1, 1, 1, 1]);
        incomplete_echoes || forte_all_lv1
    });
    if has_underbuilt_member {
        warnings.push(
            "Certains persos de votre meilleure équipe sont encore à Forte Lv.1 ou avec des Échos incomplets : le DPS Actuel est donc très sous-estimé par rapport au DPS Potentiel.".to_string(),
        );
    }
}

/// Normalizes a Sonata set name or ID into canonical snake_case (matching `stats.rs`).
fn normalize_sonata_key(raw: &str) -> String {
    let mut key = String::with_capacity(raw.len());
    let mut prev_sep = true;
    for ch in raw.trim().chars() {
        if matches!(ch, '\'' | '’') {
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            key.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep {
            key.push('_');
            prev_sep = true;
        }
    }
    if key.ends_with('_') {
        key.pop();
    }
    key
}

fn index_echo(echo: &Echo) -> IndexedEcho<'_> {
    let sonata_key = normalize_sonata_key(&echo.sonata_set);
    let species_key = echo.name.trim().to_ascii_lowercase();
    let mut er_value = if echo.main_stat_kind == MainStatKind::EnergyRegen {
        echo.main_stat_value
    } else {
        0.0
    };
    for sub in &echo.substats {
        if sub.kind == SubstatKind::EnergyRegen {
            er_value += sub.value;
        }
    }
    let owner_key = echo
        .locked_by_resonator
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let has_support_main_passive = species_key.contains("fallacy of no return")
        || species_key.contains("bell-borne")
        || species_key.contains("bell borne")
        || species_key.contains("impermanence heron");
    let has_dps_main_passive = echo.cost == EchoCost::Cost4 && !has_support_main_passive;

    IndexedEcho {
        echo,
        sonata_key,
        species_key,
        er_value,
        owner_key,
        has_support_main_passive,
        has_dps_main_passive,
    }
}

/// Returns `true` for dedicated sustain Healers (e.g., Shorekeeper, Verina, Baizhi, Mornye,
/// Suisui, Youhu, Buling, Rover Aero) while excluding Sub-DPS hybrids that carry secondary
/// healing utility (e.g., Cantarella, Brant, Iuno) so meta teams like
/// `Phrolova + Cantarella + Shorekeeper` remain legal.
fn is_healer(entry: &AccountResonatorEntry) -> bool {
    entry.profile.has_tag(ArchetypeTag::Healer)
        && !entry.profile.has_tag(ArchetypeTag::MainDps)
        && !entry.profile.has_tag(ArchetypeTag::SubDps)
}

fn prepare_resonator<'a>(
    entry: &'a AccountResonatorEntry,
    constraints: &AccountTeamSolverConstraints,
    identity_slot: usize,
) -> PreparedResonator<'a> {
    let profile = &entry.profile;
    let is_main = profile.has_tag(ArchetypeTag::MainDps);
    let is_sub = profile.has_tag(ArchetypeTag::SubDps);
    let is_pure_support = !is_main && !is_sub;
    let dedicated_healer = is_healer(entry);
    let role_priority = if is_main {
        0
    } else if is_sub {
        1
    } else {
        2
    };

    // Lightweight solo power proxy for pre-screening & member priority ordering.
    let mv_sum: f64 = profile.actions.iter().map(|a| a.mv_lvl10).sum();
    let field_time = profile.base_field_time_secs.max(2.0);
    let mut solo_score = (mv_sum / field_time) * 10.0;

    if constraints.sort_by == AccountTeamSortMetric::CurrentDps {
        let level_ratio = (f64::from(entry.level.clamp(1, 90)) / 90.0).powf(1.2);
        let avg_forte = entry
            .forte_levels
            .iter()
            .map(|&lv| f64::from(lv.clamp(1, 10)))
            .sum::<f64>()
            / 5.0;
        let forte_ratio = 0.55 + 0.45 * (avg_forte / 10.0);
        solo_score *= level_ratio * forte_ratio;
    }

    // Scale damage pre-screening proxy by per-element resistance overrides when active so
    // non-resisted carries surface reliably even on large rosters.
    if !is_pure_support {
        if let Some(&el_res) = constraints
            .enemy_resistances_by_element
            .get(&entry.resonator_lvl90.element)
        {
            let base_mult = resistance_multiplier(constraints.enemy.effective_resistance());
            if base_mult > EPSILON {
                let effective_el_res = el_res - constraints.enemy.resistance_shred;
                let el_mult = resistance_multiplier(effective_el_res);
                solo_score *= (el_mult / base_mult).clamp(0.15, 2.0);
            }
        }
    }

    // Add value for team-wide supports so they remain strongly represented during screening.
    if profile.outro_rule.is_teamwide {
        solo_score += 35.0;
    }
    if !profile.stat_conversions.is_empty() {
        solo_score += 20.0;
    }

    PreparedResonator {
        entry,
        id_lower: entry.resonator_lvl90.id.trim().to_ascii_lowercase(),
        identity_slot,
        primary_sonata_key: entry
            .recommended_sonata_id
            .as_deref()
            .map(normalize_sonata_key)
            .filter(|k| !k.is_empty()),
        secondary_sonata_key: entry
            .recommended_secondary_sonata_id
            .as_deref()
            .map(normalize_sonata_key)
            .filter(|k| !k.is_empty()),
        tertiary_sonata_key: entry
            .recommended_tertiary_sonata_id
            .as_deref()
            .map(normalize_sonata_key)
            .filter(|k| !k.is_empty()),
        is_pure_support,
        is_healer: dedicated_healer,
        role_priority,
        solo_score,
    }
}

/// Computes pairwise synergy scores between every pair of eligible Resonators in `O(N^2)`.
fn build_pair_synergy_matrix(
    prepared: &[PreparedResonator<'_>],
    rotation_style: RotationStyle,
) -> Vec<Vec<f64>> {
    let n = prepared.len();
    let mut matrix = vec![vec![0.0_f64; n]; n];

    for i in 0..n {
        for j in (i + 1)..n {
            let s = directed_pair_synergy(&prepared[i], &prepared[j], rotation_style)
                + directed_pair_synergy(&prepared[j], &prepared[i], rotation_style);
            matrix[i][j] = s;
            matrix[j][i] = s;
        }
    }
    matrix
}

fn directed_pair_synergy(
    src: &PreparedResonator<'_>,
    dst: &PreparedResonator<'_>,
    rotation_style: RotationStyle,
) -> f64 {
    let sp = &src.entry.profile;
    let dp = &dst.entry.profile;
    let dst_el = dst.entry.resonator_lvl90.element;
    let src_el = src.entry.resonator_lvl90.element;
    let mut score = 0.0;

    // 1. Targeted Outro compatibility toward a carry/sub-DPS.
    let outro = &sp.outro_rule;
    if !outro.is_empty() && !dst.is_pure_support {
        let role_mult = if dp.has_tag(ArchetypeTag::MainDps) {
            1.0
        } else {
            0.55
        };
        if outro.is_teamwide {
            score += (outro.all_dmg_amp * 140.0 + 18.0) * role_mult;
        } else {
            if let Some(target_el) = outro.target_element {
                if target_el == dst_el {
                    score += outro.element_amp * 140.0 * role_mult;
                }
            }
            if let Some(target_dk) = outro.target_damage_kind {
                let dst_uses_kind = dp
                    .actions
                    .iter()
                    .any(|a| a.damage_kind == target_dk && a.mv_lvl10 > 0.5);
                if dst_uses_kind || dst.entry.primary_damage_kind == target_dk {
                    score += outro.damage_kind_amp * 110.0 * role_mult;
                }
            }
            if outro.all_dmg_amp > 0.0 {
                score += outro.all_dmg_amp * 120.0 * role_mult;
            }
        }
    }

    // 2. Coordinated Attack synergy (e.g., Zhezhi/Yinlin/Cantarella/Mortefi -> Jinhsi).
    let dst_scales_coord = dp.actions.iter().any(|a| a.scales_with_coordinated_stacks);
    if dst_scales_coord && sp.has_tag(ArchetypeTag::CoordinatedAttacker) {
        score += if src_el != dst_el { 60.0 } else { 18.0 };
    }

    // 3. Negative Status Applier -> Detonator synergies.
    if sp.has_tag(ArchetypeTag::SpectroFrazzleApplier)
        && dp.has_tag(ArchetypeTag::SpectroFrazzleDetonator)
    {
        score += 65.0;
    }
    if sp.has_tag(ArchetypeTag::AeroErosionApplier)
        && dp.has_tag(ArchetypeTag::AeroErosionDetonator)
    {
        score += 65.0;
    }
    if sp.has_tag(ArchetypeTag::HavocBaneApplier) && !dst.is_pure_support {
        score += 20.0;
    }

    // 4. Echo Skill DPS synergy (Phrolova + Cantarella/Qiuyuan/Roccia, Galbrena + Qiuyuan).
    if sp.has_tag(ArchetypeTag::EchoSkillDps)
        && dp.has_tag(ArchetypeTag::EchoSkillDps)
        && dp.has_tag(ArchetypeTag::MainDps)
    {
        score += 42.0;
    }

    // 5. Battery synergy for ER-hungry teammates.
    if sp.has_tag(ArchetypeTag::Battery) && dp.er_requirement_base_pct >= 130.0 {
        score += 12.0;
    }

    // 6. Quickswap synergy when Quickswap mode is selected.
    if rotation_style == RotationStyle::Quickswap
        && sp.has_tag(ArchetypeTag::QuickswapFriendly)
        && dp.has_tag(ArchetypeTag::QuickswapFriendly)
    {
        score += 24.0;
    }

    // 7. Stat conversion teamwide buffs (Shorekeeper / Mornye).
    for conv in &sp.stat_conversions {
        if matches!(
            conv,
            StatConversionRule::ErToTeamCrit { .. } | StatConversionRule::DefToTeamCritDmg { .. }
        ) && !dst.is_pure_support
        {
            score += 26.0;
        }
    }

    score
}

fn score_trio_heuristic(
    prepared: &[PreparedResonator<'_>],
    pair_scores: &[Vec<f64>],
    i: usize,
    j: usize,
    k: usize,
    rotation_style: RotationStyle,
) -> f64 {
    let a = &prepared[i];
    let b = &prepared[j];
    let c = &prepared[k];

    let mut score = a.solo_score
        + b.solo_score
        + c.solo_score
        + pair_scores[i][j]
        + pair_scores[i][k]
        + pair_scores[j][k];

    let members = [a, b, c];
    let main_count = members
        .iter()
        .filter(|m| m.entry.profile.has_tag(ArchetypeTag::MainDps))
        .count();
    let sub_count = members
        .iter()
        .filter(|m| m.entry.profile.has_tag(ArchetypeTag::SubDps))
        .count();
    let pure_support_count = members.iter().filter(|m| m.is_pure_support).count();
    let has_sustain = members.iter().any(|m| {
        m.entry.profile.has_tag(ArchetypeTag::Healer)
            || m.entry.profile.has_tag(ArchetypeTag::Support)
    });
    let qs_count = members
        .iter()
        .filter(|m| {
            m.entry.profile.has_tag(ArchetypeTag::QuickswapFriendly)
                || m.entry.profile.quickswap_field_time_secs + 0.25
                    < m.entry.profile.base_field_time_secs
        })
        .count();

    // Composition bonuses and degenerate-trio penalties.
    if main_count == 1 && sub_count >= 1 && has_sustain {
        score += 45.0;
    } else if main_count == 2 && has_sustain {
        score += if rotation_style == RotationStyle::Quickswap && qs_count >= 2 {
            48.0
        } else {
            24.0
        };
    } else if main_count >= 1 && has_sustain {
        score += 22.0;
    }

    if pure_support_count == 3 {
        score -= 180.0;
    } else if pure_support_count == 2 {
        score -= 22.0;
    }
    if main_count == 3 && (rotation_style != RotationStyle::Quickswap || qs_count < 2) {
        score -= 35.0;
    }

    score
}

/// Stage 1: Screens all valid 3-member trios and selects a high-quality + diverse subset
/// (<= [`MAX_SCREENED_CANDIDATES`]) for full simulation.
fn screen_candidate_trios(
    prepared: &[PreparedResonator<'_>],
    pair_scores: &[Vec<f64>],
    required_elements: &HashSet<Element>,
    pinned_set: &HashSet<usize>,
    rotation_style: RotationStyle,
) -> Vec<ScreenedCandidate> {
    let n = prepared.len();
    let distinct_non_healer_identities: usize = prepared
        .iter()
        .filter(|p| !p.is_healer)
        .map(|p| p.identity_slot)
        .collect::<HashSet<_>>()
        .len();
    let forbid_double_healer = distinct_non_healer_identities >= 2;
    let mut all_trios: Vec<ScreenedCandidate> = Vec::new();

    for i in 0..n {
        for j in (i + 1)..n {
            if prepared[i].identity_slot == prepared[j].identity_slot {
                continue;
            }
            for k in (j + 1)..n {
                if prepared[i].identity_slot == prepared[k].identity_slot
                    || prepared[j].identity_slot == prepared[k].identity_slot
                {
                    continue;
                }
                if forbid_double_healer {
                    let healer_count = usize::from(prepared[i].is_healer)
                        + usize::from(prepared[j].is_healer)
                        + usize::from(prepared[k].is_healer);
                    if healer_count >= 2 {
                        continue;
                    }
                }
                if !required_elements.is_empty() {
                    let has_req = required_elements
                        .contains(&prepared[i].entry.resonator_lvl90.element)
                        || required_elements.contains(&prepared[j].entry.resonator_lvl90.element)
                        || required_elements.contains(&prepared[k].entry.resonator_lvl90.element);
                    if !has_req {
                        continue;
                    }
                }
                let covers_pinned_count = usize::from(pinned_set.contains(&i))
                    + usize::from(pinned_set.contains(&j))
                    + usize::from(pinned_set.contains(&k));
                let heuristic_score =
                    score_trio_heuristic(prepared, pair_scores, i, j, k, rotation_style);
                all_trios.push(ScreenedCandidate {
                    indices: vec![i, j, k],
                    heuristic_score,
                    covers_pinned_count,
                });
            }
        }
    }

    if all_trios.len() <= MAX_SCREENED_CANDIDATES {
        all_trios.sort_by(|a, b| {
            b.heuristic_score
                .total_cmp(&a.heuristic_score)
                .then_with(|| a.indices.cmp(&b.indices))
        });
        return all_trios;
    }

    // Sort descending by heuristic score.
    all_trios.sort_by(|a, b| {
        b.heuristic_score
            .total_cmp(&a.heuristic_score)
            .then_with(|| a.indices.cmp(&b.indices))
    });

    let mut selected: Vec<ScreenedCandidate> = Vec::with_capacity(MAX_SCREENED_CANDIDATES);
    let mut selected_keys: HashSet<[usize; 3]> = HashSet::with_capacity(MAX_SCREENED_CANDIDATES);

    fn push_unique(
        selected: &mut Vec<ScreenedCandidate>,
        selected_keys: &mut HashSet<[usize; 3]>,
        cand: &ScreenedCandidate,
    ) {
        if selected.len() >= MAX_SCREENED_CANDIDATES {
            return;
        }
        let key = [cand.indices[0], cand.indices[1], cand.indices[2]];
        if selected_keys.insert(key) {
            selected.push(cand.clone());
        }
    }

    // 1. Pinned-satisfying trios first (guarantees pinned queries always get evaluated).
    if !pinned_set.is_empty() {
        let distinct_pinned_identities: usize = pinned_set
            .iter()
            .map(|&idx| prepared[idx].identity_slot)
            .collect::<HashSet<_>>()
            .len();
        let desired_pin_count = distinct_pinned_identities.min(3);
        let mut added_pinned = 0usize;
        for cand in &all_trios {
            if cand.covers_pinned_count >= desired_pin_count {
                push_unique(&mut selected, &mut selected_keys, cand);
                added_pinned += 1;
                if added_pinned >= TOP_PINNED_SCREENED {
                    break;
                }
            }
        }
        // Also ensure trios covering ANY single pinned resonator are included for disjoint rosters.
        if pinned_set.len() > 1 {
            let mut extra = 0usize;
            for cand in &all_trios {
                if cand.covers_pinned_count > 0 {
                    push_unique(&mut selected, &mut selected_keys, cand);
                    extra += 1;
                    if extra >= 16 {
                        break;
                    }
                }
            }
        }
    }

    // 2. Top global trios.
    for cand in all_trios.iter().take(TOP_GLOBAL_SCREENED) {
        push_unique(&mut selected, &mut selected_keys, cand);
    }

    // 3. Disjoint layer peeling: iteratively peel best disjoint layers so Team 2/3/4... have
    //    rich non-overlapping candidates even when 1-2 supports dominate the global top 50.
    let max_layers = (n / 3).min(8);
    let mut peeled_used_identities: HashSet<usize> = HashSet::new();
    for _ in 0..max_layers {
        let mut layer_added = 0usize;
        let mut first_layer_trio: Option<[usize; 3]> = None;
        for cand in &all_trios {
            if cand
                .indices
                .iter()
                .any(|&idx| peeled_used_identities.contains(&prepared[idx].identity_slot))
            {
                continue;
            }
            if first_layer_trio.is_none() {
                first_layer_trio = Some([cand.indices[0], cand.indices[1], cand.indices[2]]);
            }
            push_unique(&mut selected, &mut selected_keys, cand);
            layer_added += 1;
            if layer_added >= 10 || selected.len() >= MAX_SCREENED_CANDIDATES {
                break;
            }
        }
        if let Some(trio) = first_layer_trio {
            peeled_used_identities.extend(trio.into_iter().map(|idx| prepared[idx].identity_slot));
        } else {
            break;
        }
        if selected.len() >= MAX_SCREENED_CANDIDATES {
            break;
        }
    }

    // 4. Round-robin diversity fill per Resonator so every owned unit gets represented.
    let mut per_res_buckets: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (trio_idx, cand) in all_trios.iter().enumerate() {
        for &m in &cand.indices {
            if per_res_buckets[m].len() < 4 {
                per_res_buckets[m].push(trio_idx);
            }
        }
    }
    for depth in 0..4 {
        for bucket in &per_res_buckets {
            if let Some(&trio_idx) = bucket.get(depth) {
                push_unique(&mut selected, &mut selected_keys, &all_trios[trio_idx]);
                if selected.len() >= MAX_SCREENED_CANDIDATES {
                    break;
                }
            }
        }
        if selected.len() >= MAX_SCREENED_CANDIDATES {
            break;
        }
    }

    selected
}

/// Orders team members into Main DPS -> Sub-DPS -> Support/Healer priority order.
fn order_member_indices_for_display(
    prepared: &[PreparedResonator<'_>],
    member_indices: &[usize],
) -> Vec<usize> {
    let mut ordered = member_indices.to_vec();
    ordered.sort_by(|&a, &b| {
        prepared[a]
            .role_priority
            .cmp(&prepared[b].role_priority)
            .then_with(|| prepared[b].solo_score.total_cmp(&prepared[a].solo_score))
            .then_with(|| prepared[a].id_lower.cmp(&prepared[b].id_lower))
    });
    ordered
}

/// Allocates Weapons and Echoes conflict-free inside one team (optionally excluding externally used
/// gear for `StrictNoShare`), runs BOTH Current DPS and Potential DPS simulations, and builds
/// [`RecommendedTeamSummary`].
fn evaluate_candidate_team(
    prepared: &[PreparedResonator<'_>],
    raw_member_indices: &[usize],
    owned_weapons: &[AccountWeaponCandidate],
    valid_echoes: &[IndexedEcho<'_>],
    constraints: &AccountTeamSolverConstraints,
    excluded_owned_weapon_ids: Option<&HashSet<String>>,
    excluded_echo_ids: Option<&HashSet<String>>,
) -> Result<RecommendedTeamSummary, DomainError> {
    let ordered_indices = order_member_indices_for_display(prepared, raw_member_indices);
    let m = ordered_indices.len();

    let mut team_used_weapon_ids: HashSet<String> =
        excluded_owned_weapon_ids.cloned().unwrap_or_default();
    let mut team_used_echo_ids: HashSet<String> = excluded_echo_ids.cloned().unwrap_or_default();

    let mut chosen_weapons: Vec<AccountWeaponCandidate> = Vec::with_capacity(m);
    let mut chosen_echoes: Vec<Vec<Echo>> = Vec::with_capacity(m);

    // Allocate gear in Main DPS -> Sub-DPS -> Support priority order.
    for &idx in &ordered_indices {
        let member = &prepared[idx];
        let weapon = pick_best_weapon_for_member(
            member,
            owned_weapons,
            &mut team_used_weapon_ids,
            constraints.sort_by,
        );
        let echoes = pick_best_echoes_for_member(
            member,
            &weapon,
            valid_echoes,
            &mut team_used_echo_ids,
            constraints.sort_by,
        );
        chosen_weapons.push(weapon);
        chosen_echoes.push(echoes);
    }

    // Build Current simulation input.
    let mut current_members: Vec<CanonicalTeamMemberInput> = Vec::with_capacity(m);
    let mut potential_members: Vec<CanonicalTeamMemberInput> = Vec::with_capacity(m);

    for (pos, &idx) in ordered_indices.iter().enumerate() {
        let entry = prepared[idx].entry;
        let weapon = &chosen_weapons[pos];
        let echoes = &chosen_echoes[pos];

        // Lift sequence ER into base_energy_regen so Sonata ER thresholds (e.g. Tidebreaking 250%)
        // evaluate identically to `apply_saved_build_to_optimizer_inputs`.
        let mut res_lvl90 = entry.resonator_lvl90.clone();
        let mut seq_buffs = entry.sequence_buffs.clone();
        if seq_buffs.energy_regen.abs() > EPSILON {
            res_lvl90.base_energy_regen += seq_buffs.energy_regen;
            seq_buffs.energy_regen = 0.0;
        }

        // Combine teamwide stage buffs with any per-element enemy resistance override:
        // adjusting `res_shred` by `(base_resistance - element_res)` produces exact effective
        // resistance `element_res - total_shred` across all 3 WuWa RES brackets.
        let mut member_extra_buffs = constraints.stage_buffs.clone();
        if let Some(&element_res) = constraints
            .enemy_resistances_by_element
            .get(&entry.resonator_lvl90.element)
        {
            member_extra_buffs.res_shred += constraints.enemy.base_resistance - element_res;
        }

        current_members.push(CanonicalTeamMemberInput {
            resonator_lvl90: res_lvl90.clone(),
            weapon_lvl90: weapon.stats_lvl90.clone(),
            level: entry.level.clamp(1, 120),
            weapon_level: weapon.level.clamp(1, 90),
            sequence_node: entry.sequence_node.min(6),
            sequence_buffs: seq_buffs.clone(),
            forte_levels: entry.forte_levels.map(|lv| lv.clamp(1, 10)),
            forte_bonus_nodes_unlocked: entry.forte_bonus_nodes_unlocked.min(10),
            echoes: echoes.clone(),
            profile: entry.profile.clone(),
            extra_buffs: member_extra_buffs.clone(),
        });

        let pot_echoes = pad_potential_echoes(&prepared[idx], weapon, echoes);
        potential_members.push(CanonicalTeamMemberInput {
            resonator_lvl90: res_lvl90,
            weapon_lvl90: weapon.stats_lvl90.clone(),
            level: 90,
            weapon_level: 90,
            sequence_node: entry.sequence_node.min(6),
            sequence_buffs: seq_buffs,
            forte_levels: [10; 5],
            forte_bonus_nodes_unlocked: 10,
            echoes: pot_echoes,
            profile: entry.profile.clone(),
            extra_buffs: member_extra_buffs,
        });
    }

    let current_sim = simulate_canonical_team(&CanonicalTeamSimulationInput {
        members: current_members,
        rotation_style: constraints.rotation_style,
        enemy: constraints.enemy,
        apply_loadout_passives: true,
    })?;

    let potential_sim = simulate_canonical_team(&CanonicalTeamSimulationInput {
        members: potential_members,
        rotation_style: constraints.rotation_style,
        enemy: constraints.enemy,
        apply_loadout_passives: true,
    })?;

    let current_dps = current_sim.team_dps;
    let potential_dps = potential_sim.team_dps.max(current_dps);
    let potential_upside_pct = if current_dps > 1e-6 {
        ((potential_dps - current_dps) / current_dps * 100.0).max(0.0)
    } else {
        0.0
    };

    let mut members_out: Vec<RecommendedMemberAssignment> = Vec::with_capacity(m);
    let mut elements: Vec<Element> = Vec::with_capacity(m);
    let mut sorted_ids: Vec<String> = Vec::with_capacity(m);
    let mut display_names: Vec<String> = Vec::with_capacity(m);

    for (pos, &idx) in ordered_indices.iter().enumerate() {
        let entry = prepared[idx].entry;
        let weapon = &chosen_weapons[pos];
        let echoes = &chosen_echoes[pos];
        let cur_contrib = &current_sim.member_contributions[pos];
        let pot_contrib = &potential_sim.member_contributions[pos];

        let sonata_summary = format_sonata_summary(entry, weapon, echoes);
        let assigned_echo_ids: Vec<String> = echoes.iter().map(|e| e.id.clone()).collect();

        if !elements.contains(&entry.resonator_lvl90.element) {
            elements.push(entry.resonator_lvl90.element);
        }
        sorted_ids.push(prepared[idx].id_lower.clone());
        display_names.push(entry.resonator_lvl90.name.clone());

        members_out.push(RecommendedMemberAssignment {
            resonator_id: entry.resonator_lvl90.id.clone(),
            resonator_name: entry.resonator_lvl90.name.clone(),
            element: entry.resonator_lvl90.element,
            role: entry.role.clone(),
            level: entry.level,
            sequence_node: entry.sequence_node,
            assigned_owned_weapon_id: weapon.owned_weapon_id.clone(),
            assigned_weapon_id: weapon.weapon_id.clone(),
            assigned_weapon_name: weapon.weapon_name.clone(),
            assigned_weapon_level: weapon.level,
            assigned_weapon_rank: weapon.rank,
            assigned_echo_ids,
            assigned_sonata_summary: sonata_summary,
            current_dps: cur_contrib.dps,
            current_dps_share_pct: cur_contrib.dps_share_pct,
            potential_dps: pot_contrib.dps.max(cur_contrib.dps),
            effective_er_pct: cur_contrib.effective_er_pct,
            required_er_pct: cur_contrib.required_er_pct,
            er_deficit_pct: cur_contrib.er_deficit_pct,
        });
    }

    sorted_ids.sort();
    let team_key = sorted_ids.join("+");
    let suggested_name = display_names.join(" · ");

    let mut synergy_reasons: Vec<String> = Vec::with_capacity(current_sim.active_synergies.len());
    for reason in current_sim.active_synergies {
        if !synergy_reasons.contains(&reason) {
            synergy_reasons.push(reason);
        }
    }

    Ok(RecommendedTeamSummary {
        team_key,
        suggested_name,
        members: members_out,
        rotation_style: current_sim.rotation_style,
        effective_quickswap_active: current_sim.effective_quickswap_active,
        rotation_secs: current_sim.rotation_secs,
        current_dps,
        potential_dps,
        potential_upside_pct,
        negative_status_damage: current_sim.negative_status_damage,
        synergy_reasons,
        er_warnings: current_sim.er_warnings,
        elements,
    })
}

fn format_sonata_summary(
    entry: &AccountResonatorEntry,
    weapon: &AccountWeaponCandidate,
    echoes: &[Echo],
) -> String {
    if echoes.is_empty() {
        return "Aucun Écho".to_string();
    }
    let scaled_res = scale_resonator_stats_for_level(&entry.resonator_lvl90, entry.level);
    let scaled_wpn = scale_weapon_stats_for_level(&weapon.stats_lvl90, weapon.level);
    let echo_refs: Vec<&Echo> = echoes.iter().collect();
    let base_er = UnbuffedStatTotals::from_loadout_unchecked(&scaled_res, &scaled_wpn, &echo_refs)
        .energy_regen
        + entry.sequence_buffs.energy_regen;

    let (_, summaries) =
        evaluate_sonata_set_bonuses(&echo_refs, entry.resonator_lvl90.element, base_er);
    if summaries.is_empty() {
        return "Mix sans bonus de set".to_string();
    }
    summaries
        .iter()
        .map(|s| format!("{}pc {}", s.tier_activated, s.set_name))
        .collect::<Vec<_>>()
        .join(" + ")
}

/// Picks the highest-value unused owned weapon matching `member.entry.weapon_type`.
/// Falls back cleanly to `member.entry.fallback_weapon` (`owned_weapon_id: None`) when none exist.
fn pick_best_weapon_for_member(
    member: &PreparedResonator<'_>,
    owned_weapons: &[AccountWeaponCandidate],
    used_owned_weapon_ids: &mut HashSet<String>,
    sort_by: AccountTeamSortMetric,
) -> AccountWeaponCandidate {
    let mut best: Option<(f64, &AccountWeaponCandidate)> = None;

    for candidate in owned_weapons {
        if !candidate
            .weapon_type
            .eq_ignore_ascii_case(&member.entry.weapon_type)
        {
            continue;
        }
        if let Some(ref oid) = candidate.owned_weapon_id {
            if used_owned_weapon_ids.contains(oid) {
                continue;
            }
        }
        let score = score_weapon_for_member(member, candidate, sort_by);
        let replace = match best {
            None => true,
            Some((best_score, best_cand)) => {
                score > best_score + EPSILON
                    || ((score - best_score).abs() <= EPSILON
                        && compare_weapon_tiebreak(candidate, best_cand) == Ordering::Greater)
            }
        };
        if replace {
            best = Some((score, candidate));
        }
    }

    if let Some((_, chosen)) = best {
        if let Some(ref oid) = chosen.owned_weapon_id {
            used_owned_weapon_ids.insert(oid.clone());
        }
        return chosen.clone();
    }

    let mut fallback = member.entry.fallback_weapon.clone();
    fallback.owned_weapon_id = None;
    fallback
}

fn compare_weapon_tiebreak(a: &AccountWeaponCandidate, b: &AccountWeaponCandidate) -> Ordering {
    a.rarity
        .cmp(&b.rarity)
        .then_with(|| a.level.cmp(&b.level))
        .then_with(|| a.rank.cmp(&b.rank))
        .then_with(|| b.weapon_id.cmp(&a.weapon_id))
        .then_with(|| b.owned_weapon_id.cmp(&a.owned_weapon_id))
}

fn score_weapon_for_member(
    member: &PreparedResonator<'_>,
    weapon: &AccountWeaponCandidate,
    sort_by: AccountTeamSortMetric,
) -> f64 {
    let entry = member.entry;
    let res = &entry.resonator_lvl90;
    let scaled_wpn = match sort_by {
        AccountTeamSortMetric::CurrentDps => {
            scale_weapon_stats_for_level(&weapon.stats_lvl90, weapon.level.clamp(1, 90))
        }
        AccountTeamSortMetric::PotentialDps => weapon.stats_lvl90.clone(),
    };

    let has_er_to_crit = entry
        .profile
        .stat_conversions
        .iter()
        .any(|c| matches!(c, StatConversionRule::ErToTeamCrit { .. }));
    let has_er_to_atk = entry
        .profile
        .stat_conversions
        .iter()
        .any(|c| matches!(c, StatConversionRule::ErToSelfFlatAtk { .. }));
    let has_def_to_cd = entry
        .profile
        .stat_conversions
        .iter()
        .any(|c| matches!(c, StatConversionRule::DefToTeamCritDmg { .. }));

    let mut score = if member.is_pure_support {
        // Supports prioritize ER (especially Shorekeeper/Verina/Baizhi), scaling stat, and utility weapons.
        let er_weight = if has_er_to_crit || entry.profile.er_requirement_base_pct >= 180.0 {
            160.0
        } else {
            100.0
        };
        let mut s = 50.0 + scaled_wpn.energy_regen * er_weight + scaled_wpn.dmg_bonus * 20.0;
        match entry.scaling_stat {
            ScalingStat::Hp => s += scaled_wpn.hp_pct * 80.0,
            ScalingStat::Def => s += scaled_wpn.def_pct * if has_def_to_cd { 120.0 } else { 70.0 },
            ScalingStat::Atk => {
                s += (scaled_wpn.base_atk / 600.0) * 35.0 + scaled_wpn.atk_pct * 45.0
            }
        }
        if weapon.rarity >= 5 {
            s += 12.0;
        }
        s += f64::from(weapon.rank) * 1.5;
        s
    } else {
        // DPS / Sub-DPS: approximate effective damage multiplier assuming typical Lv.25 Echoes.
        let scaling_val = match entry.scaling_stat {
            ScalingStat::Atk => {
                (res.base_atk + scaled_wpn.base_atk) * (1.0 + scaled_wpn.atk_pct + 0.65) + 350.0
            }
            ScalingStat::Hp => res.base_hp * (1.0 + scaled_wpn.hp_pct + 0.55) + 4560.0,
            ScalingStat::Def => res.base_def * (1.0 + scaled_wpn.def_pct + 0.55),
        };
        let eff_cr = (res.base_crit_rate + scaled_wpn.crit_rate + 0.48).clamp(0.0, 1.0);
        let eff_cd = (res.base_crit_dmg + scaled_wpn.crit_dmg + 0.90) - 1.0;
        let crit_mult = 1.0 + eff_cr * eff_cd;
        let dmg_mult = 1.0 + 0.65 + scaled_wpn.dmg_bonus;

        let mut er_mult = 1.0;
        if has_er_to_atk {
            // Brant converts ER into massive flat ATK and wants >= 250% ER for Tidebreaking Courage.
            er_mult += scaled_wpn.energy_regen * 0.55;
        } else if entry.profile.er_requirement_base_pct >= 140.0 {
            er_mult += scaled_wpn.energy_regen * 0.18;
        } else {
            er_mult += scaled_wpn.energy_regen * 0.04;
        }

        scaling_val * crit_mult * dmg_mult * er_mult
    };

    // Tiny ownership stability preference so equal copies stay with their current owner.
    if weapon
        .equipped_by_resonator
        .as_deref()
        .is_some_and(|owner| owner.trim().eq_ignore_ascii_case(&member.id_lower))
    {
        score *= 1.003;
    }

    score
}

/// Fast deterministic conflict-free Echo picker for one member using bounded beam search across
/// recommended Sonata, inventory 5pc Sonata, and rainbow strategies.
fn pick_best_echoes_for_member(
    member: &PreparedResonator<'_>,
    weapon: &AccountWeaponCandidate,
    valid_echoes: &[IndexedEcho<'_>],
    used_echo_ids: &mut HashSet<String>,
    sort_by: AccountTeamSortMetric,
) -> Vec<Echo> {
    let available: Vec<&IndexedEcho<'_>> = valid_echoes
        .iter()
        .filter(|ie| !used_echo_ids.contains(&ie.echo.id))
        .collect();
    if available.is_empty() {
        return Vec::new();
    }

    let entry = member.entry;
    let scaled_res = match sort_by {
        AccountTeamSortMetric::CurrentDps => {
            scale_resonator_stats_for_level(&entry.resonator_lvl90, entry.level.clamp(1, 120))
        }
        AccountTeamSortMetric::PotentialDps => entry.resonator_lvl90.clone(),
    };
    let scaled_wpn = match sort_by {
        AccountTeamSortMetric::CurrentDps => {
            scale_weapon_stats_for_level(&weapon.stats_lvl90, weapon.level.clamp(1, 90))
        }
        AccountTeamSortMetric::PotentialDps => weapon.stats_lvl90.clone(),
    };

    // Precompute individual piece scores once for this member.
    let piece_scores: Vec<f64> = available
        .iter()
        .map(|ie| score_single_echo_for_member(member, ie))
        .collect();

    // Collect distinct species counts per Sonata set in the remaining pool.
    let mut species_by_sonata: HashMap<&str, HashSet<&str>> = HashMap::new();
    for ie in &available {
        if !ie.sonata_key.is_empty() {
            species_by_sonata
                .entry(ie.sonata_key.as_str())
                .or_default()
                .insert(ie.species_key.as_str());
        }
    }

    #[derive(Clone, Copy)]
    struct SonataStrategy<'a> {
        primary: Option<&'a str>,
        secondary: Option<&'a str>,
        tertiary: Option<&'a str>,
        primary_target: u8,
    }

    // Build compact list of Sonata targets to try.
    let mut strategies: Vec<SonataStrategy<'_>> = Vec::with_capacity(4);
    if let Some(ref primary) = member.primary_sonata_key {
        let pieces = entry.recommended_sonata_pieces.unwrap_or(5);
        let secondary = if pieces < 5 {
            member.secondary_sonata_key.as_deref()
        } else {
            None
        };
        let tertiary = if pieces == 1 {
            member.tertiary_sonata_key.as_deref()
        } else {
            None
        };
        strategies.push(SonataStrategy {
            primary: Some(primary.as_str()),
            secondary,
            tertiary,
            primary_target: pieces,
        });
    }

    // Add up to 2 best available 5pc sets from inventory that fit this member's element or role.
    let mut alt_sets: Vec<(&str, usize)> = species_by_sonata
        .iter()
        .filter(|(&set_key, species)| {
            species.len() >= 5
                && Some(set_key) != member.primary_sonata_key.as_deref()
                && sonata_fits_member(set_key, member)
        })
        .map(|(&set_key, species)| (set_key, species.len()))
        .collect();
    alt_sets.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    for (set_key, _) in alt_sets.into_iter().take(2) {
        strategies.push(SonataStrategy {
            primary: Some(set_key),
            secondary: None,
            tertiary: None,
            primary_target: 5,
        });
    }

    // Always try an unconstrained strategy (handles sparse inventories / strong off-set pieces).
    strategies.push(SonataStrategy {
        primary: None,
        secondary: None,
        tertiary: None,
        primary_target: 0,
    });

    let patterns: &[&[EchoCost]] = if entry.recommended_layout == "4-4-1-1-1" {
        &[
            &[
                EchoCost::Cost4,
                EchoCost::Cost4,
                EchoCost::Cost1,
                EchoCost::Cost1,
                EchoCost::Cost1,
            ],
            &[
                EchoCost::Cost4,
                EchoCost::Cost3,
                EchoCost::Cost3,
                EchoCost::Cost1,
                EchoCost::Cost1,
            ],
        ]
    } else {
        &[
            &[
                EchoCost::Cost4,
                EchoCost::Cost3,
                EchoCost::Cost3,
                EchoCost::Cost1,
                EchoCost::Cost1,
            ],
            &[
                EchoCost::Cost4,
                EchoCost::Cost4,
                EchoCost::Cost1,
                EchoCost::Cost1,
                EchoCost::Cost1,
            ],
        ]
    };

    let mut best_loadout_score = f64::NEG_INFINITY;
    let mut best_loadout: Vec<Echo> = Vec::new();

    for &strategy in &strategies {
        for pattern in patterns {
            let candidate_indices = build_loadout_for_strategy(
                member,
                &available,
                &piece_scores,
                pattern,
                strategy.primary,
                strategy.secondary,
                strategy.tertiary,
                strategy.primary_target,
            );
            if candidate_indices.is_empty() {
                continue;
            }
            let ordered = order_main_slot_best(
                &candidate_indices,
                &available,
                member,
                &scaled_res,
                &scaled_wpn,
            );
            let echo_refs: Vec<&Echo> = ordered.iter().map(|&i| available[i].echo).collect();
            let score = evaluate_loadout_fit(member, &scaled_res, &scaled_wpn, &echo_refs);
            if score > best_loadout_score + EPSILON {
                best_loadout_score = score;
                best_loadout = echo_refs.into_iter().cloned().collect();
            }
        }
    }

    for echo in &best_loadout {
        used_echo_ids.insert(echo.id.clone());
    }
    best_loadout
}

fn sonata_fits_member(set_key: &str, member: &PreparedResonator<'_>) -> bool {
    let el = member.entry.resonator_lvl90.element;
    match set_key {
        "celestial_light"
        | "eternal_radiance"
        | "pact_of_neonlight_leap"
        | "rite_of_gilded_revelation" => el == Element::Spectro,
        "freezing_frost" | "frosty_resolve" | "wishes_of_quiet_snowfall" => el == Element::Glacio,
        "molten_rift"
        | "flaming_clawprint"
        | "flamewings_shadow"
        | "trailblazing_star"
        | "lamp_of_nether_road" => el == Element::Fusion,
        "void_thunder"
        | "crown_of_valor"
        | "heart_of_sworn_vigil"
        | "flash_of_electric_reflection" => el == Element::Electro,
        "sierra_gale"
        | "windward_pilgrimage"
        | "gusts_of_welkin"
        | "sound_of_true_name"
        | "heart_of_evils_purge" => el == Element::Aero,
        "sun_sinking_eclipse"
        | "midnight_veil"
        | "dream_of_the_lost"
        | "thread_of_severed_fate" => el == Element::Havoc,
        "rejuvenating_glow" | "halo_of_starry_radiance" | "flower_of_tinged_yearning" => {
            member.is_pure_support
                || member.entry.profile.has_tag(ArchetypeTag::Healer)
                || member.entry.profile.has_tag(ArchetypeTag::Support)
        }
        "moonlit_clouds" | "empyrean_anthem" | "law_of_harmony" => {
            member.is_pure_support || member.entry.profile.has_tag(ArchetypeTag::SubDps)
        }
        "lingering_tunes"
        | "tidebreaking_courage"
        | "reel_of_spliced_memories"
        | "shadow_of_shattered_dreams" => true,
        _ => true,
    }
}

fn score_single_echo_for_member(member: &PreparedResonator<'_>, ie: &IndexedEcho<'_>) -> f64 {
    let entry = member.entry;
    let echo = ie.echo;
    let needs_er = entry.profile.er_requirement_base_pct >= 135.0
        || entry.profile.stat_conversions.iter().any(|c| {
            matches!(
                c,
                StatConversionRule::ErToTeamCrit { .. }
                    | StatConversionRule::ErToSelfFlatAtk { .. }
            )
        });

    let mut score = 0.0;

    // Main stat fit
    score += match echo.cost {
        EchoCost::Cost4 => {
            if member.is_pure_support {
                match echo.main_stat_kind {
                    MainStatKind::HealingBonus => 3.0,
                    MainStatKind::HpPct if entry.scaling_stat == ScalingStat::Hp => 3.2,
                    MainStatKind::DefPct if entry.scaling_stat == ScalingStat::Def => 3.2,
                    MainStatKind::AtkPct if entry.scaling_stat == ScalingStat::Atk => 2.6,
                    MainStatKind::CritRate | MainStatKind::CritDmg => 1.8,
                    _ => 0.8,
                }
            } else {
                match echo.main_stat_kind {
                    MainStatKind::CritRate | MainStatKind::CritDmg => 4.2,
                    MainStatKind::AtkPct if entry.scaling_stat == ScalingStat::Atk => 2.2,
                    MainStatKind::HpPct if entry.scaling_stat == ScalingStat::Hp => 2.4,
                    MainStatKind::DefPct if entry.scaling_stat == ScalingStat::Def => 2.4,
                    _ => 0.6,
                }
            }
        }
        EchoCost::Cost3 => match echo.main_stat_kind {
            MainStatKind::EnergyRegen => {
                if member.is_pure_support || entry.profile.er_requirement_base_pct >= 175.0 {
                    4.0
                } else if needs_er {
                    2.6
                } else {
                    0.9
                }
            }
            MainStatKind::ElementalDmg(el) if el == entry.resonator_lvl90.element => {
                if member.is_pure_support {
                    1.2
                } else {
                    3.8
                }
            }
            MainStatKind::AtkPct if entry.scaling_stat == ScalingStat::Atk => 2.6,
            MainStatKind::HpPct if entry.scaling_stat == ScalingStat::Hp => 2.8,
            MainStatKind::DefPct if entry.scaling_stat == ScalingStat::Def => 2.8,
            _ => 0.5,
        },
        EchoCost::Cost1 => match echo.main_stat_kind {
            MainStatKind::AtkPct if entry.scaling_stat == ScalingStat::Atk => 2.8,
            MainStatKind::HpPct if entry.scaling_stat == ScalingStat::Hp => 2.8,
            MainStatKind::DefPct if entry.scaling_stat == ScalingStat::Def => 2.8,
            _ => 0.6,
        },
    };

    // Scale main stat contribution slightly by level progress (so Lv.25 beats Lv.0).
    let level_factor = if echo.substats.is_empty() { 0.45 } else { 1.0 };
    score *= level_factor;

    // Substat fit
    for sub in &echo.substats {
        let rv = sub.roll_value();
        let w = match sub.kind {
            SubstatKind::CritRate | SubstatKind::CritDmg => {
                if member.is_pure_support {
                    0.7
                } else {
                    2.2
                }
            }
            SubstatKind::EnergyRegen => {
                if needs_er {
                    1.9
                } else {
                    0.55
                }
            }
            SubstatKind::AtkPct => {
                if entry.scaling_stat == ScalingStat::Atk {
                    1.25
                } else {
                    0.15
                }
            }
            SubstatKind::HpPct => {
                if entry.scaling_stat == ScalingStat::Hp {
                    1.25
                } else {
                    0.15
                }
            }
            SubstatKind::DefPct => {
                if entry.scaling_stat == ScalingStat::Def {
                    1.25
                } else {
                    0.15
                }
            }
            SubstatKind::BasicDmgPct if entry.primary_damage_kind == DamageKind::Basic => 1.05,
            SubstatKind::HeavyDmgPct if entry.primary_damage_kind == DamageKind::Heavy => 1.05,
            SubstatKind::SkillDmgPct if entry.primary_damage_kind == DamageKind::Skill => 1.05,
            SubstatKind::LiberationDmgPct
                if entry.primary_damage_kind == DamageKind::Liberation =>
            {
                1.05
            }
            SubstatKind::FlatAtk if entry.scaling_stat == ScalingStat::Atk => 0.35,
            SubstatKind::FlatHp if entry.scaling_stat == ScalingStat::Hp => 0.35,
            SubstatKind::FlatDef if entry.scaling_stat == ScalingStat::Def => 0.35,
            _ => 0.1,
        };
        score += rv * w;
    }

    // Small Main-Slot passive hint for Cost-4 Echoes.
    if member.is_pure_support && ie.has_support_main_passive {
        score += 1.4;
    } else if !member.is_pure_support && ie.has_dps_main_passive {
        score += 0.3;
    }

    // Gentle stability tie-breaker for Echoes already locked by this Resonator.
    if ie.owner_key.as_deref() == Some(member.id_lower.as_str()) {
        score += 0.03;
    }

    score
}

/// Builds a valid Echo loadout (cost <= 12, unique species) for one Sonata strategy and cost pattern.
#[allow(clippy::too_many_arguments)]
fn build_loadout_for_strategy(
    member: &PreparedResonator<'_>,
    available: &[&IndexedEcho<'_>],
    piece_scores: &[f64],
    pattern: &[EchoCost],
    primary_set: Option<&str>,
    secondary_set: Option<&str>,
    tertiary_set: Option<&str>,
    primary_target: u8,
) -> Vec<usize> {
    let needs_high_er = member.entry.profile.er_requirement_base_pct >= 150.0
        || member.entry.profile.stat_conversions.iter().any(|c| {
            matches!(
                c,
                StatConversionRule::ErToTeamCrit { .. }
                    | StatConversionRule::ErToSelfFlatAtk { .. }
            )
        });

    // Compute strategy-adjusted score per available Echo.
    let adjusted_scores: Vec<f64> = available
        .iter()
        .enumerate()
        .map(|(idx, ie)| {
            let mut s = piece_scores[idx];
            if let Some(p) = primary_set {
                if ie.sonata_key == p {
                    s += if primary_target == 1 { 5.0 } else { 4.5 };
                } else if let Some(sec) = secondary_set {
                    if ie.sonata_key == sec {
                        s += 3.6;
                    } else if let Some(ter) = tertiary_set {
                        if ie.sonata_key == ter {
                            s += 3.6;
                        }
                    }
                } else if let Some(ter) = tertiary_set {
                    if ie.sonata_key == ter {
                        s += 3.6;
                    }
                }
            }
            if needs_high_er {
                s += ie.er_value * 6.0;
            }
            s
        })
        .collect();

    // Group candidate indices by cost tier and retain top candidates per tier.
    let mut by_cost: [Vec<usize>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    for (idx, ie) in available.iter().enumerate() {
        let bucket = match ie.echo.cost {
            EchoCost::Cost4 => 0,
            EchoCost::Cost3 => 1,
            EchoCost::Cost1 => 2,
        };
        by_cost[bucket].push(idx);
    }
    for (bucket_idx, bucket) in by_cost.iter_mut().enumerate() {
        bucket.sort_by(|&a, &b| {
            adjusted_scores[b]
                .total_cmp(&adjusted_scores[a])
                .then_with(|| available[a].echo.id.cmp(&available[b].echo.id))
        });
        let cap = if bucket_idx == 0 { 8 } else { 10 };
        // Ensure at least 2 high-ER pieces survive truncation when member needs ER.
        if needs_high_er && bucket.len() > cap {
            let mut kept: Vec<usize> = bucket[..cap].to_vec();
            let mut er_extras: Vec<usize> = bucket[cap..]
                .iter()
                .copied()
                .filter(|&i| available[i].er_value > 0.08)
                .collect();
            er_extras.sort_by(|&a, &b| {
                available[b]
                    .er_value
                    .total_cmp(&available[a].er_value)
                    .then_with(|| adjusted_scores[b].total_cmp(&adjusted_scores[a]))
            });
            for extra in er_extras.into_iter().take(2) {
                kept.push(extra);
            }
            *bucket = kept;
        } else {
            bucket.truncate(cap);
        }
    }

    #[derive(Clone)]
    struct BeamState {
        chosen: Vec<usize>,
        cost: u8,
        primary_count: u8,
        secondary_count: u8,
        tertiary_count: u8,
        score: f64,
    }

    const ECHO_BEAM_WIDTH: usize = 8;
    let mut beam = vec![BeamState {
        chosen: Vec::with_capacity(5),
        cost: 0,
        primary_count: 0,
        secondary_count: 0,
        tertiary_count: 0,
        score: 0.0,
    }];

    for &slot_cost in pattern {
        let bucket = match slot_cost {
            EchoCost::Cost4 => &by_cost[0],
            EchoCost::Cost3 => &by_cost[1],
            EchoCost::Cost1 => &by_cost[2],
        };
        if bucket.is_empty() {
            continue;
        }
        let mut next_beam: Vec<BeamState> = Vec::new();
        for state in &beam {
            let mut extended = false;
            for &cand_idx in bucket {
                let ie = available[cand_idx];
                let new_cost = state.cost + ie.echo.cost.cost_value();
                if new_cost > 12 {
                    continue;
                }
                if state
                    .chosen
                    .iter()
                    .any(|&prev| prev == cand_idx || available[prev].species_key == ie.species_key)
                {
                    continue;
                }
                let mut next_chosen = state.chosen.clone();
                next_chosen.push(cand_idx);

                let is_primary = primary_set.is_some_and(|p| ie.sonata_key == p);
                let is_secondary = secondary_set.is_some_and(|sec| ie.sonata_key == sec);
                let is_tertiary = tertiary_set.is_some_and(|ter| ie.sonata_key == ter);
                let next_primary = state.primary_count + u8::from(is_primary);
                let next_secondary = state.secondary_count + u8::from(is_secondary);
                let next_tertiary = state.tertiary_count + u8::from(is_tertiary);

                // Penalize overshooting a 1pc+2pc+2pc or 3pc+2pc primary set beyond its target.
                let mut delta = piece_scores[cand_idx];
                if is_primary {
                    if (primary_target == 1 || primary_target == 3)
                        && (secondary_set.is_some() || tertiary_set.is_some())
                        && next_primary > primary_target
                    {
                        delta += 0.2;
                    } else {
                        delta += if primary_target == 1 { 5.0 } else { 4.5 };
                    }
                } else if is_secondary {
                    if next_secondary <= 2 {
                        delta += 4.0;
                    } else {
                        delta += 0.3;
                    }
                } else if is_tertiary {
                    if next_tertiary <= 2 {
                        delta += 4.0;
                    } else {
                        delta += 0.3;
                    }
                }
                if needs_high_er {
                    delta += ie.er_value * 6.0;
                }

                next_beam.push(BeamState {
                    chosen: next_chosen,
                    cost: new_cost,
                    primary_count: next_primary,
                    secondary_count: next_secondary,
                    tertiary_count: next_tertiary,
                    score: state.score + delta,
                });
                extended = true;
            }
            if !extended {
                next_beam.push(state.clone());
            }
        }
        if !next_beam.is_empty() {
            next_beam.sort_by(|a, b| {
                b.score
                    .total_cmp(&a.score)
                    .then_with(|| b.chosen.len().cmp(&a.chosen.len()))
            });
            next_beam.truncate(ECHO_BEAM_WIDTH);
            beam = next_beam;
        }
    }

    let mut chosen = beam
        .into_iter()
        .next()
        .map(|s| s.chosen)
        .unwrap_or_default();

    // If inventory couldn't fill all 5 slots with the exact cost pattern, top off greedily with any
    // remaining valid Echo fitting cost <= 12 and unique species.
    if chosen.len() < 5 {
        let mut current_cost: u8 = chosen
            .iter()
            .map(|&i| available[i].echo.cost.cost_value())
            .sum();
        let mut all_sorted: Vec<usize> = (0..available.len()).collect();
        all_sorted.sort_by(|&a, &b| {
            adjusted_scores[b]
                .total_cmp(&adjusted_scores[a])
                .then_with(|| available[a].echo.id.cmp(&available[b].echo.id))
        });
        for cand_idx in all_sorted {
            if chosen.len() >= 5 {
                break;
            }
            let ie = available[cand_idx];
            let c = ie.echo.cost.cost_value();
            if current_cost + c > 12 {
                continue;
            }
            if chosen
                .iter()
                .any(|&prev| prev == cand_idx || available[prev].species_key == ie.species_key)
            {
                continue;
            }
            chosen.push(cand_idx);
            current_cost += c;
        }
    }

    chosen
}

/// Rotates the best Main-Slot passive Echo into position `0` so `evaluate_echo_loadout_passives`
/// activates its Main-Slot bonus.
fn order_main_slot_best(
    indices: &[usize],
    available: &[&IndexedEcho<'_>],
    member: &PreparedResonator<'_>,
    scaled_res: &ResonatorStats,
    scaled_wpn: &WeaponStats,
) -> Vec<usize> {
    if indices.len() <= 1 {
        return indices.to_vec();
    }
    let mut best_pos = 0usize;
    let mut best_score = f64::NEG_INFINITY;

    for pos in 0..indices.len() {
        let mut reordered = indices.to_vec();
        reordered.swap(0, pos);
        let refs: Vec<&Echo> = reordered.iter().map(|&i| available[i].echo).collect();
        let score = evaluate_loadout_fit(member, scaled_res, scaled_wpn, &refs);
        if score > best_score + EPSILON {
            best_score = score;
            best_pos = pos;
        }
    }
    let mut out = indices.to_vec();
    out.swap(0, best_pos);
    out
}

/// Fast true-fit evaluation of a candidate Echo loadout using `UnbuffedStatTotals` +
/// `evaluate_echo_loadout_passives` (Sonata set bonuses, Main-Slot passive, and ER threshold).
fn evaluate_loadout_fit(
    member: &PreparedResonator<'_>,
    scaled_res: &ResonatorStats,
    scaled_wpn: &WeaponStats,
    echo_refs: &[&Echo],
) -> f64 {
    let entry = member.entry;
    let totals = UnbuffedStatTotals::from_loadout_unchecked(scaled_res, scaled_wpn, echo_refs);
    let breakdown = evaluate_echo_loadout_passives(
        echo_refs,
        scaled_res.element,
        totals.energy_regen + entry.sequence_buffs.energy_regen,
        Some(&scaled_res.id),
    );
    let mut buffs = entry.profile.self_passives.clone();
    buffs.merge_add(&entry.sequence_buffs);
    buffs.merge_add(&breakdown.combined_buffs);

    let agg = totals.with_buffs(&buffs);
    let eff_er_pct = agg.energy_regen * 100.0;
    let req_er_pct = entry.profile.er_requirement_base_pct;
    let er_deficit = (req_er_pct - eff_er_pct).max(0.0);

    if member.is_pure_support {
        let mut score = 100.0;
        // Strongly reward meeting ER requirement and ErToTeamCrit cap (e.g., Shorekeeper 250% ER).
        score -= er_deficit * 2.2;
        for conv in &entry.profile.stat_conversions {
            if let StatConversionRule::ErToTeamCrit { min_er, max_er, .. } = *conv {
                let ratio = ((agg.energy_regen - min_er) / (max_er - min_er)).clamp(0.0, 1.0);
                score += ratio * 140.0;
            } else if let StatConversionRule::DefToTeamCritDmg {
                min_def, max_def, ..
            } = *conv
            {
                let ratio = ((agg.def - min_def) / (max_def - min_def)).clamp(0.0, 1.0);
                score += ratio * 120.0;
            }
        }
        // Strongly reward team-buffing Sonata sets & Main-Slot support passives.
        for set in &breakdown.sonata_bonuses {
            match (set.set_name.as_str(), set.tier_activated) {
                ("Flower of Tinged Yearning", 5) => score += 100.0,
                ("Rejuvenating Glow", 5) | ("Halo of Starry Radiance", 5) => score += 95.0,
                ("Moonlit Clouds", 5)
                | ("Empyrean Anthem", 5)
                | ("Gusts of Welkin", 5)
                | ("Flash of Electric Reflection", 5) => {
                    score += 85.0;
                }
                _ if set.tier_activated >= 2 => score += 15.0,
                _ => {}
            }
        }
        if let Some(ref main_passive) = breakdown.main_slot_passive {
            let lower = main_passive.echo_name.to_ascii_lowercase();
            if lower.contains("fallacy of no return")
                || lower.contains("bell-borne")
                || lower.contains("impermanence heron")
            {
                score += 45.0;
            }
        }
        score += (echo_refs.len() as f64) * 5.0;
        return score;
    }

    // DPS / Sub-DPS: expected hit proxy adjusted by ER downtime and team support Sonata value.
    let mut scaling = agg.scaling_stat_value(entry.scaling_stat);
    for conv in &entry.profile.stat_conversions {
        if let StatConversionRule::ErToSelfFlatAtk {
            min_er,
            max_er,
            atk_per_pct_er,
            cap_flat_atk,
        } = *conv
        {
            let pct_above = (agg.energy_regen.min(max_er) - min_er).max(0.0) * 100.0;
            let bonus_atk = (pct_above * atk_per_pct_er).min(cap_flat_atk);
            if entry.scaling_stat == ScalingStat::Atk {
                scaling += bonus_atk;
            }
        }
    }

    let cr = agg.crit_rate.clamp(0.0, 1.0);
    let crit_mult = 1.0 + cr * (agg.crit_dmg_multiplier - 1.0).max(0.0);
    let dmg_mult =
        1.0 + agg.elemental_dmg_bonus + agg.skill_type_dmg_bonus(entry.primary_damage_kind);
    let amp_mult = 1.0 + agg.amplification_for(entry.primary_damage_kind);

    let er_downtime = (er_deficit / 100.0) * 6.0;
    let time_factor = entry.profile.base_field_time_secs.max(4.0)
        / (entry.profile.base_field_time_secs.max(4.0) + er_downtime);

    let mut value = scaling * crit_mult * dmg_mult * amp_mult * time_factor;

    // Sub-DPS wearing Moonlit/Empyrean/Gusts/Flaming Clawprint/Flash of Electric Reflection
    // provides large teamwide or Outro buff value.
    if entry.profile.has_tag(ArchetypeTag::SubDps) && !entry.profile.has_tag(ArchetypeTag::MainDps)
    {
        for set in &breakdown.sonata_bonuses {
            if set.tier_activated >= 5
                && matches!(
                    set.set_name.as_str(),
                    "Moonlit Clouds"
                        | "Empyrean Anthem"
                        | "Gusts of Welkin"
                        | "Flaming Clawprint"
                        | "Rejuvenating Glow"
                        | "Flower of Tinged Yearning"
                        | "Flash of Electric Reflection"
                )
            {
                value *= 1.18;
            }
        }
    }

    value
}

/// Pads a member's real assigned Echoes up to 5 slots with reasonable Lv.25 single-crit baseline
/// Echoes of their recommended Sonata for `potential_dps` evaluation when `< 5` Echoes were found.
fn pad_potential_echoes(
    member: &PreparedResonator<'_>,
    weapon: &AccountWeaponCandidate,
    real_echoes: &[Echo],
) -> Vec<Echo> {
    if real_echoes.len() >= 5 {
        return real_echoes.to_vec();
    }

    let entry = member.entry;
    let mut result = real_echoes.to_vec();
    let mut used_cost: u8 = result.iter().map(|e| e.cost.cost_value()).sum();
    let mut used_species: HashSet<String> = result
        .iter()
        .map(|e| e.name.trim().to_ascii_lowercase())
        .collect();

    let primary_set = entry
        .recommended_sonata_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| default_sonata_for_element(entry.resonator_lvl90.element));
    let use_3p_2p = entry.recommended_sonata_pieces == Some(3)
        && entry
            .recommended_secondary_sonata_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
    let use_1p_2p_2p = entry.recommended_sonata_pieces == Some(1)
        && entry
            .recommended_secondary_sonata_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
        && entry
            .recommended_tertiary_sonata_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
    let secondary_set = entry
        .recommended_secondary_sonata_id
        .as_deref()
        .unwrap_or(primary_set);
    let tertiary_set = entry
        .recommended_tertiary_sonata_id
        .as_deref()
        .unwrap_or(secondary_set);
    let primary_key = normalize_sonata_key(primary_set);
    let secondary_key = normalize_sonata_key(secondary_set);

    let desired_costs: [EchoCost; 5] = if entry.recommended_layout == "4-4-1-1-1" {
        [
            EchoCost::Cost4,
            EchoCost::Cost4,
            EchoCost::Cost1,
            EchoCost::Cost1,
            EchoCost::Cost1,
        ]
    } else {
        [
            EchoCost::Cost4,
            EchoCost::Cost3,
            EchoCost::Cost3,
            EchoCost::Cost1,
            EchoCost::Cost1,
        ]
    };

    // Count existing cost tiers so we fill missing slots naturally.
    let mut existing_c4 = result.iter().filter(|e| e.cost == EchoCost::Cost4).count();
    let mut existing_c3 = result.iter().filter(|e| e.cost == EchoCost::Cost3).count();
    let mut existing_c1 = result.iter().filter(|e| e.cost == EchoCost::Cost1).count();

    let mut missing_costs: Vec<EchoCost> = Vec::new();
    for &c in &desired_costs {
        match c {
            EchoCost::Cost4 if existing_c4 > 0 => existing_c4 -= 1,
            EchoCost::Cost3 if existing_c3 > 0 => existing_c3 -= 1,
            EchoCost::Cost1 if existing_c1 > 0 => existing_c1 -= 1,
            other => missing_costs.push(other),
        }
    }

    let needs_er_c3 = entry.profile.er_requirement_base_pct >= 175.0
        || entry.profile.stat_conversions.iter().any(|c| {
            matches!(
                c,
                StatConversionRule::ErToTeamCrit { .. }
                    | StatConversionRule::ErToSelfFlatAtk { .. }
            )
        });

    let scaling_sub = match entry.scaling_stat {
        ScalingStat::Atk => SubstatRoll {
            kind: SubstatKind::AtkPct,
            value: 0.086,
        },
        ScalingStat::Hp => SubstatRoll {
            kind: SubstatKind::HpPct,
            value: 0.086,
        },
        ScalingStat::Def => SubstatRoll {
            kind: SubstatKind::DefPct,
            value: 0.109,
        },
    };
    let dmg_sub_kind = match entry.primary_damage_kind {
        DamageKind::Basic => SubstatKind::BasicDmgPct,
        DamageKind::Heavy => SubstatKind::HeavyDmgPct,
        DamageKind::Liberation => SubstatKind::LiberationDmgPct,
        _ => SubstatKind::SkillDmgPct,
    };

    for (slot_idx, desired_cost) in missing_costs.into_iter().enumerate() {
        if result.len() >= 5 {
            break;
        }
        let cost = if used_cost + desired_cost.cost_value() <= 12 {
            desired_cost
        } else if used_cost + 3 <= 12 {
            EchoCost::Cost3
        } else if used_cost < 12 {
            EchoCost::Cost1
        } else {
            break;
        };

        let mut species = format!("Synth {} {}", entry.resonator_lvl90.id, slot_idx + 1);
        while !used_species.insert(species.to_ascii_lowercase()) {
            species.push('x');
        }

        let sonata_set = if use_1p_2p_2p {
            let cur_primary = result
                .iter()
                .filter(|e| normalize_sonata_key(&e.sonata_set) == primary_key)
                .count();
            let cur_secondary = result
                .iter()
                .filter(|e| normalize_sonata_key(&e.sonata_set) == secondary_key)
                .count();
            if cur_primary < 1 {
                primary_set.to_string()
            } else if cur_secondary < 2 {
                secondary_set.to_string()
            } else {
                tertiary_set.to_string()
            }
        } else if use_3p_2p && result.len() >= 3 {
            secondary_set.to_string()
        } else {
            primary_set.to_string()
        };

        let (main_stat_kind, main_stat_value) = match cost {
            EchoCost::Cost4 => {
                if member.is_pure_support {
                    match entry.scaling_stat {
                        ScalingStat::Hp => (MainStatKind::HpPct, 0.33),
                        ScalingStat::Def => (MainStatKind::DefPct, 0.418),
                        ScalingStat::Atk => (MainStatKind::AtkPct, 0.33),
                    }
                } else if weapon.stats_lvl90.crit_rate >= 0.20 {
                    (MainStatKind::CritDmg, 0.44)
                } else {
                    (MainStatKind::CritRate, 0.22)
                }
            }
            EchoCost::Cost3 => {
                if needs_er_c3 {
                    (MainStatKind::EnergyRegen, 0.32)
                } else {
                    (
                        MainStatKind::ElementalDmg(entry.resonator_lvl90.element),
                        0.30,
                    )
                }
            }
            EchoCost::Cost1 => match entry.scaling_stat {
                ScalingStat::Atk => (MainStatKind::AtkPct, 0.18),
                ScalingStat::Hp => (MainStatKind::HpPct, 0.228),
                ScalingStat::Def => (MainStatKind::DefPct, 0.18),
            },
        };

        // Reasonable Lv.25 single-crit baseline substats (alternating CR / CD per slot + scaling + ER/DMG%).
        let crit_roll = if slot_idx % 2 == 0 {
            SubstatRoll {
                kind: SubstatKind::CritRate,
                value: 0.075,
            }
        } else {
            SubstatRoll {
                kind: SubstatKind::CritDmg,
                value: 0.150,
            }
        };
        let utility_roll = if entry.profile.er_requirement_base_pct > 100.0 {
            SubstatRoll {
                kind: SubstatKind::EnergyRegen,
                value: 0.092,
            }
        } else {
            SubstatRoll {
                kind: dmg_sub_kind,
                value: 0.086,
            }
        };

        result.push(Echo {
            id: format!(
                "__potential_synth_{}_{}",
                entry.resonator_lvl90.id, slot_idx
            ),
            name: species,
            cost,
            sonata_set,
            main_stat_kind,
            main_stat_value,
            substats: vec![crit_roll, scaling_sub, utility_roll],
            locked_by_resonator: None,
            quantity: 1,
        });
        used_cost += cost.cost_value();
    }

    result
}

fn default_sonata_for_element(element: Element) -> &'static str {
    match element {
        Element::Spectro => "celestial_light",
        Element::Glacio => "freezing_frost",
        Element::Fusion => "molten_rift",
        Element::Electro => "void_thunder",
        Element::Aero => "sierra_gale",
        Element::Havoc => "sun_sinking_eclipse",
    }
}

/// Exact Branch-and-Bound solver for `GearSharingPolicy::ToaSwapBetweenTeams` (zero shared Resonators).
fn solve_disjoint_toa_swap(
    evaluated: &[EvaluatedCandidate],
    target_k: usize,
    sort_by: AccountTeamSortMetric,
    total_pinned: usize,
) -> Vec<RecommendedTeamSummary> {
    if evaluated.is_empty() || target_k == 0 {
        return Vec::new();
    }

    let scores: Vec<f64> = evaluated
        .iter()
        .map(|c| primary_score(&c.summary, sort_by))
        .collect();

    struct BestSolution {
        indices: Vec<usize>,
        pinned_covered: usize,
        objective: f64,
    }

    let mut best = BestSolution {
        indices: Vec::new(),
        pinned_covered: 0,
        objective: f64::NEG_INFINITY,
    };
    let mut current: Vec<usize> = Vec::with_capacity(target_k);
    let mut nodes_visited = 0usize;

    #[allow(clippy::too_many_arguments)]
    fn dfs(
        start: usize,
        used_mask: u128,
        pinned_covered: usize,
        sum_score: f64,
        min_score: f64,
        target_k: usize,
        total_pinned: usize,
        evaluated: &[EvaluatedCandidate],
        scores: &[f64],
        current: &mut Vec<usize>,
        best: &mut BestSolution,
        nodes_visited: &mut usize,
    ) {
        if *nodes_visited >= MAX_BNB_NODES {
            return;
        }
        *nodes_visited += 1;

        if !current.is_empty() {
            let obj = sum_score + DISJOINT_MIN_TEAM_BALANCE_WEIGHT * min_score;
            let better = current.len() > best.indices.len()
                || (current.len() == best.indices.len()
                    && (pinned_covered > best.pinned_covered
                        || (pinned_covered == best.pinned_covered
                            && obj > best.objective + EPSILON)));
            if better {
                best.indices = current.clone();
                best.pinned_covered = pinned_covered;
                best.objective = obj;
            }
        }

        if current.len() == target_k || start >= evaluated.len() {
            return;
        }

        let remaining_slots = target_k - current.len();
        // Since `evaluated` is sorted descending by score, `scores[start]` is an upper bound on
        // every remaining candidate.
        if best.indices.len() == target_k {
            let max_rem_pinned =
                (total_pinned.saturating_sub(pinned_covered)).min(remaining_slots * 3);
            if pinned_covered + max_rem_pinned < best.pinned_covered {
                return;
            }
            if pinned_covered + max_rem_pinned == best.pinned_covered {
                let upper_sum = sum_score + (remaining_slots as f64) * scores[start];
                let upper_min = if current.is_empty() {
                    scores[start]
                } else {
                    min_score.min(scores[start])
                };
                let upper_obj = upper_sum + DISJOINT_MIN_TEAM_BALANCE_WEIGHT * upper_min;
                if upper_obj <= best.objective + EPSILON {
                    return;
                }
            }
        }

        for idx in start..evaluated.len() {
            let cand = &evaluated[idx];
            if (used_mask & cand.mask) != 0 {
                continue;
            }
            let s = scores[idx];
            let next_min = if current.is_empty() {
                s
            } else {
                min_score.min(s)
            };
            current.push(idx);
            dfs(
                idx + 1,
                used_mask | cand.mask,
                pinned_covered + cand.pinned_covered,
                sum_score + s,
                next_min,
                target_k,
                total_pinned,
                evaluated,
                scores,
                current,
                best,
                nodes_visited,
            );
            current.pop();
            if *nodes_visited >= MAX_BNB_NODES {
                return;
            }
        }
    }

    dfs(
        0,
        0,
        0,
        0.0,
        f64::INFINITY,
        target_k,
        total_pinned,
        evaluated,
        &scores,
        &mut current,
        &mut best,
        &mut nodes_visited,
    );

    let mut chosen: Vec<RecommendedTeamSummary> = best
        .indices
        .into_iter()
        .map(|i| evaluated[i].summary.clone())
        .collect();
    chosen.sort_by(|a, b| {
        primary_score(b, sort_by)
            .total_cmp(&primary_score(a, sort_by))
            .then_with(|| a.team_key.cmp(&b.team_key))
    });
    chosen
}

/// Beam Search with dynamic remaining-gear re-allocation for `GearSharingPolicy::StrictNoShare`.
/// Strictly guarantees zero shared Resonators, zero shared `owned_weapon_id`s, and zero shared
/// `echo_id`s across all chosen teams.
#[allow(clippy::too_many_arguments)]
fn solve_disjoint_strict_no_share(
    prepared: &[PreparedResonator<'_>],
    pair_scores: &[Vec<f64>],
    required_elements: &HashSet<Element>,
    pinned_set: &HashSet<usize>,
    evaluated: &[EvaluatedCandidate],
    owned_weapons: &[AccountWeaponCandidate],
    valid_echoes: &[IndexedEcho<'_>],
    constraints: &AccountTeamSolverConstraints,
    target_k: usize,
    evaluated_candidates_counter: &mut usize,
) -> Result<Vec<RecommendedTeamSummary>, DomainError> {
    if evaluated.is_empty() || target_k == 0 {
        return Ok(Vec::new());
    }

    #[derive(Clone)]
    struct StrictBeamState {
        teams: Vec<RecommendedTeamSummary>,
        used_mask: u128,
        used_owned_weapons: HashSet<String>,
        used_echoes: HashSet<String>,
        pinned_covered: usize,
        total_score: f64,
        min_score: f64,
    }

    impl StrictBeamState {
        fn objective(&self) -> f64 {
            if self.teams.is_empty() {
                0.0
            } else {
                self.total_score + DISJOINT_MIN_TEAM_BALANCE_WEIGHT * self.min_score
            }
        }

        fn canonical_key(&self) -> Vec<String> {
            let mut keys: Vec<String> = self.teams.iter().map(|t| t.team_key.clone()).collect();
            keys.sort();
            keys
        }
    }

    // Seed beam with top candidate teams (ensuring pinned-covering teams are represented).
    let mut seed_indices: Vec<usize> = Vec::new();
    if !pinned_set.is_empty() {
        for (idx, cand) in evaluated.iter().enumerate() {
            if cand.pinned_covered > 0 && seed_indices.len() < STRICT_NO_SHARE_BEAM_WIDTH / 2 + 1 {
                seed_indices.push(idx);
            }
        }
    }
    for idx in 0..evaluated.len() {
        if seed_indices.len() >= STRICT_NO_SHARE_BEAM_WIDTH {
            break;
        }
        if !seed_indices.contains(&idx) {
            seed_indices.push(idx);
        }
    }

    let mut beam: Vec<StrictBeamState> = seed_indices
        .into_iter()
        .map(|idx| {
            let cand = &evaluated[idx];
            let s = primary_score(&cand.summary, constraints.sort_by);
            let mut used_weapons = HashSet::new();
            let mut used_echoes = HashSet::new();
            record_team_gear(&cand.summary, &mut used_weapons, &mut used_echoes);
            StrictBeamState {
                teams: vec![cand.summary.clone()],
                used_mask: cand.mask,
                used_owned_weapons: used_weapons,
                used_echoes,
                pinned_covered: cand.pinned_covered,
                total_score: s,
                min_score: s,
            }
        })
        .collect();

    for _step in 1..target_k {
        let mut next_beam: Vec<StrictBeamState> = Vec::new();
        let mut seen_state_keys: HashSet<Vec<String>> = HashSet::new();

        for state in &beam {
            // Find top disjoint candidate trios from our evaluated pool.
            let mut disjoint_trios: Vec<(Vec<usize>, u128, usize)> = evaluated
                .iter()
                .filter(|cand| (cand.mask & state.used_mask) == 0)
                .map(|cand| (cand.indices.clone(), cand.mask, cand.pinned_covered))
                .collect();

            // Prioritize trios that cover uncovered pinned Resonators, then preserve score order.
            if !pinned_set.is_empty() {
                let mut pinned_first: Vec<(Vec<usize>, u128, usize)> = Vec::new();
                let mut rest: Vec<(Vec<usize>, u128, usize)> = Vec::new();
                for item in disjoint_trios {
                    if item.2 > 0 {
                        pinned_first.push(item);
                    } else {
                        rest.push(item);
                    }
                }
                pinned_first.extend(rest);
                disjoint_trios = pinned_first;
            }

            // Fallback: if pre-screened pool had no disjoint trios left, screen directly from remaining unused Resonators!
            if disjoint_trios.is_empty() {
                disjoint_trios = find_fallback_disjoint_trios(
                    prepared,
                    pair_scores,
                    required_elements,
                    pinned_set,
                    state.used_mask,
                    constraints.rotation_style,
                );
            }

            if disjoint_trios.is_empty() {
                // Keep partial state in case no state can reach target_k.
                let key = state.canonical_key();
                if seen_state_keys.insert(key) {
                    next_beam.push(state.clone());
                }
                continue;
            }

            for (indices, mask, pinned_cov) in disjoint_trios
                .into_iter()
                .take(STRICT_NO_SHARE_EXPANSIONS_PER_STATE)
            {
                // Dynamically re-allocate remaining unused owned Weapons & Echoes for this team!
                let summary = evaluate_candidate_team(
                    prepared,
                    &indices,
                    owned_weapons,
                    valid_echoes,
                    constraints,
                    Some(&state.used_owned_weapons),
                    Some(&state.used_echoes),
                )?;
                *evaluated_candidates_counter += 1;

                let s = primary_score(&summary, constraints.sort_by);
                let mut next_weapons = state.used_owned_weapons.clone();
                let mut next_echoes = state.used_echoes.clone();
                record_team_gear(&summary, &mut next_weapons, &mut next_echoes);

                let mut next_teams = state.teams.clone();
                next_teams.push(summary);

                let next_state = StrictBeamState {
                    teams: next_teams,
                    used_mask: state.used_mask | mask,
                    used_owned_weapons: next_weapons,
                    used_echoes: next_echoes,
                    pinned_covered: state.pinned_covered + pinned_cov,
                    total_score: state.total_score + s,
                    min_score: state.min_score.min(s),
                };

                let key = next_state.canonical_key();
                if seen_state_keys.insert(key) {
                    next_beam.push(next_state);
                }
            }
        }

        if next_beam.is_empty() {
            break;
        }
        next_beam.sort_by(|a, b| {
            b.teams
                .len()
                .cmp(&a.teams.len())
                .then_with(|| b.pinned_covered.cmp(&a.pinned_covered))
                .then_with(|| b.objective().total_cmp(&a.objective()))
        });
        next_beam.truncate(STRICT_NO_SHARE_BEAM_WIDTH);
        beam = next_beam;
    }

    let mut chosen = beam
        .into_iter()
        .max_by(|a, b| {
            a.teams
                .len()
                .cmp(&b.teams.len())
                .then_with(|| a.pinned_covered.cmp(&b.pinned_covered))
                .then_with(|| a.objective().total_cmp(&b.objective()))
        })
        .map(|s| s.teams)
        .unwrap_or_default();

    chosen.sort_by(|a, b| {
        primary_score(b, constraints.sort_by)
            .total_cmp(&primary_score(a, constraints.sort_by))
            .then_with(|| a.team_key.cmp(&b.team_key))
    });
    Ok(chosen)
}

fn record_team_gear(
    team: &RecommendedTeamSummary,
    used_owned_weapons: &mut HashSet<String>,
    used_echoes: &mut HashSet<String>,
) {
    for member in &team.members {
        if let Some(ref oid) = member.assigned_owned_weapon_id {
            used_owned_weapons.insert(oid.clone());
        }
        for echo_id in &member.assigned_echo_ids {
            used_echoes.insert(echo_id.clone());
        }
    }
}

fn find_fallback_disjoint_trios(
    prepared: &[PreparedResonator<'_>],
    pair_scores: &[Vec<f64>],
    required_elements: &HashSet<Element>,
    pinned_set: &HashSet<usize>,
    used_mask: u128,
    rotation_style: RotationStyle,
) -> Vec<(Vec<usize>, u128, usize)> {
    let rem: Vec<usize> = (0..prepared.len())
        .filter(|&i| {
            let slot = prepared[i].identity_slot;
            slot >= 128 || (used_mask & (1_u128 << slot)) == 0
        })
        .collect();
    if rem.len() < 3 {
        return Vec::new();
    }
    let distinct_non_healer_identities: usize = rem
        .iter()
        .filter(|&&i| !prepared[i].is_healer)
        .map(|&i| prepared[i].identity_slot)
        .collect::<HashSet<_>>()
        .len();
    let forbid_double_healer = distinct_non_healer_identities >= 2;
    let mut scored: Vec<(f64, Vec<usize>, u128, usize)> = Vec::new();
    for a in 0..rem.len() {
        for b in (a + 1)..rem.len() {
            let (i, j) = (rem[a], rem[b]);
            if prepared[i].identity_slot == prepared[j].identity_slot {
                continue;
            }
            for &k in &rem[(b + 1)..] {
                if prepared[i].identity_slot == prepared[k].identity_slot
                    || prepared[j].identity_slot == prepared[k].identity_slot
                {
                    continue;
                }
                if forbid_double_healer {
                    let healer_count = usize::from(prepared[i].is_healer)
                        + usize::from(prepared[j].is_healer)
                        + usize::from(prepared[k].is_healer);
                    if healer_count >= 2 {
                        continue;
                    }
                }
                if !required_elements.is_empty() {
                    let has_req = required_elements
                        .contains(&prepared[i].entry.resonator_lvl90.element)
                        || required_elements.contains(&prepared[j].entry.resonator_lvl90.element)
                        || required_elements.contains(&prepared[k].entry.resonator_lvl90.element);
                    if !has_req {
                        continue;
                    }
                }
                let pinned_cov = usize::from(pinned_set.contains(&i))
                    + usize::from(pinned_set.contains(&j))
                    + usize::from(pinned_set.contains(&k));
                let s = score_trio_heuristic(prepared, pair_scores, i, j, k, rotation_style);
                let indices = vec![i, j, k];
                let mask = indices_to_identity_mask(prepared, &indices);
                scored.push((s, indices, mask, pinned_cov));
            }
        }
    }
    scored.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| b.0.total_cmp(&a.0)));
    scored
        .into_iter()
        .take(STRICT_NO_SHARE_EXPANSIONS_PER_STATE)
        .map(|(_, indices, mask, pinned_cov)| (indices, mask, pinned_cov))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theorycraft::{CanonicalRotationAction, TargetedOutroRule};

    #[allow(clippy::too_many_arguments)]
    fn make_weapon(
        oid: Option<&str>,
        weapon_id: &str,
        name: &str,
        weapon_type: &str,
        rarity: u8,
        level: u8,
        base_atk: f64,
        cr: f64,
        cd: f64,
        er: f64,
    ) -> AccountWeaponCandidate {
        AccountWeaponCandidate {
            owned_weapon_id: oid.map(str::to_string),
            weapon_id: weapon_id.to_string(),
            weapon_name: name.to_string(),
            weapon_type: weapon_type.to_string(),
            rarity,
            level,
            rank: 1,
            equipped_by_resonator: None,
            stats_lvl90: WeaponStats {
                id: weapon_id.to_string(),
                name: name.to_string(),
                base_atk,
                atk_pct: 0.12,
                hp_pct: 0.0,
                def_pct: 0.0,
                crit_rate: cr,
                crit_dmg: cd,
                energy_regen: er,
                dmg_bonus: if rarity == 5 { 0.18 } else { 0.08 },
            },
        }
    }

    fn make_echo_set(prefix: &str, sonata: &str, element: Element, cr: f64, cd: f64) -> Vec<Echo> {
        vec![
            Echo {
                id: format!("{prefix}_c4"),
                name: format!("{prefix}_Boss"),
                cost: EchoCost::Cost4,
                sonata_set: sonata.to_string(),
                main_stat_kind: MainStatKind::CritRate,
                main_stat_value: 0.22,
                substats: vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: cr,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: cd,
                    },
                    SubstatRoll {
                        kind: SubstatKind::EnergyRegen,
                        value: 0.108,
                    },
                ],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{prefix}_c3a"),
                name: format!("{prefix}_EliteA"),
                cost: EchoCost::Cost3,
                sonata_set: sonata.to_string(),
                main_stat_kind: MainStatKind::ElementalDmg(element),
                main_stat_value: 0.30,
                substats: vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: cr,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: cd,
                    },
                    SubstatRoll {
                        kind: SubstatKind::EnergyRegen,
                        value: 0.108,
                    },
                ],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{prefix}_c3b"),
                name: format!("{prefix}_EliteB"),
                cost: EchoCost::Cost3,
                sonata_set: sonata.to_string(),
                main_stat_kind: MainStatKind::ElementalDmg(element),
                main_stat_value: 0.30,
                substats: vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: cr,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: cd,
                    },
                    SubstatRoll {
                        kind: SubstatKind::EnergyRegen,
                        value: 0.108,
                    },
                ],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{prefix}_c1a"),
                name: format!("{prefix}_CommonA"),
                cost: EchoCost::Cost1,
                sonata_set: sonata.to_string(),
                main_stat_kind: MainStatKind::AtkPct,
                main_stat_value: 0.18,
                substats: vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: cr,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: cd,
                    },
                ],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: format!("{prefix}_c1b"),
                name: format!("{prefix}_CommonB"),
                cost: EchoCost::Cost1,
                sonata_set: sonata.to_string(),
                main_stat_kind: MainStatKind::AtkPct,
                main_stat_value: 0.18,
                substats: vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: cr,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: cd,
                    },
                ],
                locked_by_resonator: None,
                quantity: 1,
            },
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn make_resonator(
        id: &str,
        name: &str,
        element: Element,
        role: &str,
        weapon_type: &str,
        sonata: &str,
        level: u8,
        forte_lv: u8,
        tags: Vec<ArchetypeTag>,
        damage_kind: DamageKind,
        mv: f64,
        base_time: f64,
        qs_time: f64,
        qs_mv_mult: f64,
        scales_coord: bool,
        outro: TargetedOutroRule,
    ) -> AccountResonatorEntry {
        let fallback = make_weapon(
            None,
            &format!("default_{}", weapon_type.to_ascii_lowercase()),
            &format!("Default {weapon_type}"),
            weapon_type,
            4,
            90,
            412.5,
            0.0,
            0.0,
            0.0,
        );
        AccountResonatorEntry {
            resonator_lvl90: ResonatorStats {
                id: id.to_string(),
                name: name.to_string(),
                element,
                level: 90,
                base_atk: 430.0,
                base_hp: 10800.0,
                base_def: 1150.0,
                base_crit_rate: 0.05,
                base_crit_dmg: 1.50,
                base_energy_regen: 1.00,
            },
            role: role.to_string(),
            weapon_type: weapon_type.to_string(),
            level,
            sequence_node: 0,
            sequence_buffs: ActiveBuffs::default(),
            forte_levels: [forte_lv; 5],
            forte_bonus_nodes_unlocked: if level >= 80 { 10 } else { 2 },
            fallback_weapon: fallback,
            scaling_stat: ScalingStat::Atk,
            primary_damage_kind: damage_kind,
            recommended_layout: "4-3-3-1-1".to_string(),
            recommended_sonata_id: Some(sonata.to_string()),
            recommended_secondary_sonata_id: None,
            recommended_tertiary_sonata_id: None,
            recommended_sonata_pieces: Some(5),
            recommended_substats: vec![
                SubstatKind::CritRate,
                SubstatKind::CritDmg,
                SubstatKind::AtkPct,
            ],
            profile: CanonicalRotationProfile {
                resonator_id: id.to_string(),
                archetype_tags: tags,
                base_field_time_secs: base_time,
                quickswap_field_time_secs: qs_time,
                quickswap_mv_multiplier: qs_mv_mult,
                er_requirement_base_pct: 120.0,
                self_passives: ActiveBuffs::default(),
                stat_conversions: Vec::new(),
                outro_rule: outro,
                negative_status: None,
                actions: vec![CanonicalRotationAction {
                    label: format!("{name} Core"),
                    damage_kind,
                    forte_tree: Some(2),
                    scaling_stat: ScalingStat::Atk,
                    mv_lvl10: mv,
                    hits: 1,
                    self_buffs: ActiveBuffs::default(),
                    scales_with_coordinated_stacks: scales_coord,
                    coordinated_stack_mv_bonus: if scales_coord { 0.45 } else { 0.0 },
                }],
            },
        }
    }

    fn build_nine_resonator_roster() -> Vec<AccountResonatorEntry> {
        vec![
            // Team 1 synergy: Jinhsi (Spectro Skill + Coord) + Zhezhi (Glacio Coord + Skill Amp) + Shorekeeper (Teamwide)
            make_resonator(
                "jinhsi",
                "Jinhsi",
                Element::Spectro,
                "Main DPS",
                "Broadblade",
                "celestial_light",
                90,
                10,
                vec![ArchetypeTag::MainDps],
                DamageKind::Skill,
                32.0,
                10.0,
                9.5,
                1.0,
                true,
                TargetedOutroRule::default(),
            ),
            make_resonator(
                "zhezhi",
                "Zhezhi",
                Element::Glacio,
                "Sub-DPS",
                "Rectifier",
                "empyrean_anthem",
                90,
                10,
                vec![ArchetypeTag::SubDps, ArchetypeTag::CoordinatedAttacker],
                DamageKind::Coordinated,
                12.0,
                6.0,
                5.8,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: false,
                    target_element: Some(Element::Glacio),
                    element_amp: 0.20,
                    target_damage_kind: Some(DamageKind::Skill),
                    damage_kind_amp: 0.25,
                    all_dmg_amp: 0.0,
                    extra_buffs: ActiveBuffs::default(),
                },
            ),
            make_resonator(
                "shorekeeper",
                "Shorekeeper",
                Element::Spectro,
                "Support",
                "Rectifier",
                "rejuvenating_glow",
                90,
                10,
                vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                DamageKind::Intro,
                4.0,
                5.0,
                5.0,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: true,
                    target_element: None,
                    element_amp: 0.0,
                    target_damage_kind: None,
                    damage_kind_amp: 0.0,
                    all_dmg_amp: 0.15,
                    extra_buffs: ActiveBuffs {
                        crit_rate: 0.125,
                        crit_dmg: 0.25,
                        ..ActiveBuffs::default()
                    },
                },
            ),
            // Team 2 synergy: Camellya (Havoc Basic) + Sanhua (Basic Amp) + Verina (Teamwide)
            make_resonator(
                "camellya",
                "Camellya",
                Element::Havoc,
                "Main DPS",
                "Sword",
                "sun_sinking_eclipse",
                90,
                10,
                vec![ArchetypeTag::MainDps],
                DamageKind::Basic,
                44.0,
                11.0,
                10.8,
                1.0,
                false,
                TargetedOutroRule::default(),
            ),
            make_resonator(
                "sanhua",
                "Sanhua",
                Element::Glacio,
                "Sub-DPS",
                "Sword",
                "moonlit_clouds",
                90,
                10,
                vec![ArchetypeTag::SubDps],
                DamageKind::Skill,
                11.0,
                4.0,
                3.8,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: false,
                    target_element: None,
                    element_amp: 0.0,
                    target_damage_kind: Some(DamageKind::Basic),
                    damage_kind_amp: 0.38,
                    all_dmg_amp: 0.0,
                    extra_buffs: ActiveBuffs::default(),
                },
            ),
            make_resonator(
                "verina",
                "Verina",
                Element::Spectro,
                "Support",
                "Rectifier",
                "rejuvenating_glow",
                90,
                10,
                vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                DamageKind::Coordinated,
                3.0,
                4.0,
                4.0,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: true,
                    target_element: None,
                    element_amp: 0.0,
                    target_damage_kind: None,
                    damage_kind_amp: 0.0,
                    all_dmg_amp: 0.15,
                    extra_buffs: ActiveBuffs {
                        atk_pct: 0.20,
                        ..ActiveBuffs::default()
                    },
                },
            ),
            // Team 3 synergy: Changli (Fusion Quickswap) + Xiangli Yao (Electro Quickswap) + Baizhi
            make_resonator(
                "changli",
                "Changli",
                Element::Fusion,
                "Main DPS",
                "Sword",
                "molten_rift",
                90,
                10,
                vec![ArchetypeTag::MainDps, ArchetypeTag::QuickswapFriendly],
                DamageKind::Skill,
                30.0,
                10.0,
                6.5,
                1.10,
                false,
                TargetedOutroRule {
                    is_teamwide: false,
                    target_element: Some(Element::Fusion),
                    element_amp: 0.20,
                    target_damage_kind: Some(DamageKind::Liberation),
                    damage_kind_amp: 0.25,
                    all_dmg_amp: 0.0,
                    extra_buffs: ActiveBuffs::default(),
                },
            ),
            make_resonator(
                "xiangli_yao",
                "Xiangli Yao",
                Element::Electro,
                "Main DPS",
                "Gauntlets",
                "void_thunder",
                90,
                10,
                vec![ArchetypeTag::MainDps, ArchetypeTag::QuickswapFriendly],
                DamageKind::Liberation,
                33.0,
                10.0,
                6.8,
                1.08,
                false,
                TargetedOutroRule::default(),
            ),
            make_resonator(
                "baizhi",
                "Baizhi",
                Element::Glacio,
                "Support",
                "Rectifier",
                "rejuvenating_glow",
                90,
                10,
                vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                DamageKind::Basic,
                2.5,
                5.5,
                5.5,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: true,
                    target_element: None,
                    element_amp: 0.0,
                    target_damage_kind: None,
                    damage_kind_amp: 0.0,
                    all_dmg_amp: 0.15,
                    extra_buffs: ActiveBuffs::default(),
                },
            ),
        ]
    }

    #[test]
    fn nine_resonators_selects_synergistic_top_teams_and_toa_swap_allows_cross_team_gear_reuse() {
        let resonators = build_nine_resonator_roster();
        // Only ONE 5-star Sword and ONE strong Echo set per Sonata:
        // ToaSwapBetweenTeams must allow reusing that Sword across Team 1 and Team 2,
        // while NEVER duplicating resonators across teams OR weapons/Echoes within the same team.
        let weapons = vec![
            make_weapon(
                Some("wpn_sword_5star"),
                "red_spring",
                "Red Spring",
                "Sword",
                5,
                90,
                587.5,
                0.243,
                0.0,
                0.0,
            ),
            make_weapon(
                Some("wpn_broad_5star"),
                "ages_of_harvest",
                "Ages of Harvest",
                "Broadblade",
                5,
                90,
                587.5,
                0.243,
                0.0,
                0.0,
            ),
            make_weapon(
                Some("wpn_rect_5star"),
                "stringmaster",
                "Stringmaster",
                "Rectifier",
                5,
                90,
                500.0,
                0.36,
                0.0,
                0.0,
            ),
            make_weapon(
                Some("wpn_rect_sup"),
                "variation",
                "Variation",
                "Rectifier",
                4,
                90,
                337.5,
                0.0,
                0.0,
                0.518,
            ),
        ];

        let mut echoes = Vec::new();
        echoes.extend(make_echo_set(
            "spec",
            "Celestial Light",
            Element::Spectro,
            0.093,
            0.186,
        ));
        echoes.extend(make_echo_set(
            "hav",
            "Sun-sinking Eclipse",
            Element::Havoc,
            0.093,
            0.186,
        ));
        echoes.extend(make_echo_set(
            "moon",
            "Moonlit Clouds",
            Element::Glacio,
            0.081,
            0.162,
        ));
        echoes.extend(make_echo_set(
            "rejuv",
            "Rejuvenating Glow",
            Element::Spectro,
            0.075,
            0.150,
        ));

        let result = solve_account_teams(&AccountSolverInput {
            resonators,
            owned_weapons: weapons,
            reported_owned_weapon_count: None,
            echoes,
            constraints: AccountTeamSolverConstraints {
                rotation_style: RotationStyle::Standard,
                gear_sharing_policy: GearSharingPolicy::ToaSwapBetweenTeams,
                sort_by: AccountTeamSortMetric::CurrentDps,
                top_n: 5,
                max_disjoint_teams: None,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("account solver should succeed");

        assert_eq!(result.owned_resonator_count, 9);
        assert!(result.best_team.is_some());
        assert_eq!(result.top_teams.len(), 5);
        assert_eq!(result.disjoint_teams.len(), 3);
        assert!(result.unused_owned_resonator_ids.is_empty());

        // Top team should have real synergies detected.
        let best = result.best_team.as_ref().unwrap();
        assert!(!best.synergy_reasons.is_empty());

        // Verify zero duplicate resonators across disjoint teams AND zero internal weapon/echo conflicts.
        let mut all_disjoint_res = HashSet::new();
        for team in &result.disjoint_teams {
            let mut team_weapons = HashSet::new();
            let mut team_echoes = HashSet::new();
            for m in &team.members {
                assert!(
                    all_disjoint_res.insert(m.resonator_id.clone()),
                    "duplicate resonator '{}' across disjoint teams",
                    m.resonator_id
                );
                if let Some(ref oid) = m.assigned_owned_weapon_id {
                    assert!(
                        team_weapons.insert(oid.clone()),
                        "duplicate weapon '{oid}' inside team '{}'",
                        team.team_key
                    );
                }
                for eid in &m.assigned_echo_ids {
                    assert!(
                        team_echoes.insert(eid.clone()),
                        "duplicate echo '{eid}' inside team '{}'",
                        team.team_key
                    );
                }
            }
        }
        assert_eq!(all_disjoint_res.len(), 9);

        // Verify ToaSwapBetweenTeams DOES reuse the single best Rejuvenating Glow echo set or sword
        // across different disjoint teams!
        let rejuv_teams_count = result
            .disjoint_teams
            .iter()
            .filter(|t| {
                t.members.iter().any(|m| {
                    m.assigned_echo_ids
                        .iter()
                        .any(|id| id.starts_with("rejuv_"))
                })
            })
            .count();
        assert!(
            rejuv_teams_count >= 2,
            "ToaSwapBetweenTeams should allow sharing the best Rejuvenating Glow set between distinct teams"
        );
    }

    #[test]
    fn strict_no_share_guarantees_zero_overlap_of_resonators_weapons_and_echoes_across_teams() {
        let resonators = build_nine_resonator_roster();
        let weapons = vec![
            make_weapon(
                Some("w_sw_1"),
                "red_spring",
                "Red Spring",
                "Sword",
                5,
                90,
                587.5,
                0.243,
                0.0,
                0.0,
            ),
            make_weapon(
                Some("w_sw_2"),
                "emerald_of_genesis",
                "Emerald of Genesis",
                "Sword",
                5,
                90,
                587.5,
                0.243,
                0.0,
                0.128,
            ),
            make_weapon(
                Some("w_bb_1"),
                "ages_of_harvest",
                "Ages of Harvest",
                "Broadblade",
                5,
                90,
                587.5,
                0.243,
                0.0,
                0.0,
            ),
            make_weapon(
                Some("w_rec_1"),
                "stringmaster",
                "Stringmaster",
                "Rectifier",
                5,
                90,
                500.0,
                0.36,
                0.0,
                0.0,
            ),
            make_weapon(
                Some("w_rec_2"),
                "variation",
                "Variation",
                "Rectifier",
                4,
                90,
                337.5,
                0.0,
                0.0,
                0.518,
            ),
            make_weapon(
                Some("w_rec_3"),
                "variation",
                "Variation",
                "Rectifier",
                4,
                80,
                337.5,
                0.0,
                0.0,
                0.518,
            ),
        ];

        let mut echoes = Vec::new();
        echoes.extend(make_echo_set(
            "s1",
            "Celestial Light",
            Element::Spectro,
            0.093,
            0.186,
        ));
        echoes.extend(make_echo_set(
            "s2",
            "Sun-sinking Eclipse",
            Element::Havoc,
            0.093,
            0.186,
        ));
        echoes.extend(make_echo_set(
            "s3",
            "Molten Rift",
            Element::Fusion,
            0.087,
            0.174,
        ));
        echoes.extend(make_echo_set(
            "s4",
            "Void Thunder",
            Element::Electro,
            0.087,
            0.174,
        ));
        echoes.extend(make_echo_set(
            "s5",
            "Rejuvenating Glow",
            Element::Spectro,
            0.075,
            0.150,
        ));
        echoes.extend(make_echo_set(
            "s6",
            "Moonlit Clouds",
            Element::Glacio,
            0.075,
            0.150,
        ));

        let result = solve_account_teams(&AccountSolverInput {
            resonators,
            owned_weapons: weapons,
            reported_owned_weapon_count: None,
            echoes,
            constraints: AccountTeamSolverConstraints {
                rotation_style: RotationStyle::Standard,
                gear_sharing_policy: GearSharingPolicy::StrictNoShare,
                sort_by: AccountTeamSortMetric::CurrentDps,
                top_n: 5,
                max_disjoint_teams: Some(3),
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("strict no-share solve");

        assert_eq!(result.disjoint_teams.len(), 3);

        let mut global_res = HashSet::new();
        let mut global_weapons = HashSet::new();
        let mut global_echoes = HashSet::new();

        for team in &result.disjoint_teams {
            for m in &team.members {
                assert!(
                    global_res.insert(m.resonator_id.clone()),
                    "StrictNoShare duplicated resonator '{}'",
                    m.resonator_id
                );
                if let Some(ref oid) = m.assigned_owned_weapon_id {
                    assert!(
                        global_weapons.insert(oid.clone()),
                        "StrictNoShare duplicated owned weapon '{oid}'"
                    );
                }
                for eid in &m.assigned_echo_ids {
                    assert!(
                        global_echoes.insert(eid.clone()),
                        "StrictNoShare duplicated echo '{eid}'"
                    );
                }
            }
        }
        assert_eq!(global_res.len(), 9);
        assert!(
            global_echoes.len() >= 25,
            "remaining teams should dynamically receive remaining unused Echoes (got {} total)",
            global_echoes.len()
        );
    }

    #[test]
    fn quickswap_improves_quickswap_duo_dps_and_ranking_over_standard() {
        let resonators = vec![
            make_resonator(
                "changli",
                "Changli",
                Element::Fusion,
                "Main DPS",
                "Sword",
                "molten_rift",
                90,
                10,
                vec![ArchetypeTag::MainDps, ArchetypeTag::QuickswapFriendly],
                DamageKind::Skill,
                31.0,
                11.0,
                6.5,
                1.12,
                false,
                TargetedOutroRule::default(),
            ),
            make_resonator(
                "xiangli_yao",
                "Xiangli Yao",
                Element::Electro,
                "Main DPS",
                "Gauntlets",
                "void_thunder",
                90,
                10,
                vec![ArchetypeTag::MainDps, ArchetypeTag::QuickswapFriendly],
                DamageKind::Liberation,
                32.0,
                11.0,
                6.5,
                1.10,
                false,
                TargetedOutroRule::default(),
            ),
            make_resonator(
                "verina",
                "Verina",
                Element::Spectro,
                "Support",
                "Rectifier",
                "rejuvenating_glow",
                90,
                10,
                vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                DamageKind::Coordinated,
                3.0,
                4.0,
                4.0,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: true,
                    all_dmg_amp: 0.15,
                    ..TargetedOutroRule::default()
                },
            ),
        ];

        let std_res = solve_account_teams(&AccountSolverInput {
            resonators: resonators.clone(),
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                rotation_style: RotationStyle::Standard,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("standard solve");

        let qs_res = solve_account_teams(&AccountSolverInput {
            resonators,
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                rotation_style: RotationStyle::Quickswap,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("quickswap solve");

        let std_team = std_res.best_team.unwrap();
        let qs_team = qs_res.best_team.unwrap();
        assert!(!std_team.effective_quickswap_active);
        assert!(qs_team.effective_quickswap_active);
        assert!(qs_team.rotation_secs < std_team.rotation_secs);
        assert!(qs_team.current_dps > std_team.current_dps * 1.25);
    }

    #[test]
    fn potential_dps_surfaces_underleveled_meta_team_above_maxed_weak_team() {
        let resonators = vec![
            // Maxed weak trio (Lv.90 / Forte 10, low MV)
            make_resonator(
                "weak_dps",
                "Weak DPS",
                Element::Aero,
                "Main DPS",
                "Sword",
                "sierra_gale",
                90,
                10,
                vec![ArchetypeTag::MainDps],
                DamageKind::Basic,
                18.0,
                11.0,
                11.0,
                1.0,
                false,
                TargetedOutroRule::default(),
            ),
            make_resonator(
                "weak_sub",
                "Weak Sub",
                Element::Aero,
                "Sub-DPS",
                "Pistols",
                "moonlit_clouds",
                90,
                10,
                vec![ArchetypeTag::SubDps],
                DamageKind::Skill,
                6.0,
                6.0,
                6.0,
                1.0,
                false,
                TargetedOutroRule::default(),
            ),
            // Under-leveled meta carry (Lv.50 / Forte 1, huge MV) + synergy support
            make_resonator(
                "meta_carry",
                "Meta Carry",
                Element::Havoc,
                "Main DPS",
                "Rectifier",
                "sun_sinking_eclipse",
                50,
                1,
                vec![ArchetypeTag::MainDps],
                DamageKind::Skill,
                48.0,
                10.0,
                10.0,
                1.0,
                false,
                TargetedOutroRule::default(),
            ),
            make_resonator(
                "meta_sup",
                "Meta Support",
                Element::Spectro,
                "Support",
                "Rectifier",
                "rejuvenating_glow",
                90,
                10,
                vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                DamageKind::Intro,
                3.0,
                4.5,
                4.5,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: true,
                    all_dmg_amp: 0.15,
                    extra_buffs: ActiveBuffs {
                        crit_rate: 0.125,
                        crit_dmg: 0.25,
                        ..ActiveBuffs::default()
                    },
                    ..TargetedOutroRule::default()
                },
            ),
        ];

        let cur_res = solve_account_teams(&AccountSolverInput {
            resonators: resonators.clone(),
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                sort_by: AccountTeamSortMetric::CurrentDps,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("current sort");

        let pot_res = solve_account_teams(&AccountSolverInput {
            resonators,
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                sort_by: AccountTeamSortMetric::PotentialDps,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("potential sort");

        let best_cur = cur_res.best_team.unwrap();
        let best_pot = pot_res.best_team.unwrap();
        assert!(
            best_cur
                .members
                .iter()
                .any(|m| m.resonator_id == "weak_dps"),
            "CurrentDps should favor the maxed Lv.90 team today"
        );
        assert!(
            best_pot
                .members
                .iter()
                .any(|m| m.resonator_id == "meta_carry"),
            "PotentialDps should surface the under-leveled Lv.50 meta carry"
        );
        assert!(best_pot.potential_upside_pct > 50.0);
    }

    #[test]
    fn element_filters_and_pinned_resonators_constrain_results_correctly() {
        let resonators = build_nine_resonator_roster();

        // Exclude Spectro (removes Jinhsi, Shorekeeper, Verina) and require Fusion (Changli).
        let filtered = solve_account_teams(&AccountSolverInput {
            resonators: resonators.clone(),
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                excluded_elements: vec![Element::Spectro],
                required_elements: vec![Element::Fusion],
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("filtered solve");

        assert!(!filtered.top_teams.is_empty());
        for team in &filtered.top_teams {
            assert!(
                !team.elements.contains(&Element::Spectro),
                "excluded Spectro must not appear"
            );
            assert!(
                team.elements.contains(&Element::Fusion),
                "required Fusion must appear"
            );
        }

        // Pin `xiangli_yao`: all top teams must include Xiangli Yao, AND disjoint teams must still
        // form 3 disjoint teams with Xiangli Yao included in one of them!
        let pinned = solve_account_teams(&AccountSolverInput {
            resonators,
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                pinned_resonator_ids: vec!["xiangli_yao".to_string()],
                max_disjoint_teams: Some(3),
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("pinned solve");

        assert!(!pinned.top_teams.is_empty());
        for team in &pinned.top_teams {
            assert!(
                team.members.iter().any(|m| m.resonator_id == "xiangli_yao"),
                "pinned resonator must appear in every top team"
            );
        }
        assert_eq!(pinned.disjoint_teams.len(), 3);
        assert!(
            pinned
                .disjoint_teams
                .iter()
                .any(|t| t.members.iter().any(|m| m.resonator_id == "xiangli_yao")),
            "pinned resonator must be covered in disjoint teams"
        );
    }

    #[test]
    fn handles_zero_one_and_two_owned_resonators_gracefully() {
        let empty = solve_account_teams(&AccountSolverInput {
            resonators: Vec::new(),
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints::default(),
            initial_warnings: Vec::new(),
        })
        .expect("empty roster should succeed gracefully");
        assert!(empty.best_team.is_none());
        assert!(empty.top_teams.is_empty());
        assert!(empty.disjoint_teams.is_empty());
        assert!(!empty.warnings.is_empty());

        let two = build_nine_resonator_roster().into_iter().take(2).collect();
        let reduced = solve_account_teams(&AccountSolverInput {
            resonators: two,
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints::default(),
            initial_warnings: Vec::new(),
        })
        .expect("2-resonator roster should produce a reduced team");
        let team = reduced.best_team.expect("reduced best team");
        assert_eq!(team.members.len(), 2);
        assert_eq!(reduced.disjoint_teams.len(), 1);
        assert!(!reduced.warnings.is_empty());
    }

    #[test]
    fn enforces_weapon_class_strictness_and_formats_3pc_2pc_sonata_summary() {
        let mut phrolova = make_resonator(
            "phrolova",
            "Phrolova",
            Element::Havoc,
            "Main DPS",
            "Rectifier",
            "dream_of_the_lost",
            90,
            10,
            vec![ArchetypeTag::MainDps, ArchetypeTag::EchoSkillDps],
            DamageKind::Echo,
            38.0,
            9.5,
            9.0,
            1.0,
            false,
            TargetedOutroRule::default(),
        );
        phrolova.recommended_sonata_pieces = Some(3);
        phrolova.recommended_secondary_sonata_id = Some("sun_sinking_eclipse".to_string());

        // 3 distinct Dream of the Lost + 2 distinct Sun-sinking Eclipse (4-3-3-1-1 = 12 cost)
        let echoes = vec![
            Echo {
                id: "dotl_c4".to_string(),
                name: "Nightmare: Hecate".to_string(),
                cost: EchoCost::Cost4,
                sonata_set: "Dream of the Lost".to_string(),
                main_stat_kind: MainStatKind::CritDmg,
                main_stat_value: 0.44,
                substats: vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.087,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.174,
                    },
                ],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: "dotl_c3".to_string(),
                name: "Tambourinist".to_string(),
                cost: EchoCost::Cost3,
                sonata_set: "Dream of the Lost".to_string(),
                main_stat_kind: MainStatKind::ElementalDmg(Element::Havoc),
                main_stat_value: 0.30,
                substats: vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.081,
                }],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: "dotl_c1".to_string(),
                name: "Havoc Dreadmane".to_string(),
                cost: EchoCost::Cost1,
                sonata_set: "Dream of the Lost".to_string(),
                main_stat_kind: MainStatKind::AtkPct,
                main_stat_value: 0.18,
                substats: vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.162,
                }],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: "sse_c3".to_string(),
                name: "Roseshroom".to_string(),
                cost: EchoCost::Cost3,
                sonata_set: "Sun-sinking Eclipse".to_string(),
                main_stat_kind: MainStatKind::ElementalDmg(Element::Havoc),
                main_stat_value: 0.30,
                substats: vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.087,
                }],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: "sse_c1".to_string(),
                name: "Tick Tack".to_string(),
                cost: EchoCost::Cost1,
                sonata_set: "Sun-sinking Eclipse".to_string(),
                main_stat_kind: MainStatKind::AtkPct,
                main_stat_value: 0.18,
                substats: vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.150,
                }],
                locked_by_resonator: None,
                quantity: 1,
            },
        ];

        // Only own a Broadblade — Phrolova (Rectifier) must NEVER equip it and must fall back cleanly!
        let wrong_class_weapon = make_weapon(
            Some("wpn_broad_only"),
            "ages_of_harvest",
            "Ages of Harvest",
            "Broadblade",
            5,
            90,
            587.5,
            0.243,
            0.0,
            0.0,
        );

        let res = solve_account_teams(&AccountSolverInput {
            resonators: vec![phrolova],
            owned_weapons: vec![wrong_class_weapon],
            reported_owned_weapon_count: None,
            echoes,
            constraints: AccountTeamSolverConstraints::default(),
            initial_warnings: Vec::new(),
        })
        .expect("single resonator solve");

        let member = &res.best_team.unwrap().members[0];
        assert_eq!(member.assigned_owned_weapon_id, None);
        assert_eq!(member.assigned_weapon_id, "default_rectifier");
        assert_eq!(
            member.assigned_sonata_summary,
            "3pc Dream of the Lost + 2pc Sun-sinking Eclipse"
        );
    }

    #[test]
    fn large_45_resonator_roster_respects_disjoint_cap_and_remains_disjoint() {
        let elements = [
            Element::Spectro,
            Element::Glacio,
            Element::Fusion,
            Element::Electro,
            Element::Aero,
            Element::Havoc,
        ];
        let weapon_types = ["Broadblade", "Sword", "Pistols", "Gauntlets", "Rectifier"];
        let mut resonators = Vec::with_capacity(45);
        for i in 0..45 {
            let (role, tags, mv, time, outro) = match i % 3 {
                0 => (
                    "Main DPS",
                    vec![ArchetypeTag::MainDps],
                    34.0 + (i as f64) * 0.2,
                    10.0,
                    TargetedOutroRule::default(),
                ),
                1 => (
                    "Sub-DPS",
                    vec![ArchetypeTag::SubDps],
                    12.0 + (i as f64) * 0.1,
                    5.5,
                    TargetedOutroRule {
                        is_teamwide: false,
                        target_element: Some(elements[i % elements.len()]),
                        element_amp: 0.20,
                        ..TargetedOutroRule::default()
                    },
                ),
                _ => (
                    "Support",
                    vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                    3.0,
                    4.5,
                    TargetedOutroRule {
                        is_teamwide: true,
                        all_dmg_amp: 0.15,
                        ..TargetedOutroRule::default()
                    },
                ),
            };
            resonators.push(make_resonator(
                &format!("res_{i:02}"),
                &format!("Resonator {i:02}"),
                elements[i % elements.len()],
                role,
                weapon_types[i % weapon_types.len()],
                default_sonata_for_element(elements[i % elements.len()]),
                90,
                10,
                tags,
                DamageKind::Skill,
                mv,
                time,
                time,
                1.0,
                false,
                outro,
            ));
        }

        let res = solve_account_teams(&AccountSolverInput {
            resonators,
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                max_disjoint_teams: Some(12), // clamped to 8
                top_n: 5,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("45-resonator solve");

        assert_eq!(res.owned_resonator_count, 45);
        assert!(res.evaluated_candidates <= MAX_SCREENED_CANDIDATES);
        assert_eq!(res.top_teams.len(), 5);
        assert_eq!(res.disjoint_teams.len(), 8);
        assert_eq!(res.unused_owned_resonator_ids.len(), 45 - 24);

        let mut seen = HashSet::new();
        for team in &res.disjoint_teams {
            for m in &team.members {
                assert!(seen.insert(m.resonator_id.clone()));
            }
        }
        assert_eq!(seen.len(), 24);
    }

    #[test]
    fn rover_variants_are_mutually_exclusive_inside_teams_and_across_disjoint_teams() {
        // 4 Rover elemental variants + 5 non-Rover Resonators = 6 distinct physical entities -> max 2 disjoint teams,
        // and at most ONE Rover variant may appear across ALL disjoint teams combined (never two Rovers in one team).
        let resonators = vec![
            make_resonator(
                "rover_havoc",
                "Rover (Havoc)",
                Element::Havoc,
                "Main DPS",
                "Sword",
                "sun_sinking_eclipse",
                90,
                10,
                vec![ArchetypeTag::MainDps],
                DamageKind::Basic,
                42.0,
                10.5,
                9.8,
                1.0,
                false,
                TargetedOutroRule::default(),
            ),
            make_resonator(
                "rover_spectro",
                "Rover (Spectro)",
                Element::Spectro,
                "Sub-DPS",
                "Sword",
                "eternal_radiance",
                90,
                10,
                vec![ArchetypeTag::SubDps, ArchetypeTag::SpectroFrazzleApplier],
                DamageKind::Skill,
                22.0,
                6.0,
                5.5,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: false,
                    target_element: Some(Element::Spectro),
                    element_amp: 0.20,
                    ..TargetedOutroRule::default()
                },
            ),
            make_resonator(
                "rover_aero",
                "Rover (Aero)",
                Element::Aero,
                "Support",
                "Sword",
                "gusts_of_welkin",
                90,
                10,
                vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                DamageKind::Skill,
                14.0,
                5.5,
                5.0,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: true,
                    all_dmg_amp: 0.15,
                    ..TargetedOutroRule::default()
                },
            ),
            make_resonator(
                "rover_electro",
                "Rover (Electro)",
                Element::Electro,
                "Sub-DPS",
                "Sword",
                "void_thunder",
                90,
                10,
                vec![ArchetypeTag::SubDps, ArchetypeTag::ElectroFlareApplier],
                DamageKind::Skill,
                24.0,
                6.0,
                5.2,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: false,
                    target_element: Some(Element::Electro),
                    element_amp: 0.20,
                    ..TargetedOutroRule::default()
                },
            ),
            make_resonator(
                "camellya",
                "Camellya",
                Element::Havoc,
                "Main DPS",
                "Sword",
                "sun_sinking_eclipse",
                90,
                10,
                vec![ArchetypeTag::MainDps],
                DamageKind::Basic,
                40.0,
                11.0,
                10.5,
                1.0,
                false,
                TargetedOutroRule::default(),
            ),
            make_resonator(
                "sanhua",
                "Sanhua",
                Element::Glacio,
                "Sub-DPS",
                "Sword",
                "moonlit_clouds",
                90,
                10,
                vec![ArchetypeTag::SubDps],
                DamageKind::Skill,
                11.0,
                4.2,
                3.8,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: false,
                    target_damage_kind: Some(DamageKind::Basic),
                    damage_kind_amp: 0.38,
                    ..TargetedOutroRule::default()
                },
            ),
            make_resonator(
                "verina",
                "Verina",
                Element::Spectro,
                "Support",
                "Rectifier",
                "rejuvenating_glow",
                90,
                10,
                vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                DamageKind::Coordinated,
                4.0,
                4.2,
                4.0,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: true,
                    all_dmg_amp: 0.15,
                    ..TargetedOutroRule::default()
                },
            ),
            make_resonator(
                "shorekeeper",
                "Shorekeeper",
                Element::Spectro,
                "Support",
                "Rectifier",
                "rejuvenating_glow",
                90,
                10,
                vec![ArchetypeTag::Support, ArchetypeTag::Healer],
                DamageKind::Intro,
                4.0,
                5.0,
                5.0,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: true,
                    all_dmg_amp: 0.15,
                    extra_buffs: ActiveBuffs {
                        crit_rate: 0.125,
                        crit_dmg: 0.25,
                        ..ActiveBuffs::default()
                    },
                    ..TargetedOutroRule::default()
                },
            ),
            make_resonator(
                "mortefi",
                "Mortefi",
                Element::Fusion,
                "Sub-DPS",
                "Pistols",
                "moonlit_clouds",
                90,
                10,
                vec![ArchetypeTag::SubDps, ArchetypeTag::CoordinatedAttacker],
                DamageKind::Coordinated,
                12.0,
                5.0,
                4.8,
                1.0,
                false,
                TargetedOutroRule {
                    is_teamwide: false,
                    target_damage_kind: Some(DamageKind::Heavy),
                    damage_kind_amp: 0.38,
                    ..TargetedOutroRule::default()
                },
            ),
        ];

        for policy in [
            GearSharingPolicy::ToaSwapBetweenTeams,
            GearSharingPolicy::StrictNoShare,
        ] {
            let res = solve_account_teams(&AccountSolverInput {
                resonators: resonators.clone(),
                owned_weapons: Vec::new(),
                reported_owned_weapon_count: None,
                echoes: Vec::new(),
                constraints: AccountTeamSolverConstraints {
                    gear_sharing_policy: policy,
                    top_n: 20,
                    max_disjoint_teams: Some(3),
                    ..AccountTeamSolverConstraints::default()
                },
                initial_warnings: Vec::new(),
            })
            .expect("rover mutual exclusion solve");

            // 6 distinct physical entities -> at most 2 disjoint 3-member teams!
            assert_eq!(
                res.disjoint_teams.len(),
                2,
                "policy {policy:?}: 4 Rover variants + 5 others = 6 entities -> max 2 disjoint teams"
            );

            // Never two Rover variants in the same candidate team.
            for team in res.top_teams.iter().chain(res.disjoint_teams.iter()) {
                let rover_count = team
                    .members
                    .iter()
                    .filter(|m| canonical_vigor_identity(&m.resonator_id) == "rover")
                    .count();
                assert!(
                    rover_count <= 1,
                    "policy {policy:?}: team '{}' contains {rover_count} Rover variants",
                    team.team_key
                );
            }

            // Never two Rover variants across distinct disjoint teams.
            let total_disjoint_rovers: usize = res
                .disjoint_teams
                .iter()
                .flat_map(|t| t.members.iter())
                .filter(|m| canonical_vigor_identity(&m.resonator_id) == "rover")
                .count();
            assert!(
                total_disjoint_rovers <= 1,
                "policy {policy:?}: disjoint_teams used {total_disjoint_rovers} Rover variants across teams"
            );
        }

        // Reduced roster with only [rover_havoc, rover_aero, verina] -> 2 distinct identities, never pairs both Rovers.
        let reduced = solve_account_teams(&AccountSolverInput {
            resonators: vec![
                resonators[0].clone(),
                resonators[2].clone(),
                resonators[6].clone(),
            ],
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints::default(),
            initial_warnings: Vec::new(),
        })
        .expect("reduced rover roster");
        let reduced_best = reduced.best_team.expect("reduced team");
        assert_eq!(reduced_best.members.len(), 2);
        assert_eq!(
            reduced_best
                .members
                .iter()
                .filter(|m| canonical_vigor_identity(&m.resonator_id) == "rover")
                .count(),
            1
        );
    }

    #[test]
    fn emits_underbuilt_warning_when_best_team_has_forte_lv1_or_incomplete_echoes() {
        let expected_warning = "Certains persos de votre meilleure équipe sont encore à Forte Lv.1 ou avec des Échos incomplets : le DPS Actuel est donc très sous-estimé par rapport au DPS Potentiel.";

        // Case 1: Forte Lv.10 + full 5 Echoes per member -> warning MUST NOT appear.
        let built_roster = vec![
            build_nine_resonator_roster()[0].clone(),
            build_nine_resonator_roster()[1].clone(),
            build_nine_resonator_roster()[2].clone(),
        ];
        let mut full_echoes = Vec::new();
        full_echoes.extend(make_echo_set(
            "jinhsi_set",
            "Celestial Light",
            Element::Spectro,
            0.08,
            0.16,
        ));
        full_echoes.extend(make_echo_set(
            "zhezhi_set",
            "Empyrean Anthem",
            Element::Glacio,
            0.08,
            0.16,
        ));
        full_echoes.extend(make_echo_set(
            "sk_set",
            "Rejuvenating Glow",
            Element::Spectro,
            0.07,
            0.14,
        ));

        let built_res = solve_account_teams(&AccountSolverInput {
            resonators: built_roster.clone(),
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: full_echoes.clone(),
            constraints: AccountTeamSolverConstraints::default(),
            initial_warnings: Vec::new(),
        })
        .expect("fully built solve");
        assert!(
            !built_res.warnings.iter().any(|w| w == expected_warning),
            "fully built team should not trigger underbuilt warning"
        );

        // Case 2: One member at Forte [1,1,1,1,1] (even with full Echoes) -> warning MUST appear.
        let mut forte_lv1_roster = built_roster.clone();
        forte_lv1_roster[0].forte_levels = [1, 1, 1, 1, 1];
        let forte_res = solve_account_teams(&AccountSolverInput {
            resonators: forte_lv1_roster,
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: full_echoes,
            constraints: AccountTeamSolverConstraints::default(),
            initial_warnings: Vec::new(),
        })
        .expect("forte lv1 solve");
        assert!(
            forte_res.warnings.iter().any(|w| w == expected_warning),
            "Forte Lv.1 member in best_team should trigger underbuilt warning"
        );

        // Case 3: Forte Lv.10 but < 4 Echoes -> warning MUST appear.
        let sparse_res = solve_account_teams(&AccountSolverInput {
            resonators: built_roster,
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints::default(),
            initial_warnings: Vec::new(),
        })
        .expect("sparse echoes solve");
        assert!(
            sparse_res.warnings.iter().any(|w| w == expected_warning),
            "incomplete Echoes (< 4) in best_team should trigger underbuilt warning"
        );
    }

    #[test]
    fn toa_stage_buffs_and_per_element_resistances_shift_dps_and_team_rankings() {
        // Two symmetric carries (Havoc vs Glacio) sharing the same universal sub-DPS and healer:
        // Havoc carry has slightly higher base MV (42.0 vs 38.0), so on a neutral 10% RES enemy
        // the Havoc team ranks #1.
        let havoc_carry = make_resonator(
            "havoc_carry",
            "Havoc Carry",
            Element::Havoc,
            "Main DPS",
            "Sword",
            "sun_sinking_eclipse",
            90,
            10,
            vec![ArchetypeTag::MainDps],
            DamageKind::Skill,
            42.0,
            10.0,
            10.0,
            1.0,
            false,
            TargetedOutroRule::default(),
        );
        let glacio_carry = make_resonator(
            "glacio_carry",
            "Glacio Carry",
            Element::Glacio,
            "Main DPS",
            "Sword",
            "wishes_of_quiet_snowfall",
            90,
            10,
            vec![ArchetypeTag::MainDps],
            DamageKind::Liberation,
            38.0,
            10.0,
            10.0,
            1.0,
            false,
            TargetedOutroRule::default(),
        );
        let sub_buffer = make_resonator(
            "sub_buffer",
            "Sub Buffer",
            Element::Electro,
            "Sub-DPS",
            "Pistols",
            "moonlit_clouds",
            90,
            10,
            vec![ArchetypeTag::SubDps],
            DamageKind::Basic,
            10.0,
            5.0,
            5.0,
            1.0,
            false,
            TargetedOutroRule {
                is_teamwide: false,
                all_dmg_amp: 0.20,
                ..TargetedOutroRule::default()
            },
        );
        let healer = make_resonator(
            "healer",
            "Healer",
            Element::Spectro,
            "Support",
            "Rectifier",
            "rejuvenating_glow",
            90,
            10,
            vec![ArchetypeTag::Support, ArchetypeTag::Healer],
            DamageKind::Intro,
            3.0,
            4.0,
            4.0,
            1.0,
            false,
            TargetedOutroRule {
                is_teamwide: true,
                all_dmg_amp: 0.15,
                ..TargetedOutroRule::default()
            },
        );

        let roster = vec![havoc_carry, glacio_carry, sub_buffer, healer];

        // 1. Baseline neutral floor (10% RES all, no stage buffs): Havoc Carry wins #1.
        let baseline = solve_account_teams(&AccountSolverInput {
            resonators: roster.clone(),
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                top_n: 5,
                enemy: EnemyProfile::standard(100, 0.10),
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("baseline solve");
        let base_best = baseline.best_team.expect("baseline best team");
        assert!(
            base_best
                .members
                .iter()
                .any(|m| m.resonator_id == "havoc_carry"),
            "baseline #1 should feature havoc_carry, got {}",
            base_best.suggested_name
        );

        // 2. Stage buffs (+30% ATK, +40% Liberation DMG) strictly boost team DPS.
        let buffed = solve_account_teams(&AccountSolverInput {
            resonators: roster.clone(),
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                top_n: 5,
                enemy: EnemyProfile::standard(100, 0.10),
                stage_buffs: ActiveBuffs {
                    atk_pct: 0.30,
                    liberation_dmg_bonus: 0.40,
                    ..ActiveBuffs::default()
                },
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("buffed solve");
        let buffed_best = buffed.best_team.expect("buffed best team");
        assert!(
            buffed_best.current_dps > base_best.current_dps * 1.10,
            "stage_buffs must meaningfully boost DPS (base={:.1}, buffed={:.1})",
            base_best.current_dps,
            buffed_best.current_dps
        );

        // 3. Per-element enemy resistance override (Havoc RES 40%, Glacio RES 10%):
        //    Havoc Carry loses 1/3 direct damage (0.60 / 0.90), flipping #1 to Glacio Carry!
        let mut resistances = HashMap::new();
        resistances.insert(Element::Havoc, 0.40);
        resistances.insert(Element::Glacio, 0.10);
        let resisted = solve_account_teams(&AccountSolverInput {
            resonators: roster,
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                top_n: 5,
                enemy: EnemyProfile::standard(100, 0.10),
                enemy_resistances_by_element: resistances,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("resisted solve");
        let resisted_best = resisted.best_team.expect("resisted best team");
        assert!(
            resisted_best
                .members
                .iter()
                .any(|m| m.resonator_id == "glacio_carry"),
            "40% Havoc RES should flip #1 to glacio_carry, got {}",
            resisted_best.suggested_name
        );

        let havoc_team_under_res = resisted
            .top_teams
            .iter()
            .find(|t| t.team_key == base_best.team_key)
            .expect("havoc team still present in top_teams");
        let havoc_member_base = base_best
            .members
            .iter()
            .find(|m| m.resonator_id == "havoc_carry")
            .expect("havoc member base");
        let havoc_member_res = havoc_team_under_res
            .members
            .iter()
            .find(|m| m.resonator_id == "havoc_carry")
            .expect("havoc member under 40% RES");
        let ratio = havoc_member_res.current_dps / havoc_member_base.current_dps;
        assert!(
            (ratio - (0.60 / 0.90)).abs() < 1e-6,
            "40% Havoc RES must scale Havoc member DPS by exact 0.60/0.90 bracket ratio (got {ratio:.6})"
        );
    }

    #[test]
    fn rejects_double_healer_trios_and_prefers_phrolova_qiuyuan_shorekeeper_over_chixia_s6() {
        let mut phrolova = make_resonator(
            "phrolova",
            "Phrolova",
            Element::Havoc,
            "Main DPS",
            "Rectifier",
            "dream_of_the_lost",
            90,
            10,
            vec![ArchetypeTag::MainDps, ArchetypeTag::EchoSkillDps],
            DamageKind::Echo,
            75.6,
            11.5,
            10.8,
            1.0,
            false,
            TargetedOutroRule::default(),
        );
        phrolova.resonator_lvl90.base_atk = 437.5;
        phrolova.profile.self_passives = ActiveBuffs {
            crit_dmg: 0.24,
            echo_dmg_bonus: 0.20,
            ..ActiveBuffs::default()
        };

        let mut qiuyuan = make_resonator(
            "qiuyuan",
            "Qiuyuan",
            Element::Aero,
            "Sub-DPS",
            "Sword",
            "law_of_harmony",
            90,
            10,
            vec![
                ArchetypeTag::SubDps,
                ArchetypeTag::EchoSkillDps,
                ArchetypeTag::QuickswapFriendly,
            ],
            DamageKind::Heavy,
            32.2,
            6.5,
            5.5,
            1.04,
            false,
            TargetedOutroRule {
                is_teamwide: true,
                target_damage_kind: Some(DamageKind::Echo),
                damage_kind_amp: 0.50,
                extra_buffs: ActiveBuffs {
                    crit_dmg: 0.30,
                    ..ActiveBuffs::default()
                },
                ..TargetedOutroRule::default()
            },
        );
        qiuyuan.resonator_lvl90.base_atk = 387.5;

        let mut chixia = make_resonator(
            "chixia",
            "Chixia",
            Element::Fusion,
            "Main DPS",
            "Pistols",
            "molten_rift",
            90,
            10,
            vec![ArchetypeTag::MainDps, ArchetypeTag::QuickswapFriendly],
            DamageKind::Skill,
            40.5,
            11.5,
            9.8,
            1.03,
            false,
            TargetedOutroRule::default(),
        );
        chixia.resonator_lvl90.base_atk = 300.0;
        chixia.sequence_node = 6;
        chixia.sequence_buffs = ActiveBuffs {
            crit_rate: 0.20,
            liberation_dmg_bonus: 0.40,
            atk_pct: 0.30,
            basic_dmg_bonus: 0.25,
            ..ActiveBuffs::default()
        };

        let mut shorekeeper = make_resonator(
            "shorekeeper",
            "Shorekeeper",
            Element::Spectro,
            "Support",
            "Rectifier",
            "rejuvenating_glow",
            90,
            10,
            vec![ArchetypeTag::Support, ArchetypeTag::Healer],
            DamageKind::Intro,
            5.75,
            5.5,
            5.2,
            1.0,
            false,
            TargetedOutroRule {
                is_teamwide: true,
                all_dmg_amp: 0.15,
                extra_buffs: ActiveBuffs {
                    crit_rate: 0.125,
                    crit_dmg: 0.25,
                    ..ActiveBuffs::default()
                },
                ..TargetedOutroRule::default()
            },
        );
        shorekeeper.resonator_lvl90.base_atk = 287.5;

        let mut verina = make_resonator(
            "verina",
            "Verina",
            Element::Spectro,
            "Support",
            "Rectifier",
            "rejuvenating_glow",
            90,
            10,
            vec![
                ArchetypeTag::Support,
                ArchetypeTag::Healer,
                ArchetypeTag::CoordinatedAttacker,
            ],
            DamageKind::Coordinated,
            11.0,
            4.2,
            4.0,
            1.0,
            false,
            TargetedOutroRule {
                is_teamwide: true,
                all_dmg_amp: 0.15,
                extra_buffs: ActiveBuffs {
                    atk_pct: 0.20,
                    ..ActiveBuffs::default()
                },
                ..TargetedOutroRule::default()
            },
        );
        verina.resonator_lvl90.base_atk = 337.5;

        let mut sanhua = make_resonator(
            "sanhua",
            "Sanhua",
            Element::Glacio,
            "Sub-DPS",
            "Sword",
            "moonlit_clouds",
            90,
            10,
            vec![ArchetypeTag::SubDps, ArchetypeTag::QuickswapFriendly],
            DamageKind::Skill,
            24.53,
            4.2,
            3.5,
            1.05,
            false,
            TargetedOutroRule {
                is_teamwide: false,
                target_damage_kind: Some(DamageKind::Basic),
                damage_kind_amp: 0.38,
                ..TargetedOutroRule::default()
            },
        );
        sanhua.resonator_lvl90.base_atk = 275.0;

        let roster = vec![
            phrolova.clone(),
            qiuyuan,
            chixia,
            shorekeeper.clone(),
            verina.clone(),
            sanhua,
        ];

        let rec = solve_account_teams(&AccountSolverInput {
            resonators: roster,
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                top_n: 15,
                sort_by: AccountTeamSortMetric::PotentialDps,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("solve account teams");

        let best = rec.best_team.as_ref().expect("best team exists");
        assert_eq!(
            best.team_key, "phrolova+qiuyuan+shorekeeper",
            "best_team must be Phrolova + Qiuyuan + Shorekeeper, got {} ({})",
            best.suggested_name, best.team_key
        );

        let is_double_healer = |team: &RecommendedTeamSummary| {
            let ids: HashSet<&str> = team
                .members
                .iter()
                .map(|m| m.resonator_id.as_str())
                .collect();
            ids.contains("shorekeeper") && ids.contains("verina")
        };
        assert!(
            rec.top_teams.iter().all(|t| !is_double_healer(t)),
            "no top_team may stack 2 dedicated healers (Shorekeeper + Verina)"
        );
        assert!(
            rec.disjoint_teams.iter().all(|t| !is_double_healer(t)),
            "no disjoint_team may stack 2 dedicated healers (Shorekeeper + Verina)"
        );

        // Sub-DPS hybrids with secondary healing (e.g., Cantarella) MUST still be allowed with Shorekeeper.
        let cantarella = make_resonator(
            "cantarella",
            "Cantarella",
            Element::Havoc,
            "Sub-DPS",
            "Rectifier",
            "midnight_veil",
            90,
            10,
            vec![
                ArchetypeTag::SubDps,
                ArchetypeTag::Healer,
                ArchetypeTag::CoordinatedAttacker,
                ArchetypeTag::EchoSkillDps,
            ],
            DamageKind::Echo,
            46.3,
            6.8,
            6.0,
            1.02,
            false,
            TargetedOutroRule {
                is_teamwide: false,
                target_element: Some(Element::Havoc),
                element_amp: 0.20,
                target_damage_kind: Some(DamageKind::Skill),
                damage_kind_amp: 0.25,
                ..TargetedOutroRule::default()
            },
        );
        let hybrid_rec = solve_account_teams(&AccountSolverInput {
            resonators: vec![
                phrolova.clone(),
                cantarella,
                shorekeeper.clone(),
                verina.clone(),
            ],
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                top_n: 10,
                sort_by: AccountTeamSortMetric::PotentialDps,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("hybrid sub-dps healer solve");
        let hybrid_best = hybrid_rec.best_team.expect("hybrid best team");
        assert_eq!(
            hybrid_best.team_key, "cantarella+phrolova+shorekeeper",
            "Cantarella (Sub-DPS+Healer hybrid) must pair legally with Shorekeeper"
        );
        assert!(
            hybrid_rec.top_teams.iter().all(|t| !is_double_healer(t)),
            "Shorekeeper + Verina must still be rejected in hybrid roster"
        );

        // Fallback: roster with only 1 non-healer ([Phrolova, Shorekeeper, Verina]) must still form a team.
        let fallback_rec = solve_account_teams(&AccountSolverInput {
            resonators: vec![phrolova, shorekeeper, verina],
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints::default(),
            initial_warnings: Vec::new(),
        })
        .expect("fallback single-non-healer solve");
        assert!(
            fallback_rec.best_team.is_some(),
            "roster with < 2 non-healers must fall back gracefully instead of returning empty"
        );
    }

    #[test]
    fn account_solver_auto_solves_and_formats_1p_2p_2p_triple_split_loadout() {
        let mut rebecca = make_resonator(
            "rebecca",
            "Rebecca",
            Element::Electro,
            "Sub-DPS",
            "Pistols",
            "shadow_of_shattered_dreams",
            90,
            10,
            vec![ArchetypeTag::SubDps, ArchetypeTag::QuickswapFriendly],
            DamageKind::Heavy,
            34.0,
            7.0,
            6.0,
            1.0,
            false,
            TargetedOutroRule {
                is_teamwide: false,
                target_element: Some(Element::Electro),
                element_amp: 0.20,
                target_damage_kind: Some(DamageKind::Heavy),
                damage_kind_amp: 0.25,
                ..TargetedOutroRule::default()
            },
        );
        rebecca.recommended_sonata_pieces = Some(1);
        rebecca.recommended_secondary_sonata_id = Some("void_thunder".to_string());
        rebecca.recommended_tertiary_sonata_id = Some("lingering_tunes".to_string());

        let echoes = vec![
            Echo {
                id: "adam_c4".to_string(),
                name: "Reminiscence - Nightmare: Adam Smasher".to_string(),
                cost: EchoCost::Cost4,
                sonata_set: "Shadow of Shattered Dreams".to_string(),
                main_stat_kind: MainStatKind::CritDmg,
                main_stat_value: 0.44,
                substats: vec![
                    SubstatRoll {
                        kind: SubstatKind::CritRate,
                        value: 0.087,
                    },
                    SubstatRoll {
                        kind: SubstatKind::CritDmg,
                        value: 0.174,
                    },
                ],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: "vt_c3_a".to_string(),
                name: "Flautist".to_string(),
                cost: EchoCost::Cost3,
                sonata_set: "Void Thunder".to_string(),
                main_stat_kind: MainStatKind::ElementalDmg(Element::Electro),
                main_stat_value: 0.30,
                substats: vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.081,
                }],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: "vt_c3_b".to_string(),
                name: "Violet-Feathered Heron".to_string(),
                cost: EchoCost::Cost3,
                sonata_set: "Void Thunder".to_string(),
                main_stat_kind: MainStatKind::ElementalDmg(Element::Electro),
                main_stat_value: 0.30,
                substats: vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.162,
                }],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: "lt_c1_a".to_string(),
                name: "Zig Zag".to_string(),
                cost: EchoCost::Cost1,
                sonata_set: "Lingering Tunes".to_string(),
                main_stat_kind: MainStatKind::AtkPct,
                main_stat_value: 0.18,
                substats: vec![SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.081,
                }],
                locked_by_resonator: None,
                quantity: 1,
            },
            Echo {
                id: "lt_c1_b".to_string(),
                name: "Whiff Whaff".to_string(),
                cost: EchoCost::Cost1,
                sonata_set: "Lingering Tunes".to_string(),
                main_stat_kind: MainStatKind::AtkPct,
                main_stat_value: 0.18,
                substats: vec![SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.162,
                }],
                locked_by_resonator: None,
                quantity: 1,
            },
        ];

        let res = solve_account_teams(&AccountSolverInput {
            resonators: vec![rebecca.clone()],
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes,
            constraints: AccountTeamSolverConstraints::default(),
            initial_warnings: Vec::new(),
        })
        .expect("1p+2p+2p account solve should succeed");

        let member = &res.best_team.expect("best team").members[0];
        assert_eq!(member.assigned_echo_ids.len(), 5);
        assert!(member.assigned_echo_ids.contains(&"adam_c4".to_string()));
        assert!(
            member
                .assigned_sonata_summary
                .contains("1pc Shadow of Shattered Dreams"),
            "expected 1pc Shadow of Shattered Dreams in '{}'",
            member.assigned_sonata_summary
        );
        assert!(
            member.assigned_sonata_summary.contains("2pc Void Thunder"),
            "expected 2pc Void Thunder in '{}'",
            member.assigned_sonata_summary
        );
        assert!(
            member
                .assigned_sonata_summary
                .contains("2pc Lingering Tunes"),
            "expected 2pc Lingering Tunes in '{}'",
            member.assigned_sonata_summary
        );

        // Also verify empty-inventory Potential DPS padding generates a valid 1p+2p+2p loadout
        let pot_res = solve_account_teams(&AccountSolverInput {
            resonators: vec![rebecca],
            owned_weapons: Vec::new(),
            reported_owned_weapon_count: None,
            echoes: Vec::new(),
            constraints: AccountTeamSolverConstraints {
                sort_by: AccountTeamSortMetric::PotentialDps,
                ..AccountTeamSolverConstraints::default()
            },
            initial_warnings: Vec::new(),
        })
        .expect("1p+2p+2p potential padding solve");
        let pot_member = &pot_res.best_team.expect("potential team").members[0];
        assert!(pot_member.potential_dps > 5_000.0);
    }
}
