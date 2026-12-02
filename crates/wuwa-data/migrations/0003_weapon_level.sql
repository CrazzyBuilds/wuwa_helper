-- Persist equipped Weapon level on Resonator builds (v3).

ALTER TABLE resonator_builds
ADD COLUMN weapon_level INTEGER NOT NULL DEFAULT 90;
