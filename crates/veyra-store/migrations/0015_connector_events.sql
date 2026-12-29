-- 0015: how many events each connector has stored, kept by triggers so that every way of
-- writing or deleting events is counted. The Sources page shows it without reading the
-- whole history. The index finds the subagents of a session.
CREATE TABLE connector_events (
    connector_id TEXT PRIMARY KEY,
    events       INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

INSERT INTO connector_events (connector_id, events)
    SELECT connector_id, COUNT(*) FROM usage_events GROUP BY connector_id;

CREATE TRIGGER connector_events_insert AFTER INSERT ON usage_events BEGIN
    INSERT INTO connector_events (connector_id, events) VALUES (NEW.connector_id, 1)
        ON CONFLICT (connector_id) DO UPDATE SET events = events + 1;
END;

CREATE TRIGGER connector_events_delete AFTER DELETE ON usage_events BEGIN
    UPDATE connector_events SET events = events - 1 WHERE connector_id = OLD.connector_id;
END;

CREATE TRIGGER connector_events_update AFTER UPDATE OF connector_id ON usage_events
WHEN NEW.connector_id <> OLD.connector_id BEGIN
    UPDATE connector_events SET events = events - 1 WHERE connector_id = OLD.connector_id;
    INSERT INTO connector_events (connector_id, events) VALUES (NEW.connector_id, 1)
        ON CONFLICT (connector_id) DO UPDATE SET events = events + 1;
END;

CREATE INDEX sessions_parent ON sessions (parent_session_id)
    WHERE parent_session_id IS NOT NULL;
