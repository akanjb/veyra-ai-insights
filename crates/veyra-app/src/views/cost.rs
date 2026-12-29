//! The Cost page: API-equivalent cost and its trend, month outlook and budgets,
//! breakdowns, composition, effective rates and the period-change waterfall, beside the
//! subscription spend and charges the user recorded. The three cost kinds are separate
//! fields and are never added together (ADR-004). Every figure comes from the analytics
//! crate (ADR-008).

use std::collections::HashMap;
use std::thread;

use jiff::ToSpan;
use jiff::civil::Date;
use veyra_analytics::billing::{
    CHARGES_DEFINITION, DailyBilling, SUBSCRIPTION_DEFINITION, daily_billing,
};
use veyra_analytics::change::{Contributions, WATERFALL_DEFINITION, contributions};
use veyra_analytics::concentration::share;
use veyra_analytics::dimension::{Dimension, DimensionValue, Filters};
use veyra_analytics::engine::{GroupResult, QueryResult, SeriesPoint};
use veyra_analytics::forecast::{
    BUDGET_DEFINITION, BudgetState, FORECAST_DEFINITION, RUN_RATE_DAYS, RUN_RATE_DEFINITION,
    budget_state, cumulative, forecast, projection, rest_of_day, run_rate,
};
use veyra_analytics::metrics::{MetricId, MetricValue};
use veyra_analytics::query::{Period, QuerySpec, TimeGrain};
use veyra_analytics::sums::BaseSums;
use veyra_domain::billing::BillingEntryDraft;
use veyra_domain::money::NanoUsd;
use veyra_domain::time::UtcMillis;

use super::kpis::{kpi, metric_kpi, token_accuracy};
use super::project_names::ProjectNames;
use super::rankings::{Labeller, RowLabel, dimension_ranking, groups_of};
use super::{costs_by, evaluated, internal, joined, local_time, measures};
use crate::DataServices;
use crate::dto::{
    AccuracyClass, BreakdownDimension, BudgetLevel, BudgetStatus, Cost, CostBreakdown, CostDay,
    CostDefinitions, CostKpis, CostMix, CostPart, MonthOutlook, OutlookDay, RankBy, RateRow,
    SessionSort, Waterfall, WaterfallStep,
};
use crate::error::ApiError;
use crate::scope::Resolved;

/// Rows of each breakdown before "Other".
const TOP_ROWS: usize = 10;
/// Models shown in the composition, after the all-models row.
const COMPOSITION_MODELS: usize = 8;
/// Steps of a waterfall before "Other".
const WATERFALL_STEPS: usize = 8;
/// Most expensive sessions listed.
const SESSIONS_SHOWN: u32 = 10;

/// The breakdowns, in the order the page shows them.
const BREAKDOWNS: [(BreakdownDimension, Dimension); 4] = [
    (BreakdownDimension::Model, Dimension::Model),
    (BreakdownDimension::Provider, Dimension::Provider),
    (BreakdownDimension::App, Dimension::App),
    (BreakdownDimension::Project, Dimension::Project),
];

/// The waterfalls, in the order the page shows them.
const WATERFALLS: [(BreakdownDimension, Dimension); 2] = [
    (BreakdownDimension::Model, Dimension::Model),
    (BreakdownDimension::Project, Dimension::Project),
];

const fn money(amount: NanoUsd) -> MetricValue {
    MetricValue::Money(amount)
}

/// The number of local days from `first` to `last`, inclusive.
pub(super) fn day_count(first: Date, last: Date) -> Result<i32, ApiError> {
    Ok(first.until(last).map_err(|e| internal(&e))?.get_days() + 1)
}

fn days_after(date: Date, days: i32) -> Result<Date, ApiError> {
    date.checked_add(days.days()).map_err(|e| internal(&e))
}

/// Usage per local day over `days` days from `first`, in all and by `group_by`.
fn daily_usage(
    data: &DataServices,
    scope: &Resolved,
    filters: Filters,
    group_by: Vec<Dimension>,
    first: Date,
    days: i32,
) -> Result<QueryResult, ApiError> {
    let period = Period::local_days(first, days, &scope.time_zone).map_err(|e| internal(&e))?;
    evaluated(
        data,
        &QuerySpec {
            period,
            comparison: None,
            filters,
            group_by,
            grain: TimeGrain::Day,
            time_zone: scope.time_zone.clone(),
        },
    )
}

fn costs(series: &[SeriesPoint]) -> Vec<NanoUsd> {
    series.iter().map(|point| point.sums.cost.total).collect()
}

/// API-equivalent cost per local day over `days` days from `first`.
fn daily_cost(
    data: &DataServices,
    scope: &Resolved,
    filters: &Filters,
    first: Date,
    days: i32,
) -> Result<Vec<NanoUsd>, ApiError> {
    let usage = daily_usage(data, scope, filters.clone(), vec![], first, days)?;
    Ok(costs(&usage.series))
}

/// API-equivalent cost per local day of all usage and of each project, from one read.
struct ProjectDays {
    all: Vec<NanoUsd>,
    by_project: HashMap<String, Vec<NanoUsd>>,
}

impl ProjectDays {
    fn read(
        data: &DataServices,
        scope: &Resolved,
        first: Date,
        days: i32,
    ) -> Result<Self, ApiError> {
        let by = vec![Dimension::Project];
        let usage = daily_usage(data, scope, Filters::new(), by, first, days)?;
        Ok(Self {
            all: costs(&usage.series),
            by_project: usage
                .groups
                .iter()
                .filter_map(|group| Some((group.key.first()?.clone()?, costs(&group.series))))
                .collect(),
        })
    }

    /// The days of one project, or of all usage without one.
    fn of(&self, project: Option<i64>) -> Vec<NanoUsd> {
        let Some(id) = project else {
            return self.all.clone();
        };
        let days = self.by_project.get(&id.to_string());
        days.map_or_else(|| vec![NanoUsd::ZERO; self.all.len()], Clone::clone)
    }
}

/// Billing per day over the scope's period and, when compared, the previous one.
struct Billing {
    current: DailyBilling,
    previous: Option<DailyBilling>,
}

impl Billing {
    fn of(entries: &[BillingEntryDraft], scope: &Resolved, days: i32) -> Result<Self, ApiError> {
        let first = days_after(scope.end, 1 - days)?;
        let length = usize::try_from(days).unwrap_or(0);
        let previous = scope
            .previous
            .map(|_| days_after(first, -days).map(|start| daily_billing(entries, start, length)))
            .transpose()?;
        Ok(Self {
            current: daily_billing(entries, first, length),
            previous,
        })
    }
}

fn kpis(
    current: &BaseSums,
    previous: Option<&BaseSums>,
    accuracy: Option<AccuracyClass>,
    billing: &Billing,
) -> CostKpis {
    let estimated = Some(AccuracyClass::Estimated);
    let before = billing.previous.as_ref();
    CostKpis {
        api_equivalent_nano_usd: metric_kpi(
            MetricId::ApiEquivalentCost,
            current,
            previous,
            estimated,
        ),
        pricing_coverage: metric_kpi(MetricId::PricingCoverage, current, previous, accuracy),
        actual_charge_nano_usd: kpi(
            Some(money(billing.current.charge_total().amount())),
            before.map(|b| money(b.charge_total().amount())),
            None,
            CHARGES_DEFINITION,
        ),
        subscription_spend_nano_usd: kpi(
            Some(money(billing.current.subscription_total().amount())),
            before.map(|b| money(b.subscription_total().amount())),
            None,
            SUBSCRIPTION_DEFINITION,
        ),
        cost_per_request_nano_usd: metric_kpi(
            MetricId::CostPerRequest,
            current,
            previous,
            estimated,
        ),
        cost_per_million_output_nano_usd: metric_kpi(
            MetricId::CostPerMillionOutputTokens,
            current,
            previous,
            estimated,
        ),
    }
}

/// Each day's cost and running total beside the previous period's running total.
fn daily(
    data: &DataServices,
    scope: &Resolved,
    days: i32,
    current: &[NanoUsd],
) -> Result<Vec<CostDay>, ApiError> {
    let first = days_after(scope.end, 1 - days)?;
    let before = scope
        .previous
        .map(|_| daily_cost(data, scope, &scope.filters, days_after(first, -days)?, days))
        .transpose()?;
    let running = cumulative(current);
    let mut previous_running = before.map(|costs| cumulative(&costs).into_iter());
    (0..days)
        .zip(current.iter().zip(&running))
        .map(|(offset, (cost, total))| {
            let previous = previous_running.as_mut().and_then(Iterator::next);
            Ok(CostDay {
                date: days_after(first, offset)?.to_string(),
                api_equivalent_nano_usd: cost.0,
                cumulative_nano_usd: total.0,
                previous_cumulative_nano_usd: previous.map(|cost| cost.0),
            })
        })
        .collect()
}

/// The month being looked at and how much of it is past.
struct MonthFrame {
    first: Date,
    days: i32,
    /// Days of the month counted as month to date (1 to `days`).
    elapsed: i32,
    /// The first day not yet complete: today, or the day after the month.
    complete_until: Date,
}

impl MonthFrame {
    /// The month containing the scope's last day, as of `today`.
    fn of(scope: &Resolved, today: Date) -> Result<Self, ApiError> {
        let first = scope.end.first_of_month();
        let last = scope.end.last_of_month();
        let days = day_count(first, last)?;
        let elapsed = if today < first {
            0
        } else if today > last {
            days
        } else {
            day_count(first, today)?
        };
        Ok(Self {
            first,
            days,
            elapsed,
            complete_until: today.min(days_after(last, 1)?),
        })
    }

    /// Where today is among the month's days; `None` for a past or future month.
    fn today_index(&self) -> Option<usize> {
        let offset = self.first.until(self.complete_until).ok()?.get_days();
        (offset < self.days)
            .then(|| usize::try_from(offset).ok())
            .flatten()
    }

    /// The days the run rate is the average of: the first one, and how many.
    fn run_rate_days(&self) -> Result<(Date, i32), ApiError> {
        let window = i32::try_from(RUN_RATE_DAYS).unwrap_or(i32::MAX);
        Ok((days_after(self.complete_until, -window)?, window))
    }

    fn days_left(&self) -> u32 {
        u32::try_from(self.days - self.elapsed).unwrap_or(0)
    }
}

/// Month-to-date cost, daily cost of the month and the run rate, for some filters.
struct MonthCost {
    days: Vec<NanoUsd>,
    month_to_date: NanoUsd,
    run_rate: NanoUsd,
    /// What today is still expected to add to the month to date.
    rest_of_today: NanoUsd,
}

impl MonthCost {
    fn of(
        data: &DataServices,
        scope: &Resolved,
        frame: &MonthFrame,
        filters: &Filters,
    ) -> Result<Self, ApiError> {
        let (from, window) = frame.run_rate_days()?;
        let days = daily_cost(data, scope, filters, frame.first, frame.days)?;
        let recent = daily_cost(data, scope, filters, from, window)?;
        Ok(Self::from_days(frame, days, &recent))
    }

    /// From the cost of the month's days and of the run rate's.
    fn from_days(frame: &MonthFrame, days: Vec<NanoUsd>, recent: &[NanoUsd]) -> Self {
        let elapsed = usize::try_from(frame.elapsed).unwrap_or(0);
        let month_to_date = days[..elapsed.min(days.len())].iter().copied().sum();
        let run_rate = run_rate(recent);
        let today = frame.today_index().and_then(|index| days.get(index));
        let rest_of_today = today.map_or(NanoUsd::ZERO, |spent| rest_of_day(*spent, run_rate));
        Self {
            days,
            month_to_date,
            run_rate,
            rest_of_today,
        }
    }

    /// The month's cost expected by the end of today.
    fn by_end_of_today(&self) -> NanoUsd {
        NanoUsd(self.month_to_date.0.saturating_add(self.rest_of_today.0))
    }

    fn forecast(&self, frame: &MonthFrame) -> NanoUsd {
        forecast(self.by_end_of_today(), self.run_rate, frame.days_left())
    }
}

fn outlook(frame: &MonthFrame, cost: &MonthCost) -> Result<MonthOutlook, ApiError> {
    let elapsed = usize::try_from(frame.elapsed).unwrap_or(0);
    let running = cumulative(&cost.days);
    let projected = projection(cost.by_end_of_today(), cost.run_rate, frame.days_left());
    let days = (0..frame.days)
        .zip(0_usize..)
        .map(|(offset, index)| {
            // The day `asOf` carries both values, so the projection joins the actual line.
            let actual = running.get(index).filter(|_| index < elapsed).map(|v| v.0);
            let projection = match index.checked_sub(elapsed) {
                Some(after) => projected.get(after).map(|p| p.0),
                None if index + 1 == elapsed => Some(cost.month_to_date.0),
                None => None,
            };
            Ok(OutlookDay {
                date: days_after(frame.first, offset)?.to_string(),
                cumulative_nano_usd: actual,
                projected_nano_usd: projection,
            })
        })
        .collect::<Result<Vec<_>, ApiError>>()?;
    let as_of = days_after(frame.first, (frame.elapsed - 1).max(0))?;
    Ok(MonthOutlook {
        month: frame.first.strftime("%Y-%m").to_string(),
        as_of: as_of.to_string(),
        days,
        month_to_date_nano_usd: cost.month_to_date.0,
        run_rate_nano_usd: cost.run_rate.0,
        forecast_nano_usd: cost.forecast(frame).0,
        days_left: frame.days_left(),
    })
}

const fn level(state: BudgetState) -> BudgetLevel {
    match state {
        BudgetState::Within => BudgetLevel::Within,
        BudgetState::Warning => BudgetLevel::Warning,
        BudgetState::Over => BudgetLevel::Over,
    }
}

/// Every budget this month. Page filters do not apply to budgets.
fn budgets(
    data: &DataServices,
    scope: &Resolved,
    frame: &MonthFrame,
) -> Result<Vec<BudgetStatus>, ApiError> {
    let stored = data.billing.budgets().map_err(|e| internal(&e))?;
    if stored.is_empty() {
        return Ok(Vec::new());
    }
    let projects = ProjectNames::read(data)?;
    let (from, window) = frame.run_rate_days()?;
    let month = ProjectDays::read(data, scope, frame.first, frame.days)?;
    let recent = ProjectDays::read(data, scope, from, window)?;
    stored
        .into_iter()
        .map(|stored| {
            let budget = stored.budget;
            // A merged project's budget follows the project it is merged into.
            let project = budget.project_id.and_then(|id| projects.effective(id));
            // One whose project is unknown must not become a budget for all usage.
            let id = budget.project_id.map(|id| project.map_or(id, |p| p.id));
            let filters = id.map_or_else(Filters::new, |id| {
                Filters::new().only(Dimension::Project, [Some(id.to_string())])
            });
            let cost = MonthCost::from_days(frame, month.of(id), &recent.of(id));
            let limit = NanoUsd(budget.limit_nano_usd);
            let forecast = cost.forecast(frame);
            Ok(BudgetStatus {
                id: stored.id,
                label: budget.label,
                project: project.and_then(|p| projects.labelled(p.id)),
                matches_scope: filters == scope.filters,
                limit_nano_usd: limit.0,
                warn_percent: budget.warn_percent,
                month_to_date_nano_usd: cost.month_to_date.0,
                forecast_nano_usd: forecast.0,
                level: level(budget_state(cost.month_to_date, limit, budget.warn_percent)),
                forecast_level: level(budget_state(forecast, limit, budget.warn_percent)),
            })
        })
        .collect()
}

/// Groups of one dimension, labelled, in the current and the previous period.
struct Grouped {
    dimension: BreakdownDimension,
    labeller: Labeller,
    current: Vec<GroupResult>,
}

impl Grouped {
    fn of(
        data: &DataServices,
        scope: &Resolved,
        (dimension, grouped): (BreakdownDimension, Dimension),
    ) -> Result<Self, ApiError> {
        let labeller = Labeller::new(data, grouped)?;
        let current = groups_of(data, scope, &labeller)?;
        Ok(Self {
            dimension,
            labeller,
            current,
        })
    }

    fn breakdown(&self, data: &DataServices, scope_cost: u64) -> CostBreakdown {
        CostBreakdown {
            dimension: self.dimension,
            rows: dimension_ranking(
                data,
                self.current.clone(),
                &self.labeller,
                TOP_ROWS,
                RankBy::Cost,
                scope_cost,
            ),
        }
    }

    /// The change in cost from the `before` period, by group.
    fn waterfall(
        &self,
        data: &DataServices,
        scope: &Resolved,
        before: Period,
    ) -> Result<Waterfall, ApiError> {
        let previous = costs_by(data, scope, before, self.labeller.group_by())?;
        let change: Contributions<Vec<DimensionValue>> = contributions(
            self.current
                .iter()
                .map(|g| (g.key.clone(), g.totals.cost.total.0)),
            previous.into_iter().map(|row| (row.key, row.cost.0)),
            WATERFALL_STEPS,
        );
        let mut steps: Vec<WaterfallStep> = change
            .steps
            .iter()
            .map(|step| {
                let RowLabel {
                    key,
                    label,
                    provider,
                } = self.labeller.label_key(data, &step.key);
                WaterfallStep {
                    key,
                    label,
                    provider,
                    change_nano_usd: step.change(),
                    group_count: 1,
                    is_other: false,
                }
            })
            .collect();
        if let Some((count, other)) = change.other {
            steps.push(WaterfallStep {
                key: None,
                label: "Other".to_owned(),
                provider: None,
                change_nano_usd: other.change(),
                group_count: u64::try_from(count).unwrap_or(u64::MAX),
                is_other: true,
            });
        }
        Ok(Waterfall {
            dimension: self.dimension,
            previous_nano_usd: change.previous_total,
            current_nano_usd: change.current_total,
            steps,
        })
    }
}

fn mix(label: RowLabel, sums: &BaseSums) -> CostMix {
    let cost = &sums.cost;
    let amount = |of: NanoUsd| u64::try_from(of.0).unwrap_or(0);
    let whole = amount(cost.total);
    let part = |of: NanoUsd| CostPart {
        nano_usd: of.0,
        share: share(amount(of), whole),
    };
    CostMix {
        key: label.key,
        label: label.label,
        provider: label.provider,
        input: part(cost.input),
        cache_read: part(cost.cache_read),
        cache_write: part(cost.cache_write),
        output: part(cost.output),
        web_search: part(cost.web_search),
    }
}

/// Cost by token kind for all models, then the most expensive models.
fn composition(data: &DataServices, models: &Grouped, totals: &BaseSums) -> Vec<CostMix> {
    let all = RowLabel {
        key: None,
        label: "All models".to_owned(),
        provider: None,
    };
    let mut ranked = models.current.clone();
    ranked.sort_by_key(|g| std::cmp::Reverse(g.totals.cost.total));
    std::iter::once(mix(all, totals))
        .chain(
            ranked
                .iter()
                .filter(|g| g.totals.cost.total.0 > 0)
                .take(COMPOSITION_MODELS)
                .map(|g| mix(models.labeller.label(data, g), &g.totals)),
        )
        .collect()
}

/// Each priced model's effective cost per million output tokens, highest first.
fn rates(data: &DataServices, models: &Grouped) -> Vec<RateRow> {
    let mut rows: Vec<RateRow> = models
        .current
        .iter()
        .filter_map(|group| {
            let rate = match MetricId::CostPerMillionOutputTokens.compute(&group.totals)? {
                MetricValue::Money(m) if m.0 > 0 => m.0,
                _ => return None,
            };
            let label = models.labeller.label(data, group);
            Some(RateRow {
                key: label.key,
                label: label.label,
                provider: label.provider,
                cost_per_million_output_nano_usd: rate,
            })
        })
        .collect();
    rows.sort_by(|a, b| {
        b.cost_per_million_output_nano_usd
            .cmp(&a.cost_per_million_output_nano_usd)
            .then_with(|| a.label.cmp(&b.label))
    });
    rows
}

fn definitions() -> CostDefinitions {
    CostDefinitions {
        run_rate: RUN_RATE_DEFINITION.to_owned(),
        forecast: FORECAST_DEFINITION.to_owned(),
        budget: BUDGET_DEFINITION.to_owned(),
        waterfall: WATERFALL_DEFINITION.to_owned(),
        subscriptions: SUBSCRIPTION_DEFINITION.to_owned(),
        charges: CHARGES_DEFINITION.to_owned(),
    }
}

/// Builds the Cost page for a scope, with `now` deciding which days are complete.
pub(crate) fn cost(
    data: &DataServices,
    scope: &Resolved,
    now: UtcMillis,
) -> Result<Cost, ApiError> {
    let result = evaluated(data, &scope.spec(vec![], TimeGrain::Day, true))?;
    let totals = &result.totals;
    let days = i32::try_from(result.series.len()).unwrap_or(0);
    let current: Vec<NanoUsd> = result.series.iter().map(|p| p.sums.cost.total).collect();
    let entries: Vec<BillingEntryDraft> = data
        .billing
        .billing_entries()
        .map_err(|e| internal(&e))?
        .into_iter()
        .map(|e| e.entry)
        .collect();
    let billing = Billing::of(&entries, scope, days)?;
    let today = local_time(now, &scope.time_zone)?.date();
    let frame = MonthFrame::of(scope, today)?;
    thread::scope(|s| {
        let month = s.spawn(|| MonthCost::of(data, scope, &frame, &scope.filters));
        let daily = s.spawn(|| daily(data, scope, days, &current));
        let budgets = s.spawn(|| budgets(data, scope, &frame));
        let sessions =
            s.spawn(|| super::sessions::list(data, scope, SessionSort::Cost, 0, SESSIONS_SHOWN));
        let grouped: Vec<_> = BREAKDOWNS
            .into_iter()
            .map(|pair| s.spawn(move || Grouped::of(data, scope, pair)))
            .collect();
        let grouped = grouped
            .into_iter()
            .map(joined)
            .collect::<Result<Vec<_>, _>>()?;
        let waterfalls = thread::scope(|w| {
            // Without a comparison there is no change to explain.
            let parts: Vec<_> = scope
                .previous
                .into_iter()
                .flat_map(|before| WATERFALLS.iter().map(move |(shown, _)| (before, shown)))
                .filter_map(|(before, shown)| {
                    let group = grouped.iter().find(|g| g.dimension == *shown)?;
                    Some(w.spawn(move || group.waterfall(data, scope, before)))
                })
                .collect();
            parts.into_iter().map(joined).collect::<Result<Vec<_>, _>>()
        })?;
        let scope_cost = RankBy::Cost.amount(&measures(totals));
        let models = grouped
            .iter()
            .find(|g| g.dimension == BreakdownDimension::Model)
            .ok_or_else(|| internal(&"the cost breakdowns have no models"))?;
        let month = joined(month)?;
        Ok(Cost {
            kpis: kpis(
                totals,
                result.previous_totals.as_ref(),
                token_accuracy(totals),
                &billing,
            ),
            accuracy: token_accuracy(totals),
            other_currency_entries: u32::try_from(billing.current.other_currency_entries)
                .unwrap_or(u32::MAX),
            daily: joined(daily)?,
            month: outlook(&frame, &month)?,
            budgets: joined(budgets)?,
            breakdowns: grouped
                .iter()
                .map(|g| g.breakdown(data, scope_cost))
                .collect(),
            sessions: joined(sessions)?.rows,
            composition: composition(data, models, totals),
            rates: rates(data, models),
            waterfalls,
            definitions: definitions(),
        })
    })
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::{MonthFrame, day_count};
    use crate::scope::resolve;

    fn scope(end: &str) -> crate::scope::Resolved {
        resolve(&crate::dto::Scope {
            time_zone: "UTC".to_owned(),
            start: "2026-11-01".to_owned(),
            end: end.to_owned(),
            comparison: crate::dto::Comparison::None,
            filters: crate::dto::ScopeFilters::default(),
        })
        .unwrap()
    }

    #[test]
    fn the_month_frame_counts_days_up_to_today() {
        let frame = MonthFrame::of(&scope("2026-11-20"), date(2026, 11, 12)).unwrap();
        assert_eq!((frame.days, frame.elapsed, frame.days_left()), (30, 12, 18));
        assert_eq!(frame.complete_until, date(2026, 11, 12));
        assert_eq!(frame.today_index(), Some(11));
    }

    #[test]
    fn a_past_month_is_complete() {
        let frame = MonthFrame::of(&scope("2026-11-20"), date(2027, 1, 5)).unwrap();
        assert_eq!((frame.elapsed, frame.days_left()), (30, 0));
        assert_eq!(frame.complete_until, date(2026, 12, 1));
        assert_eq!(frame.today_index(), None);
    }

    #[test]
    fn a_future_month_has_nothing_to_date() {
        let frame = MonthFrame::of(&scope("2026-11-20"), date(2026, 10, 30)).unwrap();
        assert_eq!((frame.elapsed, frame.days_left()), (0, 30));
        assert_eq!(frame.today_index(), None);
    }

    #[test]
    fn day_counts_include_both_ends() {
        assert_eq!(day_count(date(2026, 2, 1), date(2026, 2, 28)).unwrap(), 28);
    }
}
