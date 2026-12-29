-- 0016: web searches a provider made for a request, and what they cost beside the tokens.
-- Nothing stored so far recorded any, so the sums of 0 are exact and no summary has to be
-- filled again.
ALTER TABLE usage_events ADD COLUMN web_searches INTEGER;
ALTER TABLE event_costs ADD COLUMN web_search_nusd INTEGER NOT NULL DEFAULT 0;
ALTER TABLE rollup_15m ADD COLUMN cost_web_search_nusd INTEGER NOT NULL DEFAULT 0;
ALTER TABLE rollup_15m_totals ADD COLUMN cost_web_search_nusd INTEGER NOT NULL DEFAULT 0;
ALTER TABLE rollup_15m_by_dimension ADD COLUMN cost_web_search_nusd INTEGER NOT NULL DEFAULT 0;
ALTER TABLE rollup_15m_sessions ADD COLUMN cost_web_search_nusd INTEGER NOT NULL DEFAULT 0;
ALTER TABLE rollup_15m_services ADD COLUMN cost_web_search_nusd INTEGER NOT NULL DEFAULT 0;
