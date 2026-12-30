//! The read-only queries run against a snapshot of one Antigravity conversation. They take
//! single numbers, ids, names and the project folder out of the stored messages; the
//! prompts, replies and tool content beside them are never selected. Each row's `kind` is
//! `conversation`, `step` or `usage`.
//!
//! The field numbers are not published by Google. `docs/connectors/antigravity.md` says
//! where they come from.

use veyra_domain::connector::DatabaseQuery;

/// The project folder, the conversation this one was started from, and when it began.
const CONVERSATION: DatabaseQuery = DatabaseQuery {
    tables: &["trajectory_metadata_blob"],
    sql: "SELECT 'conversation' AS kind, \
          COALESCE(proto_text(data, '1.1'), proto_text(data, '1.2'), proto_text(data, '7')) \
            AS folder, \
          proto_text(data, '5') AS parent, \
          proto_int(data, '2.1') AS seconds, proto_int(data, '2.2') AS nanos \
          FROM trajectory_metadata_blob LIMIT 1",
};

/// When the model replied (steps of type 15): newer versions leave the time out of
/// `gen_metadata`.
const STEPS: DatabaseQuery = DatabaseQuery {
    tables: &["steps"],
    sql: "SELECT 'step' AS kind, proto_text(metadata, '9.11') AS response, \
          proto_int(metadata, '20.3') AS idx, \
          proto_int(metadata, '1.1') AS seconds, proto_int(metadata, '1.2') AS nanos \
          FROM steps WHERE step_type = 15",
};

/// One row per model request.
const USAGE: DatabaseQuery = DatabaseQuery {
    tables: &["gen_metadata"],
    sql: "SELECT 'usage' AS kind, idx, proto_text(data, '1.4.11') AS response, \
          proto_int(data, '1.4.2') AS input, proto_int(data, '1.4.3') AS output, \
          proto_int(data, '1.4.4') AS cache_write, proto_int(data, '1.4.5') AS cache_read, \
          proto_int(data, '1.4.9') AS thinking, proto_int(data, '1.4.10') AS reply, \
          proto_text(data, '1.19') AS model, proto_text(data, '1.21') AS label, \
          proto_int(data, '1.9.4.1') AS seconds, proto_int(data, '1.9.4.2') AS nanos \
          FROM gen_metadata",
};

/// Every query, in the order their rows are parsed.
pub const QUERIES: &[DatabaseQuery] = &[CONVERSATION, STEPS, USAGE];
