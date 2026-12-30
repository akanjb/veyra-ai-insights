//! Usage-source connectors.
//!
//! Each connector implements [`SourceConnector`]: a pure parser from a source's bytes to
//! raw usage records. Connectors never read files, open databases or use the network;
//! the ingest pipeline does that and hands them complete lines (ADR-023).

pub mod antigravity;
pub mod capture;
pub mod claude_code;
pub mod codex;
pub mod copilot_cli;
pub mod exports;
pub mod gemini_cli;
mod lines;
pub mod opencode;
mod shared;

use veyra_domain::source::{DiscoveryEnv, SourceConnector};

/// Every connector shipped in this build, for tools that keep their files where they do by
/// default.
#[must_use]
pub fn all() -> Vec<Box<dyn SourceConnector>> {
    for_env(&DiscoveryEnv::default())
}

/// Every connector shipped in this build, for the locations set in `env`.
#[must_use]
pub fn for_env(env: &DiscoveryEnv) -> Vec<Box<dyn SourceConnector>> {
    vec![
        Box::new(claude_code::ClaudeCode::new()),
        Box::new(codex::Codex::new()),
        Box::new(gemini_cli::GeminiCli::new()),
        Box::new(opencode::OpenCode::new(env)),
        Box::new(copilot_cli::CopilotCli::new()),
        Box::new(antigravity::Antigravity::new()),
    ]
}
