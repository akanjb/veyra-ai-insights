-- 0011: which events the user deleted, so reading a file again does not bring them back
-- (ADR-037). Only a hash of each event's key is kept, which says nothing about it.
CREATE TABLE deleted_events (
    key_hash INTEGER PRIMARY KEY
) STRICT;
