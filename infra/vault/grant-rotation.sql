-- Supply a separate, short-lived login via psql -v rotator=...
BEGIN;
GRANT USAGE ON SCHEMA vault TO :"rotator";
GRANT SELECT, UPDATE(marker, key_version) ON vault.settings TO :"rotator";
GRANT SELECT (id, namespace, name) ON vault.secrets TO :"rotator";
GRANT SELECT, UPDATE(wrapped_key, key_version) ON vault.versions TO :"rotator";
GRANT INSERT ON vault.events TO :"rotator";
COMMIT;
