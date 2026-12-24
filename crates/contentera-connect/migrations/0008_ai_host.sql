-- A name for this installation that says nothing about it. OpenAI wants the
-- same one at every sign-in with ChatGPT. Never edit after release.

CREATE TABLE IF NOT EXISTS ochna_ai_host (
    only_one boolean PRIMARY KEY DEFAULT true CHECK (only_one),
    id       uuid    NOT NULL
);
