-- Typed relations (ADR-019). `ochna_relations` was reserved by 0001; this
-- migration gives it what the relation model needs:
--
-- * `position`: the order in which a collection declares its relations;
-- * a check on `kind` (a one-to-many is never stored: it is the inverse of
--   a many-to-one, declared on the many side);
-- * the target reference becomes NO ACTION instead of CASCADE: the schema
--   service refuses to drop a collection that other collections' relations
--   point to, and the registry must never lose a relation behind its back.
--   (NO ACTION, checked at the end of the statement, still lets a collection
--   with a relation to itself be dropped together with that relation.)
--
-- `config` holds the rest: on_delete, required, inverse, junction and the
-- annotations. Idempotent; never edit this file once released.

ALTER TABLE ochna_relations
    ADD COLUMN IF NOT EXISTS position integer NOT NULL DEFAULT 0;

ALTER TABLE ochna_relations
    DROP CONSTRAINT IF EXISTS ochna_relations_kind_valid;
ALTER TABLE ochna_relations
    ADD CONSTRAINT ochna_relations_kind_valid
    CHECK (kind IN ('many_to_one', 'many_to_many'));

ALTER TABLE ochna_relations
    DROP CONSTRAINT IF EXISTS ochna_relations_target_collection_id_fkey;
ALTER TABLE ochna_relations
    ADD CONSTRAINT ochna_relations_target_collection_id_fkey
    FOREIGN KEY (target_collection_id) REFERENCES ochna_collections (id);

CREATE INDEX IF NOT EXISTS ochna_relations_target_idx
    ON ochna_relations (target_collection_id);
