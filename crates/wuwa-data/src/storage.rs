//! Local SQLite persistence repository with embedded versioned migrations.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use wuwa_domain::echo::{Echo, EchoCost, MainStatKind, SubstatRoll};
use wuwa_domain::error::DomainError;

use crate::error::DataError;

struct Migration {
    version: i64,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        sql: include_str!("../migrations/0001_init.sql"),
    },
    Migration {
        version: 2,
        sql: include_str!("../migrations/0002_app_settings.sql"),
    },
    Migration {
        version: 3,
        sql: include_str!("../migrations/0003_weapon_level.sql"),
    },
    Migration {
        version: 4,
        sql: include_str!("../migrations/0004_forte_skills.sql"),
    },
    Migration {
        version: 5,
        sql: include_str!("../migrations/0005_echo_quantity.sql"),
    },
];

const ECHO_MAIN_STAT_PATH: &str = "<sqlite:echoes.main_stat_kind_json>";
const ECHO_SUBSTATS_PATH: &str = "<sqlite:echoes.substats_json>";
const FORTE_LEVELS_PATH: &str = "<sqlite:resonator_builds.forte_levels_json>";
const TEAM_MEMBERS_PATH: &str = "<sqlite:teams.member_ids_json>";
const COMBAT_EVENTS_PATH: &str = "<sqlite:combat_runs.events_json>";
const UPSERT_ECHO_SQL: &str = "INSERT INTO echoes (
                id, name, cost, sonata_set, main_stat_kind_json,
                main_stat_value, substats_json, locked_by_resonator, quantity, updated_at
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
            )
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                cost = excluded.cost,
                sonata_set = excluded.sonata_set,
                main_stat_kind_json = excluded.main_stat_kind_json,
                main_stat_value = excluded.main_stat_value,
                substats_json = excluded.substats_json,
                locked_by_resonator = excluded.locked_by_resonator,
                quantity = excluded.quantity,
                updated_at = excluded.updated_at";

const fn default_weapon_level() -> u8 {
    90
}

const fn default_forte_levels() -> [u8; 5] {
    [1, 1, 1, 1, 1]
}

/// Saved Resonator build configuration persisted in SQLite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedResonatorBuild {
    /// Unique build identifier.
    pub id: String,
    /// Referenced static Resonator identifier (e.g., `"jinhsi"`).
    pub resonator_id: String,
    /// Resonator level (`1..=120`).
    pub level: u8,
    /// Resonance Chain sequence node (`0..=6`).
    pub sequence_node: u8,
    /// Optional equipped Weapon identifier.
    pub weapon_id: Option<String>,
    /// Equipped Weapon level (`1..=90`, defaults to `90`).
    #[serde(default = "default_weapon_level")]
    pub weapon_level: u8,
    /// Weapon Syntonization rank (`1..=5` when equipped, or `0..=5` if unequipped).
    pub weapon_rank: u8,
    /// Forte 5 skill levels (`1..=10`) in order:
    /// `[Normal Attack, Resonance Skill, Forte Circuit, Resonance Liberation, Intro Skill]`.
    #[serde(default = "default_forte_levels")]
    pub forte_levels: [u8; 5],
    /// Count of unlocked Forte bonus/inherent nodes (`0..=10`).
    #[serde(default)]
    pub forte_bonus_nodes_unlocked: u8,
    /// ISO-8601 UTC timestamp of the last update (if empty on upsert, filled by SQLite UTC clock).
    pub updated_at: String,
}

/// Saved 1-to-3 member team preset persisted in SQLite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedTeam {
    /// Unique team identifier.
    pub id: String,
    /// Human-readable team name.
    pub name: String,
    /// Ordered list of 1..=3 Resonator or build identifiers in the team.
    pub member_ids: Vec<String>,
    /// Target full team rotation duration in seconds (`> 0.0`).
    pub target_rotation_secs: f64,
    /// ISO-8601 UTC timestamp of the last update (if empty on upsert, filled by SQLite UTC clock).
    pub updated_at: String,
}

/// Recorded combat run telemetry summary persisted in SQLite.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CombatRunRecord {
    /// Unique combat run identifier.
    pub id: String,
    /// Game mode label (e.g., `"tower_of_adversity"`, `"whimpering_wastes"`).
    pub mode: String,
    /// Optional static floor identifier (e.g., `"toa_v1_hazard_f1"`).
    pub floor_id: Option<String>,
    /// Optional team preset identifier.
    pub team_id: Option<String>,
    /// Observed combat duration in seconds (`> 0.0`).
    pub duration_secs: f64,
    /// Boss HP remaining percentage (`0.0..=100.0`).
    pub boss_hp_remaining_pct: f64,
    /// Observed sustained DPS across the run (`>= 0.0`).
    pub observed_dps: f64,
    /// Optional theoretical rotation DPS from the simulation engine (`>= 0.0`).
    pub theoretical_dps: Option<f64>,
    /// Optional target required DPS for 3-star clear (`>= 0.0`).
    pub required_dps: Option<f64>,
    /// Timeline combat events serialized into `events_json`.
    pub events: Vec<serde_json::Value>,
    /// Optional user-edited note extracted from `events_json`.
    #[serde(default)]
    pub note: Option<String>,
    /// ISO-8601 UTC timestamp when the run was recorded (if empty on insert, filled by SQLite UTC clock).
    pub created_at: String,
}

/// Local SQLite repository for Resonator builds, Echo inventory, team presets, and combat runs.
#[derive(Debug)]
pub struct SqliteRepository {
    conn: Connection,
}

impl SqliteRepository {
    /// Opens or creates a file-backed SQLite repository, enables foreign keys, and runs migrations.
    pub fn open(path: &Path) -> Result<Self, DataError> {
        let conn = Connection::open(path)?;
        Self::initialize(conn)
    }

    /// Opens an in-memory SQLite repository, enables foreign keys, and runs migrations.
    pub fn open_in_memory() -> Result<Self, DataError> {
        let conn = Connection::open_in_memory()?;
        Self::initialize(conn)
    }

    fn initialize(conn: Connection) -> Result<Self, DataError> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )?;
        // Enable Write-Ahead Logging on file-backed SQLite databases; `:memory:` returns "memory".
        let _ = conn.query_row("PRAGMA journal_mode = WAL;", [], |row| {
            row.get::<_, String>(0)
        });
        let mut repo = Self { conn };
        repo.apply_migrations()?;
        Ok(repo)
    }

    /// Applies any pending embedded SQL migrations idempotently inside a transaction.
    pub fn apply_migrations(&mut self) -> Result<(), DataError> {
        let tx = self.conn.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL
            );",
        )?;

        for migration in MIGRATIONS {
            let already_applied: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
                [migration.version],
                |row| row.get(0),
            )?;

            if !already_applied {
                tx.execute_batch(migration.sql)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, applied_at)
                     VALUES (?1, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))",
                    [migration.version],
                )?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    /// Returns the highest applied migration version (`0` if none applied).
    pub fn schema_version(&self) -> Result<i64, DataError> {
        let version: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        Ok(version)
    }

    /// Returns all applied migration versions in ascending order.
    pub fn applied_migrations(&self) -> Result<Vec<i64>, DataError> {
        let mut stmt = self
            .conn
            .prepare("SELECT version FROM schema_migrations ORDER BY version ASC")?;
        let rows = stmt.query_map([], |row| row.get::<_, i64>(0))?;
        let mut versions = Vec::new();
        for row in rows {
            versions.push(row?);
        }
        Ok(versions)
    }

    /// Validates and inserts or updates an [`Echo`] in local inventory storage.
    pub fn upsert_echo(&self, echo: &Echo) -> Result<(), DataError> {
        let (main_stat_kind_json, substats_json) = prepare_echo_for_upsert(echo)?;

        self.conn.execute(
            UPSERT_ECHO_SQL,
            params![
                echo.id,
                echo.name,
                i64::from(echo.cost.cost_value()),
                echo.sonata_set,
                main_stat_kind_json,
                echo.main_stat_value,
                substats_json,
                echo.locked_by_resonator,
                i64::from(echo.quantity.max(1)),
            ],
        )?;
        Ok(())
    }

    /// Validates all [`Echo`] items upfront and inserts or updates them atomically in one SQLite transaction.
    pub fn upsert_echoes_batch(&mut self, echoes: &[Echo]) -> Result<(), DataError> {
        let mut prepared = Vec::with_capacity(echoes.len());
        for echo in echoes {
            prepared.push((echo, prepare_echo_for_upsert(echo)?));
        }

        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(UPSERT_ECHO_SQL)?;
            for (echo, (main_stat_kind_json, substats_json)) in &prepared {
                stmt.execute(params![
                    echo.id,
                    echo.name,
                    i64::from(echo.cost.cost_value()),
                    echo.sonata_set,
                    main_stat_kind_json,
                    echo.main_stat_value,
                    substats_json,
                    echo.locked_by_resonator,
                    i64::from(echo.quantity.max(1)),
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Lists all stored Echoes ordered deterministically by ID.
    pub fn list_echoes(&self) -> Result<Vec<Echo>, DataError> {
        type RawEchoRow = (
            String,
            String,
            i64,
            String,
            String,
            f64,
            String,
            Option<String>,
            i64,
        );

        let mut stmt = self.conn.prepare(
            "SELECT id, name, cost, sonata_set, main_stat_kind_json,
                    main_stat_value, substats_json, locked_by_resonator, quantity
             FROM echoes
             ORDER BY id ASC",
        )?;
        let raw_rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, i64>(8)?,
            ))
        })?;

        let mut echoes = Vec::new();
        for raw_row in raw_rows {
            let (
                id,
                name,
                cost_raw,
                sonata_set,
                main_stat_kind_json,
                main_stat_value,
                substats_json,
                locked_by_resonator,
                quantity_raw,
            ): RawEchoRow = raw_row?;

            let cost = echo_cost_from_i64(cost_raw)?;
            let quantity = u32::try_from(quantity_raw).unwrap_or(1).max(1);
            let main_stat_kind: MainStatKind =
                serde_json::from_str(&main_stat_kind_json).map_err(|source| DataError::Json {
                    path: PathBuf::from(ECHO_MAIN_STAT_PATH),
                    source,
                })?;
            let substats: Vec<SubstatRoll> =
                serde_json::from_str(&substats_json).map_err(|source| DataError::Json {
                    path: PathBuf::from(ECHO_SUBSTATS_PATH),
                    source,
                })?;

            echoes.push(Echo {
                id,
                name,
                cost,
                sonata_set,
                main_stat_kind,
                main_stat_value,
                substats,
                locked_by_resonator,
                quantity,
            });
        }
        Ok(echoes)
    }

    /// Deletes an Echo by ID. Returns `true` if a row was deleted, `false` otherwise.
    pub fn delete_echo(&self, id: &str) -> Result<bool, DataError> {
        let affected = self
            .conn
            .execute("DELETE FROM echoes WHERE id = ?1", [id])?;
        Ok(affected > 0)
    }

    /// Atomically equips `echo_ids` onto `resonator_id` inside one SQLite transaction.
    ///
    /// Clears `locked_by_resonator` on any Echoes previously locked by `resonator_id`
    /// (case-insensitively), verifies all `echo_ids` exist and are unique, and locks them to
    /// `resonator_id`. Returns the number of equipped Echoes.
    pub fn equip_echo_loadout(
        &mut self,
        resonator_id: &str,
        echo_ids: &[String],
    ) -> Result<usize, DataError> {
        let trimmed_resonator = resonator_id.trim();
        validate_non_empty("equip_echo_loadout", "resonator_id", trimmed_resonator)?;

        let mut seen = HashSet::with_capacity(echo_ids.len());
        for id in echo_ids {
            validate_non_empty("equip_echo_loadout", "echo_id", id)?;
            if !seen.insert(id.as_str()) {
                return Err(DataError::Validation(format!(
                    "equip_echo_loadout contains duplicate echo_id '{id}'"
                )));
            }
        }

        let tx = self.conn.transaction()?;
        for id in echo_ids {
            let exists: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM echoes WHERE id = ?1)",
                [id],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(DataError::NotFound {
                    entity: "echo",
                    id: id.clone(),
                });
            }
        }

        tx.execute(
            "UPDATE echoes
             SET locked_by_resonator = NULL,
                 updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
             WHERE lower(locked_by_resonator) = lower(?1)",
            [trimmed_resonator],
        )?;

        {
            let mut stmt = tx.prepare(
                "UPDATE echoes
                 SET locked_by_resonator = ?1,
                     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                 WHERE id = ?2",
            )?;
            for id in echo_ids {
                stmt.execute(params![trimmed_resonator, id])?;
            }
        }

        tx.commit()?;
        Ok(echo_ids.len())
    }

    /// Atomically equips conflict-free Echo loadouts across multiple team members inside ONE SQLite
    /// transaction.
    ///
    /// Validates non-empty `assignments`, non-empty unique `resonator_id`s (case-insensitive),
    /// strict zero-duplicate `echo_id` across ALL participating members (`DataError::Validation`),
    /// and verifies every `echo_id` exists in `echoes` (`DataError::NotFound`). Clears previous
    /// `locked_by_resonator` locks for all participating Resonators, then locks each assigned Echo
    /// to its target Resonator and returns the total number of equipped Echoes.
    pub fn equip_team_echo_loadouts(
        &mut self,
        assignments: &[(String, Vec<String>)],
    ) -> Result<usize, DataError> {
        if assignments.is_empty() {
            return Err(DataError::Validation(
                "equip_team_echo_loadouts requires at least one member assignment".to_string(),
            ));
        }

        let mut seen_resonators: HashSet<String> = HashSet::with_capacity(assignments.len());
        let mut seen_echo_ids: HashSet<&str> = HashSet::new();

        for (resonator_id, echo_ids) in assignments {
            let trimmed_resonator = resonator_id.trim();
            validate_non_empty(
                "equip_team_echo_loadouts",
                "resonator_id",
                trimmed_resonator,
            )?;
            let normalized_resonator = trimmed_resonator.to_ascii_lowercase();
            if !seen_resonators.insert(normalized_resonator) {
                return Err(DataError::Validation(format!(
                    "equip_team_echo_loadouts contains duplicate resonator_id '{trimmed_resonator}'"
                )));
            }

            for id in echo_ids {
                validate_non_empty("equip_team_echo_loadouts", "echo_id", id)?;
                if !seen_echo_ids.insert(id.as_str()) {
                    return Err(DataError::Validation(format!(
                        "equip_team_echo_loadouts contains duplicate echo_id '{id}' across team members"
                    )));
                }
            }
        }

        let tx = self.conn.transaction()?;

        for (_, echo_ids) in assignments {
            for id in echo_ids {
                let exists: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM echoes WHERE id = ?1)",
                    [id],
                    |row| row.get(0),
                )?;
                if !exists {
                    return Err(DataError::NotFound {
                        entity: "echo",
                        id: id.clone(),
                    });
                }
            }
        }

        {
            let mut clear_stmt = tx.prepare(
                "UPDATE echoes
                 SET locked_by_resonator = NULL,
                     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                 WHERE lower(locked_by_resonator) = lower(?1)",
            )?;
            for (resonator_id, _) in assignments {
                clear_stmt.execute([resonator_id.trim()])?;
            }
        }

        let mut total_equipped = 0usize;
        {
            let mut lock_stmt = tx.prepare(
                "UPDATE echoes
                 SET locked_by_resonator = ?1,
                     updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
                 WHERE id = ?2",
            )?;
            for (resonator_id, echo_ids) in assignments {
                let trimmed_resonator = resonator_id.trim();
                for id in echo_ids {
                    lock_stmt.execute(params![trimmed_resonator, id])?;
                    total_equipped += 1;
                }
            }
        }

        tx.commit()?;
        Ok(total_equipped)
    }

    /// Validates and inserts or updates a [`SavedResonatorBuild`].
    pub fn upsert_resonator_build(&self, build: &SavedResonatorBuild) -> Result<(), DataError> {
        validate_resonator_build(build)?;

        let forte_levels_json =
            serde_json::to_string(&build.forte_levels).map_err(|source| DataError::Json {
                path: PathBuf::from(FORTE_LEVELS_PATH),
                source,
            })?;

        self.conn.execute(
            "INSERT INTO resonator_builds (
                id, resonator_id, level, sequence_node, weapon_id, weapon_level, weapon_rank,
                forte_levels_json, forte_bonus_nodes_unlocked, updated_at
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                COALESCE(NULLIF(?10, ''), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
            )
            ON CONFLICT(id) DO UPDATE SET
                resonator_id = excluded.resonator_id,
                level = excluded.level,
                sequence_node = excluded.sequence_node,
                weapon_id = excluded.weapon_id,
                weapon_level = excluded.weapon_level,
                weapon_rank = excluded.weapon_rank,
                forte_levels_json = excluded.forte_levels_json,
                forte_bonus_nodes_unlocked = excluded.forte_bonus_nodes_unlocked,
                updated_at = excluded.updated_at",
            params![
                build.id,
                build.resonator_id,
                i64::from(build.level),
                i64::from(build.sequence_node),
                build.weapon_id,
                i64::from(build.weapon_level),
                i64::from(build.weapon_rank),
                forte_levels_json,
                i64::from(build.forte_bonus_nodes_unlocked),
                build.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Lists all saved Resonator builds ordered deterministically by ID.
    pub fn list_resonator_builds(&self) -> Result<Vec<SavedResonatorBuild>, DataError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, resonator_id, level, sequence_node, weapon_id, weapon_level, weapon_rank,
                    forte_levels_json, forte_bonus_nodes_unlocked, updated_at
             FROM resonator_builds
             ORDER BY id ASC",
        )?;
        let raw_rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, i64>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;

        let mut builds = Vec::new();
        for raw_row in raw_rows {
            let (
                id,
                resonator_id,
                level_raw,
                seq_raw,
                weapon_id,
                weapon_level_raw,
                rank_raw,
                forte_levels_json,
                forte_bonus_raw,
                updated_at,
            ) = raw_row?;
            let forte_levels: [u8; 5] =
                serde_json::from_str(&forte_levels_json).map_err(|source| DataError::Json {
                    path: PathBuf::from(FORTE_LEVELS_PATH),
                    source,
                })?;
            builds.push(SavedResonatorBuild {
                id,
                resonator_id,
                level: i64_to_u8("resonator_builds.level", level_raw)?,
                sequence_node: i64_to_u8("resonator_builds.sequence_node", seq_raw)?,
                weapon_id,
                weapon_level: i64_to_u8("resonator_builds.weapon_level", weapon_level_raw)?,
                weapon_rank: i64_to_u8("resonator_builds.weapon_rank", rank_raw)?,
                forte_levels,
                forte_bonus_nodes_unlocked: i64_to_u8(
                    "resonator_builds.forte_bonus_nodes_unlocked",
                    forte_bonus_raw,
                )?,
                updated_at,
            });
        }
        Ok(builds)
    }

    /// Deletes a saved Resonator build by ID. Returns `true` if a row was deleted, `false` otherwise.
    pub fn delete_resonator_build(&self, id: &str) -> Result<bool, DataError> {
        let affected = self
            .conn
            .execute("DELETE FROM resonator_builds WHERE id = ?1", [id])?;
        Ok(affected > 0)
    }

    /// Validates and inserts or updates a [`SavedTeam`].
    pub fn upsert_team(&self, team: &SavedTeam) -> Result<(), DataError> {
        validate_team(team)?;

        let member_ids_json =
            serde_json::to_string(&team.member_ids).map_err(|source| DataError::Json {
                path: PathBuf::from(TEAM_MEMBERS_PATH),
                source,
            })?;

        self.conn.execute(
            "INSERT INTO teams (
                id, name, member_ids_json, target_rotation_secs, updated_at
            ) VALUES (
                ?1, ?2, ?3, ?4,
                COALESCE(NULLIF(?5, ''), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
            )
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                member_ids_json = excluded.member_ids_json,
                target_rotation_secs = excluded.target_rotation_secs,
                updated_at = excluded.updated_at",
            params![
                team.id,
                team.name,
                member_ids_json,
                team.target_rotation_secs,
                team.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Lists all saved teams ordered deterministically by ID.
    pub fn list_teams(&self) -> Result<Vec<SavedTeam>, DataError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, member_ids_json, target_rotation_secs, updated_at
             FROM teams
             ORDER BY id ASC",
        )?;
        let raw_rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;

        let mut teams = Vec::new();
        for raw_row in raw_rows {
            let (id, name, member_ids_json, target_rotation_secs, updated_at) = raw_row?;
            let member_ids: Vec<String> =
                serde_json::from_str(&member_ids_json).map_err(|source| DataError::Json {
                    path: PathBuf::from(TEAM_MEMBERS_PATH),
                    source,
                })?;
            teams.push(SavedTeam {
                id,
                name,
                member_ids,
                target_rotation_secs,
                updated_at,
            });
        }
        Ok(teams)
    }

    /// Deletes a saved team preset by ID. Returns `true` if a row was deleted, `false` otherwise.
    pub fn delete_team(&self, id: &str) -> Result<bool, DataError> {
        let affected = self.conn.execute("DELETE FROM teams WHERE id = ?1", [id])?;
        Ok(affected > 0)
    }

    /// Validates and inserts a new [`CombatRunRecord`], persisting any supplied `run.note`
    /// inside `events_json` so notes passed at insert time are never dropped.
    pub fn insert_combat_run(&self, run: &CombatRunRecord) -> Result<(), DataError> {
        validate_combat_run(run)?;

        let mut events = run.events.clone();
        if let Some(ref raw_note) = run.note {
            let trimmed = raw_note.trim();
            if !trimmed.is_empty() {
                apply_note_to_events(&mut events, Some(trimmed.to_string()));
            }
        }

        let events_json = serde_json::to_string(&events).map_err(|source| DataError::Json {
            path: PathBuf::from(COMBAT_EVENTS_PATH),
            source,
        })?;

        self.conn.execute(
            "INSERT INTO combat_runs (
                id, mode, floor_id, team_id, duration_secs, boss_hp_remaining_pct,
                observed_dps, theoretical_dps, required_dps, events_json, created_at
            ) VALUES (
                ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                COALESCE(NULLIF(?11, ''), strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
            )",
            params![
                run.id,
                run.mode,
                run.floor_id,
                run.team_id,
                run.duration_secs,
                run.boss_hp_remaining_pct,
                run.observed_dps,
                run.theoretical_dps,
                run.required_dps,
                events_json,
                run.created_at,
            ],
        )?;
        Ok(())
    }

    /// Lists up to `limit` combat runs ordered newest-first (`created_at DESC, rowid DESC`).
    pub fn list_combat_runs(&self, limit: usize) -> Result<Vec<CombatRunRecord>, DataError> {
        let limit_i64 = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self.conn.prepare(
            "SELECT id, mode, floor_id, team_id, duration_secs, boss_hp_remaining_pct,
                    observed_dps, theoretical_dps, required_dps, events_json, created_at
             FROM combat_runs
             ORDER BY created_at DESC, rowid DESC
             LIMIT ?1",
        )?;
        let raw_rows = stmt.query_map([limit_i64], extract_raw_combat_run_row)?;

        let mut runs = Vec::new();
        for raw_row in raw_rows {
            runs.push(parse_combat_run_row(raw_row?)?);
        }
        Ok(runs)
    }

    /// Fetches a single [`CombatRunRecord`] by ID, returning `Ok(None)` if not found.
    pub fn get_combat_run(&self, id: &str) -> Result<Option<CombatRunRecord>, DataError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, mode, floor_id, team_id, duration_secs, boss_hp_remaining_pct,
                    observed_dps, theoretical_dps, required_dps, events_json, created_at
             FROM combat_runs
             WHERE id = ?1",
        )?;
        let mut rows = stmt.query([id])?;
        if let Some(row) = rows.next()? {
            let raw = extract_raw_combat_run_row(row)?;
            Ok(Some(parse_combat_run_row(raw)?))
        } else {
            Ok(None)
        }
    }

    /// Deletes a combat run by ID. Returns `true` if a row was deleted, `false` otherwise.
    pub fn delete_combat_run(&self, id: &str) -> Result<bool, DataError> {
        let affected = self
            .conn
            .execute("DELETE FROM combat_runs WHERE id = ?1", [id])?;
        Ok(affected > 0)
    }

    /// Updates (or clears when empty/whitespace) the user note stored inside `events_json`
    /// for a persisted combat run atomically inside a `BEGIN IMMEDIATE` SQLite transaction.
    ///
    /// Returns `Ok(true)` if the run existed and was updated, or `Ok(false)` if not found.
    pub fn update_combat_run_note(&self, id: &str, note: &str) -> Result<bool, DataError> {
        let trimmed_id = id.trim();
        if trimmed_id.is_empty() {
            return Ok(false);
        }

        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let events_json: String = {
            let mut stmt = tx.prepare("SELECT events_json FROM combat_runs WHERE id = ?1")?;
            let mut rows = stmt.query([trimmed_id])?;
            let Some(row) = rows.next()? else {
                return Ok(false);
            };
            row.get(0)?
        };

        let mut events: Vec<serde_json::Value> =
            serde_json::from_str(&events_json).map_err(|source| DataError::Json {
                path: PathBuf::from(COMBAT_EVENTS_PATH),
                source,
            })?;

        let normalized_note = {
            let trimmed = note.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        };

        apply_note_to_events(&mut events, normalized_note);

        let updated_json = serde_json::to_string(&events).map_err(|source| DataError::Json {
            path: PathBuf::from(COMBAT_EVENTS_PATH),
            source,
        })?;

        let affected = tx.execute(
            "UPDATE combat_runs SET events_json = ?1 WHERE id = ?2",
            params![updated_json, trimmed_id],
        )?;
        tx.commit()?;
        Ok(affected > 0)
    }

    /// Reads a persisted application setting by key, returning `Ok(None)` if not present.
    pub fn get_setting(&self, key: &str) -> Result<Option<String>, DataError> {
        validate_non_empty("app_setting", "key", key)?;
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM app_settings WHERE key = ?1")?;
        let mut rows = stmt.query([key])?;
        if let Some(row) = rows.next()? {
            let value: String = row.get(0)?;
            Ok(Some(value))
        } else {
            Ok(None)
        }
    }

    /// Persists or updates an application setting key-value pair.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), DataError> {
        validate_non_empty("app_setting", "key", key)?;
        self.conn.execute(
            "INSERT INTO app_settings (key, value, updated_at)
             VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
             ON CONFLICT(key) DO UPDATE SET
                 value = excluded.value,
                 updated_at = excluded.updated_at",
            params![key, value],
        )?;
        Ok(())
    }

    /// Deletes an application setting by key, returning `true` if a row was removed.
    pub fn delete_setting(&self, key: &str) -> Result<bool, DataError> {
        validate_non_empty("app_setting", "key", key)?;
        let affected = self
            .conn
            .execute("DELETE FROM app_settings WHERE key = ?1", [key])?;
        Ok(affected > 0)
    }
}

type RawCombatRunRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    f64,
    f64,
    f64,
    Option<f64>,
    Option<f64>,
    String,
    String,
);

fn extract_raw_combat_run_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawCombatRunRow> {
    Ok((
        row.get::<_, String>(0)?,
        row.get::<_, String>(1)?,
        row.get::<_, Option<String>>(2)?,
        row.get::<_, Option<String>>(3)?,
        row.get::<_, f64>(4)?,
        row.get::<_, f64>(5)?,
        row.get::<_, f64>(6)?,
        row.get::<_, Option<f64>>(7)?,
        row.get::<_, Option<f64>>(8)?,
        row.get::<_, String>(9)?,
        row.get::<_, String>(10)?,
    ))
}

fn extract_non_empty_note(value: Option<&serde_json::Value>) -> Option<String> {
    value
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn extract_note_from_events(events: &[serde_json::Value]) -> Option<String> {
    if let Some(obj) = events.first().and_then(serde_json::Value::as_object) {
        if obj.get("kind").and_then(serde_json::Value::as_str) == Some("diagnostic_report_v1") {
            if let Some(note) = obj
                .get("report")
                .and_then(serde_json::Value::as_object)
                .and_then(|report| extract_non_empty_note(report.get("note")))
            {
                return Some(note);
            }
        }
        if let Some(note) = extract_non_empty_note(obj.get("note")) {
            return Some(note);
        }
    }

    for entry in events {
        if let Some(obj) = entry.as_object() {
            if obj.get("kind").and_then(serde_json::Value::as_str) == Some("run_note") {
                if let Some(note) = extract_non_empty_note(obj.get("note")) {
                    return Some(note);
                }
            }
        }
    }

    None
}

fn apply_note_to_events(events: &mut Vec<serde_json::Value>, note: Option<String>) {
    if let Some(obj) = events
        .first_mut()
        .and_then(serde_json::Value::as_object_mut)
    {
        let kind = obj
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);

        if kind.as_deref() == Some("diagnostic_report_v1") {
            let _ = obj.remove("note");
            if let Some(report_obj) = obj
                .get_mut("report")
                .and_then(serde_json::Value::as_object_mut)
            {
                match note {
                    Some(text) => {
                        let _ =
                            report_obj.insert("note".to_string(), serde_json::Value::String(text));
                    }
                    None => {
                        let _ = report_obj.remove("note");
                    }
                }
                return;
            }
        } else if kind.as_deref() == Some("run_note") {
            match note {
                Some(text) => {
                    let _ = obj.insert("note".to_string(), serde_json::Value::String(text));
                }
                None => {
                    let _ = events.remove(0);
                }
            }
            return;
        } else {
            match note {
                Some(text) => {
                    let _ = obj.insert("note".to_string(), serde_json::Value::String(text));
                }
                None => {
                    let _ = obj.remove("note");
                }
            }
            return;
        }
    }

    events.retain(|entry| {
        entry
            .as_object()
            .and_then(|obj| obj.get("kind"))
            .and_then(serde_json::Value::as_str)
            != Some("run_note")
    });
    if let Some(text) = note {
        events.push(serde_json::json!({
            "kind": "run_note",
            "note": text,
        }));
    }
}

fn parse_combat_run_row(raw: RawCombatRunRow) -> Result<CombatRunRecord, DataError> {
    let (
        id,
        mode,
        floor_id,
        team_id,
        duration_secs,
        boss_hp_remaining_pct,
        observed_dps,
        theoretical_dps,
        required_dps,
        events_json,
        created_at,
    ) = raw;

    let events: Vec<serde_json::Value> =
        serde_json::from_str(&events_json).map_err(|source| DataError::Json {
            path: PathBuf::from(COMBAT_EVENTS_PATH),
            source,
        })?;
    let note = extract_note_from_events(&events);

    Ok(CombatRunRecord {
        id,
        mode,
        floor_id,
        team_id,
        duration_secs,
        boss_hp_remaining_pct,
        observed_dps,
        theoretical_dps,
        required_dps,
        events,
        note,
        created_at,
    })
}

/// Validates an [`Echo`] before persisting it to SQLite.
pub fn validate_echo(echo: &Echo) -> Result<(), DataError> {
    echo.validate()?;
    validate_non_empty("echo", "id", &echo.id)?;
    validate_non_empty("echo", "name", &echo.name)?;
    validate_non_empty("echo", "sonata_set", &echo.sonata_set)?;
    if let Some(ref locked_by) = echo.locked_by_resonator {
        validate_non_empty("echo", "locked_by_resonator", locked_by)?;
    }
    Ok(())
}

fn prepare_echo_for_upsert(echo: &Echo) -> Result<(String, String), DataError> {
    validate_echo(echo)?;

    let main_stat_kind_json =
        serde_json::to_string(&echo.main_stat_kind).map_err(|source| DataError::Json {
            path: PathBuf::from(ECHO_MAIN_STAT_PATH),
            source,
        })?;
    let substats_json =
        serde_json::to_string(&echo.substats).map_err(|source| DataError::Json {
            path: PathBuf::from(ECHO_SUBSTATS_PATH),
            source,
        })?;
    Ok((main_stat_kind_json, substats_json))
}

fn echo_cost_from_i64(cost: i64) -> Result<EchoCost, DataError> {
    match cost {
        4 => Ok(EchoCost::Cost4),
        3 => Ok(EchoCost::Cost3),
        1 => Ok(EchoCost::Cost1),
        other => Err(DataError::Validation(format!(
            "invalid echo cost stored in database: {other}"
        ))),
    }
}

fn i64_to_u8(field: &str, value: i64) -> Result<u8, DataError> {
    u8::try_from(value)
        .map_err(|_| DataError::Validation(format!("{field} out of u8 range: {value}")))
}

fn validate_non_empty(entity: &str, field: &str, value: &str) -> Result<(), DataError> {
    if value.trim().is_empty() {
        return Err(DataError::Validation(format!(
            "{entity}.{field} must not be empty"
        )));
    }
    Ok(())
}

/// Validates a [`SavedResonatorBuild`] before persisting it to SQLite.
pub fn validate_resonator_build(build: &SavedResonatorBuild) -> Result<(), DataError> {
    validate_non_empty("resonator_build", "id", &build.id)?;
    validate_non_empty("resonator_build", "resonator_id", &build.resonator_id)?;
    if !(1..=120).contains(&build.level) {
        return Err(DataError::Domain(DomainError::InvalidLevel(build.level)));
    }
    if build.sequence_node > 6 {
        return Err(DataError::Validation(format!(
            "resonator_build.sequence_node must be in 0..=6 (got {})",
            build.sequence_node
        )));
    }
    if !(1..=90).contains(&build.weapon_level) {
        return Err(DataError::Validation(format!(
            "resonator_build.weapon_level must be in 1..=90 (got {})",
            build.weapon_level
        )));
    }
    if let Some(ref weapon_id) = build.weapon_id {
        validate_non_empty("resonator_build", "weapon_id", weapon_id)?;
        if !(1..=5).contains(&build.weapon_rank) {
            return Err(DataError::Validation(format!(
                "resonator_build.weapon_rank must be in 1..=5 when weapon_id is set (got {})",
                build.weapon_rank
            )));
        }
    } else if build.weapon_rank > 5 {
        return Err(DataError::Validation(format!(
            "resonator_build.weapon_rank must be in 0..=5 (got {})",
            build.weapon_rank
        )));
    }
    for (idx, &lv) in build.forte_levels.iter().enumerate() {
        if !(1..=10).contains(&lv) {
            return Err(DataError::Validation(format!(
                "resonator_build.forte_levels[{idx}] must be in 1..=10 (got {lv})"
            )));
        }
    }
    if build.forte_bonus_nodes_unlocked > 10 {
        return Err(DataError::Validation(format!(
            "resonator_build.forte_bonus_nodes_unlocked must be in 0..=10 (got {})",
            build.forte_bonus_nodes_unlocked
        )));
    }
    Ok(())
}

/// Validates a [`SavedTeam`] before persisting it to SQLite.
pub fn validate_team(team: &SavedTeam) -> Result<(), DataError> {
    validate_non_empty("team", "id", &team.id)?;
    validate_non_empty("team", "name", &team.name)?;
    if team.member_ids.is_empty() || team.member_ids.len() > 3 {
        return Err(DataError::Validation(format!(
            "team '{}' must contain 1..=3 members (got {})",
            team.id,
            team.member_ids.len()
        )));
    }
    let mut seen = HashSet::with_capacity(team.member_ids.len());
    for member_id in &team.member_ids {
        validate_non_empty("team", "member_id", member_id)?;
        if !seen.insert(member_id.as_str()) {
            return Err(DataError::Validation(format!(
                "team '{}' contains duplicate member_id '{member_id}'",
                team.id
            )));
        }
    }
    if !team.target_rotation_secs.is_finite() || team.target_rotation_secs <= 0.0 {
        return Err(DataError::Validation(format!(
            "team.target_rotation_secs must be finite and > 0.0 (got {})",
            team.target_rotation_secs
        )));
    }
    Ok(())
}

fn validate_combat_run(run: &CombatRunRecord) -> Result<(), DataError> {
    validate_non_empty("combat_run", "id", &run.id)?;
    validate_non_empty("combat_run", "mode", &run.mode)?;
    if let Some(ref floor_id) = run.floor_id {
        validate_non_empty("combat_run", "floor_id", floor_id)?;
    }
    if let Some(ref team_id) = run.team_id {
        validate_non_empty("combat_run", "team_id", team_id)?;
    }
    if !run.duration_secs.is_finite() || run.duration_secs <= 0.0 {
        return Err(DataError::Validation(format!(
            "combat_run.duration_secs must be finite and > 0.0 (got {})",
            run.duration_secs
        )));
    }
    if !run.boss_hp_remaining_pct.is_finite() || !(0.0..=100.0).contains(&run.boss_hp_remaining_pct)
    {
        return Err(DataError::Validation(format!(
            "combat_run.boss_hp_remaining_pct must be finite and in 0.0..=100.0 (got {})",
            run.boss_hp_remaining_pct
        )));
    }
    if !run.observed_dps.is_finite() || run.observed_dps < 0.0 {
        return Err(DataError::Validation(format!(
            "combat_run.observed_dps must be finite and >= 0.0 (got {})",
            run.observed_dps
        )));
    }
    if let Some(theoretical) = run.theoretical_dps {
        if !theoretical.is_finite() || theoretical < 0.0 {
            return Err(DataError::Validation(format!(
                "combat_run.theoretical_dps must be finite and >= 0.0 (got {theoretical})"
            )));
        }
    }
    if let Some(required) = run.required_dps {
        if !required.is_finite() || required < 0.0 {
            return Err(DataError::Validation(format!(
                "combat_run.required_dps must be finite and >= 0.0 (got {required})"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    use serde_json::json;
    use wuwa_domain::echo::SubstatKind;
    use wuwa_domain::model::Element;

    use super::*;

    static TEMP_DB_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn sample_echo(id: &str) -> Echo {
        Echo {
            id: id.to_string(),
            name: "Jue".to_string(),
            cost: EchoCost::Cost4,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::CritRate,
            main_stat_value: 0.22,
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.093,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.186,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.094,
                },
            ],
            locked_by_resonator: Some("jinhsi".to_string()),
            quantity: 1,
        }
    }

    #[test]
    fn applies_migrations_idempotently() {
        let mut repo = SqliteRepository::open_in_memory().expect("open in-memory db");
        assert_eq!(repo.schema_version().expect("schema version"), 5);
        assert_eq!(
            repo.applied_migrations().expect("migrations"),
            vec![1, 2, 3, 4, 5]
        );

        // Re-running migrations must succeed cleanly without duplicating migration rows.
        repo.apply_migrations()
            .expect("second migration pass must be idempotent");
        assert_eq!(repo.schema_version().expect("schema version"), 5);
        assert_eq!(
            repo.applied_migrations().expect("migrations"),
            vec![1, 2, 3, 4, 5]
        );

        // Verify file-backed open + reopen is also idempotent.
        let unique = TEMP_DB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let db_path = std::env::temp_dir().join(format!(
            "wuwa_data_migration_test_{}_{}.sqlite",
            std::process::id(),
            unique
        ));
        {
            let file_repo = SqliteRepository::open(&db_path).expect("open file db");
            assert_eq!(file_repo.schema_version().expect("file schema version"), 5);
        }
        {
            let reopened = SqliteRepository::open(&db_path).expect("reopen file db");
            assert_eq!(
                reopened.applied_migrations().expect("reopened"),
                vec![1, 2, 3, 4, 5]
            );
        }
        let _ = fs::remove_file(&db_path);
    }

    #[test]
    fn app_settings_roundtrip_and_validation() {
        let repo = SqliteRepository::open_in_memory().expect("open in-memory db");

        assert_eq!(
            repo.get_setting("overlay_pos_x").expect("missing key"),
            None
        );

        repo.set_setting("overlay_pos_x", "1280")
            .expect("insert setting");
        repo.set_setting("overlay_pos_y", "64")
            .expect("insert second setting");
        assert_eq!(
            repo.get_setting("overlay_pos_x").expect("read setting"),
            Some("1280".to_string())
        );
        assert_eq!(
            repo.get_setting("overlay_pos_y")
                .expect("read second setting"),
            Some("64".to_string())
        );

        // Overwrite existing key via UPSERT.
        repo.set_setting("overlay_pos_x", "1440")
            .expect("update setting");
        assert_eq!(
            repo.get_setting("overlay_pos_x")
                .expect("read updated setting"),
            Some("1440".to_string())
        );

        // Delete setting roundtrip.
        assert!(repo
            .delete_setting("overlay_pos_x")
            .expect("delete existing key"));
        assert!(!repo
            .delete_setting("overlay_pos_x")
            .expect("delete already-removed key"));
        assert_eq!(
            repo.get_setting("overlay_pos_x").expect("deleted key"),
            None
        );

        // Reject blank keys.
        assert!(matches!(
            repo.get_setting("   "),
            Err(DataError::Validation(_))
        ));
        assert!(matches!(
            repo.set_setting("", "value"),
            Err(DataError::Validation(_))
        ));
        assert!(matches!(
            repo.delete_setting(" "),
            Err(DataError::Validation(_))
        ));
    }

    #[test]
    fn crud_echo_inventory_roundtrip_and_rejects_invalid_echo() {
        let repo = SqliteRepository::open_in_memory().expect("open in-memory db");

        let mut echo_a = sample_echo("echo-01");
        let echo_b = Echo {
            id: "echo-02".to_string(),
            name: "Mourning Aix".to_string(),
            cost: EchoCost::Cost3,
            sonata_set: "Celestial Light".to_string(),
            main_stat_kind: MainStatKind::ElementalDmg(Element::Spectro),
            main_stat_value: 0.30,
            substats: vec![SubstatRoll {
                kind: SubstatKind::EnergyRegen,
                value: 0.108,
            }],
            locked_by_resonator: None,
            quantity: 1,
        };

        repo.upsert_echo(&echo_a).expect("insert echo_a");
        repo.upsert_echo(&echo_b).expect("insert echo_b");

        // Update echo_a via upsert
        echo_a.main_stat_value = 0.225;
        echo_a.locked_by_resonator = None;
        repo.upsert_echo(&echo_a).expect("update echo_a");

        let listed = repo.list_echoes().expect("list echoes");
        assert_eq!(listed, vec![echo_a.clone(), echo_b.clone()]);

        assert!(repo.delete_echo("echo-01").expect("delete existing echo"));
        assert!(!repo.delete_echo("echo-01").expect("delete already deleted"));
        assert_eq!(repo.list_echoes().expect("list after delete"), vec![echo_b]);

        // Reject duplicate substats via Echo::validate()
        let dup_substat_echo = Echo {
            id: "echo-bad-dup".to_string(),
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.08,
                },
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.09,
                },
            ],
            ..sample_echo("echo-bad-dup")
        };
        assert!(matches!(
            repo.upsert_echo(&dup_substat_echo),
            Err(DataError::Domain(DomainError::DuplicateSubstat { .. }))
        ));

        // Reject > 5 substats via Echo::validate()
        let too_many_substats = Echo {
            id: "echo-bad-count".to_string(),
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.08,
                },
                SubstatRoll {
                    kind: SubstatKind::CritDmg,
                    value: 0.16,
                },
                SubstatRoll {
                    kind: SubstatKind::AtkPct,
                    value: 0.09,
                },
                SubstatRoll {
                    kind: SubstatKind::FlatAtk,
                    value: 50.0,
                },
                SubstatRoll {
                    kind: SubstatKind::EnergyRegen,
                    value: 0.09,
                },
                SubstatRoll {
                    kind: SubstatKind::SkillDmgPct,
                    value: 0.09,
                },
            ],
            ..sample_echo("echo-bad-count")
        };
        assert!(matches!(
            repo.upsert_echo(&too_many_substats),
            Err(DataError::Domain(DomainError::TooManySubstats { .. }))
        ));
    }

    #[test]
    fn crud_resonator_build_and_team_roundtrip() {
        let repo = SqliteRepository::open_in_memory().expect("open in-memory db");

        let mut jinhsi_build = SavedResonatorBuild {
            id: "build-jinhsi".to_string(),
            resonator_id: "jinhsi".to_string(),
            level: 90,
            sequence_node: 0,
            weapon_id: Some("ages_of_harvest".to_string()),
            weapon_level: 90,
            weapon_rank: 1,
            forte_levels: [1, 1, 1, 1, 1],
            forte_bonus_nodes_unlocked: 0,
            updated_at: "2026-11-28T20:00:00Z".to_string(),
        };
        let shorekeeper_build = SavedResonatorBuild {
            id: "build-shorekeeper".to_string(),
            resonator_id: "shorekeeper".to_string(),
            level: 90,
            sequence_node: 1,
            weapon_id: None,
            weapon_level: 90,
            weapon_rank: 0,
            forte_levels: [1, 1, 1, 1, 1],
            forte_bonus_nodes_unlocked: 0,
            updated_at: "2026-11-28T20:05:00Z".to_string(),
        };

        repo.upsert_resonator_build(&jinhsi_build)
            .expect("insert jinhsi build");
        repo.upsert_resonator_build(&shorekeeper_build)
            .expect("insert shorekeeper build");

        jinhsi_build.sequence_node = 2;
        jinhsi_build.weapon_rank = 2;
        jinhsi_build.updated_at = "2026-11-28T21:00:00Z".to_string();
        repo.upsert_resonator_build(&jinhsi_build)
            .expect("update jinhsi build");

        let builds = repo.list_resonator_builds().expect("list builds");
        assert_eq!(
            builds,
            vec![jinhsi_build.clone(), shorekeeper_build.clone()]
        );

        assert!(repo
            .delete_resonator_build("build-jinhsi")
            .expect("delete existing build"));
        assert!(!repo
            .delete_resonator_build("build-jinhsi")
            .expect("delete already deleted build"));
        assert_eq!(
            repo.list_resonator_builds()
                .expect("list builds after delete"),
            vec![shorekeeper_build]
        );

        // Reject invalid build invariants
        let mut invalid_build = jinhsi_build;
        invalid_build.level = 0;
        assert!(matches!(
            repo.upsert_resonator_build(&invalid_build),
            Err(DataError::Domain(DomainError::InvalidLevel(0)))
        ));

        let mut team = SavedTeam {
            id: "team-jinhsi-hyper".to_string(),
            name: "Jinhsi Hypercarry".to_string(),
            member_ids: vec![
                "jinhsi".to_string(),
                "sanhua".to_string(),
                "shorekeeper".to_string(),
            ],
            target_rotation_secs: 25.0,
            updated_at: "2026-11-28T20:10:00Z".to_string(),
        };
        repo.upsert_team(&team).expect("insert team");

        team.target_rotation_secs = 24.0;
        repo.upsert_team(&team).expect("update team");

        let teams = repo.list_teams().expect("list teams");
        assert_eq!(teams, vec![team.clone()]);

        assert!(repo
            .delete_team("team-jinhsi-hyper")
            .expect("delete existing team"));
        assert!(!repo
            .delete_team("team-jinhsi-hyper")
            .expect("delete already deleted team"));
        assert!(repo
            .list_teams()
            .expect("list teams after delete")
            .is_empty());

        // Reject invalid teams (4 members)
        let mut invalid_team = team;
        invalid_team.member_ids.push("camellya".to_string());
        assert!(matches!(
            repo.upsert_team(&invalid_team),
            Err(DataError::Validation(_))
        ));
    }

    #[test]
    fn stores_and_lists_combat_run_records_ordered_newest_first() {
        let repo = SqliteRepository::open_in_memory().expect("open in-memory db");

        let run_oldest = CombatRunRecord {
            id: "run-1".to_string(),
            mode: "tower_of_adversity".to_string(),
            floor_id: Some("toa_v1_hazard_f1".to_string()),
            team_id: Some("team-jinhsi-hyper".to_string()),
            duration_secs: 142.5,
            boss_hp_remaining_pct: 0.0,
            observed_dps: 15_087.7,
            theoretical_dps: Some(18_200.0),
            required_dps: Some(14_333.3),
            events: vec![json!({"t": 0.0, "kind": "start"})],
            note: None,
            created_at: "2026-11-28T18:00:00Z".to_string(),
        };
        let run_middle = CombatRunRecord {
            id: "run-2".to_string(),
            mode: "tower_of_adversity".to_string(),
            floor_id: Some("toa_v1_hazard_f2".to_string()),
            team_id: Some("team-jinhsi-hyper".to_string()),
            duration_secs: 150.0,
            boss_hp_remaining_pct: 8.5,
            observed_dps: 15_128.0,
            theoretical_dps: Some(18_200.0),
            required_dps: Some(16_533.3),
            events: vec![
                json!({"t": 0.0, "kind": "start"}),
                json!({"t": 12.4, "kind": "intro", "resonator": "jinhsi"}),
            ],
            note: None,
            created_at: "2026-11-28T19:00:00Z".to_string(),
        };
        let run_newest = CombatRunRecord {
            id: "run-3".to_string(),
            mode: "tower_of_adversity".to_string(),
            floor_id: Some("toa_v1_hazard_f2".to_string()),
            team_id: None,
            duration_secs: 138.0,
            boss_hp_remaining_pct: 0.0,
            observed_dps: 17_971.0,
            theoretical_dps: None,
            required_dps: Some(16_533.3),
            events: vec![],
            note: None,
            created_at: "2026-11-28T20:00:00Z".to_string(),
        };

        // Insert out of chronological order to verify ORDER BY created_at DESC.
        repo.insert_combat_run(&run_middle)
            .expect("insert run_middle");
        repo.insert_combat_run(&run_oldest)
            .expect("insert run_oldest");
        repo.insert_combat_run(&run_newest)
            .expect("insert run_newest");

        let all_runs = repo.list_combat_runs(10).expect("list all runs");
        assert_eq!(
            all_runs,
            vec![run_newest.clone(), run_middle.clone(), run_oldest]
        );

        let top_two = repo.list_combat_runs(2).expect("list top 2 runs");
        assert_eq!(top_two, vec![run_newest.clone(), run_middle.clone()]);

        // Fetch individual run by ID and handle missing ID cleanly.
        assert_eq!(
            repo.get_combat_run("run-2").expect("get existing run"),
            Some(run_middle)
        );
        assert_eq!(
            repo.get_combat_run("nonexistent-run")
                .expect("get missing run"),
            None
        );

        // Delete existing run and verify idempotent false on second delete.
        assert!(repo
            .delete_combat_run("run-2")
            .expect("delete existing run"));
        assert!(!repo
            .delete_combat_run("run-2")
            .expect("delete already deleted run"));
        assert_eq!(repo.get_combat_run("run-2").expect("get deleted run"), None);
        assert_eq!(
            repo.list_combat_runs(10).expect("list after delete").len(),
            2
        );

        // Empty created_at is auto-populated with a UTC ISO-8601 timestamp.
        let auto_ts_run = CombatRunRecord {
            id: "run-auto-ts".to_string(),
            created_at: String::new(),
            ..run_newest.clone()
        };
        repo.insert_combat_run(&auto_ts_run)
            .expect("insert run with auto timestamp");
        let after_auto = repo.list_combat_runs(10).expect("list after auto ts");
        let stored_auto = after_auto
            .iter()
            .find(|r| r.id == "run-auto-ts")
            .expect("stored auto ts run");
        assert!(stored_auto.created_at.ends_with('Z'));

        // Reject invalid combat run fields.
        let bad_duration = CombatRunRecord {
            id: "run-bad-dur".to_string(),
            duration_secs: 0.0,
            ..run_newest.clone()
        };
        assert!(matches!(
            repo.insert_combat_run(&bad_duration),
            Err(DataError::Validation(_))
        ));

        let bad_hp = CombatRunRecord {
            id: "run-bad-hp".to_string(),
            boss_hp_remaining_pct: 105.0,
            ..run_newest.clone()
        };
        assert!(matches!(
            repo.insert_combat_run(&bad_hp),
            Err(DataError::Validation(_))
        ));

        let blank_floor = CombatRunRecord {
            id: "run-blank-floor".to_string(),
            floor_id: Some("   ".to_string()),
            ..run_newest
        };
        assert!(matches!(
            repo.insert_combat_run(&blank_floor),
            Err(DataError::Validation(_))
        ));
    }

    #[test]
    fn upsert_echoes_batch_is_atomic_and_rolls_back_on_invalid_echo() {
        let mut repo = SqliteRepository::open_in_memory().expect("open in-memory db");

        let e1 = sample_echo("batch-1");
        let e2 = sample_echo("batch-2");
        repo.upsert_echoes_batch(&[e1.clone(), e2.clone()])
            .expect("valid batch upsert succeeds");
        assert_eq!(
            repo.list_echoes().expect("list"),
            vec![e1.clone(), e2.clone()]
        );

        // Batch containing a valid echo followed by an invalid blank-name echo must fail atomically
        // without committing the valid echo.
        let valid_new = sample_echo("batch-3");
        let blank_name = Echo {
            id: "batch-bad-name".to_string(),
            name: "   ".to_string(),
            ..sample_echo("batch-bad-name")
        };
        assert!(matches!(
            repo.upsert_echoes_batch(&[valid_new.clone(), blank_name]),
            Err(DataError::Validation(_))
        ));
        assert_eq!(
            repo.list_echoes()
                .expect("list after failed validation batch"),
            vec![e1.clone(), e2.clone()]
        );

        // Batch containing a valid echo followed by a domain-invalid duplicate-substat echo must also leave DB untouched.
        let dup_substat = Echo {
            id: "batch-bad-dup".to_string(),
            substats: vec![
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.08,
                },
                SubstatRoll {
                    kind: SubstatKind::CritRate,
                    value: 0.09,
                },
            ],
            ..sample_echo("batch-bad-dup")
        };
        assert!(matches!(
            repo.upsert_echoes_batch(&[valid_new, dup_substat]),
            Err(DataError::Domain(DomainError::DuplicateSubstat { .. }))
        ));
        assert_eq!(
            repo.list_echoes().expect("list after failed domain batch"),
            vec![e1, e2]
        );
    }

    #[test]
    fn equip_echo_loadout_is_atomic_replaces_resonator_locks_and_validates_inputs() {
        let mut repo = SqliteRepository::open_in_memory().expect("open in-memory db");

        let mut e1 = sample_echo("eq-1");
        e1.locked_by_resonator = Some("jinhsi".to_string());
        let mut e2 = sample_echo("eq-2");
        e2.locked_by_resonator = Some("Jinhsi".to_string()); // mixed-case previous lock
        let mut e3 = sample_echo("eq-3");
        e3.locked_by_resonator = Some("phrolova".to_string());
        let mut e4 = sample_echo("eq-4");
        e4.locked_by_resonator = None;

        repo.upsert_echoes_batch(&[e1, e2, e3, e4])
            .expect("seed echoes");

        // Equip [eq-2, eq-4] onto jinhsi -> eq-1 becomes unlocked, eq-3 stays on phrolova.
        let count = repo
            .equip_echo_loadout("jinhsi", &["eq-2".to_string(), "eq-4".to_string()])
            .expect("equip succeeds");
        assert_eq!(count, 2);

        let after = repo.list_echoes().expect("list after equip");
        let lock_of = |id: &str| {
            after
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.locked_by_resonator.clone())
        };
        assert_eq!(lock_of("eq-1"), None);
        assert_eq!(lock_of("eq-2"), Some("jinhsi".to_string()));
        assert_eq!(lock_of("eq-3"), Some("phrolova".to_string()));
        assert_eq!(lock_of("eq-4"), Some("jinhsi".to_string()));

        // Missing echo ID returns NotFound and leaves existing locks untouched (rollback).
        assert!(matches!(
            repo.equip_echo_loadout("jinhsi", &["eq-1".to_string(), "missing-99".to_string()]),
            Err(DataError::NotFound {
                entity: "echo",
                ref id
            }) if id == "missing-99"
        ));
        let after_rollback = repo.list_echoes().expect("list after rollback");
        assert_eq!(
            after_rollback
                .iter()
                .find(|e| e.id == "eq-2")
                .and_then(|e| e.locked_by_resonator.as_deref()),
            Some("jinhsi")
        );

        // Reject blank resonator_id and duplicate echo_ids.
        assert!(matches!(
            repo.equip_echo_loadout("   ", &["eq-1".to_string()]),
            Err(DataError::Validation(_))
        ));
        assert!(matches!(
            repo.equip_echo_loadout("jinhsi", &["eq-1".to_string(), "eq-1".to_string()]),
            Err(DataError::Validation(_))
        ));
    }

    #[test]
    fn equip_team_echo_loadouts_is_atomic_and_rejects_cross_member_duplicates() {
        let mut repo = SqliteRepository::open_in_memory().expect("open in-memory db");

        let mut e1 = sample_echo("t-1");
        e1.locked_by_resonator = Some("phrolova".to_string());
        let mut e2 = sample_echo("t-2");
        e2.locked_by_resonator = Some("Cantarella".to_string());
        let mut e3 = sample_echo("t-3");
        e3.locked_by_resonator = Some("shorekeeper".to_string());
        let mut e4 = sample_echo("t-4");
        e4.locked_by_resonator = Some("jinhsi".to_string()); // external character!
        let e5 = sample_echo("t-5");

        repo.upsert_echoes_batch(&[e1, e2, e3, e4, e5])
            .expect("seed team echoes");

        // Atomically swap echoes between phrolova and cantarella + give t-5 to shorekeeper.
        // t-3 (previously on shorekeeper) must become unlocked, while jinhsi's t-4 stays locked!
        let equipped = repo
            .equip_team_echo_loadouts(&[
                ("phrolova".to_string(), vec!["t-2".to_string()]),
                ("cantarella".to_string(), vec!["t-1".to_string()]),
                ("shorekeeper".to_string(), vec!["t-5".to_string()]),
            ])
            .expect("atomic team equip succeeds");
        assert_eq!(equipped, 3);

        let after = repo.list_echoes().expect("list after team equip");
        let lock_of = |id: &str| {
            after
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.locked_by_resonator.clone())
        };
        assert_eq!(lock_of("t-1"), Some("cantarella".to_string()));
        assert_eq!(lock_of("t-2"), Some("phrolova".to_string()));
        assert_eq!(lock_of("t-3"), None);
        assert_eq!(lock_of("t-4"), Some("jinhsi".to_string()));
        assert_eq!(lock_of("t-5"), Some("shorekeeper".to_string()));

        // Cross-member duplicate echo_id MUST be rejected with DataError::Validation
        // and leave all existing locks untouched.
        assert!(matches!(
            repo.equip_team_echo_loadouts(&[
                ("phrolova".to_string(), vec!["t-1".to_string()]),
                ("cantarella".to_string(), vec!["t-1".to_string()]),
            ]),
            Err(DataError::Validation(_))
        ));

        // Duplicate resonator_id (case-insensitive) and empty assignments must be rejected.
        assert!(matches!(
            repo.equip_team_echo_loadouts(&[
                ("phrolova".to_string(), vec!["t-1".to_string()]),
                ("PHROLOVA".to_string(), vec!["t-2".to_string()]),
            ]),
            Err(DataError::Validation(_))
        ));
        assert!(matches!(
            repo.equip_team_echo_loadouts(&[]),
            Err(DataError::Validation(_))
        ));

        // Missing echo ID in a later member rolls back the entire transaction atomically.
        assert!(matches!(
            repo.equip_team_echo_loadouts(&[
                ("phrolova".to_string(), vec!["t-3".to_string()]),
                ("cantarella".to_string(), vec!["missing-echo".to_string()]),
            ]),
            Err(DataError::NotFound {
                entity: "echo",
                ref id
            }) if id == "missing-echo"
        ));

        let after_rollback = repo.list_echoes().expect("list after rollback");
        let lock_after = |id: &str| {
            after_rollback
                .iter()
                .find(|e| e.id == id)
                .and_then(|e| e.locked_by_resonator.clone())
        };
        assert_eq!(lock_after("t-1"), Some("cantarella".to_string()));
        assert_eq!(lock_after("t-2"), Some("phrolova".to_string()));
        assert_eq!(lock_after("t-3"), None);
        assert_eq!(lock_after("t-4"), Some("jinhsi".to_string()));
        assert_eq!(lock_after("t-5"), Some("shorekeeper".to_string()));
    }

    #[test]
    fn updates_and_clears_combat_run_note_across_payload_formats() {
        let repo = SqliteRepository::open_in_memory().expect("open in-memory db");

        let direct_run = CombatRunRecord {
            id: "run-direct".to_string(),
            mode: "tower_of_adversity".to_string(),
            floor_id: Some("toa_v1_hazard_f1".to_string()),
            team_id: None,
            duration_secs: 92.0,
            boss_hp_remaining_pct: 0.0,
            observed_dps: 32_000.0,
            theoretical_dps: Some(36_000.0),
            required_dps: Some(30_000.0),
            events: vec![json!({"floor_name": "Hazard F1", "verdict": "Cleared"})],
            note: None,
            created_at: "2026-12-01T10:00:00Z".to_string(),
        };
        let wrapped_run = CombatRunRecord {
            id: "run-wrapped".to_string(),
            events: vec![json!({
                "kind": "diagnostic_report_v1",
                "report": { "floor_name": "WhiWa 1", "verdict": "Cleared" }
            })],
            ..direct_run.clone()
        };
        let empty_events_run = CombatRunRecord {
            id: "run-empty".to_string(),
            events: vec![],
            ..direct_run.clone()
        };

        repo.insert_combat_run(&direct_run).expect("insert direct");
        repo.insert_combat_run(&wrapped_run)
            .expect("insert wrapped");
        repo.insert_combat_run(&empty_events_run)
            .expect("insert empty");

        assert!(repo
            .update_combat_run_note("run-direct", "  Test food buff + 24s rot  ")
            .expect("update direct note"));
        assert!(repo
            .update_combat_run_note("run-wrapped", "Best WhiWa SS clear")
            .expect("update wrapped note"));
        assert!(repo
            .update_combat_run_note("run-empty", "Manual benchmark")
            .expect("update empty note"));
        assert!(!repo
            .update_combat_run_note("missing-id", "Ignored")
            .expect("missing run returns false"));

        let direct_loaded = repo
            .get_combat_run("run-direct")
            .expect("get direct")
            .expect("direct exists");
        assert_eq!(
            direct_loaded.note.as_deref(),
            Some("Test food buff + 24s rot")
        );

        let wrapped_loaded = repo
            .get_combat_run("run-wrapped")
            .expect("get wrapped")
            .expect("wrapped exists");
        assert_eq!(wrapped_loaded.note.as_deref(), Some("Best WhiWa SS clear"));

        let empty_loaded = repo
            .get_combat_run("run-empty")
            .expect("get empty")
            .expect("empty exists");
        assert_eq!(empty_loaded.note.as_deref(), Some("Manual benchmark"));

        // Clearing with whitespace removes the note cleanly.
        assert!(repo
            .update_combat_run_note("run-direct", "   ")
            .expect("clear note"));
        let cleared = repo
            .get_combat_run("run-direct")
            .expect("get cleared")
            .expect("direct exists");
        assert_eq!(cleared.note, None);
    }

    #[test]
    fn weapon_level_migration_roundtrip_validation_and_legacy_json_default() {
        let repo = SqliteRepository::open_in_memory().expect("open in-memory db");
        assert_eq!(repo.schema_version().expect("schema version"), 5);

        let mut build = SavedResonatorBuild {
            id: "build-phrolova".to_string(),
            resonator_id: "phrolova".to_string(),
            level: 90,
            sequence_node: 1,
            weapon_id: Some("lethean_elegy".to_string()),
            weapon_level: 80,
            weapon_rank: 2,
            forte_levels: [10, 10, 10, 10, 10],
            forte_bonus_nodes_unlocked: 10,
            updated_at: "2026-12-02T12:00:00Z".to_string(),
        };
        repo.upsert_resonator_build(&build)
            .expect("insert build with weapon_level 80");

        let loaded = repo.list_resonator_builds().expect("list builds");
        assert_eq!(loaded, vec![build.clone()]);
        assert_eq!(loaded[0].weapon_level, 80);

        build.weapon_level = 70;
        repo.upsert_resonator_build(&build)
            .expect("update weapon_level to 70");
        let reloaded = repo.list_resonator_builds().expect("relist builds");
        assert_eq!(reloaded[0].weapon_level, 70);

        // Reject out-of-range weapon_level (0 and 91).
        for invalid_wlv in [0u8, 91u8] {
            let bad = SavedResonatorBuild {
                weapon_level: invalid_wlv,
                ..build.clone()
            };
            assert!(matches!(
                repo.upsert_resonator_build(&bad),
                Err(DataError::Validation(_))
            ));
        }

        // Legacy JSON without `weapon_level` must deserialize cleanly with default 90.
        let legacy_json = r#"{
            "id": "build-jinhsi",
            "resonator_id": "jinhsi",
            "level": 90,
            "sequence_node": 0,
            "weapon_id": "ages_of_harvest",
            "weapon_rank": 1,
            "updated_at": "2026-11-28T20:00:00Z"
        }"#;
        let parsed_legacy: SavedResonatorBuild =
            serde_json::from_str(legacy_json).expect("deserialize legacy build JSON");
        assert_eq!(parsed_legacy.weapon_level, 90);
        assert_eq!(parsed_legacy.forte_levels, [1, 1, 1, 1, 1]);
        assert_eq!(parsed_legacy.forte_bonus_nodes_unlocked, 0);
        repo.upsert_resonator_build(&parsed_legacy)
            .expect("persist legacy deserialized build");
    }

    #[test]
    fn forte_skills_migration_roundtrip_and_validation() {
        let repo = SqliteRepository::open_in_memory().expect("open in-memory db");
        assert_eq!(repo.schema_version().expect("schema version"), 5);

        let mut build = SavedResonatorBuild {
            id: "build-cantarella".to_string(),
            resonator_id: "cantarella".to_string(),
            level: 90,
            sequence_node: 0,
            weapon_id: Some("cosmic_ripples".to_string()),
            weapon_level: 90,
            weapon_rank: 1,
            forte_levels: [6, 8, 10, 9, 6],
            forte_bonus_nodes_unlocked: 6,
            updated_at: "2026-12-03T15:00:00Z".to_string(),
        };
        repo.upsert_resonator_build(&build)
            .expect("insert build with forte skills");

        let loaded = repo.list_resonator_builds().expect("list builds");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].forte_levels, [6, 8, 10, 9, 6]);
        assert_eq!(loaded[0].forte_bonus_nodes_unlocked, 6);

        build.forte_levels = [10, 10, 10, 10, 10];
        build.forte_bonus_nodes_unlocked = 10;
        repo.upsert_resonator_build(&build)
            .expect("update forte skills");

        let reloaded = repo.list_resonator_builds().expect("relist builds");
        assert_eq!(reloaded[0].forte_levels, [10, 10, 10, 10, 10]);
        assert_eq!(reloaded[0].forte_bonus_nodes_unlocked, 10);

        // Reject out-of-range skill levels (0 or 11).
        for bad_levels in [[0, 1, 1, 1, 1], [1, 1, 11, 1, 1]] {
            let bad = SavedResonatorBuild {
                forte_levels: bad_levels,
                ..build.clone()
            };
            assert!(matches!(
                repo.upsert_resonator_build(&bad),
                Err(DataError::Validation(_))
            ));
        }

        // Reject out-of-range bonus nodes (> 10).
        let bad_nodes = SavedResonatorBuild {
            forte_bonus_nodes_unlocked: 11,
            ..build
        };
        assert!(matches!(
            repo.upsert_resonator_build(&bad_nodes),
            Err(DataError::Validation(_))
        ));
    }

    #[test]
    fn enables_wal_mode_busy_timeout_and_persists_insert_combat_run_note() {
        // 1. File-backed DB enables WAL journal_mode and 5000ms busy_timeout
        let unique = TEMP_DB_COUNTER.fetch_add(1, Ordering::Relaxed);
        let db_path = std::env::temp_dir().join(format!(
            "wuwa_data_wal_test_{}_{}.sqlite",
            std::process::id(),
            unique
        ));
        {
            let file_repo = SqliteRepository::open(&db_path).expect("open file db");
            let journal_mode: String = file_repo
                .conn
                .query_row("PRAGMA journal_mode;", [], |row| row.get(0))
                .expect("query journal_mode");
            assert_eq!(journal_mode.to_ascii_lowercase(), "wal");

            let busy_timeout: i64 = file_repo
                .conn
                .query_row("PRAGMA busy_timeout;", [], |row| row.get(0))
                .expect("query busy_timeout");
            assert_eq!(busy_timeout, 5000);
        }
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(db_path.with_extension("sqlite-wal"));
        let _ = fs::remove_file(db_path.with_extension("sqlite-shm"));

        // 2. insert_combat_run persists `run.note` across empty, direct, and wrapped event payloads
        let repo = SqliteRepository::open_in_memory().expect("open in-memory db");
        let base_run = CombatRunRecord {
            id: "run-note-empty".to_string(),
            mode: "tower_of_adversity".to_string(),
            floor_id: Some("toa_v1_hazard_f1".to_string()),
            team_id: None,
            duration_secs: 95.0,
            boss_hp_remaining_pct: 0.0,
            observed_dps: 31_000.0,
            theoretical_dps: None,
            required_dps: None,
            events: vec![],
            note: Some("  First clear with food buff  ".to_string()),
            created_at: "2026-12-08T12:00:00Z".to_string(),
        };
        let wrapped_run = CombatRunRecord {
            id: "run-note-wrapped".to_string(),
            events: vec![json!({
                "kind": "diagnostic_report_v1",
                "report": { "floor_name": "Hazard F2", "verdict": "Cleared" }
            })],
            note: Some("Clean 24s rotation".to_string()),
            ..base_run.clone()
        };

        repo.insert_combat_run(&base_run)
            .expect("insert empty-events run with note");
        repo.insert_combat_run(&wrapped_run)
            .expect("insert wrapped run with note");

        let loaded_empty = repo
            .get_combat_run("run-note-empty")
            .expect("get empty")
            .expect("exists");
        assert_eq!(
            loaded_empty.note.as_deref(),
            Some("First clear with food buff")
        );

        let loaded_wrapped = repo
            .get_combat_run("run-note-wrapped")
            .expect("get wrapped")
            .expect("exists");
        assert_eq!(loaded_wrapped.note.as_deref(), Some("Clean 24s rotation"));
    }

    #[test]
    fn echo_quantity_migration_v5_roundtrips_and_validates() {
        let mut repo = SqliteRepository::open_in_memory().expect("open in-memory db");
        assert_eq!(repo.schema_version().expect("schema version"), 5);

        let mut stacked = sample_echo("echo-stack-1");
        stacked.substats.clear();
        stacked.main_stat_value = 0.044;
        stacked.quantity = 3;
        repo.upsert_echo(&stacked).expect("insert stacked echo");

        let loaded = repo.list_echoes().expect("list echoes");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].quantity, 3);

        stacked.quantity = 5;
        repo.upsert_echoes_batch(&[stacked.clone()])
            .expect("batch update quantity");
        let reloaded = repo.list_echoes().expect("relist echoes");
        assert_eq!(reloaded[0].quantity, 5);

        let mut zero_qty = stacked;
        zero_qty.quantity = 0;
        assert!(matches!(
            repo.upsert_echo(&zero_qty),
            Err(DataError::Domain(DomainError::InvalidInput(_)))
        ));

        // Legacy Echo JSON without `quantity` deserializes cleanly with default 1.
        let legacy_json = r#"{
            "id": "legacy-echo-1",
            "name": "Thousand-Puppet Pavilion",
            "cost": "Cost4",
            "sonata_set": "Song of Feathered Trace",
            "main_stat_kind": "CritRate",
            "main_stat_value": 0.044,
            "substats": [],
            "locked_by_resonator": null
        }"#;
        let parsed_legacy: Echo =
            serde_json::from_str(legacy_json).expect("deserialize legacy Echo JSON");
        assert_eq!(parsed_legacy.quantity, 1);
        repo.upsert_echo(&parsed_legacy)
            .expect("persist legacy deserialized echo");
    }
}
