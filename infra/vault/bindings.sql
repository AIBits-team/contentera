-- Apply once to an SM2 vault using psql as the vault owner (-v runtime=...).
-- Also included by install.sql for new vaults.
-- can_bind decides where a value may be sent. Keep it apart from can_write.
ALTER TABLE vault.grants ADD COLUMN can_bind boolean NOT NULL DEFAULT false;
CREATE TABLE vault.bindings (
 secret_id uuid NOT NULL REFERENCES vault.secrets,
 consumer text NOT NULL CHECK(consumer ~ '^[a-z][a-z0-9_]*[.][a-z][a-z0-9_]*$'),
 destination text NOT NULL CHECK(octet_length(destination) BETWEEN 1 AND 2048),
 created_by uuid NOT NULL,
 created_at timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY(secret_id,consumer,destination)
);
ALTER TABLE vault.events
    ADD COLUMN consumer text,
    ADD COLUMN destination text;
GRANT SELECT, INSERT, DELETE ON vault.bindings TO :"runtime";
