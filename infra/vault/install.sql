-- Apply once as the vault database owner. Supply the runtime role via psql -v runtime=...
BEGIN;
CREATE SCHEMA vault;
REVOKE ALL ON SCHEMA vault FROM PUBLIC;
CREATE TABLE vault.settings (
 singleton boolean PRIMARY KEY DEFAULT true CHECK(singleton),
 deployment uuid NOT NULL DEFAULT gen_random_uuid(),
 marker bytea
);
INSERT INTO vault.settings DEFAULT VALUES;
CREATE TABLE vault.grants (
 actor uuid NOT NULL,
 namespace text NOT NULL CHECK(namespace ~ '^[a-z][a-z0-9_-]{0,47}$' AND namespace <> 'system'),
 can_write boolean NOT NULL DEFAULT false,
 expires_at timestamptz NOT NULL,
 PRIMARY KEY(actor,namespace)
);
CREATE TABLE vault.secrets (
 id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
 namespace text NOT NULL,
 name text NOT NULL,
 revision bigint NOT NULL DEFAULT 0,
 enabled boolean NOT NULL DEFAULT true,
 UNIQUE(namespace,name)
);
CREATE TABLE vault.versions (
 secret_id uuid NOT NULL REFERENCES vault.secrets,
 revision bigint NOT NULL,
 sealed bytea NOT NULL,
 wrapped_key bytea NOT NULL,
 created_at timestamptz NOT NULL DEFAULT now(),
 PRIMARY KEY(secret_id,revision)
);
CREATE TABLE vault.events (
 at timestamptz NOT NULL DEFAULT clock_timestamp(),
 actor uuid,
 secret_id uuid REFERENCES vault.secrets,
 revision bigint,
 action text NOT NULL,
 outcome text NOT NULL
);
\ir key-versions.sql
\ir bindings.sql
GRANT USAGE ON SCHEMA vault TO :"runtime";
GRANT SELECT, UPDATE(marker) ON vault.settings TO :"runtime";
GRANT SELECT ON vault.grants TO :"runtime";
GRANT SELECT, INSERT, UPDATE(revision,enabled) ON vault.secrets TO :"runtime";
GRANT SELECT, INSERT ON vault.versions TO :"runtime";
GRANT INSERT ON vault.events TO :"runtime";
COMMIT;
