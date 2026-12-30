//! Google Antigravity.
//!
//! Reads the conversation databases `<conversation>.db` in `~/.gemini/<app>/conversations`,
//! where `<app>` is `antigravity` (desktop app), `antigravity-cli` (terminal),
//! `antigravity-ide` (editor) or `antigravity-acp` (inside other editors). They belong to
//! Antigravity and may be live, so the pipeline reads them through private snapshots
//! (ADR-015). Conversations of older versions (`.pb` files) are not read.
//!
//! The format is not documented, and the field numbers have not been checked against a
//! conversation on a device, so every count is marked Partial; see
//! `docs/connectors/antigravity.md`.

mod convert;
mod queries;

use std::path::{Path, PathBuf};

use veyra_domain::connector::{Capabilities, Reading, Support};
use veyra_domain::identity::{AppId, ConnectorId, Interface};
use veyra_domain::source::{
    ConnectorDescriptor, DiscoveryEnv, FileContext, ParseIssue, ParsedRecords, SourceConnector,
};

use crate::lines;
use crate::shared::{has_suffix, plain_components};
use convert::{Row, Rows};

/// Bump when parsing changes so the databases are re-read with the new rules.
const PARSER_VERSION: u32 = 1;

/// The folder of each Antigravity app below `~/.gemini`, and how that app is used.
const APPS: [(&str, Interface); 4] = [
    ("antigravity", Interface::Desktop),
    ("antigravity-cli", Interface::Cli),
    ("antigravity-ide", Interface::Ide),
    ("antigravity-acp", Interface::Ide),
];

/// The folder of the conversations inside an app's folder.
const CONVERSATIONS: &str = "conversations";

const UNVERIFIED: &str = "Not yet checked against Google's own figures";

/// What Antigravity conversations report.
const CAPABILITIES: Capabilities = Capabilities {
    tokens: Support::Partial(
        "Not yet checked against Google's own figures; retried requests and history compression are not counted",
    ),
    cache: Support::Partial(UNVERIFIED),
    reasoning: Support::Partial(UNVERIFIED),
    tools: Support::None,
    sessions: Support::Partial("Helper agents appear as sessions of their own"),
    projects: Support::Partial("Only for conversations opened in a folder"),
};

/// The Antigravity connector.
#[derive(Debug, Clone)]
pub struct Antigravity {
    descriptor: ConnectorDescriptor,
}

impl Antigravity {
    /// # Panics
    /// Never: the identifiers are valid constants.
    #[must_use]
    pub fn new() -> Self {
        Self {
            descriptor: ConnectorDescriptor {
                id: ConnectorId::new("antigravity").unwrap_or_else(|_| unreachable!()),
                app: AppId::new("antigravity").unwrap_or_else(|_| unreachable!()),
                display_name: "Antigravity",
                parser_version: PARSER_VERSION,
                documented_format: false,
                capabilities: CAPABILITIES,
            },
        }
    }
}

impl Default for Antigravity {
    fn default() -> Self {
        Self::new()
    }
}

/// How the app that owns a `conversations` folder is used.
fn interface(root: &Path) -> Interface {
    let app = root.parent().and_then(Path::file_name);
    APPS.iter()
        .find(|(folder, _)| app.is_some_and(|name| name == *folder))
        .map_or(Interface::Desktop, |(_, interface)| *interface)
}

impl SourceConnector for Antigravity {
    fn descriptor(&self) -> &ConnectorDescriptor {
        &self.descriptor
    }

    fn default_roots(&self, env: &DiscoveryEnv) -> Vec<PathBuf> {
        env.home
            .iter()
            .flat_map(|home| {
                APPS.iter()
                    .map(|(app, _)| home.join(".gemini").join(app).join(CONVERSATIONS))
            })
            .collect()
    }

    fn is_source_file(&self, relative: &Path) -> bool {
        matches!(plain_components(relative).as_deref(), Some([file]) if has_suffix(file, ".db"))
    }

    fn reading(&self, _relative: &Path) -> Reading {
        Reading::Database(queries::QUERIES)
    }

    fn parse(&self, context: &FileContext<'_>, data: &[u8]) -> ParsedRecords {
        let mut out = ParsedRecords::default();
        let Some(conversation) = context.relative.file_stem().and_then(|name| name.to_str()) else {
            return out;
        };
        let mut rows = Rows::default();
        for (offset, line) in lines::with_offsets(data, context.base_offset) {
            out.lines += 1;
            let added = serde_json::from_slice::<Row>(line).is_ok_and(|row| rows.add(row, offset));
            if !added {
                out.issues.push(invalid(offset));
            }
        }
        let (usage, undated) = rows.into_usage(conversation, interface(context.root));
        out.usage = usage;
        out.issues.extend(undated.into_iter().map(invalid));
        out
    }
}

fn invalid(offset: u64) -> ParseIssue {
    ParseIssue {
        kind: "invalid-record",
        offset,
    }
}

#[cfg(test)]
mod tests;
