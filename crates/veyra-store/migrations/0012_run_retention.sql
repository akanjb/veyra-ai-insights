-- 0012: an index on when runs started, which the health of the sources and the deletion of
-- old run records select by.
CREATE INDEX ingest_runs_started_at ON ingest_runs (started_at);
