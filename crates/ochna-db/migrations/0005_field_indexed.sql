-- Secondary indexes (performance work): a field can ask for a plain (non
-- unique) btree index with `indexed`. The index itself is created and dropped
-- by the schema planner (`add_index` / `drop_index` operations with
-- `unique: false`); this column records the wish so that it survives
-- renames and is part of the schema snapshot.
--
-- Idempotent (IF NOT EXISTS); never edit this file once released, append a new
-- migration.

ALTER TABLE ochna_fields
    ADD COLUMN IF NOT EXISTS is_indexed boolean NOT NULL DEFAULT false;
