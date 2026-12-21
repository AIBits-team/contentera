-- ochna-audit: the change event outbox (ADR-028).
--
-- Every item write and schema change appends to the activity log inside its
-- own transaction. Once change events are turned on (a node configured with
-- NATS sets `enabled`), a trigger on `ochna_revisions` copies each item and
-- schema revision into `ochna_event_outbox` in that same transaction, so an
-- event exists exactly when the write committed. One node relays the outbox
-- to NATS JetStream in id order and deletes what the stream acknowledged.

CREATE TABLE IF NOT EXISTS ochna_event_settings (
    id      boolean PRIMARY KEY DEFAULT true CHECK (id),
    enabled boolean NOT NULL DEFAULT false
);
INSERT INTO ochna_event_settings (id, enabled) VALUES (true, false) ON CONFLICT (id) DO NOTHING;

CREATE TABLE IF NOT EXISTS ochna_event_outbox (
    id         bigserial   PRIMARY KEY,
    created_at timestamptz NOT NULL DEFAULT now(),
    subject    text        NOT NULL,
    payload    jsonb       NOT NULL
);

CREATE INDEX IF NOT EXISTS ochna_event_outbox_created_idx ON ochna_event_outbox (created_at);

CREATE OR REPLACE FUNCTION ochna_events_from_revisions() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NOT COALESCE((SELECT enabled FROM ochna_event_settings WHERE id), false) THEN
        RETURN NULL;
    END IF;
    INSERT INTO ochna_event_outbox (subject, payload)
    SELECT CASE WHEN a.action = 'schema.apply' THEN 'schema.' || r.item_key
                ELSE 'item.' || r.collection || '.' || substr(a.action, 6) END,
           jsonb_build_object(
               'id', a.id,
               'action', a.action,
               'at', a.at,
               'collection', CASE WHEN a.action = 'schema.apply' THEN r.item_key
                                  ELSE r.collection END,
               'key', CASE WHEN a.action = 'schema.apply' THEN NULL ELSE r.item_key END,
               'version', r.version,
               'actor', jsonb_build_object('kind', a.actor_kind, 'id', a.actor_id,
                                           'on_behalf_of', a.on_behalf_of),
               'change_set_id', a.change_set_id,
               'summary', a.summary)
    FROM new_rows r
    JOIN ochna_activity a ON a.id = r.activity_id
    WHERE a.action LIKE 'item.%' OR a.action = 'schema.apply'
    ORDER BY r.id;
    RETURN NULL;
END
$$;

CREATE OR REPLACE TRIGGER ochna_revisions_change_events
    AFTER INSERT ON ochna_revisions
    REFERENCING NEW TABLE AS new_rows
    FOR EACH STATEMENT EXECUTE FUNCTION ochna_events_from_revisions();
