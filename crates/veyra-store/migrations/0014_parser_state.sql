-- 0014: what a parser remembers of a log it has read in part, so that a log whose records
-- depend on earlier lines (Codex running totals) continues where it stopped instead of
-- being read again from the start. Identifiers, names, counts and the project folder only,
-- never content.
ALTER TABLE source_files ADD COLUMN parser_state TEXT;
