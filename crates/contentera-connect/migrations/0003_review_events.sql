-- Delivered only after commit. Never put a plan or row data in NOTIFY.
CREATE OR REPLACE FUNCTION ochna_notify_review() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    PERFORM pg_notify('ochna_review', NEW.id::text);
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS ochna_review_changed ON ochna_change_sets;
CREATE TRIGGER ochna_review_changed AFTER INSERT OR UPDATE ON ochna_change_sets
    FOR EACH ROW EXECUTE FUNCTION ochna_notify_review();
