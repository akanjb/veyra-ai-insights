//! Normalisation (FR-NORM): turns a connector's raw record into a domain event.
//!
//! - The model string is resolved to a canonical model through the registry, which also
//!   gives the provider. Unknown models keep their raw string and are unpriced.
//! - The project folder a connector reports becomes the project key ([`project_key`]).
//! - The application, connector and parser version come from the connector.

use veyra_domain::event::{Attribution, DedupKey, EventContext, EventError, SourceRef, UsageEvent};
use veyra_domain::identity::{GatewayId, IdError, ProviderId};
use veyra_domain::source::{ConnectorDescriptor, RawUsage};
use veyra_registry::Registry;

/// Why a raw record could not be normalised (counted as an issue, never fatal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NormalizeError {
    Event(EventError),
    Id(IdError),
}

/// Converts a raw record into a validated domain event.
///
/// # Errors
/// Returns [`NormalizeError`] when the record violates domain invariants.
pub fn normalize(
    raw: &RawUsage,
    descriptor: &ConnectorDescriptor,
    registry: &Registry,
) -> Result<UsageEvent, NormalizeError> {
    let model = raw.model.as_deref().and_then(|m| registry.resolve_model(m));
    let provider = match model {
        Some(model) => Some(model.provider.clone()),
        None => raw
            .provider
            .as_deref()
            .map(|p| ProviderId::new(p.to_ascii_lowercase()))
            .transpose()
            .map_err(NormalizeError::Id)?,
    };
    let gateway = raw
        .gateway
        .as_deref()
        .map(GatewayId::new)
        .transpose()
        .map_err(NormalizeError::Id)?;
    let event = UsageEvent {
        dedup_key: DedupKey::new(raw.natural_key.clone()).map_err(NormalizeError::Event)?,
        occurred_at: raw.occurred_at,
        source: SourceRef {
            connector: descriptor.id.clone(),
            parser_version: descriptor.parser_version,
            tool_version: raw.tool_version.clone(),
        },
        attribution: Attribution {
            provider,
            model: model.map(|m| m.id.clone()),
            raw_model: raw.model.clone(),
            app: descriptor.app.clone(),
            interface: raw.interface,
            gateway,
        },
        context: EventContext {
            session_key: raw.session_key.clone(),
            parent_session_key: raw.parent_session_key.clone(),
            project_key: raw.cwd.as_deref().and_then(project_key),
            device_key: None,
            is_subagent: raw.is_subagent,
        },
        tokens: raw.tokens,
        requests: raw.requests,
        reported_cost: raw.reported_cost,
        accuracy: raw.accuracy,
        granularity: raw.granularity,
        service_tier: raw.service_tier,
        inference_geo_us: raw.inference_geo_us,
        web_searches: raw.web_searches,
    };
    event.validate().map_err(NormalizeError::Event)?;
    Ok(event)
}

/// Where Claude Code keeps the worktrees it makes, inside the repository they belong to.
const WORKTREES: &str = "/.claude/worktrees/";

/// A stable project key from a working directory: one spelling per folder, so the same
/// project recorded by different tools stays one project.
///
/// - `/` separators, no `.` or `..` parts, no trailing slash;
/// - Windows paths in lower case (they are case-insensitive) and without the `\\?\`
///   prefix; on Windows, the spellings of WSL (`/mnt/c/…`) and Git Bash (`/c/…`) too;
/// - a worktree under `<repository>/.claude/worktrees` counts as its repository.
#[must_use]
pub fn project_key(cwd: &str) -> Option<String> {
    let key = folder_key(cwd, cfg!(windows))?;
    Some(match key.find(WORKTREES) {
        Some(end) if end > 0 => key[..end].to_owned(),
        _ => key,
    })
}

/// The one spelling of a folder; `on_windows` also reads the Unix-style drive paths that
/// tools on Windows write.
fn folder_key(cwd: &str, on_windows: bool) -> Option<String> {
    let path = cwd.trim().replace('\\', "/");
    if path.is_empty() {
        return None;
    }
    let path = match path.strip_prefix("//?/") {
        Some(rest) => match rest.get(..4) {
            Some(unc) if unc.eq_ignore_ascii_case("UNC/") => format!("//{}", &rest[4..]),
            _ => rest.to_owned(),
        },
        None => path,
    };
    let path = on_windows
        .then(|| drive_path(&path))
        .flatten()
        .unwrap_or(path);
    let windows = path.as_bytes().get(1) == Some(&b':') || path.starts_with("//");
    let prefix = if path.starts_with("//") {
        "//"
    } else if path.starts_with('/') {
        "/"
    } else {
        ""
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts
                .last()
                .is_some_and(|last| *last != ".." && !last.ends_with(':')) =>
            {
                parts.pop();
            }
            // Above the root there is nothing; a relative path keeps its "..".
            ".." if windows || !prefix.is_empty() => {}
            _ => parts.push(part),
        }
    }
    let key = format!("{prefix}{}", parts.join("/"));
    (!key.is_empty()).then(|| if windows { key.to_lowercase() } else { key })
}

/// `/mnt/c/work` (WSL) and `/c/work` (Git Bash) as `c:/work`.
fn drive_path(path: &str) -> Option<String> {
    let rest = path
        .strip_prefix("/mnt/")
        .or_else(|| path.strip_prefix('/'))?;
    let (drive, folders) = rest.split_once('/').unwrap_or((rest, ""));
    let is_drive = drive.len() == 1 && drive.bytes().all(|b| b.is_ascii_alphabetic());
    is_drive.then(|| format!("{drive}:/{folders}"))
}

#[cfg(test)]
mod tests {
    use veyra_domain::accuracy::{Accuracy, AccuracyMap};
    use veyra_domain::connector::{Capabilities, Support};
    use veyra_domain::event::{Granularity, ServiceTier};
    use veyra_domain::identity::{AppId, ConnectorId, Interface};
    use veyra_domain::source::{ConnectorDescriptor, RawUsage};
    use veyra_domain::time::UtcMillis;
    use veyra_domain::tokens::TokenCounts;
    use veyra_registry::Registry;

    use super::{folder_key, normalize, project_key};

    fn descriptor() -> ConnectorDescriptor {
        ConnectorDescriptor {
            id: ConnectorId::new("claude-code").unwrap(),
            app: AppId::new("claude-code").unwrap(),
            display_name: "Claude Code",
            parser_version: 1,
            documented_format: false,
            capabilities: Capabilities {
                tokens: Support::Full,
                cache: Support::Full,
                reasoning: Support::None,
                tools: Support::Full,
                sessions: Support::Full,
                projects: Support::Full,
            },
        }
    }

    fn raw(model: &str) -> RawUsage {
        RawUsage {
            natural_key: "anthropic:req_1".to_owned(),
            precedence: 0,
            occurred_at: UtcMillis(0),
            model: Some(model.to_owned()),
            provider: Some("anthropic".to_owned()),
            gateway: None,
            tokens: TokenCounts {
                input_uncached: Some(1),
                ..TokenCounts::default()
            },
            requests: Some(1),
            reported_cost: None,
            interface: Interface::Desktop,
            service_tier: ServiceTier::Standard,
            inference_geo_us: false,
            web_searches: None,
            granularity: Granularity::Request,
            session_key: Some("claude-code:s".to_owned()),
            parent_session_key: None,
            is_subagent: false,
            cwd: Some("C:\\Users\\Dev\\Work\\Veyra\\".to_owned()),
            tool_version: Some("2.1.300".to_owned()),
            accuracy: AccuracyMap::uniform(Accuracy::Exact),
            tool_calls: Vec::new(),
        }
    }

    #[test]
    fn resolves_models_through_the_registry() {
        let registry = Registry::bundled().unwrap();
        let event = normalize(&raw("claude-opus-4-5-20251101"), &descriptor(), &registry).unwrap();
        assert_eq!(event.attribution.model.unwrap().as_str(), "claude-opus-4-5");
        assert_eq!(event.attribution.provider.unwrap().as_str(), "anthropic");
        assert_eq!(
            event.context.project_key.as_deref(),
            Some("c:/users/dev/work/veyra")
        );
        assert_eq!(event.attribution.interface, Interface::Desktop);
    }

    #[test]
    fn keeps_unknown_models_raw_and_unresolved() {
        let registry = Registry::bundled().unwrap();
        let event = normalize(&raw("claude-future-9"), &descriptor(), &registry).unwrap();
        assert_eq!(event.attribution.model, None);
        assert_eq!(
            event.attribution.raw_model.as_deref(),
            Some("claude-future-9")
        );
        assert_eq!(event.attribution.provider.unwrap().as_str(), "anthropic");
    }

    #[test]
    fn normalises_project_paths() {
        assert_eq!(
            project_key("/home/dev/app/").as_deref(),
            Some("/home/dev/app")
        );
        assert_eq!(project_key("/").as_deref(), Some("/"));
        assert_eq!(project_key("D:\\Code\\App").as_deref(), Some("d:/code/app"));
        assert_eq!(project_key("   "), None);
        assert_eq!(project_key("C:\\").as_deref(), Some("c:"));
    }

    #[test]
    fn spellings_of_one_folder_have_one_key() {
        for spelling in [
            "C:\\Work\\Shop",
            "c:/work/shop/",
            "\\\\?\\C:\\Work\\Shop",
            "C:\\Work\\.\\web\\..\\Shop",
            "/mnt/c/Work/Shop",
            "/c/Work/Shop",
        ] {
            assert_eq!(
                folder_key(spelling, true).as_deref(),
                Some("c:/work/shop"),
                "{spelling}"
            );
        }
        assert_eq!(
            folder_key("\\\\?\\UNC\\Server\\Share", true).as_deref(),
            Some("//server/share")
        );
        // Elsewhere those are ordinary folders.
        assert_eq!(
            folder_key("/mnt/c/Work", false).as_deref(),
            Some("/mnt/c/Work")
        );
        assert_eq!(folder_key("/c/Work", false).as_deref(), Some("/c/Work"));
        assert_eq!(folder_key("/a/../../b", false).as_deref(), Some("/b"));
        assert_eq!(folder_key("/data/x", true).as_deref(), Some("/data/x"));
    }

    #[test]
    fn a_worktree_counts_as_its_repository() {
        for folder in [
            "/work/shop/.claude/worktrees/fix-login",
            "/work/shop/.claude/worktrees/fix-login/apps/web",
        ] {
            assert_eq!(project_key(folder).as_deref(), Some("/work/shop"));
        }
        assert_eq!(
            project_key("/work/shop/.claude").as_deref(),
            Some("/work/shop/.claude")
        );
    }
}
