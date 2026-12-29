//! The Overview page: every number comes from the analytics engine (ADR-008).

use std::collections::BTreeMap;
use std::thread;

use veyra_analytics::activity::{ACTIVE_TIME_DEFINITION, SESSIONS_DEFINITION};
use veyra_analytics::composition::AccuracyComposition;
use veyra_analytics::dimension::Dimension;
use veyra_analytics::engine::GroupResult;
use veyra_analytics::metrics::{MetricId, MetricValue, net_cache_benefit_nano_usd};
use veyra_analytics::query::TimeGrain;
use veyra_analytics::sums::BaseSums;
use veyra_domain::accuracy::Accuracy;
use veyra_domain::time::UtcMillis;

use super::cost::day_count;
use super::highlights::highlights;
use super::kpis::{kpi, metric_kpi, token_accuracy};
use super::rankings::{Labeller, dimension_ranking, groups_of};
use super::time_grids::{calendar, hours};
use super::{accuracy_class, activity_of, evaluated, joined, local_date, local_time, measures};
use crate::DataServices;
use crate::dto::{
    AccuracyClass, Composition, DailyPoint, Labelled, Measures, Overview, OverviewKpis, RankBy,
    RankRow, TokenSplit,
};
use crate::error::ApiError;
use crate::scope::Resolved;

/// Models shown before "Other".
const TOP_MODELS: usize = 8;
/// Projects shown before "Other".
const TOP_PROJECTS: usize = 30;

pub(crate) fn composition(sums: &BaseSums) -> Composition {
    let mix = AccuracyComposition::of(sums);
    let share = |class| mix.share(class).unwrap_or(0.0);
    Composition {
        exact: share(Accuracy::Exact),
        provider_reported: share(Accuracy::ProviderReported),
        partial: share(Accuracy::Partial),
        estimated: share(Accuracy::Estimated),
        unsupported: share(Accuracy::Unsupported),
        weakest: mix.weakest().map(accuracy_class),
        pricing_coverage: MetricId::PricingCoverage
            .compute(sums)
            .map(MetricValue::as_f64),
    }
}

/// Headline tiles with comparisons. Sessions and active time come from event times.
pub(crate) fn kpis(
    data: &DataServices,
    scope: &Resolved,
    current: &BaseSums,
    previous: Option<&BaseSums>,
) -> Result<OverviewKpis, ApiError> {
    let accuracy = token_accuracy(current);
    let count = |n: u64| Some(MetricValue::Count(n));
    let (now, before) = thread::scope(|s| {
        let before = s.spawn(|| {
            scope
                .previous
                .map(|period| activity_of(data, scope, period))
                .transpose()
        });
        (activity_of(data, scope, scope.period), joined(before))
    });
    let (now, before) = (now?, before?);
    let millis = |ms: i64| count(u64::try_from(ms).unwrap_or(0));
    Ok(OverviewKpis {
        tokens: metric_kpi(MetricId::TotalTokens, current, previous, accuracy),
        cost_nano_usd: metric_kpi(
            MetricId::ApiEquivalentCost,
            current,
            previous,
            Some(AccuracyClass::Estimated),
        ),
        requests: metric_kpi(MetricId::Requests, current, previous, accuracy),
        sessions: kpi(
            count(now.sessions),
            before.and_then(|b| count(b.sessions)),
            accuracy,
            SESSIONS_DEFINITION,
        ),
        active_ms: kpi(
            millis(now.active_ms),
            before.and_then(|b| millis(b.active_ms)),
            None,
            ACTIVE_TIME_DEFINITION,
        ),
        cache_hit_ratio: metric_kpi(MetricId::CacheHitRatio, current, previous, accuracy),
    })
}

/// The daily trend by application, largest application first.
pub(crate) fn daily(
    data: &DataServices,
    scope: &Resolved,
) -> Result<(Vec<Labelled>, Vec<DailyPoint>), ApiError> {
    let result = evaluated(
        data,
        &scope.spec(vec![Dimension::App], TimeGrain::Day, false),
    )?;
    let mut apps = result.groups;
    apps.sort_by(|a, b| {
        measures(&b.totals)
            .tokens
            .cmp(&measures(&a.totals).tokens)
            .then_with(|| a.key.cmp(&b.key))
    });
    let by_start: Vec<BTreeMap<i64, BaseSums>> = apps
        .iter()
        .map(|group| group.series.iter().map(|p| (p.start.0, p.sums)).collect())
        .collect();
    let points = result
        .series
        .iter()
        .map(|point| {
            Ok(DailyPoint {
                date: local_date(point.start, &scope.time_zone)?,
                values: by_start
                    .iter()
                    .map(|series| series.get(&point.start.0).map(measures).unwrap_or_default())
                    .collect(),
                total: measures(&point.sums),
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    let labelled = apps
        .iter()
        .map(|g| {
            data.names.label_app(
                g.key
                    .first()
                    .cloned()
                    .flatten()
                    .unwrap_or_else(|| "unknown".to_owned()),
            )
        })
        .collect();
    Ok((labelled, points))
}

/// The usage `totals` of a scope per day, days without usage included. Days still to come are
/// left out, so a month that has just begun is not averaged over all of it.
pub(crate) fn daily_average(
    scope: &Resolved,
    totals: &BaseSums,
    now: UtcMillis,
) -> Result<Measures, ApiError> {
    let today = local_time(now, &scope.time_zone)?.date();
    let days = day_count(scope.start, scope.end.min(today))?.max(1);
    let per_day = |total: u64| {
        let days = u64::from(days.unsigned_abs());
        (total + days / 2) / days
    };
    let totals = measures(totals);
    Ok(Measures {
        tokens: per_day(totals.tokens),
        cost_nano_usd: totals
            .cost_nano_usd
            .map(|cost| (cost + i64::from(days) / 2) / i64::from(days)),
        requests: per_day(totals.requests),
    })
}

/// New tokens apart from context read again from a cache, where sources report cache reads.
pub(crate) fn token_split(sums: &BaseSums) -> Option<TokenSplit> {
    let reread = sums.tokens.cache_read?;
    Some(TokenSplit {
        fresh: measures(sums).tokens.saturating_sub(reread),
        reread,
    })
}

/// The providers with usage in the scope, by display name (the provider filter's choices).
fn providers(data: &DataServices, scope: &Resolved) -> Result<Vec<Labelled>, ApiError> {
    let result = evaluated(
        data,
        &scope.spec(vec![Dimension::Provider], TimeGrain::Total, false),
    )?;
    let mut providers: Vec<Labelled> = result
        .groups
        .into_iter()
        .filter_map(|group| group.key.into_iter().next().flatten())
        .map(|key| data.names.label_provider(key))
        .collect();
    providers.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(providers)
}

/// A dimension's groups in a scope, ready to be ranked by any measure.
struct Groups {
    labeller: Labeller,
    groups: Vec<GroupResult>,
}

impl Groups {
    fn read(data: &DataServices, scope: &Resolved, dimension: Dimension) -> Result<Self, ApiError> {
        let labeller = Labeller::new(data, dimension)?;
        let groups = groups_of(data, scope, &labeller)?;
        Ok(Self { labeller, groups })
    }

    /// The top `n` groups by `by`, plus "Other", with shares of the scope's `totals`.
    fn top(&self, data: &DataServices, n: usize, by: RankBy, totals: &BaseSums) -> Vec<RankRow> {
        dimension_ranking(
            data,
            self.groups.clone(),
            &self.labeller,
            n,
            by,
            by.amount(&measures(totals)),
        )
    }
}

/// The top groups of one dimension by a measure, plus "Other".
pub(crate) fn top(
    data: &DataServices,
    scope: &Resolved,
    dimension: Dimension,
    n: usize,
    by: RankBy,
    totals: &BaseSums,
) -> Result<Vec<RankRow>, ApiError> {
    Ok(Groups::read(data, scope, dimension)?.top(data, n, by, totals))
}

/// Builds the Overview for a scope, its rankings ordered by `rank_by`.
pub(crate) fn overview(
    data: &DataServices,
    scope: &Resolved,
    rank_by: RankBy,
    now: UtcMillis,
) -> Result<Overview, ApiError> {
    let totals = evaluated(data, &scope.spec(vec![], TimeGrain::Total, true))?;
    let current = &totals.totals;
    thread::scope(|s| {
        let trend = s.spawn(|| daily(data, scope));
        let kpis = s.spawn(|| kpis(data, scope, current, totals.previous_totals.as_ref()));
        let models = s.spawn(|| Groups::read(data, scope, Dimension::Model));
        let projects = s.spawn(|| Groups::read(data, scope, Dimension::Project));
        let providers = s.spawn(|| providers(data, scope));
        let calendar = s.spawn(|| calendar(data, scope));
        let hours = hours(data, scope)?;
        let (apps, daily_points) = joined(trend)?;
        let (kpis, models, projects) = (joined(kpis)?, joined(models)?, joined(projects)?);
        Ok(Overview {
            // The highlights are about tokens whatever the rankings are ordered by.
            highlights: highlights(
                &daily_points,
                &models.top(data, TOP_MODELS, RankBy::Tokens, current),
                &projects.top(data, TOP_PROJECTS, RankBy::Tokens, current),
                &kpis.cost_nano_usd,
                net_cache_benefit_nano_usd(current),
            ),
            kpis,
            composition: composition(current),
            apps,
            providers: joined(providers)?,
            daily: daily_points,
            daily_average: daily_average(scope, current, now)?,
            token_split: token_split(current),
            models: models.top(data, TOP_MODELS, rank_by, current),
            projects: projects.top(data, TOP_PROJECTS, rank_by, current),
            calendar: joined(calendar)?,
            hours,
        })
    })
}

#[cfg(test)]
mod tests {
    use veyra_analytics::sums::BaseSums;
    use veyra_domain::time::UtcMillis;
    use veyra_domain::tokens::TokenCounts;

    use super::{daily_average, token_split};
    use crate::dto::{Comparison, Scope, ScopeFilters, TokenSplit};
    use crate::scope::resolve;

    fn sums(cache_read: Option<u64>) -> BaseSums {
        BaseSums {
            requests: Some(8),
            tokens: TokenCounts {
                input_uncached: Some(100),
                cache_read,
                output_total: Some(20),
                ..TokenCounts::default()
            },
            ..BaseSums::default()
        }
    }

    #[test]
    fn the_average_leaves_out_days_still_to_come() {
        let november = resolve(&Scope {
            time_zone: "UTC".to_owned(),
            start: "2026-11-01".to_owned(),
            end: "2026-11-30".to_owned(),
            comparison: Comparison::None,
            filters: ScopeFilters::default(),
        })
        .unwrap();
        let tokens_at = |at: &str| {
            let now = UtcMillis(at.parse::<jiff::Timestamp>().unwrap().as_millisecond());
            daily_average(&november, &sums(None), now).unwrap().tokens
        };
        assert_eq!(tokens_at("2026-11-04T09:00:00Z"), 30, "four days so far");
        assert_eq!(tokens_at("2027-01-01T00:00:00Z"), 4, "all thirty days");
        assert_eq!(tokens_at("2026-10-01T00:00:00Z"), 120, "never by zero");
    }

    #[test]
    fn new_tokens_are_told_from_cache_reads_only_where_those_are_reported() {
        assert_eq!(
            token_split(&sums(Some(900))),
            Some(TokenSplit {
                fresh: 120,
                reread: 900
            })
        );
        assert_eq!(token_split(&sums(None)), None);
    }
}
