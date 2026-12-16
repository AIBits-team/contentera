-- Hybrid collections (ADR-023): a typed table plus a flex part on the same item id.
--
-- `mode` gains `hybrid`; every field says where its values are stored. Only a
-- hybrid collection has `flex` fields; every existing field is `typed` (the
-- fields of a flex collection keep `typed` here: the mode says where they are).
ALTER TABLE ochna_collections DROP CONSTRAINT IF EXISTS ochna_collections_mode_check;
ALTER TABLE ochna_collections
    ADD CONSTRAINT ochna_collections_mode_check CHECK (mode IN ('typed', 'flex', 'hybrid'));
ALTER TABLE ochna_fields
    ADD COLUMN storage text NOT NULL DEFAULT 'typed' CHECK (storage IN ('typed', 'flex'));

-- The flex part of a committed hybrid write that may not have reached the flex
-- database yet. The main database commit is the commit point of a hybrid write:
-- the row is written in that transaction (the flex part as it must be after the
-- write, or NULL for a delete), deleted once the flex transaction committed, and
-- replayed by the repair (every node, the next write of the item) otherwise.
CREATE TABLE IF NOT EXISTS ochna_hybrid_redo (
    collection  text        NOT NULL,
    item_key    uuid        NOT NULL,
    -- Identifies the write that left the row, so it deletes only its own.
    token       uuid        NOT NULL,
    state       jsonb       CHECK (state IS NULL OR jsonb_typeof(state) = 'object'),
    created_at  timestamptz NOT NULL DEFAULT now(),
    attempts    integer     NOT NULL DEFAULT 0,
    last_error  text,
    PRIMARY KEY (collection, item_key)
);
