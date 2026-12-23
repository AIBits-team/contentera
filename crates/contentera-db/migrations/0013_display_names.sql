-- Display names and menu visibility of collections. Metadata only: they never
-- appear in DDL on c_* tables, so changing them is an `instant` schema change.
-- A NULL display_name means "derived from the name" (`customer_orders` shows as
-- "Customer orders"); the name itself never changes.
--
-- Idempotent; never edit this file once released, append a new migration.

ALTER TABLE ochna_collections
    ADD COLUMN IF NOT EXISTS display_name text,
    ADD COLUMN IF NOT EXISTS show_in_menu boolean NOT NULL DEFAULT true;

-- Website Studio and Writing Studio manage these two in their own screens, so
-- they start hidden from the Content menu. An administrator can show them.
UPDATE ochna_collections SET display_name = 'Media library', show_in_menu = false
    WHERE name = 'studio_media' AND display_name IS NULL;
UPDATE ochna_collections SET display_name = 'Websites', show_in_menu = false
    WHERE name = 'studio_sites' AND display_name IS NULL;
