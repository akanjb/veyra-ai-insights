use veyra_domain::event::EventError;

/// Error raised by the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration {version} failed: {source}")]
    Migration {
        version: u32,
        #[source]
        source: rusqlite::Error,
    },
    #[error(
        "database schema version {found} is newer than this build supports ({supported}); update Veyra"
    )]
    SchemaTooNew { found: u32, supported: u32 },
    #[error("event `{key}` is invalid: {source}")]
    InvalidEvent {
        key: String,
        #[source]
        source: EventError,
    },
    #[error("file operation failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0} is out of the storable range")]
    OutOfRange(&'static str),
    #[error("stored data is inconsistent: {0}")]
    Corrupt(String),
}

impl StoreError {
    /// Whether what was being written is at fault rather than the database, so other data
    /// can still be stored.
    #[must_use]
    pub const fn is_about_data(&self) -> bool {
        matches!(self, Self::InvalidEvent { .. } | Self::OutOfRange(_))
    }

    /// Whether the database file itself is damaged, or is not a database.
    #[must_use]
    pub fn is_damage(&self) -> bool {
        use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
        match self {
            Self::Sqlite(error) | Self::Migration { source: error, .. } => {
                matches!(
                    error.sqlite_error_code(),
                    Some(DatabaseCorrupt | NotADatabase)
                )
            }
            Self::Corrupt(_) => true,
            _ => false,
        }
    }
}
