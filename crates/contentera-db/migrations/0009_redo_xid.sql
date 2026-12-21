-- Redo rows of flex collections, and the flex transaction of each redo row
-- (ADR-023, change sets on flex and hybrid collections).
--
-- `flex_xid`: the id of the flex database transaction that wrote the state
-- (`pg_current_xact_id()` there). A replay asks the flex database whether it
-- committed: a committed one needs no replay (only the row is deleted), so a
-- replay never rewrites what a later write of the same item stored. NULL for
-- rows written before this migration (replayed as before).
ALTER TABLE ochna_hybrid_redo ADD COLUMN IF NOT EXISTS flex_xid text;
