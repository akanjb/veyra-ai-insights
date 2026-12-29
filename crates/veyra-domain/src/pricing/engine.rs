//! The pricing engine: canonical token counts + the rule in effect → API-equivalent cost.
//!
//! Every component is computed in exact integer arithmetic and rounded once, half to
//! even. Anything the engine had to assume is recorded, never silently absorbed.

use super::catalog::PriceCatalog;
use super::rule::{PriceRule, RateCard, TierFactor};
use crate::event::{Granularity, UsageEvent};
use crate::money::{MicroUsdPerMTok, Multiplier, NanoUsd, div_round_half_even};
use crate::time::CivilDate;
use crate::tokens::TokenCounts;

/// The outcome class of pricing one event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CostStatus {
    /// Every reported component was priced with published rates.
    Priced,
    /// Priced, but some component or condition could not be priced exactly.
    Partial,
    /// No price rule covers the model (or the model is unknown).
    UnpricedModel,
    /// The event reports no tokens at all.
    NoUsage,
}

impl CostStatus {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Priced => "priced",
            Self::Partial => "partial",
            Self::UnpricedModel => "unpriced-model",
            Self::NoUsage => "no-usage",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        [
            Self::Priced,
            Self::Partial,
            Self::UnpricedModel,
            Self::NoUsage,
        ]
        .into_iter()
        .find(|s| s.as_str() == value)
    }
}

/// Something the engine had to assume; shown in the cost assumptions panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Assumption {
    /// Cache writes without a reported TTL were priced at the short-TTL write rate.
    UnspecifiedCacheWriteAtShortRate,
    /// Per-request prompt size was unknown, so prompt-length tiers used the base rate.
    PromptSizeUnknownBaseTierUsed,
    /// The service tier (batch, priority, …) has no published rate; standard was used.
    ServiceTierRateMissing,
    /// US-only inference was requested but no regional multiplier is published.
    InferenceGeoRateMissing,
    /// A reported token component or web search has no published rate and was left unpriced.
    ComponentRateMissing,
    /// The event predates the rule's verification; prices are assumed unchanged.
    HistoryAssumed,
    /// Another model has no published cache rate, so its input rate was used (what-if).
    CachePricedAsInput,
}

impl Assumption {
    /// Every assumption, in the order they are shown.
    pub const ALL: [Self; 7] = [
        Self::UnspecifiedCacheWriteAtShortRate,
        Self::PromptSizeUnknownBaseTierUsed,
        Self::ServiceTierRateMissing,
        Self::InferenceGeoRateMissing,
        Self::ComponentRateMissing,
        Self::HistoryAssumed,
        Self::CachePricedAsInput,
    ];

    fn bit(self) -> u32 {
        match self {
            Self::UnspecifiedCacheWriteAtShortRate => 1,
            Self::PromptSizeUnknownBaseTierUsed => 1 << 1,
            Self::ServiceTierRateMissing => 1 << 2,
            Self::InferenceGeoRateMissing => 1 << 3,
            Self::ComponentRateMissing => 1 << 4,
            Self::HistoryAssumed => 1 << 5,
            Self::CachePricedAsInput => 1 << 6,
        }
    }

    /// What was assumed, in words a user understands.
    #[must_use]
    pub const fn description(self) -> &'static str {
        match self {
            Self::UnspecifiedCacheWriteAtShortRate => {
                "Cache writes that did not say how long they last were priced at the short (5-minute) write rate."
            }
            Self::PromptSizeUnknownBaseTierUsed => {
                "The size of each prompt was not reported, so long-prompt price tiers could not apply and the base rate was used."
            }
            Self::ServiceTierRateMissing => {
                "The request used a service tier, such as batch or priority, that has no published rate, so the standard rate was used."
            }
            Self::InferenceGeoRateMissing => {
                "US-only processing was requested but no regional price is published, so the global rate was used."
            }
            Self::ComponentRateMissing => {
                "A reported kind of token, or web searches, have no published rate and were left out of the cost."
            }
            Self::HistoryAssumed => {
                "The request is older than the date its price was checked; the price is assumed not to have changed since."
            }
            Self::CachePricedAsInput => {
                "The other model has no published price for cached prompts, so its normal input price was used for them."
            }
        }
    }

    /// Whether this assumption means the cost is not exact for the event.
    #[must_use]
    pub const fn makes_partial(self) -> bool {
        !matches!(self, Self::HistoryAssumed)
    }
}

/// A compact set of [`Assumption`]s, stored as a bit set.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Assumptions(u32);

impl Assumptions {
    pub fn insert(&mut self, assumption: Assumption) {
        self.0 |= assumption.bit();
    }

    #[must_use]
    pub fn contains(self, assumption: Assumption) -> bool {
        self.0 & assumption.bit() != 0
    }

    #[must_use]
    pub fn bits(self) -> u32 {
        self.0
    }

    /// Restores a set from stored bits, ignoring unknown bits.
    #[must_use]
    pub fn from_bits(bits: u32) -> Self {
        let known = Assumption::ALL.iter().fold(0, |acc, a| acc | a.bit());
        Self(bits & known)
    }

    pub fn iter(self) -> impl Iterator<Item = Assumption> {
        Assumption::ALL
            .into_iter()
            .filter(move |a| self.contains(*a))
    }

    fn makes_partial(self) -> bool {
        self.iter().any(Assumption::makes_partial)
    }
}

/// Cost per token component and of web searches, plus the cache economics of the event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct CostBreakdown {
    pub input: NanoUsd,
    pub cache_read: NanoUsd,
    pub cache_write: NanoUsd,
    pub output: NanoUsd,
    pub web_search: NanoUsd,
    /// What cache reads saved versus paying the input rate. `None` when not computable.
    pub cache_read_saving: Option<NanoUsd>,
    /// What cache writes cost above the input rate. `None` when not computable.
    pub cache_write_overhead: Option<NanoUsd>,
}

impl CostBreakdown {
    #[must_use]
    pub fn total(&self) -> NanoUsd {
        self.input + self.cache_read + self.cache_write + self.output + self.web_search
    }
}

/// The API-equivalent cost of one event and how it was derived.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EventCost {
    pub status: CostStatus,
    pub rule_id: Option<String>,
    pub catalog_version: String,
    pub breakdown: CostBreakdown,
    pub assumptions: Assumptions,
    /// When the applied rates were last verified; staleness is judged at read time.
    pub rate_verified_at: Option<CivilDate>,
}

impl EventCost {
    fn without_rule(status: CostStatus, catalog: &PriceCatalog) -> Self {
        Self {
            status,
            rule_id: None,
            catalog_version: catalog.version().to_owned(),
            breakdown: CostBreakdown::default(),
            assumptions: Assumptions::default(),
            rate_verified_at: None,
        }
    }
}

/// Prices one event with the rule in effect at its timestamp.
#[must_use]
pub fn price_event(event: &UsageEvent, catalog: &PriceCatalog) -> EventCost {
    if event.tokens.is_empty() {
        return EventCost::without_rule(CostStatus::NoUsage, catalog);
    }
    let rule = event
        .attribution
        .model
        .as_ref()
        .and_then(|model| catalog.resolve(model, event.occurred_at));
    let Some(rule) = rule else {
        return EventCost::without_rule(CostStatus::UnpricedModel, catalog);
    };

    let mut assumptions = Assumptions::default();
    let rates = select_rates(rule, event, &mut assumptions);
    let factors = select_factors(rule, event, &mut assumptions);
    let mut breakdown = compute(&event.tokens, rates, factors, &mut assumptions);
    breakdown.web_search = web_search_fees(event.web_searches, rule, &mut assumptions);
    if rule.history_assumed
        && rule.effective.from.is_none()
        && event.occurred_at < rule.verified_at.start_utc()
    {
        assumptions.insert(Assumption::HistoryAssumed);
    }

    EventCost {
        status: if assumptions.makes_partial() {
            CostStatus::Partial
        } else {
            CostStatus::Priced
        },
        rule_id: Some(rule.id.clone()),
        catalog_version: catalog.version().to_owned(),
        breakdown,
        assumptions,
        rate_verified_at: Some(rule.verified_at),
    }
}

/// Prices token counts summed over many requests at a rule's standard rates.
///
/// The counts carry no per-request prompt size, so prompt-length tiers cannot apply and
/// the base rates are used (recorded when the rule has tiers); every request is taken to
/// have used the standard service tier. Cache tokens the rule has no rate for are priced
/// as input: without that cache, they would have been sent as ordinary prompt tokens.
#[must_use]
pub fn price_tokens(tokens: &TokenCounts, rule: &PriceRule) -> (CostBreakdown, Assumptions) {
    let mut assumptions = Assumptions::default();
    if !rule.tiers.is_empty() {
        assumptions.insert(Assumption::PromptSizeUnknownBaseTierUsed);
    }
    let standard = Factors {
        main: Multiplier::ONE,
        cache_read: Multiplier::ONE,
    };
    let rates = RateCard {
        cache_read: rule.base.cache_read.or(Some(rule.base.input)),
        cache_write_short: rule.base.cache_write_short.or(Some(rule.base.input)),
        cache_write_long: rule.base.cache_write_long.or(Some(rule.base.input)),
        ..rule.base
    };
    let used = |count: Option<u64>| count.is_some_and(|n| n > 0);
    if (rule.base.cache_read.is_none() && used(tokens.cache_read))
        || (rule.base.cache_write_short.is_none()
            && (used(tokens.cache_write_short) || used(tokens.cache_write_unspecified)))
        || (rule.base.cache_write_long.is_none() && used(tokens.cache_write_long))
    {
        assumptions.insert(Assumption::CachePricedAsInput);
    }
    let breakdown = compute(tokens, &rates, standard, &mut assumptions);
    (breakdown, assumptions)
}

fn select_rates<'r>(
    rule: &'r PriceRule,
    event: &UsageEvent,
    assumptions: &mut Assumptions,
) -> &'r RateCard {
    let prompt = match event.granularity {
        Granularity::Request => event.tokens.prompt_tokens(),
        Granularity::Bucket => None,
    };
    if prompt.is_none() && !rule.tiers.is_empty() {
        assumptions.insert(Assumption::PromptSizeUnknownBaseTierUsed);
    }
    rule.rates_for(prompt)
}

/// Multipliers for the event: one for input, output and cache writes, one for cache
/// reads (tiers may discount cache reads differently).
#[derive(Debug, Clone, Copy)]
struct Factors {
    main: Multiplier,
    cache_read: Multiplier,
}

fn select_factors(rule: &PriceRule, event: &UsageEvent, assumptions: &mut Assumptions) -> Factors {
    let tier = rule
        .modifiers
        .for_tier(event.service_tier)
        .unwrap_or_else(|| {
            assumptions.insert(Assumption::ServiceTierRateMissing);
            TierFactor::STANDARD
        });
    let geo = if event.inference_geo_us {
        rule.modifiers.inference_geo_us.unwrap_or_else(|| {
            assumptions.insert(Assumption::InferenceGeoRateMissing);
            Multiplier::ONE
        })
    } else {
        Multiplier::ONE
    };
    Factors {
        main: tier.factor.then(geo),
        cache_read: tier.cache_read_factor().then(geo),
    }
}

fn compute(
    tokens: &TokenCounts,
    rates: &RateCard,
    factors: Factors,
    assumptions: &mut Assumptions,
) -> CostBreakdown {
    let mut price =
        |count: Option<u64>, rate: Option<MicroUsdPerMTok>, m: Multiplier| match (count, rate) {
            (None | Some(0), _) => NanoUsd::ZERO,
            (Some(count), Some(rate)) => cost(count, rate, m),
            (Some(_), None) => {
                assumptions.insert(Assumption::ComponentRateMissing);
                NanoUsd::ZERO
            }
        };

    let m = factors.main;
    let input = price(tokens.input_uncached, Some(rates.input), m);
    let cache_read = price(tokens.cache_read, rates.cache_read, factors.cache_read);
    let output = match (rates.reasoning, tokens.reasoning, tokens.output_total) {
        (Some(reasoning_rate), Some(reasoning), Some(output)) => {
            price(
                Some(output.saturating_sub(reasoning)),
                Some(rates.output),
                m,
            ) + price(Some(reasoning), Some(reasoning_rate), m)
        }
        _ => price(tokens.output_total, Some(rates.output), m),
    };
    // Writes without a reported TTL are priced at the short-TTL rate (recorded below).
    let cache_write = price(tokens.cache_write_short, rates.cache_write_short, m)
        + price(tokens.cache_write_long, rates.cache_write_long, m)
        + price(tokens.cache_write_unspecified, rates.cache_write_short, m);
    if tokens.cache_write_unspecified.is_some_and(|n| n > 0) {
        assumptions.insert(Assumption::UnspecifiedCacheWriteAtShortRate);
    }

    CostBreakdown {
        input,
        cache_read,
        cache_write,
        output,
        web_search: NanoUsd::ZERO,
        cache_read_saving: cache_read_saving(tokens, rates, factors),
        cache_write_overhead: cache_write_overhead(tokens, rates, factors.main),
    }
}

/// The fee for the web searches of a request. No service tier changes it.
fn web_search_fees(
    searches: Option<u32>,
    rule: &PriceRule,
    assumptions: &mut Assumptions,
) -> NanoUsd {
    match (searches, rule.web_search) {
        (None | Some(0), _) => NanoUsd::ZERO,
        (Some(searches), Some(fee)) => NanoUsd(i64::from(searches).saturating_mul(fee.0)),
        (Some(_), None) => {
            assumptions.insert(Assumption::ComponentRateMissing);
            NanoUsd::ZERO
        }
    }
}

/// Input-rate cost avoided by reading from cache, under the same service tier.
/// Requires the cache-read rate.
fn cache_read_saving(tokens: &TokenCounts, rates: &RateCard, factors: Factors) -> Option<NanoUsd> {
    let count = tokens.cache_read?;
    let read_rate = rates.cache_read?;
    Some(NanoUsd(
        cost(count, rates.input, factors.main).0 - cost(count, read_rate, factors.cache_read).0,
    ))
}

/// Extra cost of cache writes above the input rate. `None` unless every reported write
/// component has a rate (unspecified TTL is treated as short-TTL, as when pricing).
fn cache_write_overhead(tokens: &TokenCounts, rates: &RateCard, m: Multiplier) -> Option<NanoUsd> {
    let parts = [
        (tokens.cache_write_short, rates.cache_write_short),
        (tokens.cache_write_long, rates.cache_write_long),
        (tokens.cache_write_unspecified, rates.cache_write_short),
    ];
    let mut overhead: Option<i64> = None;
    for (count, rate) in parts {
        let Some(count) = count else { continue };
        let rate = rate?;
        let extra = cost(count, rate, m).0 - cost(count, rates.input, m).0;
        overhead = Some(overhead.unwrap_or(0) + extra);
    }
    overhead.map(NanoUsd)
}

/// `tokens × rate × multiplier`, in nano-USD, rounded half to even.
///
/// Units: rate is micro-USD per 1M tokens, so micro-USD = tokens × rate / 10⁶ and
/// nUSD = tokens × rate / 10³; the multiplier is in basis points (/ 10⁴).
fn cost(tokens: u64, rate: MicroUsdPerMTok, multiplier: Multiplier) -> NanoUsd {
    let numerator = u128::from(tokens) * u128::from(rate.0) * u128::from(multiplier.0);
    let nano = div_round_half_even(numerator, 10_000_000);
    NanoUsd(i64::try_from(nano).unwrap_or(i64::MAX))
}

#[cfg(test)]
mod tests;
