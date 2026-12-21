-- Apply once to SM1 using psql as the vault owner, with all writers stopped.
-- Also included by install.sql for new vaults.
ALTER TABLE vault.settings
    ADD COLUMN key_version bigint NOT NULL DEFAULT 1 CHECK (key_version > 0),
    ADD UNIQUE (key_version);
ALTER TABLE vault.versions
    ADD COLUMN key_version bigint NOT NULL DEFAULT 1,
    ADD CONSTRAINT current_root_key FOREIGN KEY (key_version)
    REFERENCES vault.settings (key_version) DEFERRABLE INITIALLY DEFERRED;
ALTER TABLE vault.events
    ADD COLUMN db_actor name,
    ADD COLUMN versions_processed bigint;
ALTER TABLE vault.events ALTER COLUMN db_actor SET DEFAULT session_user;
