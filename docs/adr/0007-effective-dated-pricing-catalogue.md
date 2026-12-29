# 0007. Effective-dated, version-controlled pricing catalogue

- **Status:** Accepted
- **Date:** 2026-11-08, amended 2026-12-24 (versions and re-pricing) and 2026-12-29 (web searches)

## Context

Prices change over time (announced changes on 2026-12-01 and 2027-01-01, for example), vary by tier and modifier, and no vendor publishes a machine-readable price feed. Pricing old events at today's rates is wrong.

## Decision

- **The catalogue.** Prices live in `registry/pricing/*.toml`, reviewed by PR. Each rule carries:
  - provider and model pattern;
  - effective-from and effective-to dates;
  - rates per component, plus tiers and modifiers;
  - currency;
  - `source_url` and `verified_at`.
- **Pricing an event.** Each event is priced with the rule in effect at its timestamp.
- **Stored with provenance.** Costs are stored per event with the catalogue version used. A catalogue change triggers re-pricing of the affected events.
- **The version follows the content.** The version is the date in `catalog.toml` plus a fingerprint of every registry file, so a change can never ship under a version that events already carry.
- **Re-pricing.** At each start, before the first scan, Veyra prices again every event whose stored version is another one, in batches. It resolves the provider and model again too, so usage of a model that was unknown gets its name and price. An event that changed in the meantime is left to the write that changed it. A finished pass is remembered, so later starts skip the check.
- **Missing cache rates.** Where a price has no rate for cache reads or writes, those tokens are priced at the input rate, and the cost says that this was assumed.
- **Fees beside the tokens.** A provider's file can name a price per 1,000 web searches. It is added per search, no service tier or region changes it, and it is stored apart from the token costs. Searches without a published fee are left out, and the cost says so.
- **Updates.** An opt-in update downloads a signed catalogue from GitHub Releases.

## Alternatives considered

- **LiteLLM or models.dev price feeds:** unofficial, fuzzy-matched, and with no history.
- **Hard-coded tables in code:** they drift and have no provenance.

## Consequences

- Maintainers verify rows against official pages: a checklist workflow, at no cost.
- Unknown models are shown as "no price", never $0. Stale rates are flagged.

## Revisit when

A vendor publishes an official machine-readable price feed.
