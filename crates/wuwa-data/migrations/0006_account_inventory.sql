-- Account-wide owned weapons inventory and progression resource stock (v6).

CREATE TABLE IF NOT EXISTS owned_weapons (
    id TEXT PRIMARY KEY,
    weapon_id TEXT NOT NULL,
    level INTEGER NOT NULL,
    rank INTEGER NOT NULL,
    equipped_by_resonator TEXT,
    locked INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_owned_weapons_weapon_id
    ON owned_weapons (weapon_id);

CREATE TABLE IF NOT EXISTS account_resources (
    singleton_id INTEGER PRIMARY KEY CHECK (singleton_id = 1),
    mode TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
