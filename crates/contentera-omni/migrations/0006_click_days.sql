-- Tracked links (ADR-034): link previews apart from clicks, clicks per day,
-- unique visitors per day from a keyed hash kept two days at most.
ALTER TABLE ochna_omni_links
    ADD COLUMN previews bigint NOT NULL DEFAULT 0 CHECK (previews >= 0);

CREATE TABLE ochna_omni_click_days (
    token           uuid NOT NULL REFERENCES ochna_omni_links(token) ON DELETE CASCADE,
    day             date NOT NULL,
    clicks          bigint NOT NULL DEFAULT 0 CHECK (clicks >= 0),
    unique_visitors bigint NOT NULL DEFAULT 0 CHECK (unique_visitors >= 0),
    previews        bigint NOT NULL DEFAULT 0 CHECK (previews >= 0),
    PRIMARY KEY (token, day)
);
CREATE INDEX ochna_omni_click_days_day ON ochna_omni_click_days (day);

-- One row per link, day and visitor hash (no address, no cookie). Purged
-- after two days, so a visitor is never followed across days.
CREATE TABLE ochna_omni_click_visitors (
    token   uuid NOT NULL REFERENCES ochna_omni_links(token) ON DELETE CASCADE,
    day     date NOT NULL,
    visitor bytea NOT NULL,
    PRIMARY KEY (token, day, visitor)
);
CREATE INDEX ochna_omni_click_visitors_day ON ochna_omni_click_visitors (day);
