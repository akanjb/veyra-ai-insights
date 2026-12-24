-- 0010: requests and output tokens of priced events in every rollup, so cost per request
-- and cost per output token divide a cost by the usage it was computed from. NULL when no
-- priced event reported the count. The store refills the rollups right after this
-- migration, with the same Rust code.

ALTER TABLE rollup_15m ADD COLUMN requests_priced INTEGER;
ALTER TABLE rollup_15m ADD COLUMN output_priced INTEGER;
ALTER TABLE rollup_15m_totals ADD COLUMN requests_priced INTEGER;
ALTER TABLE rollup_15m_totals ADD COLUMN output_priced INTEGER;
ALTER TABLE rollup_15m_by_dimension ADD COLUMN requests_priced INTEGER;
ALTER TABLE rollup_15m_by_dimension ADD COLUMN output_priced INTEGER;
ALTER TABLE rollup_15m_sessions ADD COLUMN requests_priced INTEGER;
ALTER TABLE rollup_15m_sessions ADD COLUMN output_priced INTEGER;
ALTER TABLE rollup_15m_services ADD COLUMN requests_priced INTEGER;
ALTER TABLE rollup_15m_services ADD COLUMN output_priced INTEGER;
