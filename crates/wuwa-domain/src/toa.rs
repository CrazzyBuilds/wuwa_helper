//! Pure, deterministic Tower of Adversity (ToA) Vigor planning engine (30★ / 36★).
//!
//! Models each Resonator's 10-Vigor ceiling across Resonant Tower (F1–F4), Echoing Tower (F1–F4),
//! and Hazard Tower (F1–F2 in classic 30★ mode, or F1–F4 in WuWa 2.x extended 36★ mode),
//! detecting Vigor over-budget conflicts and floor elemental resistance mismatches.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::model::Element;

/// Maximum Vigor points each Resonator can spend across a Tower of Adversity cycle.
pub const MAX_RESONATOR_VIGOR: u8 = 10;

/// Maps all Rover elemental variants (`"rover"`, `"rover_spectro"`, `"rover_havoc"`,
/// `"rover_aero"`, `"rover_electro"`, etc.) to the single canonical identity `"rover"`,
/// because Rover shares one physical entity and one 10-Vigor pool across all elements.
#[must_use]
pub fn canonical_vigor_identity(resonator_id: &str) -> String {
    let trimmed = resonator_id.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "rover" || lower.starts_with("rover_") {
        "rover".to_string()
    } else {
        trimmed.to_string()
    }
}

const MAX_RESONATORS_PER_FLOOR: usize = 3;
const FLOOR_MAX_CRESTS: u8 = 3;

const fn default_expected_crests() -> u8 {
    FLOOR_MAX_CRESTS
}

/// Tower of Adversity wing identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToaWing {
    /// Left wing — Resonant Tower (Floors 1–4, Vigor costs 1/2/3/4).
    Resonant,
    /// Right wing — Echoing Tower (Floors 1–4, Vigor costs 1/2/3/4).
    Echoing,
    /// Center wing — Hazard Tower (Floors 1–2 or 1–4, Vigor cost 5 each).
    Hazard,
}

/// Metadata and Vigor/crest constraints for a single Tower of Adversity floor slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToaVigorFloorSlot {
    /// Stable slot identifier (e.g., `"resonant_f4"`, `"echoing_f4"`, `"hazard_f1"`).
    pub slot_id: String,
    /// Wing containing this floor.
    pub wing: ToaWing,
    /// Floor number within the wing (`1..=4`).
    pub floor: u8,
    /// Human-readable label (e.g., `"Resonant Tower — Floor 4"`).
    pub label: String,
    /// Vigor cost charged to each Resonator deployed on this floor.
    pub vigor_cost: u8,
    /// Maximum crests achievable on this floor (`3`).
    pub max_crests: u8,
    /// Optional high elemental resistances present on this floor's enemies.
    #[serde(default)]
    pub resistant_elements: Vec<Element>,
}

/// Generates the canonical Tower of Adversity floor slots for 30★ (classic) or 36★ (extended Hazard).
#[must_use]
pub fn standard_toa_vigor_slots(include_extended_hazard: bool) -> Vec<ToaVigorFloorSlot> {
    let mut slots = Vec::with_capacity(if include_extended_hazard { 12 } else { 10 });

    for floor in 1..=4_u8 {
        slots.push(ToaVigorFloorSlot {
            slot_id: format!("resonant_f{floor}"),
            wing: ToaWing::Resonant,
            floor,
            label: format!("Resonant Tower — Floor {floor}"),
            vigor_cost: floor,
            max_crests: FLOOR_MAX_CRESTS,
            resistant_elements: Vec::new(),
        });
    }

    for floor in 1..=4_u8 {
        slots.push(ToaVigorFloorSlot {
            slot_id: format!("echoing_f{floor}"),
            wing: ToaWing::Echoing,
            floor,
            label: format!("Echoing Tower — Floor {floor}"),
            vigor_cost: floor,
            max_crests: FLOOR_MAX_CRESTS,
            resistant_elements: Vec::new(),
        });
    }

    let hazard_max_floor = if include_extended_hazard { 4 } else { 2 };
    for floor in 1..=hazard_max_floor {
        slots.push(ToaVigorFloorSlot {
            slot_id: format!("hazard_f{floor}"),
            wing: ToaWing::Hazard,
            floor,
            label: format!("Hazard Tower — Floor {floor}"),
            vigor_cost: 5,
            max_crests: FLOOR_MAX_CRESTS,
            resistant_elements: Vec::new(),
        });
    }

    slots
}

/// Team or custom Resonator deployment assigned to a single Tower of Adversity floor slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToaFloorAssignment {
    /// Target floor slot identifier (e.g., `"hazard_f1"`).
    pub slot_id: String,
    /// Optional saved team identifier used to populate this floor.
    #[serde(default)]
    pub team_id: Option<String>,
    /// Up to 3 distinct Resonator IDs deployed on this floor (allows 1–2 character solo/duo clears).
    #[serde(default)]
    pub resonator_ids: Vec<String>,
    /// Expected crests earned on this floor (`0..=3`, defaults to `3` when non-empty).
    #[serde(default = "default_expected_crests")]
    pub expected_crests: u8,
}

/// Complete persisted Tower of Adversity Vigor plan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToaVigorPlan {
    /// When `true`, enables Hazard Tower Floors 3–4 (36★ max); otherwise classic 30★ mode.
    #[serde(default)]
    pub include_extended_hazard: bool,
    /// Per-floor Resonator/team assignments.
    #[serde(default)]
    pub assignments: Vec<ToaFloorAssignment>,
}

/// Aggregated Vigor consumption for a single Resonator across all assigned floors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResonatorVigorUsage {
    /// Resonator identifier.
    pub resonator_id: String,
    /// Total Vigor spent across assigned floors.
    pub vigor_used: u8,
    /// Remaining Vigor (`10 - vigor_used`, negative when over-budget).
    pub vigor_remaining: i16,
    /// `true` when `vigor_used > MAX_RESONATOR_VIGOR`.
    pub over_budget: bool,
    /// Ordered list of floor `slot_id`s where this Resonator is deployed.
    pub assigned_slots: Vec<String>,
}

/// Warning emitted when a deployed Resonator's element matches a floor's high enemy resistance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToaResistanceConflict {
    /// Floor slot identifier where the resistance mismatch occurs.
    pub slot_id: String,
    /// Affected Resonator identifier.
    pub resonator_id: String,
    /// Matching resisted elemental attribute.
    pub element: Element,
    /// Human-readable warning message.
    pub message: String,
}

/// Deterministic evaluation summary of a [`ToaVigorPlan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToaVigorEvaluation {
    /// Active floor slots (10 for 30★ mode, 12 for 36★ mode) enriched with resistance metadata.
    pub slots: Vec<ToaVigorFloorSlot>,
    /// Per-Resonator Vigor totals sorted descending by `vigor_used`, then ascending by `resonator_id`.
    pub resonator_usage: Vec<ResonatorVigorUsage>,
    /// Resonator IDs whose total Vigor exceeds [`MAX_RESONATOR_VIGOR`].
    pub over_budget_resonators: Vec<String>,
    /// Warnings where an assigned Resonator faces high elemental resistance on a floor.
    pub resistance_conflicts: Vec<ToaResistanceConflict>,
    /// Sum of expected crests across all assigned non-empty floors.
    pub total_expected_crests: u8,
    /// Maximum possible crests for the selected mode (`30` or `36`).
    pub max_possible_crests: u8,
    /// `true` when no Resonator exceeds [`MAX_RESONATOR_VIGOR`].
    pub is_valid: bool,
}

/// Evaluates a [`ToaVigorPlan`] against Resonator elements and floor enemy resistances.
///
/// - Unknown `slot_id` assignments (or Hazard F3–F4 assignments while in 30★ mode) are ignored cleanly.
/// - Duplicate Resonator IDs within the same floor slot are deduplicated so a Resonator is never
///   double-charged on one floor, and at most 3 distinct Resonators are counted per floor.
/// - Expected crests per assigned non-empty floor are clamped to `slot.max_crests` (`3`).
#[must_use]
pub fn evaluate_toa_vigor_plan(
    plan: &ToaVigorPlan,
    resonator_elements: &HashMap<String, Element>,
    slot_resistances: &HashMap<String, Vec<Element>>,
) -> ToaVigorEvaluation {
    let mut slots = standard_toa_vigor_slots(plan.include_extended_hazard);
    for slot in &mut slots {
        if let Some(elements) = slot_resistances.get(&slot.slot_id) {
            let mut deduped = Vec::with_capacity(elements.len());
            for &element in elements {
                if !deduped.contains(&element) {
                    deduped.push(element);
                }
            }
            slot.resistant_elements = deduped;
        }
    }

    let max_possible_crests = slots
        .iter()
        .fold(0_u8, |acc, slot| acc.saturating_add(slot.max_crests));

    // Index assignments by trimmed slot_id (latest entry wins if duplicates exist).
    let mut assignment_by_slot: HashMap<&str, &ToaFloorAssignment> =
        HashMap::with_capacity(plan.assignments.len());
    for assignment in &plan.assignments {
        let trimmed_slot = assignment.slot_id.trim();
        if !trimmed_slot.is_empty() {
            assignment_by_slot.insert(trimmed_slot, assignment);
        }
    }

    let mut usage_map: HashMap<String, (u8, Vec<String>)> = HashMap::new();
    let mut resistance_conflicts = Vec::new();
    let mut total_expected_crests = 0_u8;

    for slot in &slots {
        let Some(assignment) = assignment_by_slot.get(slot.slot_id.as_str()) else {
            continue;
        };

        let mut seen_identities_on_floor: HashSet<String> =
            HashSet::with_capacity(MAX_RESONATORS_PER_FLOOR);
        let mut distinct_resonators: Vec<(&str, String)> =
            Vec::with_capacity(MAX_RESONATORS_PER_FLOOR);

        for raw_id in &assignment.resonator_ids {
            let trimmed = raw_id.trim();
            if trimmed.is_empty() {
                continue;
            }
            let identity = canonical_vigor_identity(trimmed);
            if !seen_identities_on_floor.insert(identity.clone()) {
                continue;
            }
            distinct_resonators.push((trimmed, identity));
            if distinct_resonators.len() == MAX_RESONATORS_PER_FLOOR {
                break;
            }
        }

        if distinct_resonators.is_empty() {
            continue;
        }

        total_expected_crests =
            total_expected_crests.saturating_add(assignment.expected_crests.min(slot.max_crests));

        for (slot_idx, (res_id, identity)) in distinct_resonators.iter().enumerate() {
            let entry = usage_map
                .entry(identity.clone())
                .or_insert_with(|| (0, Vec::new()));
            entry.0 = entry.0.saturating_add(slot.vigor_cost);
            entry.1.push(slot.slot_id.clone());

            if let Some(&element) = resonator_elements.get(*res_id) {
                if slot.resistant_elements.contains(&element) {
                    let message = if slot_idx == 0 {
                        format!(
                            "{res_id} ({element:?}, Main DPS) faces high {element:?} resistance on {}",
                            slot.label
                        )
                    } else {
                        format!(
                            "{res_id} ({element:?}) faces high {element:?} resistance on {}",
                            slot.label
                        )
                    };
                    resistance_conflicts.push(ToaResistanceConflict {
                        slot_id: slot.slot_id.clone(),
                        resonator_id: (*res_id).to_string(),
                        element,
                        message,
                    });
                }
            }
        }
    }

    let mut resonator_usage: Vec<ResonatorVigorUsage> = usage_map
        .into_iter()
        .map(|(resonator_id, (vigor_used, assigned_slots))| {
            let vigor_remaining = i16::from(MAX_RESONATOR_VIGOR) - i16::from(vigor_used);
            let over_budget = vigor_used > MAX_RESONATOR_VIGOR;
            ResonatorVigorUsage {
                resonator_id,
                vigor_used,
                vigor_remaining,
                over_budget,
                assigned_slots,
            }
        })
        .collect();

    resonator_usage.sort_by(|a, b| {
        b.vigor_used
            .cmp(&a.vigor_used)
            .then_with(|| a.resonator_id.cmp(&b.resonator_id))
    });

    let over_budget_resonators: Vec<String> = resonator_usage
        .iter()
        .filter(|usage| usage.over_budget)
        .map(|usage| usage.resonator_id.clone())
        .collect();

    let is_valid = over_budget_resonators.is_empty();

    ToaVigorEvaluation {
        slots,
        resonator_usage,
        over_budget_resonators,
        resistance_conflicts,
        total_expected_crests,
        max_possible_crests,
        is_valid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assignment(slot_id: &str, team_id: Option<&str>, members: &[&str]) -> ToaFloorAssignment {
        ToaFloorAssignment {
            slot_id: slot_id.to_string(),
            team_id: team_id.map(str::to_string),
            resonator_ids: members.iter().map(|s| (*s).to_string()).collect(),
            expected_crests: 3,
        }
    }

    fn sample_elements() -> HashMap<String, Element> {
        HashMap::from([
            ("jinhsi".to_string(), Element::Spectro),
            ("zhezhi".to_string(), Element::Glacio),
            ("shorekeeper".to_string(), Element::Spectro),
            ("camellya".to_string(), Element::Havoc),
            ("sanhua".to_string(), Element::Glacio),
            ("verina".to_string(), Element::Spectro),
            ("carlotta".to_string(), Element::Glacio),
            ("phrolova".to_string(), Element::Havoc),
            ("cantarella".to_string(), Element::Havoc),
            ("cartethyia".to_string(), Element::Aero),
            ("ciaccona".to_string(), Element::Aero),
            ("changli".to_string(), Element::Fusion),
            ("brant".to_string(), Element::Fusion),
            ("jiyan".to_string(), Element::Aero),
            ("mortefi".to_string(), Element::Fusion),
            ("baizhi".to_string(), Element::Glacio),
        ])
    }

    #[test]
    fn standard_slots_match_30_and_36_star_vigor_and_crest_totals() {
        let classic = standard_toa_vigor_slots(false);
        assert_eq!(classic.len(), 10);
        assert_eq!(classic.iter().map(|s| s.max_crests).sum::<u8>(), 30);
        assert_eq!(
            classic
                .iter()
                .filter(|s| s.wing == ToaWing::Hazard)
                .map(|s| s.vigor_cost)
                .collect::<Vec<_>>(),
            vec![5, 5]
        );

        let extended = standard_toa_vigor_slots(true);
        assert_eq!(extended.len(), 12);
        assert_eq!(extended.iter().map(|s| s.max_crests).sum::<u8>(), 36);
        assert_eq!(
            extended
                .iter()
                .filter(|s| s.wing == ToaWing::Hazard)
                .map(|s| s.vigor_cost)
                .collect::<Vec<_>>(),
            vec![5, 5, 5, 5]
        );
    }

    #[test]
    fn evaluates_full_30_star_valid_plan_within_10_vigor_per_resonator() {
        // Classic 30-star split:
        // - Team A (Camellya + Sanhua + Verina) clears Resonant F1-F4 (1+2+3+4 = 10 Vigor)
        // - Team B (Jiyan + Mortefi + Baizhi) clears Echoing F1-F4 (1+2+3+4 = 10 Vigor)
        // - Team C (Phrolova + Cantarella + Shorekeeper) clears Hazard F1+F2 (5+5 = 10 Vigor)
        let plan = ToaVigorPlan {
            include_extended_hazard: false,
            assignments: vec![
                assignment(
                    "resonant_f1",
                    Some("team-camellya"),
                    &["camellya", "sanhua", "verina"],
                ),
                assignment(
                    "resonant_f2",
                    Some("team-camellya"),
                    &["camellya", "sanhua", "verina"],
                ),
                assignment(
                    "resonant_f3",
                    Some("team-camellya"),
                    &["camellya", "sanhua", "verina"],
                ),
                assignment(
                    "resonant_f4",
                    Some("team-camellya"),
                    &["camellya", "sanhua", "verina"],
                ),
                assignment(
                    "echoing_f1",
                    Some("team-jiyan"),
                    &["jiyan", "mortefi", "baizhi"],
                ),
                assignment(
                    "echoing_f2",
                    Some("team-jiyan"),
                    &["jiyan", "mortefi", "baizhi"],
                ),
                assignment(
                    "echoing_f3",
                    Some("team-jiyan"),
                    &["jiyan", "mortefi", "baizhi"],
                ),
                assignment(
                    "echoing_f4",
                    Some("team-jiyan"),
                    &["jiyan", "mortefi", "baizhi"],
                ),
                assignment(
                    "hazard_f1",
                    Some("team-phrolova"),
                    &["phrolova", "cantarella", "shorekeeper"],
                ),
                assignment(
                    "hazard_f2",
                    Some("team-phrolova"),
                    &["phrolova", "cantarella", "shorekeeper"],
                ),
            ],
        };

        let eval = evaluate_toa_vigor_plan(&plan, &sample_elements(), &HashMap::new());

        assert!(eval.is_valid);
        assert!(eval.over_budget_resonators.is_empty());
        assert!(eval.resistance_conflicts.is_empty());
        assert_eq!(eval.total_expected_crests, 30);
        assert_eq!(eval.max_possible_crests, 30);
        assert_eq!(eval.resonator_usage.len(), 9);
        assert!(eval
            .resonator_usage
            .iter()
            .all(|u| u.vigor_used == 10 && u.vigor_remaining == 0 && !u.over_budget));
    }

    #[test]
    fn evaluates_extended_36_star_hazard_plan_with_fourth_team() {
        let plan = ToaVigorPlan {
            include_extended_hazard: true,
            assignments: vec![
                assignment("resonant_f1", None, &["changli"]),
                assignment("resonant_f2", None, &["changli", "brant"]),
                assignment("resonant_f3", None, &["changli", "brant"]),
                assignment("resonant_f4", None, &["changli", "brant", "verina"]),
                assignment("echoing_f1", None, &["jiyan"]),
                assignment("echoing_f2", None, &["jiyan", "mortefi"]),
                assignment("echoing_f3", None, &["jiyan", "mortefi"]),
                assignment("echoing_f4", None, &["jiyan", "mortefi", "verina"]),
                assignment(
                    "hazard_f1",
                    None,
                    &["phrolova", "cantarella", "shorekeeper"],
                ),
                assignment(
                    "hazard_f2",
                    None,
                    &["phrolova", "cantarella", "shorekeeper"],
                ),
                assignment("hazard_f3", None, &["cartethyia", "ciaccona", "baizhi"]),
                assignment("hazard_f4", None, &["cartethyia", "ciaccona", "baizhi"]),
            ],
        };

        let eval = evaluate_toa_vigor_plan(&plan, &sample_elements(), &HashMap::new());
        assert!(eval.is_valid);
        assert_eq!(eval.slots.len(), 12);
        assert_eq!(eval.total_expected_crests, 36);
        assert_eq!(eval.max_possible_crests, 36);

        let verina = eval
            .resonator_usage
            .iter()
            .find(|u| u.resonator_id == "verina")
            .expect("verina usage");
        assert_eq!(verina.vigor_used, 8);
        assert_eq!(verina.vigor_remaining, 2);
        assert!(!verina.over_budget);
    }

    #[test]
    fn detects_over_budget_vigor_conflict_when_support_exceeds_10_vigor() {
        // Shorekeeper on Resonant F4 (4) + Echoing F4 (4) + Hazard F1 (5) = 13/10 Vigor
        let plan = ToaVigorPlan {
            include_extended_hazard: false,
            assignments: vec![
                assignment("resonant_f4", None, &["jinhsi", "zhezhi", "shorekeeper"]),
                assignment("echoing_f4", None, &["carlotta", "sanhua", "shorekeeper"]),
                assignment(
                    "hazard_f1",
                    None,
                    &["phrolova", "cantarella", "shorekeeper"],
                ),
            ],
        };

        let eval = evaluate_toa_vigor_plan(&plan, &sample_elements(), &HashMap::new());

        assert!(!eval.is_valid);
        assert_eq!(eval.over_budget_resonators, vec!["shorekeeper".to_string()]);
        assert_eq!(eval.total_expected_crests, 9);

        let sk = &eval.resonator_usage[0];
        assert_eq!(sk.resonator_id, "shorekeeper");
        assert_eq!(sk.vigor_used, 13);
        assert_eq!(sk.vigor_remaining, -3);
        assert!(sk.over_budget);
        assert_eq!(
            sk.assigned_slots,
            vec!["resonant_f4", "echoing_f4", "hazard_f1"]
        );
    }

    #[test]
    fn detects_elemental_resistance_conflicts_and_deduplicates_floor_inputs() {
        let slot_resistances = HashMap::from([
            ("hazard_f1".to_string(), vec![Element::Spectro]),
            ("echoing_f4".to_string(), vec![Element::Havoc]),
        ]);

        let plan = ToaVigorPlan {
            include_extended_hazard: false,
            assignments: vec![
                // Duplicate resonator on the same floor should only be charged once (4 Vigor, not 8)
                ToaFloorAssignment {
                    slot_id: "echoing_f4".to_string(),
                    team_id: None,
                    resonator_ids: vec![
                        "camellya".to_string(),
                        "camellya".to_string(),
                        "sanhua".to_string(),
                    ],
                    expected_crests: 5, // clamped to 3
                },
                assignment("hazard_f1", None, &["jinhsi", "zhezhi", "shorekeeper"]),
                // Unknown slot_id should be ignored cleanly
                assignment("nonexistent_f9", None, &["jinhsi"]),
            ],
        };

        let eval = evaluate_toa_vigor_plan(&plan, &sample_elements(), &slot_resistances);

        assert!(eval.is_valid);
        assert_eq!(eval.total_expected_crests, 6);

        let camellya = eval
            .resonator_usage
            .iter()
            .find(|u| u.resonator_id == "camellya")
            .expect("camellya usage");
        assert_eq!(camellya.vigor_used, 4);
        assert_eq!(camellya.assigned_slots, vec!["echoing_f4"]);

        // Camellya (Havoc carry on echoing_f4), Jinhsi (Spectro carry on hazard_f1), Shorekeeper (Spectro support on hazard_f1)
        assert_eq!(eval.resistance_conflicts.len(), 3);
        assert!(eval.resistance_conflicts.iter().any(|c| {
            c.slot_id == "echoing_f4"
                && c.resonator_id == "camellya"
                && c.element == Element::Havoc
                && c.message.contains("Main DPS")
        }));
        assert!(eval.resistance_conflicts.iter().any(|c| {
            c.slot_id == "hazard_f1"
                && c.resonator_id == "jinhsi"
                && c.element == Element::Spectro
                && c.message.contains("Main DPS")
        }));
        assert!(eval.resistance_conflicts.iter().any(|c| {
            c.slot_id == "hazard_f1"
                && c.resonator_id == "shorekeeper"
                && c.element == Element::Spectro
        }));
    }

    #[test]
    fn canonical_vigor_identity_unifies_all_rover_variants() {
        assert_eq!(canonical_vigor_identity("rover"), "rover");
        assert_eq!(canonical_vigor_identity("rover_spectro"), "rover");
        assert_eq!(canonical_vigor_identity("rover_havoc"), "rover");
        assert_eq!(canonical_vigor_identity("rover_aero"), "rover");
        assert_eq!(canonical_vigor_identity("rover_electro"), "rover");
        assert_eq!(canonical_vigor_identity("  Rover_Havoc  "), "rover");
        assert_eq!(canonical_vigor_identity("jinhsi"), "jinhsi");
    }

    #[test]
    fn aggregates_vigor_across_all_rover_elements_under_single_10_vigor_pool() {
        let mut elements = sample_elements();
        elements.insert("rover_havoc".to_string(), Element::Havoc);
        elements.insert("rover_aero".to_string(), Element::Aero);
        elements.insert("rover_spectro".to_string(), Element::Spectro);

        // Within 10 Vigor: rover_havoc on Hazard F1 (5) + rover_aero on Hazard F2 (5) = 10/10
        let valid_plan = ToaVigorPlan {
            include_extended_hazard: false,
            assignments: vec![
                assignment("hazard_f1", None, &["rover_havoc", "sanhua", "verina"]),
                assignment("hazard_f2", None, &["cartethyia", "ciaccona", "rover_aero"]),
            ],
        };
        let valid_eval = evaluate_toa_vigor_plan(&valid_plan, &elements, &HashMap::new());
        assert!(valid_eval.is_valid);
        let rover_ok = valid_eval
            .resonator_usage
            .iter()
            .find(|u| u.resonator_id == "rover")
            .expect("shared rover vigor entry");
        assert_eq!(rover_ok.vigor_used, 10);
        assert_eq!(rover_ok.vigor_remaining, 0);
        assert!(!rover_ok.over_budget);
        assert_eq!(rover_ok.assigned_slots, vec!["hazard_f1", "hazard_f2"]);

        // Over budget: rover_havoc (5) + rover_aero (5) + rover_spectro (4) = 14/10 Vigor!
        let over_plan = ToaVigorPlan {
            include_extended_hazard: false,
            assignments: vec![
                assignment("resonant_f4", None, &["rover_spectro", "zhezhi", "baizhi"]),
                assignment("hazard_f1", None, &["rover_havoc", "sanhua", "verina"]),
                assignment("hazard_f2", None, &["cartethyia", "ciaccona", "rover_aero"]),
            ],
        };
        let slot_resistances = HashMap::from([("hazard_f1".to_string(), vec![Element::Havoc])]);
        let over_eval = evaluate_toa_vigor_plan(&over_plan, &elements, &slot_resistances);

        assert!(!over_eval.is_valid);
        assert_eq!(over_eval.over_budget_resonators, vec!["rover".to_string()]);
        let rover = over_eval
            .resonator_usage
            .iter()
            .find(|u| u.resonator_id == "rover")
            .expect("over-budget rover entry");
        assert_eq!(rover.vigor_used, 14);
        assert_eq!(rover.vigor_remaining, -4);
        assert!(rover.over_budget);
        assert_eq!(
            rover.assigned_slots,
            vec!["resonant_f4", "hazard_f1", "hazard_f2"]
        );
        // Elemental resistance warning still points to the specific deployed Rover element.
        assert!(over_eval.resistance_conflicts.iter().any(|c| {
            c.slot_id == "hazard_f1"
                && c.resonator_id == "rover_havoc"
                && c.element == Element::Havoc
        }));
    }
}
