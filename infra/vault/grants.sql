-- The rights of the runtime role. Included by install.sql. Apply it again to a vault that was
-- restored from a backup, using psql as the vault owner (-v runtime=...): backups hold no rights.
GRANT USAGE ON SCHEMA vault TO :"runtime";
GRANT SELECT, UPDATE(marker) ON vault.settings TO :"runtime";
GRANT SELECT ON vault.grants TO :"runtime";
GRANT SELECT, INSERT, UPDATE(revision,enabled) ON vault.secrets TO :"runtime";
GRANT SELECT, INSERT ON vault.versions TO :"runtime";
GRANT INSERT ON vault.events TO :"runtime";
GRANT SELECT, INSERT, DELETE ON vault.bindings TO :"runtime";
