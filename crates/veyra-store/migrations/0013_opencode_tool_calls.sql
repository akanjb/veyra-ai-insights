-- 0013: OpenCode's tool calls are identified by their message as well as their own id. It
-- keeps the ids models give their calls, and some models number them anew in every session
-- (`functions.bash:0`), so only the first session's call was kept under such an id. The
-- stored ones get the new key; those that were lost are found when the database is read
-- again by the new parser version.
UPDATE tool_calls
SET tool_use_id =
    (SELECT e.dedup_key FROM usage_events e WHERE e.id = tool_calls.event_id)
    || ':' || tool_use_id
WHERE event_id IN (SELECT id FROM usage_events WHERE connector_id = 'opencode');
