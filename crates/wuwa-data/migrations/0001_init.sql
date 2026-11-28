-- Initial local persistence schema for WuWa Helper (v1).

CREATE TABLE IF NOT EXISTS schema_migrations (
    version INTEGER PRIMARY KEY,
    applied_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS resonator_builds (
    id TEXT PRIMARY KEY,
    resonator_id TEXT NOT NULL,
    level INTEGER NOT NULL,
    sequence_node INTEGER NOT NULL,
    weapon_id TEXT,
    weapon_rank INTEGER NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS echoes (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    cost INTEGER NOT NULL,
    sonata_set TEXT NOT NULL,
    main_stat_kind_json TEXT NOT NULL,
    main_stat_value REAL NOT NULL,
    substats_json TEXT NOT NULL,
    locked_by_resonator TEXT,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_echoes_sonata_set
    ON echoes (sonata_set);

CREATE TABLE IF NOT EXISTS teams (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    member_ids_json TEXT NOT NULL,
    target_rotation_secs REAL NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS combat_runs (
    id TEXT PRIMARY KEY,
    mode TEXT NOT NULL,
    floor_id TEXT,
    team_id TEXT,
    duration_secs REAL NOT NULL,
    boss_hp_remaining_pct REAL NOT NULL,
    observed_dps REAL NOT NULL,
    theoretical_dps REAL,
    required_dps REAL,
    events_json TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_combat_runs_created_at
    ON combat_runs (created_at DESC);
