-- Persist Forte 5 skill levels (Lv.1..10) and unlocked bonus nodes (0..10) on Resonator builds (v4).

ALTER TABLE resonator_builds
ADD COLUMN forte_levels_json TEXT NOT NULL DEFAULT '[1,1,1,1,1]';

ALTER TABLE resonator_builds
ADD COLUMN forte_bonus_nodes_unlocked INTEGER NOT NULL DEFAULT 0;
