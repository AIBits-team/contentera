-- Separate from delivery state so clicks cannot interfere with worker leases.
CREATE TABLE ochna_omni_links (
    token uuid PRIMARY KEY,
    delivery_id uuid NOT NULL UNIQUE REFERENCES ochna_omni_deliveries(id) ON DELETE CASCADE,
    public_url text NOT NULL,
    destination text NOT NULL,
    clicks bigint NOT NULL DEFAULT 0 CHECK (clicks >= 0)
);
