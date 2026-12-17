-- Indexes declared in the schema (ADR-027).
--
-- `is_indexed`: the field keeps an index `(field ASC, id ASC)` named
-- `c_<collection>_<field>_idx`. `ochna_indexes`: the named indexes of a
-- collection, `fields` being the keys in order as `["-score", "title"]`
-- (descending with a leading `-`); the index is `c_<collection>_<name>_ix`.
ALTER TABLE ochna_fields
    ADD COLUMN IF NOT EXISTS is_indexed boolean NOT NULL DEFAULT false;

CREATE TABLE IF NOT EXISTS ochna_indexes (
    id            uuid        PRIMARY KEY,
    collection_id uuid        NOT NULL REFERENCES ochna_collections (id) ON DELETE CASCADE,
    name          text        NOT NULL,
    position      integer     NOT NULL,
    fields        jsonb       NOT NULL,
    is_unique     boolean     NOT NULL DEFAULT false,
    created_at    timestamptz NOT NULL DEFAULT now(),
    UNIQUE (collection_id, name)
);
