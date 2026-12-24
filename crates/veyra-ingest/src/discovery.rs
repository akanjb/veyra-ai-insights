//! Source discovery (FR-ING-01/02): finds candidate roots and registers them disabled.
//!
//! Discovery only checks that a documented root directory exists; it never opens files.
//! A source is read only after the user enables it (consent is recorded by the store).

use std::path::PathBuf;

use veyra_domain::source::{DiscoveryEnv, SourceConnector};
use veyra_domain::time::UtcMillis;
use veyra_store::{SourceRecord, Store};

use crate::IngestError;

/// Documented location variables connectors may consult (ADR-014). No other environment
/// variable is read: in particular, never one that holds a credential.
const LOCATION_VARIABLES: [&str; 6] = [
    "CLAUDE_CONFIG_DIR",
    "CODEX_HOME",
    "COPILOT_HOME",
    "GEMINI_CLI_HOME",
    "OPENCODE_DB",
    "XDG_DATA_HOME",
];

/// The discovery environment of this process: the home directory and the documented
/// location overrides that are set.
#[must_use]
pub fn discovery_env() -> DiscoveryEnv {
    let var = |name: &str| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let home = if cfg!(windows) {
        var("USERPROFILE").or_else(|| var("HOME"))
    } else {
        var("HOME")
    };
    let location_overrides = LOCATION_VARIABLES
        .iter()
        .filter_map(|name| var(name).map(|path| ((*name).to_owned(), path)))
        .collect();
    DiscoveryEnv {
        home,
        location_overrides,
    }
}

/// The folder at `root`, if there is one. A link to a folder gives the folder itself,
/// because links are never followed when reading.
fn folder(root: PathBuf) -> Option<PathBuf> {
    if !root.is_dir() {
        return None;
    }
    if std::fs::symlink_metadata(&root).is_ok_and(|m| m.is_dir()) {
        return Some(root);
    }
    let target = std::fs::canonicalize(&root).ok()?;
    // Windows gives the long form of the path, which is not how folders are shown.
    let plain = target
        .to_str()
        .and_then(|t| t.strip_prefix(r"\\?\"))
        .filter(|t| !t.starts_with("UNC"))
        .map(PathBuf::from);
    Some(plain.unwrap_or(target))
}

/// Registers every existing default root of every connector (new ones disabled) and
/// returns all known sources.
///
/// # Errors
/// Returns [`IngestError::Store`] on database failure.
pub fn discover(
    store: &Store,
    connectors: &[Box<dyn SourceConnector>],
    env: &DiscoveryEnv,
) -> Result<Vec<SourceRecord>, IngestError> {
    for connector in connectors {
        for root in connector.default_roots(env) {
            if let Some(root) = folder(root)
                && let Some(text) = root.to_str()
            {
                store.register_source(
                    connector.descriptor().id.as_str(),
                    text,
                    UtcMillis::now(),
                )?;
            }
        }
    }
    Ok(store.sources()?)
}
