//! The registry: Veyra's single source of truth for providers, models and prices.
//!
//! The data lives in `/registry/*.toml` (reviewed by pull request) and is compiled into
//! the binary. Loading validates every cross-reference, so an inconsistent registry fails
//! the build's tests rather than producing wrong numbers at runtime.

mod error;
mod model;
mod pricing;
mod raw;

use std::collections::HashMap;

use veyra_domain::identity::ModelId;
use veyra_domain::pricing::PriceCatalog;

pub use error::RegistryError;
pub use model::{Model, Provider};

/// The raw TOML sources of a registry.
#[derive(Debug, Clone, Copy)]
pub struct Sources<'a> {
    pub providers: &'a str,
    pub models: &'a str,
    pub catalog: &'a str,
    /// `(file name, contents)` of each pricing file.
    pub pricing: &'a [(&'a str, &'a str)],
}

/// The registry compiled into this build.
pub const BUNDLED: Sources<'static> = Sources {
    providers: include_str!("../../../registry/providers.toml"),
    models: include_str!("../../../registry/models.toml"),
    catalog: include_str!("../../../registry/pricing/catalog.toml"),
    pricing: &[
        (
            "anthropic.toml",
            include_str!("../../../registry/pricing/anthropic.toml"),
        ),
        (
            "openai.toml",
            include_str!("../../../registry/pricing/openai.toml"),
        ),
        (
            "google.toml",
            include_str!("../../../registry/pricing/google.toml"),
        ),
    ],
};

/// A validated registry.
#[derive(Debug, Clone)]
pub struct Registry {
    providers: Vec<Provider>,
    models: Vec<Model>,
    catalog: PriceCatalog,
    /// Lower-cased id or alias → index into `models`.
    model_lookup: HashMap<String, usize>,
}

impl Registry {
    /// Loads the registry compiled into this build.
    ///
    /// # Errors
    /// Returns [`RegistryError`] if the bundled data is invalid (caught by tests).
    pub fn bundled() -> Result<Self, RegistryError> {
        Self::parse(&BUNDLED)
    }

    /// Parses and validates registry sources.
    ///
    /// # Errors
    /// Returns [`RegistryError`] for malformed TOML, duplicate ids, unknown references or
    /// an inconsistent price catalogue.
    pub fn parse(sources: &Sources<'_>) -> Result<Self, RegistryError> {
        let providers = model::parse_providers(sources.providers)?;
        let models = model::parse_models(sources.models, &providers)?;
        let model_lookup = model::build_lookup(&models)?;
        let catalog = pricing::parse_catalog(sources, &models)?;
        Ok(Self {
            providers,
            models,
            catalog,
            model_lookup,
        })
    }

    #[must_use]
    pub fn providers(&self) -> &[Provider] {
        &self.providers
    }

    #[must_use]
    pub fn models(&self) -> &[Model] {
        &self.models
    }

    /// `(id, display name)` of every provider.
    pub fn provider_names(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.providers
            .iter()
            .map(|p| (p.id.as_str().to_owned(), p.name.clone()))
    }

    /// `(canonical id, display name)` of every model.
    pub fn model_names(&self) -> impl Iterator<Item = (String, String)> + '_ {
        self.models
            .iter()
            .map(|m| (m.id.as_str().to_owned(), m.name.clone()))
    }

    #[must_use]
    pub fn catalog(&self) -> &PriceCatalog {
        &self.catalog
    }

    /// Finds the canonical model for a model string reported by a source, by id or alias
    /// (case-insensitive).
    #[must_use]
    pub fn resolve_model(&self, reported: &str) -> Option<&Model> {
        let exact = reported.trim().to_ascii_lowercase();
        let lookup = |name: &str| {
            self.model_lookup
                .get(name)
                .map(|&index| &self.models[index])
        };
        lookup(&exact).or_else(|| {
            // Gateways spell names their own way: `anthropic/claude-sonnet-4.5`
            // (OpenRouter) or `claude-sonnet-4.5` (GitHub Copilot) for
            // `claude-sonnet-4-5`. Names with dots of their own, such as `gpt-5.5`,
            // match exactly above.
            let unprefixed = exact
                .rsplit_once('/')
                .map_or(exact.as_str(), |(_, name)| name);
            lookup(unprefixed)
                .or_else(|| lookup(&unprefixed.replace('.', "-")))
                .or_else(|| {
                    let name = platform_model_name(unprefixed);
                    lookup(&name).or_else(|| lookup(without_date(&name)?))
                })
        })
    }

    /// The canonical model with this exact id.
    #[must_use]
    pub fn model(&self, id: &ModelId) -> Option<&Model> {
        self.models.iter().find(|model| &model.id == id)
    }
}

/// The vendor's own name of a Claude model as a cloud platform spells it:
/// `us.anthropic.claude-sonnet-4-5-20250929-v1:0` (Amazon Bedrock, whose first part is the
/// region) or `claude-sonnet-4-5@20250929` (Google Vertex AI). Other names stay the same.
fn platform_model_name(name: &str) -> String {
    let name = name.rsplit_once("anthropic.").map_or(name, |(_, model)| {
        // The revision Bedrock adds: `-v1` or `-v1:0`.
        match model.rsplit_once("-v") {
            Some((base, revision)) if is_revision(revision) => base,
            _ => model,
        }
    });
    name.replace('@', "-")
}

fn is_revision(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
        && text.chars().all(|c| c.is_ascii_digit() || c == ':')
}

/// A dated snapshot's model without its date (`-20250929` or `-2026-04-23`), `None` when the
/// name does not end in one. A snapshot with a price of its own is a model of its own in the
/// registry, which matches before this.
fn without_date(name: &str) -> Option<&str> {
    ["-dddddddd", "-dddd-dd-dd"].into_iter().find_map(|shape| {
        let (model, date) = name.split_at_checked(name.len().checked_sub(shape.len())?)?;
        let matches = date.chars().zip(shape.chars()).all(|(c, expected)| {
            if expected == 'd' {
                c.is_ascii_digit()
            } else {
                c == expected
            }
        });
        matches.then_some(model)
    })
}

#[cfg(test)]
mod tests;
